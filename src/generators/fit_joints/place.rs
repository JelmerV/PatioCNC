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
use crate::model::{LoopData, Points};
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

/// How far (µm, each coordinate) the polylines of a set may be from its curves, each kind in its own place. A move is rounded to whole µm
/// for a polyline and not for a curve, so they come apart by up to half a µm with every move of the set.
const APART: f64 = 100.0;

/// How far (µm, each coordinate) a point may be from where the place of another member puts it: the two kinds apart, and the turn of
/// a small shape seen from afar.
const ROUGH: f64 = APART + 2.0 * FINE;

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
    pub(super) fn put(&self, l: &LoopData) -> Points {
        let mut pts = l.pts.clone();
        for c in pts.moving().as_chunks_mut::<2>().0 {
            *c = (self.place(c.map(|v| v as f64))).map(|v| v.round() as i64);
        }
        if self.reversed {
            pts.reverse();
        }
        pts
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

/// How the points of a closed member list those of the shape the set made last time: from `first` on, one after the other or `back`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Listing {
    first: usize,
    pub(super) back: bool,
}

impl Listing {
    /// How the moves of a whole set leave them: a mirrored polyline lists its points from the last back to the first, a mirrored curve
    /// keeps its first node.
    fn usual(member: &LoopData, mirrored: bool, n: usize) -> Self {
        let first = if mirrored && !member.is_native() {
            n - 1
        } else {
            0
        };
        Listing {
            first,
            back: mirrored,
        }
    }

    /// Where the member lists point `k` of `n`.
    pub(super) fn at(self, k: usize, n: usize) -> usize {
        match self.back {
            false => (self.first + k) % n,
            true => (self.first + n - k) % n,
        }
    }

    /// How `now` lists the points `last` that `f` puts nearest to it, all within `most` µm. A plate that is its own mirror image looks
    /// the same when it is mirrored about its own middle, and then lists them from elsewhere.
    fn found(last: &[[f64; 2]], now: &[[f64; 2]], f: &Frame, most: f64) -> Option<Self> {
        let n = now.len();
        let last: Vec<[f64; 2]> = last.iter().map(|p| f.place(*p)).collect();
        let off = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
        let begins = (0..n).filter(|&k| last.first().is_some_and(|p| off(*p, now[k]) <= most));
        let all = begins.flat_map(|first| [false, true].map(|back| Listing { first, back }));
        let farthest = |l: Listing| {
            let each = last
                .iter()
                .enumerate()
                .map(|(k, p)| off(*p, now[l.at(k, n)]));
            each.fold(0.0, f64::max)
        };
        let all = all.map(|l| (l, farthest(l))).filter(|x| x.1 <= most);
        all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }
}

/// A shape the set made last time and the member it is now, µm: their points, and of a curve shape its nodes with those of the curve
/// that the last outline made, when that is a rectangle or of straight lines.
struct Member<'a> {
    now: &'a LoopData,
    points: [Vec<[f64; 2]>; 2],
    nodes: Option<[Vec<[f64; 2]>; 2]>,
}

impl<'a> Member<'a> {
    /// `None` when the member has another number of points.
    fn new(last: &LoopData, now: &'a LoopData) -> Option<Self> {
        let same = last.pts.len() == now.pts.len() && !now.pts.is_empty();
        let of = |l: &LoopData| -> Option<Vec<[f64; 2]>> {
            let (points, rest) = l.pts.as_chunks::<2>();
            let points = points.iter().map(|p| p.map(|v| v as f64)).collect();
            rest.is_empty().then_some(points)
        };
        let ends = || {
            let ends = [nodes(&outline::remade(now, last)?)?, nodes(now)?];
            (ends[0].len() == ends[1].len()).then_some(ends)
        };
        Some(Self {
            now,
            points: same.then(|| Some([of(last)?, of(now)?])).flatten()?,
            nodes: ends(),
        })
    }

    fn usual(&self, mirrored: bool) -> Listing {
        Listing::usual(self.now, mirrored, self.points[1].len())
    }

    fn pairs(&self, listing: Listing) -> impl Iterator<Item = Pair> + '_ {
        let ([last, now], n) = (&self.points, self.points[1].len());
        let pair = move |(k, p): (usize, &[f64; 2])| (*p, now[listing.at(k, n)]);
        last.iter().enumerate().map(pair)
    }

    /// [`Member::pairs`] of the nodes. `about`: where the set stands about, when the points are not listed as they usually are.
    fn node_pairs(&self, mirrored: bool, about: Option<&Frame>) -> Option<Vec<Pair>> {
        let [last, now] = self.nodes.as_ref()?;
        let n = now.len();
        let listing = match about {
            None => Listing::usual(self.now, mirrored, n),
            Some(f) => Listing::found(last, now, f, ROUGH)?,
        };
        let pair = |(k, p): (usize, &[f64; 2])| (*p, now[listing.at(k, n)]);
        Some(last.iter().enumerate().map(pair).collect())
    }
}

/// The nodes (µm) of a closed curve shape.
fn nodes(l: &LoopData) -> Option<Vec<[f64; 2]>> {
    let c = l.native().map(|n| n.contour()).filter(|c| c.closed)?;
    let ends = c.segs.iter().map(|s| s.to());
    let all = std::iter::once(c.start).chain(ends);
    let um = |p: [f64; 2]| p.map(|v| v * S);
    Some(all.take(c.segs.len()).map(um).collect())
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
/// same order), and how each member lists its points: a move and a turn with the points in order, or a mirror with them reversed
/// (`shapes::mirror_x` keeps a closed shape running the same way round). Every point must then lie within [`FINE`]. When that is not so,
/// a member can lie where it did with its points listed otherwise ([`Listing::found`]): the place of one that lists them as usual tells.
/// `None`: the set was changed since.
pub(super) fn locate(last: &[LoopData], now: &[&LoopData]) -> Option<(Frame, Vec<Listing>)> {
    if last.len() != now.len() {
        return None;
    }
    let members = last.iter().zip(now).map(|(a, b)| Member::new(a, b));
    let members: Vec<Member> = members.collect::<Option<_>>()?;
    for mirrored in [false, true] {
        let usual: Vec<Listing> = members.iter().map(|m| m.usual(mirrored)).collect();
        if let Some(f) = frame(&members, &usual, mirrored, None) {
            return Some((f, usual));
        }
        for m in &members {
            let own: Vec<Pair> = m.pairs(m.usual(mirrored)).collect();
            let Some(turn) = turn_of(&own, mirrored) else {
                continue;
            };
            let turn = rounded_quarter([&own, &[]], turn, mirrored).unwrap_or(turn);
            let about = Frame::shifted(turn, mirrored, &own);
            if !about.lays(&own, FINE) {
                continue;
            }
            let listed = |m: &Member| Listing::found(&m.points[0], &m.points[1], &about, ROUGH);
            let Some(listed) = members.iter().map(listed).collect::<Option<Vec<_>>>() else {
                continue;
            };
            if let Some(f) = frame(&members, &listed, mirrored, Some(&about)) {
                return Some((f, listed));
            }
        }
    }
    None
}

/// The frame that lays the last shape of every member onto it, its points listed as `listed` says.
fn frame(
    members: &[Member],
    listed: &[Listing],
    mirrored: bool,
    about: Option<&Frame>,
) -> Option<Frame> {
    let (mut curves, mut lines, mut exact) = (vec![], vec![], vec![]);
    for (m, l) in members.iter().zip(listed) {
        if m.now.is_native() {
            curves.extend(m.pairs(*l));
            exact.extend(m.node_pairs(mirrored, about));
        } else {
            lines.extend(m.pairs(*l));
        }
    }
    let all: Vec<Pair> = curves.iter().chain(&lines).copied().collect();
    let whole = exact_frame(&exact, mirrored);
    let of = |ps: &[Pair], fits: &dyn Fn(&Frame) -> bool| {
        let turn = turn_of(ps, mirrored)?;
        let known = (!curves.is_empty())
            .then(|| {
                rounded_quarter([&curves, &lines], turn, mirrored)
                    .or_else(|| turn_of_side(&exact, mirrored))
            })
            .flatten();
        let turns = whole.map(|f| [f.c, f.s]).into_iter().chain(known);
        let shifted = |t| Frame::shifted(t, mirrored, ps);
        let frames = whole.into_iter().chain(turns.chain([turn]).map(shifted));
        frames.into_iter().find(fits)
    };
    // the curves went where they were moved to; the polylines, which stay on whole µm, are put back with them
    let apart = |f: &Frame| {
        let own = Frame::shifted([f.c, f.s], mirrored, &lines);
        let off = |k: usize| (own.t[k] - f.t[k]).abs();
        f.lays(&curves, FINE) && own.lays(&lines, FINE) && off(0).max(off(1)) <= APART
    };
    of(&all, &|f| f.lays(&all, FINE)).or_else(|| {
        let both = !curves.is_empty() && !lines.is_empty();
        both.then(|| of(&curves, &apart)).flatten()
    })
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
