//! The cutters, from what `Tool` says about them, worked out again: how high the edge is above the tip at a distance from the axis.
use patiocnc_core::model::Tool;

#[derive(Clone, Debug)]
pub struct Cutter {
    pub r: f64,
    shape: Shape,
}

#[derive(Clone, Debug)]
enum Shape {
    Flat,
    /// Corner radius grows from `flat` outwards: a ball (`flat` 0), a rounded corner, a convex arc profile.
    Round {
        flat: f64,
        rs: f64,
    },
    /// A flared (cove) edge: the arc turned over.
    Cove {
        rs: f64,
    },
    /// Tangent of half the included angle, and the radius of the ball at the tip.
    Cone {
        tan: f64,
        tip: f64,
    },
}

impl Cutter {
    pub fn new(t: &Tool) -> Cutter {
        let r = t.dia / 2.0;
        let half = (t.angle / 2.0).to_radians();
        let shape = match t.shape.as_str() {
            "ball" => Shape::Round { flat: 0.0, rs: r },
            "vbit" | "engrave" | "taper" => Shape::Cone {
                tan: half.tan(),
                tip: t.tip.max(0.0).min(r / half.cos()),
            },
            "arc" if t.concave => Shape::Cove { rs: t.arc.max(r) },
            "arc" => Shape::Round {
                flat: (r - t.arc).max(0.0),
                rs: t.arc.max(0.05),
            },
            // a bull nose has no corner radius in the model: the app cuts and shows it as a flat end mill
            _ => Shape::Flat,
        };
        Cutter { r, shape }
    }

    pub fn is_flat(&self) -> bool {
        matches!(self.shape, Shape::Flat)
    }

    /// Sharp cone: tan of half its angle.
    pub fn cone(&self) -> Option<(f64, f64)> {
        match self.shape {
            Shape::Cone { tan, tip } => Some((tan, tip)),
            _ => None,
        }
    }

    /// Height of the edge above the tip at `d` from the axis; infinite outside the tool.
    pub fn rise(&self, d: f64) -> f64 {
        if d > self.r {
            return f64::INFINITY;
        }
        let bow = |rs: f64, u: f64| rs - (rs * rs - u * u).max(0.0).sqrt();
        match self.shape {
            Shape::Flat => 0.0,
            Shape::Round { flat, rs } => bow(rs, (d - flat).max(0.0)),
            Shape::Cove { rs } => bow(rs, self.r) - bow(rs, self.r - d),
            Shape::Cone { tan, tip } => {
                // the ball touches the cone where the normals agree
                let a = tan.atan();
                let touch = tip * a.cos();
                if d <= touch {
                    bow(tip, d)
                } else {
                    tip * (1.0 - a.sin()) + (d - touch) / tan
                }
            }
        }
    }

    /// Half the width it cuts at the surface when its tip is `depth` deep.
    pub fn half_width(&self, depth: f64) -> f64 {
        if self.is_flat() || self.rise(self.r) <= depth {
            return self.r;
        }
        let (mut lo, mut hi) = (0.0, self.r);
        for _ in 0..60 {
            let m = 0.5 * (lo + hi);
            if self.rise(m) <= depth {
                lo = m;
            } else {
                hi = m;
            }
        }
        lo
    }

    /// The lowest point of the edge over a spot while the tip goes from `a` to `b`, and how far the axis is from it then.
    pub fn sweep(&self, a: [f64; 3], b: [f64; 3], p: [f64; 2]) -> Option<(f64, f64)> {
        let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let (ex, ey) = (p[0] - a[0], p[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let at = |t: f64| (ex - t * dx).hypot(ey - t * dy);
        if l2 < 1e-18 {
            let d = at(0.0);
            return (d <= self.r).then(|| (a[2].min(b[2]) + self.rise(d), d));
        }
        // the part of the move with the spot under the tool
        let mid = (ex * dx + ey * dy) / l2;
        let off2 = (ex * ex + ey * ey - mid * mid * l2).max(0.0);
        let r2 = self.r * self.r;
        if off2 > r2 {
            return None;
        }
        let half = ((r2 - off2) / l2).sqrt();
        let (lo, hi) = ((mid - half).max(0.0), (mid + half).min(1.0));
        if lo > hi {
            return None;
        }
        let z = |t: f64| a[2] + t * dz + self.rise(at(t).min(self.r));
        let near = mid.clamp(lo, hi);
        if dz.abs() < 1e-9 {
            return Some((z(near), at(near)));
        }
        if self.is_flat() {
            let t = if dz < 0.0 { hi } else { lo };
            // how deep into the cut the spot is: judged at the nearest the axis comes
            return Some((z(t), at(near)));
        }
        // A relief has many short sloping pieces. In the vertical plane through
        // the sample parallel to travel, the ball cuts a circle of radius
        // sqrt(r² - off²). Its lowest contact has a normal perpendicular to
        // the ramp. Project that radius along travel, then clip to the piece.
        if matches!(self.shape, Shape::Round {flat: 0., rs} if rs == self.r) {
            let t = (mid - half * dz / (l2 + dz * dz).sqrt()).clamp(lo, hi);
            return Some((z(t), at(t)));
        }
        // lowest over the move: a scan (a cove is not convex), then a finer one around the best
        let (mut best, mut bt) = (f64::INFINITY, near);
        for k in 0..=8 {
            let t = lo + (hi - lo) * k as f64 / 8.0;
            let v = z(t);
            if v < best {
                (best, bt) = (v, t);
            }
        }
        let mut w = (hi - lo) / 8.0;
        for _ in 0..14 {
            w *= 0.5;
            for t in [(bt - w).max(lo), (bt + w).min(hi)] {
                let v = z(t);
                if v < best {
                    (best, bt) = (v, t);
                }
            }
        }
        Some((best, at(bt)))
    }
}
