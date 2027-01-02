//! Meetings solved in closed form: line with line, line with arc, arc with arc. A cubic on one line is a line here, cut
//! at its turning points into pieces that each run one way.
use super::*;
use std::f64::consts::TAU;

/// A straight piece of a segment: from `a` to `b`, over the segment's parameters `t0` to `t1`.
pub(super) struct LinePiece {
    pub a: Pt,
    pub b: Pt,
    pub t0: f64,
    pub t1: f64,
    /// For a piece of a cubic on one line: how far along `a` to `b` (0 to 1) each of the cubic's four control points
    /// lies, so that the way along at the cubic's parameter `t` is their Bernstein sum. It rises from 0 at `t0` to 1 at
    /// `t1`. `None` for a line, whose parameter is the way along.
    pub map: Option<[f64; 4]>,
}

impl LinePiece {
    /// The segment's parameter at the fraction `s` of the way from `a` to `b`.
    fn param(&self, s: f64) -> f64 {
        let Some(q) = self.map else {
            return self.t0 + s.clamp(0.0, 1.0) * (self.t1 - self.t0);
        };
        if s <= 0.0 {
            return self.t0;
        }
        if s >= 1.0 {
            return self.t1;
        }
        let (mut lo, mut hi) = (self.t0, self.t1);
        for _ in 0..64 {
            let m = 0.5 * (lo + hi);
            let u = 1.0 - m;
            let x = u * u * u * q[0]
                + 3.0 * u * u * m * q[1]
                + 3.0 * u * m * m * q[2]
                + m * m * m * q[3];
            if x < s {
                lo = m;
            } else {
                hi = m;
            }
        }
        0.5 * (lo + hi)
    }
}

/// What a closed form says of its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(super) enum Found {
    /// Every meeting, but for an end that lies on the other segment (`ends`).
    All,
    /// It has a meeting inside both segments that it can't place within the tolerance: the pair has to be searched instead.
    Unsure,
}

impl Found {
    pub(super) fn and(self, other: Found) -> Found {
        if self == Found::Unsure {
            self
        } else {
            other
        }
    }
}

/// How a segment is solved.
pub(super) enum Shape {
    Lines(Vec<LinePiece>),
    Arc,
    Cubic,
}

pub(super) fn shape(g: &Geo, tol: f64) -> Shape {
    match *g {
        Geo::Line { a, b } => Shape::Lines(vec![LinePiece {
            a,
            b,
            t0: 0.0,
            t1: 1.0,
            map: None,
        }]),
        Geo::Arc { .. } => Shape::Arc,
        Geo::Cubic { p } => straight(g, &p, tol).map_or(Shape::Cubic, Shape::Lines),
    }
}

/// The pieces of a cubic whose control points all lie on one line (within an eighth of `tol`), each running one way.
fn straight(g: &Geo, p: &[Pt; 4], tol: f64) -> Option<Vec<LinePiece>> {
    let far = p[1..]
        .iter()
        .copied()
        .max_by(|x, y| dist(*x, p[0]).total_cmp(&dist(*y, p[0])))?;
    let l = dist(far, p[0]);
    if l <= 0.0 {
        return None;
    }
    let u = mul(sub(far, p[0]), 1.0 / l);
    if p.iter().any(|&q| cross(u, sub(q, p[0])).abs() > tol / 8.0) {
        return None;
    }
    // where the way along the line turns back: the roots of its derivative
    let x = p.map(|q| dot(sub(q, p[0]), u));
    let (d0, d1, d2) = (x[1] - x[0], x[2] - x[1], x[3] - x[2]);
    let mut cuts = vec![0.0];
    let mut turns = quad_roots(d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0);
    turns.retain(|t| *t > 0.0 && *t < 1.0);
    turns.sort_by(f64::total_cmp);
    cuts.extend(turns);
    cuts.push(1.0);
    let mut pieces = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (g.eval(w[0]), g.eval(w[1]));
        let ext = dist(a, b);
        if ext <= 4.0 * tol {
            continue;
        }
        let dir = mul(sub(b, a), 1.0 / ext);
        pieces.push(LinePiece {
            a,
            b,
            t0: w[0],
            t1: w[1],
            map: Some(p.map(|q| dot(sub(q, a), dir) / ext)),
        });
    }
    (!pieces.is_empty()).then_some(pieces)
}

/// The real roots of `a t² + b t + c`.
fn quad_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return Vec::new();
    }
    if a.abs() <= 1e-14 * scale {
        return if b.abs() > 1e-14 * scale {
            vec![-c / b]
        } else {
            Vec::new()
        };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return Vec::new();
    }
    let q = -0.5 * (b + b.signum() * disc.sqrt());
    let mut r = vec![q / a];
    if q != 0.0 {
        r.push(c / q);
    }
    r
}

/// Two straight pieces: where their lines cross, or the stretch they share when one lies along the other.
pub(super) fn line_line(
    ga: &Geo,
    gb: &Geo,
    pa: &LinePiece,
    pb: &LinePiece,
    tol: f64,
    out: &mut Vec<Raw>,
) -> Found {
    let (d1, d2) = (sub(pa.b, pa.a), sub(pb.b, pb.a));
    let (l1, l2) = (len(d1), len(d2));
    if l1 <= 0.0 || l2 <= 0.0 {
        return Found::All;
    }
    let (w0, w1) = (sub(pb.a, pa.a), sub(pb.b, pa.a));
    // (whether the shorter one lies along the longer: the other way round a little turn of the short one counts many times)
    let (v0, v1) = (sub(pa.a, pb.a), sub(pa.b, pb.a));
    let along = if l1 >= l2 {
        cross(d1, w0).abs().max(cross(d1, w1).abs()) <= tol * l1
    } else {
        cross(d2, v0).abs().max(cross(d2, v1).abs()) <= tol * l2
    };
    if along {
        // b lies along a's line: its two ends as fractions of a
        let (s0, s1) = (dot(w0, d1) / (l1 * l1), dot(w1, d1) / (l1 * l1));
        let on_b = |s: f64| {
            if (s1 - s0).abs() * l1 > tol {
                ((s - s0) / (s1 - s0)).clamp(0.0, 1.0)
            } else {
                0.5
            }
        };
        let (lo, hi) = (s0.min(s1).max(0.0), s0.max(s1).min(1.0));
        let span = (hi - lo) * l1;
        let mut put = |s: f64, kind: Meet| {
            out.push(Raw::at(ga, gb, pa.param(s), pb.param(on_b(s)), kind));
        };
        if span > tol {
            put(lo, Meet::OverlapStart);
            put(hi, Meet::OverlapEnd);
        } else if span >= -tol {
            put((0.5 * (lo + hi)).clamp(0.0, 1.0), Meet::Touch);
        }
        return Found::All;
    }
    let den = cross(d1, d2);
    if den == 0.0 {
        return Found::All;
    }
    let (s, u) = (cross(w0, d2) / den, cross(w0, d1) / den);
    if s < -tol / l1 || s > 1.0 + tol / l1 || u < -tol / l2 || u > 1.0 + tol / l2 {
        return Found::All;
    }
    let inside = s > 0.0 && s < 1.0 && u > 0.0 && u < 1.0;
    // Along b by the foot of a's point, not by `u`: at a small angle both fractions carry a rounding error along the lines, each
    // its own, and the two points would lie apart.
    let s = s.clamp(0.0, 1.0);
    let u = dot(sub(add(pa.a, mul(d1, s)), pb.a), d2) / (l2 * l2);
    let (ta, tb) = (pa.param(s), pb.param(u.clamp(0.0, 1.0)));
    let h = Raw::at(ga, gb, ta, tb, kind_at(ga, gb, ta, tb));
    if h.resid <= tol {
        out.push(h);
    } else if inside {
        return Found::Unsure;
    }
    Found::All
}

/// The place on an arc nearest the point `q` of its circle, and whether `q` is between its ends.
fn arc_foot(g: &Geo, q: Pt) -> Option<(f64, bool)> {
    let Geo::Arc { a, b, .. } = *g else {
        return None;
    };
    let end = if dist(q, a) <= dist(q, b) { 0.0 } else { 1.0 };
    Some(arc_param(g, q, 0.0).map_or((end, false), |t| (t, t > 0.0 && t < 1.0)))
}

/// The parameter of the point `q` of an arc's circle on the arc, when it is on it (within `tol` along the circle).
pub(super) fn arc_param(g: &Geo, q: Pt, tol: f64) -> Option<f64> {
    let Geo::Arc {
        c, r, a0, sweep, ..
    } = *g
    else {
        return None;
    };
    let ang = (q[1] - c[1]).atan2(q[0] - c[0]);
    let turned = if sweep > 0.0 {
        (ang - a0).rem_euclid(TAU)
    } else {
        (a0 - ang).rem_euclid(TAU)
    };
    let slack = if r > 0.0 { tol / r } else { 0.0 };
    if turned <= sweep.abs() + slack {
        Some((turned / sweep.abs()).min(1.0))
    } else if turned >= TAU - slack {
        Some(0.0)
    } else {
        None
    }
}

/// The place on `to`, a line or an arc, of the point `q` that lies on it.
fn place_on(to: &Geo, q: Pt, tol: f64) -> Option<f64> {
    let foot = match *to {
        Geo::Line { a, b } => {
            let d = sub(b, a);
            Some((dot(sub(q, a), d) / dot(d, d)).clamp(0.0, 1.0))
        }
        Geo::Arc { c, r, .. } if (dist(q, c) - r).abs() <= tol => arc_param(to, q, tol),
        Geo::Arc { .. } => None,
        Geo::Cubic { .. } => Some(general::nearest_in(to, q, 0.0, 1.0).0),
    };
    foot.filter(|&f| dist(to.eval(f), q) <= tol)
}

/// How long (mm) a stretch has to be that two arcs run along each other, to be one and not a touch.
const STRETCH_MM: f64 = 1e-3;

/// The stretch along which an arc and another segment are one within the tolerance, as their places at its two ends, in `ga`'s
/// direction. Two flat arcs that were cut from one have centres far more than the tolerance apart, and only this says that they are one.
pub(super) fn stretch(ga: &Geo, gb: &Geo, tol: f64) -> Option<[(f64, f64); 2]> {
    let mut on: Vec<(f64, f64)> = Vec::new();
    for t in [0.0, 1.0] {
        on.extend(place_on(gb, ga.eval(t), tol).map(|f| (t, f)));
        on.extend(place_on(ga, gb.eval(t), tol).map(|f| (f, t)));
    }
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (lo, hi) = (*on.first()?, *on.last()?);
    if dist(ga.eval(lo.0), ga.eval(hi.0)) <= STRETCH_MM {
        return None;
    }
    let (b0, b1) = (lo.1.min(hi.1), lo.1.max(hi.1));
    let together = (1..8).all(|k| {
        let q = ga.eval(lo.0 + (hi.0 - lo.0) * f64::from(k) / 8.0);
        place_on(gb, q, tol).is_some_and(|t| t >= b0 && t <= b1)
    });
    together.then_some([lo, hi])
}

/// The ends of each segment that lie on the other but belong to no meeting found so far: a line that stops just short of
/// the point where it would touch an arc is within the tolerance of it all the same.
pub(super) fn ends(ga: &Geo, gb: &Geo, tol: f64, out: &mut Vec<Raw>) {
    for (from, to, swapped) in [(ga, gb, false), (gb, ga, true)] {
        for t in [0.0, 1.0] {
            let q = from.eval(t);
            let Some(foot) = place_on(to, q, tol) else {
                continue;
            };
            let (ta, tb) = if swapped { (foot, t) } else { (t, foot) };
            let h = Raw::at(ga, gb, ta, tb, kind_at(ga, gb, ta, tb));
            if !out.iter().any(|o| same_place(ga, gb, o, &h, tol)) {
                out.push(h);
            }
        }
    }
}

/// A straight piece of `gl` with the arc `garc`. `swapped`: the arc is the first curve of the pair.
pub(super) fn line_arc(
    gl: &Geo,
    garc: &Geo,
    piece: &LinePiece,
    swapped: bool,
    tol: f64,
    out: &mut Vec<Raw>,
) -> Found {
    let Geo::Arc { c, r, .. } = *garc else {
        return Found::All;
    };
    let d = sub(piece.b, piece.a);
    let l = len(d);
    if l <= 0.0 {
        return Found::All;
    }
    let u = mul(d, 1.0 / l);
    let w = sub(c, piece.a);
    // the foot of the centre on the line, and how far the line passes from the centre
    let (foot, h) = (dot(w, u), cross(u, w).abs());
    if h > r + tol {
        return Found::All;
    }
    let touching = r - h <= tol;
    let half = if touching {
        0.0
    } else {
        ((r - h) * (r + h)).sqrt()
    };
    let along: &[f64] = if touching {
        &[foot]
    } else {
        &[foot - half, foot + half]
    };
    let mut found = Found::All;
    for &x in along {
        if x < -tol || x > l + tol {
            continue;
        }
        let q = add(piece.a, mul(u, x.clamp(0.0, l)));
        let Some(t_arc) = arc_param(garc, q, tol) else {
            continue;
        };
        let t_line = piece.param(x.clamp(0.0, l) / l);
        let kind = if touching {
            Meet::Touch
        } else {
            kind_at(gl, garc, t_line, t_arc)
        };
        let hit = if swapped {
            Raw::at(garc, gl, t_arc, t_line, kind)
        } else {
            Raw::at(gl, garc, t_line, t_arc, kind)
        };
        if hit.resid <= tol {
            out.push(hit);
        } else if x > 0.0 && x < l && t_arc > 0.0 && t_arc < 1.0 {
            found = Found::Unsure;
        }
    }
    found
}

/// Two arcs: where their circles cross or touch, or the stretches they share on one circle.
///
/// The circles are solved from the centre of the smaller one. Seen from a large one the crossings lie in nearly one direction, and
/// rounding moves them along it by many times what it moves them off it. A crossing found is then refined on both arcs before it is
/// judged, because near a touch the closed form loses digits from either centre.
pub(super) fn arc_arc(ga: &Geo, gb: &Geo, tol: f64, out: &mut Vec<Raw>) -> Found {
    let (Geo::Arc { c: c1, r: r1, .. }, Geo::Arc { c: c2, r: r2, .. }) = (*ga, *gb) else {
        return Found::All;
    };
    if dist(c1, c2) <= tol && (r1 - r2).abs() <= tol {
        one_circle(ga, gb, tol, out);
        return Found::All;
    }
    let (c, r, other, large) = if r1 <= r2 {
        (c1, r1, c2, r2)
    } else {
        (c2, r2, c1, r1)
    };
    let dc = sub(other, c);
    let d = len(dc);
    if d <= 0.0 || d > r + large + tol || d < large - r - tol {
        return Found::All;
    }
    let u = mul(dc, 1.0 / d);
    let mut found = Found::All;
    let mut put = |q: Pt, touch: bool| {
        let (Some((ta, on_a)), Some((tb, on_b))) = (arc_foot(ga, q), arc_foot(gb, q)) else {
            return;
        };
        let (ta, tb) = if touch {
            (ta, tb)
        } else {
            let (ta, tb, _) = general::refine(ga, gb, ta, tb, [0.0, 1.0], [0.0, 1.0], tol);
            (ta, tb)
        };
        let kind = if touch {
            Meet::Touch
        } else {
            kind_at(ga, gb, ta, tb)
        };
        let h = Raw::at(ga, gb, ta, tb, kind);
        if h.resid <= tol {
            out.push(h);
        } else if on_a && on_b {
            found = Found::Unsure;
        }
    };
    if r + large - d <= tol {
        // side by side: the point between them on the line of centres
        put(add(c, mul(u, 0.5 * (r + (d - large)))), true);
    } else if d - (large - r) <= tol {
        // one inside the other: the point where they touch is beyond the smaller one's centre
        put(sub(c, mul(u, 0.5 * (r + (large - d)))), true);
    } else {
        let a = ((d - large) * (d + large) + r * r) / (2.0 * d);
        let h = ((r - a) * (r + a)).max(0.0).sqrt();
        let m = add(c, mul(u, a));
        let n = [-u[1] * h, u[0] * h];
        put(add(m, n), false);
        put(sub(m, n), false);
    }
    found
}

/// Two arcs of one circle: the stretches both cover, and the points where one ends as the other begins.
fn one_circle(ga: &Geo, gb: &Geo, tol: f64, out: &mut Vec<Raw>) {
    let (
        Geo::Arc {
            c, r, a0, sweep, ..
        },
        Geo::Arc {
            a: b_from,
            sweep: sweep_b,
            ..
        },
    ) = (*ga, *gb)
    else {
        return;
    };
    let (sa, sb) = (sweep.abs(), sweep_b.abs());
    // angles are measured from a's start, the way a turns
    let ang = (b_from[1] - c[1]).atan2(b_from[0] - c[0]);
    let b_start = if sweep > 0.0 {
        (ang - a0).rem_euclid(TAU)
    } else {
        (a0 - ang).rem_euclid(TAU)
    };
    let same_way = (sweep > 0.0) == (sweep_b > 0.0);
    // b covers [lo, lo + sb]; its parameter there
    let lo = if same_way { b_start } else { b_start - sb };
    let on_b = |phi: f64| {
        let f = ((phi - lo) / sb).clamp(0.0, 1.0);
        if same_way {
            f
        } else {
            1.0 - f
        }
    };
    let slack = if r > 0.0 { tol / r } else { 0.0 };
    for turn in [-TAU, 0.0, TAU] {
        let (s, e) = ((lo + turn).max(0.0), (lo + turn + sb).min(sa));
        let span = e - s;
        let mut put = |phi: f64, kind: Meet| {
            let ta = (phi / sa).clamp(0.0, 1.0);
            out.push(Raw::at(ga, gb, ta, on_b(phi - turn), kind));
        };
        if span > slack {
            put(s, Meet::OverlapStart);
            put(e, Meet::OverlapEnd);
        } else if span >= -slack {
            put(0.5 * (s + e), Meet::Touch);
        }
    }
}
