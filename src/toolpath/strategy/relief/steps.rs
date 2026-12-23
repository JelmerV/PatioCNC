//! Steps down before a line of the relief's finishing or detail tool, where more stock stands in its way than it may take at once.
//!
//! The roughing leaves such stock where its cutter does not go: beside its outermost lines, in channels narrower than the cutter, and
//! everywhere when it is switched off. The stock is followed on a grid of its own: the roughing first, then every line as
//! it is cut. Next to a line already cut the stock is a thin sliver at the side of the tool, which finishing is for; what counts is what
//! stands in front of the middle of the tool.
use crate::relief::Field;

/// The part of the tool's radius that counts as its middle.
const MIDDLE: f64 = 0.6;

/// The cells are at most this part of the smallest tool's radius, as far as `MAX_CELLS` allows.
const CELL: f64 = 1.0 / 8.0;
const MAX_CELLS: f64 = 1.2e7;

/// The height of the stock (mm, 0 = its top) over a [`Field`] and some way round it, while the relief is cut.
pub(super) struct Stock {
    ox: f64,
    oy: f64,
    g: f64,
    nx: usize,
    ny: usize,
    top: Vec<f32>,
}

/// A tool on the stock: its radius, and how high its edge is above its tip at a distance from its axis.
pub(super) struct Bit<'a> {
    pub(super) r: f64,
    pub(super) rise: &'a dyn Fn(f64) -> f64,
}

impl Stock {
    /// `reach`: how far (mm) a tool may cut past the edge of the field; `r`: the radius of the smallest tool that follows it.
    pub(super) fn new(f: &Field, reach: f64, r: f64) -> Self {
        let [w, h] = [f.nx, f.ny].map(|n| n as f64 * f.g + 2.0 * reach);
        let g = f.g.min((r * CELL).max((w * h / MAX_CELLS).sqrt()));
        let [nx, ny] = [w, h].map(|side| (side / g).ceil() as usize + 1);
        Stock {
            ox: f.ox - reach,
            oy: f.oy - reach,
            g,
            nx,
            ny,
            top: vec![0.0; nx * ny],
        }
    }

    /// The cells (first, last) along one axis within `r` of the span `a`..`b`.
    fn cells(&self, a: f64, b: f64, r: f64, o: f64, n: usize) -> std::ops::Range<usize> {
        let lo = ((a.min(b) - r - o) / self.g).ceil().max(0.0) as usize;
        let hi = ((a.max(b) + r - o) / self.g).floor() + 1.0;
        lo..(hi.max(0.0) as usize).min(n)
    }

    /// Cuts from `a` to `b` in a straight line.
    pub(super) fn cut(&mut self, a: [f64; 3], b: [f64; 3], bit: &Bit) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let is = self.cells(a[0], b[0], bit.r, self.ox, self.nx);
        for j in self.cells(a[1], b[1], bit.r, self.oy, self.ny) {
            let y = self.oy + j as f64 * self.g;
            for i in is.clone() {
                let x = self.ox + i as f64 * self.g;
                let t = if l2 > 0.0 {
                    (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let under = |t: f64| {
                    let d = (x - a[0] - t * dx).hypot(y - a[1] - t * dy);
                    if d > bit.r {
                        f64::INFINITY
                    } else {
                        a[2] + t * (b[2] - a[2]) + (bit.rise)(d)
                    }
                };
                // on a slope the edge may be lower from the lower end than from the nearest point
                let z = under(t).min(under(0.0)).min(under(1.0)) as f32;
                let cell = &mut self.top[j * self.nx + i];
                *cell = cell.min(z);
            }
        }
    }

    /// The highest the tip can be at `p` with no more than `most` mm of stock in front of the middle of the tool, or `p`'s own height
    /// when that is not more anyway.
    fn first_level(&self, p: [f64; 3], most: f64, bit: &Bit) -> f64 {
        let r = bit.r * MIDDLE;
        let mut z = p[2];
        let is = self.cells(p[0], p[0], r, self.ox, self.nx);
        for j in self.cells(p[1], p[1], r, self.oy, self.ny) {
            let y = self.oy + j as f64 * self.g;
            for i in is.clone() {
                let d = (self.ox + i as f64 * self.g - p[0]).hypot(y - p[1]);
                if d <= r {
                    z = z.max(f64::from(self.top[j * self.nx + i]) - most - (bit.rise)(d));
                }
            }
        }
        z
    }

    /// How low every point of a line can go when no more than `most` is taken at the points that need it (`needs`: more is in their way):
    /// each point is raised to the highest of those within the radius of the tool along the line, so that the way down to a lower part is
    /// where nothing is in the way any more.
    fn held(&self, pts: &[[f64; 3]], needs: &[bool], most: f64, bit: &Bit) -> Vec<f64> {
        let own: Vec<f64> = pts
            .iter()
            .zip(needs)
            .map(|(p, n)| {
                if *n {
                    self.first_level(*p, most, bit)
                } else {
                    p[2]
                }
            })
            .collect();
        (0..pts.len())
            .map(|i| {
                let near = |k: &usize| {
                    (pts[*k][0] - pts[i][0]).hypot(pts[*k][1] - pts[i][1]) <= bit.r + 1e-9
                };
                let back = (0..i).rev().take_while(near);
                let on = (i..pts.len()).take_while(near);
                back.chain(on)
                    .filter(|k| needs[*k])
                    .map(|k| own[k])
                    .fold(pts[i][2], f64::max)
            })
            .collect()
    }

    /// The cuts to make before `line`, each no deeper than `pass`, so that the line itself meets no more than `most`; the stock is cut
    /// by them and by the line.
    pub(super) fn steps(
        &mut self,
        line: &[[f64; 3]],
        bit: &Bit,
        pass: f64,
        most: f64,
    ) -> Vec<Vec<[f64; 3]>> {
        let mut out = Vec::new();
        let pts = self.sampled(line, bit.r / 4.0);
        // a tool without a pass depth of its own: its radius
        let pass = if pass > 0.0 { pass } else { bit.r };
        let most = most.max(pass);
        // the cuts stay this far above what they could take, so that leaving out points never brings them under the line
        let ease = (pass * 0.2).min(0.04);
        let mut needs = vec![true; pts.len()];
        // every round takes at least the pass depth off what is in the way
        for _ in 0..super::super::MAX_PASSES {
            // cutting only takes stock away: a point that has nothing in its way keeps nothing in it
            for (need, p) in needs.iter_mut().zip(&pts) {
                *need = *need && self.first_level(*p, most, bit) > p[2] + 1e-3;
            }
            if !needs.contains(&true) {
                break;
            }
            let short: Vec<bool> = self
                .held(&pts, &needs, most, bit)
                .iter()
                .zip(&pts)
                .map(|(z, p)| *z > p[2] + 1e-3)
                .collect();
            let down = self.held(&pts, &needs, pass, bit);
            // the runs to cut once more
            let mut k = 0;
            let round = out.len();
            while k < pts.len() {
                if !short[k] {
                    k += 1;
                    continue;
                }
                let start = k;
                while k < pts.len() && short[k] {
                    k += 1;
                }
                let run: Vec<[f64; 3]> = (start..k)
                    .map(|i| [pts[i][0], pts[i][1], down[i] + ease])
                    .collect();
                out.push(lean(run, ease));
            }
            for run in &out[round..] {
                for s in run.windows(2) {
                    self.cut(s[0], s[1], bit);
                }
                if let [p] = run[..] {
                    self.cut(p, p, bit);
                }
            }
        }
        for s in line.windows(2) {
            self.cut(s[0], s[1], bit);
        }
        out
    }

    /// The line with points at most `apart` (or a cell) from each other.
    fn sampled(&self, line: &[[f64; 3]], apart: f64) -> Vec<[f64; 3]> {
        let mut out: Vec<[f64; 3]> = line.first().copied().into_iter().collect();
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / apart.max(self.g))
                .ceil()
                .max(1.0) as usize;
            out.extend((1..=n).map(|k| {
                let t = k as f64 / n as f64;
                [0, 1, 2].map(|c| a[c] + t * (b[c] - a[c]))
            }));
        }
        out
    }
}

/// The points of a run along one line without those that lie straight between their neighbours (within `tol` mm of height).
fn lean(run: Vec<[f64; 3]>, tol: f64) -> Vec<[f64; 3]> {
    if run.len() < 3 {
        return run;
    }
    let o = run[0];
    let prof: Vec<(f64, f32)> = run
        .iter()
        .map(|p| ((p[0] - o[0]).hypot(p[1] - o[1]), p[2] as f32))
        .collect();
    crate::relief::simplify(&prof, tol as f32)
        .into_iter()
        .map(|k| run[k])
        .collect()
}
