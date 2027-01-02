//! Lifting a polyline to a curve shape without moving a point (curves everywhere AC2a, decision AD2).
//!
//! A plain polyline becomes lines through the same points, exactly. A shape that still says it was drawn as a rectangle, an ellipse or
//! a circle becomes that primitive instead of hundreds of short lines, when the primitive is the outline within [`LIFT_TOL_MM`]: the
//! points then lie on it, and between them it is the curve they were taken from.
use super::construct::{fit_circle, is_circle};
use super::drawn::{lines, nodes_of_lines};
use super::places::follow;
use super::query::{iter_points, nearest_on_loop};
use super::{bbox, fillet_radius};
use crate::curve::primitive::{Form, Place, Primitive};
use crate::curve::{dist, Contour, Pt};
use crate::i18n::{self, n_};
use crate::model::native::NativeError;
use crate::model::LoopData;
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::f64::consts::TAU;

/// How far (mm) the outline of the primitive that a drawn rectangle, ellipse or circle becomes may lie from its polyline: what an edit
/// of a curve may already be off by (`docs/plans/all-curves-figures.md`). A larger rounded one has coarser corners than that and
/// becomes lines.
pub const LIFT_TOL_MM: f64 = 0.01;

/// How far the corners of an older rounded rectangle lie from their arcs at most, as a part of the radius: a quarter turn had up to 64
/// lines (`construct::rounded_rect`), which is 7.6e-5.
const COARSE_CORNER: f64 = 1e-4;

/// How far (mm) a stored point may lie from the primitive: half the diagonal of the grid it was rounded to, and the arithmetic.
const ON_MM: f64 = 0.0008;

/// Why a shape cannot be lifted.
#[derive(Clone, Debug, PartialEq)]
pub enum LiftError {
    /// It is a curve already.
    Curve,
    /// A drill point has no outline.
    DrillPoint,
    /// Its fingers can still be changed, and a curve shape does not keep what they were made with.
    Fingers,
    /// Its fillet can still be changed, and a curve shape does not keep the outline it was made on.
    Fillet,
    /// It has no two different points, or is closed with fewer than three.
    TooFewPoints,
    /// The document cannot hold it (out of range, too many points).
    Native(NativeError),
}

impl LiftError {
    /// The reason in the words of `why`; a [`LiftError::Native`] says more as text.
    pub fn why(&self) -> &'static str {
        match self {
            Self::Curve => n_("It is a curve already"),
            Self::DrillPoint => n_("A drill point has no outline"),
            Self::Fingers => {
                n_(
                    "Its finger joint can still be changed: use Convert to path first to keep the fingers as they are",
                )
            }
            Self::Fillet => n_(
                "Its fillet can still be changed: use Convert to path first to keep the corners as they are",
            ),
            Self::TooFewPoints => n_("It has too few points"),
            Self::Native(_) => n_("It is too large or has too many points"),
        }
    }
}

impl std::fmt::Display for LiftError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Native(e) => e.fmt(f),
            e => f.write_str(i18n::tr(e.why())),
        }
    }
}

impl std::error::Error for LiftError {}

impl LoopData {
    /// Make a curve shape of this polyline: its exact primitive when it still is what it was drawn as, else lines through its points.
    /// Its points, or for a primitive the curve they lie on, do not move. Everything else about the shape stays; a mark of what it was drawn
    /// as and a fillet that no longer fits its points go. Nothing changes on an error.
    pub fn lift_native(&mut self) -> Result<(), LiftError> {
        if self.is_native() {
            return Err(LiftError::Curve);
        }
        if let Some(e) = self.keeps_polyline() {
            return Err(e);
        }
        if let Some(p) = drawn_primitive(self, LIFT_TOL_MM) {
            let was = self.clone();
            if self.set_primitive(p).is_ok() {
                self.number_as(&was);
                self.start = was.start.and_then(|s| follow(&was, self, s).place());
                return Ok(());
            }
        }
        let c = through_points(self).ok_or(LiftError::TooFewPoints)?;
        let was = self.clone();
        self.set_native(c, None).map_err(LiftError::Native)?;
        match same_points(&was, self) {
            Some((from, _)) => {
                let (count, to) = (was.pts.count(), from.len());
                let nodes = from.into_iter().zip(0..);
                self.renumber(was.pts.numbers().carried(count, to, nodes));
            }
            None => self.number_as(&was),
        }
        self.start = was.start.and_then(|s| follow(&was, self, s).place());
        Ok(())
    }

    /// The primitive a typed value changes: the record, or what a polyline was drawn as. Its corners are built again, so here they may be
    /// as coarse as they were drawn, also where [`LoopData::lift_native`] makes lines of them.
    pub(crate) fn drawn_primitive(&self) -> Option<Primitive> {
        if self.is_native() || self.keeps_polyline().is_some() {
            return self.primitive().copied();
        }
        let corner = self.rc.map_or(0.0, |r| COARSE_CORNER * r);
        drawn_primitive(self, corner.max(LIFT_TOL_MM))
    }

    /// What a polyline would lose as a curve shape: such a one is not lifted. A quick look, for the state of a button.
    pub fn keeps_polyline(&self) -> Option<LiftError> {
        if self.is_native() {
            None
        } else if self.pt.is_some() {
            Some(LiftError::DrillPoint)
        } else if self.fj.is_some() {
            Some(LiftError::Fingers)
        } else if self.fillet.is_some() && self.rc.is_none() && fillet_radius(self).is_some() {
            Some(LiftError::Fillet)
        } else {
            None
        }
    }

    /// The numbers of the nodes that Edit points shows of this shape ([`LoopData::lifted`]) at the places `nodes` in their order.
    pub fn numbers_of_nodes(&self, nodes: &BTreeSet<usize>) -> BTreeSet<u32> {
        let l = self.lifted();
        let numbers = l.as_ref().unwrap_or(self).numbers();
        nodes.iter().map(|&k| numbers.at(k)).collect()
    }

    /// The curve shape this one is or can be lifted to ([`LoopData::lift_native`]).
    pub fn lifted(&self) -> Result<Self, LiftError> {
        let mut l = self.clone();
        if !l.is_native() {
            l.lift_native()?;
        }
        Ok(l)
    }
}

impl LoopData {
    /// The outline as it is drawn: the curve of a curve shape, the lines of a polyline. `None` for a drill point and a shape without two
    /// different points.
    pub fn outline(&self) -> Option<Cow<'_, Contour>> {
        match self.native() {
            Some(n) => Some(Cow::Borrowed(n.contour())),
            None if self.pt.is_some() => None,
            None => {
                let pts: Vec<Pt> = iter_points(self).collect();
                lines(&pts, self.closed()).map(Cow::Owned)
            }
        }
    }
}

/// Which point of the polyline `l` each node of its curve of lines is, and how many points there are before those that only repeat the
/// first one ([`nodes_of_lines`]). `None` when it was made a curve in another way.
pub(super) fn same_points(l: &LoopData, curve: &LoopData) -> Option<(Vec<usize>, usize)> {
    let points: Vec<Pt> = iter_points(l).collect();
    let (from, end) = nodes_of_lines(&points, l.closed());
    let (was, now) = (l.pts.as_chunks::<2>().0, curve.nodes());
    let same = from.len() == now.len() && from.iter().zip(&now).all(|(k, n)| was[*k] == *n);
    same.then_some((from, end))
}

/// The lines through the points of a polyline, whatever it was drawn as, with the numbers of its points.
pub(super) fn lines_of(l: &LoopData) -> Option<Contour> {
    let mut c = through_points(l)?;
    let points: Vec<Pt> = iter_points(l).collect();
    let (from, _) = nodes_of_lines(&points, l.closed());
    let (count, to) = (points.len(), from.len());
    if to == c.node_count() {
        c.renumber(
            l.pts
                .numbers()
                .carried(count, to, from.into_iter().zip(0..)),
        );
    }
    Some(c)
}

/// The lines through the points of a polyline.
fn through_points(l: &LoopData) -> Option<Contour> {
    let pts: Vec<Pt> = iter_points(l).collect();
    lines(&pts, l.closed()).filter(|c| c.closed == l.closed())
}

/// The primitive a legacy shape was drawn as, when that is its outline still, within `tol` (mm).
fn drawn_primitive(l: &LoopData, tol: f64) -> Option<Primitive> {
    if !l.closed() {
        return None;
    }
    let p = if is_circle(l) {
        let (c, r) = fit_circle(&l.pts, f64::INFINITY)?;
        along(l, Form::Ellipse, c, [2.0 * r; 2])?
    } else if l.el.is_some() {
        let (c, size) = ellipse_of(l)?;
        along(l, Form::Ellipse, c, size)?
    } else {
        rect_along(l, l.rc?)?
    };
    is_outline_of(&p, l, tol).then_some(p)
}

/// The rectangle with corners of `radius` in the box of `l`, going the way its points do and starting as near to the first of them as
/// it can.
pub(crate) fn rect_along(l: &LoopData, radius: f64) -> Option<Primitive> {
    let b = bbox(l)?;
    let p = Primitive::rect([b[0], b[1]], [b[2], b[3]], radius)?;
    along(l, p.form(), p.centre(), p.axes())
}

/// The primitive in the upright box of `size` about `centre`, going the way the points of `l` do and starting as near to the first of
/// them as its record can.
fn along(l: &LoopData, form: Form, centre: Pt, size: [f64; 2]) -> Option<Primitive> {
    let first = iter_points(l).next()?;
    let reversed = twice_area(l) < 0.0;
    let turns = [0.0, 180.0, 90.0, 270.0].into_iter();
    let ways = turns.flat_map(|turn| [(turn, false), (turn, true)]);
    let ways = ways.filter_map(|(turn_deg, mirrored)| {
        let place = Place {
            centre,
            turn_deg,
            mirrored,
            // a mirrored outline runs clockwise before it is reversed
            reversed: reversed != mirrored,
        };
        let across = turn_deg == 90.0 || turn_deg == 270.0;
        let size = if across { [size[1], size[0]] } else { size };
        let p = Primitive::placed(form, size, place).ok()?;
        // in whole steps of the grid, so that of two alike the first is taken
        let off = dist(p.build().ok()?.0.start, first) / LIFT_TOL_MM;
        Some((off.round() as u64, p))
    });
    ways.min_by_key(|w| w.0).map(|w| w.1)
}

/// Twice the signed area of the polyline (mm²).
pub(crate) fn twice_area(l: &LoopData) -> f64 {
    let p: Vec<Pt> = iter_points(l).collect();
    let o = p.first().copied().unwrap_or_default();
    let next = p.iter().cycle().skip(1);
    p.iter().zip(next).fold(0.0, |s, (a, b)| {
        s + (a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1])
    })
}

/// The centre and axes of the ellipse whose points at equal steps of its angle a polyline has, as the Ellipse tool drew them; a move, a
/// mirror and any scale along the axes keep the steps equal. The mean over all points takes out their rounding.
fn ellipse_of(l: &LoopData) -> Option<(Pt, [f64; 2])> {
    let n = l.pts.len() / 2;
    if n < 8 {
        return None;
    }
    let k = n as f64;
    let sum = iter_points(l).fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
    let c = [sum[0] / k, sum[1] / k];
    let mut wave = [[0.0f64; 2]; 2];
    for (i, p) in iter_points(l).enumerate() {
        let (sin, cos) = (TAU * i as f64 / k).sin_cos();
        for axis in 0..2 {
            let v = p[axis] - c[axis];
            wave[axis][0] += v * cos;
            wave[axis][1] += v * sin;
        }
    }
    // twice the amplitude of the wave each coordinate makes
    Some((c, wave.map(|w| 4.0 * w[0].hypot(w[1]) / k)))
}

/// Whether `p` is the outline of the polyline: every point of `l` lies on it, it stays within `tol` (mm) of the polyline, and both go
/// round once (their areas are alike).
fn is_outline_of(p: &Primitive, l: &LoopData, tol: f64) -> bool {
    let mut made = LoopData::default();
    if made.set_primitive(*p).is_err() {
        return false;
    }
    let Some(c) = made.native().map(|n| n.contour()) else {
        return false;
    };
    let on = |q: Pt| {
        c.nearest(q)
            .is_some_and(|n| dist(n.point, q) <= ON_MM + p_err(&made))
    };
    if !iter_points(l).all(on) {
        return false;
    }
    let near = |q: Pt| nearest_on_loop(l, q).is_some_and(|n| n.1 <= tol);
    // the points derived from it lie on it, and midway between two of them it is farthest from the polyline's chords
    let between = c.segs.iter().enumerate().flat_map(|(i, _)| {
        let c = &c;
        (0..16).filter_map(move |k| c.eval(i, (f64::from(k) + 0.5) / 16.0))
    });
    if !iter_points(&made).chain(between).all(near) {
        return false;
    }
    let pts: Vec<Pt> = iter_points(l).collect();
    let next = pts.iter().cycle().skip(1);
    let round: f64 = pts.iter().zip(next).map(|(a, b)| dist(*a, *b)).sum();
    (twice_area(l) - 2.0 * c.signed_area()).abs() <= 4.0 * tol * round
}

/// The bound (mm) of a built outline.
fn p_err(l: &LoopData) -> f64 {
    l.native().and_then(|n| n.error_bound()).unwrap_or(0.0)
}

#[cfg(test)]
mod tests;
