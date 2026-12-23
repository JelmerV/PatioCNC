//! The sheet as a grid of cells, for the outline nester: what is taken, one part's footprint, and the first free spot for it.
//! Both the sheet and a footprint count every cell they touch, so two that share no cell do not overlap.
use super::Poly;

/// A length in cells this much past a grid line counts as on it.
const ON_LINE: f64 = 1e-6;

/// Cells of the sheet that are taken, 64 to a word.
#[derive(Clone)]
pub(super) struct Grid {
    pub w: usize,
    pub h: usize,
    wpr: usize,
    rows: Vec<u64>,
}

impl Grid {
    pub fn new(w: usize, h: usize) -> Grid {
        let wpr = w.div_ceil(64).max(1);
        Grid {
            w,
            h,
            wpr,
            rows: vec![0; wpr * h],
        }
    }

    /// Marks the cells `from..to` of row `y`, cut off at the edges of the grid.
    fn set_run(&mut self, y: i64, from: i64, to: i64) {
        let (from, to) = (from.max(0), to.min(self.w as i64));
        if y < 0 || y >= self.h as i64 || from >= to {
            return;
        }
        let row = &mut self.rows[y as usize * self.wpr..(y as usize + 1) * self.wpr];
        each_word(from as usize, to as usize, |k, bits| row[k] |= bits);
    }

    /// Marks every cell that any of `polys` (in cells) touches or encloses.
    pub fn fill(&mut self, polys: &[Poly]) {
        for p in polys {
            self.fill_inside(p);
            for i in 0..p.len() {
                self.edge(p[i], p[(i + 1) % p.len()]);
            }
        }
    }

    /// Marks the cells whose middle is inside `p`.
    fn fill_inside(&mut self, p: &Poly) {
        let row_of = |y: f64| (y - 0.5).ceil().clamp(0.0, self.h as f64) as usize;
        let (mut first, mut end) = (self.h, 0);
        for q in p {
            first = first.min(row_of(q[1]));
            end = end.max(row_of(q[1]));
        }
        if first >= end {
            return;
        }
        // where the outline crosses the middle of each row
        let mut xs: Vec<(usize, f64)> = Vec::with_capacity((end - first) * 2);
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (lo, hi) = if a[1] < b[1] { (a, b) } else { (b, a) };
            let rows = row_of(lo[1])..row_of(hi[1]);
            if rows.is_empty() {
                continue;
            }
            let slope = (hi[0] - lo[0]) / (hi[1] - lo[1]);
            xs.extend(rows.map(|y| (y, lo[0] + (y as f64 + 0.5 - lo[1]) * slope)));
        }
        xs.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        for pair in xs.chunks_exact(2) {
            self.set_run(
                pair[0].0 as i64,
                (pair[0].1 - 0.5).ceil() as i64,
                (pair[1].1 - 0.5).floor() as i64 + 1,
            );
        }
    }

    /// Marks every cell the segment from `a` to `b` passes through: row by row, the cells between where it enters and leaves.
    fn edge(&mut self, a: [f64; 2], b: [f64; 2]) {
        let (lo, hi) = if a[1] <= b[1] { (a, b) } else { (b, a) };
        let first = (lo[1] + ON_LINE).floor().max(0.0);
        let last = ((hi[1] - ON_LINE).ceil() - 1.0).min(self.h as f64 - 1.0);
        let slope = if hi[1] - lo[1] > ON_LINE {
            (hi[0] - lo[0]) / (hi[1] - lo[1])
        } else {
            0.0
        };
        let mut y = first;
        while y <= last {
            let (x0, x1) = if slope == 0.0 {
                (lo[0], hi[0])
            } else {
                (
                    lo[0] + (y.max(lo[1]) - lo[1]) * slope,
                    lo[0] + ((y + 1.0).min(hi[1]) - lo[1]) * slope,
                )
            };
            let (x0, x1) = (x0.min(x1), x0.max(x1));
            self.set_run(
                y as i64,
                (x0 + ON_LINE).floor() as i64,
                (x1 - ON_LINE).ceil() as i64,
            );
            y += 1.0;
        }
    }

    /// Takes every cell that `other`, a grid of the same size, has.
    pub fn join(&mut self, other: &Grid) {
        for (a, b) in self.rows.iter_mut().zip(&other.rows) {
            *a |= b;
        }
    }

    /// Frees the cells that lie wholly inside `polys` (in cells).
    pub fn free_inside(&mut self, polys: &[Poly]) {
        let (mut inside, mut touched) = (Grid::new(self.w, self.h), Grid::new(self.w, self.h));
        for p in polys {
            inside.fill_inside(p);
            for i in 0..p.len() {
                touched.edge(p[i], p[(i + 1) % p.len()]);
            }
        }
        for ((a, i), t) in self.rows.iter_mut().zip(&inside.rows).zip(&touched.rows) {
            *a &= !(i & !t);
        }
    }

    /// The last taken cell of `from..to` in row `y`.
    fn last_taken(&self, y: usize, from: usize, to: usize) -> Option<usize> {
        let to = to.min(self.w);
        if from >= to {
            return None;
        }
        let row = &self.rows[y * self.wpr..(y + 1) * self.wpr];
        let (k0, k1) = (from / 64, (to - 1) / 64);
        for k in (k0..=k1).rev() {
            let mut bits = row[k];
            if k == k1 {
                bits &= u64::MAX >> (63 - (to - 1) % 64);
            }
            if k == k0 {
                bits &= u64::MAX << (from % 64);
            }
            if bits != 0 {
                return Some(k * 64 + 63 - bits.leading_zeros() as usize);
            }
        }
        None
    }

    /// The runs of taken cells: `(row, from, to)`.
    fn runs(&self) -> Vec<(usize, usize, usize)> {
        let mut out = vec![];
        for y in 0..self.h {
            let mut start = None;
            for x in 0..=self.w {
                let taken = x < self.w && self.rows[y * self.wpr + x / 64] >> (x % 64) & 1 == 1;
                match (taken, start) {
                    (true, None) => start = Some(x),
                    (false, Some(s)) => {
                        out.push((y, s, x));
                        start = None;
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// Calls `f` with each word that cells `from..to` reach and their bits in it.
fn each_word(from: usize, to: usize, mut f: impl FnMut(usize, u64)) {
    let (k0, k1) = (from / 64, (to - 1) / 64);
    for k in k0..=k1 {
        let mut bits = u64::MAX;
        if k == k0 {
            bits &= u64::MAX << (from % 64);
        }
        if k == k1 {
            bits &= u64::MAX >> (63 - (to - 1) % 64);
        }
        f(k, bits);
    }
}

/// The cells of one part in one turn, with the lower left corner of its box at the origin.
pub(super) struct Footprint {
    runs: Vec<(usize, usize, usize)>,
    pub h: usize,
}

impl Footprint {
    /// `polys` in cells; `w` by `h` is their box.
    pub fn new(polys: &[Poly], w: f64, h: f64) -> Footprint {
        let cells = |v: f64| (v - ON_LINE).ceil().max(1.0) as usize;
        let mut g = Grid::new(cells(w), cells(h));
        g.fill(polys);
        Footprint {
            runs: g.runs(),
            h: g.h,
        }
    }

    /// The first free spot at or after `from` (`[column, row]`), row by row from the bottom, with the column at most `max_x` and
    /// the row at most `max_y`. `work` counts the runs looked at.
    pub fn first_free(
        &self,
        taken: &Grid,
        from: [usize; 2],
        max_x: usize,
        max_y: usize,
        work: &mut u64,
    ) -> Option<[usize; 2]> {
        let [mut x, mut y] = from;
        // the run that was in the way last is the likeliest to be in the way again
        let mut last = 0;
        while y <= max_y {
            'spot: while x <= max_x {
                for k in 0..=self.runs.len() {
                    let k = match k {
                        0 => last,
                        k => k - 1,
                    };
                    *work += 1;
                    let Some(&(dy, a, b)) = self.runs.get(k) else {
                        continue;
                    };
                    if y + dy >= taken.h {
                        continue;
                    }
                    if let Some(hit) = taken.last_taken(y + dy, x + a, x + b) {
                        last = k;
                        x = hit + 1 - a;
                        continue 'spot;
                    }
                }
                return Some([x, y]);
            }
            x = 0;
            y += 1;
        }
        None
    }
}
