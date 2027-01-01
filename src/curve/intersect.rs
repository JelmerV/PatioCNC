//! Where curves meet (curves everywhere plan, AC1a): every crossing of two segments, of two contours and of a contour
//! with itself, as parameters on both sides.
//!
//! - Lines and arcs are solved in closed form (`closed`). Where that says they meet but can't place it within the
//!   tolerance, the pair is searched as one with a cubic is: rounding never drops a meeting without a word. A cubic that
//!   lies on one line (its four control points within an eighth of the tolerance of it) is read as that line, in the
//!   pieces between its turning points.
//! - A pair with a real cubic is solved by subdivision (`general`): a pair of pieces is dropped only when their chord
//!   segments are farther apart than both pieces' proven distance from their chords plus the tolerance, so no meeting
//!   is lost, and each one left is refined to the tolerance or cut further.
//!
//! What is reported ([`Meet`]):
//! - `Cross`: the curves meet and their tangents there differ by more than [`TANGENT_TOL`].
//! - `Touch`: they meet (come within the tolerance of each other) with parallel tangents. Whether one changes sides is
//!   not decided. Two crossings so close that the curves stay within the tolerance between them are one touch.
//! - `OverlapStart`, `OverlapEnd`: the two ends, in the first curve's direction, of a stretch the curves share: lines
//!   on one line, arcs of one circle, or cubics that are pieces of one cubic. Curves that merely run within the tolerance
//!   of each other for a while without being one line, circle or cubic give a touch, or [`CrossError::TooMuchWork`]. Two
//!   cubics that take much work and stay within 1e-6 mm of each other along a stretch share it: its two ends are that near both.
//!
//! A reported point lies within the tolerance of both curves at the parameters given: [`HIT_TOL_MM`], or 64 ε times the
//! largest coordinate when that is more (beyond about 70 m). A parameter whose point is within the tolerance of its
//! segment's end is that end exactly (0 or 1). Work is bounded by [`CrossLimits`] and can be cancelled: running out is
//! an error, never a missing crossing.
use super::*;

mod closed;
#[cfg(test)]
pub(crate) mod flat_tests;
mod general;
#[cfg(test)]
mod tests;

/// How near (mm) two curves must come to meet, and how near a reported point is to both.
pub const HIT_TOL_MM: f64 = 1e-9;
/// The sine of the angle between two tangents at or below which they count as parallel (a touch, not a crossing).
pub const TANGENT_TOL: f64 = 1e-6;
/// How often (in tested pairs of pieces) the cancellation callback is polled.
const POLL_EVERY: usize = 256;

/// What two curves do where they meet (see the module doc).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meet {
    Cross,
    Touch,
    OverlapStart,
    OverlapEnd,
}

/// A meeting of two segments: the point and the parameter on each, in [0, 1].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub p: Pt,
    pub ta: f64,
    pub tb: f64,
    pub kind: Meet,
}

/// A place on a contour: the segment and the parameter on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    pub seg: usize,
    pub t: f64,
}

/// A meeting of two contours, or of a contour with itself (then `a` is the earlier place).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub p: Pt,
    pub a: Along,
    pub b: Along,
    pub kind: Meet,
}

/// Resource limits for one search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CrossLimits {
    /// Most pairs of pieces tested in total.
    pub max_work: usize,
}

impl Default for CrossLimits {
    fn default() -> Self {
        CrossLimits {
            max_work: 2_000_000,
        }
    }
}

/// Why a search gave no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossError {
    Curve(CurveError),
    /// More pairs of pieces than [`CrossLimits::max_work`].
    TooMuchWork,
    Cancelled,
}

impl std::fmt::Display for CrossError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CrossError::Curve(e) => e.fmt(f),
            CrossError::TooMuchWork => {
                write!(
                    f,
                    "finding where the curves meet needs more work than the limit allows"
                )
            }
            CrossError::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for CrossError {}

impl From<CurveError> for CrossError {
    fn from(e: CurveError) -> Self {
        CrossError::Curve(e)
    }
}

/// The tolerance and the work counter of one search.
struct Ctx<'a> {
    tol: f64,
    work: usize,
    max_work: usize,
    cancel: &'a dyn Fn() -> bool,
}

impl Ctx<'_> {
    /// Count one tested pair of pieces.
    fn tick(&mut self) -> Result<(), CrossError> {
        self.work += 1;
        if self.work > self.max_work {
            return Err(CrossError::TooMuchWork);
        }
        if self.work.is_multiple_of(POLL_EVERY) && (self.cancel)() {
            return Err(CrossError::Cancelled);
        }
        Ok(())
    }
}

/// The tolerance for geometry whose largest coordinate is `scale`.
fn tol_for(scale: f64) -> f64 {
    HIT_TOL_MM.max(64.0 * f64::EPSILON * scale)
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Pt, k: f64) -> Pt {
    [a[0] * k, a[1] * k]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// One segment in the search's own frame (its origin near the geometry, so that far coordinates cost no digits).
#[derive(Clone, Copy, Debug)]
enum Geo {
    Line {
        a: Pt,
        b: Pt,
    },
    Arc {
        a: Pt,
        b: Pt,
        c: Pt,
        r: f64,
        a0: f64,
        sweep: f64,
        bulge: f64,
    },
    Cubic {
        p: [Pt; 4],
    },
}

impl Geo {
    fn of(from: Pt, s: &Seg, origin: Pt) -> Geo {
        let a = sub(from, origin);
        match *s {
            Seg::Line { to } => Geo::Line {
                a,
                b: sub(to, origin),
            },
            Seg::Arc { to, bulge } => {
                let b = sub(to, origin);
                let g = arc_geom(a, b, bulge);
                Geo::Arc {
                    a,
                    b,
                    c: g.center,
                    r: g.radius,
                    a0: g.a0,
                    sweep: g.sweep,
                    bulge,
                }
            }
            Seg::Cubic { c1, c2, to } => Geo::Cubic {
                p: [a, sub(c1, origin), sub(c2, origin), sub(to, origin)],
            },
        }
    }

    fn start(&self) -> Pt {
        match *self {
            Geo::Line { a, .. } | Geo::Arc { a, .. } => a,
            Geo::Cubic { p } => p[0],
        }
    }

    fn end(&self) -> Pt {
        match *self {
            Geo::Line { b, .. } | Geo::Arc { b, .. } => b,
            Geo::Cubic { p } => p[3],
        }
    }

    /// The point at `t` in [0, 1]; the ends are the stored ends exactly. An arc's is found from its chord, not from its centre: that of a
    /// flat arc is far away, and its rounding would show.
    fn eval(&self, t: f64) -> Pt {
        if t <= 0.0 {
            return self.start();
        }
        if t >= 1.0 {
            return self.end();
        }
        match *self {
            Geo::Line { a, b } => lerp(a, b, t),
            Geo::Arc {
                a, b, sweep, bulge, ..
            } => {
                // from -1 at its start to 1 at its end; along the chord and, to its left, off it
                let v = (0.5 * sweep * (t - 0.5)).tan() / bulge;
                let (d, k) = (sub(b, a), bulge * bulge);
                let w = 1.0 + k * v * v;
                let (x, y) = (
                    0.5 * (1.0 + v * (1.0 + k) / w),
                    0.5 * bulge * (v * v - 1.0) / w,
                );
                [a[0] + d[0] * x - d[1] * y, a[1] + d[1] * x + d[0] * y]
            }
            Geo::Cubic { p } => {
                let u = 1.0 - t;
                let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                [
                    b0 * p[0][0] + b1 * p[1][0] + b2 * p[2][0] + b3 * p[3][0],
                    b0 * p[0][1] + b1 * p[1][1] + b2 * p[2][1] + b3 * p[3][1],
                ]
            }
        }
    }

    /// The derivative with respect to the parameter at `t`.
    fn deriv(&self, t: f64) -> Pt {
        match *self {
            Geo::Line { a, b } => sub(b, a),
            Geo::Arc { r, a0, sweep, .. } => {
                let ang = a0 + sweep * t;
                let k = r * sweep;
                [-k * ang.sin(), k * ang.cos()]
            }
            Geo::Cubic { p } => {
                let u = 1.0 - t;
                let (d0, d1, d2) = (sub(p[1], p[0]), sub(p[2], p[1]), sub(p[3], p[2]));
                let (b0, b1, b2) = (3.0 * u * u, 6.0 * u * t, 3.0 * t * t);
                [
                    b0 * d0[0] + b1 * d1[0] + b2 * d2[0],
                    b0 * d0[1] + b1 * d1[1] + b2 * d2[1],
                ]
            }
        }
    }

    /// The largest coordinate the arithmetic on this segment touches (an arc's whole circle).
    fn reach(&self) -> f64 {
        let m = |p: Pt| p[0].abs().max(p[1].abs());
        match *self {
            Geo::Line { a, b } => m(a).max(m(b)),
            Geo::Arc { c, r, .. } => m(c) + r,
            Geo::Cubic { p } => p.iter().map(|&q| m(q)).fold(0.0, f64::max),
        }
    }

    /// Axis-aligned bounds `[min_x, min_y, max_x, max_y]` (a cubic's are those of its control points).
    fn bounds(&self) -> [f64; 4] {
        let mut b = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        let mut put = |p: Pt| {
            b = [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ];
        };
        match *self {
            Geo::Line { a, b } => {
                put(a);
                put(b);
            }
            Geo::Arc { a, b, c, r, .. } => {
                put(a);
                put(b);
                for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                    let q = [c[0] + r * dx, c[1] + r * dy];
                    if closed::arc_param(self, q, 0.0).is_some() {
                        put(q);
                    }
                }
            }
            Geo::Cubic { p } => p.iter().for_each(|&q| put(q)),
        }
        b
    }
}

/// A meeting as the solvers find it: in the search's frame, with how far apart the two curves are there.
#[derive(Clone, Copy, Debug)]
struct Raw {
    p: Pt,
    ta: f64,
    tb: f64,
    kind: Meet,
    resid: f64,
}

impl Raw {
    /// The meeting of `ga` at `ta` and `gb` at `tb`, of `kind`: the point halfway between the two.
    fn at(ga: &Geo, gb: &Geo, ta: f64, tb: f64, kind: Meet) -> Raw {
        let (pa, pb) = (ga.eval(ta), gb.eval(tb));
        Raw {
            p: lerp(pa, pb, 0.5),
            ta,
            tb,
            kind,
            resid: dist(pa, pb),
        }
    }
}

/// `Cross` or `Touch` by the tangents of the two curves at their parameters.
fn kind_at(ga: &Geo, gb: &Geo, ta: f64, tb: f64) -> Meet {
    let (da, db) = (ga.deriv(ta), gb.deriv(tb));
    let (la, lb) = (len(da), len(db));
    if la <= 0.0 || lb <= 0.0 || cross(da, db).abs() <= TANGENT_TOL * la * lb {
        Meet::Touch
    } else {
        Meet::Cross
    }
}

/// Every meeting of two segments in the search's frame: solved, snapped to the ends, and sorted along `ga`.
fn pair_hits(ga: &Geo, gb: &Geo, ctx: &mut Ctx) -> Result<Vec<Raw>, CrossError> {
    use closed::{Found, Shape};
    let mut out = Vec::new();
    // what the closed form says of its answer, when there is one
    let mut solved = Some(Found::All);
    let mut both = |f: Found| solved = solved.map(|s| s.and(f));
    match (closed::shape(ga, ctx.tol), closed::shape(gb, ctx.tol)) {
        (Shape::Lines(la), Shape::Lines(lb)) => {
            for pa in &la {
                for pb in &lb {
                    ctx.tick()?;
                    both(closed::line_line(ga, gb, pa, pb, ctx.tol, &mut out));
                }
            }
        }
        (Shape::Lines(la), Shape::Arc) => {
            for pa in &la {
                ctx.tick()?;
                both(closed::line_arc(ga, gb, pa, false, ctx.tol, &mut out));
            }
        }
        (Shape::Arc, Shape::Lines(lb)) => {
            for pb in &lb {
                ctx.tick()?;
                both(closed::line_arc(gb, ga, pb, true, ctx.tol, &mut out));
            }
        }
        (Shape::Arc, Shape::Arc) => {
            ctx.tick()?;
            both(closed::arc_arc(ga, gb, ctx.tol, &mut out));
        }
        (Shape::Cubic, Shape::Cubic) => {
            solved = None;
            general::cubic_cubic(ga, gb, ctx, &mut out)?;
        }
        _ => {
            solved = None;
            general::hits(ga, gb, [0.0, 1.0], [0.0, 1.0], ctx, &mut out)?;
        }
    }
    if solved == Some(Found::Unsure) {
        // rounding is in the way: searched, which drops nothing it has not shown to be apart
        out.clear();
        general::hits(ga, gb, [0.0, 1.0], [0.0, 1.0], ctx, &mut out)?;
    }
    if solved.is_some() {
        closed::ends(ga, gb, ctx.tol, &mut out);
    }
    let arcs = [ga, gb]
        .into_iter()
        .filter(|g| matches!(g, Geo::Arc { .. }));
    let shared = (arcs.count() > 0 && solved.is_some())
        .then(|| closed::stretch(ga, gb, ctx.tol))
        .flatten();
    if let Some([lo, hi]) = shared.filter(|_| out.iter().all(|h| h.kind != Meet::OverlapStart)) {
        let (b0, b1) = (lo.1.min(hi.1), lo.1.max(hi.1));
        out.retain(|h| h.ta < lo.0 || h.ta > hi.0 || h.tb < b0 || h.tb > b1);
        out.push(Raw::at(ga, gb, lo.0, lo.1, Meet::OverlapStart));
        out.push(Raw::at(ga, gb, hi.0, hi.1, Meet::OverlapEnd));
    }
    Ok(finish(ga, gb, out, ctx.tol))
}

/// Every meeting of a segment with itself: the loop of a cubic, or the stretch a cubic on one line runs over twice.
fn own_hits(g: &Geo, ctx: &mut Ctx) -> Result<Vec<Raw>, CrossError> {
    let mut out = Vec::new();
    match closed::shape(g, ctx.tol) {
        closed::Shape::Lines(l) => {
            for (i, pa) in l.iter().enumerate() {
                for pb in &l[i + 1..] {
                    ctx.tick()?;
                    // (two runs along one line: in closed form at all times)
                    if closed::line_line(g, g, pa, pb, ctx.tol, &mut out) == closed::Found::Unsure {
                        return Err(CrossError::TooMuchWork);
                    }
                }
            }
        }
        closed::Shape::Cubic => {
            ctx.tick()?;
            general::cubic_loop(g, ctx.tol, &mut out);
        }
        closed::Shape::Arc => {}
    }
    // a fold's own tip is where its two runs part, not a meeting
    out.retain(|h| !(matches!(h.kind, Meet::Cross | Meet::Touch) && h.ta == h.tb));
    Ok(finish(g, g, out, ctx.tol))
}

/// Snap parameters to the ends they are at, merge the meetings that are one, and sort along the first curve.
fn finish(ga: &Geo, gb: &Geo, mut raw: Vec<Raw>, tol: f64) -> Vec<Raw> {
    for h in &mut raw {
        for (g, t) in [(ga, &mut h.ta), (gb, &mut h.tb)] {
            if dist(h.p, g.start()) <= tol && *t <= 0.5 {
                *t = 0.0;
            } else if dist(h.p, g.end()) <= tol && *t >= 0.5 {
                *t = 1.0;
            }
        }
    }
    let ends: Vec<Raw> = raw
        .iter()
        .copied()
        .filter(|h| matches!(h.kind, Meet::OverlapStart | Meet::OverlapEnd))
        .collect();
    let mut kept: Vec<Raw> = Vec::new();
    for h in raw {
        if matches!(h.kind, Meet::OverlapStart | Meet::OverlapEnd) {
            kept.push(h);
            continue;
        }
        // the end of a shared stretch is not also a touch
        if ends.iter().any(|e| same_place(ga, gb, e, &h, tol)) {
            continue;
        }
        match kept
            .iter_mut()
            .find(|k| matches!(k.kind, Meet::Cross | Meet::Touch) && same_place(ga, gb, k, &h, tol))
        {
            Some(k) => {
                // two solutions of one meeting are that meeting; two meetings the curves stay together between are a touch
                let one = dist(k.p, h.p) <= 2.0 * tol;
                let kind = if one && (k.kind == Meet::Cross || h.kind == Meet::Cross) {
                    Meet::Cross
                } else {
                    Meet::Touch
                };
                if h.resid < k.resid {
                    *k = h;
                }
                k.kind = kind;
            }
            None => kept.push(h),
        }
    }
    kept.sort_by(|x, y| x.ta.total_cmp(&y.ta).then(x.tb.total_cmp(&y.tb)));
    kept
}

/// Whether two meetings are one: between them the curves stay together, each within the tolerance of the other.
fn same_place(ga: &Geo, gb: &Geo, x: &Raw, y: &Raw, tol: f64) -> bool {
    let (a0, a1) = (x.ta.min(y.ta), x.ta.max(y.ta));
    let (b0, b1) = (x.tb.min(y.tb), x.tb.max(y.tb));
    [0.25, 0.5, 0.75].iter().all(|k| {
        let (qa, qb) = (ga.eval(a0 + (a1 - a0) * k), gb.eval(b0 + (b1 - b0) * k));
        general::nearest_in(gb, qa, b0, b1).1 <= tol && general::nearest_in(ga, qb, a0, a1).1 <= tol
    })
}

fn public(h: &Raw, origin: Pt) -> Hit {
    Hit {
        p: add(h.p, origin),
        ta: h.ta,
        tb: h.tb,
        kind: h.kind,
    }
}

fn check_seg(from: Pt, s: &Seg) -> Result<(), CurveError> {
    Contour::of(from, vec![*s], false).validate()
}

/// Every meeting of the segment `a` from `a_from` with the segment `b` from `b_from`, sorted along `a` (see the module
/// doc). Both segments are validated first.
pub fn seg_crossings(
    a_from: Pt,
    a: &Seg,
    b_from: Pt,
    b: &Seg,
    limits: CrossLimits,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<Hit>, CrossError> {
    check_seg(a_from, a)?;
    check_seg(b_from, b)?;
    let (ga, gb) = (Geo::of(a_from, a, a_from), Geo::of(b_from, b, a_from));
    let scale = Geo::of(a_from, a, [0.0, 0.0])
        .reach()
        .max(Geo::of(b_from, b, [0.0, 0.0]).reach());
    let mut ctx = Ctx {
        tol: tol_for(scale),
        work: 0,
        max_work: limits.max_work,
        cancel,
    };
    let hits = pair_hits(&ga, &gb, &mut ctx)?;
    Ok(hits.iter().map(|h| public(h, a_from)).collect())
}

/// The segments of a contour in the frame of `origin`, with their bounds grown by `tol`.
fn geos(c: &Contour, origin: Pt, tol: f64) -> Vec<(Geo, [f64; 4])> {
    c.segs
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let g = Geo::of(c.seg_from(i), s, origin);
            let b = g.bounds();
            (g, [b[0] - tol, b[1] - tol, b[2] + tol, b[3] + tol])
        })
        .collect()
}

fn reach_of(c: &Contour) -> f64 {
    c.segs
        .iter()
        .enumerate()
        .map(|(i, s)| Geo::of(c.seg_from(i), s, [0.0, 0.0]).reach())
        .fold(0.0, f64::max)
}

fn boxes_meet(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// The segments by their left edge, each with the farthest right that it or one before it goes: those that can reach a box are one run.
fn by_left_edge(g: &[(Geo, [f64; 4])]) -> Vec<(usize, f64)> {
    let mut order: Vec<usize> = (0..g.len()).collect();
    order.sort_by(|&x, &y| g[x].1[0].total_cmp(&g[y].1[0]));
    let mut right = f64::NEG_INFINITY;
    let with_right = order.into_iter().map(|j| {
        right = right.max(g[j].1[2]);
        (j, right)
    });
    with_right.collect()
}

/// The segments of [`by_left_edge`] that can reach the box `b`, from left to right.
fn beside<'a>(
    order: &'a [(usize, f64)],
    g: &[(Geo, [f64; 4])],
    b: &[f64; 4],
) -> impl Iterator<Item = usize> + 'a {
    let to = order.partition_point(|x| g[x.0].1[0] <= b[2]);
    let from = order.partition_point(|x| x.1 < b[0]);
    order[from.min(to)..to].iter().map(|x| x.0)
}

/// The place `(seg, t)` with the end of a segment written as the start of the next one, so that a node has one name.
fn place(c: &Contour, seg: usize, t: f64) -> Along {
    if t >= 1.0 {
        if seg + 1 < c.segs.len() {
            return Along {
                seg: seg + 1,
                t: 0.0,
            };
        }
        if c.closed {
            return Along { seg: 0, t: 0.0 };
        }
    }
    Along { seg, t }
}

/// Sort, and keep one of the crossings and touches that are at one place on both contours (a node meets as the end of one
/// segment and the start of the next, and then rounding can name the place on the other contour a little differently).
fn tidy(mut v: Vec<Crossing>, tol: f64) -> Vec<Crossing> {
    let key = |c: &Crossing| (c.a.seg, c.a.t, c.b.seg, c.b.t);
    v.sort_by(|x, y| {
        let (kx, ky) = (key(x), key(y));
        kx.0.cmp(&ky.0)
            .then(kx.1.total_cmp(&ky.1))
            .then(kx.2.cmp(&ky.2))
            .then(kx.3.total_cmp(&ky.3))
    });
    let close = |x: &Along, y: &Along| x.seg == y.seg && (x.t - y.t).abs() <= 1e-6;
    let mut out: Vec<Crossing> = Vec::new();
    for c in v {
        let point = matches!(c.kind, Meet::Cross | Meet::Touch);
        match out
            .iter_mut()
            .rev()
            .take_while(|o| close(&o.a, &c.a))
            .find(|o| {
                let one = (o.a == c.a && o.b == c.b) || dist(o.p, c.p) <= 2.0 * tol;
                point && one && close(&o.b, &c.b) && matches!(o.kind, Meet::Cross | Meet::Touch)
            }) {
            Some(o) => {
                if c.kind == Meet::Cross {
                    o.kind = Meet::Cross;
                }
            }
            None => out.push(c),
        }
    }
    out
}

impl Contour {
    /// Every meeting of this contour with `other`, sorted along this one (see the module doc of `curve::intersect`). A
    /// meeting at a node is reported once, as the start of the segment that begins there; whether it is a `Cross` or a
    /// `Touch` there says how the segments' tangents lie, not whether the contour changes sides. Shared stretches are
    /// reported per pair of segments. Both contours are validated first.
    pub fn crossings(
        &self,
        other: &Contour,
        limits: CrossLimits,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Vec<Crossing>, CrossError> {
        self.validate()?;
        other.validate()?;
        let origin = self.start;
        let tol = tol_for(reach_of(self).max(reach_of(other)));
        let mut ctx = Ctx {
            tol,
            work: 0,
            max_work: limits.max_work,
            cancel,
        };
        let (ga, gb) = (geos(self, origin, tol), geos(other, origin, tol));
        // the other contour's segments by their left edge, so that each of ours only meets those that can reach it
        let order = by_left_edge(&gb);
        let mut out = Vec::new();
        for (i, (a, abox)) in ga.iter().enumerate() {
            for j in beside(&order, &gb, abox) {
                let (b, bbox) = &gb[j];
                if !boxes_meet(abox, bbox) {
                    continue;
                }
                for h in pair_hits(a, b, &mut ctx)? {
                    out.push(Crossing {
                        p: add(h.p, origin),
                        a: point_place(self, i, &h, h.ta),
                        b: point_place(other, j, &h, h.tb),
                        kind: h.kind,
                    });
                }
            }
        }
        Ok(tidy(out, tol))
    }

    /// Every meeting of this contour with itself: of two different segments away from the node they share, of a cubic
    /// with itself (its loop), and the stretches run over twice. Reported as [`Contour::crossings`] does, with `a` the
    /// earlier place. Validated first.
    pub fn self_crossings(
        &self,
        limits: CrossLimits,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Vec<Crossing>, CrossError> {
        self.validate()?;
        let origin = self.start;
        let tol = tol_for(reach_of(self));
        let mut ctx = Ctx {
            tol,
            work: 0,
            max_work: limits.max_work,
            cancel,
        };
        let g = geos(self, origin, tol);
        let n = g.len();
        let order = by_left_edge(&g);
        let mut out = Vec::new();
        for (i, (a, abox)) in g.iter().enumerate() {
            for h in own_hits(a, &mut ctx)? {
                // a closed contour of one cubic meets itself at its node by being closed
                if n == 1 && self.closed && h.ta == 0.0 && h.tb == 1.0 {
                    continue;
                }
                out.push(Crossing {
                    p: add(h.p, origin),
                    a: Along { seg: i, t: h.ta },
                    b: Along { seg: i, t: h.tb },
                    kind: h.kind,
                });
            }
            for j in beside(&order, &g, abox) {
                let (b, bbox) = &g[j];
                if j <= i || !boxes_meet(abox, bbox) {
                    continue;
                }
                let next = j == i + 1;
                let wrap = self.closed && i == 0 && j == n - 1;
                for h in pair_hits(a, b, &mut ctx)? {
                    let point = matches!(h.kind, Meet::Cross | Meet::Touch);
                    // the node two neighbours share is where they join, not a meeting
                    let joint = (next && h.ta == 1.0 && h.tb == 0.0)
                        || (wrap && h.ta == 0.0 && h.tb == 1.0);
                    if point && joint {
                        continue;
                    }
                    let c = Crossing {
                        p: add(h.p, origin),
                        a: point_place(self, i, &h, h.ta),
                        b: point_place(self, j, &h, h.tb),
                        kind: h.kind,
                    };
                    if !(point && c.a == c.b) {
                        out.push(c);
                    }
                }
            }
        }
        Ok(tidy(out, tol))
    }
}

/// The place of a meeting on segment `seg` at `t`: a crossing or touch at a node gets the node's one name; the end of a
/// shared stretch stays on its own segment.
fn point_place(c: &Contour, seg: usize, h: &Raw, t: f64) -> Along {
    if matches!(h.kind, Meet::Cross | Meet::Touch) {
        place(c, seg, t)
    } else {
        Along { seg, t }
    }
}
