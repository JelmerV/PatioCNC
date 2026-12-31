//! What an outline has in common with the one its maker made in its place from other settings, as rules 4 to 6 of contract 7 say it.
use super::judge::Shared;
use super::seen::{far, Line, Seen, P};
use patiocnc_core::ids::ObjectId;
use std::collections::HashMap;

/// A polygon or star with other corners: only the first.
pub fn first_corner(_: &Seen, new: &Line) -> Vec<Shared> {
    vec![(new.clone(), vec![(0.0, 0.0)])]
}

/// Another outline: the same share of the way round from the first node, whichever way that runs.
pub fn round(_: &Seen, new: &Line) -> Vec<Shared> {
    let back = new.reversed();
    let first = back.node(back.nodes.len() - 1).1;
    vec![(new.clone(), vec![(0.0, 0.0)]), (back, vec![(0.0, first)])]
}

/// A plate: with as many points all of them, in order, and otherwise those of each side that has as many and where the others begin. As
/// many points that turn the other way somewhere are those of another form: a rounded corner has no fingers.
pub fn plate(old: &Seen, new: &Line) -> Vec<Shared> {
    let old = &old.line;
    let new = match old.area() * new.area() < 0.0 {
        true => new.reversed(),
        false => new.clone(),
    };
    let n = old.nodes.len();
    if n == new.nodes.len() && (0..n).any(|by| alike(old, &new, (0, by), 0..n)) {
        return vec![];
    }
    let (dir, sign) = (way(old), old.area().signum());
    let (was, now) = (corners(old, dir, sign), corners(&new, dir, sign));
    // (a corner that is cut out or round can have two points in the middle, and each will do)
    let one = |up: u32| {
        let of = |v: [[usize; 2]; 4], from: usize| {
            let mut k = from;
            v.map(|c| {
                k += 1;
                c[(up >> (k - 1)) as usize & 1]
            })
        };
        let (a, b) = (of(was, 0), of(now, 4));
        let two =
            |k: usize| k < 4 && was[k][0] != was[k][1] || k > 3 && now[k - 4][0] != now[k - 4][1];
        let other = (0..8).all(|k| up >> k & 1 == 0 || two(k));
        other.then(|| (new.clone(), sides(old, &new, a, b)))
    };
    (0..256).filter_map(one).collect()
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
            let all = (n == m).then(|| (line.clone(), all));
            [Some((line.clone(), vec![pair(0)])), all]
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

/// The point in the middle of each corner of a plate whose long edges run in `dir`, or the two there.
fn corners(l: &Line, [c, s]: P, sign: f64) -> [[usize; 2]; 4] {
    let n = l.nodes.len();
    [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|to| {
        let far = |i: usize| {
            let p = l.node(i).0;
            let q = [p[0] * c + p[1] * s, sign * (p[1] * c - p[0] * s)];
            q[0] * to[0] + q[1] * to[1]
        };
        let most = (0..n).map(far).fold(f64::NEG_INFINITY, f64::max);
        let there = |i: &usize| far(*i) > most - 0.0025;
        let all: Vec<usize> = (0..n).filter(there).collect();
        // a corner that is cut out can be where the list begins
        let (first, long) = match all.windows(2).find(|w| w[1] - w[0] > n / 2) {
            Some(w) => (w[1], w[0] + n - w[1]),
            None => (all[0], all[all.len() - 1] - all[0]),
        };
        [long / 2, long.div_ceil(2)].map(|k| (first + k) % n)
    })
}

/// Whether the outlines never turn opposite ways at the points `at` after the points `from` of each.
fn alike(old: &Line, new: &Line, from: (usize, usize), mut at: std::ops::Range<usize>) -> bool {
    let turn = |l: &Line, i: usize| {
        let n = l.nodes.len();
        let [a, b, c] = [i + n - 1, i, i + 1].map(|k| l.node(k % n).0);
        let t = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        // (of points that are rounded to 0.001 mm)
        if t.abs() < 1e-6 {
            0.0
        } else {
            t.signum()
        }
    };
    at.all(|i| turn(old, from.0 + i) * turn(new, from.1 + i) >= 0.0)
}

/// The points of the sides that have as many, and where the others begin, with the corners `a` of the old plate and `b` of the new one.
fn sides(old: &Line, new: &Line, a: [usize; 4], b: [usize; 4]) -> Vec<(f64, f64)> {
    let (n, m) = (old.nodes.len(), new.nodes.len());
    let mut pairs = vec![];
    for k in 0..4 {
        let long = |v: [usize; 4], n: usize| (v[(k + 1) % 4] + n - v[k]) % n;
        let as_many = long(a, n) == long(b, m);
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
