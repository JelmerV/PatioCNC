//! Which points of a plate made again are the ones it had, when it has as many on a side, and what its sides are when it has not
//! (rule 4 of contract 7, `docs/plans/all-curves.md`). Both outlines are upright, as the tool makes them, and the tool says which
//! rectangle it cut the fingers into and how deep, so this needs no name for a finger: where a side begins is known.

type P = [f64; 2];

/// How far (1/1000 mm) a point may be from where the tool puts it: the rounding, and what a set that stands turned loses.
const ROUNDED: f64 = 4.0;

/// The rectangle a plate was cut from, `[left, bottom, right, top]`, and how deep its fingers go in or stand out (1/1000 mm).
#[derive(Clone, Copy)]
pub(crate) struct Plate {
    pub rect: [f64; 4],
    pub deep: f64,
}

impl Plate {
    /// The rectangle round the outline `p`, for a plate of which no finger stands out of its rectangle, or without fingers.
    pub(crate) fn round(p: &[P], deep: f64) -> Self {
        let of = |f: fn(f64, f64) -> f64, from: f64, axis: usize| {
            p.iter().map(|q| q[axis]).fold(from, f)
        };
        let (lo, hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let rect = [
            of(f64::min, lo, 0),
            of(f64::min, lo, 1),
            of(f64::max, hi, 0),
            of(f64::max, hi, 1),
        ];
        Plate { rect, deep }
    }

    /// Where its outline `p` comes to the lower left, lower right, upper right and upper left corner. None when these do not follow
    /// each other: a piece of a plate.
    fn corners(&self, p: &[P]) -> Option<[usize; 4]> {
        let n = p.len();
        let [left, low, right, top] = self.rect;
        let of = [
            ([left, low], [1.0, 1.0]),
            ([right, low], [-1.0, 1.0]),
            ([right, top], [-1.0, -1.0]),
            ([left, top], [1.0, -1.0]),
        ];
        let corner = |([x, y], [into_x, into_y]): (P, P)| {
            let off = |q: &P, a: f64, b: f64| {
                let (u, v) = ((q[0] - x) * into_x, (q[1] - y) * into_y);
                (u - a * self.deep).abs().max((v - b * self.deep).abs())
            };
            let at = |a: f64, b: f64| p.iter().position(|q| off(q, a, b) <= ROUNDED);
            // the corner itself, or the only end of a finger where it was; else the inner corner of what is cut out, near which a
            // round relief can be
            let ends = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
            let mut ends = ends.iter().filter_map(|&(a, b)| at(a, b));
            at(0.0, 0.0)
                .or_else(|| ends.next().filter(|_| ends.next().is_none()))
                .or_else(|| {
                    let inner = |i: &usize| off(&p[*i], 1.0, 1.0);
                    (0..n).min_by(|i, j| inner(i).total_cmp(&inner(j)))
                })
        };
        let mut at = [0; 4];
        for (at, of) in at.iter_mut().zip(of) {
            *at = corner(of)?;
        }
        let round: usize = (0..4).map(|k| long(&at, k, n)).sum();
        (round == n).then_some(at)
    }
}

fn twice_area(p: &[P]) -> f64 {
    let next = p.iter().cycle().skip(1);
    p.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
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

/// The points of the closed outline `old` that `new`, made in its place, still has, as pairs of their places in the two lists: those of
/// every side that has as many as it had and turns the same way at each, in their order, and where the others begin. `plates` is what the tool cut each from. Nothing when one of them has no four sides.
/// The second is true when the two run in opposite directions.
pub(crate) fn kept(old: &[P], new: &[P], plates: [Plate; 2]) -> (Vec<(usize, usize)>, bool) {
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
    let (Some(from), Some(to)) = (plates[0].corners(&a), plates[1].corners(&b)) else {
        return (vec![], turned);
    };
    let (was, now) = (turns(&a), turns(&b));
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

    /// [`super::kept`] for plates as wide and high as they are, with fingers 3 mm deep.
    fn kept(old: &[P], new: &[P]) -> (Vec<(usize, usize)>, bool) {
        super::kept(old, new, [old, new].map(|p| Plate::round(p, 3e3)))
    }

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
