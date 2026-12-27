//! Curve fitting for traced outlines and centre lines: corners are found first and kept sharp (moved onto the
//! meeting point of the two edges, which the anti-aliasing rounds off), and the stretches between them are fitted
//! with cubic Béziers that stay within a tolerance of the traced points (Schneider's algorithm, Graphics Gems 1990),
//! or with straight lines when smoothing is off. Every point of the traced edge is checked, so a curve cannot bulge
//! away from the shape by more than the tolerance.

pub(super) mod smart;

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P) -> P {
    let l = len(a);
    if l < 1e-12 {
        [1.0, 0.0]
    } else {
        mul(a, 1.0 / l)
    }
}

/// How a path is fitted, in pixels of the picture.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// A bend of at least this much (radians, 0 = straight on) within a couple of pixels is a sharp corner.
    pub corner_rad: f64,
    /// The result stays this close to the traced edge.
    pub tol_px: f64,
    /// Curves (true) or straight lines (false) between the corners.
    pub smooth: bool,
    /// Curves are written as short straight lines that stray at most this far from the curve.
    pub flat_px: f64,
}

/// Half the length of path over which a bend is measured: long enough to ignore the pixel steps, short enough to
/// tell a corner from a tight curve.
const WIN: f64 = 2.5;

struct Path<'a> {
    p: &'a [P],
    s: Vec<f64>, // arc length at each point
    total: f64,
    closed: bool,
}

impl<'a> Path<'a> {
    fn new(p: &'a [P], closed: bool) -> Self {
        let mut s = Vec::with_capacity(p.len());
        let mut acc = 0.0;
        for i in 0..p.len() {
            if i > 0 {
                acc += len(sub(p[i], p[i - 1]));
            }
            s.push(acc);
        }
        let total = if closed && !p.is_empty() {
            acc + len(sub(p[0], p[p.len() - 1]))
        } else {
            acc
        };
        Path {
            p,
            s,
            total,
            closed,
        }
    }

    /// The point at arc length `t` (wrapping round a closed path, clamped on an open one).
    fn at(&self, t: f64) -> P {
        let n = self.p.len();
        let t = if self.closed {
            t.rem_euclid(self.total)
        } else {
            t.clamp(0.0, self.total)
        };
        let i = self.s.partition_point(|&v| v <= t).saturating_sub(1);
        let j = if i + 1 < n {
            i + 1
        } else if self.closed {
            0
        } else {
            return self.p[n - 1];
        };
        let seg_end = if j == 0 { self.total } else { self.s[j] };
        let l = seg_end - self.s[i];
        let f = if l < 1e-12 { 0.0 } else { (t - self.s[i]) / l };
        add(self.p[i], mul(sub(self.p[j], self.p[i]), f))
    }

    /// Arc distance from point i to point j going forward.
    fn fwd(&self, i: usize, j: usize) -> f64 {
        let d = self.s[j] - self.s[i];
        if d < 0.0 {
            d + self.total
        } else {
            d
        }
    }
}

/// A corner: where it is (perhaps moved onto the meeting point of its two edges), which point it belongs to and,
/// when it was moved, the directions of the edges arriving and leaving.
#[derive(Clone, Copy)]
struct Corner {
    i: usize,
    at: P,
    tangents: Option<(P, P)>,
    /// The edges' lines (a point on each), when the corner was moved onto their meeting point.
    lines: Option<(P, P)>,
}

/// Least-squares line through some points: a point on it and its direction (oriented from the first to the last).
fn line_fit(pts: &[P]) -> Option<(P, P)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f64;
    let c = mul(pts.iter().fold([0.0, 0.0], |a, &b| add(a, b)), 1.0 / n);
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for &q in pts {
        let d = sub(q, c);
        sxx += d[0] * d[0];
        sxy += d[0] * d[1];
        syy += d[1] * d[1];
    }
    let ang = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let mut dir = [ang.cos(), ang.sin()];
    if dot(dir, sub(pts[pts.len() - 1], pts[0])) < 0.0 {
        dir = mul(dir, -1.0);
    }
    // a spread across the line as large as along it: not a line
    let along: f64 = pts.iter().map(|&q| dot(sub(q, c), dir).powi(2)).sum();
    let across: f64 = pts.iter().map(|&q| cross(dir, sub(q, c)).powi(2)).sum();
    if along < 1e-9 || across > along * 0.05 {
        return None;
    }
    Some((c, dir))
}

fn corners(path: &Path, corner_rad: f64) -> Vec<Corner> {
    let n = path.p.len();
    let r = WIN.min(path.total / 8.0);
    if r <= 0.0 || corner_rad >= std::f64::consts::PI {
        return vec![];
    }
    let bend = |i: usize, r: f64| {
        let t = path.s[i];
        let (a, b) = (path.at(t - r), path.at(t + r));
        let (u, v) = (sub(path.p[i], a), sub(b, path.p[i]));
        cross(u, v).atan2(dot(u, v)).abs()
    };
    let turn: Vec<f64> = (0..n)
        .map(|i| {
            let t = path.s[i];
            if !path.closed && (t < r || t > path.total - r) {
                return 0.0;
            }
            let near = bend(i, r);
            // a corner turns as much seen from twice as far; a tight curve keeps turning (about twice as much)
            if near >= corner_rad && (2.0 * r <= path.total / 3.0) && bend(i, 2.0 * r) > near * 1.6
            {
                return 0.0;
            }
            near
        })
        .collect();
    let mut out = vec![];
    for i in 0..n {
        if turn[i] < corner_rad {
            continue;
        }
        // the sharpest point within the window (the first of equals)
        let mut best = true;
        for dir in [1isize, -1] {
            let mut j = i;
            for _ in 0..n {
                j = (j as isize + dir).rem_euclid(n as isize) as usize;
                if j == i || (!path.closed && ((dir > 0 && j < i) || (dir < 0 && j > i))) {
                    break;
                }
                let d = if dir > 0 {
                    path.fwd(i, j)
                } else {
                    path.fwd(j, i)
                };
                if d >= r {
                    break;
                }
                if turn[j] > turn[i] || (turn[j] == turn[i] && j < i) {
                    best = false;
                    break;
                }
            }
            if !best {
                break;
            }
        }
        if best {
            out.push(Corner {
                i,
                at: path.p[i],
                tangents: None,
                lines: None,
            });
        }
    }
    // move each corner onto the meeting point of the straight-ish edges on either side, when that is close by
    let m = out.len();
    for k in 0..m {
        let c = out[k];
        let t = path.s[c.i];
        let prev = if m > 1 || path.closed {
            path.fwd(out[(k + m - 1) % m].i, c.i)
        } else {
            f64::MAX
        };
        let next = if m > 1 || path.closed {
            path.fwd(c.i, out[(k + 1) % m].i)
        } else {
            f64::MAX
        };
        let side = |from: f64, to: f64| -> Vec<P> {
            let steps = ((to - from) / 0.5).ceil().max(1.0) as usize;
            (0..=steps)
                .map(|q| path.at(from + (to - from) * q as f64 / steps as f64))
                .collect()
        };
        let back = (3.0 * r).min(prev * 0.5);
        let ahead = (3.0 * r).min(next * 0.5);
        if back < 0.8 * r || ahead < 0.8 * r {
            continue;
        }
        let (Some((ca, da)), Some((cb, db))) = (
            line_fit(&side(t - back, t - 0.4 * r)),
            line_fit(&side(t + 0.4 * r, t + ahead)),
        ) else {
            continue;
        };
        let den = cross(da, db);
        if den.abs() < 0.17 {
            continue; // within 10 degrees of parallel
        }
        let x = add(ca, mul(da, cross(sub(cb, ca), db) / den));
        // the edges must turn about as much as the path does there (more, as rounding hides some of it), and meet about as close as a rounded-off
        // corner of that angle would leave them (further for a sharper corner)
        let lines_turn = den.atan2(dot(da, db)).abs();
        let reach = (1.2 / (lines_turn / 2.0).cos().max(0.3)).min(4.0);
        if lines_turn > turn[c.i] - 0.35
            && lines_turn < turn[c.i] + 0.9
            && len(sub(x, c.at)) < reach
        {
            out[k].at = x;
            out[k].tangents = Some((da, db));
            out[k].lines = Some((ca, cb));
        }
    }
    out
}

fn bezier(b: &[P; 4], t: f64) -> P {
    let u = 1.0 - t;
    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    [
        w0 * b[0][0] + w1 * b[1][0] + w2 * b[2][0] + w3 * b[3][0],
        w0 * b[0][1] + w1 * b[1][1] + w2 * b[2][1] + w3 * b[3][1],
    ]
}

/// Cubic Béziers through `d` (first and last points kept), leaving along `t1` and arriving against `t2`, within `tol`.
fn fit_cubics(d: &[P], t1: P, t2: P, tol: f64, depth: u32, out: &mut Vec<[P; 4]>) {
    let n = d.len();
    let (a, b) = (d[0], d[n - 1]);
    let seg = len(sub(b, a));
    if n == 2 {
        out.push([a, add(a, mul(t1, seg / 3.0)), add(b, mul(t2, seg / 3.0)), b]);
        return;
    }
    let mut u: Vec<f64> = {
        let mut acc = vec![0.0];
        for i in 1..n {
            acc.push(acc[i - 1] + len(sub(d[i], d[i - 1])));
        }
        let l = acc[n - 1].max(1e-12);
        acc.iter().map(|v| v / l).collect()
    };
    let generate = |u: &[f64]| -> [P; 4] {
        let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for (i, &t) in u.iter().enumerate() {
            let s = 1.0 - t;
            let (b0, b1, b2, b3) = (s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t);
            let (a1, a2) = (mul(t1, b1), mul(t2, b2));
            c00 += dot(a1, a1);
            c01 += dot(a1, a2);
            c11 += dot(a2, a2);
            let tmp = sub(d[i], add(mul(a, b0 + b1), mul(b, b2 + b3)));
            x0 += dot(a1, tmp);
            x1 += dot(a2, tmp);
        }
        let det = c00 * c11 - c01 * c01;
        let (mut al, mut ar) = if det.abs() > 1e-12 {
            ((x0 * c11 - x1 * c01) / det, (c00 * x1 - c01 * x0) / det)
        } else {
            (seg / 3.0, seg / 3.0)
        };
        // a handle pointing backwards or far beyond the stretch makes a loop or an overshoot: use a plain third
        if !(al > 1e-6 * seg && ar > 1e-6 * seg && al < 2.0 * seg && ar < 2.0 * seg) {
            al = seg / 3.0;
            ar = seg / 3.0;
        }
        [a, add(a, mul(t1, al)), add(b, mul(t2, ar)), b]
    };
    let worst = |bz: &[P; 4], u: &[f64]| -> (f64, usize) {
        let mut w = (0.0, n / 2);
        for i in 1..n - 1 {
            let e = len(sub(bezier(bz, u[i]), d[i]));
            if e > w.0 {
                w = (e, i);
            }
        }
        w
    };
    let mut bz = generate(&u);
    let (mut err, mut split) = worst(&bz, &u);
    if err <= tol {
        out.push(bz);
        return;
    }
    if err < tol * 6.0 {
        for _ in 0..6 {
            // Newton steps: each parameter moves to the nearest point of the curve
            for i in 1..n - 1 {
                let t = u[i];
                let q = bezier(&bz, t);
                let d1 = [
                    mul(sub(bz[1], bz[0]), 3.0),
                    mul(sub(bz[2], bz[1]), 3.0),
                    mul(sub(bz[3], bz[2]), 3.0),
                ];
                let s = 1.0 - t;
                let q1 = add(
                    add(mul(d1[0], s * s), mul(d1[1], 2.0 * s * t)),
                    mul(d1[2], t * t),
                );
                let q2 = add(
                    mul(sub(d1[1], d1[0]), 2.0 * s),
                    mul(sub(d1[2], d1[1]), 2.0 * t),
                );
                let num = dot(sub(q, d[i]), q1);
                let den = dot(q1, q1) + dot(sub(q, d[i]), q2);
                if den.abs() > 1e-12 {
                    u[i] = (t - num / den).clamp(0.0, 1.0);
                }
            }
            bz = generate(&u);
            (err, split) = worst(&bz, &u);
            if err <= tol {
                out.push(bz);
                return;
            }
        }
    }
    if depth > 40 || n < 4 {
        out.push(bz);
        return;
    }
    let split = split.clamp(1, n - 2);
    let tc = centre_tangent(d, split);
    fit_cubics(&d[..=split], t1, mul(tc, -1.0), tol, depth + 1, out);
    fit_cubics(&d[split..], tc, t2, tol, depth + 1, out);
}

/// Direction of travel at point `i`, from points about a window either side.
fn centre_tangent(d: &[P], i: usize) -> P {
    let reach = |dir: isize| -> P {
        let mut j = i as isize;
        loop {
            let k = j + dir;
            if k < 0 || k as usize >= d.len() {
                break;
            }
            j = k;
            if len(sub(d[j as usize], d[i])) >= WIN * 0.8 {
                break;
            }
        }
        d[j as usize]
    };
    unit(sub(reach(1), reach(-1)))
}

/// Douglas-Peucker on an open stretch; both ends are kept.
fn straight(d: &[P], tol: f64, out: &mut Vec<P>) {
    let (a, b) = (d[0], d[d.len() - 1]);
    let dir = sub(b, a);
    let l = len(dir);
    let (mut worst, mut wi) = (0.0, 0);
    for (i, &q) in d.iter().enumerate().take(d.len() - 1).skip(1) {
        let e = if l < 1e-12 {
            len(sub(q, a))
        } else {
            cross(dir, sub(q, a)).abs() / l
        };
        if e > worst {
            worst = e;
            wi = i;
        }
    }
    if worst > tol {
        straight(&d[..=wi], tol, out);
        straight(&d[wi..], tol, out);
    } else {
        out.push(a);
    }
}

/// A cubic as short straight lines (its start left out), each straying at most `flat` from the curve.
fn flatten(b: &[P; 4], flat: f64, depth: u32, out: &mut Vec<P>) {
    let dir = sub(b[3], b[0]);
    let l = len(dir);
    let off = |q: P| {
        if l < 1e-12 {
            len(sub(q, b[0]))
        } else {
            cross(dir, sub(q, b[0])).abs() / l
        }
    };
    // the curve stays within 3/4 of its handles' distance from the chord
    if depth >= 12 || 0.75 * off(b[1]).max(off(b[2])) <= flat {
        out.push(b[3]);
        return;
    }
    let m = |p: P, q: P| mul(add(p, q), 0.5);
    let (ab, bc, cd) = (m(b[0], b[1]), m(b[1], b[2]), m(b[2], b[3]));
    let (abc, bcd) = (m(ab, bc), m(bc, cd));
    let mid = m(abc, bcd);
    flatten(&[b[0], ab, abc, mid], flat, depth + 1, out);
    flatten(&[mid, bcd, cd, b[3]], flat, depth + 1, out);
}

/// Fit a closed outline (no repeated end point); the result is a closed polyline.
pub fn closed(p: &[P], f: &Fit) -> Vec<P> {
    run(p, true, f)
}

/// Fit an open line; its ends stay where they are.
pub fn open(p: &[P], f: &Fit) -> Vec<P> {
    run(p, false, f)
}

fn run(p: &[P], closed: bool, f: &Fit) -> Vec<P> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let path = Path::new(p, closed);
    let n = p.len();
    let mut cs = corners(&path, f.corner_rad);
    if !closed {
        cs.retain(|c| c.i != 0 && c.i != n - 1);
        cs.insert(
            0,
            Corner {
                i: 0,
                at: p[0],
                tangents: None,
                lines: None,
            },
        );
        cs.push(Corner {
            i: n - 1,
            at: p[n - 1],
            tangents: None,
            lines: None,
        });
    } else if cs.is_empty() {
        // a smooth loop: split it in two at opposite points, joined smoothly
        let half = path.s.partition_point(|&v| v < path.total / 2.0).min(n - 1);
        for i in [0, half] {
            let t = path.s[i];
            let tan = unit(sub(path.at(t + WIN), path.at(t - WIN)));
            cs.push(Corner {
                i,
                at: p[i],
                tangents: Some((tan, tan)),
                lines: None,
            });
        }
    }
    let m = cs.len();
    let spans = if closed { m } else { m - 1 };
    let mut out: Vec<P> = vec![];
    for k in 0..spans {
        let (c0, c1) = (cs[k], cs[(k + 1) % m]);
        let span = path.fwd(c0.i, c1.i);
        let span = if span <= 0.0 && closed {
            path.total
        } else {
            span
        };
        // the traced points in between; next to a corner that was moved, the rounded-off points (those still away
        // from the edge's line) are left out
        let mut inner: Vec<usize> = vec![];
        let mut j = c0.i;
        loop {
            j = (j + 1) % n;
            if j == c1.i {
                break;
            }
            inner.push(j);
        }
        let off = |q: P, base: P, dir: P| cross(dir, sub(q, base)).abs();
        let near = (3.0 * WIN).min(span * 0.45);
        let mut lo = 0;
        if let (Some((_, d0)), Some((_, l0))) = (c0.tangents, c0.lines) {
            while lo < inner.len()
                && path.fwd(c0.i, inner[lo]) < near
                && off(p[inner[lo]], l0, d0) > f.tol_px * 0.5
            {
                lo += 1;
            }
        }
        let mut hi = inner.len();
        if let (Some((d1, _)), Some((l1, _))) = (c1.tangents, c1.lines) {
            while hi > lo
                && path.fwd(inner[hi - 1], c1.i) < near
                && off(p[inner[hi - 1]], l1, d1) > f.tol_px * 0.5
            {
                hi -= 1;
            }
        }
        let mut d = vec![c0.at];
        d.extend(inner[lo..hi].iter().map(|&j| p[j]));
        d.push(c1.at);
        if f.smooth {
            let reach = (span / 3.0).min(WIN);
            let t1 = match c0.tangents {
                Some((_, out_dir)) => out_dir,
                None => unit(sub(path.at(path.s[c0.i] + reach), c0.at)),
            };
            let t2 = match c1.tangents {
                Some((in_dir, _)) => mul(in_dir, -1.0),
                None => unit(sub(path.at(path.s[c1.i] - reach), c1.at)),
            };
            let mut bz = vec![];
            fit_cubics(&d, t1, t2, f.tol_px, 0, &mut bz);
            out.push(c0.at);
            for b in &bz {
                flatten(b, f.flat_px, 0, &mut out);
            }
            out.pop(); // the next span starts there
        } else {
            straight(&d, f.tol_px, &mut out);
        }
    }
    if !closed {
        out.push(cs[m - 1].at);
    }
    out.dedup_by(|a, b| len(sub(*a, *b)) < 1e-9);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(smooth: bool) -> Fit {
        Fit {
            corner_rad: 40f64.to_radians(),
            tol_px: 0.4,
            smooth,
            flat_px: 0.05,
        }
    }

    /// Distance from q to the nearest point of a closed polyline.
    fn dist(poly: &[P], q: P) -> f64 {
        (0..poly.len())
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                let ab = sub(b, a);
                let t = (dot(sub(q, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
                len(sub(q, add(a, mul(ab, t))))
            })
            .fold(f64::MAX, f64::min)
    }

    /// A square with its corners rounded off by a pixel, as anti-aliasing leaves them, sampled every half pixel.
    fn soft_square() -> Vec<P> {
        let mut p = vec![];
        let (lo, hi, r) = (0.0, 40.0, 1.0);
        let k = 4;
        for side in 0..4 {
            for q in 0..((hi - lo - 2.0 * r) / 0.5) as usize {
                let t = lo + r + q as f64 * 0.5;
                p.push(match side {
                    0 => [t, lo],
                    1 => [hi, t],
                    2 => [hi - t + lo, hi],
                    _ => [lo, hi - t + lo],
                });
            }
            let c = match side {
                0 => [hi - r, lo + r],
                1 => [hi - r, hi - r],
                2 => [lo + r, hi - r],
                _ => [lo + r, lo + r],
            };
            let a0 = -std::f64::consts::FRAC_PI_2 + side as f64 * std::f64::consts::FRAC_PI_2;
            for q in 0..k {
                let a = a0 + std::f64::consts::FRAC_PI_2 * q as f64 / k as f64;
                p.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
            }
        }
        p
    }

    #[test]
    fn a_rounded_off_square_comes_back_with_sharp_corners_and_four_sides() {
        for smooth in [true, false] {
            let out = closed(&soft_square(), &fit(smooth));
            for c in [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]] {
                let near = out.iter().map(|&q| len(sub(q, c))).fold(f64::MAX, f64::min);
                assert!(near < 0.05, "smooth {smooth}: corner {c:?} off by {near}");
            }
            assert!(out.len() <= 8, "smooth {smooth}: {} points", out.len());
        }
    }

    #[test]
    fn a_circle_stays_round_and_never_bulges_past_the_tolerance() {
        let r = 30.0;
        let pts: Vec<P> = (0..400)
            .map(|i| {
                let a = i as f64 / 400.0 * std::f64::consts::TAU;
                [50.0 + r * a.cos(), 50.0 + r * a.sin()]
            })
            .collect();
        let out = closed(&pts, &fit(true));
        for q in &out {
            let e = (len(sub(*q, [50.0, 50.0])) - r).abs();
            assert!(e < 0.4, "{q:?} is {e} off the circle");
        }
        // and the polyline covers the circle everywhere
        for p in &pts {
            assert!(dist(&out, *p) < 0.45);
        }
        assert!(out.len() > 40, "smooth enough: {}", out.len());
    }

    #[test]
    fn a_shape_with_a_45_degree_bevel_keeps_every_corner_and_hugs_the_edge() {
        // the P of the logo in miniature: a square with one corner cut off at 45 degrees, traced at half-pixel steps
        let poly = [
            [0.0, 0.0],
            [30.0, 0.0],
            [40.0, 10.0],
            [40.0, 40.0],
            [0.0, 40.0],
        ];
        let mut pts = vec![];
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            let n = (len(sub(b, a)) / 0.5) as usize;
            for q in 0..n {
                pts.push(add(a, mul(sub(b, a), q as f64 / n as f64)));
            }
        }
        let out = closed(&pts, &fit(true));
        for c in poly {
            let near = out.iter().map(|&q| len(sub(q, c))).fold(f64::MAX, f64::min);
            assert!(near < 0.05, "corner {c:?} off by {near}");
        }
        for q in &out {
            assert!(dist(&poly, *q) < 0.05, "{q:?} strays from the edge");
        }
    }

    #[test]
    fn an_open_line_keeps_its_ends() {
        let pts: Vec<P> = (0..=20)
            .map(|i| [i as f64, (i as f64 * 0.3).sin()])
            .collect();
        let out = open(&pts, &fit(true));
        assert_eq!(out[0], pts[0]);
        assert_eq!(*out.last().unwrap(), pts[20]);
    }
}
