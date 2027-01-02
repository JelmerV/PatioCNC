//! Which places of an outline that crosses itself or lies on itself are the same after an edit: a node can be on more than one part of
//! it, so every part is tried.
use super::judge::{ROUNDING, SAME};
use super::seen::{far, Line, P};

/// The places both have, in order: how far along each. And how much of the old outline goes on between them as it did.
/// `recut`: with as many nodes they are not the same ones.
pub fn pairs(old: &Line, new: &Line, to: &dyn Fn(P) -> P, recut: bool) -> (f64, Vec<(f64, f64)>) {
    let (n, m) = (old.nodes.len(), new.nodes.len());
    if n == m && !recut {
        // node for node, from the first that fits best
        let off = |by: usize| -> f64 {
            let one = |k| far(to(old.node(k).0), new.node((k + by) % n).0);
            (0..n).map(one).sum()
        };
        let by = (0..n).min_by(|a, b| off(*a).total_cmp(&off(*b)));
        let by = by.unwrap_or(0);
        let all = (0..n).map(|k| (old.node(k).1, new.node((k + by) % n).1));
        let mut all: Vec<_> = all.collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        return (-off(by), all);
    }
    let mut all = vec![];
    for k in 0..n {
        let (p, s) = old.node(k);
        all.extend(new.passes(to(p), SAME).into_iter().map(|t| (s, t)));
    }
    if (0..n).all(|k| far(to(old.node(k).0), old.node(k).0) < ROUNDING) {
        for k in 0..m {
            let (p, t) = new.node(k);
            all.extend(old.passes(p, SAME).into_iter().map(|s| (s, t)));
        }
    }
    // the same stretch of both: as long, and in the same place all along
    let (a, b) = (old.len(), new.len());
    let ahead = |x: (f64, f64), y: (f64, f64)| {
        let by = |v: f64, len: f64| match v.rem_euclid(len) {
            v if len - v < 1e-6 => 0.0,
            v => v,
        };
        (by(y.0 - x.0, a), by(y.1 - x.1, b))
    };
    let common = |x: (f64, f64), y: (f64, f64)| {
        let (s, t) = ahead(x, y);
        let there = |f: f64| far(to(old.at(x.0 + f * s)), new.at(x.1 + f * t)) < SAME;
        let same = (s - t).abs() < 2.0 * SAME && [0.2, 0.4, 0.5, 0.6, 0.8].into_iter().all(there);
        if same {
            s
        } else {
            0.0
        }
    };
    let n = all.len();
    let common: Vec<Vec<f64>> = (all.iter())
        .map(|x| all.iter().map(|y| common(*x, *y)).collect())
        .collect();
    let mut best = (0.0, vec![]);
    // from the beginnings of the longest stretches
    let long = |k: &usize| common[*k].iter().copied().fold(0.0, f64::max);
    let mut firsts: Vec<usize> = (0..n).collect();
    firsts.sort_by(|a, b| long(b).total_cmp(&long(a)));
    for first in firsts.into_iter().take(6).map(|k| all[k]) {
        // round from here, and back to it at the end
        let mut order: Vec<usize> = (0..n).collect();
        let on = |k: usize| ahead(first, all[k]);
        order.sort_by(|x, y| on(*x).partial_cmp(&on(*y)).expect("numbers"));
        let mut long: Vec<(f64, Option<usize>)> = vec![(0.0, None); n];
        for (i, &k) in order.iter().enumerate() {
            for (j, &was) in order[..i].iter().enumerate() {
                let (x, y) = (on(was), on(k));
                let to_here = long[j].0 + common[was][k] + 1e-6;
                if y.0 - x.0 > 1e-6 && y.1 >= x.1 && to_here > long[i].0 {
                    long[i] = (to_here, Some(j));
                }
            }
        }
        for (i, &k) in order.iter().enumerate() {
            let back = all.iter().position(|x| *x == first).expect("there");
            let sum = long[i].0 + if k == back { 0.0 } else { common[k][back] };
            if sum > best.0 {
                let mut kept = vec![];
                let mut at = Some(i);
                while let Some(i) = at {
                    kept.push(all[order[i]]);
                    at = long[i].1;
                }
                best = (sum, kept);
            }
        }
    }
    best.1.sort_by(|a, b| a.0.total_cmp(&b.0));
    best
}
