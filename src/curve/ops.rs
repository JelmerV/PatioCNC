//! Contour operations: split, reverse, affine transforms (with bounded arc conversion under
//! non-similarity maps), bounds with extrema, length within a stated error, and signed area.
use super::*;
use std::collections::BinaryHeap;
use std::f64::consts::FRAC_PI_2;

/// Largest number of cubic pieces one arc may become in a conversion; more is refused.
const MAX_ARC_PIECES: usize = 64;
/// Most cubic pieces [`Contour::length`] keeps at once; more is refused.
pub const MAX_LEN_PIECES: usize = 1 << 20;

/// Where each old node index went after an edit that changes the node list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remap {
    /// `nodes[old] = new`.
    pub nodes: Vec<usize>,
}

impl Remap {
    pub fn node(&self, old: usize) -> Option<usize> {
        self.nodes.get(old).copied()
    }
}

/// An affine map in millimetres: `x' = a x + c y + e`, `y' = b x + d y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn apply(&self, p: Pt) -> Pt {
        [
            self.a * p[0] + self.c * p[1] + self.e,
            self.b * p[0] + self.d * p[1] + self.f,
        ]
    }

    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    /// Largest stretch factor (largest singular value of the linear part).
    pub fn max_scale(&self) -> f64 {
        let p = self.a * self.a + self.b * self.b;
        let q = self.c * self.c + self.d * self.d;
        let r = self.a * self.c + self.b * self.d;
        let half = (p + q) / 2.0;
        let disc = (((p - q) / 2.0).powi(2) + r * r).sqrt();
        (half + disc).sqrt()
    }

    /// True when circles map to circles: equal column lengths, orthogonal columns (rotation,
    /// uniform scale, reflection, translation).
    pub fn is_similarity(&self) -> bool {
        let p = self.a * self.a + self.b * self.b;
        let q = self.c * self.c + self.d * self.d;
        let r = self.a * self.c + self.b * self.d;
        let eps = 1e-12 * p.max(q);
        p > 0.0 && (p - q).abs() <= eps && r.abs() <= eps
    }
}

/// The result of a transform: the new contour, how many arcs were converted to cubics, and the
/// largest distance (mm, transformed frame) of any converted piece from the exact image.
#[derive(Clone, Debug, PartialEq)]
pub struct Transformed {
    pub contour: Contour,
    pub converted_arcs: usize,
    pub max_err_mm: f64,
}

impl Contour {
    /// Reverse direction. Arcs keep their circle with negated bulge, cubics swap handles.
    pub fn reversed(&self) -> (Contour, Remap) {
        let n = self.segs.len();
        let mut segs = Vec::with_capacity(n);
        for i in (0..n).rev() {
            let to = self.seg_from(i);
            segs.push(match self.segs[i] {
                Seg::Line { .. } => Seg::Line { to },
                Seg::Arc { bulge, .. } => Seg::Arc { to, bulge: -bulge },
                Seg::Cubic { c1, c2, .. } => Seg::Cubic { c1: c2, c2: c1, to },
            });
        }
        let nodes: Vec<usize> = if self.closed {
            (0..n).map(|k| (n - k) % n).collect()
        } else {
            (0..=n).map(|k| n - k).collect()
        };
        let mut out = Contour::of(self.end(), segs, self.closed);
        self.carry(&mut out, nodes.iter().copied().enumerate());
        out.numbers = out.numbers.turned();
        (out, Remap { nodes })
    }

    /// Split segment `i` at parameter `t` (0 < t < 1) into two of the same kind. The new node is
    /// `i + 1`; later nodes move up by one. The geometry is unchanged (de Casteljau for cubics,
    /// the same circle for arcs). The handles beside a split get shorter, so a symmetric node there
    /// is a smooth one afterwards. A bit of an arc too flat to be one ([`MIN_BULGE`]) is a line: they are far less than a
    /// nanometre apart.
    pub fn split(&self, i: usize, t: f64) -> Result<(Contour, Remap), CurveError> {
        self.validate()?;
        let seg = *self.segs.get(i).ok_or(CurveError::NoSuchSeg)?;
        if !(t > 0.0 && t < 1.0) {
            return Err(CurveError::BadParam);
        }
        let (s0, s1) = split_seg(self.seg_from(i), &seg, t);
        let [s0, s1] = [s0, s1].map(|s| match s {
            Seg::Arc { to, bulge } if bulge.abs() <= MIN_BULGE => Seg::Line { to },
            s => s,
        });
        let mut segs = self.segs.clone();
        segs[i] = s0;
        segs.insert(i + 1, s1);
        let nodes: Vec<usize> = (0..self.node_count())
            .map(|k| if k <= i { k } else { k + 1 })
            .collect();
        let mut out = Contour::of(self.start, segs, self.closed);
        self.carry(&mut out, nodes.iter().copied().enumerate());
        // A split too near an end leaves a degenerate piece: refused, not returned invalid.
        out.validate()?;
        Ok((out, Remap { nodes }))
    }

    /// Apply `m`. Lines and cubics map exactly (every control point). Arcs stay arcs under a
    /// similarity (a reflection negates the bulge); otherwise each becomes cubics within `tol_mm`
    /// in the transformed frame, reported in [`Transformed`]. Node indices are unchanged unless
    /// arcs were converted (each conversion adds nodes; `Remap` says where the old ones went).
    pub fn transformed(&self, m: &Affine, tol_mm: f64) -> Result<(Transformed, Remap), CurveError> {
        self.validate()?;
        self.transformed_unchecked(m, tol_mm)
    }

    /// Like [`Contour::transformed`], without validating `self` in mm first: for a contour still in
    /// drawing units (`dxf::native`), where range checks only apply after mapping into mm.
    pub(crate) fn transformed_unchecked(
        &self,
        m: &Affine,
        tol_mm: f64,
    ) -> Result<(Transformed, Remap), CurveError> {
        if !(tol_mm.is_finite() && tol_mm > 0.0) {
            return Err(CurveError::BadTolerance);
        }
        let det = m.det();
        let scale = m.max_scale();
        if !det.is_finite()
            || !scale.is_finite()
            || !m.e.is_finite()
            || !m.f.is_finite()
            || det.abs() <= 1e-12 * scale * scale
        {
            return Err(CurveError::SingularMap);
        }
        let similar = m.is_similarity();
        let flip = det < 0.0;
        let stretch = scale;
        let mut segs = Vec::with_capacity(self.segs.len());
        let mut nodes = vec![0usize];
        let (mut converted, mut max_err) = (0usize, 0.0f64);
        for (i, s) in self.segs.iter().enumerate() {
            match *s {
                Seg::Line { to } => segs.push(Seg::Line { to: m.apply(to) }),
                Seg::Cubic { c1, c2, to } => segs.push(Seg::Cubic {
                    c1: m.apply(c1),
                    c2: m.apply(c2),
                    to: m.apply(to),
                }),
                Seg::Arc { to, bulge } if similar => segs.push(Seg::Arc {
                    to: m.apply(to),
                    bulge: if flip { -bulge } else { bulge },
                }),
                Seg::Arc { to, bulge } => {
                    // Budget in the source frame so the stretched error stays within tol_mm.
                    let (pieces, err) =
                        arc_to_cubics(self.seg_from(i), to, bulge, tol_mm / stretch)?;
                    converted += 1;
                    max_err = max_err.max(err * stretch);
                    for p in pieces {
                        if let Seg::Cubic { c1, c2, to } = p {
                            segs.push(Seg::Cubic {
                                c1: m.apply(c1),
                                c2: m.apply(c2),
                                to: m.apply(to),
                            });
                        }
                    }
                }
            }
            nodes.push(segs.len());
        }
        let mut contour = Contour::of(m.apply(self.start), segs, self.closed);
        if contour.closed {
            // Keep closure bitwise: the image of the same point is the same point, but guard it.
            let start = contour.start;
            if let Some(last) = contour.segs.last_mut() {
                last.set_to(start);
            }
            nodes.pop();
        }
        // any affine map keeps handles collinear and their lengths' ratio, so smooth and symmetric
        // nodes stay so; where rounding or a strong stretch says otherwise, the geometry decides
        self.carry(&mut contour, nodes.iter().copied().enumerate());
        // A large scale can leave the range; refused rather than returned invalid.
        contour.validate()?;
        Ok((
            Transformed {
                contour,
                converted_arcs: converted,
                max_err_mm: max_err,
            },
            Remap { nodes },
        ))
    }

    /// Axis-aligned bounds `[min_x, min_y, max_x, max_y]` of the whole curve (arc and cubic
    /// extrema included, not only end and control points).
    pub fn bounds(&self) -> [f64; 4] {
        let mut b = [self.start[0], self.start[1], self.start[0], self.start[1]];
        let mut add = |p: Pt| {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        };
        for (i, s) in self.segs.iter().enumerate() {
            let from = self.seg_from(i);
            add(s.to());
            match *s {
                Seg::Line { .. } => {}
                Seg::Arc { to, bulge } => {
                    let g = arc_geom(from, to, bulge);
                    for t in arc_axis_params(&g) {
                        add(seg_eval(from, s, t));
                    }
                }
                Seg::Cubic { c1, c2, to } => {
                    for axis in 0..2 {
                        let d0 = c1[axis] - from[axis];
                        let d1 = c2[axis] - c1[axis];
                        let d2 = to[axis] - c2[axis];
                        for t in quad_roots(d0 - 2.0 * d1 + d2, 2.0 * (d1 - d0), d0) {
                            if t > 0.0 && t < 1.0 {
                                add(seg_eval(from, s, t));
                            }
                        }
                    }
                }
            }
        }
        b
    }

    /// Length within `tol_mm` (exact for lines and arcs); validates first. Each cubic piece's length lies between
    /// its chord and its control polygon; the piece with the widest bracket is halved until the
    /// summed half-brackets are within `tol_mm`. At most [`MAX_LEN_PIECES`] pieces in total are
    /// kept, else [`CurveError::TooMuchWork`]: the work is bounded whatever the tolerance or the
    /// number of cubics.
    pub fn length(&self, tol_mm: f64) -> Result<f64, CurveError> {
        if !(tol_mm.is_finite() && tol_mm > 0.0) {
            return Err(CurveError::BadTolerance);
        }
        self.validate()?;
        let mut exact = 0.0;
        let mut heap = BinaryHeap::new();
        let mut slack = 0.0;
        for (i, s) in self.segs.iter().enumerate() {
            let from = self.seg_from(i);
            match *s {
                Seg::Line { to } => exact += dist(from, to),
                Seg::Arc { to, bulge } => {
                    let g = arc_geom(from, to, bulge);
                    exact += g.radius * g.sweep.abs();
                }
                Seg::Cubic { c1, c2, to } => {
                    let piece = LenPiece::new([from, c1, c2, to]);
                    slack += piece.gap;
                    heap.push(piece);
                }
            }
            if heap.len() > MAX_LEN_PIECES {
                return Err(CurveError::TooMuchWork);
            }
        }
        while slack / 2.0 > tol_mm {
            let Some(top) = heap.pop() else { break };
            if heap.len() + 2 > MAX_LEN_PIECES {
                return Err(CurveError::TooMuchWork);
            }
            let (a, b) = top.halves();
            slack += a.gap + b.gap - top.gap;
            heap.push(a);
            heap.push(b);
        }
        let total = exact + heap.iter().map(|p| p.mid).sum::<f64>();
        // Unvalidated non-finite input: refused, never Ok(NaN).
        if total.is_finite() {
            Ok(total)
        } else {
            Err(CurveError::NotFinite { seg: None })
        }
    }

    /// Signed area enclosed (counter-clockwise positive), exact up to rounding: lines and the
    /// chords by the shoelace term, arcs add their circular segment, cubics by Gauss-Legendre
    /// quadrature that is exact for their degree-5 integrand. Open contours are closed by the
    /// straight line from end to start.
    pub fn signed_area(&self) -> f64 {
        // Relative to `start`, so far coordinates cost no precision; open contours then close
        // through the origin of that frame for free.
        let o = self.start;
        let mut a = 0.0;
        for (i, s) in self.segs.iter().enumerate() {
            let from = sub(self.seg_from(i), o);
            let s = &shift(s, o);
            a += match *s {
                Seg::Line { to } => cross(from, to) / 2.0,
                Seg::Arc { to, bulge } => {
                    let g = arc_geom(from, to, bulge);
                    cross(from, to) / 2.0 + g.radius * g.radius / 2.0 * (g.sweep - g.sweep.sin())
                }
                Seg::Cubic { .. } => {
                    // 3-point Gauss-Legendre on [0, 1].
                    const X: [f64; 3] = [0.112_701_665_379_258_3, 0.5, 0.887_298_334_620_741_7];
                    const W: [f64; 3] = [5.0 / 18.0, 8.0 / 18.0, 5.0 / 18.0];
                    (0..3)
                        .map(|k| {
                            let p = seg_eval(from, s, X[k]);
                            let d = seg_deriv(from, s, X[k]);
                            W[k] * cross(p, d)
                        })
                        .sum::<f64>()
                        / 2.0
                }
            };
        }
        a
    }
}

/// `s` with its points moved by `-o`.
fn shift(s: &Seg, o: Pt) -> Seg {
    match *s {
        Seg::Line { to } => Seg::Line { to: sub(to, o) },
        Seg::Arc { to, bulge } => Seg::Arc {
            to: sub(to, o),
            bulge,
        },
        Seg::Cubic { c1, c2, to } => Seg::Cubic {
            c1: sub(c1, o),
            c2: sub(c2, o),
            to: sub(to, o),
        },
    }
}

/// Split one segment at `t`.
pub(crate) fn split_seg(from: Pt, s: &Seg, t: f64) -> (Seg, Seg) {
    match *s {
        Seg::Line { to } => (
            Seg::Line {
                to: lerp(from, to, t),
            },
            Seg::Line { to },
        ),
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            let p = seg_eval(from, s, t);
            (
                Seg::Arc {
                    to: p,
                    bulge: (g.sweep * t / 4.0).tan(),
                },
                Seg::Arc {
                    to,
                    bulge: (g.sweep * (1.0 - t) / 4.0).tan(),
                },
            )
        }
        Seg::Cubic { c1, c2, to } => {
            let p01 = lerp(from, c1, t);
            let p12 = lerp(c1, c2, t);
            let p23 = lerp(c2, to, t);
            let a = lerp(p01, p12, t);
            let b = lerp(p12, p23, t);
            let m = lerp(a, b, t);
            (
                Seg::Cubic {
                    c1: p01,
                    c2: a,
                    to: m,
                },
                Seg::Cubic { c1: b, c2: p23, to },
            )
        }
    }
}

/// Conservative upper bound on the distance from a unit-radius arc of sweep `phi` to its standard cubic (handles
/// `4/3 tan(phi/4)`), relative to the radius. This is twice the known exact maximum, kept as a safe margin (about 12 %
/// more pieces). The pieces made here are at most a quarter turn; the bound stays valid a little past π/2, where the SVG
/// import's arc snap can read a rounded quarter turn (#245 review).
pub(crate) fn arc_cubic_rel_err(phi: f64) -> f64 {
    let q = phi.abs() / 4.0;
    4.0 / 27.0 * q.sin().powi(6) / q.cos().powi(2)
}

/// Approximate the arc `from`→`to` (bulge `b`) by cubics so every piece stays within `tol_mm`
/// of the circle. Returns the pieces (ending exactly on `to`) and the bound actually achieved.
pub fn arc_to_cubics(from: Pt, to: Pt, b: f64, tol_mm: f64) -> Result<(Vec<Seg>, f64), CurveError> {
    if !(tol_mm.is_finite() && tol_mm > 0.0) {
        return Err(CurveError::BadTolerance);
    }
    Contour::new(from).arc(to, b).validate()?;
    let g = arc_geom(from, to, b);
    let mut n = ((g.sweep.abs() / FRAC_PI_2).ceil() as usize).max(1);
    while g.radius * arc_cubic_rel_err(g.sweep / n as f64) > tol_mm {
        n += 1;
        if n > MAX_ARC_PIECES {
            return Err(CurveError::TooMuchWork);
        }
    }
    let phi = g.sweep / n as f64;
    let k = 4.0 / 3.0 * (phi / 4.0).tan();
    let mut out = Vec::with_capacity(n);
    for j in 0..n {
        let a0 = g.a0 + phi * j as f64;
        let a1 = a0 + phi;
        let p0 = [
            g.center[0] + g.radius * a0.cos(),
            g.center[1] + g.radius * a0.sin(),
        ];
        let p1 = if j + 1 == n {
            to
        } else {
            [
                g.center[0] + g.radius * a1.cos(),
                g.center[1] + g.radius * a1.sin(),
            ]
        };
        let c1 = [
            p0[0] - k * g.radius * a0.sin(),
            p0[1] + k * g.radius * a0.cos(),
        ];
        let c2 = [
            p1[0] + k * g.radius * a1.sin(),
            p1[1] - k * g.radius * a1.cos(),
        ];
        out.push(Seg::Cubic { c1, c2, to: p1 });
    }
    Ok((out, g.radius * arc_cubic_rel_err(phi)))
}

/// Parameters in (0, 1) where an arc crosses an axis direction (its x or y extrema).
fn arc_axis_params(g: &ArcGeom) -> Vec<f64> {
    // An unvalidated arc (zero or non-finite bulge) has no finite angles: no extrema, and no
    // loop over an unbounded range.
    if !(g.a0.is_finite() && g.sweep.is_finite()) || g.sweep == 0.0 {
        return Vec::new();
    }
    let (lo, hi) = if g.sweep > 0.0 {
        (g.a0, g.a0 + g.sweep)
    } else {
        (g.a0 + g.sweep, g.a0)
    };
    let first = (lo / FRAC_PI_2).floor() as i64;
    // |a0| <= π and |sweep| < 2π, so at most five multiples of π/2 lie in (lo, hi]; a fixed
    // count bounds the work whatever the input.
    (first..first + 6)
        .map(|k| k as f64 * FRAC_PI_2)
        .filter(|&a| a > lo && a <= hi)
        .map(|a| (a - g.a0) / g.sweep)
        .collect()
}

/// Real roots of `a t² + b t + c`, robust when `a` is tiny (linear) or zero.
fn quad_roots(a: f64, b: f64, c: f64) -> Vec<f64> {
    let scale = a.abs().max(b.abs()).max(c.abs());
    if scale == 0.0 {
        return Vec::new();
    }
    if a.abs() <= 1e-12 * scale {
        return if b.abs() > 1e-12 * scale {
            vec![-c / b]
        } else {
            Vec::new()
        };
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return Vec::new();
    }
    let s = disc.sqrt();
    // Numerically stable pair.
    let q = -0.5 * (b + b.signum() * s);
    let mut r = vec![q / a];
    if q != 0.0 {
        r.push(c / q);
    }
    r
}

/// One cubic piece in [`Contour::length`]: its length lies in `[chord, polygon]`.
struct LenPiece {
    p: [Pt; 4],
    gap: f64,
    mid: f64,
}

impl LenPiece {
    fn new(p: [Pt; 4]) -> Self {
        let chord = dist(p[0], p[3]);
        let poly = dist(p[0], p[1]) + dist(p[1], p[2]) + dist(p[2], p[3]);
        LenPiece {
            p,
            gap: (poly - chord).max(0.0),
            mid: (poly + chord) / 2.0,
        }
    }

    fn halves(&self) -> (LenPiece, LenPiece) {
        let p = self.p;
        let (p01, p12, p23) = (
            lerp(p[0], p[1], 0.5),
            lerp(p[1], p[2], 0.5),
            lerp(p[2], p[3], 0.5),
        );
        let (a, b) = (lerp(p01, p12, 0.5), lerp(p12, p23, 0.5));
        let m = lerp(a, b, 0.5);
        (
            LenPiece::new([p[0], p01, a, m]),
            LenPiece::new([m, b, p23, p[3]]),
        )
    }
}

impl PartialEq for LenPiece {
    fn eq(&self, o: &Self) -> bool {
        self.gap.total_cmp(&o.gap).is_eq()
    }
}
impl Eq for LenPiece {}
impl PartialOrd for LenPiece {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for LenPiece {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.gap.total_cmp(&o.gap)
    }
}
