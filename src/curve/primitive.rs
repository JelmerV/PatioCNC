//! Live primitives (curves everywhere AC2a, decision AD3): what a drawn rectangle, ellipse, polygon or star is made from. The
//! record is the authority for the outline. Its contour is what [`Primitive::build`] makes of it, and a move, turn, mirror or
//! resize changes the record ([`Primitive::transformed`]), from which the contour is built again. So a rounded rectangle keeps its
//! radius and an ellipse has the error of one build however often it is resized.
//!
//! A record has a form with its own values, a width and height along its own axes, and a place: its centre, its turn, whether it is
//! mirrored (in its own x axis, before the turn) and whether its outline runs the other way round. Mirror and direction are kept
//! so that node 0 and the order of the nodes are after a transform what the same transform makes of the contour.
//!
//! **One contour on every computer.** Two platforms or versions of a maths library can differ in the last bits of a sine or a
//! tangent. So every choice of how many segments there are is made with `+ - * /` alone, on numbers a file holds exactly, and
//! [`Primitive::matches`] compares the coordinates within [`RECORD_TOL_MM`].
use super::{dist, Affine, Contour, CurveError, Pt, Seg, MAX_ABS_MM};
use std::f64::consts::{FRAC_PI_2, PI, SQRT_2, TAU};

/// How far (mm) the cubics of an ellipse may lie from it: `model::native::TRANSFORM_TOL_MM`, as decision AD4 makes an ellipse
/// from the circle of two half arcs under an uneven scale.
pub const ELLIPSE_TOL_MM: f64 = 0.001;

/// How far (mm) a coordinate of a saved contour may be from the one its record builds. Rounding makes at most about 1e-9 mm at the
/// largest coordinate there is, so this is far above what two platforms differ by and a thousandth of the grid a cut is made on.
pub const RECORD_TOL_MM: f64 = 1e-6;

/// The smallest width or height (mm) of a primitive: one step of the grid shapes are cut on.
pub const MIN_SIZE_MM: f64 = 1e-3;

/// The corners a polygon or star can have.
pub const CORNERS: std::ops::RangeInclusive<u32> = 3..=200;

/// The inner radius of a star, as a part of its outer radius.
pub const RATIO: std::ops::RangeInclusive<f64> = 0.05..=0.98;

/// A straight side shorter than twice this (mm) is none: the corners meet.
const MIN_HALF_SIDE_MM: f64 = 1e-6;

/// What a primitive is, with the values of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form {
    /// A rectangle with corners of this radius (mm); 0 = sharp ones.
    Rect { radius: f64 },
    /// An ellipse. One with equal axes is the exact circle of two half arcs, as the Circle tool draws it.
    Ellipse,
    /// A polygon with this many corners, or with `ratio` (the inner radius as a part of the outer one) a star with this many points.
    /// Its outer corners lie on the ellipse of its width and height: a circle for a regular one.
    Polygon { corners: u32, ratio: Option<f64> },
}

/// The record of a primitive. Made by [`Primitive::rect`], [`Primitive::ellipse`] and [`Primitive::polygon`]; every one that exists
/// passed [`Primitive::check`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Primitive {
    form: Form,
    centre: Pt,
    /// Along its own axes. For a polygon, of the ellipse its outer corners lie on.
    size: [f64; 2],
    turn_deg: f64,
    mirrored: bool,
    reversed: bool,
}

/// One value of a primitive, as a person types it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrimitiveValue {
    /// The width along its own axis (mm).
    Width(f64),
    /// The height along its own axis (mm).
    Height(f64),
    /// The corner radius of a rectangle (mm), at most half its shorter side.
    Radius(f64),
    /// The corners of a polygon or the points of a star, held to [`CORNERS`].
    Corners(u32),
    /// The inner radius of a star as a part of the outer one, held to [`RATIO`]; `None` makes a polygon of it.
    Ratio(Option<f64>),
}

/// Where a primitive is and how it lies; for [`Primitive::placed`], which reads a record from a file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub centre: Pt,
    pub turn_deg: f64,
    pub mirrored: bool,
    pub reversed: bool,
}

/// The nearest of `lo`, `v` and `hi` in the middle.
fn between(v: f64, lo: f64, hi: f64) -> f64 {
    v.max(lo).min(hi)
}

/// A turn in degrees, from 0 to below 360; one within a billionth of a degree of a right angle is that angle.
fn canonical_turn(deg: f64) -> f64 {
    let quarter = (deg / 90.0).round() * 90.0;
    let deg = if (deg - quarter).abs() < 1e-9 {
        quarter
    } else {
        deg
    };
    let t = deg.rem_euclid(360.0);
    // a tiny negative turn is rounded up to 360 itself
    if t >= 360.0 {
        0.0
    } else {
        t
    }
}

/// The sine and cosine of a turn in degrees, exact at right angles.
fn sin_cos(deg: f64) -> (f64, f64) {
    match deg {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        d => d.to_radians().sin_cos(),
    }
}

/// In how many cubics a quarter of an ellipse with the longer half axis `reach` (mm) is drawn, and their bound: how far (mm) they lie
/// from it at most. The distance of a cubic to a circle's arc of `4 q` radians is at most `4/27 sin⁶q / cos²q` of its radius
/// (`curve::arc_cubic_rel_err`), and that is under `1.01 q⁶ · 4/27` for the quarter turn at most one covers here. The uneven scale
/// that makes the ellipse stretches it by at most the longer half axis.
fn quarter_pieces(reach: f64) -> (u32, f64) {
    let bound = |m: u32| {
        let q = PI / 8.0 / f64::from(m);
        let q2 = q * q;
        1.01 * 4.0 / 27.0 * q2 * q2 * q2 * reach
    };
    // at the largest coordinate there is this is 9
    let m = (1..64).find(|&m| bound(m) <= ELLIPSE_TOL_MM).unwrap_or(64);
    (m, bound(m))
}

impl Primitive {
    /// The rectangle between two opposite corners, with corners of `radius`, held to half its shorter side. `None` when it is too small
    /// or a number is out of range.
    pub fn rect(a: Pt, b: Pt, radius: f64) -> Option<Self> {
        Self::upright(Form::Rect { radius }, a, b)
    }

    /// The ellipse in the box between two opposite corners.
    pub fn ellipse(a: Pt, b: Pt) -> Option<Self> {
        Self::upright(Form::Ellipse, a, b)
    }

    /// The polygon about `centre` whose corners are `r` (mm) from it, the first in the direction `angle` (radians); with `ratio` a
    /// star. The corners and the ratio are held to what there can be.
    pub fn polygon(
        centre: Pt,
        r: f64,
        angle: f64,
        corners: u32,
        ratio: Option<f64>,
    ) -> Option<Self> {
        Self {
            form: Form::Polygon { corners, ratio },
            centre,
            size: [2.0 * r, 2.0 * r],
            turn_deg: angle.to_degrees(),
            mirrored: false,
            reversed: false,
        }
        .settled()
    }

    fn upright(form: Form, a: Pt, b: Pt) -> Option<Self> {
        Self {
            form,
            centre: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            size: [(b[0] - a[0]).abs(), (b[1] - a[1]).abs()],
            turn_deg: 0.0,
            mirrored: false,
            reversed: false,
        }
        .settled()
    }

    /// The record with exactly these values, as a file holds it; nothing is put right.
    pub fn placed(form: Form, size: [f64; 2], at: Place) -> Result<Self, CurveError> {
        let p = Self {
            form,
            centre: at.centre,
            size,
            turn_deg: at.turn_deg,
            mirrored: at.mirrored,
            reversed: at.reversed,
        };
        p.check()?;
        Ok(p)
    }

    /// The record with its values held to what there can be, when it is one that can be built.
    fn settled(mut self) -> Option<Self> {
        self.turn_deg = canonical_turn(self.turn_deg);
        match &mut self.form {
            Form::Rect { radius } => {
                let [w, h] = &mut self.size;
                let most = w.min(*h) / 2.0;
                let mut r = between(*radius, 0.0, most);
                if r < MIN_SIZE_MM {
                    r = 0.0;
                } else if most - r < MIN_HALF_SIDE_MM {
                    r = most;
                }
                if r > 0.0 {
                    // a side between two corners is there or it is not, never one no cut could follow
                    for side in [w, h] {
                        if *side / 2.0 - r < MIN_HALF_SIDE_MM {
                            *side = 2.0 * r;
                        }
                    }
                }
                *radius = if radius.is_finite() { r } else { f64::NAN };
            }
            Form::Ellipse => {
                // as `shapes::box_is_square`: rounding does not make an ellipse of a circle
                let [w, h] = &mut self.size;
                if (*w - *h).abs() <= 1e-6 * *w {
                    *h = *w;
                }
            }
            Form::Polygon { corners, ratio } => {
                *corners = (*corners).clamp(*CORNERS.start(), *CORNERS.end());
                // `clamp` keeps a NaN, which `check` refuses
                *ratio = ratio.map(|q| q.clamp(*RATIO.start(), *RATIO.end()));
            }
        }
        self.check().is_ok().then_some(self)
    }

    /// Whether the record can be: finite numbers in range, and values as [`Primitive::settled`] leaves them.
    fn check(&self) -> Result<(), CurveError> {
        let numbers = [
            self.centre[0],
            self.centre[1],
            self.size[0],
            self.size[1],
            self.turn_deg,
        ];
        if numbers.iter().any(|v| !v.is_finite()) {
            return Err(CurveError::NotFinite { seg: None });
        }
        let small = |v: &f64| *v < MIN_SIZE_MM || *v > 2.0 * MAX_ABS_MM;
        if self.centre.iter().any(|v| v.abs() > MAX_ABS_MM)
            || self.size.iter().any(small)
            || !(0.0..360.0).contains(&self.turn_deg)
        {
            return Err(CurveError::OutOfRange { seg: None });
        }
        let fits = match self.form {
            Form::Rect { radius } => {
                radius == 0.0
                    || radius >= MIN_SIZE_MM
                        && self.size.iter().all(|side| {
                            let half = side / 2.0 - radius;
                            half == 0.0 || half >= MIN_HALF_SIDE_MM / 2.0
                        })
            }
            Form::Ellipse => true,
            Form::Polygon { corners, ratio } => {
                CORNERS.contains(&corners) && ratio.is_none_or(|q| RATIO.contains(&q))
            }
        };
        fits.then_some(())
            .ok_or(CurveError::OutOfRange { seg: None })
    }

    pub fn form(&self) -> Form {
        self.form
    }

    /// Whether the outline of `other` has the same nodes, when it has as many: those of the same form.
    pub fn same_nodes(&self, other: &Primitive) -> bool {
        match (self.form, other.form) {
            (Form::Polygon { ratio: a, .. }, Form::Polygon { ratio: b, .. }) => {
                a.is_some() == b.is_some()
            }
            (a, b) => std::mem::discriminant(&a) == std::mem::discriminant(&b),
        }
    }

    pub fn centre(&self) -> Pt {
        self.centre
    }

    /// The width and height the record keeps (see [`Form`]); the size of the outline is [`Primitive::extent`].
    pub fn axes(&self) -> [f64; 2] {
        self.size
    }

    /// Its turn in degrees, counter-clockwise, from 0 to below 360.
    pub fn turn_deg(&self) -> f64 {
        self.turn_deg
    }

    pub fn place(&self) -> Place {
        Place {
            centre: self.centre,
            turn_deg: self.turn_deg,
            mirrored: self.mirrored,
            reversed: self.reversed,
        }
    }

    /// Whether its own axes are along those of the drawing.
    pub fn is_upright(&self) -> bool {
        sin_cos(self.turn_deg).0 == 0.0 || sin_cos(self.turn_deg).1 == 0.0
    }

    /// The corner radius of a rectangle (0 for sharp corners).
    pub fn radius(&self) -> Option<f64> {
        match self.form {
            Form::Rect { radius } => Some(radius),
            _ => None,
        }
    }

    /// The width and height of the outline along its own axes: what [`PrimitiveValue::Width`] and `Height` set.
    pub fn extent(&self) -> [f64; 2] {
        let b = self.own_box();
        [b[2] - b[0], b[3] - b[1]]
    }

    /// The box of the outline about the centre, along its own axes: `[x0, y0, x1, y1]`.
    fn own_box(&self) -> [f64; 4] {
        let [x, y] = [self.size[0] / 2.0, self.size[1] / 2.0];
        match self.form {
            Form::Polygon { .. } => self.corners().iter().fold(
                [f64::INFINITY, f64::INFINITY, -f64::INFINITY, -f64::INFINITY],
                |b, p| {
                    [
                        b[0].min(p[0]),
                        b[1].min(p[1]),
                        b[2].max(p[0]),
                        b[3].max(p[1]),
                    ]
                },
            ),
            _ => [-x, -y, x, y],
        }
    }

    /// The corners of a polygon about its centre, along its own axes; none for another form.
    fn corners(&self) -> Vec<Pt> {
        let Form::Polygon { corners, ratio } = self.form else {
            return vec![];
        };
        let half = [self.size[0] / 2.0, self.size[1] / 2.0];
        let n = f64::from(corners);
        let at = |a: f64, k: f64| [k * half[0] * a.cos(), k * half[1] * a.sin()];
        let mut out = Vec::with_capacity(2 * corners as usize);
        for k in 0..corners {
            let a = TAU * f64::from(k) / n;
            out.push(at(a, 1.0));
            if let Some(q) = ratio {
                out.push(at(a + PI / n, q));
            }
        }
        out
    }

    /// The point `p` of its own frame on the drawing.
    fn put(&self, p: Pt) -> Pt {
        let (s, c) = sin_cos(self.turn_deg);
        let y = if self.mirrored { -p[1] } else { p[1] };
        [
            self.centre[0] + c * p[0] - s * y,
            self.centre[1] + s * p[0] + c * y,
        ]
    }

    /// The outline about the centre along its own axes, counter-clockwise, and how far (mm) it may lie from what it stands for. A
    /// rectangle starts as `shapes::new_rect`'s does: at its lower left corner, or with round ones where the lower right one begins.
    fn own_outline(&self) -> (Pt, Vec<Seg>, Option<f64>) {
        let [x, y] = [self.size[0] / 2.0, self.size[1] / 2.0];
        let closed = |p: &[Pt]| {
            let back = p.iter().skip(1).chain(p.first());
            back.map(|&to| Seg::Line { to }).collect()
        };
        match self.form {
            Form::Rect { radius: 0.0 } => {
                let p = [[-x, -y], [x, -y], [x, y], [-x, y]];
                (p[0], closed(&p), None)
            }
            Form::Rect { radius: r } => {
                // the ends of the straight sides; none along an axis where it is 0
                let (i, j) = (x - r, y - r);
                let bulge = SQRT_2 - 1.0;
                let mut segs = Vec::with_capacity(8);
                let mut corner = |arc: Pt, side: f64, line: Pt| {
                    segs.push(Seg::Arc { to: arc, bulge });
                    if side > 0.0 {
                        segs.push(Seg::Line { to: line });
                    }
                };
                corner([x, -j], j, [x, j]);
                corner([i, y], i, [-i, y]);
                corner([-x, j], j, [-x, -j]);
                corner([-i, -y], i, [i, -y]);
                ([i, -y], segs, None)
            }
            Form::Ellipse if x == y => {
                let half = |to: Pt| Seg::Arc { to, bulge: 1.0 };
                ([x, 0.0], vec![half([-x, 0.0]), half([x, 0.0])], None)
            }
            Form::Ellipse => {
                let (m, bound) = quarter_pieces(x.max(y));
                let step = FRAC_PI_2 / f64::from(m);
                let k = 4.0 / 3.0 * (step / 4.0).tan();
                // the cosine and sine of node `j` of the whole turn, exact at the ends of the axes
                let unit = |j: u32| {
                    let (c, s) = match j % m {
                        0 => (1.0, 0.0),
                        i => {
                            let (s, c) = (step * f64::from(i)).sin_cos();
                            (c, s)
                        }
                    };
                    match j / m % 4 {
                        0 => [c, s],
                        1 => [-s, c],
                        2 => [-c, -s],
                        _ => [s, -c],
                    }
                };
                let own = |u: Pt| [x * u[0], y * u[1]];
                let segs = (0..4 * m).map(|j| {
                    let (a, b) = (unit(j), unit(j + 1));
                    Seg::Cubic {
                        c1: own([a[0] - k * a[1], a[1] + k * a[0]]),
                        c2: own([b[0] + k * b[1], b[1] - k * b[0]]),
                        to: own(b),
                    }
                });
                ([x, 0.0], segs.collect(), Some(bound))
            }
            Form::Polygon { .. } => {
                let p = self.corners();
                (p.first().copied().unwrap_or_default(), closed(&p), None)
            }
        }
    }

    /// The contour of the record and how far (mm) it may lie from the primitive (`None` = exact).
    pub fn build(&self) -> Result<(Contour, Option<f64>), CurveError> {
        self.check()?;
        let (start, segs, bound) = self.own_outline();
        let put = |s: Seg| match s {
            Seg::Line { to } => Seg::Line { to: self.put(to) },
            Seg::Arc { to, bulge } => Seg::Arc {
                to: self.put(to),
                bulge: if self.mirrored { -bulge } else { bulge },
            },
            Seg::Cubic { c1, c2, to } => Seg::Cubic {
                c1: self.put(c1),
                c2: self.put(c2),
                to: self.put(to),
            },
        };
        let mut c = Contour::of(self.put(start), segs.into_iter().map(put).collect(), true);
        if self.reversed {
            c = c.reversed().0;
        }
        c.validate()?;
        Ok((c, bound))
    }

    /// Whether `c` with the bound `ce` is the contour the record builds: the same segments with every coordinate within
    /// [`RECORD_TOL_MM`], and no node types, which a record does not have.
    pub fn matches(&self, c: &Contour, ce: Option<f64>) -> bool {
        let Ok((want, bound)) = self.build() else {
            return false;
        };
        let near = |a: Pt, b: Pt| dist(a, b) <= RECORD_TOL_MM;
        let same = |a: &Seg, b: &Seg| match (a, b) {
            (Seg::Line { to: p }, Seg::Line { to: q }) => near(*p, *q),
            (Seg::Arc { to: p, bulge: a }, Seg::Arc { to: q, bulge: b }) => {
                near(*p, *q) && (a - b).abs() <= 1e-12
            }
            (
                Seg::Cubic { c1, c2, to },
                Seg::Cubic {
                    c1: q1,
                    c2: q2,
                    to: q,
                },
            ) => near(*c1, *q1) && near(*c2, *q2) && near(*to, *q),
            _ => false,
        };
        let bounds = match (ce, bound) {
            (None, None) => true,
            (Some(a), Some(b)) => (a - b).abs() <= 1e-9,
            _ => false,
        };
        bounds
            && c.closed
            && c.types().is_empty()
            && c.segs.len() == want.segs.len()
            && near(c.start, want.start)
            && c.segs.iter().zip(&want.segs).all(|(a, b)| same(a, b))
    }

    /// The record after the map `m` (mm), when the shape still is one: its own axes stay square to each other. Its nodes then are
    /// the images of the old ones (not for an ellipse that needs another number of them, nor for a turned circle that is stretched:
    /// that takes its axes along the drawing's); a rectangle's radius grows or shrinks only as far as both sides do. `keep_direction`: an outline
    /// that a reflection turned round is reversed. `None` for a map that skews it (an uneven scale across a turned one) or takes it out
    /// of range.
    pub fn transformed(&self, m: &Affine, keep_direction: bool) -> Option<Self> {
        let (s, c) = sin_cos(self.turn_deg);
        let flip = if self.mirrored { -1.0 } else { 1.0 };
        let linear = |x: f64, y: f64| [m.a * x + m.c * y, m.b * x + m.d * y];
        // where its own axes go
        let (u, v) = (linear(c, s), linear(-s * flip, c * flip));
        let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
        let square = (u[0] * v[0] + u[1] * v[1]).abs() <= 1e-9 * lu * lv;
        if !(lu > 0.0 && lv > 0.0 && lu.is_finite() && lv.is_finite()) {
            return None;
        }
        if !square {
            // any two square axes are those of a circle, so along the drawing's it is stretched to an ellipse
            let turned = self.form == Form::Ellipse && self.size[0] == self.size[1];
            let upright = Self {
                turn_deg: 0.0,
                ..*self
            };
            return (turned && !self.is_upright())
                .then(|| upright.transformed(m, keep_direction))
                .flatten();
        }
        // a move or a turn leaves the sizes exactly as they were typed
        let whole = |k: f64| if (k - 1.0).abs() < 1e-12 { 1.0 } else { k };
        let (ku, kv) = (whole(lu), whole(lv));
        let turned = !(m.a == 1.0 && m.b == 0.0 && m.c == 0.0 && m.d == 1.0);
        let size = [self.size[0] * ku, self.size[1] * kv];
        let form = match self.form {
            Form::Rect { radius } => Form::Rect {
                radius: radius * between(1.0, ku.min(kv), ku.max(kv)),
            },
            f => f,
        };
        Self {
            form,
            centre: m.apply(self.centre),
            size,
            turn_deg: if turned {
                u[1].atan2(u[0]).to_degrees()
            } else {
                self.turn_deg
            },
            mirrored: u[0] * v[1] - u[1] * v[0] < 0.0,
            reversed: self.reversed ^ (keep_direction && m.det() < 0.0),
        }
        .settled()
    }

    /// Whether the corners of the two records have the same numbers: they are of one form, and run the same way round.
    pub fn lists_as(&self, other: &Self) -> bool {
        let form = match (self.form, other.form) {
            (Form::Polygon { ratio: a, .. }, Form::Polygon { ratio: b, .. }) => {
                a.is_some() == b.is_some()
            }
            (a, b) => std::mem::discriminant(&a) == std::mem::discriminant(&b),
        };
        form && self.reversed == other.reversed && self.mirrored == other.mirrored
    }

    /// The same outline running the other way round, from the same node.
    pub fn turned_round(self) -> Self {
        Self {
            reversed: !self.reversed,
            ..self
        }
    }

    /// The record with one value changed; `None` when it has no such value or cannot have this one. A width or height grows from the
    /// lower left corner of one that lies along the axes of the drawing, as the size of a selection does, and else from the centre.
    pub fn with(&self, value: PrimitiveValue) -> Option<Self> {
        let mut p = *self;
        match (value, &mut p.form) {
            (PrimitiveValue::Width(v), _) => return self.sized(0, v),
            (PrimitiveValue::Height(v), _) => return self.sized(1, v),
            (PrimitiveValue::Radius(v), Form::Rect { radius }) => {
                *radius = Some(v).filter(|v| *v >= 0.0)?
            }
            (PrimitiveValue::Corners(n), Form::Polygon { corners, .. }) => *corners = n,
            (PrimitiveValue::Ratio(q), Form::Polygon { ratio, .. }) => *ratio = q,
            _ => return None,
        }
        p.settled()
    }

    fn sized(&self, axis: usize, to: f64) -> Option<Self> {
        let now = self.extent()[axis];
        if !(to.is_finite() && to > 0.0 && now > 0.0) {
            return None;
        }
        let mut p = *self;
        // for a polygon the axis is longer than the outline
        p.size[axis] = match self.form {
            Form::Polygon { .. } => self.size[axis] * (to / now),
            _ => to,
        };
        if self.is_upright() {
            let low = |q: &Self| {
                let b = q.own_box();
                let ends = [q.put([b[0], b[1]]), q.put([b[2], b[3]])];
                [0, 1].map(|k| ends[0][k].min(ends[1][k]))
            };
            let (was, now) = (low(self), low(&p));
            p.centre = [0, 1].map(|k| p.centre[k] + was[k] - now[k]);
        }
        p.settled()
    }

    /// Points to snap to that its contour does not have: the four corners the sides of a rounded rectangle would meet in.
    pub fn outer_corners(&self) -> Vec<Pt> {
        let [x, y] = [self.size[0] / 2.0, self.size[1] / 2.0];
        match self.form {
            Form::Rect { radius } if radius > 0.0 => [[-x, -y], [x, -y], [x, y], [-x, y]]
                .map(|p| self.put(p))
                .to_vec(),
            _ => vec![],
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
