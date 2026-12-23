//! The curves of edges, flattened to points within [`TOL_MM`](super::TOL_MM) of the exact curve.
//!
//! An edge is the piece of its curve between two vertices. A vertex is where it is in the file, never moved: the points of an
//! edge begin and end exactly on its vertices, so the edges of a face join without gaps. A vertex further than [`OFF_MM`] from
//! its curve refuses the solid.
mod spline;

use super::geometry::{cross, distance, dot, length, point, sub, times, vector, Frame, P3};
use super::part21::Entity;
use super::units::Units;
use super::{Budget, Fault, TOL_MM};
use spline::Spline;
use std::f64::consts::{FRAC_PI_4, TAU};

/// The most a straight piece may lie off its curve.
const SAG_MM: f64 = TOL_MM / 2.0;
/// The most a vertex may lie off its curve.
const OFF_MM: f64 = TOL_MM / 2.0;
/// Two vertices this near to each other may each lie so far off that their order is lost. On a curve that closes that is the
/// difference between next to nothing and all of it, so such an edge is refused.
const APART_MM: f64 = 2.0 * OFF_MM;

/// The circle an edge lies on. The edge runs counter-clockwise seen against `axis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arc {
    pub centre: P3,
    pub axis: P3,
    pub radius_mm: f64,
}

/// An edge from its first vertex to its last. A closed edge begins and ends in the same point.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub points: Vec<P3>,
    /// Its exact form when it is an arc or a full circle.
    pub arc: Option<Arc>,
}

/// The ends of an edge as its `EDGE_CURVE` gives them.
#[derive(Clone, Copy)]
pub(super) struct Ends {
    pub from: P3,
    pub to: P3,
    /// Both ends are one vertex: the edge is a whole closed curve.
    pub closed: bool,
    /// The edge runs the way its curve does.
    pub same_sense: bool,
}

impl Ends {
    /// The ends in the direction of the curve.
    fn along(&self) -> (P3, P3) {
        if self.same_sense {
            (self.from, self.to)
        } else {
            (self.to, self.from)
        }
    }

    /// The points of the edge from those along its curve, with the vertices as its ends.
    fn finish(&self, mut points: Vec<P3>) -> Vec<P3> {
        if !self.same_sense {
            points.reverse();
        }
        if let [first, .., last] = points.as_mut_slice() {
            *first = self.from;
            *last = self.to;
        }
        points
    }

    /// For a curve that closes: refuses two vertices too near to each other.
    fn apart(&self, what: &str) -> Result<(), String> {
        if !self.closed && distance(self.from, self.to) <= APART_MM {
            return Err(ambiguous(what));
        }
        Ok(())
    }
}

fn ambiguous(what: &str) -> String {
    format!("{what}: its two ends are too near to each other to tell the edge from the rest of the curve")
}

fn off_curve(what: &str, by: f64) -> String {
    format!("{what}: a vertex lies {by:.3} mm off its curve")
}

/// The points of the piece of `curve` between `ends`.
pub(super) fn flatten(curve: Entity, ends: Ends, u: &Units, b: &mut Budget) -> Result<Edge, Fault> {
    let mut curve = curve;
    // a curve that also knows its place on the two faces; only its form in space is read
    if let Some(r) = curve.simple() {
        if matches!(
            r.name(),
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE"
        ) {
            curve = r.entity(1)?;
        }
    }
    let what = curve.label();
    let unsupported = || {
        Fault::Solid(format!(
            "edge curve {} is not supported (#{})",
            curve.type_name(),
            curve.id()
        ))
    };
    let kind = curve.simple().map(|r| r.name()).unwrap_or_default();
    let edge = match kind {
        "LINE" => Edge {
            points: line(curve, ends, u, &what)?,
            arc: None,
        },
        "CIRCLE" => {
            let r = curve.must_be("CIRCLE")?;
            let f = Frame::read(r.entity(1)?, u)?;
            let radius_mm = length(&r, 2, u)?;
            Edge {
                points: ellipse(&f, [radius_mm; 2], ends, &what, b)?,
                arc: Some(Arc {
                    centre: f.o,
                    axis: if ends.same_sense {
                        f.z
                    } else {
                        times(f.z, -1.0)
                    },
                    radius_mm,
                }),
            }
        }
        "ELLIPSE" => {
            let r = curve.must_be("ELLIPSE")?;
            let f = Frame::read(r.entity(1)?, u)?;
            let axes = [length(&r, 2, u)?, length(&r, 3, u)?];
            Edge {
                points: ellipse(&f, axes, ends, &what, b)?,
                arc: None,
            }
        }
        _ => {
            let s = Spline::read(curve, u, b)?.ok_or_else(unsupported)?;
            Edge {
                points: s.piece(ends, &what, b)?,
                arc: None,
            }
        }
    };
    b.store(edge.points.len() + 8)?;
    Ok(edge)
}

fn line(curve: Entity, ends: Ends, u: &Units, what: &str) -> Result<Vec<P3>, String> {
    let r = curve.must_be("LINE")?;
    let (o, d) = (point(r.entity(1)?, u)?, vector(r.entity(2)?)?);
    if ends.closed {
        return Err(format!("{what}: an edge from a vertex to itself"));
    }
    for v in [ends.from, ends.to] {
        let c = cross(sub(v, o), d);
        let by = dot(c, c).sqrt();
        if by > OFF_MM {
            return Err(off_curve(what, by));
        }
    }
    Ok(vec![ends.from, ends.to])
}

/// A piece of an ellipse with half axes `a` along the frame's x and y; a circle has two equal ones. It runs from x to y.
fn ellipse(
    f: &Frame,
    a: [f64; 2],
    ends: Ends,
    what: &str,
    b: &mut Budget,
) -> Result<Vec<P3>, Fault> {
    if !(a[0] > 0.0 && a[1] > 0.0) {
        return Err(format!("{what}: its radius is not positive").into());
    }
    ends.apart(what)?;
    let at = |t: f64| f.at(a[0] * t.cos(), a[1] * t.sin());
    let angle = |v: P3| -> Result<f64, String> {
        let l = f.local(v);
        let t = (l[1] / a[1]).atan2(l[0] / a[0]);
        let by = distance(at(t), v);
        if by > OFF_MM {
            return Err(off_curve(what, by));
        }
        Ok(t)
    };
    let (from, to) = ends.along();
    let start = angle(from)?;
    let sweep = if ends.closed {
        TAU
    } else {
        match (angle(to)? - start).rem_euclid(TAU) {
            s if s > 0.0 => s,
            _ => TAU,
        }
    };
    // An ellipse is a circle of its larger half axis, pressed flat: no piece lies further off it than off that circle.
    let r = a[0].max(a[1]);
    let step = (2.0 * (1.0 - (SAG_MM / r).min(1.0)).acos()).min(FRAC_PI_4);
    let n = (sweep / step).ceil().max(2.0) as usize;
    b.work(n)?;
    let points = (0..=n)
        .map(|i| at(start + sweep * i as f64 / n as f64))
        .collect();
    Ok(ends.finish(points))
}
