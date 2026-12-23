//! Points, directions, placements and the surfaces of faces, in millimetres. No surface is evaluated: a face is described by what
//! tells a floor from a wall, its bounds come from its edges.
use super::part21::{Entity, Record};
use super::units::Units;
use super::{MAX_MM, TOL_MM};

/// A point in mm, or a direction of length 1.
pub type P3 = [f64; 3];

pub(super) fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(super) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(super) fn times(a: P3, k: f64) -> P3 {
    a.map(|v| v * k)
}
pub(super) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(super) fn distance(a: P3, b: P3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
fn unit(a: P3) -> Option<P3> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-12).then(|| times(a, 1.0 / l))
}

/// How far `p` lies from the straight piece from `a` to `b`.
pub(super) fn to_segment(p: P3, a: P3, b: P3) -> f64 {
    let d = sub(b, a);
    let l = dot(d, d);
    let t = if l > 0.0 {
        (dot(sub(p, a), d) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, add(a, times(d, t)))
}

/// A length in mm that is neither damaged nor absurd.
pub(super) fn length(r: &Record, i: usize, u: &Units) -> Result<f64, String> {
    let v = r.number(i)? * u.mm;
    if v.abs() > MAX_MM {
        return Err(r.error("larger than 1 km"));
    }
    Ok(v)
}

fn three(r: &Record) -> Result<P3, String> {
    // counted before it is read: many entities may share a list of a million numbers
    let n = r.list(1)?.len();
    if n != 3 {
        return Err(r.error(format!("should have 3 coordinates, but has {n}")));
    }
    let v = r.numbers(1)?;
    Ok([v[0], v[1], v[2]])
}

/// A `CARTESIAN_POINT`.
pub(super) fn point(e: Entity, u: &Units) -> Result<P3, String> {
    let r = e.expect("CARTESIAN_POINT")?;
    let p = times(three(&r)?, u.mm);
    if p.iter().any(|v| v.abs() > MAX_MM) {
        return Err(r.error("further than 1 km from the origin"));
    }
    Ok(p)
}

/// A `DIRECTION`, made 1 long.
fn direction(e: Entity) -> Result<P3, String> {
    let r = e.expect("DIRECTION")?;
    unit(three(&r)?).ok_or_else(|| r.error("has no direction"))
}

/// The direction of a `VECTOR`.
pub(super) fn vector(e: Entity) -> Result<P3, String> {
    direction(e.expect("VECTOR")?.entity(1)?)
}

/// An `AXIS2_PLACEMENT_3D`: an origin and three axes at right angles, right-handed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub o: P3,
    pub x: P3,
    pub y: P3,
    pub z: P3,
}

impl Frame {
    pub fn read(e: Entity, u: &Units) -> Result<Frame, String> {
        let r = e.expect("AXIS2_PLACEMENT_3D")?;
        let o = point(r.entity(1)?, u)?;
        let z = if r.is_omitted(2)? {
            [0.0, 0.0, 1.0]
        } else {
            direction(r.entity(2)?)?
        };
        let near_x = if !r.is_omitted(3)? {
            direction(r.entity(3)?)?
        } else if z[0].abs() < 1.0 - 1e-9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        // the part of it at right angles to z
        let x = sub(near_x, times(z, dot(near_x, z)));
        if dot(x, x) < 1e-12 {
            return Err(r.error("its two directions are the same"));
        }
        let x = unit(x).ok_or_else(|| r.error("has no direction"))?;
        Ok(Frame {
            o,
            x,
            y: cross(z, x),
            z,
        })
    }

    /// `p` along the three axes, from the origin.
    pub fn local(&self, p: P3) -> P3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }

    pub fn at(&self, x: f64, y: f64) -> P3 {
        add(self.o, add(times(self.x, x), times(self.y, y)))
    }
}

/// What a face lies on.
#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// `normal` points out of the material.
    Plane { origin: P3, normal: P3 },
    /// `convex`: the material is on the side of the axis (a rounded corner), not around it (a bore).
    Cylinder {
        origin: P3,
        axis: P3,
        radius_mm: f64,
        convex: bool,
    },
    /// `radius_mm` at `origin`, growing along `axis` by the tangent of `half_angle_rad`. `convex` as for a cylinder.
    Cone {
        origin: P3,
        axis: P3,
        radius_mm: f64,
        half_angle_rad: f64,
        convex: bool,
    },
    /// A curve moved along `direction`.
    Extrusion { direction: P3 },
    /// Any other surface.
    Other,
}

impl Surface {
    /// `outward`: the surface's own normal points out of the material.
    pub(super) fn read(e: Entity, outward: bool, u: &Units) -> Result<Surface, String> {
        let Some(r) = e.simple() else {
            return Ok(Surface::Other);
        };
        Ok(match r.name() {
            "PLANE" => {
                let f = Frame::read(r.entity(1)?, u)?;
                Surface::Plane {
                    origin: f.o,
                    normal: if outward { f.z } else { times(f.z, -1.0) },
                }
            }
            "CYLINDRICAL_SURFACE" => {
                let f = Frame::read(r.entity(1)?, u)?;
                let radius_mm = length(&r, 2, u)?;
                if radius_mm <= 0.0 {
                    return Err(r.error("its radius is not positive"));
                }
                Surface::Cylinder {
                    origin: f.o,
                    axis: f.z,
                    radius_mm,
                    convex: outward,
                }
            }
            "CONICAL_SURFACE" => {
                let f = Frame::read(r.entity(1)?, u)?;
                let radius_mm = length(&r, 2, u)?;
                let rad = u
                    .rad
                    .ok_or_else(|| r.error("the file does not say in which unit its angles are"))?;
                let half_angle_rad = r.number(3)? * rad;
                if radius_mm < 0.0
                    || !(half_angle_rad > 0.0 && half_angle_rad < std::f64::consts::FRAC_PI_2)
                {
                    return Err(r.error("not a cone: its radius or its angle is out of range"));
                }
                Surface::Cone {
                    origin: f.o,
                    axis: f.z,
                    radius_mm,
                    half_angle_rad,
                    convex: outward,
                }
            }
            "SURFACE_OF_LINEAR_EXTRUSION" => Surface::Extrusion {
                direction: vector(r.entity(2)?)?,
            },
            _ => Surface::Other,
        })
    }

    /// How far `p` lies off the surface, for one whose edges are checked against it: a plane gives a floor its depth, so its
    /// edges have to agree with it.
    pub(super) fn off(&self, p: P3) -> Option<f64> {
        match self {
            Surface::Plane { origin, normal } => Some(dot(sub(p, *origin), *normal).abs()),
            _ => None,
        }
        .filter(|d| *d > TOL_MM)
    }
}
