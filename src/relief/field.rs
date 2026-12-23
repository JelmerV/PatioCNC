//! The surface to carve, and how low a tool can go over it.
use crate::model::Relief;

/// The surface to carve as heights in mm (0 = stock top, -depth = the base of the model), on a grid with a margin around the model.
pub struct Field {
    /// World position of the centre of cell (0, 0), and the cell size.
    pub ox: f64,
    pub oy: f64,
    pub g: f64,
    pub nx: usize,
    pub ny: usize,
    /// Cells of margin around the model.
    pub pad: usize,
    pub z: Vec<f32>,
    pub base: f32,
}

impl Field {
    /// `depth`: how deep the model's highest point to its lowest is carved, i.e. the model base sits at `-depth`.
    pub fn new(rel: &Relief, depth: f64, margin_mm: f64) -> Field {
        let g = rel.res * rel.scale;
        let pad = (margin_mm / g).ceil() as usize + 2;
        let (nx, ny) = (rel.nx + 2 * pad, rel.ny + 2 * pad);
        let base = -depth as f32;
        let mut z = vec![base; nx * ny];
        let h = rel.heights();
        for j in 0..rel.ny {
            for i in 0..rel.nx {
                z[(j + pad) * nx + i + pad] = base + h[j * rel.nx + i] * depth as f32;
            }
        }
        // a picture goes on past its border at the border's heights: with the base there instead, a light border (a white background) would stand
        // as a wall over the whole rectangle of the picture, and the tool would cut a trench around it
        if rel.edge {
            for j in 0..ny {
                for i in 0..nx {
                    let (si, sj) = (
                        (i as i64 - pad as i64).clamp(0, rel.nx as i64 - 1) as usize,
                        (j as i64 - pad as i64).clamp(0, rel.ny as i64 - 1) as usize,
                    );
                    z[j * nx + i] = base + h[sj * rel.nx + si] * depth as f32;
                }
            }
        }
        Field {
            ox: rel.x + 0.5 * g - pad as f64 * g,
            oy: rel.y + 0.5 * g - pad as f64 * g,
            g,
            nx,
            ny,
            pad,
            z,
            base,
        }
    }
    pub fn at(&self, i: i64, j: i64) -> f32 {
        if i < 0 || j < 0 || i >= self.nx as i64 || j >= self.ny as i64 {
            self.base
        } else {
            self.z[j as usize * self.nx + i as usize]
        }
    }
    /// The same surface with x and y swapped, so lines along X of this one are lines along Y of the original.
    pub fn transposed(&self) -> Field {
        let mut z = vec![self.base; self.nx * self.ny];
        for j in 0..self.ny {
            for i in 0..self.nx {
                z[i * self.ny + j] = self.z[j * self.nx + i];
            }
        }
        Field {
            ox: self.oy,
            oy: self.ox,
            g: self.g,
            nx: self.ny,
            ny: self.nx,
            pad: self.pad,
            z,
            base: self.base,
        }
    }
    pub fn x(&self, i: i64) -> f64 {
        self.ox + i as f64 * self.g
    }
    pub fn y(&self, j: i64) -> f64 {
        self.oy + j as f64 * self.g
    }
}

/// The cells under a tool and how high its edge is above its tip there.
pub struct Footprint(pub Vec<(i32, i32, f32)>);

impl Footprint {
    pub fn new(g: f64, r: f64, rise: impl Fn(f64) -> f64) -> Footprint {
        let rc = (r / g).floor() as i32;
        let mut v = Vec::new();
        for dj in -rc..=rc {
            for di in -rc..=rc {
                let rho = g * ((di * di + dj * dj) as f64).sqrt();
                if rho <= r + 1e-9 {
                    v.push((di, dj, rise(rho.min(r)) as f32));
                }
            }
        }
        if v.is_empty() {
            v.push((0, 0, 0.0));
        }
        Footprint(v)
    }
}

impl Field {
    /// Lowest height of the tool tip at cell (i, j) that keeps the whole tool on or above the surface, plus `allow`.
    pub fn tip(&self, i: i64, j: i64, fp: &Footprint, allow: f32) -> f32 {
        let mut t = f32::MIN;
        for &(di, dj, rise) in &fp.0 {
            let v = self.at(i + di as i64, j + dj as i64) + allow - rise;
            if v > t {
                t = v;
            }
        }
        t
    }
}
