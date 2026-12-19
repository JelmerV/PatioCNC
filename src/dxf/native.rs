//! CV2b: DXF entities as native contours, for the curve-keeping import (opt-in until CV4b). Lines, arcs, polyline bulges
//! and non-rational splines up to degree 3 are kept exactly (a spline span is its Bézier form, a quadratic raised to a
//! cubic). An ellipse, and an arc under a non-uniform block scale, become cubics within
//! [`TRANSFORM_TOL_MM`](crate::model::native::TRANSFORM_TOL_MM), and the error is the shape's bound `ce`. What cannot
//! be kept exactly (a rational or higher-degree spline, a spline given only by fit points, bad knots) keeps the legacy
//! polyline and is named in the import's warnings; weights are never taken as 1.
use super::{Ent, M, P};
use crate::curve::{arc_geom, Contour, Seg, MAX_ABS_MM, MAX_BULGE, MIN_BULGE, MIN_LEN_MM};
use crate::i18n::tr;
use crate::model::native::{affine, TRANSFORM_TOL_MM};
use std::f64::consts::{PI, TAU};

/// Why an entity, or a shape joined from it, stayed a polyline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Lost {
    Rational,
    Degree,
    Knots,
    FitPoints,
    Geometry,
    TooManyPoints,
}

impl Lost {
    pub(super) fn label(self) -> String {
        match self {
            Lost::Rational => tr("rational (weighted) spline"),
            Lost::Degree => tr("spline of degree above 3"),
            Lost::Knots => tr("spline with unusable knots"),
            Lost::FitPoints => tr("spline given by fit points only"),
            Lost::Geometry => tr("curve out of range or degenerate"),
            Lost::TooManyPoints => tr("curve needing too many points"),
        }
        .to_string()
    }
}

/// The native form of a path, joined along with its points.
#[derive(Clone, Debug)]
pub(super) enum Native {
    /// The contour in drawing millimetres and the approximation bound spent on it (0 = exact).
    Kept {
        c: Contour,
        ce: f64,
    },
    Lost(Lost),
    /// Nothing to draw (a zero-length entity): joins as nothing, as its points do.
    Empty,
}

/// Segments with their start, joined end to start: a gap too short for a segment is closed by moving the next start
/// (its effect is added to the bound), a longer one by a straight line, as the polyline import joins points. A gap of at
/// most [`NOISE_MM`] is the rounding of the file's own numbers (an arc's end from its angle meeting a line's end) and
/// spends nothing.
#[derive(Default)]
pub(super) struct Build {
    start: Option<P>,
    segs: Vec<Seg>,
    pub(super) ce: f64,
}

/// Gaps up to this (mm) are floating-point rounding, a millionth of the µm grid.
const NOISE_MM: f64 = 1e-9;

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// How far a segment's points can move when its start moves by `gap` and its end stays: at most the gap for a line or
/// a cubic (a Bernstein weight is at most 1); for an arc the shape turns and scales about its end, so a point moves at
/// most its distance from the end times gap / chord, and that distance is at most the chord times max(1, |bulge|).
fn moved(seg: &Seg, gap: f64) -> f64 {
    match seg {
        Seg::Arc { bulge, .. } => gap * bulge.abs().max(1.0),
        _ => gap,
    }
}

impl Build {
    fn is_empty(&self) -> bool {
        self.start.is_none()
    }

    fn end(&self) -> Option<P> {
        self.segs.last().map(Seg::to).or(self.start)
    }

    /// Add `seg`, drawn from `from`. A segment too short to be valid is left out; the next one then starts where this
    /// one would have, within its length.
    pub(super) fn push(&mut self, from: P, seg: Seg) {
        let extent = match seg {
            Seg::Cubic { c1, c2, to } => dist(from, c1).max(dist(from, c2)).max(dist(from, to)),
            s => dist(from, s.to()),
        };
        if extent < MIN_LEN_MM {
            return;
        }
        match self.end() {
            None => self.start = Some(from),
            Some(end) => {
                let gap = dist(end, from);
                if gap >= MIN_LEN_MM {
                    self.segs.push(Seg::Line { to: from });
                } else if gap > NOISE_MM {
                    self.ce += moved(&seg, gap);
                }
            }
        }
        self.segs.push(seg);
    }

    /// Append every segment of `c`.
    pub(super) fn extend(&mut self, c: &Contour) {
        for (i, s) in c.segs.iter().enumerate() {
            self.push(c.seg_from(i), *s);
        }
    }

    /// The contour, closed if asked: an end short of the start gets a line back, or its last segment moved onto it.
    pub(super) fn finish(self, closed: bool) -> Result<(Contour, f64), Lost> {
        let (c, ce) = self.unchecked(closed)?;
        c.validate().map_err(|_| Lost::Geometry)?;
        Ok((c, ce))
    }

    /// [`Build::finish`] without validating: for a contour still in drawing units, which [`map`] validates in
    /// millimetres (a range in drawing units means nothing).
    fn unchecked(mut self, closed: bool) -> Result<(Contour, f64), Lost> {
        let start = self.start.ok_or(Lost::Geometry)?;
        if closed {
            let end = self.end().unwrap_or(start);
            let gap = dist(end, start);
            if gap >= MIN_LEN_MM {
                self.segs.push(Seg::Line { to: start });
            } else if let Some(last) = self.segs.last_mut() {
                if gap > NOISE_MM {
                    self.ce += moved(last, gap);
                }
                last.set_to(start);
            }
        }
        let c = Contour {
            start,
            segs: self.segs,
            closed,
        };
        Ok((c, self.ce))
    }
}

/// An arc or line from `from` to `to` with `bulge`. A bulge too small for an arc is a line, off by at most its sagitta,
/// which is added to the bound; the range of an arc's circle is checked in millimetres by [`map`].
fn bulge_seg(b: &mut Build, from: P, to: P, bulge: f64) -> Result<(), Lost> {
    if bulge.abs() > MAX_BULGE || !bulge.is_finite() {
        return Err(Lost::Geometry);
    }
    if bulge.abs() <= MIN_BULGE {
        // off by at most the sagitta
        b.ce += bulge.abs() * dist(from, to) / 2.0;
        b.push(from, Seg::Line { to });
        return Ok(());
    }
    // an arc whose circle leaves the range once mapped becomes a line in `map`
    b.push(from, Seg::Arc { to, bulge });
    Ok(())
}

/// The arc of circle `c`, radius `r`, counter-clockwise from angle `a0` to `a1` (radians, `a1 > a0`), in pieces of at
/// most half a turn. A whole turn ends exactly where it starts.
fn arc(b: &mut Build, c: P, r: f64, a0: f64, a1: f64) -> Result<(), Lost> {
    let at = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
    let full = (a1 - a0 - TAU).abs() < 1e-9;
    let n = (((a1 - a0) / PI).ceil() as usize)
        .clamp(1, 4)
        .max(if full { 2 } else { 1 });
    let step = (a1 - a0) / n as f64;
    let first = at(a0);
    let mut from = first;
    for k in 1..=n {
        let to = if full && k == n {
            first
        } else {
            at(a0 + step * k as f64)
        };
        bulge_seg(b, from, to, (step / 4.0).tan())?;
        from = to;
    }
    Ok(())
}

/// Vertices with bulges as segments (a bulge belongs to the segment leaving its vertex).
fn bulged(b: &mut Build, v: &[(P, f64)], closed: bool) -> Result<(), Lost> {
    let n = v.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segs {
        let (p0, bulge) = v[i];
        bulge_seg(b, p0, v[(i + 1) % n].0, bulge)?;
    }
    Ok(())
}

/// The Bézier spans of a non-rational B-spline over its domain `[knots[p], knots[n]]`: each span's control points are
/// the spline's blossom at its end knots (de Boor's algorithm with one argument per level), exact up to rounding.
fn spline(b: &mut Build, p: usize, knots: &[f64], ctrl: &[P]) -> Result<(), Lost> {
    let n = ctrl.len();
    if !(1..=3).contains(&p) {
        return Err(Lost::Degree);
    }
    if n <= p
        || knots.len() != n + p + 1
        || knots.windows(2).any(|w| !(w[1] >= w[0]))
        || knots[n] <= knots[p]
    {
        return Err(Lost::Knots);
    }
    let blossom = |k: usize, us: &[f64]| -> P {
        let mut d: Vec<P> = (0..=p).map(|j| ctrl[k - p + j]).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let (lo, hi) = (knots[k - p + j], knots[k + 1 + j - r]);
                let a = if hi > lo {
                    (us[r - 1] - lo) / (hi - lo)
                } else {
                    0.0
                };
                d[j] = [
                    (1.0 - a) * d[j - 1][0] + a * d[j][0],
                    (1.0 - a) * d[j - 1][1] + a * d[j][1],
                ];
            }
        }
        d[p]
    };
    for k in p..n {
        let (u0, u1) = (knots[k], knots[k + 1]);
        if u1 <= u0 {
            continue;
        }
        // control point j of the span: the blossom at u0 taken p − j times and u1 taken j times
        let q: Vec<P> = (0..=p)
            .map(|j| {
                let us: Vec<f64> = (0..p).map(|i| if i < p - j { u0 } else { u1 }).collect();
                blossom(k, &us)
            })
            .collect();
        let seg = match p {
            1 => Seg::Line { to: q[1] },
            2 => Seg::Cubic {
                c1: [
                    q[0][0] + 2.0 / 3.0 * (q[1][0] - q[0][0]),
                    q[0][1] + 2.0 / 3.0 * (q[1][1] - q[0][1]),
                ],
                c2: [
                    q[2][0] + 2.0 / 3.0 * (q[1][0] - q[2][0]),
                    q[2][1] + 2.0 / 3.0 * (q[1][1] - q[2][1]),
                ],
                to: q[2],
            },
            _ => Seg::Cubic {
                c1: q[1],
                c2: q[2],
                to: q[3],
            },
        };
        b.push(q[0], seg);
    }
    Ok(())
}

/// The polyline vertices of a LWPOLYLINE: each starts at a code 10, and a code 42 (bulge) follows its vertex.
pub(super) fn lw_vertices(e: &Ent) -> Vec<(P, f64)> {
    let mut v: Vec<(P, f64)> = Vec::new();
    let mut x = None;
    for (c, val) in &e.g {
        let Some(f) = val.parse::<f64>().ok().filter(|v| v.abs() < 1e9) else {
            continue;
        };
        match c {
            10 => x = Some(f),
            20 => {
                if let Some(px) = x.take() {
                    v.push(([px, f], 0.0));
                }
            }
            42 => {
                if let Some(l) = v.last_mut() {
                    l.1 = f;
                }
            }
            _ => {}
        }
    }
    v
}

/// The vertices of a POLYLINE from the VERTEX entities after it (mesh and spline-frame vertices left out).
pub(super) fn poly_vertices(after: &[Ent]) -> Vec<(P, f64)> {
    after
        .iter()
        .take_while(|vt| vt.kind != "SEQEND")
        .filter(|vt| vt.kind == "VERTEX" && vt.flag() & (16 | 64 | 128) == 0)
        .filter_map(|vt| Some(([vt.f(10)?, vt.f(20)?], vt.f(42).unwrap_or(0.0))))
        .collect()
}

/// The native form of the path the legacy import just made from `ents[0]` (with the vertices after it, for a
/// POLYLINE), in the drawing's millimetres through `m`. `None` for an entity this module does not read. The contour is
/// built in the entity's own drawing units: `MIN_LEN_MM` and the rounding allowance apply there, before `m`.
pub(super) fn piece(ents: &[Ent], m: &M) -> Option<Native> {
    let e = ents.first()?;
    let pt = |x: i32, y: i32| Some([e.f(x)?, e.f(y)?]);
    let mut b = Build::default();
    // the local frame in which the entity is drawn, before `m`
    let mut local = M([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let built = match e.kind.as_str() {
        "LINE" => {
            let (a, z) = (pt(10, 20)?, pt(11, 21)?);
            b.push(a, Seg::Line { to: z });
            Ok(false)
        }
        "CIRCLE" => arc(&mut b, pt(10, 20)?, e.f(40)?, 0.0, TAU).map(|_| true),
        "ARC" => {
            let (c, r) = (pt(10, 20)?, e.f(40)?);
            let a0 = e.f(50)?.to_radians().rem_euclid(TAU);
            let mut a1 = e.f(51)?.to_radians().rem_euclid(TAU);
            if a1 <= a0 {
                a1 += TAU;
            }
            arc(&mut b, c, r, a0, a1).map(|_| false)
        }
        "ELLIPSE" => {
            let (c, ax, ratio) = (pt(10, 20)?, pt(11, 21)?, e.f(40)?);
            let (t0, t1) = (e.f(41).unwrap_or(0.0), e.f(42).unwrap_or(TAU));
            let (t0, mut t1) = if (t1 - t0 - TAU).abs() < 1e-9 {
                (t0.rem_euclid(TAU), t0.rem_euclid(TAU) + TAU)
            } else {
                (t0.rem_euclid(TAU), t1.rem_euclid(TAU))
            };
            if t1 <= t0 {
                t1 += TAU;
            }
            let full = (t1 - t0 - TAU).abs() < 1e-6;
            // the unit circle's arc, mapped onto the major axis and `ratio` times its perpendicular
            local = M([ax[0], ax[1], -ratio * ax[1], ratio * ax[0], c[0], c[1]]);
            arc(
                &mut b,
                [0.0, 0.0],
                1.0,
                t0,
                if full { t0 + TAU } else { t1 },
            )
            .map(|_| full)
        }
        "LWPOLYLINE" => {
            let closed = e.flag() & 1 != 0;
            bulged(&mut b, &lw_vertices(e), closed).map(|_| closed)
        }
        "POLYLINE" => {
            let closed = e.flag() & 1 != 0;
            bulged(&mut b, &poly_vertices(&ents[1..]), closed).map(|_| closed)
        }
        "SPLINE" => {
            let ctrl: Vec<P> = e
                .all(10)
                .into_iter()
                .zip(e.all(20))
                .map(|(x, y)| [x, y])
                .collect();
            let w = e.all(41);
            let rational = w.iter().any(|v| *v != w[0]);
            if ctrl.len() < 2 {
                Err(Lost::FitPoints)
            } else if rational || (!w.is_empty() && w.len() != ctrl.len()) {
                Err(Lost::Rational)
            } else {
                let p = e.f(71).unwrap_or(3.0);
                if p.fract() != 0.0 || !(1.0..=3.0).contains(&p) {
                    Err(Lost::Degree)
                } else {
                    spline(&mut b, p as usize, &e.all(40), &ctrl).map(|_| e.flag() & 1 != 0)
                }
            }
        }
        _ => return None,
    };
    if built.is_ok() && b.is_empty() {
        return Some(Native::Empty);
    }
    Some(match built.and_then(|closed| b.unchecked(closed)) {
        Err(l) => Native::Lost(l),
        Ok((c, ce)) => map(c, ce, &m.after(&local)),
    })
}

/// `c` mapped by `m`: exact for a similarity; arcs become cubics within the tolerance otherwise, adding the error made.
fn map(mut c: Contour, mut ce: f64, m: &M) -> Native {
    let scale = t_scale(m);
    // an arc whose circle, mapped, leaves the range (its centre is written as I/J) becomes a line when it is that flat:
    // off by at most its sagitta, which must be within the tolerance; a curved one keeps the shape a polyline. Checked in
    // millimetres, after the drawing's units and any block scale
    for i in 0..c.segs.len() {
        if let Seg::Arc { to, bulge } = c.segs[i] {
            let from = c.seg_from(i);
            let g = arc_geom(from, to, bulge);
            let cm = m.ap(g.center);
            let reach = cm[0].abs().max(cm[1].abs()) + g.radius * scale;
            if !(reach.is_finite() && reach <= MAX_ABS_MM) {
                let sagitta = bulge.abs() * dist(from, to) / 2.0;
                if !(sagitta * scale <= TRANSFORM_TOL_MM) {
                    return Native::Lost(Lost::Geometry);
                }
                ce += sagitta;
                c.segs[i] = Seg::Line { to };
            }
        }
    }
    let [a, b2, c2, d, e, f] = m.0;
    match c.transformed(&affine(a, b2, c2, d, e, f), TRANSFORM_TOL_MM) {
        Ok((t, _)) => Native::Kept {
            c: t.contour,
            ce: ce * scale + t.max_err_mm,
        },
        Err(_) => Native::Lost(Lost::Geometry),
    }
}

/// The largest stretch of `m`, which magnifies an error already made before it.
fn t_scale(m: &M) -> f64 {
    let [a, b, c, d, e, f] = m.0;
    affine(a, b, c, d, e, f).max_scale()
}

/// Two native forms joined end to start: lost if either is. The pieces cover different parts of the contour, so the
/// larger of their bounds holds for both, plus what joining moves.
pub(super) fn cat(a: Native, b: Native) -> Native {
    match (a, b) {
        (Native::Kept { c: x, ce: ex }, Native::Kept { c: y, ce: ey }) => {
            let mut bld = Build {
                ce: ex.max(ey),
                ..Build::default()
            };
            bld.extend(&x);
            bld.extend(&y);
            match bld.finish(false) {
                Ok((c, ce)) => Native::Kept { c, ce },
                Err(l) => Native::Lost(l),
            }
        }
        (Native::Lost(l), _) | (_, Native::Lost(l)) => Native::Lost(l),
        (Native::Empty, n) | (n, Native::Empty) => n,
    }
}

/// The native form reversed.
pub(super) fn rev(n: Native) -> Native {
    match n {
        Native::Kept { c, ce } => Native::Kept {
            c: c.reversed().0,
            ce,
        },
        l => l,
    }
}

/// The native form closed, as a joined chain whose ends meet.
pub(super) fn close(n: Native) -> Native {
    match n {
        Native::Kept { c, ce } => {
            let mut bld = Build {
                ce,
                ..Build::default()
            };
            bld.extend(&c);
            match bld.finish(true) {
                Ok((c, ce)) => Native::Kept { c, ce },
                Err(l) => Native::Lost(l),
            }
        }
        l => l,
    }
}
