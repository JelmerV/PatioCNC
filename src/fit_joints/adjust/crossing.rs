//! The whole-outline check after regeneration: a refitted contour must not cross itself, and a part's holes must stay
//! inside its outline and clear of each other.
//!
//! `regen` only looks at neighbours (a segment that flips or collapses, parallel neighbours). A move can still push a
//! line through a far part of its contour (a finger edge deeper than its plate is high) or a hole through the outline or
//! into another hole (a mortise wider than the web beside it). Here the rings of one part are tested together: every pair
//! of edges that is not a pair of neighbours on one ring must stay apart, touching included (a web of no width is no
//! web), and a hole must lie inside the outline and outside the other holes.
//!
//! The test is exact (integers, on the micrometre points) and prunes by bounding box: the edges are sorted along the axis
//! on which they overlap least and only edges that overlap there are compared, so an ordinary outline costs a sort and a
//! few comparisons per edge. Measured (release build, `tests::cost`): a ring of 4 000 points in about 0.08 ms, a comb of
//! 2 000 teeth (8 002 points) in about 0.4 ms. Only a drawing whose edges all overlap on both axes (a dense spiral) is
//! quadratic.
use super::super::parts::Part;
use super::super::segments::Contour;
use std::collections::{BTreeMap, BTreeSet};

type Pt = [i64; 2];

/// A closed polyline of a part with, for each of its points, the index of that point in the contour it came from.
pub(crate) struct Ring {
    pub pts: Vec<Pt>,
    pub from: Vec<usize>,
    /// Changed in this round: only pairs with a changed ring are tested.
    pub changed: bool,
}

impl Ring {
    /// The points that are left of a regenerated contour (`None`: cut away), without repeats.
    pub fn new(pts: impl Iterator<Item = Option<Pt>>, changed: bool) -> Ring {
        let mut r = Ring {
            pts: vec![],
            from: vec![],
            changed,
        };
        for (i, p) in pts.enumerate() {
            let Some(p) = p else { continue };
            if r.pts.last() != Some(&p) {
                r.pts.push(p);
                r.from.push(i);
            }
        }
        while r.pts.len() > 1 && r.pts.first() == r.pts.last() {
            r.pts.pop();
            r.from.pop();
        }
        r
    }

    fn bbox(&self) -> [i64; 4] {
        super::super::segments::bbox(&self.pts)
    }
}

/// Where two rings of a part are in each other's way: the rings (indices into the slice given, equal for a ring that
/// crosses itself) and, for crossing edges, the contour point each edge starts at; `None` when one ring lies wholly on
/// the wrong side of the other (a hole outside the outline or inside another hole).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Hit {
    pub a: usize,
    pub b: usize,
    pub at: Option<(usize, usize)>,
}

struct Edge {
    ring: usize,
    /// Index of the edge's first point in its ring.
    i: usize,
    p: Pt,
    q: Pt,
}

fn orient(a: Pt, b: Pt, c: Pt) -> i128 {
    let (ux, uy) = ((b[0] - a[0]) as i128, (b[1] - a[1]) as i128);
    let (vx, vy) = ((c[0] - a[0]) as i128, (c[1] - a[1]) as i128);
    (ux * vy - uy * vx).signum()
}

/// Whether `c`, on the line through `a` and `b`, lies between them.
fn between(a: Pt, b: Pt, c: Pt) -> bool {
    c[0] >= a[0].min(b[0])
        && c[0] <= a[0].max(b[0])
        && c[1] >= a[1].min(b[1])
        && c[1] <= a[1].max(b[1])
}

/// Whether two edges share a point (crossing, touching or overlapping).
fn meet(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let (o1, o2, o3, o4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    (o1 * o2 < 0 && o3 * o4 < 0)
        || (o1 == 0 && between(a, b, c))
        || (o2 == 0 && between(a, b, d))
        || (o3 == 0 && between(c, d, a))
        || (o4 == 0 && between(c, d, b))
}

/// Even-odd point in polygon, exact; a point on the boundary may fall either way.
fn inside(ring: &[Pt], p: Pt) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            // p is left of the edge where it crosses p's height
            let (lo, hi) = if a[1] < b[1] { (a, b) } else { (b, a) };
            if orient(lo, hi, p) > 0 {
                inside = !inside;
            }
        }
    }
    inside
}

fn overlap(a: [i64; 4], b: [i64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// Every place where the rings of one part (the outline first, then its holes) are in each other's way, for the pairs
/// with a changed ring.
pub(crate) fn hits(rings: &[Ring]) -> BTreeSet<Hit> {
    let mut out = BTreeSet::new();
    let boxes: Vec<[i64; 4]> = rings.iter().map(Ring::bbox).collect();
    let near_changed = |b: [i64; 4]| {
        rings
            .iter()
            .zip(&boxes)
            .any(|(r, c)| r.changed && overlap(b, *c))
    };
    let mut edges: Vec<Edge> = vec![];
    for (ri, r) in rings.iter().enumerate() {
        let n = r.pts.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let (p, q) = (r.pts[i], r.pts[(i + 1) % n]);
            // an unchanged ring only matters where a changed one can reach it
            let b = [
                p[0].min(q[0]),
                p[1].min(q[1]),
                p[0].max(q[0]),
                p[1].max(q[1]),
            ];
            if r.changed || near_changed(b) {
                edges.push(Edge { ring: ri, i, p, q });
            }
        }
    }
    // sweep along the axis on which the edges overlap least: the one where they are shortest for the room there is
    let span = |ax: usize| {
        let lo = edges
            .iter()
            .map(|e| e.p[ax].min(e.q[ax]))
            .min()
            .unwrap_or(0);
        let hi = edges
            .iter()
            .map(|e| e.p[ax].max(e.q[ax]))
            .max()
            .unwrap_or(0);
        let sum: i128 = edges
            .iter()
            .map(|e| (e.p[ax] - e.q[ax]).abs() as i128)
            .sum();
        (sum, ((hi - lo) as i128).max(1))
    };
    let ((sx, rx), (sy, ry)) = (span(0), span(1));
    let ax = if sx * ry <= sy * rx { 0 } else { 1 };
    let (lo, hi) = (
        |e: &Edge| e.p[ax].min(e.q[ax]),
        |e: &Edge| e.p[ax].max(e.q[ax]),
    );
    edges.sort_by_key(|e| (lo(e), e.ring, e.i));
    let ay = 1 - ax;
    for (k, e) in edges.iter().enumerate() {
        let (top, e_lo, e_hi) = (hi(e), e.p[ay].min(e.q[ay]), e.p[ay].max(e.q[ay]));
        for f in edges[k + 1..].iter().take_while(|f| lo(f) <= top) {
            if f.p[ay].min(f.q[ay]) > e_hi || f.p[ay].max(f.q[ay]) < e_lo {
                continue;
            }
            if e.ring == f.ring {
                let n = rings[e.ring].pts.len();
                let d = e.i.abs_diff(f.i);
                if d <= 1 || d == n - 1 {
                    continue; // the same edge or neighbours, which share their corner
                }
            } else if !(rings[e.ring].changed || rings[f.ring].changed) {
                continue;
            }
            if meet(e.p, e.q, f.p, f.q) {
                let (x, y) = if (e.ring, e.i) <= (f.ring, f.i) {
                    (e, f)
                } else {
                    (f, e)
                };
                out.insert(Hit {
                    a: x.ring,
                    b: y.ring,
                    at: Some((rings[x.ring].from[x.i], rings[y.ring].from[y.i])),
                });
            }
        }
    }
    // rings that do not touch can still be on the wrong side of each other
    let crossing: BTreeSet<(usize, usize)> = out.iter().map(|h| (h.a, h.b)).collect();
    for b in 1..rings.len() {
        let Some(&p) = rings[b].pts.first() else {
            continue;
        };
        for a in 0..b {
            if !(rings[a].changed || rings[b].changed) || crossing.contains(&(a, b)) {
                continue;
            }
            let wrong = if a == 0 {
                rings[0].pts.len() >= 3 && !inside(&rings[0].pts, p)
            } else {
                overlap(boxes[a], boxes[b])
                    && (inside(&rings[a].pts, p)
                        || rings[a]
                            .pts
                            .first()
                            .is_some_and(|q| inside(&rings[b].pts, *q)))
            };
            if wrong {
                out.insert(Hit { a, b, at: None });
            }
        }
    }
    out
}

/// The segment of a contour that holds the edge starting at point `i`.
fn seg_at(c: &Contour, i: usize) -> usize {
    match c.segs.partition_point(|s| s.first <= i) {
        0 => c.segs.len().saturating_sub(1), // before the first segment's start: the last one, which wraps round
        k => k - 1,
    }
}

/// A contour in the way after a round's moves: part, contour and the segments where (none: the whole contour).
pub(crate) type Where = (usize, usize, Vec<usize>);

/// What is in the way after a round's moves (`result`: the regenerated contours by part and contour): for each place,
/// the one or two contours that meet there. Only parts with a changed contour are looked at, and a pair of contours that
/// was in each other's way as drawn is passed over: the fit made nothing worse there that this check could tell.
pub(crate) fn offending(
    parts: &[Part],
    result: &BTreeMap<(usize, usize), Vec<Option<Pt>>>,
) -> Vec<Vec<Where>> {
    let mut out = vec![];
    let changed_parts: BTreeSet<usize> = result
        .iter()
        .filter(|(&(pi, ci), pts)| {
            parts
                .get(pi)
                .and_then(|p| p.contours.get(ci))
                .is_some_and(|c| !pts.iter().zip(&c.pts).all(|(a, b)| *a == Some(*b)))
        })
        .map(|(&(pi, _), _)| pi)
        .collect();
    for pi in changed_parts {
        let part = &parts[pi];
        let rings: Vec<Ring> = part
            .contours
            .iter()
            .enumerate()
            .map(|(ci, c)| match result.get(&(pi, ci)) {
                Some(pts) if !pts.iter().zip(&c.pts).all(|(a, b)| *a == Some(*b)) => {
                    Ring::new(pts.iter().copied(), true)
                }
                _ => Ring::new(c.pts.iter().map(|p| Some(*p)), false),
            })
            .collect();
        let found = hits(&rings);
        if found.is_empty() {
            continue;
        }
        let drawn: Vec<Ring> = part
            .contours
            .iter()
            .map(|c| Ring::new(c.pts.iter().map(|p| Some(*p)), true))
            .collect();
        let before: BTreeSet<(usize, usize)> = hits(&drawn).iter().map(|h| (h.a, h.b)).collect();
        for h in found.iter().filter(|h| !before.contains(&(h.a, h.b))) {
            let segs = |ci: usize, i: Option<usize>| -> Where {
                (
                    pi,
                    ci,
                    i.map(|i| vec![seg_at(&part.contours[ci], i)])
                        .unwrap_or_default(),
                )
            };
            let mut place = vec![segs(h.a, h.at.map(|x| x.0))];
            if h.b != h.a || h.at.is_some() {
                place.push(segs(h.b, h.at.map(|x| x.1)));
            }
            out.push(place);
        }
    }
    out
}

#[cfg(test)]
mod tests;
