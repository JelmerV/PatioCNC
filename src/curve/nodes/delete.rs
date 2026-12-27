//! Deleting nodes, with and without fitting what is left to the removed shape.
//!
//! - **With refit** ([`Contour::without_nodes_refit`]): the segments between two nodes that stay become one segment. Lines
//!   become a line and arcs of one circle an arc, as without refit. Anything else becomes one cubic: its end tangents are those
//!   of the removed run, its handle lengths a least squares fit to it, so a curve that was only split comes back as it was.
//!   It is an edit: how far the cubic lies from the removed shape is not claimed.
//! - **Without refit** ([`Contour::without_nodes`]): two cubics become the cubic with their outer handles, arcs of one circle
//!   an arc, and everything else a straight line.
//!
//! Deleting an end of an open contour takes its segment with it. A closed contour whose start is deleted starts at the next
//! node that stays. The nodes that stay keep their type.
use super::super::{
    arc_geom, dist, len, seg_deriv, seg_eval, sub, Contour, CurveError, Pt, Seg, CIRCLE_TOL_MM,
    MAX_BULGE, MIN_LEN_MM,
};
use super::{add, dot, scale, MIN_AREA_MM2};
use std::collections::BTreeSet;
use std::f64::consts::TAU;

/// Points on every removed segment that the fit measures at.
const SAMPLES: usize = 24;
/// Rounds of Newton steps that move the points' parameters to the nearest on the fitted cubic.
const ROUNDS: usize = 12;

impl Contour {
    /// The contour without the nodes of `nodes`, without a refit (see the module doc for how the segments on either side are
    /// joined). Refused when fewer than two nodes would be left, or a closed contour would enclose no area; all or nothing.
    pub fn without_nodes(&self, nodes: &BTreeSet<usize>) -> Result<Contour, CurveError> {
        let kept = self.kept_nodes(nodes)?;
        let mut c = self.clone();
        c.types.clear();
        // from the last, so the indices of those still to go stay put (node 0 of a closed contour goes last)
        for &n in nodes.iter().rev() {
            c.remove_node_unchecked(n);
        }
        self.checked_without(c, &kept)
    }

    /// The contour without the nodes of `nodes`, each gap between two nodes that stay filled by one segment fitted to what was
    /// there (see the module doc). Refused as [`Contour::without_nodes`].
    pub fn without_nodes_refit(&self, nodes: &BTreeSet<usize>) -> Result<Contour, CurveError> {
        let kept = self.kept_nodes(nodes)?;
        let count = self.segs.len();
        let start = self.node(kept[0]).unwrap_or(self.start);
        let mut c = Contour::of(start, Vec::with_capacity(kept.len()), self.closed);
        for (k, &from) in kept.iter().enumerate() {
            let to = match kept.get(k + 1) {
                Some(&n) => n,
                None if self.closed => kept[0] + count,
                None => break,
            };
            let run: Vec<(Pt, Seg)> = (from..to)
                .map(|i| (self.seg_from(i % count), self.segs[i % count]))
                .collect();
            let (first, last) = (from % count, (to - 1) % count);
            let ends = (self.tangent(first, 0.0), self.tangent(last, 1.0));
            c.segs.push(refit(&run, ends));
        }
        self.checked_without(c, &kept)
    }

    /// The nodes that stay when those of `nodes` go, in order; refused when one is not there or fewer than two would stay.
    fn kept_nodes(&self, nodes: &BTreeSet<usize>) -> Result<Vec<usize>, CurveError> {
        if nodes.iter().any(|&n| n >= self.node_count()) {
            return Err(CurveError::NoSuchSeg);
        }
        let kept: Vec<usize> = (0..self.node_count())
            .filter(|n| !nodes.contains(n))
            .collect();
        if kept.len() < 2 {
            return Err(CurveError::TooFewNodes);
        }
        Ok(kept)
    }

    /// `c`, this contour with only its nodes `kept`, with their types; refused when it is not valid.
    fn checked_without(&self, mut c: Contour, kept: &[usize]) -> Result<Contour, CurveError> {
        let stay = kept.iter().enumerate().map(|(new, &old)| (old, new));
        self.carry_types(&mut c, stay);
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

/// One segment for the run `run` (each segment with its start), which has the end tangents `ends`: see the module doc.
fn refit(run: &[(Pt, Seg)], ends: (Option<Pt>, Option<Pt>)) -> Seg {
    let (from, first) = run[0];
    if run.len() == 1 {
        return first;
    }
    let to = run[run.len() - 1].1.to();
    if run.iter().all(|(_, s)| matches!(s, Seg::Line { .. })) {
        return Seg::Line { to };
    }
    if run.iter().all(|(_, s)| matches!(s, Seg::Arc { .. })) {
        let one = run[1..].iter().fold(first, |a, (_, s)| joined(from, &a, s));
        if matches!(one, Seg::Arc { .. }) {
            return one;
        }
    }
    match ends {
        (Some(d0), Some(d3)) => fit_cubic(run, d0, d3),
        _ => Seg::Line { to },
    }
}

/// The cubic from the start of `run` to its end with the end tangents `d0` and `d3` and the handle lengths that fit it best.
fn fit_cubic(run: &[(Pt, Seg)], d0: Pt, d3: Pt) -> Seg {
    let (p0, p3) = (run[0].0, run[run.len() - 1].1.to());
    let mut lengths = Vec::with_capacity(run.len());
    let mut points: Vec<(usize, f64, Pt)> = Vec::with_capacity(run.len() * SAMPLES);
    for (i, (from, s)) in run.iter().enumerate() {
        let (mut l, mut last) = (0.0, *from);
        for k in 1..=SAMPLES {
            let t = k as f64 / SAMPLES as f64;
            let p = seg_eval(*from, s, t);
            l += dist(last, p);
            last = p;
            points.push((i, t, p));
        }
        lengths.push(l.max(MIN_LEN_MM));
    }
    points.pop(); // the end itself
    let places: Vec<Pt> = points.iter().map(|p| p.2).collect();
    let total: f64 = lengths.iter().sum();
    let cubic = |a: f64, b: f64| Seg::Cubic {
        c1: add(p0, scale(d0, a)),
        c2: add(p3, scale(d3, -b)),
        to: p3,
    };
    // two first guesses of each point's parameter: by length along the run, and as if the run were one split cubic, whose
    // handles at a split are as long as the parameter spans beside it
    let mut spans = vec![1.0f64];
    for w in run.windows(2) {
        let (before, after) = (speed(w[0].0, &w[0].1, 1.0), speed(w[1].0, &w[1].1, 0.0));
        let last = spans[spans.len() - 1];
        let next = last * after / before.max(MIN_LEN_MM);
        spans.push(next.clamp(last * 1e-3, last * 1e3));
    }
    let least = total * 1e-3;
    let mut best = (f64::INFINITY, total / 3.0, total / 3.0);
    for widths in [&lengths, &spans] {
        let whole: f64 = widths.iter().sum();
        let starts: Vec<f64> = widths
            .iter()
            .scan(0.0, |at, w| Some(std::mem::replace(at, *at + w)))
            .collect();
        let mut us: Vec<f64> = points
            .iter()
            .map(|&(i, t, _)| (starts[i] + widths[i] * t) / whole)
            .collect();
        for _ in 0..ROUNDS {
            let (a, b) = handle_lengths([p0, p3], [d0, d3], least, &places, &us);
            let s = cubic(a, b);
            for (u, &(_, _, p)) in us.iter_mut().zip(&points) {
                *u = nearer(p0, &s, p, *u);
            }
            let err: f64 = (us.iter().zip(&points))
                .map(|(&u, &(_, _, p))| {
                    let d = sub(seg_eval(p0, &s, u), p);
                    dot(d, d)
                })
                .sum();
            if err < best.0 {
                best = (err, a, b);
            }
        }
    }
    cubic(best.1, best.2)
}

/// How fast `s` runs at `t` (mm per unit of its parameter).
fn speed(from: Pt, s: &Seg, t: f64) -> f64 {
    len(seg_deriv(from, s, t)).max(MIN_LEN_MM)
}

/// The lengths of the two handles along `d0` and against `d3`, neither below `least`, that bring the cubic at the parameters
/// `us` nearest to `points` (least squares).
pub(in crate::curve) fn handle_lengths(
    [p0, p3]: [Pt; 2],
    [d0, d3]: [Pt; 2],
    least: f64,
    points: &[Pt],
    us: &[f64],
) -> (f64, f64) {
    let (mut aa, mut ab, mut bb, mut ra, mut rb) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (&u, &p) in us.iter().zip(points) {
        let v = 1.0 - u;
        let (b0, b1, b2, b3) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
        let fixed = add(scale(p0, b0 + b1), scale(p3, b2 + b3));
        let (r, a, b) = (sub(p, fixed), scale(d0, b1), scale(d3, -b2));
        aa += dot(a, a);
        ab += dot(a, b);
        bb += dot(b, b);
        ra += dot(a, r);
        rb += dot(b, r);
    }
    let det = aa * bb - ab * ab;
    let (a, b) = if det > 1e-12 * aa * bb {
        ((ra * bb - rb * ab) / det, (rb * aa - ra * ab) / det)
    } else {
        // both handles on the chord: the least lengths that fit are equal
        let l = (ra + rb) / (aa + 2.0 * ab + bb).max(f64::MIN_POSITIVE);
        (l, l)
    };
    if a < least {
        (least, ((rb - least * ab) / bb).max(least))
    } else if b < least {
        (((ra - least * ab) / aa).max(least), least)
    } else {
        (a, b)
    }
}

/// One Newton step from `u` towards the parameter of the cubic `s` nearest to `p`, kept in [0, 1].
pub(in crate::curve) fn nearer(from: Pt, s: &Seg, p: Pt, u: f64) -> f64 {
    let Seg::Cubic { c1, c2, to } = *s else {
        return u;
    };
    let q = sub(seg_eval(from, s, u), p);
    let d = seg_deriv(from, s, u);
    let e = |a: Pt, b: Pt, c: Pt| add(sub(a, scale(b, 2.0)), c);
    let dd = add(
        scale(e(from, c1, c2), 6.0 * (1.0 - u)),
        scale(e(c1, c2, to), 6.0 * u),
    );
    let slope = dot(d, d) + dot(q, dd);
    if slope <= 0.0 {
        return u;
    }
    (u - dot(q, d) / slope).clamp(0.0, 1.0)
}
