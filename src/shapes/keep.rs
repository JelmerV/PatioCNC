//! What stays with a shape while its outline is edited: its manual tabs and its chosen start. Both are places on the outline,
//! but they are stored relative to it: a tab in the shape's box, the start as a part of the way round. So every edit that
//! gives a shape another outline works them out again, or they would move on parts it did not touch.
//!
//! - A place on a part the edit left alone does not move.
//! - On a part it changed, the place goes to the same segment and parameter where the segments are still the same ones
//!   ([`Kept::Along`]), and to the nearest place of the new outline where they are not.
//! - A chosen start is for a closed outline: an outline that is opened has none, and gets none when it is closed again.
//!
//! A transform of a whole shape (move, scale, rotate, mirror) needs none of this: box and outline change together.
use super::{bbox, fraction_at, nearest_on_loop, point_at_fraction, tab_anchor};
use crate::model::{LoopData, Operation, TabPt};

type P = [f64; 2];

/// How far (mm) a place may be from an outline that is said to go through it. A part of a curve that became a polyline lies
/// within 0.01 mm, and a joined path moves an end by the gap it bridges.
const REACH_MM: f64 = 0.1;
/// A tab this near (mm) its outline is on it: it was put on the points derived from the curve.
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

/// The place on `new` that the place of `old` nearest to `p` became, and that place on `old`.
fn follow(old: &LoopData, new: &LoopData, p: P, how: Kept) -> Option<(P, P)> {
    if let (Kept::Along, Some(a), Some(b)) = (how, old.native(), new.native()) {
        let (a, b) = (a.contour(), b.contour());
        if a.closed == b.closed && a.segs.len() == b.segs.len() {
            let was = a.nearest(p)?;
            return Some((was.point, b.eval(was.seg, was.t)?));
        }
    }
    let was = nearest(old, p)?;
    Some((was, nearest(new, was)?))
}

/// The point tab `t` of the shape `l` names, by the shape's box.
fn tab_point(l: &LoopData, t: &TabPt) -> Option<P> {
    let b = bbox(l)?;
    Some([b[0] + t.u * (b[2] - b[0]), b[1] + t.v * (b[3] - b[1])])
}

/// Tab `t` on the shape `old` after an edit made `new` of it. One whose place and box are as they were is not rewritten.
fn tab_after(t: &TabPt, old: &LoopData, new: &LoopData, how: Kept) -> Option<TabPt> {
    let p = tab_point(old, t)?;
    let (was, now) = follow(old, new, p, how)?;
    let on = far(p, was) <= ON_MM;
    let stays = on && far(was, now) <= SAME_MM;
    if stays && bbox(old) == bbox(new) {
        return Some(TabPt { s: new.id, ..*t });
    }
    tab_anchor(
        std::slice::from_ref(new),
        new.id,
        if stays { p } else { now },
    )
}

/// The manual tabs `tabs` of an operation after an edit made `new` of the shape `old`, which has the same id.
pub(crate) fn tabs_after(tabs: &[TabPt], old: &LoopData, new: &LoopData, how: Kept) -> Vec<TabPt> {
    let one = |t: &TabPt| match t.s == old.id {
        true => tab_after(t, old, new, how).unwrap_or(*t),
        false => *t,
    };
    tabs.iter().map(one).collect()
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

/// The manual tabs after an edit that replaced the shapes `olds` by `news`: some with the id of an old one, others new or made
/// of several. A tab goes to the shape with its place on it that its operation cuts, the one with its old shape's id first.
/// Where none goes through its place, `cut` (the edit took parts away) drops the tab; otherwise it stays on its own shape, at
/// the nearest place, and is dropped only when that shape is gone.
pub(crate) fn tabs_across(ops: &mut [Operation], olds: &[LoopData], news: &[&LoopData], cut: bool) {
    for o in ops.iter_mut() {
        let id = o.id;
        let Some(tabs) = o.p.tab_pts.as_mut() else {
            continue;
        };
        let place = |t: &TabPt| -> Option<TabPt> {
            let Some(old) = olds.iter().find(|l| l.id == t.s) else {
                return Some(*t);
            };
            let was = nearest(old, tab_point(old, t)?)?;
            let away = |l: &LoopData| nearest(l, was).map_or(f64::INFINITY, |q| far(q, was));
            let own = news.iter().find(|l| l.id == t.s);
            let through = |l: &&&LoopData| away(l) <= REACH_MM;
            let to = own.filter(through).or_else(|| {
                (news.iter())
                    .filter(|l| l.uses_operation(id))
                    .filter(through)
                    .min_by(|a, b| away(a).total_cmp(&away(b)))
            });
            tab_after(t, old, to.or(own.filter(|_| !cut))?, Kept::Nearest)
        };
        *tabs = tabs.iter().filter_map(place).collect();
    }
}
