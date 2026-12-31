//! Which points of a plate made again are the ones it had, when it has as many on a side, and what its sides are when it has not
//! (rule 4 of contract 7, `docs/plans/all-curves.md`). Both outlines are upright, as the tool makes them, so this needs no name for a
//! finger: the four sides of a plate begin at the points that reach farthest to its corners.

type P = [f64; 2];

/// Two points as far as each other to a corner, but for the rounding of both (1/1000 mm).
const ROUNDED: f64 = 2.0;

fn twice_area(p: &[P]) -> f64 {
    let next = p.iter().cycle().skip(1);
    p.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
}

/// Where the outline `p`, which runs counter-clockwise, comes to its lower left, lower right, upper right and upper left corner: the
/// middle of a corner that is cut out, or that has a finger on both sides. None when they do not follow each other.
fn corners(p: &[P]) -> Option<[usize; 4]> {
    let n = p.len();
    let to = |k: usize, q: P| [-q[0] - q[1], q[0] - q[1], q[0] + q[1], q[1] - q[0]][k];
    let far = |k: usize| (p.iter().map(|q| to(k, *q))).fold(f64::NEG_INFINITY, f64::max);
    let corner = |k: usize| {
        // from the corner across, so both of its ends come one after the other
        let (most, across) = (far(k), far((k + 2) % 4));
        let from = p.iter().position(|q| to((k + 2) % 4, *q) >= across)?;
        let there = |i: &usize| to(k, p[(from + i) % n]) >= most - ROUNDED;
        let (first, last) = ((0..n).find(there)?, (0..n).rev().find(there)?);
        Some((from + first.midpoint(last)) % n)
    };
    let at = [corner(0)?, corner(1)?, corner(2)?, corner(3)?];
    let round: usize = (0..4).map(|k| long(&at, k, n)).sum();
    (round == n).then_some(at)
}

/// How many points side `k` has.
fn long(at: &[usize; 4], k: usize, n: usize) -> usize {
    (at[(k + 1) % 4] + n - at[k]) % n
}

/// Which way the outline turns at each point.
fn turns(p: &[P]) -> Vec<i8> {
    let n = p.len();
    let side = |i: usize| {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let across = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        // (all are whole numbers of 1/1000 mm)
        if across.abs() < 0.5 {
            0
        } else {
            across.signum() as i8
        }
    };
    (0..n).map(side).collect()
}

/// The corner of the plate each point is nearest to, for the four points `at`.
fn quarters(p: &[P], at: [usize; 4]) -> [usize; 4] {
    let of = |f: fn(f64, f64) -> f64, from: f64| {
        let of = |axis: usize| p.iter().map(|q| q[axis]).fold(from, f);
        [of(0), of(1)]
    };
    let (lo, hi) = (of(f64::min, f64::INFINITY), of(f64::max, f64::NEG_INFINITY));
    at.map(|i| {
        let right = 2.0 * p[i][0] > lo[0] + hi[0];
        match (right, 2.0 * p[i][1] > lo[1] + hi[1]) {
            (false, false) => 0,
            (true, false) => 1,
            (true, true) => 2,
            (false, true) => 3,
        }
    })
}

/// The points of the closed outline `old` that `new`, made in its place, still has, as pairs of their places in the two lists: those of
/// every side that has as many as it had and turns the same way at each, in their order, and where the others begin. Nothing when `new` has no four sides.
/// The second is true when the two run in opposite directions.
pub(crate) fn kept(old: &[P], new: &[P]) -> (Vec<(usize, usize)>, bool) {
    let turned = twice_area(old) * twice_area(new) < 0.0;
    let upright = |p: &[P]| -> (Vec<P>, bool) {
        let back = twice_area(p) < 0.0;
        let mut p = p.to_vec();
        if back {
            p.reverse();
        }
        (p, back)
    };
    let ((a, a_back), (b, b_back)) = (upright(old), upright(new));
    let (n, m) = (a.len(), b.len());
    let pair = |(i, j): (usize, usize)| {
        let i = if a_back { n - 1 - i } else { i };
        (i, if b_back { m - 1 - j } else { j })
    };
    let (Some(from), Some(to)) = (corners(&a), corners(&b)) else {
        return (vec![], turned);
    };
    let (was, now) = (turns(&a), turns(&b));
    // a side can end one point sooner when the fingers got deeper than they are wide
    if n == m {
        let quarter = quarters(&a, from);
        let fits = |by: &usize| {
            (0..n).all(|i| was[i] == now[(i + by) % n])
                && quarters(&b, from.map(|i| (i + by) % n)) == quarter
        };
        let shift = (to[0] + n - from[0]) % n;
        if let Some(by) = std::iter::once(shift).chain(0..n).find(fits) {
            let all = (0..n).map(|i| pair((i, (i + by) % n)));
            return (all.collect(), turned);
        }
    }
    let mut out = vec![];
    for k in 0..4 {
        let (long, new) = (long(&from, k, n), long(&to, k, m));
        // a rounded corner can have as many points as the fingers that take its place, but not one that turns the other way
        let alike = |i: usize| was[(from[k] + i) % n] * now[(to[k] + i) % m] >= 0;
        let same = match long == new && (1..long).all(alike) {
            true => long,
            false => long.min(new).min(1),
        };
        out.extend((0..same).map(|i| pair(((from[k] + i) % n, (to[k] + i) % m))));
    }
    (out, turned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plate of `w` by `h` with `n` notches in its lower side, from point `first`.
    fn plate(w: f64, h: f64, n: usize, first: usize) -> Vec<P> {
        let step = w / (2 * n + 1) as f64;
        let mut p = vec![[0.0, 0.0]];
        for k in 0..n {
            let (a, b) = (step * (2 * k + 1) as f64, step * (2 * k + 2) as f64);
            p.extend([[a, 0.0], [a, 3000.0], [b, 3000.0], [b, 0.0]]);
        }
        p.extend([[w, 0.0], [w, h], [0.0, h]]);
        p.rotate_left(first);
        p
    }

    #[test]
    fn the_same_plate_of_another_size_has_the_same_points() {
        let (old, new) = (plate(90e3, 50e3, 3, 0), plate(60e3, 80e3, 3, 5));
        let (pairs, turned) = kept(&old, &new);
        assert!(!turned);
        assert_eq!(pairs.len(), old.len());
        assert!(pairs.iter().all(|(i, j)| (j + 5) % 16 == *i), "{pairs:?}");
    }

    #[test]
    fn a_side_with_other_fingers_keeps_where_it_begins() {
        let (old, new) = (plate(90e3, 50e3, 3, 2), plate(120e3, 50e3, 5, 0));
        let (pairs, _) = kept(&old, &new);
        let at = |k: usize| pairs.iter().find(|p| old[p.0] == old[k]).map(|p| new[p.1]);
        // (the list begins at the third point)
        assert_eq!(at(14), Some([0.0, 0.0]));
        assert_eq!(at(11), Some([120e3, 0.0]));
        assert_eq!(at(12), Some([120e3, 50e3]));
        assert_eq!(at(13), Some([0.0, 50e3]));
        assert_eq!(pairs.len(), 4);
    }

    #[test]
    fn a_plate_that_became_another_one_a_quarter_turn_round_is_not_that() {
        // the lower side has as many fingers now as the right one had
        let turned: Vec<P> = plate(90e3, 50e3, 3, 0)
            .iter()
            .map(|p| [50e3 - p[1], p[0]])
            .collect();
        let (pairs, _) = kept(&plate(90e3, 50e3, 3, 0), &turned);
        assert_eq!(pairs.len(), 4);
        assert_eq!(turned[pairs[0].1], [0.0, 0.0]);
    }

    /// The rounded corners of a rectangle can have as many points as the fingers that take their place.
    #[test]
    fn as_many_points_of_another_form_are_not_the_same_ones() {
        let round = |(k, c): (usize, P)| {
            let at = move |i: usize| (k as f64 + i as f64 / 4.0) * std::f64::consts::FRAC_PI_2;
            (0..5).map(move |i| [c[0] - 5e3 * at(i).cos(), c[1] - 5e3 * at(i).sin()])
        };
        let middles = [[5e3, 5e3], [85e3, 5e3], [85e3, 45e3], [5e3, 45e3]];
        let old: Vec<P> = middles.into_iter().enumerate().flat_map(round).collect();
        let new = plate(90e3, 50e3, 1, 0);
        let (pairs, _) = kept(&old, &new);
        assert_eq!(pairs, [(2, 0), (7, 5), (12, 6), (17, 7)]);
    }

    #[test]
    fn the_other_way_round_is_seen() {
        let old = [[0.0, 0.0], [0.0, 50e3], [90e3, 50e3], [90e3, 0.0]];
        let new = plate(90e3, 50e3, 3, 0);
        let (pairs, turned) = kept(&old, &new);
        assert!(turned);
        assert!(pairs.iter().all(|(i, j)| old[*i] == new[*j]), "{pairs:?}");
    }
}
