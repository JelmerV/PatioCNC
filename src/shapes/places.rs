//! Places on the outline of a shape: where its manual tabs and its chosen start are (curves everywhere AC2b, contract 7 of
//! `docs/plans/all-curves.md`). A place names the node its edge leaves from by that node's permanent number, and says how far along
//! the edge it is, so an edit that leaves the edge alone leaves the place alone too, wherever the shape goes.
//!
//! What a place becomes when an edit replaces edges is worked out in [`follow`] and nowhere else. The document asks it for every
//! change of an outline (`document::places`); what makes a copy of a shape, turned round or not, asks it with [`carried`].
use super::lift::twice_area;
use super::query::bbox;
use super::S;
use crate::curve::Numbers;
use crate::model::{LoopData, Place};
use near::Boxes;
use std::cell::OnceCell;
use std::collections::HashMap;

mod beside;
mod carried;
mod near;
mod rounded;
mod same;
pub(crate) use beside::among;
pub(crate) use carried::{as_curve_of, cut, moved_to, one_pass};
use same::Same;

type P = [f64; 2];

/// How far (mm) a node of one outline may be from the other to lie on it: both are drawn with points within 0.005 mm of their curve,
/// rounded to 1/1000 mm.
const ON_MM: f64 = 0.007;
/// A node this near (mm) to where it was did not move: two roundings.
const STILL_MM: f64 = 0.003;
/// How far (mm) a place may be from the outline of an area that its shape went into; farther from it, its part was cut away. One that is
/// a polyline lies within 0.01 mm of the curves it was made from.
pub(crate) const REACH_MM: f64 = 0.1;
/// How far (mm) the outline of an area is at most from the part of a shape that it has: both are drawn within 0.005 mm of a curve.
const LAID_MM: f64 = 0.012;
/// How many steps the end of what an area does not have of an outline is looked for.
const MOST_STEPS: usize = 5_000;
/// An outline without any node of the old one that has less than this part of it, where it was or at another size, is another one.
const SAME_OUTLINE: f64 = 0.2;
/// Shorter than this (mm), a stretch has no length.
const NO_LENGTH_MM: f64 = 1e-6;

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The nearest point to `p` of the straight piece from `a` to `b`: how far along it, and the point.
fn on_piece(a: P, b: P, p: P) -> (f64, P) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = match len2 > 0.0 {
        true => (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0),
        false => 0.0,
    };
    (t, [a[0] + t * d[0], a[1] + t * d[1]])
}

impl Place {
    /// The place a share `at` (0 to 1) along the edge that leaves the node `node`. The share is kept to a billionth, so the same
    /// place counted from the other end is exact.
    pub fn new(node: u32, at: f64) -> Self {
        let at = (at.clamp(0.0, 1.0) * 1e9).round() / 1e9;
        Place { node, at }
    }

    /// The same place when the outline runs the other way, where its edge leaves the node `end`.
    fn turned(self, end: u32) -> Self {
        Place::new(end, 1.0 - self.at)
    }
}

/// An outline as its edges: chains of the short straight pieces it is drawn and cut with.
struct Edges<'a> {
    l: &'a LoopData,
    numbers: &'a Numbers,
    /// The point at each node of a curve; every point of a polyline is a node.
    first: Option<&'a [usize]>,
}

impl<'a> Edges<'a> {
    /// None for a point, which has no outline.
    fn of(l: &'a LoopData) -> Option<Self> {
        let points = l.pts.count();
        if points < 2 || l.pt.is_some() {
            return None;
        }
        let n = l.native();
        Some(Self {
            l,
            numbers: n.map_or(l.pts.numbers(), |n| n.contour().numbers()),
            first: n.map(|n| n.nodes_at()),
        })
    }

    fn nodes(&self) -> usize {
        self.first.map_or(self.l.pts.count(), <[usize]>::len)
    }

    fn edges(&self) -> usize {
        self.nodes() - usize::from(!self.l.closed())
    }

    /// The node after `k`, when an edge leaves `k`.
    fn next(&self, k: usize) -> Option<usize> {
        (k < self.edges()).then(|| (k + 1) % self.nodes())
    }

    fn index(&self, node: u32) -> Option<usize> {
        self.numbers.find(node, self.nodes())
    }

    fn point(&self, i: usize) -> P {
        let i = i % self.l.pts.count();
        [
            self.l.pts[2 * i] as f64 / S,
            self.l.pts[2 * i + 1] as f64 / S,
        ]
    }

    /// The straight pieces of edge `k`.
    fn pieces(&self, k: usize) -> impl Iterator<Item = [P; 2]> + Clone + '_ {
        let points = self.l.pts.count();
        let (from, to) = match &self.first {
            None => (k, k + 1),
            Some(v) => (v[k], v.get(k + 1).copied().unwrap_or(points)),
        };
        (from..to).map(|i| [self.point(i), self.point(i + 1)])
    }

    fn length(&self, k: usize) -> f64 {
        self.pieces(k).map(|[a, b]| far(a, b)).sum()
    }

    /// The point a share `at` along edge `k`, and the direction of the outline there.
    fn along(&self, k: usize, at: f64) -> (P, P) {
        let mut left = at * self.length(k);
        let node = self.first.map_or(k, |v| v[k]);
        let mut last = (self.point(node), [1.0, 0.0]);
        for [a, b] in self.pieces(k) {
            let len = far(a, b);
            if len < 1e-9 {
                continue;
            }
            let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            if left <= len {
                // a point of a straight edge depends on nothing but its ends and the share
                let whole = self.first.is_none();
                return (lerp(a, b, if whole { at } else { left / len }), dir);
            }
            left -= len;
            last = (b, dir);
        }
        last
    }

    /// The place nearest to `p`, that point and how far it is from `p`.
    fn nearest(&self, p: P) -> Option<(Place, P, f64)> {
        let mut best: Option<(usize, usize, f64, P, f64)> = None;
        for k in 0..self.edges() {
            for (i, [a, b]) in self.pieces(k).enumerate() {
                let (t, q) = on_piece(a, b, p);
                let off = far(p, q);
                if a != b && best.is_none_or(|b| off < b.4) {
                    best = Some((k, i, t, q, off));
                }
            }
        }
        let (k, i, t, q, off) = best?;
        let at = match self.first {
            None => t,
            Some(_) => {
                let len = |[a, b]: [P; 2]| far(a, b);
                let before: f64 = self.pieces(k).take(i).map(len).sum();
                let own = self.pieces(k).nth(i).map_or(0.0, len);
                (before + t * own) / self.length(k)
            }
        };
        Some((Place::new(self.numbers.at(k), at), q, off))
    }
}

/// The point of the outline of `l` at `place`, and the direction of the outline there. None when the outline has no such edge.
pub fn point_at(l: &LoopData, place: &Place) -> Option<(P, P)> {
    let e = Edges::of(l)?;
    let k = e.index(place.node).filter(|k| *k < e.edges())?;
    Some(e.along(k, place.at))
}

/// The place on the outline of `l` nearest to `p`.
pub fn nearest(l: &LoopData, p: P) -> Option<Place> {
    Edges::of(l)?.nearest(p).map(|n| n.0)
}

/// The number of nodes `l` has and their numbers, read from the curve it holds without a look whether that is current: hashing its
/// points is work, and the document holds no other (`document::curves`).
fn held(l: &LoopData) -> (usize, &Numbers) {
    match &l.cv {
        Some(n) => (n.contour().node_count(), n.contour().numbers()),
        None => (l.pts.count(), l.pts.numbers()),
    }
}

/// Whether the outline of `l`, a shape of a document, has the place.
pub fn has(l: &LoopData, place: &Place) -> bool {
    let (nodes, numbers) = held(l);
    let edges = nodes.saturating_sub(usize::from(!l.closed()));
    l.pt.is_none()
        && (0.0..=1.0).contains(&place.at)
        && (numbers.find(place.node, nodes)).is_some_and(|k| k < edges)
}

/// The start of `l` as a point.
pub fn start_point(l: &LoopData) -> Option<P> {
    l.start.and_then(|s| point_at(l, &s)).map(|(p, _)| p)
}

/// What an edit made of a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Now {
    /// Its edge is still there, or another one is in its place: here.
    At(Place),
    /// Its edge is gone and the outline is not: the nearest that is left.
    Moved(Place),
    /// This part of the outline was cut away.
    Gone,
}

impl Now {
    pub fn place(self) -> Option<Place> {
        match self {
            Now::At(p) | Now::Moved(p) => Some(p),
            Now::Gone => None,
        }
    }
}

/// Whether every edge of `old` is the edge with the same name of `new`, both shapes of a document: nothing to follow.
pub(crate) fn same_edges(old: &LoopData, new: &LoopData) -> bool {
    let ((n, a), (m, b)) = (held(old), held(new));
    let made_alike = || match (&old.cv, &new.cv) {
        (Some(a), Some(b)) => a.rounded_as(b),
        _ => true,
    };
    let same = old.c == new.c && n == m && a == b && !b.turned_from(a) && b.same_outline(a);
    same && made_alike()
}

/// Where the place of `old` is on `new`, which an edit made of it.
pub fn follow(old: &LoopData, new: &LoopData, place: Place) -> Now {
    following(old, new, |now| now(place))
}

/// [`follow`] for several places of `old`: `each` asks it for them. What the outlines have in common is looked up once.
pub(crate) fn following<R>(
    old: &LoopData,
    new: &LoopData,
    each: impl FnOnce(&dyn Fn(Place) -> Now) -> R,
) -> R {
    if same_edges(old, new) {
        return each(&Now::At);
    }
    if let Some(now) = beside::follow(old, new).or_else(|| rounded::follow(old, new)) {
        return each(&now);
    }
    let found = OnceCell::new();
    let on = |place| {
        let found: &Option<Stretches> = found.get_or_init(|| Stretches::new(old, new));
        found.as_ref().map_or(Now::Gone, |s| s.now(place))
    };
    let (was, now) = (held(old).1, held(new).1);
    if let Some(by) = now.area_from(was).filter(|_| now.same_outline(was)) {
        return each(&|place| laid(old, new, place, on(place), by));
    }
    // the curve of an older shape comes first, and the edit is one of that
    let Some(curve) = as_curve(old, new) else {
        return each(&on);
    };
    let (first, then) = (Stretches::new(old, &curve), Stretches::new(&curve, new));
    each(&|place| match first.as_ref().map(|s| s.now(place)) {
        Some(Now::At(p)) => then.as_ref().map_or(Now::Gone, |s| s.now(p)),
        _ => on(place),
    })
}

/// Where `place` of `old` is on `new`, the outline of an area that was made of it and has reliefs at corners, each no wider than `by`.
/// The order of the nodes says it (`now`), but not where the outline meets itself: an area has no such order, so there it is looked for.
/// What was beside a corner goes to the nearest of its relief, and from a part that the area does not have it is moved along.
fn laid(old: &LoopData, new: &LoopData, place: Place, now: Now, by: f64) -> Now {
    let (Some(line), Some(edges)) = (Line::of(old, false), Edges::of(new)) else {
        return now;
    };
    let Some(s) = line.along(place, false) else {
        return now;
    };
    let p = line.at(s);
    let near = |p: P, most: f64| edges.nearest(p).filter(|n| n.2 <= most).map(|n| n.0);
    if let Some(near) = near(p, LAID_MM) {
        let on = now.place().and_then(|now| point_at(new, &now));
        return match on.is_some_and(|q| far(p, q.0) <= 2.0 * LAID_MM) {
            true => now,
            false => Now::At(near),
        };
    }
    if let Some(near) = near(p, REACH_MM) {
        return Now::At(near);
    }
    // the ends of what is gone, along the old outline: as far on as the new one is away, it has none of it
    let end = |way: f64| {
        let near = |k: f64| near(line.at(s + way * k), LAID_MM);
        let (mut before, mut gone) = (0.0, 0.0);
        for _ in 0..MOST_STEPS {
            let (_, _, off) = edges.nearest(line.at(s + way * gone))?;
            if off <= LAID_MM {
                // the same one from wherever it is looked for
                for _ in 0..40 {
                    let mid = (before + gone) / 2.0;
                    *(if near(mid).is_some() {
                        &mut gone
                    } else {
                        &mut before
                    }) = mid;
                }
                return Some((gone, near(gone)?));
            }
            before = gone;
            gone += off - LAID_MM / 2.0;
            let left = if way > 0.0 { line.len - s } else { s };
            if gone > if line.closed() { line.len } else { left } {
                break;
            }
        }
        None
    };
    // (a few reliefs can be one)
    let on = |q| point_at(new, &q).is_some_and(|q| far(p, q.0) <= by);
    let beside = matches!(now, Now::At(q) if on(q));
    match (end(1.0), end(-1.0)) {
        (Some(a), Some(b)) if a.0 + b.0 <= by * if beside { 6.0 } else { 2.0 } + 4.0 * LAID_MM => {
            // (when nothing is left of its edge it has moved)
            let near = near(p, by).filter(|_| !matches!(now, Now::Moved(_)));
            near.map_or(Now::Moved(a.1), Now::At)
        }
        (Some(a), Some(b)) if b.0 < a.0 => Now::Moved(b.1),
        (Some(x), _) | (None, Some(x)) => Now::Moved(x.1),
        (None, None) => now.place().map_or(Now::Gone, Now::Moved),
    }
}

/// The curve that the first edit of the circle, ellipse or rounded rectangle `old` of an older project began with, when `new` was made
/// of its nodes.
fn as_curve(old: &LoopData, new: &LoopData) -> Option<LoopData> {
    let drawn = old.rc.is_some() || old.cr.is_some() || old.el.is_some();
    if !drawn || old.cv.is_some() || new.cv.is_none() {
        return None;
    }
    let shares = |l: &LoopData| {
        let ((n, a), (m, b)) = (held(l), held(new));
        (0..n).filter(|&k| b.find(a.at(k), m).is_some()).count()
    };
    // a lift follows the start of the shape, which would ask this again
    let bare = LoopData {
        start: None,
        ..old.clone()
    };
    bare.lifted().ok().filter(|l| shares(l) > shares(old))
}

/// The place of `old` on `new`, which is `old` moved, turned, sized or mirrored: on the same edge, which a mirrored closed outline
/// leaves from its other end.
pub fn moved(old: &LoopData, new: &LoopData, place: Place) -> Place {
    let end = |l: &LoopData, node: u32| {
        let (n, numbers) = held(l);
        let k = numbers.find(node, n)?;
        (k + 1 < n || l.closed()).then(|| numbers.at((k + 1) % n))
    };
    let turned = held(new).1.turned_from(held(old).1);
    let own = held(new).1.same_outline(held(old).1);
    match end(old, place.node).filter(|_| own) {
        Some(e) if turned && end(new, e) == Some(place.node) => place.turned(e),
        Some(e) if !turned && end(new, place.node) == Some(e) => place,
        // a rectangle that lost its round corners, or a circle that starts at another node
        _ => follow(old, new, place).place().unwrap_or(place),
    }
}

/// The place a share `at` of the way round the closed outline of `l`, or along an open one, from its first node.
pub fn round(l: &LoopData, at: f64) -> Option<Place> {
    let line = Line::of(l, false)?;
    let at = if l.closed() { at.rem_euclid(1.0) } else { at };
    (at.is_finite() && line.len > 0.0).then(|| line.place(at * line.len))
}

/// The point a share `at` of the way round the closed outline of `l`, or along an open one, from its first node.
pub fn point_round(l: &LoopData, at: f64) -> Option<P> {
    point_at(l, &round(l, at)?).map(|(p, _)| p)
}

/// The points of `l` at the nodes with the numbers `of`; one that it does not have is left out.
pub fn points_of(l: &LoopData, of: impl IntoIterator<Item = u32>) -> Vec<usize> {
    let Some(e) = Edges::of(l) else {
        return vec![];
    };
    let point = |n: u32| {
        let k = e.index(n)?;
        Some(e.first.map_or(k, |v| v[k] % l.pts.count()))
    };
    of.into_iter().filter_map(point).collect()
}

/// An outline measured along its length.
struct Line<'a> {
    e: Edges<'a>,
    /// The number and place along the outline of each node, in order.
    nodes: Vec<(u32, f64)>,
    /// The same of each drawn point, with the end of the last piece.
    points: Vec<(f64, P)>,
    len: f64,
    /// Where its pieces lie, once that was asked.
    boxes: OnceCell<Boxes>,
}

impl<'a> Line<'a> {
    /// `turned`: run through the other way.
    fn of(l: &'a LoopData, turned: bool) -> Option<Self> {
        let e = Edges::of(l)?;
        let count = l.pts.count();
        let mut points = Vec::with_capacity(count + 1);
        let mut len = 0.0;
        for i in 0..count + usize::from(l.closed()) {
            let p = e.point(i);
            if let Some((_, last)) = points.last() {
                len += far(*last, p);
            }
            points.push((len, p));
        }
        let node = |k: usize| (e.numbers.at(k), points[e.first.map_or(k, |v| v[k])].0);
        let mut nodes: Vec<(u32, f64)> = (0..e.nodes()).map(node).collect();
        if turned {
            for (_, s) in &mut nodes {
                *s = if l.closed() && *s == 0.0 {
                    0.0
                } else {
                    len - *s
                };
            }
            nodes.sort_by(|a, b| a.1.total_cmp(&b.1));
            points.reverse();
            points.iter_mut().for_each(|(s, _)| *s = len - *s);
        }
        Some(Self {
            e,
            nodes,
            points,
            len,
            boxes: OnceCell::new(),
        })
    }

    fn closed(&self) -> bool {
        self.e.l.closed()
    }

    fn at(&self, s: f64) -> P {
        let s = match self.closed() && self.len > 0.0 {
            true => s.rem_euclid(self.len),
            false => s.clamp(0.0, self.len),
        };
        let k = self.points.partition_point(|(v, _)| *v <= s);
        let k = k.clamp(1, self.points.len() - 1);
        let ((a, p), (b, q)) = (self.points[k - 1], self.points[k]);
        lerp(p, q, if b > a { (s - a) / (b - a) } else { 0.0 })
    }

    /// How far along the stretch from `from` over `long` its point nearest to `p` is, counted from the start of the outline (past
    /// the end of a closed one when the stretch goes on there, and below nothing when it begins before the first node), and how far it is from `p`; none
    /// when that is more than `within`.
    fn on(&self, from: f64, long: f64, p: P, within: f64) -> Option<(f64, f64)> {
        let boxes = self.boxes.get_or_init(|| Boxes::of(&self.points));
        let mut best = (from, far(self.at(from), p));
        let end = from + long;
        let mut look = |by: f64| {
            boxes.near(p, within, &mut |some| {
                let last = self.points.len().min(some.end + 1);
                for w in self.points[some.start..last].windows(2) {
                    let ((a, q), (b, r)) = (w[0], w[1]);
                    let (lo, hi) = (from.max(a + by), end.min(b + by));
                    if hi < lo || b <= a {
                        continue;
                    }
                    let at = |s: f64| lerp(q, r, (s - by - a) / (b - a));
                    let (t, there) = on_piece(at(lo), at(hi), p);
                    let off = far(there, p);
                    if off < best.1 {
                        best = (lo + t * (hi - lo), off);
                    }
                }
            });
        };
        look(0.0);
        if from < 0.0 {
            look(-self.len);
        }
        if end > self.len {
            look(self.len);
        }
        (best.1 <= within).then_some(best)
    }

    /// The place `s` along it.
    fn place(&self, s: f64) -> Place {
        let s = match self.closed() && self.len > 0.0 {
            true => s.rem_euclid(self.len),
            false => s.clamp(0.0, self.len),
        };
        let edges = self.nodes.len() - usize::from(!self.closed());
        let k = self.nodes.partition_point(|(_, a)| *a <= s);
        let k = k.clamp(1, edges) - 1;
        let (node, a) = self.nodes[k];
        let b = self.nodes.get(k + 1).map_or(self.len, |n| n.1);
        Place::new(node, if b > a { (s - a) / (b - a) } else { 0.0 })
    }

    /// Where along it a place of its shape is; `turned` as it was made.
    fn along(&self, place: Place, turned: bool) -> Option<f64> {
        let k = self.e.index(place.node).filter(|k| *k < self.e.edges())?;
        let s = self.nodes.iter().find(|n| n.0 == place.node)?.1;
        let by = place.at * self.e.length(k);
        Some(match turned {
            // the edge that leaves the node arrives there now
            true if self.closed() => (s - by).rem_euclid(self.len.max(1e-9)),
            true => s - by,
            false => s + by,
        })
    }
}

/// A stretch of the old outline between two nodes that are still there, with what may be in its place on the new one: one stretch
/// from the first of them to the other, or, where an outline was opened, what is left at either.
struct Run {
    from: f64,
    long: f64,
    now: Vec<Part>,
    /// Where its nodes went; none when they went apart, and only the ends say where a place is.
    to: Option<Motion>,
    /// [`Run::same`], once that was asked.
    is_same: OnceCell<Same>,
}

struct Part {
    from: f64,
    long: f64,
    /// Whether it begins or ends at the same node as the old stretch.
    ends: [bool; 2],
}

/// Turned, scaled and moved: `x' = a x - b y + c`, `y' = b x + a y + d`; or stretched along the axes, for a whole outline.
#[derive(Clone, Copy)]
enum Motion {
    Similar([f64; 4]),
    Box([f64; 4]),
}

impl Motion {
    /// What took the ends of a stretch along, when it did not get longer or shorter: then the outline between them can be the same too.
    fn between([a, b]: [P; 2], [c, d]: [P; 2]) -> Option<Self> {
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
        let len2 = u[0] * u[0] + u[1] * u[1];
        let still = far(a, c) <= STILL_MM && far(b, d) <= STILL_MM;
        let [x, y] = match len2 > 1e-6 && !still {
            true => [
                (u[0] * v[0] + u[1] * v[1]) / len2,
                (u[0] * v[1] - u[1] * v[0]) / len2,
            ],
            false => [1.0, 0.0],
        };
        let c = if still { a } else { c };
        let rigid = still || (far(a, b) - far(c, d)).abs() <= 2.0 * STILL_MM;
        let to = Motion::Similar([x, y, c[0] - x * a[0] + y * a[1], c[1] - y * a[0] - x * a[1]]);
        rigid.then_some(to)
    }

    /// From one box to another.
    fn stretched(a: [f64; 4], b: [f64; 4]) -> Self {
        let one = |k: usize| {
            let (was, now) = (a[k + 2] - a[k], b[k + 2] - b[k]);
            let by = if was > 1e-6 && now > 1e-6 {
                now / was
            } else {
                1.0
            };
            (by, b[k] - by * a[k])
        };
        let ((x, c), (y, d)) = (one(0), one(1));
        Motion::Box([x, y, c, d])
    }

    fn of(&self, p: P) -> P {
        match self {
            Motion::Similar([a, b, c, d]) => [a * p[0] - b * p[1] + c, b * p[0] + a * p[1] + d],
            Motion::Box([a, b, c, d]) => [a * p[0] + c, b * p[1] + d],
        }
    }

    /// How near (mm) a point it took along must be to the new outline to be on it, and one taken back to the old one: both are drawn as
    /// finely, also when one was made much larger.
    fn near(&self) -> [f64; 2] {
        let grows = match self {
            Motion::Similar([a, b, ..]) => a.hypot(*b),
            Motion::Box([a, b, ..]) => a.abs().max(b.abs()),
        };
        [grows, 1.0 / grows.max(1e-9)].map(|by| ON_MM * by.max(1.0))
    }

    fn back(&self, p: P) -> Option<P> {
        match self {
            Motion::Similar([a, b, c, d]) => {
                let (x, y, n) = (p[0] - c, p[1] - d, a * a + b * b);
                (n > 1e-9).then(|| [(a * x + b * y) / n, (a * y - b * x) / n])
            }
            Motion::Box([a, b, c, d]) => Some([(p[0] - c) / a, (p[1] - d) / b]),
        }
    }
}

/// Which stretches of the outline an edit made are in the place of which of the one it was given. The numbers of the nodes say it:
/// between two nodes that are still there, what the edit put is in the place of what was there, by share of length. The parts of it
/// that lie where they lay are the same ones, so a corner that was cut off changes the corner and not the sides beside it.
pub(crate) struct Stretches<'a> {
    old: Line<'a>,
    new: Line<'a>,
    turned: bool,
    /// Its maker made it again: a place keeps its share of the stretch between two nodes both have, wherever that lies now.
    by_share: bool,
    /// The nodes both have, in the order of the old outline: how far along each.
    both: Vec<(f64, f64)>,
    /// The only stretch when they have none, once that was asked.
    whole: OnceCell<Run>,
}

impl<'a> Stretches<'a> {
    pub(crate) fn new(old: &'a LoopData, new: &'a LoopData) -> Option<Self> {
        let to = Edges::of(new)?;
        let from = Edges::of(old)?;
        let nodes = match to.numbers.same_outline(from.numbers) {
            true => 0..to.nodes(),
            false => 0..0,
        };
        let by_number: HashMap<u32, usize> = nodes.map(|k| (to.numbers.at(k), k)).collect();
        let there: Vec<usize> = (0..from.nodes())
            .filter_map(|k| by_number.get(&from.numbers.at(k)).copied())
            .collect();
        let turned = match there.len() {
            // the order of three nodes says which way it runs
            3.. if old.closed() && new.closed() => {
                let n = to.nodes();
                let next = there.iter().cycle().skip(1);
                let steps: usize = (there.iter().zip(next)).map(|(a, b)| (b + n - a) % n).sum();
                steps > n
            }
            // (a closed outline of two that is opened at its second node begins with that one, turned round or not)
            2 if old.closed() != new.closed() => new.numbers().turned_from(old.numbers()),
            2.. if !old.closed() || !new.closed() => {
                let down = there.windows(2).filter(|w| w[1] < w[0]).count();
                2 * down > there.len() - 1
            }
            0 if old.closed() && new.closed() => twice_area(old) * twice_area(new) < 0.0,
            _ => new.numbers().turned_from(old.numbers()),
        };
        let out = Self::run_as(old, new, turned, &by_number)?;
        if !there.is_empty() || !old.closed() || !new.closed() {
            return Some(out);
        }
        // the area of an outline that crosses itself can be next to nothing, and its sign says nothing then
        let long = |of: &Self| of.whole.get_or_init(|| of.whole()).long(of);
        let had = long(&out);
        if 2.0 * had >= out.old.len {
            return Some(out);
        }
        let other = Self::run_as(old, new, !turned, &by_number)?;
        Some(if long(&other) > had { other } else { out })
    }

    /// `turned`: the old one is run through the other way.
    fn run_as(
        old: &'a LoopData,
        new: &'a LoopData,
        turned: bool,
        by_number: &HashMap<u32, usize>,
    ) -> Option<Self> {
        let (old, new) = (Line::of(old, turned)?, Line::of(new, false)?);
        let along = |n: &(u32, f64)| Some((n.1, new.nodes[*by_number.get(&n.0)?].1));
        let both = old.nodes.iter().filter_map(along).collect();
        let mut out = Self {
            old,
            new,
            turned,
            by_share: false,
            both: vec![],
            whole: OnceCell::new(),
        };
        out.both = out.in_order(both);
        let (was, now) = (out.old.e.numbers, out.new.e.numbers);
        let alike = out.old.closed() == out.new.closed();
        out.by_share = alike && !out.both.is_empty() && now.again_from(was);
        Some(out)
    }

    /// Those of `pairs`, which are in order along the old outline, that are in order on the new one.
    fn in_order(&self, pairs: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
        if !self.new.closed() {
            // opened: the part before the break comes after the part behind it
            return pairs;
        }
        let mut kept: Vec<(f64, f64)> = vec![];
        let mut gone = 0.0;
        for (s, t) in pairs {
            let Some(last) = kept.last() else {
                kept.push((s, t));
                continue;
            };
            let on = (t - last.1).rem_euclid(self.new.len.max(1e-9));
            if gone + on <= self.new.len + NO_LENGTH_MM {
                gone += on;
                kept.push((s, t));
            }
        }
        kept
    }

    /// Where `place` of the old outline is on the new one.
    pub(crate) fn now(&self, place: Place) -> Now {
        if let Some(p) = self.kept(place) {
            return Now::At(p);
        }
        let Some(s) = self.old.along(place, self.turned) else {
            return Now::Gone;
        };
        if self.both.is_empty() && self.old.closed() != self.new.closed() {
            let p = self.old.at(s);
            let still = Motion::Similar([1.0, 0.0, 0.0, 0.0]);
            let on = self.passes(&still, s, 0.0, self.new.len, p);
            return match on[..] {
                [] => Now::Gone,
                [t] => Now::At(self.new.place(t)),
                // it passes there more than once, and which of them it was is not known
                [t, ..] => Now::Moved(self.new.place(t)),
            };
        }
        if self.both.is_empty() {
            return (self.whole.get_or_init(|| self.whole())).now(self, s);
        }
        let run = self.run(s);
        match self.by_share {
            true => run.share(self, s),
            false => run.now(self, s),
        }
    }

    /// Where the new outline, on the stretch from `from` over `long`, passes `p` the way the old one does at `s`, where `to` took it.
    fn passes(&self, to: &Motion, s: f64, from: f64, long: f64, p: P) -> Vec<f64> {
        let (old, new) = (&self.old, &self.new);
        let way = |a: P, b: P| [b[0] - a[0], b[1] - a[1]];
        let was = way(to.of(old.at(s - ON_MM)), to.of(old.at(s + ON_MM)));
        let mut out = vec![];
        new.passes(from, long, p, to.near()[0], &mut out);
        out.retain(|t| {
            let now = way(new.at(t - ON_MM), new.at(t + ON_MM));
            was[0] * now[0] + was[1] * now[1] > 0.0
        });
        out
    }

    /// `place` on the edge between the same two nodes.
    fn kept(&self, place: Place) -> Option<Place> {
        let (old, new) = (&self.old.e, &self.new.e);
        let k = old
            .index(place.node)
            .filter(|_| new.numbers.same_outline(old.numbers))?;
        let end = old.numbers.at(old.next(k)?);
        let there = |from: u32, to: u32| {
            let k = new.index(from)?;
            (new.numbers.at(new.next(k)?) == to).then_some(())
        };
        match self.turned {
            true => there(end, place.node).map(|()| place.turned(end)),
            false => there(place.node, end).map(|()| place),
        }
    }

    /// The whole outline as one stretch, when no node is left: it stayed where it was, as when all corners are rounded, or its maker made
    /// it again in another size. Only the numbers can say that: most of a long plate lies where it lay in another size as well, and the
    /// sides of a short one whose corners are cut nearly fit the plate made shorter.
    fn whole(&self) -> Run {
        let (old, new) = (&self.old, &self.new);
        let run = |to: Motion| Run {
            from: 0.0,
            long: old.len,
            now: vec![Part {
                from: 0.0,
                long: new.len,
                ends: [false; 2],
            }],
            to: Some(to),
            is_same: OnceCell::new(),
        };
        let still = run(Motion::Similar([1.0, 0.0, 0.0, 0.0]));
        if !new.e.numbers.again_from(old.e.numbers) {
            return still;
        }
        let boxes = bbox(old.e.l).zip(bbox(new.e.l)).filter(|(a, b)| a != b);
        let sized = boxes.map(|(a, b)| run(Motion::stretched(a, b)));
        let least = still.long(self).max(SAME_OUTLINE * old.len);
        sized.filter(|r| r.long(self) > least).unwrap_or(still)
    }

    /// The stretch between two nodes still there that has the place `s` of the old outline.
    fn run(&self, s: f64) -> Run {
        let (old, new) = (&self.old, &self.new);
        let Some((&first, &last)) = self.both.first().zip(self.both.last()) else {
            return self.whole();
        };
        let i = self.both.iter().rposition(|b| b.0 <= s);
        let next = i.map_or(0, |i| i + 1);
        let (a, b) = match (i.map(|i| self.both[i]), self.both.get(next).copied()) {
            (Some(a), Some(b)) => (Some(a), Some(b)),
            (a, b) if old.closed() => {
                // over the first node of a closed outline
                let a = a.unwrap_or((last.0 - old.len, last.1));
                (Some(a), Some(b.unwrap_or((first.0 + old.len, first.1))))
            }
            ends => ends,
        };
        let from = a.map_or(0.0, |a| a.0);
        let long = b.map_or(old.len, |b| b.0) - from;
        let mut now = vec![];
        let mut part = |from: f64, to: f64, ends| {
            now.push(Part {
                from,
                long: (to - from).max(0.0),
                ends,
            });
        };
        match (a, b) {
            (Some(a), Some(b)) if new.closed() => {
                let mut on = (b.1 - a.1).rem_euclid(new.len.max(1e-9));
                if self.both.len() == 1 {
                    on = new.len;
                }
                part(a.1, a.1 + on, [true; 2]);
            }
            (Some(a), Some(b)) if a.1 <= b.1 && self.both.len() > 1 => part(a.1, b.1, [true; 2]),
            (Some(a), Some(b)) => {
                part(a.1, new.len, [true, false]);
                part(0.0, b.1, [false, true]);
            }
            // before the first or after the last of an open outline
            (Some(a), None) => {
                let on = if new.closed() {
                    first.1 + new.len
                } else {
                    new.len
                };
                part(a.1, on.max(a.1), [true, false]);
            }
            (None, Some(b)) => {
                let on = if new.closed() { last.1 - new.len } else { 0.0 };
                part(on.min(b.1), b.1, [false, true]);
            }
            (None, None) => {}
        }
        let ends = |line: &Line, a: Option<f64>, b: Option<f64>| {
            let (a, b) = (a.or(b), b.or(a));
            [a, b].map(|s| line.at(s.unwrap_or(0.0)))
        };
        let to = Motion::between(
            ends(old, a.map(|a| a.0), b.map(|b| b.0)),
            ends(new, a.map(|a| a.1), b.map(|b| b.1)),
        );
        Run {
            from,
            long,
            now,
            to,
            is_same: OnceCell::new(),
        }
    }
}

impl Run {
    /// The place `s` of the old outline at its share of this stretch.
    fn share(&self, of: &Stretches, s: f64) -> Now {
        let part = |p: &Part| {
            of.new
                .place(p.from + (s - self.from) / self.long.max(1e-9) * p.long)
        };
        self.now.first().map_or(Now::Gone, |p| Now::At(part(p)))
    }

    /// How much (mm) of it is on the new outline as it was.
    fn long(&self, of: &Stretches) -> f64 {
        self.is_same.get_or_init(|| self.same(of)).long
    }

    /// Where the place `s` of the old outline, on this stretch of it, is on the new one.
    fn now(&self, of: &Stretches, s: f64) -> Now {
        let same = &self.is_same.get_or_init(|| self.same(of)).places;
        let whole = self.now.len() == 1 && same.is_empty();
        if whole {
            // nothing of the outline is left: the same share of the way round
            let t = s / of.old.len.max(1e-9) * of.new.len;
            return Now::Moved(of.new.place(t));
        }
        let k = same.partition_point(|x| x.0 <= s);
        let before = k.checked_sub(1).map(|k| same[k]);
        let after = same.get(k).copied();
        let ((a, p, t), (b, q, u)) = match (before, after) {
            (Some(x), Some(y)) => (x, y),
            // round a closed outline of which no node is left, though some places are
            _ if self.now.len() == 1 && of.both.is_empty() && of.new.closed() => {
                let (first, last) = (same[0], same[same.len() - 1]);
                let x = before.unwrap_or((last.0 - of.old.len, last.1, last.2 - of.new.len));
                let y = after.unwrap_or((first.0 + of.old.len, first.1, first.2 + of.new.len));
                (x, y)
            }
            // at the end of what is left
            (Some(x), None) | (None, Some(x)) if (x.0 - s).abs() < NO_LENGTH_MM => (x, x),
            _ => return Now::Gone,
        };
        if p != q {
            return match () {
                () if s - a < NO_LENGTH_MM => Now::At(of.new.place(t)),
                () if b - s < NO_LENGTH_MM => Now::At(of.new.place(u)),
                () => Now::Gone,
            };
        }
        if u - t < NO_LENGTH_MM && b - a > NO_LENGTH_MM {
            return Now::Moved(of.new.place(t));
        }
        // where the outline goes on as it did, there
        let share = if b - a > 0.0 { (s - a) / (b - a) } else { 0.0 };
        let share = t + share * (u - t);
        if let Some(to) = &self.to {
            let p = to.of(of.old.at(s));
            let off = |x: &f64| (x - share).abs();
            let on = of.passes(to, s, t, u - t, p);
            let sure = on.len() == 1;
            if let Some(x) = on.into_iter().min_by(|a, b| off(a).total_cmp(&off(b))) {
                let x = of.new.place(x);
                return if sure { Now::At(x) } else { Now::Moved(x) };
            }
            // it still passes there, but not where the order of the two says
            if !of.passes(to, s, 0.0, of.new.len, p).is_empty() {
                return Now::Moved(of.new.place(share));
            }
        }
        // an outline with hardly anything of the old one is another one, which only touches it
        match of.both.is_empty() && self.long(of) < SAME_OUTLINE * of.old.len {
            true => Now::Moved(of.new.place(share)),
            false => Now::At(of.new.place(share)),
        }
    }
}

/// The nodes of `l` within the stretch from `from` over `long`, and the ends of an open outline there: how far along each. The node a
/// whole closed outline begins at is one of them.
fn inside<'a>(l: &'a Line, from: f64, long: f64) -> impl Iterator<Item = f64> + 'a {
    let end = from + long;
    let round = if l.closed() { l.len } else { 0.0 };
    let turns = if l.closed() { 0..3 } else { 1..2 };
    let nodes = turns.flat_map(move |k| {
        let by = f64::from(k - 1) * round;
        l.nodes.iter().map(move |n| n.1 + by)
    });
    let within = move |s: &f64| match l.closed() {
        true => *s > from + if long < l.len { 1e-9 } else { -1e-9 } && *s < end - 1e-9,
        false => *s >= from && *s <= end,
    };
    nodes.filter(within)
}

#[cfg(test)]
mod tests;
