//! Native curve contours (native curves plan, CV1a): a start point and ordered line, circular arc and
//! cubic Bézier segments, open or closed, in millimetres (stock or part-local frame, Y up).
//!
//! This module is pure math: validation, evaluation, tangents, split, reverse, transforms, bounds,
//! length and signed area. Nothing here is persisted, drawn or machined yet; lowering to the integer
//! kernel with a certified tolerance is CV1b. Coordinates stay `f64` millimetres; the 1/1000 mm
//! integer boundary is crossed once, later, by the lowering.
//!
//! Conventions:
//! - Each segment runs from the previous segment's end (the contour's `start` for the first) to its
//!   own `to`.
//! - An arc is stored as its end point and signed bulge `b = tan(sweep / 4)`, counter-clockwise
//!   positive in the Y-up frame. The centre and radius are derived, never stored.
//! - A closed contour's last segment ends exactly (bitwise) on `start`; [`Contour::close`] makes it
//!   so. Closure is checked by [`Contour::validate`], never assumed.
//! - `bounds`, `signed_area` and `eval` assume a validated contour: on invalid input they
//!   terminate but may return non-finite or partial results. `length`, `split`, `transformed`
//!   and `lower` validate and refuse.
//! - Nodes are addressed by index: node 0 is `start`, node `i` is the end of segment `i - 1`. A
//!   closed contour has `segs.len()` nodes (its last end is node 0), an open one `segs.len() + 1`.
//! - A contour may store a type for every node ([`NodeType`], `nodes::types`). It is no geometry: nothing that measures,
//!   lowers or cuts a contour reads it. Every operation here carries the types with their nodes. Code outside this module
//!   that changes `segs` or `closed` itself must do so before types are set: [`Contour::validate`] refuses a list of types
//!   that does not match the nodes.

pub mod beside;
mod build;
pub(crate) mod corners;
mod edit;
pub mod fit;
mod intersect;
mod lower;
mod nodes;
mod numbers;
mod ops;
pub mod pen;
pub mod primitive;
pub mod recover;
mod route;
mod sides;
mod slots;
mod snap;
#[cfg(test)]
mod tests;

pub use build::{Builder, NOISE_MM};
pub use corners::{CornerCut, Cornered, Origin};
pub use edit::{Handle, SegKind};
#[cfg(test)]
pub(crate) use intersect::tests::flat as flat_tests;
pub use intersect::{
    seg_crossings, Along, CrossError, CrossLimits, Crossing, Hit, Meet, HIT_TOL_MM, TANGENT_TOL,
};
pub use lower::{LowerError, LowerLimits, Lowered, QUANT_ERR_MM};
pub use nodes::{
    Edited, JoinEnds, Joined, Moves, Nearest, NodeHandle, NodeType, SegType, SMOOTH_TOL,
};
pub use numbers::{Numbers, MAX_NUMBER};
pub(crate) use ops::arc_cubic_rel_err;
pub use ops::{arc_to_cubics, Affine, Remap, Transformed, MAX_LEN_PIECES};
pub(crate) use route::{Knots, Route};
pub(crate) use sides::Sides;
pub use slots::Slot;
pub use snap::{CrossingsNear, SnapKind, SnapPoint};

/// A point or vector in millimetres.
pub type Pt = [f64; 2];

/// Largest coordinate magnitude accepted, in mm: inside the integer kernel's 32-bit range
/// (`clip::I32_LIMIT`, about 536 m in 1/1000 mm) with margin for offsets.
pub const MAX_ABS_MM: f64 = 500_000.0;
/// Smallest segment chord or control extent, in mm, below which a segment is degenerate.
pub const MIN_LEN_MM: f64 = 1e-6;
/// Bulges at or below this magnitude are a straight line written as an arc: refused, use a line.
pub const MIN_BULGE: f64 = 1e-9;
/// Largest bulge magnitude, `tan(sweep / 4)`: a sweep of about 359.9°. A full circle is two arcs.
pub const MAX_BULGE: f64 = 2000.0;
/// How far apart (mm) the centres and radii of arcs may be and still be one circle
/// ([`Contour::circle`]): a fifth of the 0.005 mm source share. Each arc is compared with the
/// first and the result is their mean, so a drawn arc may lie up to about four times this from
/// the circle returned, still inside the share. Bulges written to six decimals stay within it up
/// to about 470 mm of radius for quarter arcs (270 mm for eighths); a larger circle so written
/// is not one, and Bore skips it.
pub const CIRCLE_TOL_MM: f64 = 1e-3;

/// One segment of a contour, from the previous end point to `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Line {
        to: Pt,
    },
    /// Circular arc with signed bulge `tan(sweep / 4)`, counter-clockwise positive.
    Arc {
        to: Pt,
        bulge: f64,
    },
    /// Cubic Bézier with control points `c1`, `c2`.
    Cubic {
        c1: Pt,
        c2: Pt,
        to: Pt,
    },
}

impl Seg {
    pub fn to(&self) -> Pt {
        match *self {
            Seg::Line { to } | Seg::Arc { to, .. } | Seg::Cubic { to, .. } => to,
        }
    }

    /// Move the end point (keeping an arc's bulge and a cubic's handles).
    pub fn set_to(&mut self, p: Pt) {
        match self {
            Seg::Line { to } | Seg::Arc { to, .. } | Seg::Cubic { to, .. } => *to = p,
        }
    }
}

/// Why a contour or segment is not valid. Carries the segment index where it applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveError {
    Empty,
    NotFinite {
        seg: Option<usize>,
    },
    OutOfRange {
        seg: Option<usize>,
    },
    Degenerate {
        seg: usize,
    },
    BulgeTooSmall {
        seg: usize,
    },
    BulgeTooLarge {
        seg: usize,
    },
    NotClosed,
    BadTolerance,
    /// A segment or node index outside the contour.
    NoSuchSeg,
    /// Split parameter outside the open interval (0, 1).
    BadParam,
    /// A transform that collapses the plane (zero or near-zero determinant) or is not finite.
    SingularMap,
    /// A flat coordinate list with an odd number of values.
    OddCoordinates,
    /// Work limit reached (subdivision depth or piece count): refused, never a coarse result.
    TooMuchWork,
    /// An arc too long to become one cubic within the tolerance: split it first.
    NeedsSplit {
        seg: usize,
    },
    /// A node edit would leave fewer than two nodes.
    TooFewNodes,
    /// A node edit would leave a closed contour with no area.
    NoArea,
    /// An arc radius under half the arc's chord.
    RadiusTooSmall,
    /// Smooth: the node is an end of an open contour (it has one side).
    EndNode,
    /// Smooth: no cubic meets at the node (lines and arcs have no handle to align).
    NoHandle,
    /// Smooth: the direction through the node is not defined (its neighbours and handles all lie on it).
    NoDirection,
    /// Symmetric: a line or an arc is on one side of the node, so there is no second handle.
    OneHandle,
    /// Break: the node is an end of an open contour already.
    AlreadyEnd,
    /// Join: a node that is not an end of an open contour.
    NotAnEnd,
    /// The stored node types are not one per node.
    NodeTypes,
    /// The node numbers are not one per node.
    NodeNumbers,
}

impl std::fmt::Display for CurveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let at =
            |seg: &Option<usize>| seg.map_or(String::new(), |i| format!(" (segment {})", i + 1));
        match self {
            CurveError::Empty => write!(f, "the contour has no segments"),
            CurveError::NotFinite { seg } => write!(f, "a coordinate is not a number{}", at(seg)),
            CurveError::OutOfRange { seg } => {
                write!(f, "geometry is outside the supported range{}", at(seg))
            }
            CurveError::Degenerate { seg } => write!(f, "segment {} has no length", seg + 1),
            CurveError::BulgeTooSmall { seg } => write!(
                f,
                "segment {} is a straight line written as an arc",
                seg + 1
            ),
            CurveError::BulgeTooLarge { seg } => {
                write!(f, "segment {} is an arc of nearly a full turn", seg + 1)
            }
            CurveError::NotClosed => write!(f, "the contour does not end where it starts"),
            CurveError::BadTolerance => write!(f, "the tolerance must be a positive number"),
            CurveError::NoSuchSeg => write!(f, "no such segment"),
            CurveError::NeedsSplit { seg } => write!(
                f,
                "segment {} is too long an arc for one curve piece: split it first",
                seg + 1
            ),
            CurveError::BadParam => write!(f, "the split position must lie inside the segment"),
            CurveError::SingularMap => write!(f, "the transform flattens the drawing"),
            CurveError::OddCoordinates => write!(f, "a point is missing its Y coordinate"),
            CurveError::TooMuchWork => write!(f, "the curve needs more work than the limit allows"),
            CurveError::TooFewNodes => write!(f, "a curve needs at least two nodes"),
            CurveError::NoArea => write!(f, "the closed curve would enclose no area"),
            CurveError::RadiusTooSmall => write!(
                f,
                "the radius is less than half the distance between the arc's ends"
            ),
            CurveError::EndNode => write!(f, "an end of an open curve has one side"),
            CurveError::NoHandle => write!(f, "no curve segment meets at the node"),
            CurveError::NoDirection => write!(f, "the direction through the node is not defined"),
            CurveError::OneHandle => write!(f, "a line or an arc is on one side of the node"),
            CurveError::AlreadyEnd => write!(f, "the node is an end of the curve already"),
            CurveError::NotAnEnd => write!(f, "the node is not an end of an open curve"),
            CurveError::NodeTypes => write!(f, "the node types are not one per node"),
            CurveError::NodeNumbers => write!(f, "the node numbers are not one per node"),
        }
    }
}

impl std::error::Error for CurveError {}

/// The circle an arc segment lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcGeom {
    pub center: Pt,
    pub radius: f64,
    /// Angle of the start point about the centre, radians.
    pub a0: f64,
    /// Signed sweep, radians, counter-clockwise positive, `|sweep| < 2π`.
    pub sweep: f64,
}

/// The circle through `from` and `to` with bulge `b`. Callers validate `b` and the chord first.
pub fn arc_geom(from: Pt, to: Pt, b: f64) -> ArcGeom {
    let c = sub(to, from);
    let chord = len(c);
    let m = mid(from, to);
    // Centre = midpoint + left normal of the chord * (1 - b²) / (4 b).
    let k = (1.0 - b * b) / (4.0 * b);
    let center = [m[0] - c[1] * k, m[1] + c[0] * k];
    let radius = chord * (1.0 + b * b) / (4.0 * b.abs());
    ArcGeom {
        center,
        radius,
        a0: (from[1] - center[1]).atan2(from[0] - center[0]),
        sweep: 4.0 * b.atan(),
    }
}

/// A validated-or-not contour. Construct freely, then [`validate`](Contour::validate) before use.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub start: Pt,
    pub segs: Vec<Seg>,
    pub closed: bool,
    /// The type of each node, or empty when none is stored: every node is then what its handles say. Read it with
    /// [`Contour::node_type`].
    types: Vec<NodeType>,
    /// The permanent numbers of the nodes. Every operation here carries them.
    numbers: Numbers,
}

impl Contour {
    pub fn new(start: Pt) -> Self {
        Contour::of(start, Vec::new(), false)
    }

    /// A new contour of these parts as they are, without node types: not checked ([`Contour::validate`]).
    pub fn of(start: Pt, segs: Vec<Seg>, closed: bool) -> Self {
        Contour {
            start,
            segs,
            closed,
            types: Vec::new(),
            numbers: Numbers::default(),
        }
    }

    pub fn line(mut self, to: Pt) -> Self {
        self.push(Seg::Line { to });
        self
    }

    pub fn arc(mut self, to: Pt, bulge: f64) -> Self {
        self.push(Seg::Arc { to, bulge });
        self
    }

    pub fn cubic(mut self, c1: Pt, c2: Pt, to: Pt) -> Self {
        self.push(Seg::Cubic { c1, c2, to });
        self
    }

    /// Adds `seg` at the end of an open contour.
    fn push(&mut self, seg: Seg) {
        let end = self.segs.len();
        self.segs.push(seg);
        self.numbers.grow(end + 1);
        if !self.types.is_empty() {
            self.types.push(NodeType::Corner);
            self.types[end] = self.read_type(end);
        }
    }

    /// Mark closed. The last segment's end must already equal `start` to within [`MIN_LEN_MM`];
    /// it is then snapped bitwise onto `start`. Otherwise [`CurveError::NotClosed`]. Moving an
    /// arc's end moves its circle by up to `|bulge| / 4` times the snap (about 0.0005 mm at
    /// [`MAX_BULGE`]): callers closing near-full arcs should end them exactly.
    pub fn close(mut self) -> Result<Self, CurveError> {
        let start = self.start;
        let last = self.segs.last_mut().ok_or(CurveError::Empty)?;
        let end = last.to();
        if !start[0].is_finite() || !start[1].is_finite() {
            return Err(CurveError::NotFinite { seg: None });
        }
        if !end[0].is_finite() || !end[1].is_finite() {
            return Err(CurveError::NotFinite {
                seg: Some(self.segs.len() - 1),
            });
        }
        if dist(end, start) > MIN_LEN_MM {
            return Err(CurveError::NotClosed);
        }
        last.set_to(start);
        self.closed = true;
        self.numbers.shrink(self.segs.len() + 1);
        if !self.types.is_empty() {
            // the two ends are one node now, as its handles say
            self.types.truncate(self.segs.len());
            self.types[0] = self.read_type(0);
        }
        Ok(self)
    }

    /// Start point of segment `i` (for `i` past the end, the contour's end point).
    pub fn seg_from(&self, i: usize) -> Pt {
        match i.checked_sub(1).and_then(|k| self.segs.get(k)) {
            Some(s) => s.to(),
            None if i == 0 => self.start,
            None => self.end(),
        }
    }

    pub fn end(&self) -> Pt {
        self.segs.last().map_or(self.start, Seg::to)
    }

    pub fn node_count(&self) -> usize {
        if self.closed {
            self.segs.len()
        } else {
            self.segs.len() + 1
        }
    }

    /// Whether it is made of straight lines alone.
    pub fn only_lines(&self) -> bool {
        self.segs.iter().all(|s| matches!(s, Seg::Line { .. }))
    }

    /// The permanent numbers of the nodes.
    pub fn numbers(&self) -> &Numbers {
        &self.numbers
    }

    /// Puts `numbers` on the nodes, when they are as many.
    pub(crate) fn renumber(&mut self, numbers: Numbers) {
        if numbers.fit(self.node_count()) {
            self.numbers = numbers;
        }
    }

    /// Gives `out`, made from this contour, the numbers and the types of its nodes: node `from` went to `to` for each pair of
    /// `nodes`, and the others are new.
    fn carry(&self, out: &mut Contour, nodes: impl IntoIterator<Item = (usize, usize)> + Clone) {
        self.carry_numbers(out, nodes.clone());
        self.carry_types(out, nodes);
    }

    /// [`Contour::carry`] for the numbers alone, for an edit after which a node that stays has another type.
    fn carry_numbers(&self, out: &mut Contour, nodes: impl IntoIterator<Item = (usize, usize)>) {
        out.numbers = (self.numbers).carried(self.node_count(), out.node_count(), nodes);
    }

    /// Node `n`'s position.
    pub fn node(&self, n: usize) -> Option<Pt> {
        (n < self.node_count()).then(|| self.seg_from(n))
    }

    /// Check every invariant: finite, in range, non-degenerate, bulge range, closure, one type per node or none.
    pub fn validate(&self) -> Result<(), CurveError> {
        if self.segs.is_empty() {
            return Err(CurveError::Empty);
        }
        check_pt(self.start, None)?;
        for i in 0..self.segs.len() {
            self.check_seg(i)?;
        }
        if self.closed && self.end() != self.start {
            return Err(CurveError::NotClosed);
        }
        if !self.types.is_empty() && self.types.len() != self.node_count() {
            return Err(CurveError::NodeTypes);
        }
        if !self.numbers.fit(self.node_count()) {
            return Err(CurveError::NodeNumbers);
        }
        Ok(())
    }

    /// What [`Contour::validate`] checks of segment `i` alone: finite, in range, with a length, a bulge in range.
    fn check_seg(&self, i: usize) -> Result<(), CurveError> {
        let seg = Some(i);
        let from = self.seg_from(i);
        match *self.segs.get(i).ok_or(CurveError::NoSuchSeg)? {
            Seg::Line { to } => {
                check_pt(to, seg)?;
                if dist(from, to) < MIN_LEN_MM {
                    return Err(CurveError::Degenerate { seg: i });
                }
            }
            Seg::Arc { to, bulge } => {
                check_pt(to, seg)?;
                if !bulge.is_finite() {
                    return Err(CurveError::NotFinite { seg });
                }
                if dist(from, to) < MIN_LEN_MM {
                    return Err(CurveError::Degenerate { seg: i });
                }
                if bulge.abs() <= MIN_BULGE {
                    return Err(CurveError::BulgeTooSmall { seg: i });
                }
                if bulge.abs() > MAX_BULGE {
                    return Err(CurveError::BulgeTooLarge { seg: i });
                }
                // The whole circle must stay in range, not only the end points: its centre is
                // written as I/J and offset. So an arc of radius above about MAX_ABS_MM is
                // refused even when nearly flat; importers turn such a bulge into a line and
                // report the deviation (at most the sagitta).
                let g = arc_geom(from, to, bulge);
                let reach = g.center[0].abs().max(g.center[1].abs()) + g.radius;
                if !reach.is_finite() || reach > MAX_ABS_MM {
                    return Err(CurveError::OutOfRange { seg });
                }
            }
            Seg::Cubic { c1, c2, to } => {
                for p in [c1, c2, to] {
                    check_pt(p, seg)?;
                }
                let extent = [c1, c2, to]
                    .iter()
                    .map(|&p| dist(from, p))
                    .fold(0.0, f64::max);
                if extent < MIN_LEN_MM {
                    return Err(CurveError::Degenerate { seg: i });
                }
            }
        }
        Ok(())
    }

    /// Point on segment `i` at parameter `t` in [0, 1] (`None` past the last segment). Arcs are
    /// parametrized by angle and clamp `t` to [0, 1]; lines and cubics extrapolate outside it.
    pub fn eval(&self, i: usize, t: f64) -> Option<Pt> {
        Some(seg_eval(self.seg_from(i), self.segs.get(i)?, t))
    }

    /// Derivative with respect to `t` on segment `i` (not normalized). Unlike [`eval`](Self::eval)
    /// it does not clamp arcs: past an arc's ends it is the derivative of the extended circle.
    pub fn deriv(&self, i: usize, t: f64) -> Option<Pt> {
        Some(seg_deriv(self.seg_from(i), self.segs.get(i)?, t))
    }

    /// Unit tangent on segment `i` at `t`, or `None` where the derivative vanishes (a cusp or a
    /// coincident control point). At an end of a cubic whose handle lies on the end point the
    /// limit direction is used (towards the other handle, then the other end); an interior cusp
    /// has no tangent.
    pub fn tangent(&self, i: usize, t: f64) -> Option<Pt> {
        seg_tangent(self.seg_from(i), self.segs.get(i)?, t)
    }

    /// The exact circle of centre `c` and radius `r` (mm): two half arcs turning counter-clockwise from the point on its
    /// right, closed, the form [`Contour::circle`] reads back as `(c, r)` (what the Circle tool draws, native curves
    /// CV2d increment 4). Validated: a radius under [`MIN_LEN_MM`] or out of range is refused.
    pub fn circle_of(c: Pt, r: f64) -> Result<Contour, CurveError> {
        if !(r.is_finite() && r >= MIN_LEN_MM) {
            return Err(CurveError::Degenerate { seg: 0 });
        }
        let k = Contour::new([c[0] + r, c[1]])
            .arc([c[0] - r, c[1]], 1.0)
            .arc([c[0] + r, c[1]], 1.0)
            .close()?;
        k.validate()?;
        Ok(k)
    }

    /// The circle a closed contour draws: centre and radius, when every segment is an arc of one
    /// circle turning one way once round. Arcs count as one circle when their centres and radii
    /// agree within [`CIRCLE_TOL_MM`], so a circle written with rounded bulges (0.414214) is one;
    /// the result is their mean. Cubics that look round are not a circle: nothing is fitted.
    pub fn circle(&self) -> Option<(Pt, f64)> {
        if !self.closed {
            return None;
        }
        let (mut c0, mut r0, mut turn) = (None::<Pt>, 0.0, 0.0);
        let (mut sum, mut rsum) = ([0.0, 0.0], 0.0);
        for (i, s) in self.segs.iter().enumerate() {
            let Seg::Arc { to, bulge } = *s else {
                return None;
            };
            let g = arc_geom(self.seg_from(i), to, bulge);
            if !(g.radius.is_finite() && g.radius > 0.0) || g.sweep * turn < 0.0 {
                return None;
            }
            match c0 {
                None => (c0, r0) = (Some(g.center), g.radius),
                Some(c)
                    if dist(c, g.center) <= CIRCLE_TOL_MM
                        && (g.radius - r0).abs() <= CIRCLE_TOL_MM => {}
                Some(_) => return None,
            }
            sum = [sum[0] + g.center[0], sum[1] + g.center[1]];
            rsum += g.radius;
            turn += g.sweep;
        }
        c0?;
        let n = self.segs.len() as f64;
        // arcs on one circle that close turn a whole number of times; once round, either way
        ((turn.abs() - std::f64::consts::TAU).abs() < 1e-3)
            .then_some(([sum[0] / n, sum[1] / n], rsum / n))
    }
}

fn check_pt(p: Pt, seg: Option<usize>) -> Result<(), CurveError> {
    if !p[0].is_finite() || !p[1].is_finite() {
        return Err(CurveError::NotFinite { seg });
    }
    if p[0].abs() > MAX_ABS_MM || p[1].abs() > MAX_ABS_MM {
        return Err(CurveError::OutOfRange { seg });
    }
    Ok(())
}

pub(crate) fn seg_eval(from: Pt, s: &Seg, t: f64) -> Pt {
    match *s {
        Seg::Line { to } => lerp(from, to, t),
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            if t <= 0.0 {
                return from;
            }
            if t >= 1.0 {
                return to;
            }
            let a = g.a0 + g.sweep * t;
            [
                g.center[0] + g.radius * a.cos(),
                g.center[1] + g.radius * a.sin(),
            ]
        }
        Seg::Cubic { c1, c2, to } => {
            let u = 1.0 - t;
            let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            [
                b0 * from[0] + b1 * c1[0] + b2 * c2[0] + b3 * to[0],
                b0 * from[1] + b1 * c1[1] + b2 * c2[1] + b3 * to[1],
            ]
        }
    }
}

pub(crate) fn seg_deriv(from: Pt, s: &Seg, t: f64) -> Pt {
    match *s {
        Seg::Line { to } => sub(to, from),
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            let a = g.a0 + g.sweep * t;
            let k = g.radius * g.sweep;
            [-k * a.sin(), k * a.cos()]
        }
        Seg::Cubic { c1, c2, to } => {
            let u = 1.0 - t;
            let (d0, d1, d2) = (sub(c1, from), sub(c2, c1), sub(to, c2));
            let (b0, b1, b2) = (3.0 * u * u, 6.0 * u * t, 3.0 * t * t);
            [
                b0 * d0[0] + b1 * d1[0] + b2 * d2[0],
                b0 * d0[1] + b1 * d1[1] + b2 * d2[1],
            ]
        }
    }
}

/// [`Contour::tangent`] of one segment from `from`.
pub(crate) fn seg_tangent(from: Pt, seg: &Seg, t: f64) -> Option<Pt> {
    let d = seg_deriv(from, seg, t);
    if len(d) > 1e-12 {
        return Some(unit(d));
    }
    let at_end = t <= 0.0 || t >= 1.0;
    if let (true, Seg::Cubic { c1, c2, to }) = (at_end, *seg) {
        // Limit direction at an end with a coincident handle. An interior cusp has none.
        let dir = if t <= 0.0 {
            if dist(c2, from) > 1e-12 {
                sub(c2, from)
            } else {
                sub(to, from)
            }
        } else if dist(to, c1) > 1e-12 {
            sub(to, c1)
        } else {
            sub(to, from)
        };
        return (len(dir) > 1e-12).then(|| unit(dir));
    }
    None
}

pub(crate) fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
pub(crate) fn dist(a: Pt, b: Pt) -> f64 {
    len(sub(a, b))
}
pub(crate) fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn mid(a: Pt, b: Pt) -> Pt {
    lerp(a, b, 0.5)
}
pub(crate) fn unit(a: Pt) -> Pt {
    let l = len(a);
    [a[0] / l, a[1] / l]
}
pub(crate) fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
