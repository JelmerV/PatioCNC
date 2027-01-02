//! What a shape was drawn as, and the native shapes the drawing tools make (curves everywhere AC2a).
//!
//! A legacy shape says it with a mark (`rc`, `el`, `cr`), a native one with its primitive record. [`drawn_as`] is the one question for
//! both, for whatever treats a rectangle, ellipse or circle as more than its outline: the kind in the object list, Finger joint, Fit
//! joints, Fillet, the points to snap to. How a shape is cut never asks it: the toolpaths read the outline alone.
use super::{box_is_square, construct::is_circle};
use crate::curve::primitive::{Form, Primitive, PrimitiveValue, MIN_SIZE_MM};
use crate::curve::{dist, Contour, Pt};
use crate::model::LoopData;

/// What a shape was drawn as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawnAs {
    /// `upright`: its sides are along the axes of the drawing, so its box is the rectangle. A legacy one always is.
    Rect {
        radius: f64,
        upright: bool,
    },
    Circle,
    Ellipse,
    /// A polygon, or with a ratio a star. Only a native shape knows this.
    Polygon {
        corners: u32,
        ratio: Option<f64>,
    },
}

/// What `l` was drawn as; `None` for a plain path, a drill point or a shape edited since.
pub fn drawn_as(l: &LoopData) -> Option<DrawnAs> {
    if l.pt.is_some() {
        return None;
    }
    let round = || is_circle(l).then_some(DrawnAs::Circle);
    if let Some(p) = l.primitive() {
        return Some(match p.form() {
            // a square one with its corners all round is a circle to cut, but its radius can be changed
            Form::Rect { radius } => DrawnAs::Rect {
                radius,
                upright: p.is_upright(),
            },
            Form::Ellipse => round().unwrap_or(DrawnAs::Ellipse),
            Form::Polygon { corners, ratio } => DrawnAs::Polygon { corners, ratio },
        });
    }
    let ellipse = || l.el.map(|_| DrawnAs::Ellipse);
    let rect = |radius| DrawnAs::Rect {
        radius,
        upright: true,
    };
    round().or_else(ellipse).or_else(|| l.rc.map(rect))
}

/// Whether the shape is a rectangle along the axes of the drawing: its box is the rectangle.
pub fn is_rect(l: &LoopData) -> bool {
    matches!(drawn_as(l), Some(DrawnAs::Rect { upright: true, .. }))
}

/// The corner radius of a rectangle, upright or turned (0 for sharp corners); `None` for another shape.
pub fn corner_radius(l: &LoopData) -> Option<f64> {
    match drawn_as(l)? {
        DrawnAs::Rect { radius, .. } => Some(radius),
        _ => None,
    }
}

/// Whether the outline is round all the way: a circle or an ellipse.
pub fn is_round(l: &LoopData) -> bool {
    matches!(drawn_as(l), Some(DrawnAs::Circle | DrawnAs::Ellipse))
}

/// What a drawing tool draws (mm). [`Drawing::shape`] is both its preview and what `commands::curves::add_drawn` adds, so that they
/// cannot differ.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawing {
    /// Between two opposite corners, with this corner radius (held to half the shorter side).
    Rect {
        a: Pt,
        b: Pt,
        radius: f64,
    },
    /// In the box between two opposite corners; a square one makes a circle.
    Ellipse {
        a: Pt,
        b: Pt,
    },
    Circle {
        centre: Pt,
        radius: f64,
    },
    /// A polygon, or with `ratio` a star: `radius` to its outer corners, the first in the direction `angle` (radians).
    Polygon {
        centre: Pt,
        radius: f64,
        angle: f64,
        corners: u32,
        ratio: Option<f64>,
    },
    /// Straight lines through the points, in order.
    Line {
        points: Vec<Pt>,
        closed: bool,
    },
}

impl Drawing {
    /// The native shape it is, with no layer, operation or id yet; `None` for one with no size or a number out of range. A circle is the
    /// ellipse with equal axes, so a stretched one goes on as an ellipse.
    pub fn shape(&self) -> Option<LoopData> {
        let p = match self {
            Drawing::Rect { a, b, radius } => Primitive::rect(*a, *b, *radius),
            Drawing::Ellipse { a, b } => {
                let p = Primitive::ellipse(*a, *b);
                if box_is_square(*a, *b) {
                    p.and_then(|p| p.with(PrimitiveValue::Height(p.axes()[0])))
                } else {
                    p
                }
            }
            Drawing::Circle { centre: c, radius } => {
                let r = Some(*radius).filter(|r| *r > 0.0)?;
                Primitive::ellipse([c[0] - r, c[1] - r], [c[0] + r, c[1] + r])
            }
            Drawing::Polygon {
                centre,
                radius,
                angle,
                corners,
                ratio,
            } => Primitive::polygon(*centre, *radius, *angle, *corners, *ratio),
            Drawing::Line { points, closed } => return line_shape(points, *closed),
        };
        let mut l = LoopData::default();
        l.set_primitive(p?).ok()?;
        Some(l)
    }
}

/// The native shape of straight lines through `points`: one that repeats the point before it is dropped, and one that closes needs three.
fn line_shape(points: &[Pt], closed: bool) -> Option<LoopData> {
    let c = lines(points, closed)?;
    let mut l = LoopData::default();
    l.set_native(c, None).ok()?;
    Some(l)
}

/// The nodes of a curve shape of straight lines alone; `None` for any other shape.
pub(crate) fn line_nodes(l: &LoopData) -> Option<Vec<Pt>> {
    let c = l.native()?.contour();
    let nodes = || (0..c.node_count()).filter_map(|n| c.node(n)).collect();
    c.only_lines().then(nodes)
}

/// Makes the curve shape `l` the straight lines through `points`, as open or closed as it is. False, and nothing changes, when that is no
/// shape.
pub(crate) fn set_line_nodes(l: &mut LoopData, points: &[Pt]) -> bool {
    let bound = l.native().and_then(|n| n.error_bound());
    let c = lines(points, l.closed()).filter(|c| c.closed == l.closed());
    let was = l.clone();
    let done = c.is_some_and(|c| l.set_native(c, bound).is_ok());
    if done {
        l.number_as(&was);
    }
    done
}

/// Which of `points` are nodes of [`lines`], and how many points there are before those at the end that only repeat the first one.
pub(super) fn nodes_of_lines(points: &[Pt], closed: bool) -> (Vec<usize>, usize) {
    let one = |a: usize, b: usize| dist(points[a], points[b]) < 0.999 * MIN_SIZE_MM;
    let mut v: Vec<usize> = Vec::with_capacity(points.len());
    for k in 0..points.len() {
        if v.last().is_none_or(|q| !one(*q, k)) {
            v.push(k);
        }
    }
    let mut end = points.len();
    while closed && v.len() > 3 && one(v[0], v[v.len() - 1]) {
        end = v.pop().unwrap_or(end);
    }
    (v, end)
}

/// The contour of straight lines through `points`, without those a step of the grid or less from the one before; closed when it is
/// asked for and there are three points. `None` with fewer than two.
pub(super) fn lines(points: &[Pt], closed: bool) -> Option<Contour> {
    let (nodes, _) = nodes_of_lines(points, closed);
    let closed = closed && nodes.len() > 2;
    let v: Vec<Pt> = nodes.into_iter().map(|k| points[k]).collect();
    let (first, rest) = v.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let c = rest.iter().fold(Contour::new(*first), |c, p| c.line(*p));
    if !closed {
        return Some(c);
    }
    c.line(*first).close().ok()
}

#[cfg(test)]
mod tests;
