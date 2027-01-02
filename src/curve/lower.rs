//! Certified lowering (native curves plan, CV1b): a validated contour becomes a polyline in mm
//! whose Hausdorff distance from the curve is at most the requested tolerance (geometric part
//! proven, floating-point allowance included), and
//! then, once, integer points in 1/1000 mm for the polygon kernel.
//!
//! Bounds used, each one-sided and conservative:
//! - Line: exact (0).
//! - Arc: a chord of sweep `d` deviates by its sagitta `r (1 - cos(d / 2))`; the step is chosen so
//!   the sagitta is within the tolerance. No minimum step and no point cap that could break it.
//! - Cubic: by the convex hull property every curve point lies in the hull of the four control
//!   points, so its distance to the chord *segment* is at most the larger distance of the two
//!   handles to that segment (distance to a segment is convex). Every chord point is also near the
//!   curve: the curve runs from one chord end to the other, so its projection on the chord covers
//!   the chord and each chord point has a curve point within the same distance. A piece is split
//!   (de Casteljau, exact) until that bound is within the tolerance. Measuring against the segment,
//!   not the infinite line, keeps backtracking, loops and cusps honest.
//!
//! A floating-point allowance (64 ε times the largest coordinate the arithmetic touches: curve
//! bounds, arc centres plus radii, cubic control points) is reserved from the tolerance and added
//! to the reported bound. It is an allowance, not a formal proof; exact-arithmetic checks found
//! the arc error within it, and the arc step and sagitta use cancellation-free forms. Work is
//! bounded by
//! [`LowerLimits`]: exhausting it, or a cancellation, is an error, never a coarser result.
use super::*;

/// Largest subdivision depth for one cubic piece (2^-30 of its parameter range).
const MAX_DEPTH: u32 = 30;
/// How often (in output points) the cancellation callback is polled.
const POLL_EVERY: usize = 256;
/// Worst XY error of rounding a millimetre point to the 1/1000 mm grid: half a unit on each axis.
pub const QUANT_ERR_MM: f64 = 0.000_5 * std::f64::consts::SQRT_2;
/// Integer kernel units per millimetre.
const S: f64 = 1000.0;

/// Resource limits for one lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LowerLimits {
    /// Most output points in total.
    pub max_points: usize,
}

impl Default for LowerLimits {
    fn default() -> Self {
        LowerLimits {
            max_points: 4_000_000,
        }
    }
}

/// Why a lowering did not produce a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LowerError {
    Curve(CurveError),
    /// More points than [`LowerLimits::max_points`], or a piece deeper than the depth limit.
    TooMuchWork,
    Cancelled,
    /// Rounding to the kernel grid left too little: an open contour of one point, or a closed
    /// one of fewer than three points or with every point on one line. Refused, never handed on as a degenerate ring.
    Collapsed,
}

impl std::fmt::Display for LowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LowerError::Curve(e) => e.fmt(f),
            LowerError::TooMuchWork => {
                write!(f, "the curve needs more points than the limit allows")
            }
            LowerError::Cancelled => write!(f, "cancelled"),
            LowerError::Collapsed => write!(f, "the shape is too small to keep at 1/1000 mm"),
        }
    }
}

impl std::error::Error for LowerError {}

impl From<CurveError> for LowerError {
    fn from(e: CurveError) -> Self {
        LowerError::Curve(e)
    }
}

/// A lowered contour in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Lowered {
    /// Points in order. For a closed contour the start point is not repeated at the end.
    pub pts: Vec<Pt>,
    pub closed: bool,
    /// `seg_start[i]` is the index in `pts` of segment `i`'s first point (node `i`), so nodes and
    /// arclength anchors map onto the polyline exactly. A closed contour's last segment ends on
    /// point 0.
    pub seg_start: Vec<usize>,
    /// Bound on the distance between the curve and the polyline, in mm: the geometric part is
    /// proven, the floating-point allowance is included.
    pub max_err_mm: f64,
}

impl Lowered {
    /// Round once to the kernel grid (1/1000 mm) as a flat `x, y, x, y, …` list, dropping
    /// consecutive duplicates that rounding creates (node indices are not kept by this view). The
    /// returned bound (mm) adds [`QUANT_ERR_MM`] to [`Lowered::max_err_mm`]. A result that collapsed
    /// (see [`LowerError::Collapsed`]) is refused.
    pub fn to_kernel(&self) -> Result<(Vec<i64>, f64), LowerError> {
        self.to_kernel_at().map(|(pts, bound, _)| (pts, bound))
    }

    /// [`Lowered::to_kernel`] with which of its points each node is at, in order. Nodes that round to one point are at that one. A node
    /// that rounds to the first point of a closed contour on the way back to it is at the count of the points: once round.
    pub fn to_kernel_at(&self) -> Result<(Vec<i64>, f64, Vec<usize>), LowerError> {
        let mut out: Vec<i64> = Vec::with_capacity(self.pts.len() * 2);
        let last = (!self.closed).then(|| self.pts.len().saturating_sub(1));
        let mut nodes = self.seg_start.iter().copied().chain(last).peekable();
        let mut at = Vec::with_capacity(self.seg_start.len() + 1);
        for (k, p) in self.pts.iter().enumerate() {
            let (x, y) = (p[0] * S, p[1] * S);
            // Validated contours stay inside MAX_ABS_MM; check again rather than trust the caller.
            if !(x.is_finite() && y.is_finite())
                || x.abs() > MAX_ABS_MM * S
                || y.abs() > MAX_ABS_MM * S
            {
                return Err(LowerError::Curve(CurveError::OutOfRange { seg: None }));
            }
            let q = [x.round() as i64, y.round() as i64];
            let n = out.len();
            if !(n >= 2 && out[n - 2] == q[0] && out[n - 1] == q[1]) {
                out.extend_from_slice(&q);
            }
            while nodes.next_if_eq(&k).is_some() {
                at.push(out.len() / 2 - 1);
            }
        }
        if self.closed && out.len() >= 4 && out[..2] == out[out.len() - 2..] {
            out.truncate(out.len() - 2);
        }
        let n = out.len() / 2;
        // Collapse means no extent left: too few points, or (closed) every point on one line. A
        // self-crossing ring whose lobes cancel (a figure eight) has zero net area but is not
        // collapsed; topology belongs to the kernel boundary (CV3a).
        let collapsed = if self.closed {
            n < 3 || {
                let (x0, y0) = (out[0] as i128, out[1] as i128);
                let (dx, dy) = (out[2] as i128 - x0, out[3] as i128 - y0);
                (2..n).all(|k| {
                    dx * (out[2 * k + 1] as i128 - y0) - dy * (out[2 * k] as i128 - x0) == 0
                })
            }
        } else {
            n < 2
        };
        if collapsed {
            return Err(LowerError::Collapsed);
        }
        Ok((out, self.max_err_mm + QUANT_ERR_MM, at))
    }
}

impl Contour {
    /// The legacy adapter: integer kernel points (1/1000 mm, flat `x, y, …`, as `LoopData::pts`)
    /// as a contour of lines. Repeated consecutive points are skipped; a closed list gets its
    /// closing line. Lowering the result and rounding gives the same points back, less those
    /// repeats and an explicit closing point, so legacy shapes pass through native consumers
    /// unchanged. An odd number of values is refused.
    pub fn from_kernel(pts: &[i64], closed: bool) -> Result<Contour, CurveError> {
        if !pts.len().is_multiple_of(2) {
            return Err(CurveError::OddCoordinates);
        }
        let mut it = pts
            .chunks_exact(2)
            .map(|c| [c[0] as f64 / S, c[1] as f64 / S]);
        let start = it.next().ok_or(CurveError::Empty)?;
        let mut c = Contour::new(start);
        let mut last = start;
        for p in it {
            if p != last {
                c.segs.push(Seg::Line { to: p });
                last = p;
            }
        }
        if closed {
            if last != start {
                c.segs.push(Seg::Line { to: start });
            }
            c.closed = true;
        }
        c.validate()?;
        Ok(c)
    }

    /// Lower to a polyline within `tol_mm` (Hausdorff, mm). Validates first. `cancel` is polled
    /// regularly; when it returns true the lowering stops with [`LowerError::Cancelled`].
    pub fn lower(
        &self,
        tol_mm: f64,
        limits: LowerLimits,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Lowered, LowerError> {
        self.lower_with(tol_mm, limits, cancel, lower_cubic_halving)
    }

    /// As [`Contour::lower`], within the same tolerance, but with chords of a cubic as long as the tolerance allows instead of
    /// halving it: about a third fewer points on a letter's outline. For a reader whose own work grows with the points.
    pub(crate) fn lower_sparse(
        &self,
        tol_mm: f64,
        limits: LowerLimits,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Lowered, LowerError> {
        self.lower_with(tol_mm, limits, cancel, lower_cubic_sparse)
    }

    fn lower_with(
        &self,
        tol_mm: f64,
        limits: LowerLimits,
        cancel: &dyn Fn() -> bool,
        cubic: fn(&mut Writer, [Pt; 4], f64) -> Result<(), LowerError>,
    ) -> Result<Lowered, LowerError> {
        if !(tol_mm.is_finite() && tol_mm > 0.0) {
            return Err(CurveError::BadTolerance.into());
        }
        self.validate()?;
        // Floating-point allowance, relative to the largest magnitude the arithmetic touches;
        // kept out of the geometric budget and added to the reported bound.
        let b = self.bounds();
        let mut size = b.iter().fold(1.0f64, |m, v| m.max(v.abs()));
        for (i, s) in self.segs.iter().enumerate() {
            match *s {
                Seg::Line { .. } => {}
                Seg::Arc { to, bulge } => {
                    let g = arc_geom(self.seg_from(i), to, bulge);
                    size = size.max(g.center[0].abs().max(g.center[1].abs()) + g.radius);
                }
                Seg::Cubic { c1, c2, .. } => {
                    for v in [c1[0], c1[1], c2[0], c2[1]] {
                        size = size.max(v.abs());
                    }
                }
            }
        }
        let round_err = 64.0 * f64::EPSILON * size;
        let geo_tol = tol_mm - round_err;
        if geo_tol <= 0.0 {
            return Err(CurveError::BadTolerance.into());
        }
        let mut w = Writer {
            pts: vec![self.start],
            limits,
            cancel,
            max_err: 0.0,
        };
        let mut seg_start = Vec::with_capacity(self.segs.len());
        for (i, s) in self.segs.iter().enumerate() {
            seg_start.push(w.pts.len() - 1);
            let from = self.seg_from(i);
            match *s {
                Seg::Line { to } => w.push(to)?,
                Seg::Arc { to, bulge } => lower_arc(&mut w, from, to, bulge, geo_tol)?,
                Seg::Cubic { c1, c2, to } => {
                    cubic(&mut w, [from, c1, c2, to], geo_tol)?;
                }
            }
        }
        if self.closed {
            // The last point is the start again (bitwise, by closure).
            w.pts.pop();
        }
        Ok(Lowered {
            pts: w.pts,
            closed: self.closed,
            seg_start,
            max_err_mm: w.max_err + round_err,
        })
    }
}

struct Writer<'a> {
    pts: Vec<Pt>,
    limits: LowerLimits,
    cancel: &'a dyn Fn() -> bool,
    max_err: f64,
}

impl Writer<'_> {
    fn push(&mut self, p: Pt) -> Result<(), LowerError> {
        if self.pts.len() >= self.limits.max_points {
            return Err(LowerError::TooMuchWork);
        }
        if self.pts.len().is_multiple_of(POLL_EVERY) && (self.cancel)() {
            return Err(LowerError::Cancelled);
        }
        self.pts.push(p);
        Ok(())
    }
}

/// Number of equal chords for an arc of radius `r` and sweep `sweep` within `tol`.
pub(crate) fn arc_chords(r: f64, sweep: f64, tol: f64) -> f64 {
    if tol >= 2.0 * r {
        return 1.0;
    }
    // Largest step whose sagitta 2 r sin²(step / 4) is within tol (no cancellation for small
    // tol / r, unlike acos(1 - tol / r)).
    let step = 4.0 * (tol / (2.0 * r)).sqrt().min(1.0).asin();
    (sweep.abs() / step).ceil().max(1.0)
}

fn lower_arc(w: &mut Writer, from: Pt, to: Pt, b: f64, tol: f64) -> Result<(), LowerError> {
    let g = arc_geom(from, to, b);
    let n = arc_chords(g.radius, g.sweep, tol);
    if n > w.limits.max_points.saturating_sub(w.pts.len()) as f64 {
        return Err(LowerError::TooMuchWork);
    }
    let mut n = n as usize;
    // The rounded step may leave the sagitta a few ulps over; one more chord fixes that.
    if n < usize::MAX && 2.0 * g.radius * (g.sweep / n as f64 / 4.0).sin().powi(2) > tol {
        n += 1;
    }
    let d = g.sweep / n as f64;
    for k in 1..n {
        let a = g.a0 + d * k as f64;
        w.push([
            g.center[0] + g.radius * a.cos(),
            g.center[1] + g.radius * a.sin(),
        ])?;
    }
    w.push(to)?;
    let sagitta = 2.0 * g.radius * (d / 4.0).sin().powi(2);
    w.max_err = w.max_err.max(sagitta);
    Ok(())
}

/// Distance from `p` to the segment `a`–`b`.
pub(crate) fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let ab = sub(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    if l2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
    dist(p, lerp(a, b, t))
}

/// Bound on the Hausdorff distance between a cubic and its chord segment (proven, before rounding).
pub(crate) fn cubic_flatness(p: [Pt; 4]) -> f64 {
    seg_dist(p[1], p[0], p[3]).max(seg_dist(p[2], p[0], p[3]))
}

fn lower_cubic_halving(w: &mut Writer, p: [Pt; 4], tol: f64) -> Result<(), LowerError> {
    lower_cubic(w, p, tol, 0)
}

/// The parts of a cubic before and after `t`.
fn split_cubic(p: [Pt; 4], t: f64) -> ([Pt; 4], [Pt; 4]) {
    let (p01, p12, p23) = (
        lerp(p[0], p[1], t),
        lerp(p[1], p[2], t),
        lerp(p[2], p[3], t),
    );
    let (a, b) = (lerp(p01, p12, t), lerp(p12, p23, t));
    let m = lerp(a, b, t);
    ([p[0], p01, a, m], [m, b, p23, p[3]])
}

/// Bound on the Hausdorff distance between a cubic and its chord, as [`cubic_flatness`] but closer when both handles stand over
/// the chord: the curve then stays over it too, and its height is `3t(1-t)²` of the first handle's plus `3t²(1-t)` of the
/// second's, so at most `3t(1-t) <= 3/4` of the higher one's.
fn cubic_height(p: [Pt; 4]) -> f64 {
    let flat = cubic_flatness(p);
    let chord = sub(p[3], p[0]);
    let l2 = chord[0] * chord[0] + chord[1] * chord[1];
    let over = |q: Pt| {
        let d = sub(q, p[0]);
        (0.0..=l2).contains(&(d[0] * chord[0] + d[1] * chord[1]))
    };
    if l2 > 0.0 && over(p[1]) && over(p[2]) {
        0.75 * flat
    } else {
        flat
    }
}

/// Chords from the start, each as long as `tol` allows (to 1/4096 of what is left of the curve).
fn lower_cubic_sparse(w: &mut Writer, p: [Pt; 4], tol: f64) -> Result<(), LowerError> {
    let mut rest = p;
    loop {
        let height = cubic_height(rest);
        if height <= tol {
            w.max_err = w.max_err.max(height);
            return w.push(p[3]);
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..12 {
            let t = (lo + hi) / 2.0;
            if cubic_height(split_cubic(rest, t).0) <= tol {
                lo = t;
            } else {
                hi = t;
            }
        }
        if lo == 0.0 {
            // a chord shorter than the search can find: halve what is left
            return lower_cubic(w, rest, tol, 0);
        }
        let (chord, after) = split_cubic(rest, lo);
        w.max_err = w.max_err.max(cubic_height(chord));
        w.push(chord[3])?;
        rest = after;
    }
}

fn lower_cubic(w: &mut Writer, p: [Pt; 4], tol: f64, depth: u32) -> Result<(), LowerError> {
    let flat = cubic_flatness(p);
    if flat <= tol {
        w.max_err = w.max_err.max(flat);
        return w.push(p[3]);
    }
    if depth >= MAX_DEPTH {
        return Err(LowerError::TooMuchWork);
    }
    let (p01, p12, p23) = (
        lerp(p[0], p[1], 0.5),
        lerp(p[1], p[2], 0.5),
        lerp(p[2], p[3], 0.5),
    );
    let (a, b) = (lerp(p01, p12, 0.5), lerp(p12, p23, 0.5));
    let m = lerp(a, b, 0.5);
    lower_cubic(w, [p[0], p01, a, m], tol, depth + 1)?;
    lower_cubic(w, [m, b, p23, p[3]], tol, depth + 1)
}

#[cfg(test)]
mod tests;
