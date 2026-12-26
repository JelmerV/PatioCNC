//! Recognising the arcs and curves a polyline was flattened from (curves everywhere AC2a, "Convert to curve"): a run of straight
//! segments becomes one line, one circular arc or one cubic wherever that stays within a tolerance of it.
//!
//! - **Corners stay.** A node where the direction changes by [`CORNER_DEG`] or more ends a run, and is a node of the result at the
//!   same place. So does each end of a long straight segment between curves, such as the side of a slot.
//! - **Every deviation is proven,** not sampled. The bound of a segment is for the whole distance both ways between it and the run it
//!   takes the place of (Hausdorff): for an arc from the nodes and the nearest points of the straight segments ([`arc_bound`]), for a
//!   cubic from its control points between two nodes ([`cubic_bound`]).
//! - Arcs come before cubics: an arc is taken when it holds at least half of what a cubic would.
use super::nodes::{handle_lengths, nearer};
use super::ops::split_seg;
use super::{arc_geom, dist, len, sub, Contour, Pt, Seg, MIN_BULGE};
use std::f64::consts::{PI, TAU};

/// The tolerances (mm) recognition can be asked for: from a little more than the rounding of the points to 1 mm.
pub const TOLERANCE_MM: std::ops::RangeInclusive<f64> = 0.002..=1.0;

/// A turn of this many degrees or more is a corner.
pub const CORNER_DEG: f64 = 30.0;

/// The fewest straight segments that become an arc or a cubic: fewer do not say which it was.
const FEWEST: usize = 4;

/// Straight segments this close (mm) to one line are one: the rounding of points to the grid.
const STRAIGHT_MM: f64 = 0.0015;

/// Rounds of the least squares fit of a cubic.
const ROUNDS: usize = 6;

/// What recognition made of a polyline.
#[derive(Clone, Debug, PartialEq)]
pub struct Recognised {
    pub contour: Contour,
    /// How far (mm) the contour lies from the polyline at most, never more than the tolerance.
    pub deviation: f64,
}

impl Contour {
    /// This contour of straight lines with the arcs and curves recognised that lie within `tol` (mm, held to [`TOLERANCE_MM`]) of it.
    /// `None` when it has anything but lines, or nothing was recognised. A closed one may start at another node.
    pub fn recognised(&self, tol: f64) -> Option<Recognised> {
        if !tol.is_finite() || self.validate().is_err() {
            return None;
        }
        let tol = tol.clamp(*TOLERANCE_MM.start(), *TOLERANCE_MM.end());
        let mut pts = Vec::with_capacity(self.segs.len() + 1);
        pts.push(self.start);
        for s in &self.segs {
            match s {
                Seg::Line { to } => pts.push(*to),
                _ => return None,
            }
        }
        let r = if self.closed {
            whole_circle(&pts, tol).or_else(|| {
                let first = first_node(&pts, tol);
                pts.pop();
                pts.rotate_left(first);
                pts.push(pts[0]);
                pieces(&pts, true, tol)
            })
        } else {
            pieces(&pts, false, tol)
        }?;
        r.contour.validate().ok()?;
        Some(r)
    }
}

/// How far (radians) the direction changes from `a`–`b` to `b`–`c`.
fn turn(a: Pt, b: Pt, c: Pt) -> f64 {
    let (u, v) = (sub(b, a), sub(c, b));
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// The turn at every point of the path `p`; at the ends of an open one there is none (0), a closed one repeats its first point.
fn turns(p: &[Pt], closed: bool) -> Vec<f64> {
    let n = p.len();
    let mut t = vec![0.0; n];
    for i in 1..n.saturating_sub(1) {
        t[i] = turn(p[i - 1], p[i], p[i + 1]);
    }
    if closed && n > 3 {
        t[0] = turn(p[n - 2], p[0], p[1]);
        t[n - 1] = t[0];
    }
    t
}

fn is_corner(turn: f64) -> bool {
    turn.abs() >= CORNER_DEG.to_radians()
}

/// Whether segment `i` is a straight one between curves: the curve that turns as its ends do would leave it by more than twice the
/// tolerance, so no curve was flattened to it.
fn is_side(p: &[Pt], turns: &[f64], i: usize, tol: f64) -> bool {
    let bend = |t: f64| if is_corner(t) { 0.0 } else { t.abs() };
    dist(p[i], p[i + 1]) * bend(turns[i]).max(bend(turns[i + 1])) / 8.0 > 2.0 * tol
}

/// The point of a closed path (its first point repeated at the end) that its pieces start from: its first corner, else the start of its
/// longest straight side, else its first point.
fn first_node(p: &[Pt], tol: f64) -> usize {
    let t = turns(p, true);
    let n = p.len() - 1;
    if let Some(i) = (0..n).find(|&i| is_corner(t[i])) {
        return i;
    }
    let sides = (0..n).filter(|&i| is_side(p, &t, i, tol));
    sides
        .max_by(|&a, &b| dist(p[a], p[a + 1]).total_cmp(&dist(p[b], p[b + 1])))
        .unwrap_or(0)
}

/// A closed path (its first point repeated) that is one circle.
fn whole_circle(p: &[Pt], tol: f64) -> Option<Recognised> {
    let n = p.len() - 1;
    if n < 2 * FEWEST || turns(p, true).iter().any(|t| is_corner(*t)) {
        return None;
    }
    let (c, r) = circle_through(&p[..n])?;
    let (off, swept) = around(p, c, r)?;
    if off > tol || (swept.abs() - TAU).abs() > 1e-6 {
        return None;
    }
    let circle = Contour::circle_of(c, r).ok()?;
    Some(Recognised {
        contour: if swept < 0.0 {
            circle.reversed().0
        } else {
            circle
        },
        deviation: off,
    })
}

/// The circle nearest to the points, by least squares of x² + y² - 2ax - 2by = k about their mean.
fn circle_through(p: &[Pt]) -> Option<(Pt, f64)> {
    let n = p.len() as f64;
    let sum = p.iter().fold([0.0; 2], |s, q| [s[0] + q[0], s[1] + q[1]]);
    let o = [sum[0] / n, sum[1] / n];
    let (mut xx, mut xy, mut yy, mut xz, mut yz, mut zz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in p {
        let [x, y] = sub(*q, o);
        let z = x * x + y * y;
        xx += x * x;
        xy += x * y;
        yy += y * y;
        xz += x * z;
        yz += y * z;
        zz += z;
    }
    let det = 2.0 * (xx * yy - xy * xy);
    if det <= 1e-9 * xx * yy {
        return None;
    }
    let c = [(xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det];
    let r = (zz / n + c[0] * c[0] + c[1] * c[1]).sqrt();
    Some(([o[0] + c[0], o[1] + c[1]], r))
}

/// How far the path `p` leaves the circle of centre `c` and radius `r` at most, and the angle it goes round, when it goes round it one
/// way without turning back. Every ray from the centre within that angle meets the path once and the arc once, so this is the distance
/// both ways.
fn around(p: &[Pt], c: Pt, r: f64) -> Option<(f64, f64)> {
    let mut off = 0.0f64;
    let mut swept = 0.0f64;
    for w in p.windows(2) {
        let (a, b) = (sub(w[0], c), sub(w[1], c));
        let step = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        if step == 0.0 || step.abs() > PI / 2.0 || step * swept < 0.0 {
            return None;
        }
        swept += step;
        // the farthest from the centre a straight segment comes is at an end, the nearest an end or the foot of the perpendicular
        let d = sub(b, a);
        let l2 = d[0] * d[0] + d[1] * d[1];
        let t = (-(a[0] * d[0] + a[1] * d[1]) / l2).clamp(0.0, 1.0);
        let foot = [a[0] + t * d[0], a[1] + t * d[1]];
        for q in [a, b, foot] {
            off = off.max((len(q) - r).abs());
        }
    }
    Some((off, swept))
}

/// The bound of the arc from the first to the last point of `p` with this bulge, or `None` when the run does not go round it so.
fn arc_bound(p: &[Pt], bulge: f64) -> Option<f64> {
    let (a, b) = (*p.first()?, *p.last()?);
    let g = arc_geom(a, b, bulge);
    let (off, swept) = around(p, g.center, g.radius)?;
    // both end at the same points, so the angles can only be the same or a turn apart
    ((swept - 4.0 * bulge.atan()).abs() < 1e-6).then_some(off)
}

/// Whether a contour may have the segment `s` from `from` ([`Contour::validate`]): a side bowed by a few µm is an arc of a circle too
/// large, an almost closed ring one that bulges too much. Such a run is made of other pieces.
fn allowed(from: Pt, s: &Seg) -> bool {
    let mut one = Contour::new(from);
    one.push(*s);
    one.validate().is_ok()
}

/// The arc through the ends of `p` nearest to the points between, by least squares.
fn arc_through(p: &[Pt], tol: f64) -> Option<(Seg, f64)> {
    let (a, b) = (*p.first()?, *p.last()?);
    let chord = dist(a, b);
    if chord < 10.0 * STRAIGHT_MM {
        return None;
    }
    // along the chord and to its left, from its middle, in half chords: a circle through (-1, 0) and (1, 0) about (0, h) is
    // x² + y² - 2 h y = 1
    let (m, k) = ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], 2.0 / chord);
    let (ux, uy) = ((b[0] - a[0]) / chord, (b[1] - a[1]) / chord);
    let (mut top, mut below, mut side) = (0.0, 0.0, 0.0);
    for q in &p[1..p.len() - 1] {
        let d = sub(*q, m);
        let (x, y) = (k * (d[0] * ux + d[1] * uy), k * (d[1] * ux - d[0] * uy));
        top += 2.0 * y * (x * x + y * y - 1.0);
        below += 4.0 * y * y;
        side += y;
    }
    if below <= 0.0 {
        return None;
    }
    let h = top / below;
    // the point of the arc over the middle of the chord is at `s`, on the side of the points between: h ± √(1 + h²)
    let root = (1.0 + h * h).sqrt();
    let s = if side > 0.0 {
        if h > 0.0 {
            h + root
        } else {
            1.0 / (root - h)
        }
    } else if h < 0.0 {
        h - root
    } else {
        -1.0 / (root + h)
    };
    // an arc to the left of its chord runs clockwise
    let bulge = -s;
    if !bulge.is_finite() || bulge.abs() <= MIN_BULGE * 10.0 {
        return None;
    }
    let arc = Seg::Arc { to: b, bulge };
    if !allowed(a, &arc) {
        return None;
    }
    let off = arc_bound(p, bulge)?;
    (off <= tol).then_some((arc, off))
}

/// How far the line from the first to the last point of `p` lies from the points between; `None` when they do not run along it.
fn line_bound(p: &[Pt]) -> Option<f64> {
    let (a, b) = (*p.first()?, *p.last()?);
    let l = dist(a, b);
    if l < 1e-9 {
        return None;
    }
    let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let (mut last, mut off) = (0.0, 0.0f64);
    for q in &p[1..] {
        let d = sub(*q, a);
        let x = d[0] * u[0] + d[1] * u[1];
        if x < last - 1e-12 {
            return None;
        }
        last = x;
        off = off.max((d[1] * u[0] - d[0] * u[1]).abs());
    }
    Some(off)
}

/// The bound of the cubic `s` from the run `p` when its place `us[i]` stands for the point `i` (rising, from 0 to 1). Between two of
/// them the cubic and the straight segment are compared at the same parameter: their difference is a cubic itself, whose control points
/// are those of the piece less those of the segment, and the two in the middle weigh at most ¾ together.
fn cubic_bound(p: &[Pt], s: &Seg, us: &[f64]) -> f64 {
    let (mut from, mut rest, mut at) = (p[0], *s, 0.0);
    let mut off = 0.0f64;
    for i in 1..p.len() {
        let piece = if i + 1 == p.len() {
            rest
        } else {
            let t = ((us[i] - at) / (1.0 - at)).clamp(0.0, 1.0);
            let (piece, after) = split_seg(from, &rest, t);
            rest = after;
            at = us[i];
            piece
        };
        let Seg::Cubic { c1, c2, to } = piece else {
            return f64::INFINITY;
        };
        let on = |t: f64| {
            let (a, b) = (p[i - 1], p[i]);
            [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
        };
        let ends = dist(from, p[i - 1]).max(dist(to, p[i]));
        let middle = dist(c1, on(1.0 / 3.0)).max(dist(c2, on(2.0 / 3.0)));
        off = off.max(ends.max(0.25 * ends + 0.75 * middle));
        from = to;
    }
    off
}

/// The cubic along `p` with the end directions `d0` and `d3`, when it stays within `tol`.
fn cubic_along(p: &[Pt], d0: Pt, d3: Pt, tol: f64) -> Option<(Seg, f64)> {
    let (a, b) = (*p.first()?, *p.last()?);
    let mut us = Vec::with_capacity(p.len());
    let mut total = 0.0;
    us.push(0.0);
    for w in p.windows(2) {
        total += dist(w[0], w[1]);
        us.push(total);
    }
    us.iter_mut().for_each(|u| *u /= total);
    let inner = 1..p.len() - 1;
    let mut best: Option<(Seg, f64)> = None;
    for _ in 0..ROUNDS {
        let (x, y) = handle_lengths(
            [a, b],
            [d0, d3],
            total * 1e-3,
            &p[inner.clone()],
            &us[inner.clone()],
        );
        let s = Seg::Cubic {
            c1: [a[0] + x * d0[0], a[1] + x * d0[1]],
            c2: [b[0] - y * d3[0], b[1] - y * d3[1]],
            to: b,
        };
        if !(x.is_finite() && y.is_finite()) || x.max(y) > 2.0 * total {
            break;
        }
        for i in inner.clone() {
            us[i] = nearer(a, &s, p[i], us[i]);
        }
        if us.windows(2).any(|w| w[1] <= w[0]) {
            break;
        }
        let off = cubic_bound(p, &s, &us);
        if best.is_none_or(|b| off < b.1) {
            best = Some((s, off));
        }
    }
    best.filter(|b| b.1 <= tol && allowed(a, &b.0))
}

/// The direction of the path at each point: that of the circle through it and its neighbours. At a corner, an end or a side the
/// direction of the segment on the side asked for.
struct Directions<'a> {
    p: &'a [Pt],
    turns: &'a [f64],
    sides: &'a [bool],
    closed: bool,
}

impl Directions<'_> {
    fn unit(a: Pt, b: Pt) -> Pt {
        let l = dist(a, b).max(f64::MIN_POSITIVE);
        [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
    }

    /// At point `i`, for the piece that starts there (`after`) or ends there.
    fn at(&self, i: usize, after: bool) -> Pt {
        let (p, last) = (self.p, self.p.len() - 1);
        let wrap = self.closed && (i == 0 || i == last);
        let before = match i {
            0 if wrap => Some(last - 1),
            0 => None,
            i => Some(i - 1),
        };
        let next = match i {
            i if i == last && wrap => Some(0),
            i if i == last => None,
            i => Some(i),
        };
        let seg = |i: usize| Self::unit(p[i], p[i + 1]);
        match (before, next) {
            (Some(b), Some(n)) if !is_corner(self.turns[i]) => {
                // a straight side says the direction it is left in
                match (self.sides[b], self.sides[n]) {
                    (true, false) => return seg(b),
                    (false, true) => return seg(n),
                    _ => {}
                }
                let (u, v) = (seg(b), seg(n));
                let (lu, lv) = (dist(p[b], p[b + 1]), dist(p[n], p[n + 1]));
                let d = [u[0] * lv + v[0] * lu, u[1] * lv + v[1] * lu];
                Self::unit([0.0, 0.0], d)
            }
            (Some(b), Some(n)) => seg(if after { n } else { b }),
            (Some(b), None) => seg(b),
            (None, Some(n)) => seg(n),
            (None, None) => [1.0, 0.0],
        }
    }
}

/// The longest run from `i`, not past `end`, that `fits`: found by doubling and halving, so a run a longer one of which fits can be
/// missed, never one taken that does not.
fn longest<T>(
    i: usize,
    end: usize,
    least: usize,
    fits: impl Fn(usize) -> Option<T>,
) -> Option<(usize, T)> {
    if i + least > end {
        return None;
    }
    let mut good = (i + least, fits(i + least)?);
    let mut bad = end + 1;
    let mut step = least;
    while good.0 < end && bad > end {
        let j = (good.0 + step).min(end);
        match fits(j) {
            Some(v) => good = (j, v),
            None => bad = j,
        }
        step *= 2;
    }
    while bad > good.0 + 1 && bad <= end {
        let j = good.0 + (bad - good.0) / 2;
        match fits(j) {
            Some(v) => good = (j, v),
            None => bad = j,
        }
    }
    Some(good)
}

/// The path `p` as lines, arcs and cubics, a closed one with its first point repeated; `None` when it is only lines.
fn pieces(p: &[Pt], closed: bool, tol: f64) -> Option<Recognised> {
    let last = p.len() - 1;
    let turns = turns(p, closed);
    let sides: Vec<bool> = (0..last).map(|i| is_side(p, &turns, i, tol)).collect();
    let along = Directions {
        p,
        turns: &turns,
        sides: &sides,
        closed,
    };
    let mut c = Contour::new(p[0]);
    let (mut i, mut off, mut curved) = (0, 0.0f64, false);
    // the ends of the runs: corners, and either end of a straight side
    let ends: Vec<usize> = (1..=last)
        .filter(|&j| j == last || is_corner(turns[j]) || sides[j] || sides[j - 1])
        .collect();
    let mut k = 0;
    while i < last {
        while ends[k] <= i {
            k += 1;
        }
        let end = ends[k];
        let line = longest(i, end, 1, |j| {
            line_bound(&p[i..=j]).filter(|o| *o <= STRAIGHT_MM)
        });
        let line = line.unwrap_or((i + 1, 0.0));
        let arc = longest(i, end, FEWEST, |j| arc_through(&p[i..=j], tol));
        let arc = arc.filter(|a| a.0 > line.0);
        let d0 = along.at(i, true);
        // where an arc goes on to the end of the run there is nothing better
        let cubic = if arc.as_ref().is_some_and(|a| a.0 == end) || line.0 == end {
            None
        } else {
            longest(i, end, FEWEST, |j| {
                cubic_along(&p[i..=j], d0, along.at(j, false), tol)
            })
        };
        let cubic = cubic.filter(|c| c.0 > line.0);
        let (j, (seg, o)) = match (arc, cubic) {
            (Some(a), Some(c)) if 2 * (a.0 - i) < c.0 - i => c,
            (Some(a), _) => a,
            (None, Some(c)) => c,
            (None, None) => (line.0, (Seg::Line { to: p[line.0] }, line.1)),
        };
        curved |= !matches!(seg, Seg::Line { .. });
        off = off.max(o);
        c.push(seg);
        i = j;
    }
    c.closed = closed;
    curved.then_some(Recognised {
        contour: c,
        deviation: off,
    })
}

#[cfg(test)]
mod tests;
