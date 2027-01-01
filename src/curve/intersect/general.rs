//! Meetings of a pair with a cubic, by subdivision.
//!
//! Each curve is cut into pieces. A piece lies within `flat` of its chord segment: for a cubic the larger distance of
//! its two handles from that segment (the convex hull property; distance to a segment is convex), for an arc its
//! sagitta, for a line nothing. So two pieces whose chord segments are farther apart than both `flat`s plus the
//! tolerance cannot meet, and only such pairs are dropped. A pair is solved when it can hold one crossing at most (the
//! directions of the two pieces have none in common, and both are nearly straight), or when both are straight to a
//! quarter of the tolerance (curves that run together: a touch). The solution is refined on the whole segments by damped
//! Gauss–Newton steps on the distance between the two points, kept inside the pair's own parameters. When they do not get there, which
//! at a very small angle happens, the pair is cut further: only the distance says that two pieces do not meet.
use super::*;
use std::f64::consts::PI;

/// Deepest halving of one piece (2^-48 of its segment's parameter).
const MAX_DEPTH: u32 = 48;

/// A piece of a segment: its parameters, its chord and what is proven about it.
#[derive(Clone, Copy)]
struct Piece {
    t0: f64,
    t1: f64,
    a: Pt,
    b: Pt,
    /// The piece lies within this of its chord segment.
    flat: f64,
    /// The directions the piece runs in: the middle one (an angle) and how far either side; `None` when they span a
    /// half turn or more.
    cone: Option<(f64, f64)>,
    /// A cubic piece's own control points.
    ctrl: [Pt; 4],
    depth: u32,
}

fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let d = sub(b, a);
    let l2 = dot(d, d);
    if l2 <= 0.0 {
        return dist(p, a);
    }
    let t = (dot(sub(p, a), d) / l2).clamp(0.0, 1.0);
    dist(p, add(a, mul(d, t)))
}

/// The directions of a cubic's control polygon as a cone.
fn cubic_cone(c: &[Pt; 4]) -> Option<(f64, f64)> {
    let legs = [sub(c[1], c[0]), sub(c[2], c[1]), sub(c[3], c[2])];
    let first = legs.iter().copied().find(|v| len(*v) > 0.0)?;
    let (mut lo, mut hi) = (0.0_f64, 0.0_f64);
    for v in legs {
        if len(v) > 0.0 {
            let turn = cross(first, v).atan2(dot(first, v));
            lo = lo.min(turn);
            hi = hi.max(turn);
        }
    }
    (hi - lo < 0.99 * PI).then(|| (first[1].atan2(first[0]) + 0.5 * (lo + hi), 0.5 * (hi - lo)))
}

fn cubic_piece(c: [Pt; 4], t0: f64, t1: f64, depth: u32) -> Piece {
    Piece {
        t0,
        t1,
        a: c[0],
        b: c[3],
        flat: seg_dist(c[1], c[0], c[3]).max(seg_dist(c[2], c[0], c[3])),
        cone: cubic_cone(&c),
        ctrl: c,
        depth,
    }
}

/// The piece of a line or an arc over `t0` to `t1`.
fn plain_piece(g: &Geo, t0: f64, t1: f64, depth: u32) -> Piece {
    let (a, b) = (g.eval(t0), g.eval(t1));
    let (flat, cone) = match *g {
        Geo::Arc { r, a0, sweep, .. } => {
            let turn = (sweep * (t1 - t0)).abs();
            let flat = if turn <= PI {
                r * (1.0 - (0.5 * turn).cos())
            } else {
                2.0 * r
            };
            let mid = a0 + sweep * 0.5 * (t0 + t1) + 0.5 * PI * sweep.signum();
            (flat, (turn < 0.99 * PI).then_some((mid, 0.5 * turn)))
        }
        _ => {
            let d = sub(b, a);
            (0.0, Some((d[1].atan2(d[0]), 0.0)))
        }
    };
    Piece {
        t0,
        t1,
        a,
        b,
        flat,
        cone,
        ctrl: [a, a, b, b],
        depth,
    }
}

/// The two halves of a cubic's control points (de Casteljau at `t`).
fn halves(c: &[Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let (ab, bc, cd) = (
        lerp(c[0], c[1], t),
        lerp(c[1], c[2], t),
        lerp(c[2], c[3], t),
    );
    let (abc, bcd) = (lerp(ab, bc, t), lerp(bc, cd, t));
    let m = lerp(abc, bcd, t);
    ([c[0], ab, abc, m], [m, bcd, cd, c[3]])
}

/// The piece of `g` over the parameters `r`.
fn root(g: &Geo, r: [f64; 2]) -> Piece {
    match *g {
        Geo::Cubic { p } => {
            let left = if r[1] < 1.0 { halves(&p, r[1]).0 } else { p };
            let c = if r[0] > 0.0 {
                halves(&left, r[0] / r[1]).1
            } else {
                left
            };
            cubic_piece(c, r[0], r[1], 0)
        }
        _ => plain_piece(g, r[0], r[1], 0),
    }
}

fn split(g: &Geo, p: &Piece) -> (Piece, Piece) {
    let m = 0.5 * (p.t0 + p.t1);
    match *g {
        Geo::Cubic { .. } => {
            let (l, r) = halves(&p.ctrl, 0.5);
            (
                cubic_piece(l, p.t0, m, p.depth + 1),
                cubic_piece(r, m, p.t1, p.depth + 1),
            )
        }
        _ => (
            plain_piece(g, p.t0, m, p.depth + 1),
            plain_piece(g, m, p.t1, p.depth + 1),
        ),
    }
}

/// The distance between two segments and the fractions along each where they are closest.
fn closest(a0: Pt, a1: Pt, b0: Pt, b1: Pt) -> (f64, f64, f64) {
    let (d1, d2, r) = (sub(a1, a0), sub(b1, b0), sub(a0, b0));
    let (a, e, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (s, t);
    if a <= 0.0 && e <= 0.0 {
        return (dist(a0, b0), 0.0, 0.0);
    }
    if a <= 0.0 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = dot(d1, r);
        if e <= 0.0 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = dot(d1, d2);
            let den = a * e - b * b;
            let s0 = if den > 0.0 {
                ((b * f - c * e) / den).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                t = t0;
                s = s0;
            }
        }
    }
    let (p, q) = (add(a0, mul(d1, s)), add(b0, mul(d2, t)));
    (dist(p, q), s, t)
}

/// Whether two cones of directions have no direction in common, either way along it.
fn cones_apart(x: (f64, f64), y: (f64, f64)) -> bool {
    let d = (x.0 - y.0).rem_euclid(PI);
    d.min(PI - d) > x.1 + y.1 + 1e-12
}

/// Every meeting of `ga` over the parameters `ra` with `gb` over `rb`, pushed to `out` unsorted (one meeting may be
/// found more than once).
pub(super) fn hits(
    ga: &Geo,
    gb: &Geo,
    ra: [f64; 2],
    rb: [f64; 2],
    ctx: &mut Ctx,
    out: &mut Vec<Raw>,
) -> Result<(), CrossError> {
    if ra[1] - ra[0] <= 1e-12 || rb[1] - rb[0] <= 1e-12 {
        return Ok(());
    }
    let tol = ctx.tol;
    let mut stack = vec![(root(ga, ra), root(gb, rb))];
    while let Some((pa, pb)) = stack.pop() {
        ctx.tick()?;
        let (d, fa, fb) = closest(pa.a, pa.b, pb.a, pb.b);
        let fat = pa.flat + pb.flat;
        if d > fat + tol {
            continue;
        }
        let (la, lb) = (dist(pa.a, pa.b), dist(pb.a, pb.b));
        let one_crossing = match (pa.cone, pb.cone) {
            (Some(x), Some(y)) => cones_apart(x, y) && fat <= 0.05 * la.min(lb),
            _ => false,
        };
        let (deep_a, deep_b) = (pa.depth >= MAX_DEPTH, pb.depth >= MAX_DEPTH);
        if one_crossing || fat <= tol / 4.0 || (deep_a && deep_b) {
            let grow = |p: &Piece, r: [f64; 2]| {
                let w = 0.1 * (p.t1 - p.t0);
                [(p.t0 - w).max(r[0]), (p.t1 + w).min(r[1])]
            };
            let (s, u) = (pa.t0 + fa * (pa.t1 - pa.t0), pb.t0 + fb * (pb.t1 - pb.t0));
            let (s, u, resid) = refine(ga, gb, s, u, grow(&pa, ra), grow(&pb, rb), tol);
            if resid <= tol {
                out.push(Raw::at(ga, gb, s, u, kind_at(ga, gb, s, u)));
                continue;
            }
            // not refined to a meeting: that there is none is for the distance to say, above and here, not for the steps
            if d > tol && fat <= tol / 4.0 {
                continue;
            }
            if deep_a && deep_b {
                return Err(CrossError::TooMuchWork);
            }
        }
        let size = |p: &Piece, l: f64| l.max(p.flat);
        if !deep_a && (deep_b || size(&pa, la) >= size(&pb, lb)) {
            let (x, y) = split(ga, &pa);
            stack.push((x, pb));
            stack.push((y, pb));
        } else {
            let (x, y) = split(gb, &pb);
            stack.push((pa, x));
            stack.push((pa, y));
        }
    }
    Ok(())
}

/// The parameters nearest `(s, u)` where `ga` and `gb` are closest, inside the boxes `bs` and `bu`, and how far apart
/// the two points are there. Damped Gauss–Newton on the vector between them; a parameter that would leave its box is held
/// at the edge and the other takes its own best step.
pub(super) fn refine(
    ga: &Geo,
    gb: &Geo,
    s: f64,
    u: f64,
    bs: [f64; 2],
    bu: [f64; 2],
    tol: f64,
) -> (f64, f64, f64) {
    let (mut s, mut u) = (s.clamp(bs[0], bs[1]), u.clamp(bu[0], bu[1]));
    let mut f = sub(ga.eval(s), gb.eval(u));
    let mut r2 = dot(f, f);
    let mut lam = 0.0_f64;
    let floor = (1e-5 * tol) * (1e-5 * tol);
    for _ in 0..100 {
        if r2 <= floor {
            break;
        }
        let (ja, jb) = (ga.deriv(s), gb.deriv(u));
        let (g1, g2) = (dot(ja, f), -dot(jb, f));
        let (h11, h12, h22) = (dot(ja, ja), -dot(ja, jb), dot(jb, jb));
        let mut moved = false;
        for _ in 0..40 {
            let (a11, a22) = (h11 * (1.0 + lam), h22 * (1.0 + lam));
            let det = a11 * a22 - h12 * h12;
            if !(det.is_finite() && det > 1e-14 * a11 * a22) {
                lam = (lam * 10.0).max(1e-6);
                continue;
            }
            let mut s2 = s + (-g1 * a22 + g2 * h12) / det;
            let mut u2 = u + (-g2 * a11 + g1 * h12) / det;
            if s2 < bs[0] || s2 > bs[1] {
                s2 = s2.clamp(bs[0], bs[1]);
                u2 = u - (g2 + h12 * (s2 - s)) / a22;
            }
            if u2 < bu[0] || u2 > bu[1] {
                u2 = u2.clamp(bu[0], bu[1]);
                s2 = (s - (g1 + h12 * (u2 - u)) / a11).clamp(bs[0], bs[1]);
            }
            let f2 = sub(ga.eval(s2), gb.eval(u2));
            let r22 = dot(f2, f2);
            if r22 < r2 {
                (s, u, f, r2) = (s2, u2, f2, r22);
                lam = if lam < 1e-12 { 0.0 } else { 0.1 * lam };
                moved = true;
                break;
            }
            lam = (lam * 10.0).max(1e-6);
        }
        if !moved {
            break;
        }
    }
    (s, u, r2.sqrt())
}

/// The second derivative of a segment at `t`.
fn deriv2(g: &Geo, t: f64) -> Pt {
    match *g {
        Geo::Line { .. } => [0.0, 0.0],
        Geo::Arc { c, sweep, .. } => mul(sub(g.eval(t), c), -sweep * sweep),
        Geo::Cubic { p } => {
            let (x, y) = (
                add(sub(p[2], mul(p[1], 2.0)), p[0]),
                add(sub(p[3], mul(p[2], 2.0)), p[1]),
            );
            mul(add(mul(x, 1.0 - t), mul(y, t)), 6.0)
        }
    }
}

/// The parameter of `g` between `lo` and `hi` whose point is nearest `q`, and the distance: the best of 32 samples, then
/// Newton steps on the foot condition kept between its neighbours.
pub(super) fn nearest_in(g: &Geo, q: Pt, lo: f64, hi: f64) -> (f64, f64) {
    const N: usize = 32;
    let at = |k: usize| lo + (hi - lo) * k as f64 / N as f64;
    let mut best = (0usize, f64::INFINITY);
    for k in 0..=N {
        let d = dist(g.eval(at(k)), q);
        if d < best.1 {
            best = (k, d);
        }
    }
    let (b0, b1) = (at(best.0.saturating_sub(1)), at((best.0 + 1).min(N)));
    let mut t = at(best.0);
    for _ in 0..40 {
        let (w, d1) = (sub(g.eval(t), q), g.deriv(t));
        let slope = dot(d1, d1) + dot(w, deriv2(g, t));
        if slope <= 0.0 {
            break;
        }
        let next = (t - dot(w, d1) / slope).clamp(b0, b1);
        if (next - t).abs() <= 1e-16 {
            break;
        }
        t = next;
    }
    let d = dist(g.eval(t), q);
    if d <= best.1 {
        (t, d)
    } else {
        (at(best.0), best.1)
    }
}

/// The stretch two cubics share when they are pieces of one cubic: its two ends as parameters on both, in `ga`'s
/// direction. Found from the ends of each that lie on the other, and held to fifteen points between them.
fn shared(ga: &Geo, gb: &Geo, tol: f64) -> Option<[(f64, f64); 2]> {
    let mut on: Vec<(f64, f64)> = Vec::new();
    for ta in [0.0, 1.0] {
        let (tb, d) = nearest_in(gb, ga.eval(ta), 0.0, 1.0);
        if d <= tol {
            on.push((ta, tb));
        }
    }
    for tb in [0.0, 1.0] {
        let (ta, d) = nearest_in(ga, gb.eval(tb), 0.0, 1.0);
        if d <= tol {
            on.push((ta, tb));
        }
    }
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (lo, hi) = (*on.first()?, *on.last()?);
    if hi.0 - lo.0 <= 1e-9 || (hi.1 - lo.1).abs() <= 1e-9 {
        return None;
    }
    let (b0, b1) = (lo.1.min(hi.1), lo.1.max(hi.1));
    let together = (1..16).all(|k| {
        let q = ga.eval(lo.0 + (hi.0 - lo.0) * k as f64 / 16.0);
        nearest_in(gb, q, b0, b1).1 <= tol
    });
    together.then_some([lo, hi])
}

/// Pairs of pieces after which two cubics are looked at for being nearly one: those that only cross take far fewer.
const NEARLY_WORK: usize = 20_000;
/// How near (mm) two cubics are all along a stretch that they then share. Curves this near each other, but farther than the tolerance,
/// can't be told apart by pieces within any reasonable work.
const NEARLY_MM: f64 = 1e-6;

/// Two cubics: the stretch they share, if they are pieces of one cubic, and every meeting outside it.
pub(super) fn cubic_cubic(
    ga: &Geo,
    gb: &Geo,
    ctx: &mut Ctx,
    out: &mut Vec<Raw>,
) -> Result<(), CrossError> {
    let both = match shared(ga, gb, ctx.tol) {
        Some(both) => both,
        None => {
            let (work, max_work, found) = (ctx.work, ctx.max_work, out.len());
            ctx.max_work = max_work.min(work + NEARLY_WORK);
            let first = hits(ga, gb, [0.0, 1.0], [0.0, 1.0], ctx, out);
            ctx.max_work = max_work;
            if first != Err(CrossError::TooMuchWork) || ctx.work > max_work {
                return first;
            }
            out.truncate(found);
            let Some(both) = shared(ga, gb, ctx.tol.max(NEARLY_MM)) else {
                // (from the beginning, with all the work there is)
                ctx.work = work;
                return hits(ga, gb, [0.0, 1.0], [0.0, 1.0], ctx, out);
            };
            both
        }
    };
    let [lo, hi] = both;
    out.push(Raw::at(ga, gb, lo.0, lo.1, Meet::OverlapStart));
    out.push(Raw::at(ga, gb, hi.0, hi.1, Meet::OverlapEnd));
    let (b0, b1) = (lo.1.min(hi.1), lo.1.max(hi.1));
    // outside the stretch on a, against all of b; inside it, against b outside the stretch
    hits(ga, gb, [0.0, lo.0], [0.0, 1.0], ctx, out)?;
    hits(ga, gb, [hi.0, 1.0], [0.0, 1.0], ctx, out)?;
    hits(ga, gb, [lo.0, hi.0], [0.0, b0], ctx, out)?;
    hits(ga, gb, [lo.0, hi.0], [b1, 1.0], ctx, out)
}

/// Where a cubic crosses itself: the two parameters of its loop's double point, in closed form, then refined.
pub(super) fn cubic_loop(g: &Geo, tol: f64, out: &mut Vec<Raw>) {
    let Geo::Cubic { p } = *g else {
        return;
    };
    // B(t) = a t³ + b t² + c t + p0. B(t1) = B(t2) with s = t1 + t2 and q = t1 t2 gives a (s² - q) + b s + c = 0.
    let a = add(sub(p[3], mul(p[2], 3.0)), sub(mul(p[1], 3.0), p[0]));
    let b = mul(add(sub(p[2], mul(p[1], 2.0)), p[0]), 3.0);
    let c = mul(sub(p[1], p[0]), 3.0);
    let k = cross(a, b);
    if k.abs() <= 1e-12 * len(a) * len(b) {
        return;
    }
    let s = -cross(a, c) / k;
    let q = s * s + (dot(a, b) * s + dot(a, c)) / dot(a, a);
    let disc = s * s - 4.0 * q;
    if !(disc.is_finite() && disc > 0.0) {
        return;
    }
    let (t1, t2) = (0.5 * (s - disc.sqrt()), 0.5 * (s + disc.sqrt()));
    if t1 < -1e-9 || t2 > 1.0 + 1e-9 || t2 - t1 <= 1e-9 {
        return;
    }
    let mid = 0.5 * (t1 + t2);
    let gap = 0.25 * (t2 - t1);
    let (t1, t2, resid) = refine(g, g, t1, t2, [0.0, mid - gap], [mid + gap, 1.0], tol);
    if resid <= tol {
        out.push(Raw::at(g, g, t1, t2, kind_at(g, g, t1, t2)));
    }
}
