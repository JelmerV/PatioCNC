//! Corners cut off: rounded with an arc that is tangent to both sides, or bevelled with a line.
//!
//! A corner is a node where the directions of its two segments say so ([`Contour::corner_angle`]). Each side of it runs on over smooth
//! nodes to the next corner or the end of an open contour, and two neighbouring corners that are both cut share what lies between them
//! half and half. The circle of a fillet is the one that touches one side and comes to lie against the other when it is rolled along from the corner. Between lines that is
//! solved directly; else where it touches the second side is a root along the first, found to the last digits of the numbers. Both
//! sides are then split where it touches them, which changes nothing of what is left.
mod boxes;
use super::nodes::nearest_on;
use super::ops::split_seg;
use super::{
    arc_geom, cross, dist, len, seg_deriv, seg_eval, seg_tangent, sub, unit, Along, Contour, Knots,
    Pt, Seg, MIN_LEN_MM,
};
use boxes::Boxes;
use std::f64::consts::{PI, TAU};

/// The angles (radians) between two sides that make a corner. Wider, an outline runs on; sharper, it turns back. The end is a little
/// beyond 150 degrees, which every corner of a polygon of 12 sides and every bend of 30 degrees has: with the limit there, rounding
/// would choose among them, another way on another computer and after a turn. Nobody draws one of 150.123.
pub(crate) const ANGLES: std::ops::RangeInclusive<f64> = 0.05..=150.123 * PI / 180.0;
/// A cut that takes less than this (mm) from a side leaves the corner as it is.
const LEAST_MM: f64 = 1e-4;
/// How near (mm) a circle must lie against a side, which it does to the last digits unless the search ended at a step.
const AGAINST_MM: f64 = 1e-7;

/// How a corner is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerCut {
    /// Round, `size` its radius.
    Round,
    /// A line between the points a distance `size` along both sides.
    Bevel,
}

/// What a node of an outline with cut corners is: node `k` of the `n` in the place of the corner that was node `node`, or that node
/// itself, with 0 for both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub node: usize,
    pub k: usize,
    pub n: usize,
}

/// A contour with cut corners ([`Contour::with_corners`]).
#[derive(Clone, Debug)]
pub struct Cornered {
    pub contour: Contour,
    /// Of each node of `contour`.
    pub from: Vec<Origin>,
    /// The segments in the place of the corners.
    pub joins: Vec<usize>,
    /// The places of the outline it was made from and where they are on `contour`, in its order. A corner is at the middle of what is in
    /// its place.
    pub(crate) knots: Knots,
    /// The corners cut, and those of them that had to be made smaller.
    pub done: usize,
    pub limited: usize,
}

impl Cornered {
    /// The same closed outline from node `first`; an open one has one beginning.
    pub(crate) fn begun_at(self, first: usize) -> Self {
        let was = &self.contour;
        let count = was.node_count();
        if first == 0 || !was.closed || first >= count {
            return self;
        }
        let at = |k: usize| (k + first) % count;
        let segs = (0..count).map(|k| was.segs[at(k)]).collect();
        let mut contour = Contour::of(was.seg_from(first), segs, true);
        was.carry(&mut contour, (0..count).map(|k| (at(k), k)));
        let mut joins: Vec<usize> = (self.joins.iter())
            .map(|k| (k + count - first) % count)
            .collect();
        joins.sort_unstable();
        Cornered {
            contour,
            from: (0..count).map(|k| self.from[at(k)]).collect(),
            joins,
            knots: self.knots.begun_at(first, count),
            ..self
        }
    }
}

/// A part of a segment, run through away from the corner.
#[derive(Clone, Copy)]
struct Piece {
    from: Pt,
    seg: Seg,
    /// The segment of the contour it is of, and the parameters there of its two ends.
    of: usize,
    ends: [f64; 2],
}

impl Piece {
    fn place(&self, t: f64) -> Cut {
        let [a, b] = self.ends;
        let at = match t {
            t if t <= 0.0 => a,
            t if t >= 1.0 => b,
            t => a + (b - a) * t,
        };
        Cut {
            seg: self.of,
            t: at,
            p: seg_eval(self.from, &self.seg, t),
        }
    }

    fn len(&self) -> f64 {
        seg_len(self.from, &self.seg, 1.0)
    }
}

/// A place on a contour where it is cut.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cut {
    pub seg: usize,
    pub t: f64,
    pub p: Pt,
}

/// One side of a corner, as far as the cut may use it.
struct Side {
    pieces: Vec<Piece>,
    boxes: Boxes,
    /// Which side of it the circle lies on, run through away from the corner: 1 for left.
    left: f64,
}

/// Where a circle touches a side: the piece, the parameter there and the point.
#[derive(Clone, Copy)]
struct Touch {
    piece: usize,
    t: f64,
    p: Pt,
}

/// A corner that is cut, or any other stretch that something else comes in the place of: where at both ends, and what joins the two.
pub(super) struct Done {
    /// Its number among those that are cut: of a corner, its node.
    pub node: usize,
    /// Whether it is a corner, which goes to the middle of what joins the two.
    pub corner: bool,
    pub cuts: [Cut; 2],
    pub join: Vec<Seg>,
    pub limited: bool,
}

fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn along(p: Pt, u: Pt, t: f64) -> Pt {
    [p[0] + u[0] * t, p[1] + u[1] * t]
}

fn reversed(from: Pt, s: &Seg) -> (Pt, Seg) {
    let to = from;
    let seg = match *s {
        Seg::Line { .. } => Seg::Line { to },
        Seg::Arc { bulge, .. } => Seg::Arc { to, bulge: -bulge },
        Seg::Cubic { c1, c2, .. } => Seg::Cubic { c1: c2, c2: c1, to },
    };
    (s.to(), seg)
}

/// The length of a segment from its start to the parameter `t`.
pub(super) fn seg_len(from: Pt, s: &Seg, t: f64) -> f64 {
    match *s {
        Seg::Line { to } => dist(from, to) * t,
        Seg::Arc { to, bulge } => {
            let g = arc_geom(from, to, bulge);
            g.radius * g.sweep.abs() * t
        }
        Seg::Cubic { .. } => {
            // five points of Gauss and Legendre on each of sixteen parts
            const X: [f64; 5] = [
                -0.906_179_845_938_664,
                -0.538_469_310_105_683_1,
                0.0,
                0.538_469_310_105_683_1,
                0.906_179_845_938_664,
            ];
            const W: [f64; 5] = [
                0.236_926_885_056_189_1,
                0.478_628_670_499_366_5,
                0.568_888_888_888_888_9,
                0.478_628_670_499_366_5,
                0.236_926_885_056_189_1,
            ];
            const PARTS: usize = 16;
            let half = t / (2 * PARTS) as f64;
            let part = |k: usize| {
                let mid = half * (2 * k + 1) as f64;
                let one = |(x, w): (&f64, &f64)| w * len(seg_deriv(from, s, mid + half * x));
                X.iter().zip(&W).map(one).sum::<f64>()
            };
            half * (0..PARTS).map(part).sum::<f64>()
        }
    }
}

/// The parameter a length `want` along a segment of length `whole`.
pub(super) fn at_len(from: Pt, s: &Seg, whole: f64, want: f64) -> f64 {
    let share = (want / whole).clamp(0.0, 1.0);
    if !matches!(s, Seg::Cubic { .. }) || share <= 0.0 || share >= 1.0 {
        return share;
    }
    let (mut low, mut high, mut t) = (0.0, 1.0, share);
    for _ in 0..60 {
        let off = seg_len(from, s, t) - want;
        if off > 0.0 {
            high = t;
        } else {
            low = t;
        }
        let speed = len(seg_deriv(from, s, t));
        let next = t - off / speed.max(1e-300);
        let next = if next > low && next < high {
            next
        } else {
            (low + high) / 2.0
        };
        if (next - t).abs() <= 1e-15 {
            break;
        }
        t = next;
    }
    t
}

/// The signed curvature of a segment at `t`, to the left positive.
fn curvature(from: Pt, s: &Seg, t: f64) -> f64 {
    match *s {
        Seg::Line { .. } => 0.0,
        Seg::Arc { to, bulge } => bulge.signum() / arc_geom(from, to, bulge).radius,
        Seg::Cubic { c1, c2, to } => {
            let d1 = seg_deriv(from, s, t);
            let second = |k: usize| {
                let (a, b) = (from[k] - 2.0 * c1[k] + c2[k], c1[k] - 2.0 * c2[k] + to[k]);
                6.0 * (a + (b - a) * t)
            };
            cross(d1, [second(0), second(1)]) / len(d1).powi(3).max(1e-300)
        }
    }
}

impl Side {
    fn new(pieces: Vec<Piece>, left: f64) -> Self {
        let bounds = |p: &Piece| Contour::of(p.from, vec![p.seg], false).bounds();
        let boxes = Boxes::new(pieces.iter().map(bounds).collect());
        Side {
            pieces,
            boxes,
            left,
        }
    }

    fn normal(&self, k: usize, t: f64) -> Option<Pt> {
        let piece = self.pieces.get(k)?;
        let u = seg_tangent(piece.from, &piece.seg, t)?;
        Some([-u[1] * self.left, u[0] * self.left])
    }

    fn len(&self) -> f64 {
        self.pieces.iter().map(Piece::len).sum()
    }

    fn end(&self) -> Option<Touch> {
        let piece = self.pieces.len().checked_sub(1)?;
        let p = self.pieces[piece].seg.to();
        Some(Touch { piece, t: 1.0, p })
    }

    /// The point nearest to `c`.
    fn nearest(&self, c: Pt) -> Option<(Touch, f64)> {
        let mut best: Option<(Touch, f64)> = None;
        self.boxes.near(c, |k| {
            let x = &self.pieces[k];
            let (mut t, mut p) = nearest_on(x.from, &x.seg, c);
            if matches!(x.seg, Seg::Cubic { .. }) && t > 0.0 && t < 1.0 {
                // the distance hardly changes near the nearest point, so it says where that is to half the digits only
                for _ in 0..4 {
                    let (q, d) = (sub(p, c), seg_deriv(x.from, &x.seg, t));
                    let bend = curvature(x.from, &x.seg, t) * len(d) * cross(d, q);
                    let slope = dot(d, d) + bend;
                    let next = t - dot(q, d) / slope;
                    if slope <= 1e-18 || !(next > 0.0 && next < 1.0) || (next - t).abs() > 1e-4 {
                        break;
                    }
                    t = next;
                    p = seg_eval(x.from, &x.seg, t);
                }
            }
            let off = dist(p, c);
            // (of two as near, the first along the side)
            let nearer = |b: &(Touch, f64)| (off, k) < (b.1, b.0.piece);
            if best.as_ref().is_none_or(nearer) {
                best = Some((Touch { piece: k, t, p }, off));
            }
            best.map_or(off, |b| b.1)
        });
        best
    }

    /// The place a length `want` along it.
    fn at_len(&self, want: f64) -> Option<Cut> {
        let mut left = want;
        for x in &self.pieces {
            let whole = x.len();
            if left <= whole {
                return Some(x.place(at_len(x.from, &x.seg, whole, left)));
            }
            left -= whole;
        }
        Some(self.pieces.last()?.place(1.0))
    }

    /// Whether a circle about `c` that touches it at `at` lies against it there, on the side it should, and does not only touch its end.
    fn lies_against(&self, at: &Touch, c: Pt) -> bool {
        let (Some(end), Some(n)) = (self.end(), self.normal(at.piece, at.t)) else {
            return false;
        };
        let out = unit(sub(c, at.p));
        let at_end = at.piece == end.piece && at.t >= 1.0;
        dot(n, out) > 0.5 && (!at_end || cross(n, out).abs() < 1e-9)
    }
}

/// A circle that touches both sides of a corner.
#[derive(Clone, Copy)]
struct Circle {
    /// From the centre to where it touches.
    normals: [Pt; 2],
    cuts: [Cut; 2],
}

/// The sides of a corner, run through away from it.
struct Corner {
    node: usize,
    /// The angle between them.
    angle: f64,
    sides: [Side; 2],
    /// Which way the outline turns there: 1 for left.
    turn: f64,
}

impl Corner {
    /// How far the circle about `c` that touches the first side is from the second beyond its radius `r`, and where that is nearest;
    /// none when it lies over the first side somewhere.
    fn gap(&self, c: Pt, r: f64) -> Option<(f64, Touch)> {
        let [a, b] = &self.sides;
        let clear = a.nearest(c)?.1 >= r - 1e-9 - 1e-12 * r;
        b.nearest(c)
            .filter(|_| clear)
            .map(|(touch, off)| (off - r, touch))
    }

    /// The centre of the circle of radius `r` that touches the first side at the place `t` of its piece `k`, and the way there.
    fn on_first(&self, k: usize, t: f64, r: f64) -> Option<(Pt, Pt)> {
        let a = &self.sides[0];
        let (x, n) = (a.pieces.get(k)?, a.normal(k, t)?);
        Some((along(seg_eval(x.from, &x.seg, t), n, r), n))
    }

    /// The first circle of radius `r` from the corner that touches both sides.
    fn circle(&self, r: f64) -> Option<Circle> {
        let [a, b] = &self.sides;
        let (first, second) = (a.pieces.first()?, b.pieces.first()?);
        if let (Seg::Line { .. }, Seg::Line { .. }) = (first.seg, second.seg) {
            let t = r / (self.angle / 2.0).tan();
            let (la, lb) = (first.len(), second.len());
            if t <= la.min(lb) + 1e-9 {
                return self.between_lines(t, [la, lb]);
            }
        }
        let steps = if a.pieces.len() > 32 { 2 } else { 16 };
        let gap = |k: usize, t: f64| {
            let near = self.on_first(k, t, r).and_then(|(c, _)| b.nearest(c));
            near.map_or(-r, |x| x.1 - r)
        };
        for k in 0..a.pieces.len() {
            // from the end of the piece before, about the node between them when they do not meet smoothly
            let before = k.checked_sub(1).and_then(|k| a.normal(k, 1.0));
            if let Some((was, now)) = before.zip(a.normal(k, 0.0)) {
                let found = self.at_node(a.pieces[k].from, [was, now], r);
                if found.is_some() {
                    return found.map(|(n, touch)| self.made(a.pieces[k].place(0.0), n, touch, r));
                }
            }
            let mut low = (0.0, gap(k, 0.0));
            for i in 1..=steps {
                let t = f64::from(i) / f64::from(steps);
                let high = (t, gap(k, t));
                if low.1 < 0.0 && high.1 >= 0.0 {
                    let t = root(low, high, |t| gap(k, t));
                    let (c, n) = self.on_first(k, t, r)?;
                    let found = self.gap(c, r).filter(|x| x.0.abs() <= AGAINST_MM);
                    if let Some((_, touch)) = found {
                        return (b.lies_against(&touch, c))
                            .then(|| self.made(a.pieces[k].place(t), n, touch, r));
                    }
                }
                low = high;
            }
        }
        None
    }

    /// The circle that touches the first side at the node `p`, where its normal turns from the first of `normals` to the second, and
    /// the second side: the normal, and where it touches that.
    fn at_node(&self, p: Pt, normals: [Pt; 2], r: f64) -> Option<(Pt, Touch)> {
        let [n, m] = normals;
        let angle = cross(n, m).atan2(dot(n, m));
        if angle.abs() < 1e-9 {
            return None;
        }
        let at = |t: f64| {
            let (sin, cos) = (angle * t).sin_cos();
            [n[0] * cos - n[1] * sin, n[0] * sin + n[1] * cos]
        };
        let b = &self.sides[1];
        let gap = |t: f64| (b.nearest(along(p, at(t), r))).map_or(-r, |x| x.1 - r);
        let (low, high) = ((0.0, gap(0.0)), (1.0, gap(1.0)));
        if !(low.1 < 0.0 && high.1 >= 0.0) {
            return None;
        }
        let n = at(root(low, high, gap));
        let c = along(p, n, r);
        let (off, touch) = self.gap(c, r)?;
        (off.abs() <= AGAINST_MM && b.lies_against(&touch, c)).then_some((n, touch))
    }

    fn made(&self, first: Cut, n: Pt, touch: Touch, r: f64) -> Circle {
        let c = along(first.p, n, r);
        let second = self.sides[1].pieces[touch.piece].place(touch.t);
        Circle {
            normals: [[-n[0], -n[1]], unit(sub(second.p, c))],
            cuts: [first, second],
        }
    }

    /// The circle that touches the first pieces of both sides, two lines, a distance `t` from the corner.
    fn between_lines(&self, t: f64, lens: [f64; 2]) -> Option<Circle> {
        let [a, b] = &self.sides;
        let (n, m) = (a.normal(0, 0.0)?, b.normal(0, 0.0)?);
        Some(Circle {
            normals: [[-n[0], -n[1]], [-m[0], -m[1]]],
            cuts: [
                a.pieces[0].place(t / lens[0]),
                b.pieces[0].place(t / lens[1]),
            ],
        })
    }

    /// The largest circle up to the radius `most` that touches both sides.
    fn largest(&self, most: f64) -> Option<Circle> {
        let [a, b] = &self.sides;
        let line = |s: &Side| matches!(s.pieces.first().map(|p| p.seg), Some(Seg::Line { .. }));
        if line(a) && line(b) {
            let (la, lb) = (a.pieces[0].len(), b.pieces[0].len());
            let t = la.min(lb);
            let ends = |s: &Side, l: f64| s.pieces.len() == 1 && l <= t;
            if ends(a, la) || ends(b, lb) {
                return self.between_lines(t, [la, lb]);
            }
        }
        let other = self.turned();
        let at_end = |c: &Corner| c.fitting(c.sides[0].pieces.len() - 1, 1.0, most);
        let found = [at_end(self), at_end(&other).map(Circle::turned)];
        let best = found
            .into_iter()
            .flatten()
            .max_by(|x, y| x.0.total_cmp(&y.0));
        self.widest(most, best)
    }

    /// `at_end`, the largest circle that touches the end of a side, with its radius, or a larger one: what the sides do on the way can
    /// keep a circle from growing before it is there.
    fn widest(&self, most: f64, at_end: Option<(f64, Circle)>) -> Option<Circle> {
        let pieces = &self.sides[0].pieces;
        let steps = if pieces.len() > 32 { 2 } else { 16 };
        let size = |k: usize, t: f64| self.fitting(k, t, most).map_or(0.0, |x| x.0);
        let at = |i: i32| f64::from(i) / f64::from(steps);
        let mut best = (at_end.map_or(0.0, |x| x.0), None);
        for k in 0..pieces.len() {
            for i in 1..=steps {
                let r = size(k, at(i));
                if r > best.0 + 1e-9 {
                    best = (r, Some((k, i)));
                }
            }
        }
        let Some((k, i)) = best.1 else {
            return at_end.map(|x| x.1);
        };
        // between the places beside that one, by the golden section
        let (mut a, mut b) = (at(i - 1), at((i + 1).min(steps)));
        let short = (3.0 - 5f64.sqrt()) / 2.0;
        let (mut s, mut t) = (a + short * (b - a), b - short * (b - a));
        let (mut fs, mut ft) = (size(k, s), size(k, t));
        for _ in 0..60 {
            if fs > ft {
                (b, t, ft) = (t, s, fs);
                s = a + short * (b - a);
                fs = size(k, s);
            } else {
                (a, s, fs) = (s, t, ft);
                t = b - short * (b - a);
                ft = size(k, t);
            }
        }
        let t = if fs > ft { s } else { t };
        self.fitting(k, t, most).map(|x| x.1)
    }

    /// The same corner from the other side.
    fn turned(&self) -> Corner {
        let side = |s: &Side| Side::new(s.pieces.clone(), s.left);
        Corner {
            node: self.node,
            angle: self.angle,
            sides: [side(&self.sides[1]), side(&self.sides[0])],
            turn: -self.turn,
        }
    }

    /// The largest circle up to the radius `most` that touches the first side at the place `t` of its piece `k` and lies against the
    /// second, and its radius.
    fn fitting(&self, k: usize, t: f64, most: f64) -> Option<(f64, Circle)> {
        let [a, b] = &self.sides;
        let (x, n) = (a.pieces.get(k)?, a.normal(k, t)?);
        let p = seg_eval(x.from, &x.seg, t);
        let mut r = most;
        // the circle through there and the point nearest to the centre of the last one, until none is nearer
        for _ in 0..100 {
            let (touch, off) = b.nearest(along(p, n, r))?;
            let to = sub(touch.p, p);
            let next = dot(to, to) / (2.0 * dot(to, n));
            if off >= r || next >= r {
                break;
            }
            if !(next > MIN_LEN_MM && next.is_finite()) {
                return None;
            }
            r = next;
        }
        let c = along(p, n, r);
        let (off, touch) = self.gap(c, r)?;
        let fits = off.abs() <= AGAINST_MM && b.lies_against(&touch, c);
        fits.then(|| (r, self.made(x.place(t), n, touch, r)))
    }

    fn round(&self, size: f64) -> Option<Done> {
        let whole = self.circle(size);
        let limited = whole.is_none();
        let circle = whole.or_else(|| self.largest(size))?;
        let [n, m] = circle.normals;
        let sweep = self.turn * (self.turn * cross(n, m).atan2(dot(n, m))).rem_euclid(TAU);
        let (from, to) = (circle.cuts[0].p, circle.cuts[1].p);
        let bulge = (sweep / 4.0).tan();
        let join = Seg::Arc { to, bulge };
        let corner = self.sides[0].pieces.first()?.from;
        let least = dist(from, corner).min(dist(to, corner));
        let arc = Contour::of(from, vec![join], false);
        (least >= LEAST_MM && arc.validate().is_ok()).then_some(Done {
            node: self.node,
            corner: true,
            cuts: circle.cuts,
            join: vec![join],
            limited,
        })
    }

    fn bevel(&self, size: f64) -> Option<Done> {
        let [a, b] = &self.sides;
        let t = size.min(a.len()).min(b.len());
        let cuts = [a.at_len(t)?, b.at_len(t)?];
        let to = cuts[1].p;
        (t >= LEAST_MM && dist(cuts[0].p, to) >= LEAST_MM / 10.0).then_some(Done {
            node: self.node,
            corner: true,
            cuts,
            join: vec![Seg::Line { to }],
            limited: t < size - 1e-9,
        })
    }
}

impl Circle {
    fn turned((r, c): (f64, Circle)) -> (f64, Circle) {
        let ([n, m], [a, b]) = (c.normals, c.cuts);
        let (normals, cuts) = ([m, n], [b, a]);
        (r, Circle { normals, cuts })
    }
}

/// Where `f` passes nothing between the places and values `low`, below it, and `high`.
fn root(low: (f64, f64), high: (f64, f64), f: impl Fn(f64) -> f64) -> f64 {
    let ((mut a, mut fa), (mut b, mut fb)) = (low, high);
    for k in 0..200 {
        if fb == 0.0 || (b - a).abs() <= 1e-16 {
            break;
        }
        // the line between the two values, and halfway when that does not get on
        let line = b - fb * (b - a) / (fb - fa);
        let t = if k % 3 == 2 || !(line > a && line < b) {
            (a + b) / 2.0
        } else {
            line
        };
        if t <= a || t >= b {
            break;
        }
        let v = f(t);
        if v < 0.0 {
            (a, fa) = (t, v);
        } else {
            (b, fb) = (t, v);
        }
    }
    b
}

impl Contour {
    /// The angle (radians) between the two sides of the corner at node `n`; none for an end of an open contour and where the outline
    /// runs on smoothly enough to be no corner.
    pub fn corner_angle(&self, n: usize) -> Option<f64> {
        let (a, b) = self.corner_sides(n)?;
        let angle = cross(a, b).abs().atan2(dot(a, b));
        ANGLES.contains(&angle).then_some(angle)
    }

    /// The directions in which the outline leaves node `n` on both sides, the one it comes from first.
    fn corner_sides(&self, n: usize) -> Option<(Pt, Pt)> {
        let (Some(i), Some(o)) = self.segs_of_node(n) else {
            return None;
        };
        let (a, b) = (self.tangent(i, 1.0)?, self.tangent(o, 0.0)?);
        Some(([-a[0], -a[1]], b))
    }

    /// The corners `chosen` cut by `size` (mm); a corner too tight for it gets the largest that fits. `None` when there is none.
    /// The nodes that stay keep their numbers and types.
    pub fn with_corners(
        &self,
        cut: CornerCut,
        size: f64,
        chosen: impl Fn(usize) -> bool,
    ) -> Option<Cornered> {
        if !(size.is_finite() && size > MIN_LEN_MM) || self.validate().is_err() {
            return None;
        }
        let nodes = self.node_count();
        let corner: Vec<Option<f64>> = (0..nodes).map(|n| self.corner_angle(n)).collect();
        let is_cut = |n: usize| corner[n].is_some() && chosen(n);
        let mut done = vec![];
        for n in (0..nodes).filter(|&n| is_cut(n)) {
            let angle = corner[n]?;
            let (a, b) = self.corner_sides(n)?;
            // it comes along the first side and leaves by the second
            let turn = -cross(a, b).signum();
            let side = |forward: bool| {
                let left = if forward { turn } else { -turn };
                Side::new(self.side(n, forward, &corner, &is_cut), left)
            };
            let one = Corner {
                node: n,
                angle,
                sides: [side(false), side(true)],
                turn,
            };
            let cut = match cut {
                CornerCut::Round => one.round(size),
                CornerCut::Bevel => one.bevel(size),
            };
            done.extend(cut.map(|d| Done {
                cuts: [self.before(d.cuts[0]), self.after(d.cuts[1])],
                ..d
            }));
        }
        self.cut_at(&done)
    }

    /// The side of the corner at node `n`, run through from there: up to the next corner or open end, and half of it when that corner is
    /// cut too.
    fn side(
        &self,
        n: usize,
        forward: bool,
        corner: &[Option<f64>],
        is_cut: &impl Fn(usize) -> bool,
    ) -> Vec<Piece> {
        let (nodes, segs) = (self.node_count(), self.segs.len());
        let mut run = vec![];
        let mut at = n;
        let mut shared = false;
        while run.len() < segs {
            let seg = if forward { at } else { (at + segs - 1) % segs };
            run.push(seg);
            at = match (forward, self.closed) {
                (true, true) => (at + 1) % nodes,
                (true, false) => at + 1,
                (false, true) => (at + nodes - 1) % nodes,
                (false, false) => at - 1,
            };
            let open_end = !self.closed && (at == 0 || at + 1 == nodes);
            shared = is_cut(at);
            if open_end || corner[at].is_some() {
                break;
            }
        }
        // where the half of it ends, counted along the outline from either corner
        let mut stop = run.len();
        let mut half = None;
        if shared {
            let order = |k: usize| if forward { k } else { run.len() - 1 - k };
            let lens: Vec<f64> = (0..run.len())
                .map(|k| run[order(k)])
                .map(|s| seg_len(self.seg_from(s), &self.segs[s], 1.0))
                .collect();
            let mut left = lens.iter().sum::<f64>() / 2.0;
            let mut k = 0;
            while k + 1 < lens.len() && left > lens[k] {
                left -= lens[k];
                k += 1;
            }
            if left < MIN_LEN_MM && k > 0 {
                k -= 1;
                left = lens[k];
            }
            let s = run[order(k)];
            let t = match lens[k] - left < MIN_LEN_MM {
                true => 1.0,
                false => at_len(self.seg_from(s), &self.segs[s], lens[k], left),
            };
            half = Some(t);
            // it is at a node: the segment is all on the other side
            stop = order(k) + usize::from(forward || t < 1.0);
        }
        let mut out = vec![];
        for (k, &of) in run.iter().take(stop).enumerate() {
            let (from, seg) = (self.seg_from(of), self.segs[of]);
            let t = half.filter(|t| k + 1 == stop && *t > 0.0 && *t < 1.0);
            let (from, seg, ends) = match (t, forward) {
                (None, _) => (from, seg, [0.0, 1.0]),
                (Some(t), true) => (from, split_seg(from, &seg, t).0, [0.0, t]),
                (Some(t), false) => {
                    let (one, two) = split_seg(from, &seg, t);
                    (one.to(), two, [t, 1.0])
                }
            };
            let piece = |(from, seg), ends| Piece {
                from,
                seg,
                of,
                ends,
            };
            out.push(match forward {
                true => piece((from, seg), ends),
                false => piece(reversed(from, &seg), [ends[1], ends[0]]),
            });
        }
        out
    }

    /// The first cut of a corner; one at a node is where the next segment begins, so that the node stays.
    pub(super) fn before(&self, c: Cut) -> Cut {
        let p = self.segs[c.seg].to();
        if c.t < 1.0 - 1e-6 || dist(p, c.p) >= MIN_LEN_MM {
            return c;
        }
        let seg = (c.seg + 1) % self.segs.len();
        Cut { seg, t: 0.0, p }
    }

    /// The second cut of a corner; one at a node is where the segment before it ends.
    pub(super) fn after(&self, c: Cut) -> Cut {
        let p = self.seg_from(c.seg);
        if c.t > 1e-6 || dist(p, c.p) >= MIN_LEN_MM {
            return c;
        }
        let seg = (c.seg + self.segs.len() - 1) % self.segs.len();
        Cut { seg, t: 1.0, p }
    }

    /// The contour with `done`, in the order of its nodes, in the place of those corners.
    pub(super) fn cut_at(&self, done: &[Done]) -> Option<Cornered> {
        let first = done.first()?;
        let segs = self.segs.len();
        let new = |of: &Done, k: usize| {
            let n = of.join.len() + 1;
            let end = of.cuts[usize::from(k > 0)].p;
            let p = k.checked_sub(1).filter(|_| k + 1 < n);
            (
                p.map_or(end, |k| of.join[k].to()),
                Origin::new(of.node, k, n),
            )
        };
        let mut links: Vec<Link> = vec![];
        if !self.closed {
            let begin = Cut {
                seg: 0,
                t: 0.0,
                p: self.start,
            };
            self.keep(
                begin,
                (self.start, Origin::own(0)),
                first.cuts[0],
                &mut links,
            );
        }
        // the corner that took the first node of a closed outline
        let mut took = None;
        for (k, one) in done.iter().enumerate() {
            let [a, b] = one.cuts;
            if self.closed && (b.seg, b.t) < (a.seg, a.t) {
                took = Some(new(one, 0).1);
            }
            for (k, seg) in one.join.iter().enumerate() {
                let from = new(one, k);
                links.push(Link {
                    from,
                    seg: *seg,
                    kept: one.join.len() == 1 || extent(from.0, seg) >= MIN_LEN_MM,
                    joins: true,
                });
            }
            let to = match done.get(k + 1) {
                Some(next) => next.cuts[0],
                None if self.closed => first.cuts[0],
                None => Cut {
                    seg: segs - 1,
                    t: 1.0,
                    p: self.end(),
                },
            };
            self.keep(b, new(one, one.join.len()), to, &mut links);
        }
        let end = (!self.closed).then(|| (self.end(), Origin::own(segs)));
        let nodes = merged(links, end);
        let begin = match self.closed {
            true => {
                let own = Origin::own(0);
                let is =
                    |n: &Joint| n.all.contains(&own) || took.is_some_and(|t| n.all.contains(&t));
                nodes.iter().position(is)?
            }
            false => 0,
        };
        let count = nodes.len();
        let round: Vec<&Joint> = (0..count).map(|k| &nodes[(begin + k) % count]).collect();
        let ends = round.iter().cycle().skip(1);
        let with_ends = round.iter().zip(ends).filter_map(|(n, next)| {
            let mut seg = n.seg?;
            seg.set_to(next.p);
            Some(seg)
        });
        let mut contour = Contour::of(round.first()?.p, with_ends.collect(), self.closed);
        let from: Vec<Origin> = round.iter().map(|n| n.is).collect();
        let stay = from.iter().enumerate().filter(|(_, o)| o.n == 0);
        self.carry(&mut contour, stay.map(|(k, o)| (o.node, k)));
        contour.validate().ok()?;
        let mut knots = vec![];
        for (k, n) in round.iter().enumerate() {
            let node = |seg: usize, segs: usize| match seg < segs {
                true => Along { seg, t: 0.0 },
                false => Along {
                    seg: segs - 1,
                    t: 1.0,
                },
            };
            let now = node(k, contour.segs.len());
            for o in &n.all {
                let corner = done.iter().find(|d| o.n > 0 && d.node == o.node);
                if o.k > 0 && o.k + 1 < o.n {
                    continue;
                }
                let was = corner.map_or(node(o.node, segs), |d| {
                    let Cut { seg, t, .. } = d.cuts[usize::from(o.k > 0)];
                    Along { seg, t }
                });
                knots.push([was, now]);
                if o.n == 2 && o.k == 0 && corner.is_some_and(|d| d.corner) {
                    knots.push([node(o.node, segs), Along { t: 0.5, ..now }]);
                }
            }
        }
        Some(Cornered {
            contour,
            knots: Knots(knots),
            joins: (0..count).filter(|&k| round[k].joins).collect(),
            from,
            done: done.len(),
            limited: done.iter().filter(|d| d.limited).count(),
        })
    }

    /// What is left of the outline from `a`, which is the node `from`, on to `b`.
    fn keep(&self, a: Cut, from: (Pt, Origin), b: Cut, out: &mut Vec<Link>) {
        let segs = self.segs.len();
        let more = match (b.seg + segs - a.seg) % segs {
            // nearly all the way round, back to the segment it begins on
            0 if self.closed && a.t - b.t > 1e-6 => segs,
            more => more,
        };
        for k in 0..=more {
            let s = (a.seg + k) % segs;
            let (start, seg) = (self.seg_from(s), self.segs[s]);
            let t0 = if k == 0 { a.t } else { 0.0 };
            let t1 = if k == more { b.t } else { 1.0 };
            let from = if k == 0 {
                from
            } else {
                (start, Origin::own(s))
            };
            if t1 <= t0 {
                out.push(Link {
                    from,
                    seg: Seg::Line { to: from.0 },
                    kept: false,
                    joins: false,
                });
                continue;
            }
            let (at, seg) = part(start, seg, t0, t1);
            let kept = extent(at, &seg) >= MIN_LEN_MM;
            out.push(Link {
                from,
                seg,
                kept,
                joins: false,
            });
        }
    }
}

impl Origin {
    fn own(node: usize) -> Self {
        Origin { node, k: 0, n: 0 }
    }

    fn new(node: usize, k: usize, n: usize) -> Self {
        Origin { node, k, n }
    }
}

/// A node with what leaves it, as the corners are cut; a part without length is not kept.
struct Link {
    from: (Pt, Origin),
    seg: Seg,
    kept: bool,
    joins: bool,
}

/// A node of the outline that was made, with all that came together in it.
struct Joint {
    p: Pt,
    is: Origin,
    all: Vec<Origin>,
    seg: Option<Seg>,
    /// Whether that is in the place of a corner.
    joins: bool,
}

/// The nodes of `links` with those as one that have nothing between them: one that was there already, or the first of them. `end`: the
/// last node of an open outline.
fn merged(links: Vec<Link>, end: Option<(Pt, Origin)>) -> Vec<Joint> {
    let mut out: Vec<Joint> = vec![];
    let mut on = false;
    let closed = end.is_none();
    let links = links
        .into_iter()
        .map(|l| (l.from, Some(l.seg), l.kept, l.joins));
    for (from, seg, kept, joins) in links.chain(end.map(|e| (e, None, true, false))) {
        let node = Joint {
            p: from.0,
            is: from.1,
            all: vec![from.1],
            seg,
            joins,
        };
        match out.last_mut().filter(|_| on) {
            Some(last) => last.take(node),
            None => out.push(node),
        }
        on = !kept;
    }
    if on && closed && out.len() > 1 {
        // the last of a closed outline comes together with the first
        if let Some(mut last) = out.pop() {
            last.take(out.remove(0));
            out.insert(0, last);
        }
    }
    out
}

impl Joint {
    /// The node after it, with nothing between them.
    fn take(&mut self, next: Joint) {
        if self.is.n > 0 && next.is.n == 0 {
            (self.p, self.is) = (next.p, next.is);
        }
        self.all.extend(next.all);
        (self.seg, self.joins) = (next.seg, next.joins);
    }
}

/// The part of a segment between two parameters: where it starts and the segment from there.
fn part(from: Pt, seg: Seg, t0: f64, t1: f64) -> (Pt, Seg) {
    let seg = if t1 < 1.0 {
        split_seg(from, &seg, t1).0
    } else {
        seg
    };
    if t0 > 0.0 {
        let (one, two) = split_seg(from, &seg, t0 / t1);
        (one.to(), two)
    } else {
        (from, seg)
    }
}

/// How far a segment gets from its start at least.
fn extent(from: Pt, seg: &Seg) -> f64 {
    match *seg {
        Seg::Line { to } | Seg::Arc { to, .. } => dist(from, to),
        Seg::Cubic { c1, c2, to } => [c1, c2, to]
            .map(|p| dist(from, p))
            .into_iter()
            .fold(0.0, f64::max),
    }
}
