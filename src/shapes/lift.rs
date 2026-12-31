//! Lifting a polyline to a curve shape without moving a point (curves everywhere AC2a, decision AD2).
//!
//! A plain polyline becomes lines through the same points, exactly. A shape that still says it was drawn as a rectangle, an ellipse or
//! a circle becomes that primitive instead of hundreds of short lines, when the primitive is the outline within [`LIFT_TOL_MM`]: the
//! points then lie on it, and between them it is the curve they were taken from.
use super::construct::{fit_circle, is_circle};
use super::drawn::lines;
use super::query::{fraction_at, iter_points, nearest_on_loop, point_at_fraction};
use super::{bbox, fillet_radius};
use crate::curve::primitive::{Form, Place, Primitive};
use crate::curve::{dist, Contour, Pt};
use crate::i18n::{self, n_};
use crate::model::native::NativeError;
use crate::model::LoopData;
use std::collections::{BTreeSet, HashMap};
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
            // it has other points and may start at another place, and the chosen start is counted from there
            let start = self.start.and_then(|f| point_at_fraction(self, f));
            let was = self.clone();
            if self.set_primitive(p).is_ok() {
                self.number_as(&was);
                if let Some(at) = start {
                    self.start = fraction_at(self, at).map(|(f, _)| f);
                }
                return Ok(());
            }
        }
        let c = through_points(self).ok_or(LiftError::TooFewPoints)?;
        let was = self.clone();
        self.set_native(c, None).map_err(LiftError::Native)?;
        self.number_as(&was);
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

    /// Of the nodes that Edit points shows of this shape ([`LoopData::lifted`]), the points in `pts` that `nodes` are: each at the same
    /// place, and of several there the one that comes as late among them. A shape that is no curve has its points as nodes.
    pub fn points_at_nodes(&self, nodes: &BTreeSet<usize>) -> BTreeSet<usize> {
        let Ok(l) = self.lifted() else {
            return nodes.clone();
        };
        let Some(n) = l.native() else {
            return nodes.clone();
        };
        let c = n.contour();
        let at: Vec<Pt> = (0..c.node_count()).filter_map(|k| c.node(k)).collect();
        let pts: Vec<Pt> = iter_points(self).collect();
        let (on, others) = (Near::of(&pts), Near::of(&at));
        let place = |k: &usize| {
            let p = *at.get(*k)?;
            let before = others.at(p).into_iter().filter(|q| q < k).count();
            let here = on.at(p).get(before).copied();
            here.or_else(|| on.nearest(p))
        };
        nodes.iter().filter_map(place).collect()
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

/// Points found by where they are, without a look at all of them.
struct Near<'a> {
    all: &'a [Pt],
    cells: HashMap<[i64; 2], Vec<usize>>,
    /// Their numbers, from left to right.
    along: Vec<usize>,
}

impl<'a> Near<'a> {
    fn of(all: &'a [Pt]) -> Self {
        let mut cells: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        for (i, p) in all.iter().enumerate() {
            cells.entry(Self::cell(*p)).or_default().push(i);
        }
        let mut along: Vec<usize> = (0..all.len()).collect();
        along.sort_by(|a, b| all[*a][0].total_cmp(&all[*b][0]));
        Self { all, cells, along }
    }

    fn cell(p: Pt) -> [i64; 2] {
        p.map(|v| (v / (2.0 * ON_MM)).floor() as i64)
    }

    /// The points within [`ON_MM`] of `p`, in their order.
    fn at(&self, p: Pt) -> Vec<usize> {
        let [x, y] = Self::cell(p);
        let around = (-1..=1).flat_map(|i| (-1..=1).map(move |j| [x + i, y + j]));
        let mut found: Vec<usize> = around
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
            .filter(|i| dist(self.all[*i], p) <= ON_MM)
            .collect();
        found.sort_unstable();
        found
    }

    /// The point nearest to `p`: from its place outwards to both sides, as far as one can still be nearer.
    fn nearest(&self, p: Pt) -> Option<usize> {
        let from = (self.along).partition_point(|i| self.all[*i][0] < p[0]);
        let (left, right) = self.along.split_at(from);
        let mut best: Option<(f64, usize)> = None;
        let mut look = |side: &mut dyn Iterator<Item = &usize>| {
            for &i in side {
                let q = self.all[i];
                if best.is_some_and(|(d, _)| (q[0] - p[0]).abs() > d) {
                    break;
                }
                let d = dist(q, p);
                if best.is_none_or(|(b, k)| d < b || d == b && i < k) {
                    best = Some((d, i));
                }
            }
        };
        look(&mut right.iter());
        look(&mut left.iter().rev());
        best.map(|(_, i)| i)
    }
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
