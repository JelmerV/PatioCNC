//! What stays with a shape while its outline is edited: its manual tabs and its chosen start. Both are places on the outline,
//! but they are stored relative to it: a tab in the shape's box, the start as a part of the way round. So every edit that
//! gives a shape another outline works them out again, or they would move on parts it did not touch.
//!
//! The rules are contract 6, "Manual tabs and the chosen start", of `docs/plans/all-curves.md`. An edit that replaces outlines says
//! what each old shape became ([`Became`]) in a [`Succession`] and then calls [`Succession::carry`]. An edit of one shape that
//! goes on under its id uses `commands::reshape`.
//!
//! A transform of a whole shape (move, scale, rotate, mirror) needs none of this: box and outline change together.
use super::{bbox, fraction_at, nearest_on_loop, point_at_fraction, points};
use crate::curve::Moves;
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, ProjectData, TabPt};
use std::collections::HashMap;

type P = [f64; 2];

/// How far (mm) a place may be from the piece that has it; farther from all pieces, its part was cut away. A piece of a curve
/// that became a polyline lies within 0.01 mm of it.
const REACH_MM: f64 = 0.1;
/// A tab this near (mm) its outline is on it: it was put on the points derived from the curve. Two tabs this near each other are
/// at one place.
const ON_MM: f64 = 0.01;
/// Places nearer than this (mm) are one place.
const SAME_MM: f64 = 1e-9;

/// Which place of the new outline a place on the old one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    /// The same segment and parameter, for an edit that moves segments and keeps their order; the nearest place when the two
    /// curves have different numbers of segments, or one is open.
    Along,
    /// The nearest place.
    Nearest,
}

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The place on the outline of `l` nearest to `p`.
fn nearest(l: &LoopData, p: P) -> Option<P> {
    match l.native() {
        Some(n) => n.contour().nearest(p).map(|n| n.point),
        None => nearest_on_loop(l, p).map(|n| n.0),
    }
}

/// The segment of the polyline `l` nearest to `p`, how far along it, and the place.
fn on_segment(l: &LoopData, p: P) -> Option<(usize, f64, P)> {
    let v = points(l);
    let ends = v.iter().zip(v.iter().cycle().skip(1));
    let places = ends.take(v.len().saturating_sub(usize::from(!l.closed())));
    let places = places.enumerate().map(|(i, (a, b))| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2;
        let t = if len2 > 0.0 { t.clamp(0.0, 1.0) } else { 0.0 };
        (i, t, [a[0] + t * dx, a[1] + t * dy])
    });
    places.min_by(|a, b| far(a.2, p).total_cmp(&far(b.2, p)))
}

/// The place on `new` that the place of `old` nearest to `p` became, and that place on `old`.
fn follow(old: &LoopData, new: &LoopData, p: P, how: Kept) -> Option<(P, P)> {
    if how == Kept::Along && !old.is_native() && new.is_native() {
        // the edit lifted the polyline first: its segments are those of the curve it became
        if let Ok(lifted) = old.lifted() {
            return follow(&lifted, new, p, how);
        }
    }
    if how == Kept::Along && old.closed() == new.closed() {
        match (old.native(), new.native()) {
            (Some(a), Some(b)) if a.contour().segs.len() == b.contour().segs.len() => {
                let was = a.contour().nearest(p)?;
                return Some((was.point, b.contour().eval(was.seg, was.t)?));
            }
            (None, None) if old.pts.len() == new.pts.len() => {
                let (seg, t, was) = on_segment(old, p)?;
                let v = points(new);
                let (a, b) = (v[seg], v[(seg + 1) % v.len()]);
                let now = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                return Some((was, now));
            }
            _ => {}
        }
    }
    let was = nearest(old, p)?;
    Some((was, nearest(new, was)?))
}

/// An outline with its box, which is worked out once for all the tabs on it.
#[derive(Clone, Copy)]
struct Boxed<'a> {
    l: &'a LoopData,
    b: [f64; 4],
}

impl<'a> Boxed<'a> {
    fn of(l: &'a LoopData) -> Option<Self> {
        Some(Self { l, b: bbox(l)? })
    }

    /// The point the tab `t` on it names.
    fn point(&self, t: &TabPt) -> P {
        let b = self.b;
        [b[0] + t.u * (b[2] - b[0]), b[1] + t.v * (b[3] - b[1])]
    }
}

/// The tab at the point `p` of the shape `id`, whose box is `b`.
pub(super) fn anchor(id: ObjectId, b: [f64; 4], p: P) -> TabPt {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    TabPt {
        s: id,
        u: if w > 1e-9 { (p[0] - b[0]) / w } else { 0.5 },
        v: if h > 1e-9 { (p[1] - b[1]) / h } else { 0.5 },
    }
}

/// Tab `t` on the shape `old` after an edit made `new` of it. One whose place and box are as they were is not rewritten.
fn tab_after(t: &TabPt, old: &Boxed, new: &Boxed, how: Kept) -> Option<TabPt> {
    let p = old.point(t);
    let (was, now) = follow(old.l, new.l, p, how)?;
    let on = far(p, was) <= ON_MM;
    let stays = on && far(was, now) <= SAME_MM;
    if stays && old.b == new.b {
        return Some(TabPt { s: new.l.id, ..*t });
    }
    Some(anchor(new.l.id, new.b, if stays { p } else { now }))
}

/// The manual tabs `tabs` of one operation on the shape `old` after an edit made `new` of it, which has the same id.
pub(crate) fn tabs_after(tabs: &[TabPt], old: &LoopData, new: &LoopData, how: Kept) -> Vec<TabPt> {
    let (Some(old), Some(new)) = (Boxed::of(old), Boxed::of(new)) else {
        return tabs.to_vec();
    };
    let after = |t: &TabPt| (tab_after(t, &old, &new, how).unwrap_or(*t), true);
    once(tabs.iter().map(after), |_| Some(new))
}

/// The tabs `tabs` of one operation, each with whether an edit gave it its place: such a tab at the place of an earlier one is
/// that one, as is one an edit left alone where it put another.
fn once<'a>(
    tabs: impl Iterator<Item = (TabPt, bool)>,
    shape: impl Fn(&TabPt) -> Option<Boxed<'a>>,
) -> Vec<TabPt> {
    let mut kept: Vec<(TabPt, bool, Option<P>)> = vec![];
    for (t, put) in tabs {
        let p = shape(&t).map(|l| l.point(&t));
        let same = |(k, by, q): &(TabPt, bool, Option<P>)| {
            k.s == t.s && (put || *by) && p.zip(*q).is_some_and(|(p, q)| far(p, q) <= ON_MM)
        };
        if !kept.iter().any(same) {
            kept.push((t, put, p));
        }
    }
    kept.into_iter().map(|(t, ..)| t).collect()
}

/// The chosen start of `new`, which an edit made of `old`: none on an open outline, or when `old` had none.
pub(crate) fn start_after(old: &LoopData, new: &LoopData, how: Kept) -> Option<f64> {
    let f = old.start.filter(|_| new.closed())?;
    if old.closed() && old.pts == new.pts {
        return Some(f);
    }
    let (_, now) = follow(old, new, point_at_fraction(old, f)?, how)?;
    fraction_at(new, now).map(|(f, _)| f)
}

/// What an edit made of a shape whose outline it replaced or took away. The edit knows it and says it; it is never found by looking
/// which shape is near.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Became {
    /// The same shape with another outline: it goes on under its id.
    Itself,
    /// These pieces of it, among which the one with its id may be. A part that none of them has was cut away.
    Pieces(Vec<ObjectId>),
    /// Its segments went to these shapes, as the moves say (their pieces are the shapes here).
    Moved(Vec<ObjectId>, Moves),
    /// It was joined into this shape.
    Into(ObjectId),
    /// It was the same outline as this shape. The edit does not change that one, which may be locked or not selected: it takes the tabs
    /// of the operations it is linked to, which are kept in the operation, and nothing else.
    CopyOf(ObjectId),
    /// Nothing, or new shapes that do not take its tabs and start over.
    Gone,
}

/// What an edit made of every shape it replaced or took away.
#[derive(Clone, Debug, Default)]
#[must_use = "the manual tabs and starts are carried only by `carry`"]
pub(crate) struct Succession(Vec<(LoopData, Became)>);

impl Succession {
    /// The shape `old` became `became`.
    pub(crate) fn say(&mut self, old: LoopData, became: Became) {
        self.0.push((old, became));
    }

    /// Puts `new` in the place of the shape in `slot`, which goes on under its id.
    pub(crate) fn replace(&mut self, slot: &mut LoopData, new: LoopData) {
        self.replace_as(slot, new, Kept::Nearest);
    }

    /// [`Succession::replace`] whose places stay on the segments they were on ([`Kept::Along`]), or go to the nearest place.
    pub(crate) fn replace_as(&mut self, slot: &mut LoopData, new: LoopData, how: Kept) {
        let id = slot.id;
        let mut old = std::mem::replace(slot, LoopData { id, ..new });
        if how == Kept::Along && slot.is_native() {
            // as in `follow`: the edit lifted a polyline first
            old = old.lifted().unwrap_or(old);
        }
        let count = |l: &LoopData| l.native().map(|n| (l.closed(), n.contour().segs.len()));
        match count(&old).filter(|n| how == Kept::Along && count(slot) == Some(*n)) {
            Some((_, n)) => {
                let same = |n: usize| (0..n).map(|i| Some((0, i))).collect();
                let moves = Moves {
                    nodes: same(n + usize::from(!old.closed())),
                    segs: same(n),
                    reversed: false,
                };
                self.say(old, Became::Moved(vec![id], moves));
            }
            None => self.say(old, Became::Itself),
        }
    }

    /// Puts the manual tabs and chosen starts of the old shapes on what became of them, and has the numbers of their points followed
    /// ([`super::numbers`]). `d` holds the new shapes with their final ids; whether it still holds the ones that go does not matter.
    pub(crate) fn carry(self, d: &mut ProjectData) {
        if self.0.is_empty() {
            return;
        }
        let at = places(&d.loops);
        for (old, _) in &self.0 {
            // it goes on under its id, as a whole or as one of the pieces
            if let Some(&i) = at.get(&old.id) {
                super::numbers::edited(&mut d.groups, old, &d.loops[i], false);
            }
        }
        self.starts(&mut d.loops, &at);
        let olds: HashMap<ObjectId, &(LoopData, Became)> =
            self.0.iter().map(|s| (s.0.id, s)).collect();
        let mut lists = vec![];
        let mut linked = vec![];
        for (k, o) in d.ops.iter().enumerate() {
            let tabs = o.p.tab_pts.iter().flatten();
            if !tabs.clone().any(|t| olds.contains_key(&t.s)) {
                continue;
            }
            let place = |t: &TabPt| match olds.get(&t.s) {
                Some((old, became)) => {
                    let (i, t) = tab_to(d, &at, o, t, old, became)?;
                    if !d.loops[i].uses_operation(o.id) && *became != Became::Itself {
                        linked.push((i, o.id));
                    }
                    Some((t, true))
                }
                None => Some((*t, false)),
            };
            let of = |t: &TabPt| at.get(&t.s).and_then(|&i| Boxed::of(&d.loops[i]));
            lists.push((k, once(tabs.filter_map(place), of)));
        }
        for (k, list) in lists {
            d.ops[k].p.tab_pts = Some(list);
        }
        // its layer has the operation cut it already: the link is what lets it hold the tab
        for (i, op) in linked {
            d.loops[i].add_operation(op);
        }
    }

    fn starts(&self, loops: &mut [LoopData], at: &HashMap<ObjectId, usize>) {
        for (old, became) in &self.0 {
            let ids = match became {
                Became::Itself => std::slice::from_ref(&old.id),
                Became::Pieces(ids) | Became::Moved(ids, _) => ids,
                // a joined path was open and had none, and the other of two copies stays as it is
                Became::Into(_) | Became::CopyOf(_) | Became::Gone => continue,
            };
            for i in ids.iter().filter_map(|id| at.get(id)) {
                loops[*i].start = None;
            }
            start_to(loops, at, old, became);
        }
    }
}

fn places(loops: &[LoopData]) -> HashMap<ObjectId, usize> {
    let ids = loops.iter().enumerate();
    ids.map(|(i, l)| (l.id, i)).collect()
}

/// Gives the chosen start of `old` to what it became.
fn start_to(
    loops: &mut [LoopData],
    at: &HashMap<ObjectId, usize>,
    old: &LoopData,
    became: &Became,
) {
    let Some(p) = old.start.and_then(|f| point_at_fraction(old, f)) else {
        return;
    };
    let Some((i, moved)) = successor(loops, at, old, became, p, |_| true) else {
        return;
    };
    let l = &loops[i];
    loops[i].start = match moved {
        Some(q) if l.closed() => fraction_at(l, q).map(|(f, _)| f),
        Some(_) => None,
        None => start_after(old, l, Kept::Nearest),
    };
}

/// The shape among `loops` that has the place `p` of `old` now, and that place when the edit's moves say it. `takes`: the shape may
/// take something over from another.
fn successor(
    loops: &[LoopData],
    at: &HashMap<ObjectId, usize>,
    old: &LoopData,
    became: &Became,
    p: P,
    takes: impl Fn(&LoopData) -> bool,
) -> Option<(usize, Option<P>)> {
    let find = |id: &ObjectId| at.get(id).copied();
    let may = |i: &usize| takes(&loops[*i]);
    let piece = |ids: &[ObjectId], reach: f64| {
        let was = nearest(old, p)?;
        let away = |i: usize| nearest(&loops[i], was).map_or(f64::INFINITY, |q| far(q, was));
        let near = (ids.iter().filter_map(find).filter(may)).map(|i| (i, away(i)));
        let near = near.filter(|(_, d)| *d <= reach);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    };
    match became {
        Became::Itself => Some((find(&old.id)?, None)),
        Became::Into(id) | Became::CopyOf(id) => Some((find(id).filter(may)?, None)),
        Became::Pieces(ids) => Some((piece(ids, REACH_MM)?, None)),
        Became::Moved(ids, moves) => {
            let was = old.native()?.contour().nearest(p)?;
            let Some((k, seg, t)) = moves.place(was.seg, was.t) else {
                // on a segment that is gone, but at its end another one may have it too
                return Some((piece(ids, ON_MM)?, None));
            };
            let i = ids.get(k).and_then(find).filter(may)?;
            Some((i, Some(loops[i].native()?.contour().eval(seg, t)?)))
        }
        Became::Gone => None,
    }
}

/// The tab `t` of the operation `o`, which is on the shape `old`, on the shape that has its place now: that shape's index and the tab.
fn tab_to(
    d: &ProjectData,
    at: &HashMap<ObjectId, usize>,
    o: &Operation,
    t: &TabPt,
    old: &LoopData,
    became: &Became,
) -> Option<(usize, TabPt)> {
    let whole = *became == Became::Itself;
    let i = at.get(&old.id).copied().filter(|_| whole);
    let old = Boxed::of(old);
    if let Some(i) = i {
        let to = old.zip(Boxed::of(&d.loops[i]));
        let moved = to.and_then(|(old, new)| tab_after(t, &old, &new, Kept::Nearest));
        return Some((i, moved.unwrap_or(*t)));
    }
    let old = old?;
    let takes = |l: &LoopData| match became {
        Became::CopyOf(_) => l.uses_operation(o.id),
        _ => d.op_cuts(o, l),
    };
    let (i, moved) = successor(&d.loops, at, old.l, became, old.point(t), takes)?;
    let new = Boxed::of(&d.loops[i])?;
    let t = match moved {
        Some(q) => anchor(new.l.id, new.b, q),
        None => tab_after(t, &old, &new, Kept::Nearest)?,
    };
    Some((i, t))
}
