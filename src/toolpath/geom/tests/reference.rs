//! An independent reference for offsets and booleans of curved shapes (native curves CV4a). Exact line segments and
//! circular arcs, cubics sampled densely by their own Bernstein evaluation (never the kernel's lowering), and the measures
//! the kernel evaluation reports: signed wall error, Hausdorff distance, area, rings and holes.
//!
//! Pure `f64` arithmetic on `std` with no other import, so a harness outside the workspace can measure
//! another kernel with exactly this code. A target is given as a signed function `f` (negative inside the exact result, zero on its boundary,
//! about the distance to it nearby) and points sampled on its boundary.

pub type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn norm(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn dist(a: P, b: P) -> f64 {
    norm(sub(a, b))
}

/// One piece of a boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prim {
    Seg(P, P),
    /// Centre, radius, start angle and signed sweep (radians, counter-clockwise positive).
    Arc {
        c: P,
        r: f64,
        a0: f64,
        sweep: f64,
    },
}

impl Prim {
    /// The arc from `a` to `b` of bulge `tan(sweep / 4)`; a line when the bulge is zero.
    pub fn bulge(a: P, b: P, bulge: f64) -> Prim {
        if bulge == 0.0 {
            return Prim::Seg(a, b);
        }
        let sweep = 4.0 * bulge.atan();
        let chord = dist(a, b);
        let u = [(b[0] - a[0]) / chord, (b[1] - a[1]) / chord];
        // the centre lies on the chord's bisector, `h` along its left normal (h = 0 for a half circle)
        let h = if (sweep.abs() - std::f64::consts::PI).abs() < 1e-15 {
            0.0
        } else {
            chord / 2.0 / (sweep / 2.0).tan()
        };
        let c = [
            (a[0] + b[0]) / 2.0 - u[1] * h,
            (a[1] + b[1]) / 2.0 + u[0] * h,
        ];
        let r = dist(a, c);
        Prim::Arc {
            c,
            r,
            a0: (a[1] - c[1]).atan2(a[0] - c[0]),
            sweep,
        }
    }

    /// The point at parameter `t` in [0, 1].
    pub fn at(&self, t: f64) -> P {
        match *self {
            Prim::Seg(a, b) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
            Prim::Arc { c, r, a0, sweep } => {
                let a = a0 + sweep * t;
                [c[0] + r * a.cos(), c[1] + r * a.sin()]
            }
        }
    }

    /// The unit direction of travel at `t`.
    pub fn dir(&self, t: f64) -> P {
        match *self {
            Prim::Seg(a, b) => {
                let l = dist(a, b).max(f64::MIN_POSITIVE);
                [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
            }
            Prim::Arc { a0, sweep, .. } => {
                let a = a0 + sweep * t;
                let s = sweep.signum();
                [-a.sin() * s, a.cos() * s]
            }
        }
    }

    pub fn length(&self) -> f64 {
        match *self {
            Prim::Seg(a, b) => dist(a, b),
            Prim::Arc { r, sweep, .. } => r * sweep.abs(),
        }
    }

    /// Distance from `q`.
    pub fn dist(&self, q: P) -> f64 {
        match *self {
            Prim::Seg(a, b) => {
                let (d, w) = (sub(b, a), sub(q, a));
                let l2 = d[0] * d[0] + d[1] * d[1];
                let t = if l2 > 0.0 {
                    ((w[0] * d[0] + w[1] * d[1]) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                dist(q, [a[0] + d[0] * t, a[1] + d[1] * t])
            }
            Prim::Arc { c, r, a0, sweep } => {
                let tau = std::f64::consts::TAU;
                let ang = (q[1] - c[1]).atan2(q[0] - c[0]) - a0;
                let within = if sweep >= 0.0 {
                    ang.rem_euclid(tau) <= sweep
                } else {
                    -((-ang).rem_euclid(tau)) >= sweep
                };
                if within {
                    (dist(q, c) - r).abs()
                } else {
                    dist(q, self.at(0.0)).min(dist(q, self.at(1.0)))
                }
            }
        }
    }

    /// A box holding the piece (an arc's whole circle, which is enough for an index).
    fn bbox(&self) -> [f64; 4] {
        match *self {
            Prim::Seg(a, b) => [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ],
            Prim::Arc { c, r, .. } => [c[0] - r, c[1] - r, c[0] + r, c[1] + r],
        }
    }

    /// Its term of a ring's signed area: the chord's shoelace term plus an arc's circular segment.
    pub fn area_term(&self) -> f64 {
        let (a, b) = (self.at(0.0), self.at(1.0));
        let chord = 0.5 * (a[0] * b[1] - b[0] * a[1]);
        match *self {
            Prim::Seg(..) => chord,
            Prim::Arc { r, sweep, .. } => {
                let s = sweep.abs();
                chord + sweep.signum() * 0.5 * r * r * (s - s.sin())
            }
        }
    }

    /// Points along it at most `step` mm apart, both ends included.
    pub fn samples(&self, step: f64) -> Vec<P> {
        let n = ((self.length() / step).ceil() as usize).clamp(1, 1 << 16);
        (0..=n).map(|i| self.at(i as f64 / n as f64)).collect()
    }
}

/// A cubic Bézier as `n` line segments between points evaluated in Bernstein form.
pub fn cubic(p0: P, c1: P, c2: P, p3: P, n: usize) -> Vec<Prim> {
    let at = |t: f64| {
        let u = 1.0 - t;
        let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        [
            b0 * p0[0] + b1 * c1[0] + b2 * c2[0] + b3 * p3[0],
            b0 * p0[1] + b1 * c1[1] + b2 * c2[1] + b3 * p3[1],
        ]
    };
    let mut out = Vec::with_capacity(n);
    let mut last = p0;
    for i in 1..=n {
        let p = if i == n { p3 } else { at(i as f64 / n as f64) };
        out.push(Prim::Seg(last, p));
        last = p;
    }
    out
}

/// Signed area of rings (counter-clockwise positive).
pub fn ring_area(ring: &[Prim]) -> f64 {
    ring.iter().map(Prim::area_term).sum()
}

/// A uniform grid over pieces, for distance queries near them.
struct Grid {
    prims: Vec<Prim>,
    x0: f64,
    y0: f64,
    cell: f64,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(prims: Vec<Prim>) -> Grid {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in &prims {
            let q = p.bbox();
            b = [
                b[0].min(q[0]),
                b[1].min(q[1]),
                b[2].max(q[2]),
                b[3].max(q[3]),
            ];
        }
        let margin = 1.0;
        let (x0, y0) = (b[0] - margin, b[1] - margin);
        let (w, h) = (b[2] - b[0] + 2.0 * margin, b[3] - b[1] + 2.0 * margin);
        let cell = (w * h / (prims.len().max(1) as f64))
            .sqrt()
            .clamp(0.05, w.max(h));
        let (nx, ny) = (
            ((w / cell).ceil() as usize).clamp(1, 2048),
            ((h / cell).ceil() as usize).clamp(1, 2048),
        );
        let cell = (w / nx as f64).max(h / ny as f64);
        let mut cells = vec![Vec::new(); nx * ny];
        let ix = |x: f64| (((x - x0) / cell).floor().max(0.0) as usize).min(nx - 1);
        let iy = |y: f64| (((y - y0) / cell).floor().max(0.0) as usize).min(ny - 1);
        for (k, p) in prims.iter().enumerate() {
            let q = p.bbox();
            for j in iy(q[1])..=iy(q[3]) {
                for i in ix(q[0])..=ix(q[2]) {
                    cells[j * nx + i].push(k as u32);
                }
            }
        }
        Grid {
            prims,
            x0,
            y0,
            cell,
            nx,
            ny,
            cells,
        }
    }

    fn dist(&self, q: P) -> f64 {
        // a point outside the grid starts from the nearest cell: what lies `k` cells further is still `k - 1` cells away
        let (fx, fy) = ((q[0] - self.x0) / self.cell, (q[1] - self.y0) / self.cell);
        let ci = (fx.max(0.0) as usize).min(self.nx - 1);
        let cj = (fy.max(0.0) as usize).min(self.ny - 1);
        let mut best = f64::INFINITY;
        for ring in 0..=self.nx.max(self.ny) {
            let (i0, i1) = (ci.saturating_sub(ring), (ci + ring).min(self.nx - 1));
            let (j0, j1) = (cj.saturating_sub(ring), (cj + ring).min(self.ny - 1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let edge = i.abs_diff(ci) == ring || j.abs_diff(cj) == ring;
                    if !edge {
                        continue;
                    }
                    for &k in &self.cells[j * self.nx + i] {
                        best = best.min(self.prims[k as usize].dist(q));
                    }
                }
            }
            // every piece not seen yet lies in a cell at least `ring` cells away
            if best <= ring as f64 * self.cell {
                break;
            }
        }
        best
    }
}

/// A region bounded by closed rings of pieces, with distance and even-odd inside tests.
pub struct Region {
    rings: Vec<Vec<Prim>>,
    grid: Grid,
    /// Edges of the rings sampled finely (arcs every quarter degree), bucketed by height for the inside test.
    bands: Vec<Vec<(P, P)>>,
    by0: f64,
    band: f64,
}

impl Region {
    pub fn new(rings: Vec<Vec<Prim>>) -> Region {
        let grid = Grid::new(rings.iter().flatten().copied().collect());
        let mut edges = Vec::new();
        for ring in &rings {
            // each piece's points without its end, the ring closed back to its first point: an arc's end computed
            // from its angle may miss the next piece's start by a rounding, which would leave a gap for a ray
            let mut pts: Vec<P> = Vec::new();
            for p in ring {
                let n = match *p {
                    Prim::Seg(..) => 1,
                    Prim::Arc { sweep, .. } => {
                        ((sweep.abs() / (0.25f64).to_radians()).ceil() as usize).max(2)
                    }
                };
                pts.extend((0..n).map(|i| p.at(i as f64 / n as f64)));
            }
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            edges.extend(pts.windows(2).map(|w| (w[0], w[1])));
        }
        let (mut y0, mut y1) = (f64::MAX, f64::MIN);
        for e in &edges {
            y0 = y0.min(e.0[1].min(e.1[1]));
            y1 = y1.max(e.0[1].max(e.1[1]));
        }
        let nb = 1024usize;
        let band = ((y1 - y0) / nb as f64).max(1e-9);
        let mut bands = vec![Vec::new(); nb];
        for e in edges {
            let lo = (((e.0[1].min(e.1[1]) - y0) / band) as usize).min(nb - 1);
            let hi = (((e.0[1].max(e.1[1]) - y0) / band) as usize).min(nb - 1);
            for b in &mut bands[lo..=hi] {
                b.push(e);
            }
        }
        Region {
            rings,
            grid,
            bands,
            by0: y0,
            band,
        }
    }

    pub fn rings(&self) -> &[Vec<Prim>] {
        &self.rings
    }

    /// Distance to the boundary.
    pub fn dist(&self, q: P) -> f64 {
        self.grid.dist(q)
    }

    /// Even-odd inside test.
    pub fn inside(&self, q: P) -> bool {
        let f = (q[1] - self.by0) / self.band;
        if f < 0.0 || f >= self.bands.len() as f64 {
            return false;
        }
        let mut c = false;
        for &(a, b) in &self.bands[f as usize] {
            if (a[1] > q[1]) != (b[1] > q[1]) {
                let x = a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                if x > q[0] {
                    c = !c;
                }
            }
        }
        c
    }

    /// Signed distance to the boundary: negative inside.
    pub fn sdist(&self, q: P) -> f64 {
        let d = self.dist(q);
        if self.inside(q) {
            -d
        } else {
            d
        }
    }

    /// Points on the exact boundary of this region offset by `d` (positive outward), at most about `step` mm apart:
    /// each boundary sample moved by `|d|` along either normal, and at each node the arcs of radius `|d|` between the
    /// normals of the pieces that meet there (the round joins, where longer than `step`), each kept only where it lies on
    /// the offset (`|sdist - d|` within 0.000001 mm).
    pub fn offset_samples(&self, d: f64, step: f64) -> Vec<P> {
        let on = |q: P| (self.sdist(q) - d).abs() <= 1e-6;
        let left = |u: P| [-u[1], u[0]];
        let mut out = Vec::new();
        for ring in &self.rings {
            for (k, p) in ring.iter().enumerate() {
                let n = ((p.length() / step).ceil() as usize).clamp(1, 1 << 16);
                // the end is the next piece's start
                for i in 0..n {
                    let t = i as f64 / n as f64;
                    let (q, l) = (p.at(t), left(p.dir(t)));
                    for s in [d, -d] {
                        let c = [q[0] + l[0] * s, q[1] + l[1] * s];
                        if on(c) {
                            out.push(c);
                        }
                    }
                }
                let prev = ring[(k + ring.len() - 1) % ring.len()];
                let (v, l0, l1) = (p.at(0.0), left(prev.dir(1.0)), left(p.dir(0.0)));
                for s in [1.0, -1.0] {
                    let a0 = (s * l0[1]).atan2(s * l0[0]);
                    let turn = ((s * l1[1]).atan2(s * l1[0]) - a0 + std::f64::consts::PI)
                        .rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI;
                    // a join shorter than the step is covered by the samples of the pieces either side
                    if turn.abs() * d.abs() < step {
                        continue;
                    }
                    let m = ((turn.abs() * d.abs() / step).ceil() as usize).clamp(1, 1 << 12);
                    for i in 0..=m {
                        let a = a0 + turn * i as f64 / m as f64;
                        let c = [v[0] + d.abs() * a.cos(), v[1] + d.abs() * a.sin()];
                        if on(c) {
                            out.push(c);
                        }
                    }
                }
            }
        }
        out
    }
}

/// What a result is measured as against a target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Errors {
    /// Largest distance outside the exact result (the wall too far out), mm.
    pub over: f64,
    /// Largest distance inside it (the wall too far in), mm.
    pub under: f64,
    /// Two-sided Hausdorff distance between the boundaries, mm.
    pub hausdorff: f64,
    /// Net area, mm² (outer rings minus holes).
    pub area: f64,
    pub rings: usize,
    /// Rings that are holes (clockwise).
    pub holes: usize,
}

/// Measures rings `out` against a target given by its signed function `f` (negative inside, zero on its boundary) and
/// points `on` sampled along its boundary. The result's rings are sampled at most `step` mm apart (vertices included).
pub fn measure(out: &[Vec<Prim>], f: &dyn Fn(P) -> f64, on: &[P], step: f64) -> Errors {
    let mut e = Errors {
        rings: out.len(),
        ..Errors::default()
    };
    for ring in out {
        let a = ring_area(ring);
        e.area += a;
        if a < 0.0 {
            e.holes += 1;
        }
        for p in ring {
            for q in p.samples(step) {
                let v = f(q);
                e.over = e.over.max(v);
                e.under = e.under.max(-v);
            }
        }
    }
    let back = if out.is_empty() {
        f64::INFINITY
    } else {
        let g = Grid::new(out.iter().flatten().copied().collect());
        on.iter().map(|&q| g.dist(q)).fold(0.0, f64::max)
    };
    e.hausdorff = e.over.max(e.under).max(back);
    e
}
