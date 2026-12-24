//! The roughing plan, and the stock it has cleared so far.
use super::Field;

/// Roughing plan: the lowest height the roughing tool may reach at each cell of a coarser grid.
pub struct Rough {
    pub ox: f64,
    pub oy: f64,
    pub gc: f64,
    pub nx: usize,
    pub ny: usize,
    pub t: Vec<f32>,
    pub min_t: f32,
}

impl Rough {
    /// `k`: fine cells per coarse cell. The surface is max-pooled first, so the coarse grid never lets the tool cut too deep.
    pub fn new(
        f: &Field,
        k: usize,
        r: f64,
        allow: f32,
        rise: impl Fn(f64) -> f64,
        margin: usize,
    ) -> Rough {
        match Self::build(f, k, r, allow, rise, margin, &|| {
            Ok::<(), std::convert::Infallible>(())
        }) {
            Ok(rough) => rough,
            Err(never) => match never {},
        }
    }

    /// Cancellable variant of [`Rough::new`]; returns `None` when `cancel` is set.
    pub(crate) fn new_cancel(
        f: &Field,
        k: usize,
        r: f64,
        allow: f32,
        rise: impl Fn(f64) -> f64,
        margin: usize,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Option<Rough> {
        use std::sync::atomic::Ordering;
        Self::build(f, k, r, allow, rise, margin, &|| {
            if cancel.load(Ordering::Relaxed) {
                Err(())
            } else {
                Ok(())
            }
        })
        .ok()
    }

    fn build<E>(
        f: &Field,
        k: usize,
        r: f64,
        allow: f32,
        rise: impl Fn(f64) -> f64,
        margin: usize,
        check: &(impl Fn() -> Result<(), E> + Sync),
    ) -> Result<Rough, E> {
        let k = k.max(1);
        let (i0, i1) = (f.pad - margin, f.nx - f.pad + margin);
        let (j0, j1) = (f.pad - margin, f.ny - f.pad + margin);
        let (nx, ny) = ((i1 - i0).div_ceil(k), (j1 - j0).div_ceil(k));
        let gc = f.g * k as f64;
        let mut s = vec![f32::MIN; nx * ny];
        for cj in 0..ny {
            if cj % 32 == 0 {
                check()?;
            }
            for ci in 0..nx {
                let mut m = f32::MIN;
                for dj in 0..k {
                    for di in 0..k {
                        m = m.max(f.at((i0 + ci * k + di) as i64, (j0 + cj * k + dj) as i64));
                    }
                }
                s[cj * nx + ci] = m + allow;
            }
        }
        // the coarse footprint, a little wider to cover the rounding of the grid
        let rc = ((r + 0.7 * gc) / gc).floor() as i32;
        let mut fp: Vec<(i32, i32, f32)> = Vec::new();
        for dj in -rc..=rc {
            for di in -rc..=rc {
                let rho = gc * ((di * di + dj * dj) as f64).sqrt();
                if rho <= r + 0.7 * gc + 1e-9 {
                    fp.push((di, dj, rise(rho.min(r)) as f32));
                }
            }
        }
        // each row of the plan on whichever core is free
        use rayon::prelude::*;
        let floor = f.base + allow - rise(0.0) as f32;
        let mut t = vec![f32::MIN; nx * ny];
        t.par_chunks_mut(nx).enumerate().for_each(|(cj, row)| {
            if check().is_err() {
                return;
            }
            let cj = cj as i32;
            for (ci, out) in row.iter_mut().enumerate() {
                let ci = ci as i32;
                let mut m = floor;
                for &(di, dj, rs) in &fp {
                    let (a, b) = (ci + di, cj + dj);
                    let v = if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                        f.base + allow
                    } else {
                        s[b as usize * nx + a as usize]
                    };
                    m = m.max(v - rs);
                }
                *out = m;
            }
        });
        check()?;
        let min_t = t.iter().copied().fold(f32::MAX, f32::min);
        Ok(Rough {
            ox: f.x((i0 + k / 2) as i64) - if k.is_multiple_of(2) { 0.5 * f.g } else { 0.0 },
            oy: f.y((j0 + k / 2) as i64) - if k.is_multiple_of(2) { 0.5 * f.g } else { 0.0 },
            gc,
            nx,
            ny,
            t,
            min_t,
        })
    }
    pub fn x(&self, ci: usize) -> f64 {
        self.ox + ci as f64 * self.gc
    }
    pub fn y(&self, cj: usize) -> f64 {
        self.oy + cj as f64 * self.gc
    }
    /// Runs (first, last cell) of row `cj` where the tool can be at height `z`.
    pub fn runs(&self, cj: usize, z: f32) -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        let mut start: Option<usize> = None;
        for ci in 0..self.nx {
            let ok = self.t[cj * self.nx + ci] <= z + 1e-6;
            match (ok, start) {
                (true, None) => start = Some(ci),
                (false, Some(s)) => {
                    v.push((s, ci - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            v.push((s, self.nx - 1));
        }
        v
    }
    /// True when the straight line between two points stays where the tool can be at height `z`.
    pub fn open_line(&self, a: [f64; 2], b: [f64; 2], z: f32) -> bool {
        let n = (((b[0] - a[0]).hypot(b[1] - a[1])) / (self.gc * 0.5))
            .ceil()
            .max(1.0) as usize;
        (0..=n).all(|s| {
            let f = s as f64 / n as f64;
            let (x, y) = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
            let ci = ((x - self.ox) / self.gc).round();
            let cj = ((y - self.oy) / self.gc).round();
            ci >= 0.0
                && cj >= 0.0
                && (ci as usize) < self.nx
                && (cj as usize) < self.ny
                && self.t[cj as usize * self.nx + ci as usize] <= z + 1e-6
        })
    }
}

/// What the roughing has taken away so far: the height of the stock (mm, from the top) at each cell of the roughing grid.
/// Layer by layer the cutter cannot get close to the high parts of the model, so it leaves ledges of uncut stock beside them;
/// this tells the roughing how far down it may drop in a rapid move without the edge of the cutter meeting one.
pub struct Cleared {
    ox: f64,
    oy: f64,
    gc: f64,
    nx: usize,
    ny: usize,
    z: Vec<f32>,
}

impl Cleared {
    /// The roughing grid holds the places of the cutter's axis: the stock reaches a cutter radius `r` further on every side.
    pub fn new(rp: &Rough, r: f64) -> Cleared {
        let rim = (r / rp.gc).ceil() as usize + 1;
        let (nx, ny) = (rp.nx + 2 * rim, rp.ny + 2 * rim);
        Cleared {
            ox: rp.ox - rim as f64 * rp.gc,
            oy: rp.oy - rim as f64 * rp.gc,
            gc: rp.gc,
            nx,
            ny,
            z: vec![0.0; nx * ny],
        }
    }

    fn cells(&self, p: [f64; 2], r: f64, mut f: impl FnMut(usize, f64)) {
        let (cx, cy) = ((p[0] - self.ox) / self.gc, (p[1] - self.oy) / self.gc);
        let rc = r / self.gc;
        let (i0, i1) = (
            (cx - rc).floor().max(0.0) as usize,
            ((cx + rc).ceil().max(-1.0) as i64).min(self.nx as i64 - 1),
        );
        let (j0, j1) = (
            (cy - rc).floor().max(0.0) as usize,
            ((cy + rc).ceil().max(-1.0) as i64).min(self.ny as i64 - 1),
        );
        if i1 < 0 || j1 < 0 {
            return;
        }
        for j in j0..=j1 as usize {
            for i in i0..=i1 as usize {
                let rho = ((i as f64 - cx).powi(2) + (j as f64 - cy).powi(2)).sqrt() * self.gc;
                if rho <= r {
                    f(j * self.nx + i, rho);
                }
            }
        }
    }

    /// The cutter (radius `r`, profile `rise`: the height of its edge above the tip at each distance from the axis) moved
    /// from `a` to `b` with its tip at `z`. Only cells well inside its reach count as cleared, so the guess errs on the safe side.
    pub fn cut(&mut self, a: [f64; 2], b: [f64; 2], z: f64, r: f64, rise: &dyn Fn(f64) -> f64) {
        let reach = (r - 0.5 * self.gc).max(0.0);
        let n = (((b[0] - a[0]).hypot(b[1] - a[1])) / (self.gc * 0.5))
            .ceil()
            .max(1.0) as usize;
        for s in 0..=n {
            let f = s as f64 / n as f64;
            let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            let mut hit: Vec<(usize, f32)> = Vec::new();
            self.cells(p, reach, |ix, rho| hit.push((ix, (z + rise(rho)) as f32)));
            for (ix, v) in hit {
                if v < self.z[ix] {
                    self.z[ix] = v;
                }
            }
        }
    }

    /// The height the tip can drop to at `p` without the cutter meeting uncut stock: the highest stock under its footprint,
    /// less the rise of its edge there.
    pub fn tip_height(&self, p: [f64; 2], r: f64, rise: &dyn Fn(f64) -> f64) -> f64 {
        let mut h = f64::NEG_INFINITY;
        self.cells(p, r + 0.5 * self.gc, |ix, rho| {
            h = h.max(self.z[ix] as f64 - rise(rho.min(r)))
        });
        h
    }
}
