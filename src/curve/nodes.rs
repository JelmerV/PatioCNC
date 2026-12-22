//! Node editing on a contour (native curves CV2d, increment 2): the nearest point (where a click splits a segment), moving
//! several nodes at once, dragging a handle of a smooth node, deleting nodes, changing the kind of the segments at selected
//! nodes and an arc's radius. Each returns a new validated contour and leaves `self` as it is.
//!
//! The rules, so that an edit is predictable:
//! - **Smooth or corner** is read from the geometry, never stored: a node is smooth when the handles of the two cubics that
//!   meet there point in opposite directions within [`SMOOTH_TOL`] ([`Contour::is_smooth`]). Dragging one handle of a smooth
//!   node turns the other with it, keeping that one's length ([`Contour::with_handle_smooth`]); a corner's other handle stays.
//!   Make smooth aligns a node's handles ([`Contour::with_node_smooth`]); Make corner is the GUI's session state, after which
//!   one handle drag moves that handle alone (`Contour::with_handle`), as the maintainer decided on 20 December 2026.
//! - **Deleting** a node joins the segments on either side into one ([`Contour::without_nodes`]): two cubics become one
//!   cubic with the outer handles, two arcs of one circle turning the same way become that arc, anything else a line. An open
//!   contour's end node takes its segment with it. A contour keeps two nodes, and a closed one an area
//!   ([`CurveError::TooFewNodes`], [`CurveError::NoArea`]).
//! - **Segment kinds** change on every segment that touches a selected node ([`Contour::segs_at`]). An arc that becomes
//!   cubics is approximated within the tolerance given (the GUI passes the source share of the job accuracy,
//!   `commands::curves::arc_to_cubic_tolerance`), and the largest deviation is returned so that it can be said.
use super::{arc_geom, cross, dist, len, seg_eval, sub, Contour, CurveError, Pt, Remap, Seg};
use super::{CIRCLE_TOL_MM, MAX_BULGE, MIN_BULGE};
use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

/// How far from opposite (radians, as the sine of the angle) two handles may point and still make a smooth node: about
/// half a degree, so a node read from a file written to six decimals is smooth when it was drawn so.
pub const SMOOTH_TOL: f64 = 0.01;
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
fn nearest_on(from: Pt, s: &Seg, p: Pt) -> (f64, Pt) {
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
        Seg::Cubic { .. } => {
            // the best of dense samples, then Newton steps on (B(t) - p) · B'(t) kept inside [0, 1]
            const N: usize = 64;
            let mut best = (0.0, f64::INFINITY);
            for k in 0..=N {
                let t = k as f64 / N as f64;
                let d = dist(seg_eval(from, s, t), p);
                if d < best.1 {
                    best = (t, d);
                }
            }
            let mut t = best.0;
            for _ in 0..8 {
                let q = sub(seg_eval(from, s, t), p);
                let d1 = super::seg_deriv(from, s, t);
                let h = 1e-6;
                let d2 = scale(
                    sub(
                        super::seg_deriv(from, s, (t + h).min(1.0)),
                        super::seg_deriv(from, s, (t - h).max(0.0)),
                    ),
                    1.0 / ((t + h).min(1.0) - (t - h).max(0.0)),
                );
                let f = dot(q, d1);
                let df = dot(d1, d1) + dot(q, d2);
                if df.abs() < 1e-18 {
                    break;
                }
                let next = (t - f / df).clamp(0.0, 1.0);
                if dist(seg_eval(from, s, next), p) > dist(seg_eval(from, s, t), p) {
                    break;
                }
                t = next;
            }
            (t, seg_eval(from, s, t))
        }
    }
}

/// The segment that joins `a` (from `from`) and `b` (from `a`'s end) when the node between them goes.
fn joined(from: Pt, a: &Seg, b: &Seg) -> Seg {
    let mid = a.to();
    let to = b.to();
    match (*a, *b) {
        (Seg::Cubic { c1, .. }, Seg::Cubic { c2, .. }) => Seg::Cubic { c1, c2, to },
        (Seg::Arc { bulge: b1, .. }, Seg::Arc { bulge: b2, .. }) => {
            let (g1, g2) = (arc_geom(from, mid, b1), arc_geom(mid, to, b2));
            let sweep = g1.sweep + g2.sweep;
            let bulge = (sweep / 4.0).tan();
            let one_circle = dist(g1.center, g2.center) <= CIRCLE_TOL_MM
                && (g1.radius - g2.radius).abs() <= CIRCLE_TOL_MM
                && g1.sweep * g2.sweep > 0.0
                && sweep.abs() < TAU
                && bulge.abs() <= MAX_BULGE;
            if one_circle {
                Seg::Arc { to, bulge }
            } else {
                Seg::Line { to }
            }
        }
        _ => Seg::Line { to },
    }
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

impl Contour {
    /// The point of the contour nearest `p` (`None` for a contour with no segments). On a tie the earlier segment wins.
    pub fn nearest(&self, p: Pt) -> Option<Nearest> {
        let mut best: Option<Nearest> = None;
        for (i, s) in self.segs.iter().enumerate() {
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

    /// Whether node `n` is smooth: two cubics meet there with handles, off the node, pointing in opposite directions within
    /// [`SMOOTH_TOL`].
    pub fn is_smooth(&self, n: usize) -> bool {
        let (Some(p), (Some((_, hi)), Some((_, ho)))) = (self.node(n), self.handles_at(n)) else {
            return false;
        };
        let (a, b) = (sub(hi, p), sub(ho, p));
        let (la, lb) = (len(a), len(b));
        if la < super::MIN_LEN_MM || lb < super::MIN_LEN_MM {
            return false;
        }
        (cross(a, b) / (la * lb)).abs() <= SMOOTH_TOL && dot(a, b) < 0.0
    }

    /// Whether node `n` is already smooth as `with_node_smooth` defines it: either [`Contour::is_smooth`] (two cubics),
    /// or one cubic whose handle off the node already aligns with the adjacent line or arc's tangent within [`SMOOTH_TOL`].
    pub fn is_tangent_smooth(&self, n: usize) -> bool {
        if self.is_smooth(n) {
            return true;
        }
        let (Some(p), (Some(a), Some(b))) = (self.node(n), self.segs_of_node(n)) else {
            return false;
        };
        let (inc, out) = self.handles_at(n);
        let (h, dir) = match (inc, out) {
            (None, Some((_, ho))) => match self.tangent(a, 1.0) {
                Some(t) => (sub(ho, p), t),
                None => return false,
            },
            (Some((_, hi)), None) => match self.tangent(b, 0.0) {
                Some(t) => (sub(hi, p), scale(t, -1.0)),
                None => return false,
            },
            _ => return false,
        };
        let lh = len(h);
        if lh < super::MIN_LEN_MM {
            return false;
        }
        (cross(h, dir) / lh).abs() <= SMOOTH_TOL && dot(h, dir) > 0.0
    }

    /// Cubic segment `i`'s handle `h` moved to `to`; when its node is smooth ([`Contour::is_smooth`]) the other handle there
    /// turns to point the opposite way, keeping its length. A handle moved onto its node leaves the other where it is.
    pub fn with_handle_smooth(
        &self,
        i: usize,
        h: super::Handle,
        to: Pt,
    ) -> Result<Contour, CurveError> {
        let mut c = self.with_handle(i, h, to)?;
        let n = match h {
            super::Handle::Start => i,
            super::Handle::End => (i + 1) % self.node_count().max(1),
        };
        if !self.is_smooth(n) {
            return Ok(c);
        }
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let d = sub(to, p);
        if len(d) < super::MIN_LEN_MM {
            return Ok(c);
        }
        let (inc, out) = self.handles_at(n);
        let (other_seg, other) = match h {
            super::Handle::Start => inc,
            super::Handle::End => out,
        }
        .ok_or(CurveError::NoSuchSeg)?;
        let keep = dist(other, p);
        let placed = add(p, scale(d, -keep / len(d)));
        c = c.with_handle(
            other_seg,
            match h {
                super::Handle::Start => super::Handle::End,
                super::Handle::End => super::Handle::Start,
            },
            placed,
        )?;
        Ok(c)
    }

    /// Node `n` made smooth ("Make smooth"): its two handles collinear through the node, each keeping its own length. With
    /// a cubic on both sides the direction halves the angle between the outgoing handle and the incoming one turned round; a
    /// handle on its node takes a third of its segment's chord as its length and the other handle's direction (with both on
    /// the node, the direction from the node before to the node after). With a line or an arc on one side, the cubic's
    /// handle follows that segment's tangent, so the curve leaves it without a kink. A node that is smooth already comes
    /// back aligned exactly. Refused for an end of an open contour ([`CurveError::EndNode`]), a node with no cubic at it
    /// ([`CurveError::NoHandle`]) and a node whose direction is not defined ([`CurveError::NoDirection`]).
    pub fn with_node_smooth(&self, n: usize) -> Result<Contour, CurveError> {
        let p = self.node(n).ok_or(CurveError::NoSuchSeg)?;
        let (Some(a), Some(b)) = self.segs_of_node(n) else {
            return Err(CurveError::EndNode);
        };
        let (prev, next) = (self.seg_from(a), self.segs[b].to());
        let (inc, out) = self.handles_at(n);
        if inc.is_none() && out.is_none() {
            return Err(CurveError::NoHandle);
        }
        let usable = |h: Option<NodeHandle>| {
            h.map(|(_, q)| sub(q, p))
                .filter(|v| len(*v) >= super::MIN_LEN_MM)
        };
        let (ui, uo) = (usable(inc), usable(out));
        let dir = match (inc, out) {
            // a line or an arc on one side: its tangent at the node
            (None, _) => self.tangent(a, 1.0),
            (_, None) => self.tangent(b, 0.0),
            _ => {
                let both = match (ui, uo) {
                    (Some(i), Some(o)) => {
                        let v = sub(super::unit(o), super::unit(i));
                        (len(v) > 1e-9).then_some(v)
                    }
                    (None, Some(o)) => Some(o),
                    (Some(i), None) => Some(scale(i, -1.0)),
                    (None, None) => None,
                };
                both.or_else(|| {
                    let v = sub(next, prev);
                    (len(v) >= super::MIN_LEN_MM).then_some(v)
                })
                .map(super::unit)
            }
        }
        .ok_or(CurveError::NoDirection)?;
        let mut c = self.clone();
        if let Some((i, q)) = inc {
            let l = if len(sub(q, p)) >= super::MIN_LEN_MM {
                dist(q, p)
            } else {
                dist(prev, p) / 3.0
            };
            if let Seg::Cubic { c2, .. } = &mut c.segs[i] {
                *c2 = add(p, scale(dir, -l));
            }
        }
        if let Some((i, q)) = out {
            let l = if len(sub(q, p)) >= super::MIN_LEN_MM {
                dist(q, p)
            } else {
                dist(next, p) / 3.0
            };
            if let Seg::Cubic { c1, .. } = &mut c.segs[i] {
                *c1 = add(p, scale(dir, l));
            }
        }
        c.validate()?;
        Ok(c)
    }

    /// The nodes of `nodes` all moved by `d` (each with its handles, as [`Contour::with_node`]).
    pub fn with_nodes_moved(&self, nodes: &BTreeSet<usize>, d: Pt) -> Result<Contour, CurveError> {
        let mut c = self.clone();
        for &n in nodes {
            let p = c.node(n).ok_or(CurveError::NoSuchSeg)?;
            // moved one by one, a shared segment may be degenerate between two moves: checked once at the end
            c.move_node_unchecked(n, add(p, d));
        }
        c.validate()?;
        Ok(c)
    }

    /// [`Contour::with_node`] in place without the check.
    fn move_node_unchecked(&mut self, n: usize, to: Pt) {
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

    /// The contour without the nodes of `nodes` (see the module doc for how the segments on either side are joined).
    /// Refused when fewer than two nodes would be left, or a closed contour would enclose no area; all or nothing.
    pub fn without_nodes(&self, nodes: &BTreeSet<usize>) -> Result<Contour, CurveError> {
        if nodes.iter().any(|&n| n >= self.node_count()) {
            return Err(CurveError::NoSuchSeg);
        }
        if self.node_count().saturating_sub(nodes.len()) < 2 {
            return Err(CurveError::TooFewNodes);
        }
        let mut c = self.clone();
        // from the last, so the indices of those still to go stay put (node 0 of a closed contour goes last)
        for &n in nodes.iter().rev() {
            c.remove_node_unchecked(n);
        }
        c.validate()?;
        if c.closed && c.signed_area().abs() < MIN_AREA_MM2 {
            return Err(CurveError::NoArea);
        }
        Ok(c)
    }

    /// One node gone in place (unchecked; the contour has at least three nodes, or two and it is open).
    fn remove_node_unchecked(&mut self, n: usize) {
        let last = self.segs.len() - 1;
        if !self.closed {
            if n == 0 {
                self.start = self.segs[0].to();
                self.segs.remove(0);
            } else if n == self.segs.len() {
                self.segs.pop();
            } else {
                let j = joined(self.seg_from(n - 1), &self.segs[n - 1], &self.segs[n]);
                self.segs[n - 1] = j;
                self.segs.remove(n);
            }
            return;
        }
        if n == 0 {
            // the last segment and the first join; the contour now starts at node 1
            let j = joined(self.seg_from(last), &self.segs[last], &self.segs[0]);
            self.start = self.segs[0].to();
            self.segs[last] = j;
            self.segs.remove(0);
        } else {
            let j = joined(self.seg_from(n - 1), &self.segs[n - 1], &self.segs[n]);
            self.segs[n - 1] = j;
            self.segs.remove(n);
        }
    }

    /// The segments touching a node of `nodes` changed to `kind` ([`SegType`]), where each old node went (an arc that
    /// becomes several cubics adds nodes), and, when an arc became cubics, the farthest (mm) they lie from it: never more
    /// than `tol_mm`. Refused, changing nothing, when a result is not valid or a closed contour would enclose no area.
    pub fn with_seg_kinds(
        &self,
        nodes: &BTreeSet<usize>,
        kind: SegType,
        tol_mm: f64,
    ) -> Result<(Contour, Remap, Option<f64>), CurveError> {
        let mut c = self.clone();
        let mut arc_err: Option<f64> = None;
        let mut added = vec![0usize; self.segs.len()];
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
            c.segs.splice(i..=i, pieces);
        }
        c.validate()?;
        if c.closed && c.signed_area().abs() < MIN_AREA_MM2 {
            return Err(CurveError::NoArea);
        }
        // a node after segment j moves up by the nodes added in segments before it
        let mut shift = 0;
        let mut map = Vec::with_capacity(self.node_count());
        for k in 0..self.node_count() {
            map.push(k + shift);
            shift += added.get(k).copied().unwrap_or(0);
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
        c.validate()?;
        Ok(c)
    }
}
