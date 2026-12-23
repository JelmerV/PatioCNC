//! B-spline curves, rational ones included, and polylines as B-splines of degree 1.
//!
//! Each span between two knots is turned into a Bézier curve, which is halved until its control points lie within the tolerance
//! of the straight piece between its ends. A Bézier curve with positive weights lies inside the hull of its control points, so
//! that bound holds for the whole curve, not only at samples.
use super::super::geometry::{distance, point, to_segment, P3};
use super::super::part21::{Entity, Record};
use super::super::units::Units;
use super::super::{Budget, Fault};
use super::{ambiguous, off_curve, Ends, OFF_MM, SAG_MM};

/// The highest degree that is read; CAD programs write 3 to 5, rarely up to about 20.
const MAX_DEGREE: usize = 25;
/// How often a span may be halved. Each halving quarters the distance to its straight piece, so a curve within
/// [`MAX_MM`](super::super::MAX_MM) needs at most about 25.
const MAX_HALVINGS: u32 = 48;

/// The most control points of one curve, and the most straight pieces it may need: far beyond what a design has, and little
/// enough that one curve cannot take much memory.
const MAX_POINTS: usize = 100_000;
const MAX_PIECES: usize = 500_000;

/// x·w, y·w, z·w, w
type H = [f64; 4];

fn mix(a: H, b: H, t: f64) -> H {
    std::array::from_fn(|i| a[i] * (1.0 - t) + b[i] * t)
}
fn flat(h: H) -> P3 {
    [h[0] / h[3], h[1] / h[3], h[2] / h[3]]
}

/// A Bézier curve over the parameters `a` to `b`.
#[derive(Clone)]
struct Bezier {
    a: f64,
    b: f64,
    c: Vec<H>,
}

impl Bezier {
    fn first(&self) -> P3 {
        flat(self.c[0])
    }

    fn last(&self) -> P3 {
        flat(self.c[self.c.len() - 1])
    }

    /// The two parts before and after `t`.
    fn split(mut self, t: f64) -> (Bezier, Bezier) {
        let s = ((t - self.a) / (self.b - self.a)).clamp(0.0, 1.0);
        let n = self.c.len();
        let mut left = Vec::with_capacity(n);
        for k in 0..n {
            left.push(self.c[0]);
            for i in 0..n - 1 - k {
                self.c[i] = mix(self.c[i], self.c[i + 1], s);
            }
            // c[..n-1-k] is now the next row; what stays behind it is the right part, from its end
        }
        let left = Bezier {
            a: self.a,
            b: t,
            c: left,
        };
        (
            left,
            Bezier {
                a: t,
                b: self.b,
                c: self.c,
            },
        )
    }

    fn at(&self, t: f64) -> P3 {
        let s = ((t - self.a) / (self.b - self.a)).clamp(0.0, 1.0);
        let mut c = self.c.clone();
        for k in (1..c.len()).rev() {
            for i in 0..k {
                c[i] = mix(c[i], c[i + 1], s);
            }
        }
        flat(c[0])
    }

    /// Cuts it into pieces that are straight within the tolerance, in order. `span`: its place in the curve.
    fn straight(self, span: usize, out: &mut Vec<Piece>, b: &mut Budget) -> Result<(), Fault> {
        let mut todo = vec![(self, 0)];
        while let Some((s, halvings)) = todo.pop() {
            b.work(s.c.len() * s.c.len())?;
            let (p, q) = (s.first(), s.last());
            let bent = s.c.iter().any(|&h| {
                let d = to_segment(flat(h), p, q);
                d.is_nan() || d > SAG_MM
            });
            if !bent {
                out.push(Piece {
                    a: s.a,
                    b: s.b,
                    p,
                    q,
                    span,
                });
                continue;
            }
            let half = s.a + (s.b - s.a) / 2.0;
            if halvings == MAX_HALVINGS || out.len() == MAX_PIECES || half <= s.a || half >= s.b {
                return Err(Fault::Solid("a curve cannot be flattened".into()));
            }
            let (l, r) = s.split(half);
            todo.push((r, halvings + 1));
            todo.push((l, halvings + 1));
        }
        Ok(())
    }
}

/// A part of the curve that is straight within the tolerance: from `p` at parameter `a` to `q` at `b`, in span `span`.
struct Piece {
    a: f64,
    b: f64,
    p: P3,
    q: P3,
    span: usize,
}

/// Where a vertex lies on a curve.
#[derive(Clone, Copy)]
enum On {
    /// Where a closed curve begins and ends.
    Seam,
    At(f64),
}

pub(super) struct Spline {
    /// One Bézier curve for each span, in order; at least one.
    spans: Vec<Bezier>,
}

impl Spline {
    /// `None` when the curve is of another type.
    pub fn read(e: Entity, u: &Units, b: &mut Budget) -> Result<Option<Spline>, Fault> {
        if let Some(r) = e.simple() {
            return match r.name() {
                "POLYLINE" => {
                    let p = points(&r, 1, u, b)?;
                    let last = p.len() as i64 - 1;
                    let knots = (0..=last).map(|k| k as f64).collect();
                    let mut mults = vec![1; p.len()];
                    if let [first, .., end] = mults.as_mut_slice() {
                        (*first, *end) = (2, 2);
                    }
                    Self::build(&r, 1, p, &mults, knots, None, b).map(Some)
                }
                "B_SPLINE_CURVE_WITH_KNOTS" => {
                    let p = points(&r, 2, u, b)?;
                    let (m, k) = knots(&r, 6, p.len(), b)?;
                    Self::build(&r, r.integer(1)?, p, &m, k, None, b).map(Some)
                }
                _ => Ok(None),
            };
        }
        let (Some(curve), Some(k)) = (
            e.record("B_SPLINE_CURVE"),
            e.record("B_SPLINE_CURVE_WITH_KNOTS"),
        ) else {
            return Ok(None);
        };
        let p = points(&curve, 1, u, b)?;
        let w = match e.record("RATIONAL_B_SPLINE_CURVE") {
            // counted before they are read, as every list that many edges may share
            Some(r) if r.list(0)?.len() == p.len() => Some(r.numbers(0)?),
            Some(r) => return Err(Fault::Solid(r.error("its weights do not fit its points"))),
            None => None,
        };
        let (m, knots) = knots(&k, 0, p.len(), b)?;
        let degree = curve.integer(0)?;
        Self::build(&k, degree, p, &m, knots, w, b).map(Some)
    }

    fn build(
        r: &Record,
        degree: i64,
        points: Vec<P3>,
        mults: &[i64],
        knots: Vec<f64>,
        weights: Option<Vec<f64>>,
        b: &mut Budget,
    ) -> Result<Spline, Fault> {
        let bad = |what: &str| Fault::Solid(r.error(what));
        let n = points.len();
        let p = usize::try_from(degree)
            .ok()
            .filter(|p| (1..=MAX_DEGREE).contains(p))
            .ok_or_else(|| bad(&format!("degree {degree} is not supported")))?;
        if n <= p {
            return Err(bad("it has too few points for its degree"));
        }
        // knots that run up, each as often as it may be: more often inside would break the curve in two
        let ends = [0, mults.len().saturating_sub(1)];
        let good = mults.len() == knots.len()
            && knots.windows(2).all(|w| w[0] < w[1])
            && knots.iter().all(|k| k.abs() < 1e15)
            && mults.iter().enumerate().all(|(i, &m)| {
                let most = if ends.contains(&i) { p + 1 } else { p };
                (1..=most as i64).contains(&m)
            })
            && mults.iter().sum::<i64>() == (n + p + 1) as i64;
        if !good {
            return Err(bad("its knots do not fit its points"));
        }
        let weights = weights.unwrap_or_else(|| vec![1.0; n]);
        let most = weights.iter().fold(0.0, |a: f64, &w| a.max(w));
        if weights.len() != n || !weights.iter().all(|&w| w > most * 1e-9 && w < 1e30) {
            return Err(bad("its weights do not fit its points"));
        }
        let ctrl: Vec<H> = points
            .iter()
            .zip(&weights)
            .map(|(q, w)| {
                let w = w / most;
                [q[0] * w, q[1] * w, q[2] * w, w]
            })
            .collect();
        let k: Vec<f64> = knots
            .iter()
            .zip(mults)
            .flat_map(|(&k, &m)| std::iter::repeat_n(k, m as usize))
            .collect();
        // the curve runs from knot p to knot n
        let mut spans = vec![];
        for s in p..n {
            if k[s] < k[s + 1] {
                b.work((p + 1) * (p + 1))?;
                spans.push(span(&ctrl, &k, p, s));
            }
        }
        if spans.is_empty() {
            return Err(bad("its knots do not fit its points"));
        }
        Ok(Spline { spans })
    }

    /// The points of the piece between `ends`.
    pub fn piece(self, ends: Ends, what: &str, b: &mut Budget) -> Result<Vec<P3>, Fault> {
        let mut whole = vec![];
        for (i, s) in self.spans.iter().enumerate() {
            s.clone().straight(i, &mut whole, b)?;
        }
        let (Some(first), Some(last)) = (whole.first(), whole.last()) else {
            return Err(Fault::Solid(format!("{what}: has no length")));
        };
        let (start, end) = (first.a, last.b);
        let closes = distance(first.p, last.q) <= OFF_MM;
        if closes {
            ends.apart(what)?;
        }
        let (from, to) = ends.along();
        let from = self.locate(&whole, from, closes, what, b)?;
        let ranges = if ends.closed {
            match from {
                _ if !closes => {
                    return Err(Fault::Solid(format!(
                        "{what}: an edge from a vertex to itself on a curve that does not close"
                    )))
                }
                On::Seam => vec![(start, end)],
                On::At(t) => vec![(t, end), (start, t)],
            }
        } else {
            let (t0, t1) = match (from, self.locate(&whole, to, closes, what, b)?) {
                (On::Seam, On::Seam) => return Err(Fault::Solid(ambiguous(what))),
                (On::Seam, On::At(t)) => (start, t),
                (On::At(t), On::Seam) => (t, end),
                (On::At(t), On::At(u)) => (t, u),
            };
            if t0 < t1 {
                vec![(t0, t1)]
            } else if closes {
                vec![(t0, end), (start, t1)]
            } else {
                return Err(Fault::Solid(format!(
                    "{what}: an edge runs against the direction of its curve"
                )));
            }
        };
        let mut points = vec![];
        for (t0, t1) in ranges {
            for p in self.between(t0, t1, b)? {
                if points.is_empty() {
                    points.push(p.p);
                }
                points.push(p.q);
            }
        }
        if points.len() < 2 {
            return Err(Fault::Solid(format!("{what}: an edge has no length")));
        }
        Ok(ends.finish(points))
    }

    /// The straight pieces from `t0` to `t1`.
    fn between(&self, t0: f64, t1: f64, b: &mut Budget) -> Result<Vec<Piece>, Fault> {
        let mut out = vec![];
        for (i, s) in self.spans.iter().enumerate() {
            b.work(1)?;
            if s.b <= t0 || s.a >= t1 {
                continue;
            }
            let mut s = s.clone();
            if s.a < t0 {
                s = s.split(t0).1;
            }
            if s.b > t1 {
                s = s.split(t1).0;
            }
            s.straight(i, &mut out, b)?;
        }
        Ok(out)
    }

    /// Where the vertex `v` lies on the curve cut into `whole`. A place where the curve passes the vertex more than once is refused:
    /// it does not say which piece the edge is.
    fn locate(
        &self,
        whole: &[Piece],
        v: P3,
        closes: bool,
        what: &str,
        b: &mut Budget,
    ) -> Result<On, Fault> {
        b.work(whole.len())?;
        let away: Vec<f64> = whole.iter().map(|s| to_segment(v, s.p, s.q)).collect();
        // Runs of pieces the vertex may lie on. Two pieces after each other are one place only when the vertex is at the point
        // where they meet; elsewhere the curve turns back along itself. The point is a little further off than the pieces.
        let at = |p: P3| distance(p, v) <= 1.5 * (OFF_MM + SAG_MM);
        let mut runs: Vec<(usize, usize)> = vec![];
        for (i, d) in away.iter().enumerate() {
            if *d <= OFF_MM + SAG_MM {
                match runs.last_mut() {
                    Some((_, end)) if *end == i && at(whole[i].p) => *end = i + 1,
                    _ => runs.push((i, i + 1)),
                }
            }
        }
        let mut found: Vec<(f64, (usize, usize))> = vec![];
        for &(lo, hi) in &runs {
            let near = (lo..hi).fold(lo, |m, i| if away[i] < away[m] { i } else { m });
            let mut best = (f64::INFINITY, 0.0);
            for s in &whole[near.saturating_sub(1).max(lo)..(near + 2).min(hi)] {
                let span = &self.spans[s.span];
                b.work(16 * span.c.len() * span.c.len())?;
                let (d, t) = nearest(span, s.a, s.b, v);
                if d < best.0 {
                    best = (d, t);
                }
            }
            if best.0 <= OFF_MM {
                found.push((best.1, (lo, hi)));
            }
        }
        let seam = |r: (usize, usize)| {
            closes
                && (r.0 == 0 && at(whole[0].p)
                    || r.1 == whole.len() && at(whole[whole.len() - 1].q))
        };
        match found.as_slice() {
            [(t, _)] => Ok(On::At(*t)),
            [(_, x), (_, y)] if seam(*x) && seam(*y) => Ok(On::Seam),
            [] => {
                let by = away.iter().fold(f64::INFINITY, |a: f64, &d| a.min(d));
                Err(Fault::Solid(off_curve(what, by)))
            }
            _ => Err(Fault::Solid(format!(
                "{what}: the curve passes a vertex more than once"
            ))),
        }
    }
}

/// Values `i` and `i + 1`: how often each knot counts, and the knots. `n` is the number of points.
fn knots(r: &Record, i: usize, n: usize, b: &mut Budget) -> Result<(Vec<i64>, Vec<f64>), Fault> {
    let count = r.list(i)?.len();
    if count != r.list(i + 1)?.len() || count > n + MAX_DEGREE + 1 {
        return Err(Fault::Solid(r.error("its knots do not fit its points")));
    }
    b.work(2 * count)?;
    Ok((r.integers(i)?, r.numbers(i + 1)?))
}

fn points(r: &Record, i: usize, u: &Units, b: &mut Budget) -> Result<Vec<P3>, Fault> {
    let n = r.list(i)?.len();
    if n > MAX_POINTS {
        return Err(Fault::Solid(
            r.error(format!("has more than {MAX_POINTS} points")),
        ));
    }
    b.work(4 * n)?;
    let p: Result<Vec<P3>, String> = r.entities(i)?.into_iter().map(|e| point(e, u)).collect();
    let p = p?;
    if p.len() < 2 {
        return Err(Fault::Solid(r.error("has fewer than two points")));
    }
    Ok(p)
}

/// The Bézier curve of the span between knots `s` and `s + 1`: control point j is the curve's blossom at `p - j` times the first
/// knot and j times the second (de Boor's scheme, with a parameter of its own for each step).
fn span(ctrl: &[H], k: &[f64], p: usize, s: usize) -> Bezier {
    let (a, b) = (k[s], k[s + 1]);
    let c = (0..=p)
        .map(|j| {
            let mut d: Vec<H> = ctrl[s - p..=s].to_vec();
            for r in 1..=p {
                let t = if r <= j { b } else { a };
                for i in (r..=p).rev() {
                    let (lo, hi) = (k[i + s - p], k[i + 1 + s - r]);
                    d[i] = mix(d[i - 1], d[i], (t - lo) / (hi - lo));
                }
            }
            d[p]
        })
        .collect();
    Bezier { a, b, c }
}

/// The point of `s` between `a` and `b` nearest to `v`: its distance and its parameter. The piece is as good as straight, so
/// there is one.
fn nearest(s: &Bezier, a: f64, b: f64, v: P3) -> (f64, f64) {
    let (mut lo, mut hi) = (a, b);
    for _ in 0..60 {
        let third = (hi - lo) / 3.0;
        let (p, q) = (lo + third, hi - third);
        if distance(s.at(p), v) < distance(s.at(q), v) {
            hi = q;
        } else {
            lo = p;
        }
    }
    [a, b, lo + (hi - lo) / 2.0]
        .into_iter()
        .map(|t| (distance(s.at(t), v), t))
        .fold((f64::INFINITY, a), |m, c| if c.0 < m.0 { c } else { m })
}
