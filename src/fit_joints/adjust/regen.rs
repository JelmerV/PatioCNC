//! Regenerating a contour from its edge moves (slotfit §6.8 steps 1–4), on the polyline.
//!
//! Lines move along their material normal; each vertex next to a moved segment becomes the intersection of its two
//! neighbouring lines, so a connector between a moved and an unmoved line (a slot wall between the moved bottom and the
//! edge) is stretched; rigid members translate with their wall; round ends are rebuilt between their moved walls with half
//! their distance as radius; an untouched rigid run beside a moved line is cut back or lengthened along its circle. Points
//! inside a straight run follow its two ends. Regeneration fails when two neighbouring moved lines are parallel, a line no
//! longer meets the curve beside it, or a segment would turn round or become shorter than the minimum. Points that no move
//! reaches keep their integer values.
use super::super::moves::{normal, Move};
use super::super::segments::{cross, dot, len, mm, sub, Contour, P};
use super::Refusal;
use crate::shapes::S;
use std::collections::BTreeMap;
use std::f64::consts::PI;

/// |sin| below which two neighbouring lines are parallel, as slotfit.
const PARALLEL_EPS: f64 = 1e-12;
/// Two points are the same within this (mm), as slotfit.
const SAME_MM: f64 = 1e-9;

/// Why a contour could not be regenerated, and the segments where.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Failure {
    pub segs: Vec<usize>,
    pub reason: Refusal,
}

fn fail(segs: Vec<usize>, reason: Refusal) -> Failure {
    Failure { segs, reason }
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
fn same(a: P, b: P) -> bool {
    (a[0] - b[0]).abs() <= SAME_MM && (a[1] - b[1]).abs() <= SAME_MM
}
fn to_um(p: P) -> [i64; 2] {
    [(p[0] * S).round() as i64, (p[1] * S).round() as i64]
}

/// Where the lines (point, unit direction) cross.
fn intersect(l: (P, P), m: (P, P)) -> Option<P> {
    let ((p, d), (q, e)) = (l, m);
    let den = cross(d, e);
    if den.abs() <= PARALLEL_EPS {
        return None;
    }
    let t = cross(sub(q, p), e) / den;
    Some(add(p, mul(d, t)))
}

/// The circle through three points: centre and radius.
fn circle(a: P, b: P, c: P) -> Option<(P, f64)> {
    let d = 2.0 * (a[0] * (b[1] - c[1]) + b[0] * (c[1] - a[1]) + c[0] * (a[1] - b[1]));
    if d.abs() < 1e-12 {
        return None;
    }
    let (a2, b2, c2) = (dot(a, a), dot(b, b), dot(c, c));
    let x = (a2 * (b[1] - c[1]) + b2 * (c[1] - a[1]) + c2 * (a[1] - b[1])) / d;
    let y = (a2 * (c[0] - b[0]) + b2 * (a[0] - c[0]) + c2 * (b[0] - a[0])) / d;
    let o = [x, y];
    Some((o, len(sub(a, o))))
}

/// Angle wrapped into (-π, π].
fn wrap(a: f64) -> f64 {
    let mut a = a % (2.0 * PI);
    if a > PI {
        a -= 2.0 * PI;
    } else if a <= -PI {
        a += 2.0 * PI;
    }
    a
}

/// A contour's points with what each segment covers.
struct Ring<'a> {
    c: &'a Contour,
    n: usize,
    np: usize,
}

impl Ring<'_> {
    /// The points of segment `k` from its start to its end (mm).
    fn points(&self, k: usize) -> Vec<P> {
        let s = &self.c.segs[k];
        (0..=s.edges)
            .map(|i| mm(self.c.pts[(s.first + i) % self.np]))
            .collect()
    }
    fn prev(&self, k: usize) -> usize {
        (k + self.n - 1) % self.n
    }
    fn next(&self, k: usize) -> usize {
        (k + 1) % self.n
    }
}

/// The circle a rigid run lies on: through its ends and its middle point.
fn run_circle(pts: &[P]) -> Option<(P, f64)> {
    let m = pts.len() / 2;
    circle(pts[0], pts[m], pts[pts.len() - 1])
}

/// The angle of `p` about `o` from `from`, in the run's direction (`sign`), wrapped into (-π, π].
fn turned(o: P, from: P, p: P, sign: f64) -> f64 {
    let ang = |q: P| {
        let v = sub(q, o);
        v[1].atan2(v[0])
    };
    sign * wrap(ang(p) - ang(from))
}

/// Where a moved line meets the circle of an untouched rigid run (`pts`, from its start), at the run's start (`at_start`)
/// or end: of the two crossings the one that cuts into the run rather than extending it backwards, then the one nearest
/// the old vertex. (slotfit takes the nearest, which is a tie where a line met its arc tangentially.)
fn on_circle(
    pts: &[P],
    sweep_rad: f64,
    at_start: bool,
    line: (P, P),
    segs: Vec<usize>,
) -> Result<P, Failure> {
    let Some((o, r)) = run_circle(pts) else {
        return Err(fail(segs, Refusal::OffCurve));
    };
    let (p, d) = line;
    let t0 = dot(sub(o, p), d);
    let foot = add(p, mul(d, t0));
    let h2 = r * r - dot(sub(foot, o), sub(foot, o));
    if h2 < 0.0 {
        return Err(fail(segs, Refusal::OffCurve));
    }
    let h = h2.sqrt();
    let sign = if sweep_rad < 0.0 { -1.0 } else { 1.0 };
    let (old, inward) = if at_start {
        (pts[0], sign)
    } else {
        (pts[pts.len() - 1], -sign)
    };
    let score = |x: P| {
        let into = turned(o, old, x, inward) >= 0.0;
        (!into, len(sub(x, old)))
    };
    let (x, y) = (add(foot, mul(d, -h)), add(foot, mul(d, h)));
    let (sx, sy) = (score(x), score(y));
    Ok(if (sx.0, sx.1) <= (sy.0, sy.1) { x } else { y })
}

/// The new points of a contour after its moves: for each of its points, the point it becomes, or `None` where a rigid
/// run was cut back past it.
pub(crate) fn regenerate(
    c: &Contour,
    moves: &BTreeMap<usize, Move>,
    min_segment_mm: f64,
) -> Result<Vec<Option<[i64; 2]>>, Failure> {
    let mut out: Vec<Option<[i64; 2]>> = c.pts.iter().map(|p| Some(*p)).collect();
    if !moves.values().any(Move::moves) {
        return Ok(out);
    }
    let r = Ring {
        c,
        n: c.segs.len(),
        np: c.pts.len(),
    };
    let segs = &c.segs;
    let n = r.n;
    // displacement of each segment, its line after the move (point, direction), and whether it moves
    let mut vec: Vec<P> = vec![[0.0, 0.0]; n];
    let mut lines: Vec<(P, P)> = vec![([0.0, 0.0], [0.0, 0.0]); n];
    let mut moved = vec![false; n];
    for k in 0..n {
        let s = &segs[k];
        let mv = moves.get(&k);
        let mut dir = s.dir();
        let mut base = s.a;
        match mv {
            Some(Move::Line { disp_mm, dir: d }) if s.is_line() => {
                if let Some(d) = d {
                    dir = *d;
                    base = s.midpoint();
                }
                vec[k] = mul(normal(dir, c.hole), *disp_mm);
            }
            Some(Move::Translate(t)) => vec[k] = *t,
            _ => {}
        }
        moved[k] = mv.is_some_and(Move::moves);
        lines[k] = (add(base, vec[k]), dir);
    }
    // round ends: the new run's start and end on its walls
    let mut rebuilt: BTreeMap<usize, (P, P)> = BTreeMap::new();
    for (&j, mv) in moves {
        if *mv != Move::Rebuild {
            continue;
        }
        let (ja, jb) = (r.prev(j), r.next(j));
        if !(segs[ja].is_line() && segs[jb].is_line()) || segs[j].is_line() {
            return Err(fail(vec![j], Refusal::OffCurve));
        }
        let ((pa, da), (pb, _)) = (lines[ja], lines[jb]);
        let na = [-da[1], da[0]];
        let width = dot(sub(pb, pa), na);
        let mid = add(pa, mul(na, width / 2.0));
        let pts = r.points(j);
        let old_mid = mul(add(pts[0], pts[pts.len() - 1]), 0.5);
        let t = dot(sub(old_mid, mid), da);
        let start = add(pa, mul(da, t));
        rebuilt.insert(j, (start, add(start, mul(na, width))));
    }
    // vertex k: the end of segment k and the start of segment k + 1
    let mut verts: Vec<P> = segs.iter().map(|s| s.b).collect();
    let mut vert_new = vec![false; n];
    for k in 0..n {
        let k1 = r.next(k);
        if !(moved[k] || moved[k1]) {
            continue;
        }
        let (a, b) = (&segs[k], &segs[k1]);
        vert_new[k] = true;
        verts[k] = if let Some(&(_, end)) = rebuilt.get(&k) {
            end
        } else if let Some(&(start, _)) = rebuilt.get(&k1) {
            start
        } else if a.is_line() && b.is_line() {
            match intersect(lines[k], lines[k1]) {
                Some(x) => x,
                None if same(vec[k], vec[k1]) => add(a.b, vec[k]),
                None => return Err(fail(vec![k, k1], Refusal::Parallel)),
            }
        } else if !a.is_line() && b.is_line() {
            if moved[k] || !moved[k1] {
                add(a.b, vec[k])
            } else {
                on_circle(&r.points(k), a.sweep_rad, false, lines[k1], vec![k, k1])?
            }
        } else if a.is_line() && !b.is_line() {
            if moved[k1] || !moved[k] {
                add(b.a, vec[k1])
            } else {
                on_circle(&r.points(k1), b.sweep_rad, true, lines[k], vec![k, k1])?
            }
        } else {
            if !same(vec[k], vec[k1]) {
                return Err(fail(vec![k, k1], Refusal::CurvesApart));
            }
            add(a.b, vec[k])
        };
    }
    let put = |out: &mut Vec<Option<[i64; 2]>>, k: usize, i: usize, p: Option<P>| {
        out[(segs[k].first + i) % r.np] = p.map(to_um);
    };
    for k in 0..n {
        let s = &segs[k];
        let kp = r.prev(k);
        let (start, end) = (verts[kp], verts[k]);
        let pts = r.points(k);
        if let Some(&(ns, ne)) = rebuilt.get(&k) {
            // a similarity that takes the old ends to the new ones keeps the run a half circle
            let (od, nd) = (sub(pts[pts.len() - 1], pts[0]), sub(ne, ns));
            let l2 = dot(od, od);
            if l2 <= 0.0 || len(nd) < min_segment_mm {
                return Err(fail(vec![k], Refusal::TooShort));
            }
            let (ca, sa) = (dot(od, nd) / l2, cross(od, nd) / l2);
            for (i, p) in pts.iter().enumerate().take(s.edges) {
                let q = sub(*p, pts[0]);
                let x = [ca * q[0] - sa * q[1], sa * q[0] + ca * q[1]];
                put(&mut out, k, i, Some(add(ns, x)));
            }
            continue;
        }
        if s.is_line() {
            if !(moved[kp] || moved[k] || moved[r.next(k)]) {
                continue;
            }
            let (old, new) = (sub(s.b, s.a), sub(end, start));
            if len(new) < min_segment_mm || dot(new, old) <= 0.0 {
                return Err(fail(vec![k], Refusal::TooShort));
            }
            if vert_new[kp] {
                put(&mut out, k, 0, Some(start));
            }
            let l2 = dot(old, old);
            for (i, p) in pts.iter().enumerate().take(s.edges).skip(1) {
                let t = (dot(sub(*p, s.a), old) / l2).clamp(0.0, 1.0);
                let q = add(
                    *p,
                    add(mul(sub(start, s.a), 1.0 - t), mul(sub(end, s.b), t)),
                );
                put(&mut out, k, i, Some(q));
            }
            continue;
        }
        let t = vec[k];
        if t != [0.0, 0.0] {
            for (i, p) in pts.iter().enumerate().take(s.edges) {
                put(&mut out, k, i, Some(add(*p, t)));
            }
            continue;
        }
        if same(start, s.a) && same(end, s.b) {
            continue;
        }
        trim(&r, k, &pts, start, end, min_segment_mm, &mut out)?;
    }
    Ok(out)
}

/// An untouched rigid run whose ends moved along its circle (a moved line beside it): the points between the new ends
/// stay, the others are dropped.
fn trim(
    r: &Ring,
    k: usize,
    pts: &[P],
    start: P,
    end: P,
    min_segment_mm: f64,
    out: &mut [Option<[i64; 2]>],
) -> Result<(), Failure> {
    let s = &r.c.segs[k];
    let Some((o, rad)) = run_circle(pts) else {
        return Err(fail(vec![k], Refusal::OffCurve));
    };
    let sign = if s.sweep_rad < 0.0 { -1.0 } else { 1.0 };
    // the angle of each point along the run, from its start, in the run's direction
    let mut along = vec![0.0];
    for w in pts.windows(2) {
        let last = along.last().copied().unwrap_or(0.0);
        along.push(last + turned(o, w[0], w[1], sign));
    }
    let total = along.last().copied().unwrap_or(0.0);
    let from = turned(o, pts[0], start, sign);
    let to = total + turned(o, pts[pts.len() - 1], end, sign);
    let sweep = to - from;
    if sweep <= 0.0 || rad * sweep < min_segment_mm || sweep > total.abs() + PI {
        return Err(fail(vec![k], Refusal::CurveTooShort));
    }
    let np = r.np;
    if !same(start, pts[0]) {
        out[s.first % np] = Some(to_um(start));
    }
    for (i, a) in along.iter().enumerate().take(s.edges).skip(1) {
        if *a <= from || *a >= to {
            out[(s.first + i) % np] = None;
        }
    }
    Ok(())
}
