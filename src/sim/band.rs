//! Cutting moves into rows of the simulated surface: the inner loops of `Sim`, on a strip of the grid that one thread owns.
use super::SimTool;
use crate::toolpath::Move;

/// What cutting needs to know besides the heights.
#[derive(Clone, Copy)]
pub(super) struct Grid<'a> {
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) cell: f64,
    pub(super) ox: f64,
    pub(super) oy: f64,
    pub(super) t: f64,
    pub(super) tools: &'a [SimTool],
    pub(super) skip: &'a [bool],
    pub(super) draws: &'a [bool],
}

/// Whole rows of the surface, from `row0` on: what one thread cuts.
pub(super) struct Band<'a> {
    pub(super) grid: Grid<'a>,
    pub(super) row0: usize,
    pub(super) z: &'a mut [f32],
    /// The grid points changed (`[ix0, iy0, ix1, iy1]`, inclusive).
    pub(super) dirty: Option<[usize; 4]>,
}

/// The smallest rectangle around both.
pub(super) fn union(a: Option<[usize; 4]>, b: Option<[usize; 4]>) -> Option<[usize; 4]> {
    match (a, b) {
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
        _ => a.or(b),
    }
}

impl Band<'_> {
    /// The rows from `iy0` to `iy1` that are in this band and on the grid (none: the first is past the last).
    fn rows(&self, iy0: usize, iy1: usize) -> (usize, usize) {
        let end = (self.row0 + self.z.len() / self.grid.nx).min(self.grid.ny);
        (iy0.max(self.row0), iy1.min(end - 1))
    }

    pub(super) fn stamp(&mut self, op: usize, x: f64, y: f64, z: f64) {
        let (x, y) = (x - self.grid.ox, y - self.grid.oy);
        let Some(tool) = self.grid.tools.get(op) else {
            return;
        };
        let mut changed = false;
        let half_cell = self.grid.cell * 0.5;
        let (r, ext) = (tool.r, tool.r + half_cell);
        if r <= 0.0 {
            return;
        }
        let inv_cell = 1.0 / self.grid.cell;
        let inv_step = 2.0 * inv_cell;
        let b_rim = z + tool.rim_rise;
        let bottom = -self.grid.t as f32;
        let (ix0, ix1) = (
            (((x - ext) * inv_cell).floor().max(0.0)) as usize,
            (((x + ext) * inv_cell).ceil().max(0.0) as usize).min(self.grid.nx - 1),
        );
        let (iy0, iy1) = self.rows(
            (((y - ext) * inv_cell).floor().max(0.0)) as usize,
            ((y + ext) * inv_cell).ceil().max(0.0) as usize,
        );
        if iy0 > iy1 {
            return;
        }
        for iy in iy0..=iy1 {
            let dy = iy as f64 * self.grid.cell - y;
            for ix in ix0..=ix1 {
                let dx = ix as f64 * self.grid.cell - x;
                let rho = (dx * dx + dy * dy).sqrt();
                let Some(v) = tool.cut_height(inv_step, inv_cell, half_cell, b_rim, z, rho) else {
                    continue;
                };
                let c = &mut self.z[(iy - self.row0) * self.grid.nx + ix];
                if v < *c {
                    *c = v.max(bottom);
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty = union(self.dirty, Some([ix0, iy0, ix1, iy1]));
        }
    }

    /// Cuts a level stretch from `a` to `b` at height `z` in one sweep: every cell takes the cutter's height at its distance from the
    /// stretch. The same as stamping the cutter all along it, because the cutter (and its edge band) never gets lower further out.
    pub(super) fn stamp_level(&mut self, slot: usize, a: [f64; 2], b: [f64; 2], z: f64) {
        let (a, b) = (
            [a[0] - self.grid.ox, a[1] - self.grid.oy],
            [b[0] - self.grid.ox, b[1] - self.grid.oy],
        );
        let Some(tool) = self.grid.tools.get(slot) else {
            return;
        };
        let mut changed = false;
        let half_cell = self.grid.cell * 0.5;
        let (r, ext) = (tool.r, tool.r + half_cell);
        if r <= 0.0 {
            return;
        }
        let inv_cell = 1.0 / self.grid.cell;
        let inv_step = 2.0 * inv_cell;
        let b_rim = z + tool.rim_rise;
        let bottom = -self.grid.t as f32;
        // the cutter only lowers cells where its surface is below the stock top: past the first table entry that reaches z = 0 (and with
        // no edge band above the stock) nothing changes, so the sweep is cut down to that radius (a shallow V-carve ring needs a few mm, not the whole cone)
        let step = half_cell;
        let ext = if b_rim >= 0.0 {
            let k = tool.tab.partition_point(|&h| z + (h as f64) < 0.0);
            ext.min((k as f64 + 1.0) * step)
        } else {
            ext
        };
        let (x0, x1, y0, y1) = (
            a[0].min(b[0]) - ext,
            a[0].max(b[0]) + ext,
            a[1].min(b[1]) - ext,
            a[1].max(b[1]) + ext,
        );
        let (sx0, sx1, sy0, sy1) = (
            a[0].min(b[0]),
            a[0].max(b[0]),
            a[1].min(b[1]),
            a[1].max(b[1]),
        );
        let (ix0, ix1) = (
            ((x0 * inv_cell).floor().max(0.0)) as usize,
            ((x1 * inv_cell).ceil().max(0.0) as usize).min(self.grid.nx - 1),
        );
        let (iy0, iy1) = self.rows(
            ((y0 * inv_cell).floor().max(0.0)) as usize,
            (y1 * inv_cell).ceil().max(0.0) as usize,
        );
        if iy0 > iy1 {
            return;
        }
        let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = ux * ux + uy * uy;
        let inv_l2 = if l2 > 0.0 { 1.0 / l2 } else { 0.0 };
        let ext2 = ext * ext;
        // for diagonal stretches, intersect each scanline with the infinite strip of perpendicular distance `ext`
        let (inv_uy, strip_w) = if uy.abs() > 1e-9 {
            (1.0 / uy, ext * l2.sqrt() / uy.abs())
        } else {
            (0.0, f64::INFINITY)
        };
        // no grid point gets lower than the cutter's tip: one already that deep is left at once (passes overlap, so most are)
        let deepest =
            (z + tool.tab.first().copied().unwrap_or(0.0) as f64).max(-self.grid.t) as f32;
        // inside the flat bottom and clear of the edge band, every cell gets `deepest` without `sqrt` or `cut_height`
        let flat_in = tool.flat_r.min(r - half_cell).max(0.0);
        let flat_in2 = if flat_in > 0.0 {
            flat_in * flat_in
        } else {
            -1.0
        };
        for iy in iy0..=iy1 {
            let py = iy as f64 * self.grid.cell;
            // the cells of this row that can be within `ext` of the stretch
            let dyc = if py < sy0 {
                sy0 - py
            } else if py > sy1 {
                py - sy1
            } else {
                0.0
            };
            if dyc > ext {
                continue;
            }
            let half = (ext2 - dyc * dyc).sqrt();
            let (mut lo, mut hi) = (sx0 - half, sx1 + half);
            if inv_uy != 0.0 {
                let xc = a[0] + ux * (py - a[1]) * inv_uy;
                lo = lo.max(xc - strip_w);
                hi = hi.min(xc + strip_w);
            }
            if lo > hi || hi < 0.0 {
                continue;
            }
            let rx0 = ((lo * inv_cell).floor().max(0.0) as usize).max(ix0);
            let rx1 = ((hi * inv_cell).ceil().max(0.0) as usize).min(ix1);
            if rx0 > rx1 {
                continue;
            }
            let row = (iy - self.row0) * self.grid.nx;
            let (qy, ay) = (py - a[1], (py - a[1]) * uy);
            for ix in rx0..=rx1 {
                let c = &mut self.z[row + ix];
                if *c <= deepest {
                    continue;
                }
                let qx = ix as f64 * self.grid.cell - a[0];
                let t = ((qx * ux + ay) * inv_l2).clamp(0.0, 1.0);
                let (dx, dy) = (qx - ux * t, qy - uy * t);
                let d2 = dx * dx + dy * dy;
                if d2 > ext2 {
                    continue;
                }
                if d2 <= flat_in2 {
                    *c = deepest;
                    changed = true;
                    continue;
                }
                let Some(v) = tool.cut_height(inv_step, inv_cell, half_cell, b_rim, z, d2.sqrt())
                else {
                    continue;
                };
                if v < *c {
                    *c = v.max(bottom);
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty = union(self.dirty, Some([ix0, iy0, ix1, iy1]));
        }
    }

    /// Cuts the part of a move between fractions `f0` and `f1` of its length.
    pub(super) fn stamp_move(&mut self, m: &Move, f0: f64, f1: f64) {
        if !m.cut
            || f1 <= f0
            || self.grid.skip.get(m.op).copied().unwrap_or(false)
            || self.grid.draws.get(m.op).copied().unwrap_or(false)
        {
            return;
        }
        let slot = m.slot();
        // most moves reach only a few of the bands
        let reach = self.grid.tools.get(slot).map_or(0.0, |t| t.r) + 2.0 * self.grid.cell;
        let row = |y: f64| (y - self.grid.oy) / self.grid.cell;
        let end = self.row0 + self.z.len() / self.grid.nx;
        if row(m.from[1].max(m.to[1]) + reach) < self.row0 as f64
            || row(m.from[1].min(m.to[1]) - reach) > end as f64
        {
            return;
        }
        // when the cutter never gets lower further out (almost every tool), the move is swept in level pieces: one piece for a level move,
        // pieces at most 0.01 mm apart in height for a ramp (each cut at its lower end, so a ramp is never left too high), and one piece at
        // the bottom for a plunge. Much faster than stamping the cutter every 0.7 cell, above all for big cutters.
        if self.grid.tools.get(slot).is_some_and(|t| t.monotonic) {
            let at = |f: f64| {
                [
                    m.from[0] + (m.to[0] - m.from[0]) * f,
                    m.from[1] + (m.to[1] - m.from[1]) * f,
                    m.from[2] + (m.to[2] - m.from[2]) * f,
                ]
            };
            let horiz = (m.to[0] - m.from[0]).hypot(m.to[1] - m.from[1]) * (f1 - f0);
            let dz = (m.to[2] - m.from[2]).abs() * (f1 - f0);
            let n = ((dz / 0.01)
                .ceil()
                .min((horiz / (self.grid.cell * 0.7)).ceil()) as usize)
                .max(1);
            for i in 0..n {
                let (a, b) = (
                    at(f0 + (f1 - f0) * i as f64 / n as f64),
                    at(f0 + (f1 - f0) * (i + 1) as f64 / n as f64),
                );
                let z = a[2].min(b[2]);
                if z > 0.0 {
                    continue;
                }
                self.stamp_level(slot, [a[0], a[1]], [b[0], b[1]], z);
            }
            return;
        }
        let d = ((m.to[0] - m.from[0]).powi(2)
            + (m.to[1] - m.from[1]).powi(2)
            + (m.to[2] - m.from[2]).powi(2))
        .sqrt()
            * (f1 - f0);
        let n = ((d / (self.grid.cell * 0.7)).ceil() as usize).max(1);
        for i in 0..=n {
            let f = f0 + (f1 - f0) * i as f64 / n as f64;
            if i == 0 && f0 > 0.0 {
                continue;
            }
            // skip samples clearly above the stock
            let z = m.from[2] + (m.to[2] - m.from[2]) * f;
            if z > 0.0 {
                continue;
            }
            self.stamp(
                m.slot(),
                m.from[0] + (m.to[0] - m.from[0]) * f,
                m.from[1] + (m.to[1] - m.from[1]) * f,
                z,
            );
        }
    }
}
