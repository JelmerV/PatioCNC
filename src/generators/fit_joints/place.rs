//! Where a fitted set stands: the turn, mirror and shift that lay the shapes of its last fit onto its members. The project does not say
//! how a set was moved, so this is found from the shapes themselves.
//!
//! Points are whole µm, so a turn found from them is off by some 1e-8 to 1e-6 rad. That is nothing to a polyline, but laid on a curve
//! shape it stays in its record: a rectangle would not be upright any more. So a set with curve shapes takes what is exact first:
//!
//! 1. A curve shape whose outline is that of the last fit, moved: its nodes give the turn and the shift.
//! 2. The nearest quarter turn, when the rounding of the points explains all there is between it and them ([`rounded_quarter`]).
//! 3. The turn of the longest side that lies along the design's axes, also of a shape drawn between whole µm.
//! 4. The turn nearest to all points. It is the only one for a set of polylines.
use super::outline;
use crate::model::LoopData;
use crate::shapes::S;

/// How a set stands: the turn, mirror and shift that lay the shapes it made last time onto its members, and whether each
/// member runs the other way round (as a mirror leaves it).
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub(super) mirror: bool,
    pub(super) reversed: bool,
    pub(super) c: f64,
    pub(super) s: f64,
    pub(super) t: [f64; 2],
}

/// How far (µm, each coordinate) a member's point may lie from where the frame puts the last shapes' point.
///
/// Every turn of the set by an angle that is not square rounds each coordinate to a whole µm, an error of up to half a µm
/// that adds up from turn to turn as a random walk: about 0.3 µm times the root of the number of turns, and over the
/// thousand coordinates of a design the worst one lies near four times that (6 µm after 30 turns, 11 µm after 100).
/// A refit puts every point back exactly, so only the turns since the last fit count. 12 µm takes about a hundred of
/// them; a change by hand smaller than that is far below any clearance a joint has (0.1 mm and up) and is not kept.
const FINE: f64 = 12.0;

/// How far (µm) a node may lie from where it belongs by the arithmetic of the moves alone.
const EXACT: f64 = 1e-4;

/// How far apart (µm, each coordinate) the shifts of the points of shapes moved together can be: the two points of a pair are each
/// within half a µm of where they belong.
const ROUNDED: f64 = 2.0;

type Pair = ([f64; 2], [f64; 2]);

impl Frame {
    fn place(&self, q: [f64; 2]) -> [f64; 2] {
        let x = if self.mirror { -q[0] } else { q[0] };
        [
            self.c * x - self.s * q[1] + self.t[0],
            self.s * x + self.c * q[1] + self.t[1],
        ]
    }

    /// Whether the frame keeps lines parallel to the axes parallel to them (no turn, or quarter turns).
    pub(super) fn square(&self) -> bool {
        self.c.abs() < 1e-9 || self.s.abs() < 1e-9
    }

    /// `l` (in the design's frame) put where the set stands, its points in the order the members have.
    pub(super) fn put(&self, l: &LoopData) -> Vec<i64> {
        let mut v: Vec<[i64; 2]> = l
            .pts
            .chunks_exact(2)
            .map(|c| {
                let p = self.place([c[0] as f64, c[1] as f64]);
                [p[0].round() as i64, p[1].round() as i64]
            })
            .collect();
        if self.reversed {
            v.reverse();
        }
        v.into_iter().flatten().collect()
    }

    /// The frame with the turn `(c, s)` whose shift is the mean one of `ps`.
    fn shifted([c, s]: [f64; 2], mirrored: bool, ps: &[Pair]) -> Self {
        let mut f = Self {
            mirror: mirrored,
            reversed: mirrored,
            c,
            s,
            t: [0.0; 2],
        };
        let n = ps.len() as f64;
        let (ma, mb) = ps.iter().fold(([0.0; 2], [0.0; 2]), |(ma, mb), (a, b)| {
            let mean = |m: [f64; 2], p: &[f64; 2]| [m[0] + p[0] / n, m[1] + p[1] / n];
            (mean(ma, a), mean(mb, b))
        });
        f.t = f.shift_to(ma, mb);
        f
    }

    /// The shift that brings `a` to `b` under this turn.
    fn shift_to(&self, a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
        let p = Self {
            t: [0.0; 2],
            ..*self
        }
        .place(a);
        [b[0] - p[0], b[1] - p[1]]
    }

    /// Whether it lays every pair's first point within `most` (each coordinate) of the second.
    fn lays(&self, ps: &[Pair], most: f64) -> bool {
        ps.iter().all(|(a, b)| {
            let p = self.place(*a);
            (p[0] - b[0]).abs() <= most && (p[1] - b[1]).abs() <= most
        })
    }
}

/// The pairs (last shape's point, member's point), µm; `None` when a member has another number of points.
fn pairs(a: &LoopData, b: &LoopData, reversed: bool) -> Option<Vec<Pair>> {
    if a.pts.len() != b.pts.len() || !a.pts.len().is_multiple_of(2) {
        return None;
    }
    let n = a.pts.len() / 2;
    let pair = |k: usize| {
        let j = outline::point_on(b, reversed, n, k);
        (
            [a.pts[2 * k] as f64, a.pts[2 * k + 1] as f64],
            [b.pts[2 * j] as f64, b.pts[2 * j + 1] as f64],
        )
    };
    Some((0..n).map(pair).collect())
}

/// The nodes (µm) of a closed curve shape.
fn nodes(l: &LoopData) -> Option<Vec<[f64; 2]>> {
    let c = l.native().map(|n| n.contour()).filter(|c| c.closed)?;
    let ends = c.segs.iter().map(|s| s.to());
    let all = std::iter::once(c.start).chain(ends);
    let um = |p: [f64; 2]| p.map(|v| v * S);
    Some(all.take(c.segs.len()).map(um).collect())
}

/// [`pairs`] of the nodes of a curve shape and of the curve its last outline `a` made, when that is a rectangle or of straight lines.
fn node_pairs(a: &LoopData, b: &LoopData, reversed: bool) -> Option<Vec<Pair>> {
    let (from, to) = (nodes(&outline::remade(b, a)?)?, nodes(b)?);
    let n = from.len();
    let j = |k: usize| outline::point_on(b, reversed, n, k);
    (n == to.len()).then(|| (0..n).map(|k| (from[k], to[j(k)])).collect())
}

/// The turn (cosine and sine) that lays the pairs' first points nearest to the second ones, about their means.
fn turn_of(ps: &[Pair], mirrored: bool) -> Option<[f64; 2]> {
    let n = ps.len() as f64;
    let flip = |q: [f64; 2]| if mirrored { [-q[0], q[1]] } else { q };
    let (mut ma, mut mb) = ([0.0; 2], [0.0; 2]);
    for (a, b) in ps {
        let a = flip(*a);
        ma = [ma[0] + a[0] / n, ma[1] + a[1] / n];
        mb = [mb[0] + b[0] / n, mb[1] + b[1] / n];
    }
    let (mut dot, mut cross) = (0.0, 0.0);
    for (a, b) in ps {
        let a = flip(*a);
        let (a, b) = ([a[0] - ma[0], a[1] - ma[1]], [b[0] - mb[0], b[1] - mb[1]]);
        dot += a[0] * b[0] + a[1] * b[1];
        cross += a[0] * b[1] - a[1] * b[0];
    }
    let h = dot.hypot(cross);
    (h > 0.0).then(|| [snap(dot / h), snap(cross / h)])
}

/// The quarter turn nearest to a turn.
fn quarter([c, s]: [f64; 2]) -> [f64; 2] {
    if c.abs() >= s.abs() {
        [c.signum(), 0.0]
    } else {
        [0.0, s.signum()]
    }
}

/// The frame a curve shape shows exactly: its nodes are those of its last outline, moved. Of several the largest shape says it.
fn exact_frame(shapes: &[Vec<Pair>], mirrored: bool) -> Option<Frame> {
    let size = |ps: &[Pair]| {
        let far = |(a, _): &Pair| (a[0] - ps[0].0[0]).hypot(a[1] - ps[0].0[1]);
        ps.iter().map(far).fold(0.0, f64::max)
    };
    let found = shapes.iter().filter_map(|ps| {
        let turn = turn_of(ps, mirrored)?;
        let turns = [quarter(turn), turn].into_iter();
        let frames = turns.map(|t| {
            // from one node, which is exact: a mean over all would add a rounding with every fit
            let f = Frame::shifted(t, mirrored, ps);
            let t = ps.first().map_or(f.t, |(a, b)| f.shift_to(*a, *b));
            Frame { t, ..f }
        });
        let f = frames.into_iter().find(|f| f.lays(ps, EXACT))?;
        Some((size(ps), f))
    });
    found.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, f)| f)
}

/// The turn of the longest side of a curve shape that lay along the axes in the design.
fn turn_of_side(shapes: &[Vec<Pair>], mirrored: bool) -> Option<[f64; 2]> {
    let sides = shapes.iter().flat_map(|ps| {
        let next = ps.iter().cycle().skip(1);
        ps.iter().zip(next).filter_map(|((a, b), (a1, b1))| {
            let u = [a1[0] - a[0], a1[1] - a[1]];
            let v = [b1[0] - b[0], b1[1] - b[1]];
            let upright = u[0].abs().min(u[1].abs()) <= EXACT;
            let length = v[0].hypot(v[1]);
            (upright && length > 1.0).then_some((length, u, v))
        })
    });
    let (length, u, v) = sides.max_by(|a, b| a.0.total_cmp(&b.0))?;
    let u = quarter([if mirrored { -u[0] } else { u[0] }, u[1]]);
    let turn = [
        (u[0] * v[0] + u[1] * v[1]) / length,
        (u[0] * v[1] - u[1] * v[0]) / length,
    ];
    let off = turn[0].abs().min(turn[1].abs()) * length;
    Some(if off <= EXACT { quarter(turn) } else { turn })
}

/// The quarter turn nearest to `turn`, when the points say no more than that. The curve shapes of a set keep their place to each other
/// however often the set is moved, and so do its polylines, whose moves are in whole µm: under the right turn the points of each kind
/// are all shifted alike but for their own rounding. A turn that is really there shows when it moves the ends of either kind apart by
/// more. The two kinds may be shifted against each other, which looks like a turn when they are put together.
fn rounded_quarter(kinds: [&[Pair]; 2], turn: [f64; 2], mirrored: bool) -> Option<[f64; 2]> {
    let q = quarter(turn);
    let alike = |ps: &[Pair]| {
        let f = Frame::shifted(q, mirrored, ps);
        let shifts = || {
            ps.iter().map(|(a, b)| {
                let p = f.place(*a);
                [b[0] - p[0], b[1] - p[1]]
            })
        };
        (0..2).all(|axis| {
            let low = shifts().map(|d| d[axis]).fold(f64::INFINITY, f64::min);
            let high = shifts().map(|d| d[axis]).fold(f64::NEG_INFINITY, f64::max);
            ps.is_empty() || high - low <= ROUNDED + EXACT
        })
    };
    kinds.into_iter().all(alike).then_some(q)
}

/// The frame that lays `last` (the shapes the set made last time, in the design's frame) onto `now` (its members, in the
/// same order): a move and a turn with the points in order, or a mirror with them reversed (`shapes::mirror_x` keeps a
/// closed shape running the same way round). Every point must then lie within [`FINE`]. `None`: the set was changed since.
pub(super) fn locate(last: &[LoopData], now: &[&LoopData]) -> Option<Frame> {
    if last.len() != now.len() {
        return None;
    }
    for mirrored in [false, true] {
        let (mut curves, mut lines, mut exact) = (vec![], vec![], vec![]);
        for (a, b) in last.iter().zip(now) {
            let ps = pairs(a, b, mirrored)?;
            if b.is_native() {
                curves.extend(ps);
                exact.extend(node_pairs(a, b, mirrored));
            } else {
                lines.extend(ps);
            }
        }
        let all: Vec<Pair> = curves.iter().chain(&lines).copied().collect();
        if all.len() < 2 {
            return None;
        }
        let Some(turn) = turn_of(&all, mirrored) else {
            continue;
        };
        let known = (!curves.is_empty())
            .then(|| {
                rounded_quarter([&curves, &lines], turn, mirrored)
                    .or_else(|| turn_of_side(&exact, mirrored))
            })
            .flatten();
        let whole = exact_frame(&exact, mirrored);
        let turns = whole.map(|f| [f.c, f.s]).into_iter().chain(known);
        let shifted = |t| Frame::shifted(t, mirrored, &all);
        let frames = whole
            .into_iter()
            .chain(turns.chain([turn]).map(shifted))
            .find(|f| f.lays(&all, FINE));
        if frames.is_some() {
            return frames;
        }
    }
    None
}

/// `v` as 0, 1 or -1 when it is that within rounding.
fn snap(v: f64) -> f64 {
    for x in [0.0, 1.0, -1.0] {
        if (v - x).abs() < 1e-12 {
            return x;
        }
    }
    v
}

#[cfg(test)]
mod tests;
