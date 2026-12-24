//! Sample points over the stock: how high the material still stands at each, and how far each is from an outline. A height is exact
//! at its point; nothing is averaged over a cell. Besides the regular samples there are probes: points a hair beside the drawn lines,
//! so a wall that is a tenth of a millimetre off is seen however far apart the samples are.
use super::cutter::Cutter;
use super::drawing::P2;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Grid {
    pub nx: usize,
    pub ny: usize,
    pub cell: f64,
    /// Lower-left corner, on the stock's own coordinates.
    pub from: P2,
    pub probes: Vec<Probe>,
    /// The probes in squares of [`BIN`] mm.
    bins: HashMap<(i32, i32), Vec<u32>>,
}

/// A point beside a drawn line, and the direction away from that line.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub at: P2,
    pub away: P2,
}
const BIN: f64 = 2.0;

impl Grid {
    /// About `max` points over the box `b`, no closer than `fine`.
    pub fn new(b: [f64; 4], max: usize, fine: f64) -> Grid {
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let cell = (w * h / max as f64).sqrt().max(fine);
        Grid {
            nx: ((w / cell) as usize).max(1),
            ny: ((h / cell) as usize).max(1),
            cell,
            from: [b[0], b[1]],
            probes: vec![],
            bins: HashMap::new(),
        }
    }

    pub fn probe(&mut self, p: Probe) {
        let k = self.probes.len() as u32;
        self.bins.entry(bin(p.at)).or_default().push(k);
        self.probes.push(p);
    }
    /// The regular samples come first, then the probes.
    pub fn regular(&self) -> usize {
        self.nx * self.ny
    }
    pub fn len(&self) -> usize {
        self.regular() + self.probes.len()
    }
    pub fn at(&self, k: usize) -> P2 {
        if let Some(p) = k.checked_sub(self.regular()) {
            return self.probes[p].at;
        }
        [
            self.from[0] + ((k % self.nx) as f64 + 0.5) * self.cell,
            self.from[1] + ((k / self.nx) as f64 + 0.5) * self.cell,
        ]
    }
    /// The points in a row or column between two coordinates.
    fn span(&self, axis: usize, a: f64, b: f64) -> std::ops::Range<usize> {
        let (a, b) = (a - self.from[axis], b - self.from[axis]);
        let n = [self.nx, self.ny][axis];
        self.cells(a, b, n)
    }
    fn cells(&self, a: f64, b: f64, n: usize) -> std::ops::Range<usize> {
        let lo = (a / self.cell - 0.5).ceil().max(0.0) as usize;
        let hi = ((b / self.cell - 0.5).floor() + 1.0).max(0.0) as usize;
        lo.min(n)..hi.min(n)
    }

    /// Every point within `r` of the segment `a`-`b` (and a few just beyond).
    pub fn near(&self, a: P2, b: P2, r: f64, mut f: impl FnMut(usize, P2)) {
        self.near_probes(a, b, r, &mut f);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        for j in self.span(1, a[1].min(b[1]) - r, a[1].max(b[1]) + r) {
            let y = self.from[1] + (j as f64 + 0.5) * self.cell;
            let (mut x0, mut x1) = (a[0].min(b[0]) - r, a[0].max(b[0]) + r);
            if dy.abs() > 1e-9 {
                // the strip of width 2r along the line, where this row crosses it
                let mid = a[0] + (y - a[1]) * dx / dy;
                let half = r * len / dy.abs() + 1e-9;
                x0 = x0.max(mid - half);
                x1 = x1.min(mid + half);
            }
            for i in self.span(0, x0, x1) {
                f(
                    j * self.nx + i,
                    [self.from[0] + (i as f64 + 0.5) * self.cell, y],
                );
            }
        }
    }

    /// The probes in the box around the segment, grown by `r`.
    fn near_probes(&self, a: P2, b: P2, r: f64, f: &mut impl FnMut(usize, P2)) {
        if self.probes.is_empty() {
            return;
        }
        let (lo, hi) = (
            bin([a[0].min(b[0]) - r, a[1].min(b[1]) - r]),
            bin([a[0].max(b[0]) + r, a[1].max(b[1]) + r]),
        );
        for j in lo.1..=hi.1 {
            for i in lo.0..=hi.0 {
                for k in self.bins.get(&(i, j)).into_iter().flatten() {
                    f(self.regular() + *k as usize, self.probes[*k as usize].at);
                }
            }
        }
    }

    /// Distance of every point to the lines, up to `cap`.
    pub fn distance(&self, closed: &[Vec<P2>], open: &[Vec<P2>], cap: f64) -> Vec<f32> {
        let mut d = vec![cap as f32; self.len()];
        let mut edge = |a: P2, b: P2| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            self.near(a, b, cap, |k, p| {
                let t = if l2 > 0.0 {
                    (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let v = (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy) as f32;
                if v < d[k] {
                    d[k] = v;
                }
            });
        };
        for l in closed {
            for i in 0..l.len() {
                edge(l[i], l[(i + 1) % l.len()]);
            }
        }
        for l in open {
            for w in l.windows(2) {
                edge(w[0], w[1]);
            }
            if let [p] = l[..] {
                edge(p, p);
            }
        }
        d
    }

    /// Which points are inside the outlines (even-odd: a shape in a shape is a hole).
    pub fn inside(&self, closed: &[Vec<P2>]) -> Vec<bool> {
        let mut v = vec![false; self.len()];
        let mut xs: Vec<f64> = vec![];
        for j in 0..self.ny {
            let y = self.from[1] + (j as f64 + 0.5) * self.cell + 1e-7;
            xs.clear();
            for l in closed {
                for i in 0..l.len() {
                    let (a, b) = (l[i], l[(i + 1) % l.len()]);
                    if (a[1] > y) != (b[1] > y) {
                        xs.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
            }
            xs.sort_by(f64::total_cmp);
            for w in xs.chunks_exact(2) {
                for i in self.span(0, w[0], w[1]) {
                    v[j * self.nx + i] = true;
                }
            }
        }
        for (k, p) in self.probes.iter().enumerate() {
            v[self.regular() + k] = holds(closed, p.at);
        }
        v
    }

    /// Distance (mm) from every point to the nearest point of the set (Felzenszwalb and Huttenlocher, exact on the grid).
    pub fn to_set(&self, set: impl Fn(usize) -> bool) -> Vec<f32> {
        const FAR: f64 = 1e12;
        fn line(f: &[f64], out: &mut [f64], v: &mut Vec<usize>, z: &mut Vec<f64>) {
            v.clear();
            z.clear();
            for q in 0..f.len() {
                if f[q] >= FAR {
                    continue;
                }
                loop {
                    let Some(&p) = v.last() else {
                        v.push(q);
                        z.push(f64::NEG_INFINITY);
                        break;
                    };
                    let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64))
                        / (2.0 * (q - p) as f64);
                    if s <= z[z.len() - 1] {
                        v.pop();
                        z.pop();
                    } else {
                        v.push(q);
                        z.push(s);
                        break;
                    }
                }
            }
            let mut k = 0;
            for (q, o) in out.iter_mut().enumerate() {
                if v.is_empty() {
                    *o = FAR;
                    continue;
                }
                while k + 1 < v.len() && z[k + 1] < q as f64 {
                    k += 1;
                }
                let d = q as f64 - v[k] as f64;
                *o = d * d + f[v[k]];
            }
        }
        let mut g: Vec<f64> = (0..self.regular())
            .map(|k| if set(k) { 0.0 } else { FAR })
            .collect();
        let (mut v, mut z) = (vec![], vec![]);
        for row in g.chunks_exact_mut(self.nx) {
            let f = row.to_vec();
            line(&f, row, &mut v, &mut z);
        }
        let mut col = vec![0.0; self.ny];
        for i in 0..self.nx {
            let f: Vec<f64> = (0..self.ny).map(|j| g[j * self.nx + i]).collect();
            line(&f, &mut col, &mut v, &mut z);
            for j in 0..self.ny {
                g[j * self.nx + i] = col[j];
            }
        }
        let mut out: Vec<f32> = g
            .into_iter()
            .map(|d| (d.min(FAR).sqrt() * self.cell) as f32)
            .collect();
        for p in &self.probes {
            let q = [0, 1].map(|k| ((p.at[k] - self.from[k]) / self.cell) as usize);
            out.push(out[q[1].min(self.ny - 1) * self.nx + q[0].min(self.nx - 1)]);
        }
        out
    }
}

fn bin(p: P2) -> (i32, i32) {
    ((p[0] / BIN).floor() as i32, (p[1] / BIN).floor() as i32)
}

/// Even-odd test of one point.
pub fn holds(closed: &[Vec<P2>], p: P2) -> bool {
    let mut c = false;
    for l in closed {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
            {
                c = !c;
            }
        }
    }
    c
}

/// Exact distance of one point to closed outlines.
pub fn gap(closed: &[Vec<P2>], p: P2) -> f64 {
    let mut d = f64::INFINITY;
    for l in closed {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let (x, y) = (b[0] - a[0], b[1] - a[1]);
            let l2 = x * x + y * y;
            let t = if l2 > 0.0 {
                (((p[0] - a[0]) * x + (p[1] - a[1]) * y) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            d = d.min((p[0] - a[0] - t * x).hypot(p[1] - a[1] - t * y));
        }
    }
    d
}

/// The stock while it is cut: the material's top at every point (0 the stock's top, negative down).
#[derive(Clone)]
pub struct Material {
    pub grid: Grid,
    pub top: Vec<f32>,
    pub thick: f64,
    /// Width and height of the stock.
    pub size: [f64; 2],
}

/// What one move does at one point it takes material from.
pub struct Touch {
    pub k: usize,
    pub at: P2,
    /// The material's top before, and the cutter's edge there.
    pub before: f64,
    pub edge: f64,
    /// How far inside the cutter's rim the point is when the axis is nearest.
    pub depth_in: f64,
}

impl Material {
    /// A stock of `w` by `h` with its corner at 0, 0: nothing stands outside it.
    pub fn new(grid: Grid, w: f64, h: f64, thick: f64) -> Material {
        Material {
            top: (0..grid.len())
                .map(|k| {
                    let p = grid.at(k);
                    let on = p[0] > 0.0 && p[0] < w && p[1] > 0.0 && p[1] < h;
                    if on {
                        0.0
                    } else {
                        -thick as f32
                    }
                })
                .collect(),
            grid,
            thick,
            size: [w, h],
        }
    }
    /// Is any material left at a point?
    pub fn stands(&self, k: usize) -> bool {
        self.top[k] as f64 > -self.thick + 1e-6
    }

    /// Runs `see` over everything the cutter takes on a straight move, and takes it away.
    pub fn cut(&mut self, c: &Cutter, a: [f64; 3], b: [f64; 3], mut see: impl FnMut(Touch)) {
        if a[2].min(b[2]) >= 0.0 {
            return;
        }
        let (top, thick) = (&mut self.top, self.thick);
        self.grid.near([a[0], a[1]], [b[0], b[1]], c.r, |k, p| {
            let before = top[k] as f64;
            if before <= -thick {
                return;
            }
            if let Some((edge, d)) = c.sweep(a, b, p) {
                let edge = edge.max(-thick);
                if edge < before - 1e-6 {
                    see(Touch {
                        k,
                        at: p,
                        before,
                        edge,
                        depth_in: c.r - d,
                    });
                    top[k] = edge as f32;
                }
            }
        });
    }
}
