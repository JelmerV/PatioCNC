//! What an outline has in common with the one its maker made in its place from other settings, as rules 4 to 6 of contract 7 say it.
use super::judge::Shared;
use super::seen::{far, Line, Seen, P};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::{Generated, LoopData, ProjectData, ShapeGroup};
use std::collections::HashMap;

/// A polygon or star with other corners: only the first.
pub fn first_corner(_: &Seen, new: &Line) -> Vec<Shared> {
    vec![(new.clone(), vec![(0.0, 0.0)], 0.0)]
}

/// Another outline: the same share of the way round from the first node, whichever way that runs.
pub fn round(_: &Seen, new: &Line) -> Vec<Shared> {
    let back = new.reversed();
    let first = back.node(back.nodes.len() - 1).1;
    vec![
        (new.clone(), vec![(0.0, 0.0)], 0.0),
        (back, vec![(0.0, first)], 0.0),
    ]
}

/// How deep (mm) the fingers of each plate of a box or with finger joints go in from the box round it. Other shapes have none.
fn fingers(d: &ProjectData) -> HashMap<ObjectId, f64> {
    let in_boxes = |g: &ShapeGroup| -> Vec<(ObjectId, f64)> {
        match &g.generated {
            Some(Generated::Box(b)) => b.plates.iter().map(|p| (p.outline, b.t)).collect(),
            _ => vec![],
        }
    };
    let joint = |l: &LoopData| Some((l.id, l.fj.as_ref()?.depth));
    let parts = d.parts.iter().map(|p| (&p.loops, &p.groups));
    let all = std::iter::once((&d.loops, &d.groups)).chain(parts);
    let of = |(loops, groups): (&Vec<LoopData>, &Vec<ShapeGroup>)| -> Vec<(ObjectId, f64)> {
        let boxes = groups.iter().flat_map(in_boxes);
        loops.iter().filter_map(joint).chain(boxes).collect()
    };
    all.flat_map(of).collect()
}

/// Plates that were cut again: the points of each side that has as many and where the others begin. As many points that turn the other
/// way somewhere are those of another form: a rounded corner has no fingers. Where a side begins the rectangle of the plate says and how
/// deep its fingers are in `before` and `after`. At a relief or a narrow finger the two plates can have no such point in common: a place
/// is then as near to its share as the fingers are deep.
///
/// A drag (`dragged`) can go through plates with other fingers, and then a side that has as many again is one with others.
pub fn plates(
    before: &ProjectData,
    after: &ProjectData,
    dragged: bool,
) -> impl Fn(&Seen, &Line) -> Vec<Shared> {
    let deep = [before, after].map(fingers);
    move |old, new| {
        // (a plate that could not be cut again was let go of on the way, with a message: how deep its fingers are is not known)
        let let_go = deep[0].contains_key(&old.shape) && !deep[1].contains_key(&old.shape);
        let deep = [0, 1].map(|k| deep[k].get(&old.shape).copied().unwrap_or(0.0));
        let old = &old.line;
        let new = match old.area() * new.area() < 0.0 {
            true => new.reversed(),
            false => new.clone(),
        };
        let (dir, sign) = (way(old), old.area().signum());
        // (fingers that are cut into a plate now are in the rectangle it was)
        let whole = (deep[0] == 0.0 && deep[1] > 0.0).then(|| ends(old, dir, sign));
        let was = corners(old, dir, sign, ends(old, dir, sign), deep[0]);
        let to = whole.unwrap_or_else(|| ends(&new, dir, sign));
        let now = corners(&new, dir, sign, to, deep[1]);
        // (where a corner is cut out its side begins at one of its points, and each will do: the same one of both, if both have it)
        let mut all: Vec<Vec<(usize, usize)>> = vec![vec![]];
        let mut tol = if let_go { f64::INFINITY } else { 0.0 };
        for (was, now) in was.iter().zip(&now) {
            let pairs = || was.iter().flat_map(|a| now.iter().map(move |b| (a, b)));
            let known = |c: &[Corner]| c[0].0.is_some();
            let same = pairs().any(|(a, b)| a.0 == b.0 && a.0.is_some());
            // (a drag can go through plates that have less in common)
            let same = same && !(dragged && deep[0] != deep[1]);
            if !known(now) || !known(was) || (!same && deep[0] > 0.0) {
                tol = f64::max(tol, deep[0] + deep[1]);
            }
            let fits = pairs().filter(|(a, b)| !same || deep[0] == 0.0 || a.0 == b.0);
            let fits: Vec<(usize, usize)> = fits.map(|(a, b)| (a.1, b.1)).collect();
            let more = |v: &Vec<(usize, usize)>| -> Vec<Vec<(usize, usize)>> {
                let with = |x: &(usize, usize)| v.iter().copied().chain([*x]).collect();
                fits.iter().map(with).collect()
            };
            all = all.iter().flat_map(more).collect();
        }
        let others = if dragged { 16 } else { 1 };
        let one = |v: Vec<(usize, usize)>| {
            let (a, b) = ([0, 1, 2, 3].map(|k| v[k].0), [0, 1, 2, 3].map(|k| v[k].1));
            let of = |o| [0, 1, 2, 3].map(|k| o >> k & 1 == 1);
            let all = (0..others).map(|o| sides(old, &new, a, b, of(o)));
            let mut all: Vec<Shared> = all.map(|s| (new.clone(), s, tol)).collect();
            all.dedup_by(|a, b| a.1 == b.1);
            all
        };
        all.into_iter().flat_map(one).collect()
    }
}

/// A set that is fitted again keeps its points, which the judge finds on its own.
pub fn fitted(_: &Seen, _: &Line) -> Vec<Shared> {
    vec![]
}

/// A node, and whether the outline runs the other way from there.
pub type First = (usize, bool);

/// How the letter `was` as its font makes it was drawn when it became `now`: which node its first one is, and whether it runs the other
/// way; more than one when it is the same from several. None when it has other nodes.
pub fn first_of(was: &Line, now: &Line) -> Option<Vec<First>> {
    let n = was.nodes.len();
    if now.nodes.len() != n || was.area() * now.area() <= 0.0 {
        return None;
    }
    let edge = |l: &Line, k: usize| {
        let (a, b) = (l.node(k % n).1, l.node((k + 1) % n).1);
        (b - a).rem_euclid(l.len()) / l.len()
    };
    let off = |(first, back): First| {
        let there = |k: usize| match back {
            true => edge(now, first + 2 * n - k - 1),
            false => edge(now, first + k),
        };
        let off = (0..n).map(|k| (edge(was, k) - there(k)).abs());
        off.fold(0.0, f64::max)
    };
    let all = (0..n).flat_map(|k| [(k, false), (k, true)]);
    let all: Vec<(First, f64)> = all.map(|x| (x, off(x))).collect();
    let best = all.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
    let same = all.iter().filter(|x| x.1 < best + 0.003);
    (best < 0.01).then(|| same.map(|x| x.0).collect())
}

/// The letters of a text that stay, each with where its first point is now: the share of the way round from there.
pub fn letters(first: HashMap<ObjectId, Vec<First>>) -> impl Fn(&Seen, &Line) -> Vec<Shared> {
    move |old, new| {
        let (n, m) = (old.line.nodes.len(), new.nodes.len());
        let one = |(k, back): First| {
            let (line, first) = match back {
                true => (new.reversed(), m - 1),
                false => (new.clone(), 0),
            };
            let pair = |i: usize| {
                let (s, t) = (old.line.node((k + i) % n).1, line.node((first + i) % m).1);
                (s, t)
            };
            let mut all: Vec<(f64, f64)> = (0..n).map(pair).collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            // (the same letter in another size has the same points)
            let all = (n == m).then(|| (line.clone(), all, 0.0));
            [Some((line.clone(), vec![pair(0)], 0.0)), all]
        };
        // a letter that was changed by hand does not say where that was
        let any = (0..n).flat_map(|k| [(k, false), (k, true)]);
        let firsts = match first.get(&old.shape) {
            Some(known) => known.clone(),
            None => any.collect(),
        };
        firsts.into_iter().flat_map(one).flatten().collect()
    }
}

/// Which way the long edges of `l` run, as the cosine and sine.
fn way(l: &Line) -> P {
    let n = l.pts.len();
    let edge = |k: usize| (l.pts[k], l.pts[(k + 1) % n]);
    let long = (0..n).max_by(|a, b| {
        let len = |k: usize| far(edge(k).0, edge(k).1);
        len(*a).total_cmp(&len(*b))
    });
    let (a, b) = edge(long.expect("an edge"));
    [(b[0] - a[0]) / far(a, b), (b[1] - a[1]) / far(a, b)]
}

/// Where `p` is along and across the plates whose long edges run in `dir`.
fn upright([c, s]: P, sign: f64, p: P) -> P {
    [p[0] * c + p[1] * s, sign * (p[1] * c - p[0] * s)]
}

/// Where the corners of a plate are, and which way is out there.
const OUT: [P; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

/// How far the plate `l` reaches at each corner.
fn ends(l: &Line, dir: P, sign: f64) -> [P; 4] {
    let at: Vec<P> = l.pts.iter().map(|p| upright(dir, sign, *p)).collect();
    let end = |to: f64, axis: usize| {
        let all = at.iter().map(|p| to * p[axis]);
        to * all.fold(f64::NEG_INFINITY, f64::max)
    };
    OUT.map(|to| [end(to[0], 0), end(to[1], 1)])
}

/// A point of a corner of a plate: how many times as far in as the fingers are deep, either way. None for the nearest points, where a
/// round corner or a relief has none of these.
type Corner = (Option<[i8; 2]>, usize);

/// The points at each corner of a plate with fingers as `deep` and the corners `ends`, whose long edges run in `dir`.
fn corners(l: &Line, dir: P, sign: f64, ends: [P; 4], deep: f64) -> [Vec<Corner>; 4] {
    // (two roundings; a relief can begin 0.01 mm beside such a point)
    const NEAR: f64 = 0.005;
    let n = l.nodes.len();
    let mut k = 0;
    OUT.map(|to| {
        // how far in from the corner
        let from = ends[k];
        k += 1;
        let off = |i: usize| {
            let p = upright(dir, sign, l.node(i).0);
            [0, 1].map(|k| (from[k] - p[k]) * to[k])
        };
        let kind = |v: f64| {
            [0, 1, -1]
                .into_iter()
                .find(|t| (v - f64::from(*t) * deep).abs() < NEAR)
        };
        let is = |i: usize| {
            let [u, v] = off(i).map(kind);
            Some((Some([u?, v?]), i))
        };
        let mut all: Vec<Corner> = (0..n).filter_map(is).collect();
        if all.is_empty() {
            let far = |i: &usize| off(*i).map(f64::abs).into_iter().fold(0.0, f64::max);
            let least = (0..n).map(|i| far(&i)).fold(f64::INFINITY, f64::min);
            // (both ends of an arc are as near)
            let near = (0..n).filter(|i| far(i) < least + NEAR);
            all.extend(near.map(|i| (None, i)));
        }
        all
    })
}

/// Whether the outlines never turn opposite ways at the points `at` after the points `from` of each.
fn alike(old: &Line, new: &Line, from: (usize, usize), mut at: std::ops::Range<usize>) -> bool {
    let turn = |l: &Line, i: usize| {
        let n = l.nodes.len();
        let [a, b, c] = [i + n - 1, i, i + 1].map(|k| l.node(k % n).0);
        let t = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        // (as far off the line as points that are rounded to 0.001 mm can be)
        if t.abs() <= 0.002 * far(a, c) {
            0.0
        } else {
            t.signum()
        }
    };
    at.all(|i| turn(old, from.0 + i) * turn(new, from.1 + i) >= 0.0)
}

/// The points of the sides that have as many, and where the others begin, with the corners `a` of the old plate and `b` of the new one.
/// `others`: which sides have other ones, though as many.
fn sides(
    old: &Line,
    new: &Line,
    a: [usize; 4],
    b: [usize; 4],
    others: [bool; 4],
) -> Vec<(f64, f64)> {
    let (n, m) = (old.nodes.len(), new.nodes.len());
    let mut pairs = vec![];
    for k in 0..4 {
        let long = |v: [usize; 4], n: usize| (v[(k + 1) % 4] + n - v[k]) % n;
        let as_many = long(a, n) == long(b, m) && !others[k];
        let same = match as_many && alike(old, new, (a[k], b[k]), 1..long(a, n)) {
            true => long(a, n),
            false => 1,
        };
        let pair = |i| (old.node((a[k] + i) % n).1, new.node((b[k] + i) % m).1);
        pairs.extend((0..same).map(pair));
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    pairs
}
