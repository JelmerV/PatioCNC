//! The order an operation visits its shapes in: the holes and parts inside a shape before the shape itself, and everything
//! else row by row across the sheet when that is about as short as the shortest route found, so a grid of parts is cut in a
//! way a person can follow.
//!
//! Positions only: what is cut at each place, and how deep, is the caller's (`runs` for contours and pockets, the drill, bore and
//! flute strategies for theirs). A place is always finished before the next one starts.
use super::geom::{dist2, inside_eo, S};
use super::oppath::{Cancel, GenError};
use crate::clip::{self, Path};

/// A sweep in rows (or columns) is taken when its travel between the places is at most this much more than the shortest route's...
const SWEEP_TRAVEL: f64 = 1.15;
/// ...and at most this much more once the way to the first place counts too. A sweep that starts at the far side of the sheet costs
/// that way once; on a few places that is most of the travel, on a grid it is little.
const SWEEP_TOTAL: f64 = 1.3;
/// Up to this many places the shortest route is improved by swaps (each round looks at every pair).
const IMPROVE_MAX: usize = 1500;
/// Up to this many places the nearest-first route is worked out (each step looks at every place left); more are swept in rows.
const NEAREST_MAX: usize = 20_000;
/// Rounds of swaps at most.
const ROUNDS: usize = 40;

/// Something to visit once.
pub(super) struct Place<'a> {
    /// Where the tool goes to it, and about where it leaves it, mm.
    at: [f64; 2],
    /// Its extent, mm: which row it is in goes by its middle.
    lo: [f64; 2],
    hi: [f64; 2],
    /// The closed outline whose inside has to be visited first, with its area; `None` for what holds nothing.
    outline: Option<(&'a Path, f64)>,
    /// The points that say whether it lies inside another outline (a few of its own, integer units).
    probe: Vec<clip::Pt>,
}

impl<'a> Place<'a> {
    /// A place with no inside: a hole to drill, an open line. `ends` are its two ends.
    pub(super) fn open(ends: [[f64; 2]; 2]) -> Self {
        let [a, b] = ends;
        Place {
            at: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
            lo: [a[0].min(b[0]), a[1].min(b[1])],
            hi: [a[0].max(b[0]), a[1].max(b[1])],
            outline: None,
            probe: ends
                .iter()
                .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
                .collect(),
        }
    }

    /// A hole at `at`.
    pub(super) fn point(at: [f64; 2]) -> Self {
        Self::open([at, at])
    }

    /// A contour that is entered at `at`. A closed one holds what lies inside it.
    pub(super) fn contour(path: &'a Path, closed: bool, at: [f64; 2]) -> Self {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in path {
            for a in 0..2 {
                lo[a] = lo[a].min(q[a] as f64 / S);
                hi[a] = hi[a].max(q[a] as f64 / S);
            }
        }
        if path.is_empty() {
            (lo, hi) = (at, at);
        }
        let step = path.len().div_ceil(16).max(1);
        Place {
            at,
            lo,
            hi,
            outline: (closed && path.len() > 2).then(|| (path, clip::area(path).abs())),
            probe: path.iter().step_by(step).copied().collect(),
        }
    }

    fn middle(&self) -> [f64; 2] {
        [
            (self.lo[0] + self.hi[0]) / 2.0,
            (self.lo[1] + self.hi[1]) / 2.0,
        ]
    }

    /// Whether a point is within its extent.
    pub(super) fn spans(&self, q: [f64; 2]) -> bool {
        (0..2).all(|a| self.lo[a] <= q[a] && q[a] <= self.hi[a])
    }

    /// Whether the extents of the two come within `d` mm of each other.
    pub(super) fn beside(&self, other: &Place, d: f64) -> bool {
        (0..2).all(|a| self.lo[a] <= other.hi[a] + d && other.lo[a] <= self.hi[a] + d)
    }

    /// Whether `other` lies inside this place's outline. Most of its points decide: one on a shared edge says nothing. Only a
    /// smaller shape can lie inside, so two places are never inside each other.
    fn holds(&self, other: &Place) -> bool {
        let Some((path, area)) = self.outline else {
            return false;
        };
        let e = 1.0 / S;
        if other.outline.is_some_and(|(_, a)| a >= area)
            || (0..2).any(|a| other.lo[a] < self.lo[a] - e || other.hi[a] > self.hi[a] + e)
        {
            return false;
        }
        let path = std::slice::from_ref(path);
        let inside = other
            .probe
            .iter()
            .filter(|q| inside_eo(path, q[0] as f64 / S, q[1] as f64 / S))
            .count();
        2 * inside > other.probe.len()
    }
}

/// The order to visit `places` in, starting from where the tool is. Everything inside a place comes before it, directly before it
/// where possible: a part's holes, then the part, then the next part.
pub(super) fn visit_order(
    places: &[Place],
    from: [f64; 2],
    cancel: &Cancel,
) -> Result<Vec<usize>, GenError> {
    let n = places.len();
    if n < 2 {
        return Ok((0..n).collect());
    }
    let mut inside: Vec<Vec<usize>> = vec![vec![]; n];
    // the smallest outline each place lies in
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let area = |i: usize| places[i].outline.map_or(0.0, |(_, a)| a);
    for i in 0..n {
        if places[i].outline.is_none() {
            continue;
        }
        cancel.check()?;
        for k in (0..n).filter(|&k| k != i) {
            if places[i].holds(&places[k]) {
                inside[i].push(k);
                if parent[k].is_none_or(|p| area(i) < area(p)) {
                    parent[k] = Some(i);
                }
            }
        }
    }
    let mut kids: Vec<Vec<usize>> = vec![vec![]; n];
    let mut roots = Vec::new();
    for k in 0..n {
        match parent[k] {
            Some(p) => kids[p].push(k),
            None => roots.push(k),
        }
    }
    let mut out = Vec::with_capacity(n);
    let mut done = vec![false; n];
    // what is still to do, the next last; `true` once what lies inside has been put before it
    let mut stack: Vec<(usize, bool)> = tour(places, &roots, from, None, cancel)?
        .into_iter()
        .rev()
        .map(|i| (i, false))
        .collect();
    let mut at = from;
    while let Some((i, opened)) = stack.pop() {
        if done[i] {
            continue;
        }
        if opened {
            done[i] = true;
            at = places[i].at;
            out.push(i);
            continue;
        }
        stack.push((i, true));
        // outlines that overlap can both hold a place that hangs under one of them only: it goes before either
        let rest: Vec<usize> = inside[i]
            .iter()
            .copied()
            .filter(|&k| !done[k] && parent[k] != Some(i) && !held_by_kid(&parent, k, i))
            .collect();
        stack.extend(rest.into_iter().map(|k| (k, false)));
        let mine: Vec<usize> = kids[i].iter().copied().filter(|&k| !done[k]).collect();
        let order = tour(places, &mine, at, Some(places[i].at), cancel)?;
        stack.extend(order.into_iter().rev().map(|k| (k, false)));
    }
    Ok(out)
}

/// Whether `k` hangs somewhere under `i`.
fn held_by_kid(parent: &[Option<usize>], k: usize, i: usize) -> bool {
    let mut p = parent[k];
    while let Some(q) = p {
        if q == i {
            return true;
        }
        p = parent[q];
    }
    false
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    dist2(a, b).sqrt()
}

/// The travel of a route: between its places (and on to `to`), and with the way to the first one.
fn travel(p: &[Place], route: &[usize], from: [f64; 2], to: Option<[f64; 2]>) -> (f64, f64) {
    let between: f64 = route
        .windows(2)
        .map(|w| dist(p[w[0]].at, p[w[1]].at))
        .sum::<f64>()
        + match (route.last(), to) {
            (Some(&l), Some(t)) => dist(p[l].at, t),
            _ => 0.0,
        };
    let first = route.first().map_or(0.0, |&f| dist(from, p[f].at));
    (between, first + between)
}

/// The route over `ids`, none of which holds another: rows from the top of the sheet down, else rows from the bottom up, else
/// columns, the first of these that is not much longer than the best route found; else that route.
fn tour(
    p: &[Place],
    ids: &[usize],
    from: [f64; 2],
    to: Option<[f64; 2]>,
    cancel: &Cancel,
) -> Result<Vec<usize>, GenError> {
    if ids.len() < 2 {
        return Ok(ids.to_vec());
    }
    let shortest = shortest(p, ids, from, to, cancel)?;
    let sweeps = sweeps(p, ids, from, to, cancel)?;
    let costs: Vec<(f64, f64)> = sweeps.iter().map(|r| travel(p, r, from, to)).collect();
    let short = shortest.as_ref().map(|r| travel(p, r, from, to));
    let least = |f: fn(&(f64, f64)) -> f64| {
        costs
            .iter()
            .chain(short.as_ref())
            .map(f)
            .fold(f64::MAX, f64::min)
    };
    let (between, total) = (least(|c| c.0), least(|c| c.1));
    let orderly = costs
        .iter()
        .position(|c| c.0 <= between * SWEEP_TRAVEL + 1e-9 && c.1 <= total * SWEEP_TOTAL + 1e-9);
    if let Some(k) = orderly {
        return Ok(sweeps.into_iter().nth(k).unwrap_or_default());
    }
    if let Some(r) = shortest {
        return Ok(r);
    }
    // too many places for the nearest-first route: the shortest sweep
    let k = (0..costs.len()).min_by(|&a, &b| costs[a].1.total_cmp(&costs[b].1));
    Ok(k.and_then(|k| sweeps.into_iter().nth(k))
        .unwrap_or_else(|| ids.to_vec()))
}

/// The best sweep of each kind: rows from the top, rows from the bottom, columns from the left, columns from the right. Every
/// other row runs back the other way.
fn sweeps(
    p: &[Place],
    ids: &[usize],
    from: [f64; 2],
    to: Option<[f64; 2]>,
    cancel: &Cancel,
) -> Result<Vec<Vec<usize>>, GenError> {
    let mut best: Vec<Option<(f64, Vec<usize>)>> = vec![None; 4];
    // along: the axis a row runs along; across: the axis the rows follow each other on
    for (kind, along, across) in [(0, 0, 1), (2, 1, 0)] {
        for rows in bands(p, ids, along, across) {
            cancel.check()?;
            // `bands` gives the rows upwards and each row forwards
            for (k, up) in [(kind, across == 0), (kind + 1, across == 1)] {
                for back in [false, true] {
                    let mut route = Vec::with_capacity(ids.len());
                    let mut turn = back;
                    let mut add = |r: &Vec<usize>| {
                        if turn {
                            route.extend(r.iter().rev());
                        } else {
                            route.extend(r.iter());
                        }
                        turn = !turn;
                    };
                    if up {
                        rows.iter().for_each(&mut add);
                    } else {
                        rows.iter().rev().for_each(&mut add);
                    }
                    let c = travel(p, &route, from, to).1;
                    if best[k].as_ref().is_none_or(|(b, _)| c < b - 1e-9) {
                        best[k] = Some((c, route));
                    }
                }
            }
        }
    }
    Ok(best.into_iter().flatten().map(|(_, r)| r).collect())
}

/// Ways to divide places into rows: by their own size (a row takes what its first place stands beside), and in even strips of
/// every count that could be useful.
fn bands(p: &[Place], ids: &[usize], along: usize, across: usize) -> Vec<Vec<Vec<usize>>> {
    let mid: Vec<[f64; 2]> = ids.iter().map(|&i| p[i].middle()).collect();
    let mut by_along: Vec<usize> = (0..ids.len()).collect();
    by_along.sort_by(|&a, &b| {
        mid[a][along]
            .total_cmp(&mid[b][along])
            .then(mid[a][across].total_cmp(&mid[b][across]))
    });
    let mut by_across: Vec<usize> = (0..ids.len()).collect();
    by_across.sort_by(|&a, &b| mid[a][across].total_cmp(&mid[b][across]));
    let split = |row_of: &[usize], n: usize| {
        let mut rows = vec![vec![]; n];
        for &i in &by_along {
            rows[row_of[i]].push(ids[i]);
        }
        rows.retain(|r| !r.is_empty());
        rows
    };
    let mut row_of = vec![0; ids.len()];
    let (mut n, mut first) = (0, None::<usize>);
    for &i in &by_across {
        let size = |i: usize| p[ids[i]].hi[across] - p[ids[i]].lo[across];
        let beside = first
            .is_some_and(|f| mid[i][across] - mid[f][across] <= size(i).max(size(f)) * 0.5 + 0.01);
        if !beside {
            first = Some(i);
            n += 1;
        }
        row_of[i] = n - 1;
    }
    let mut out = vec![split(&row_of, n)];
    let lo = mid[by_across[0]][across];
    let span = mid[by_across[ids.len() - 1]][across] - lo;
    let most = ((ids.len() as f64).sqrt() * 2.0).ceil().min(48.0) as usize;
    for strips in 1..=most {
        for (r, m) in row_of.iter_mut().zip(&mid) {
            let k = if span > 0.0 {
                ((m[across] - lo) / span * strips as f64) as usize
            } else {
                0
            };
            *r = k.min(strips - 1);
        }
        out.push(split(&row_of, strips));
        if span <= 0.0 {
            break;
        }
    }
    out
}

/// The shortest route found: nearest first, then improved by turning stretches of it round and moving short ones elsewhere.
/// `None` when there are too many places to look for one.
fn shortest(
    p: &[Place],
    ids: &[usize],
    from: [f64; 2],
    to: Option<[f64; 2]>,
    cancel: &Cancel,
) -> Result<Option<Vec<usize>>, GenError> {
    let n = ids.len();
    if n > NEAREST_MAX {
        return Ok(None);
    }
    let mut left = ids.to_vec();
    let (mut r, mut at) = (Vec::with_capacity(n), from);
    while !left.is_empty() {
        cancel.check_every(r.len(), 64)?;
        let Some(k) = (0..left.len())
            .min_by(|&a, &b| dist2(p[left[a]].at, at).total_cmp(&dist2(p[left[b]].at, at)))
        else {
            break;
        };
        let i = left.remove(k);
        at = p[i].at;
        r.push(i);
    }
    if n > IMPROVE_MAX {
        return Ok(Some(r));
    }
    // the legs beside a stretch: before the first place is where the tool is, after the last one is `to`, or nothing
    let leg = |a: Option<usize>, b: Option<usize>| match (a, b) {
        (None, Some(b)) => dist(from, p[b].at),
        (Some(a), Some(b)) => dist(p[a].at, p[b].at),
        (Some(a), None) => to.map_or(0.0, |t| dist(p[a].at, t)),
        (None, None) => 0.0,
    };
    let before = |r: &[usize], i: usize| i.checked_sub(1).map(|i| r[i]);
    for _ in 0..ROUNDS {
        let mut better = false;
        for i in 0..n {
            cancel.check_every(i, 64)?;
            for j in i + 1..n {
                let (a, b, c, d) = (before(&r, i), Some(r[i]), Some(r[j]), r.get(j + 1).copied());
                if leg(a, c) + leg(b, d) < leg(a, b) + leg(c, d) - 1e-9 {
                    r[i..=j].reverse();
                    better = true;
                }
            }
        }
        for len in 1..=3.min(n - 1) {
            for i in 0..=n - len {
                cancel.check_every(i, 64)?;
                let (a, b) = (before(&r, i), Some(r[i]));
                let (c, d) = (Some(r[i + len - 1]), r.get(i + len).copied());
                let gain = leg(a, b) + leg(c, d) - leg(a, d);
                if gain <= 1e-9 {
                    continue;
                }
                // between `r[k - 1]` and `r[k]`, outside the stretch itself; either way round
                let spot = (0..=n)
                    .filter(|&k| k < i || k > i + len)
                    .map(|k| {
                        let (x, y) = (before(&r, k), r.get(k).copied());
                        let (ahead, back) = (leg(x, b) + leg(c, y), leg(x, c) + leg(b, y));
                        (k, ahead.min(back) - leg(x, y), back < ahead)
                    })
                    .min_by(|u, v| u.1.total_cmp(&v.1));
                if let Some((k, cost, turn)) = spot.filter(|s| s.1 < gain - 1e-9) {
                    debug_assert!(cost < gain);
                    let mut piece: Vec<usize> = r.drain(i..i + len).collect();
                    if turn {
                        piece.reverse();
                    }
                    let k = if k > i { k - len } else { k };
                    r.splice(k..k, piece);
                    better = true;
                }
            }
        }
        if !better {
            break;
        }
    }
    Ok(Some(r))
}

#[cfg(test)]
mod tests;
