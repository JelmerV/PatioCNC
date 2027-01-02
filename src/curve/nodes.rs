//! Node editing on a contour (native curves CV2d, increment 2; curves everywhere AC1b): the nearest point (where a click
//! splits a segment), moving several nodes at once, changing the kind of the segments at selected nodes and an arc's radius;
//! what a node's type means and does ([`types`]), what a drag of a handle, a node with Shift or a segment does ([`gestures`]),
//! deleting nodes ([`delete`]) and taking a contour apart or joining two ([`parts`]). Each returns a new validated contour and leaves `self` as it is.
//!
//! **Segment kinds** change on every segment that touches a selected node ([`Contour::segs_at`]). An arc that becomes
//! cubics is approximated within the tolerance given (the GUI passes the source share of the job accuracy,
//! `commands::curves::arc_to_cubic_tolerance`), and the largest deviation is returned so that it can be said.
mod delete;
mod gestures;
mod parts;
mod types;

pub(super) use delete::{handle_lengths, nearer};
pub use parts::{Edited, JoinEnds, Joined, Moves};
pub use types::{NodeType, SMOOTH_TOL};

use super::{arc_geom, cross, dist, len, seg_eval, sub, Contour, CurveError, Pt, Remap, Seg};
use super::{MAX_BULGE, MIN_BULGE};
use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

/// The smallest area (mm²) a closed contour keeps after a node edit (as a closed pen shape, `pen::MIN_AREA_MM2`).
pub const MIN_AREA_MM2: f64 = super::pen::MIN_AREA_MM2;

/// The point of a contour nearest a given point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    /// The segment it is on.
    pub seg: usize,
    /// Its parameter on the segment, in [0, 1] (`Contour::eval`'s).
    pub t: f64,
    pub point: Pt,
    /// Its distance from the given point (mm).
    pub dist: f64,
}

/// A handle at a node: the cubic segment it belongs to and where it is.
pub type NodeHandle = (usize, Pt);

/// The kind a segment is changed to by [`Contour::with_seg_kinds`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegType {
    Line,
    /// An arc: from a cubic, the arc through its ends and its middle; when its middle lies on its chord (an S-shaped
    /// cubic), the arc through its ends and its point farthest from the chord (the first of equals); from a line, or a
    /// cubic that is straight, a quarter circle turning counter-clockwise; an arc stays as it is.
    Arc,
    /// A cubic: a line becomes the same straight cubic; an arc becomes cubics within the tolerance, at least one per
    /// quarter turn (more when the tolerance asks for it), with nodes between them.
    Cubic,
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: Pt, k: f64) -> Pt {
    [a[0] * k, a[1] * k]
}

fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The nearest point to `p` on one segment from `from`: its parameter and the point.
pub(super) fn nearest_on(from: Pt, s: &Seg, p: Pt) -> (f64, Pt) {
    match *s {
        Seg::Line { to } => {
            let d = sub(to, from);
            let t = (dot(sub(p, from), d) / dot(d, d)).clamp(0.0, 1.0);
            (t, seg_eval(from, s, t))
        }
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            let ang = (p[1] - g.center[1]).atan2(p[0] - g.center[0]);
            // how far round from the start, in the arc's own direction
            let turned = if g.sweep > 0.0 {
                (ang - g.a0).rem_euclid(TAU)
            } else {
                (g.a0 - ang).rem_euclid(TAU)
            };
            let t = turned / g.sweep.abs();
            if t <= 1.0 {
                return (t, seg_eval(from, s, t));
            }
            // past the end: the nearer end
            if dist(p, from) <= dist(p, to) {
                (0.0, from)
            } else {
                (1.0, to)
            }
        }
        Seg::Cubic { c1, c2, to } => {
            // the chords of short pieces, then Newton steps in each piece that may come nearer than the best: where a curve
            // crosses itself or turns back, the nearest chord can be on the other branch
            const N: usize = 64;
            let at: [Pt; N + 1] = std::array::from_fn(|k| seg_eval(from, s, k as f64 / N as f64));
            let best = (at.iter().map(|q| dist(*q, p))).fold(f64::INFINITY, f64::min);
            // how far a piece can be off its chord
            let bend = |a: Pt, b: Pt, c: Pt| dist(add(a, c), scale(b, 2.0));
            let off = 0.75 * bend(from, c1, c2).max(bend(c1, c2, to)) / (N * N) as f64;
            let mut best = (0.0, from, best + off + 1e-9);
            for k in 0..N {
                let (a, d) = (at[k], sub(at[k + 1], at[k]));
                let t = (dot(sub(p, a), d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
                if dist(add(a, scale(d, t)), p) - off > best.2 {
                    continue;
                }
                let (t, q) = nearest_from(from, s, p, (k as f64 + t) / N as f64, 1.0 / N as f64);
                let d = dist(q, p);
                if d < best.2 {
                    best = (t, q, d);
                }
            }
            (best.0, best.1)
        }
    }
}

/// Newton steps on (B(t) - p) · B'(t) from `t`, kept within `reach` of it and inside [0, 1], while they come nearer to `p`: the
/// parameter and the point.
pub(super) fn nearest_from(from: Pt, s: &Seg, p: Pt, mut t: f64, reach: f64) -> (f64, Pt) {
    let (low, high) = ((t - reach).max(0.0), (t + reach).min(1.0));
    for _ in 0..8 {
        let q = sub(seg_eval(from, s, t), p);
        let d1 = super::seg_deriv(from, s, t);
        let h = 1e-6;
        let (a, b) = ((t - h).max(0.0), (t + h).min(1.0));
        let d2 = sub(super::seg_deriv(from, s, b), super::seg_deriv(from, s, a));
        let f = dot(q, d1);
        let df = dot(d1, d1) + dot(q, scale(d2, 1.0 / (b - a)));
        // downhill, and half as far until it is: beside a handle that lies on its node a full step can go too far, or uphill
        let mut step = if df > 1e-18 {
            -f / df
        } else {
            -f.signum() * reach / 2.0
        };
        let next = (0..12).find_map(|_| {
            let next = (t + step).clamp(low, high);
            step /= 2.0;
            (dist(seg_eval(from, s, next), p) <= len(q)).then_some(next)
        });
        let Some(next) = next.filter(|next| *next != t) else {
            break;
        };
        t = next;
    }
    (t, seg_eval(from, s, t))
}

/// The bulge of the arc from `a` through `m` to `b`, when the three points make a valid arc within [`MAX_ABS_MM`].
pub(super) fn bulge_through(a: Pt, m: Pt, b: Pt) -> Option<f64> {
    let (ma, mb) = (sub(a, m), sub(b, m));
    if len(ma) < 1e-9 || len(mb) < 1e-9 {
        return None;
    }
    // the angle at m is π minus half the sweep; m right of a → b is a counter-clockwise arc
    let at_m = cross(ma, mb).abs().atan2(dot(ma, mb));
    let k = ((PI - at_m) / 2.0).tan();
    let bulge = -cross(sub(b, a), sub(m, a)).signum() * k;
    if !(bulge.is_finite() && bulge.abs() > MIN_BULGE && bulge.abs() <= MAX_BULGE) {
        return None;
    }
    let g = arc_geom(a, b, bulge);
    let reach = g.center[0].abs().max(g.center[1].abs()) + g.radius;
    (reach.is_finite() && reach <= super::MAX_ABS_MM).then_some(bulge)
}

/// The point of a cubic from `from` farthest from its chord (of 64 samples, the first of equals), when it is off the chord
/// by more than a micrometre: `None` for a straight cubic.
fn farthest_from_chord(from: Pt, s: &Seg) -> Option<Pt> {
    let to = s.to();
    let d = sub(to, from);
    let l = len(d);
    if l < super::MIN_LEN_MM {
        return None;
    }
    let off = |p: Pt| cross(d, sub(p, from)).abs() / l;
    let (p, o) = (1..64).map(|k| seg_eval(from, s, k as f64 / 64.0)).fold(
        ([0.0, 0.0], 0.0_f64),
        |best, p| {
            if off(p) > best.1 + 1e-12 {
                (p, off(p))
            } else {
                best
            }
        },
    );
    (o > 1e-3).then_some(p)
}

/// How far `p` is at least from the cubic `s`: from the box of its points. 0 for a line or an arc, which cost little to measure.
pub(super) fn box_distance(from: Pt, s: &Seg, p: Pt) -> f64 {
    let Seg::Cubic { c1, c2, to } = *s else {
        return 0.0;
    };
    let side = |k: usize, of: fn(f64, f64) -> f64| of(of(from[k], c1[k]), of(c2[k], to[k]));
    let (low, high) = (f64::min, f64::max);
    off_box(
        &[side(0, low), side(1, low), side(0, high), side(1, high)],
        p,
    )
}

/// How far `p` is from the box `b` (`[x0, y0, x1, y1]`), 0 inside it.
pub(super) fn off_box(b: &[f64; 4], p: Pt) -> f64 {
    let out = |k: usize| (b[k] - p[k]).max(p[k] - b[k + 2]).max(0.0);
    out(0).hypot(out(1))
}

impl Contour {
    /// The point of the contour nearest `p` (`None` for a contour with no segments). On a tie the earlier segment wins.
    pub fn nearest(&self, p: Pt) -> Option<Nearest> {
        let mut best: Option<Nearest> = None;
        // a cubic lies in the box of its four points: in a long contour most are farther than the nearest node
        let nodes = self.segs.iter().map(|s| dist(s.to(), p));
        let node = nodes.fold(f64::INFINITY, f64::min) + 1e-9;
        for (i, s) in self.segs.iter().enumerate() {
            if box_distance(self.seg_from(i), s, p) > node {
                continue;
            }
            let (t, point) = nearest_on(self.seg_from(i), s, p);
            let d = dist(point, p);
            if best.is_none_or(|b| d < b.dist) {
                best = Some(Nearest {
                    seg: i,
                    t,
                    point,
                    dist: d,
                });
            }
        }
        best
    }

    /// The segment that ends at node `n` and the one that starts there (a closed contour wraps round at node 0).
    pub fn segs_of_node(&self, n: usize) -> (Option<usize>, Option<usize>) {
        if n >= self.node_count() {
            return (None, None);
        }
        let last = self.segs.len().checked_sub(1);
        let ending = if n == 0 {
            last.filter(|_| self.closed)
        } else {
            Some(n - 1)
        };
        (ending, (n < self.segs.len()).then_some(n))
    }

    /// The node segment `i` ends at.
    pub(super) fn node_after(&self, i: usize) -> usize {
        (i + 1) % self.node_count().max(1)
    }

    /// The segments that touch a node of `nodes`, in order, each once.
    pub fn segs_at(&self, nodes: &BTreeSet<usize>) -> Vec<usize> {
        let mut out: BTreeSet<usize> = BTreeSet::new();
        for &n in nodes {
            let (a, b) = self.segs_of_node(n);
            out.extend(a);
            out.extend(b);
        }
        out.into_iter().collect()
    }

    /// The handles at node `n`: the incoming one (the `c2` of the cubic ending there) and the outgoing one (the `c1` of the
    /// cubic starting there), each with its segment.
    pub fn handles_at(&self, n: usize) -> (Option<NodeHandle>, Option<NodeHandle>) {
        let (a, b) = self.segs_of_node(n);
        let inc = a.and_then(|i| match self.segs[i] {
            Seg::Cubic { c2, .. } => Some((i, c2)),
            _ => None,
        });
        let out = b.and_then(|i| match self.segs[i] {
            Seg::Cubic { c1, .. } => Some((i, c1)),
            _ => None,
        });
        (inc, out)
    }

    /// The nodes of `nodes` all moved by `d` (each with its handles, as [`Contour::with_node`]). A node stored smooth beside
    /// a line or an arc that turns with the move keeps its handle on that segment's tangent.
    pub fn with_nodes_moved(&self, nodes: &BTreeSet<usize>, d: Pt) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        for &n in nodes {
            let p = c.node(n).ok_or(CurveError::NoSuchSeg)?;
            // moved one by one, a shared segment may be degenerate between two moves: checked once at the end
            c.move_node_unchecked(n, add(p, d));
        }
        c.follow_tangents(self);
        c.validate()?;
        Ok(c)
    }

    /// [`Contour::with_node`] in place without the check.
    pub(super) fn move_node_unchecked(&mut self, n: usize, to: Pt) {
        let Some(from) = self.node(n) else { return };
        let d = sub(to, from);
        let (ending, starting) = self.segs_of_node(n);
        if n == 0 {
            self.start = to;
        }
        if let Some(i) = ending {
            self.segs[i].set_to(to);
            if let Seg::Cubic { c2, .. } = &mut self.segs[i] {
                *c2 = add(*c2, d);
            }
        }
        if let Some(i) = starting {
            if let Seg::Cubic { c1, .. } = &mut self.segs[i] {
                *c1 = add(*c1, d);
            }
        }
    }

    /// The segments touching a node of `nodes` changed to `kind` ([`SegType`]), where each old node went (an arc that
    /// becomes several cubics adds nodes), and, when an arc became cubics, the farthest (mm) they lie from it: never more
    /// than `tol_mm`. The nodes at a segment that became a line or an arc are what the geometry then says; the others keep
    /// their type. Refused, changing nothing, when a result is not valid or a closed contour would enclose no area.
    pub fn with_seg_kinds(
        &self,
        nodes: &BTreeSet<usize>,
        kind: SegType,
        tol_mm: f64,
    ) -> Result<(Contour, Remap, Option<f64>), CurveError> {
        let mut c = self.clone();
        let mut arc_err: Option<f64> = None;
        let mut added = vec![0usize; self.segs.len()];
        let mut reread: BTreeSet<usize> = BTreeSet::new();
        for i in self.segs_at(nodes).into_iter().rev() {
            let from = self.seg_from(i);
            let seg = self.segs[i];
            let to = seg.to();
            let pieces: Vec<Seg> = match (kind, seg) {
                (SegType::Line, _) => vec![Seg::Line { to }],
                (SegType::Arc, Seg::Arc { .. }) | (SegType::Cubic, Seg::Cubic { .. }) => vec![seg],
                (SegType::Arc, _) => {
                    let mid = seg_eval(from, &seg, 0.5);
                    let bulge = bulge_through(from, mid, to)
                        .or_else(|| bulge_through(from, farthest_from_chord(from, &seg)?, to))
                        .unwrap_or((PI / 8.0).tan());
                    vec![Seg::Arc { to, bulge }]
                }
                (SegType::Cubic, Seg::Line { .. }) => {
                    let d = sub(to, from);
                    vec![Seg::Cubic {
                        c1: add(from, scale(d, 1.0 / 3.0)),
                        c2: add(from, scale(d, 2.0 / 3.0)),
                        to,
                    }]
                }
                (SegType::Cubic, Seg::Arc { bulge, .. }) => {
                    let (pieces, err) = super::arc_to_cubics(from, to, bulge, tol_mm)?;
                    arc_err = Some(arc_err.map_or(err, |e| e.max(err)));
                    pieces
                }
            };
            added[i] = pieces.len() - 1;
            if kind != SegType::Cubic && pieces != [seg] {
                reread.extend([i, self.node_after(i)]);
            }
            c.segs.splice(i..=i, pieces);
        }
        // a node after segment j moves up by the nodes added in segments before it
        let mut shift = 0;
        let mut map = Vec::with_capacity(self.node_count());
        for k in 0..self.node_count() {
            map.push(k + shift);
            shift += added.get(k).copied().unwrap_or(0);
        }
        let keep = map.iter().copied().enumerate();
        self.carry_numbers(&mut c, keep.clone());
        self.carry_types(&mut c, keep.filter(|(k, _)| !reread.contains(k)));
        c.validate()?;
        if c.closed && c.signed_area().abs() < MIN_AREA_MM2 {
            return Err(CurveError::NoArea);
        }
        Ok((c, Remap { nodes: map }, arc_err))
    }

    /// Arc segment `i` with radius `r` (mm): the same ends, turning the same way, and still the short or the long way round.
    /// Refused for another kind of segment ([`CurveError::NoSuchSeg`]) or a radius under half the chord
    /// ([`CurveError::RadiusTooSmall`]).
    pub fn with_arc_radius(&self, i: usize, r: f64) -> Result<Contour, CurveError> {
        let Some(&Seg::Arc { to, bulge }) = self.segs.get(i) else {
            return Err(CurveError::NoSuchSeg);
        };
        let chord = dist(self.seg_from(i), to);
        if !r.is_finite() || r < chord / 2.0 {
            return Err(CurveError::RadiusTooSmall);
        }
        let minor = 2.0 * (chord / (2.0 * r)).min(1.0).asin();
        let sweep = if bulge.abs() <= 1.0 {
            minor
        } else {
            TAU - minor
        };
        let mut c = self.clone();
        c.segs[i] = Seg::Arc {
            to,
            bulge: bulge.signum() * (sweep / 4.0).tan(),
        };
        c.follow_tangents(self);
        c.validate()?;
        Ok(c)
    }
}
