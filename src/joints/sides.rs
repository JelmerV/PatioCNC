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

    /// The points of its outline `p` at the lower left, lower right, upper right and upper left corner, where the fingers of two sides
    /// meet: each with how far it is in from the corner both ways, in times how deep the fingers are. These are 0, 1 or -1, but at a
    /// relief or a round corner there can be none of them, and then it is the nearest point.
    fn corners(&self, p: &[P]) -> [Vec<(usize, [i8; 2])>; 4] {
        let [left, low, right, top] = self.rect;
        let of = [
            ([left, low], [1.0, 1.0]),
            ([right, low], [-1.0, 1.0]),
            ([right, top], [-1.0, -1.0]),
            ([left, top], [1.0, -1.0]),
        ];
        of.map(|([x, y], [into_x, into_y])| {
            let all = || (p.iter().map(|q| [(q[0] - x) * into_x, (q[1] - y) * into_y])).enumerate();
            let times = |v: f64| {
                let is = |t: &i8| (v - f64::from(*t) * self.deep).abs() <= ROUNDED;
                [0, 1, -1].into_iter().find(is)
            };
            let at = |(i, [u, v]): (usize, P)| Some((i, [times(u)?, times(v)?]));
            let at: Vec<_> = all().filter_map(at).collect();
            if !at.is_empty() {
                return at;
            }
            let far = |q: &P| q[0].abs().max(q[1].abs());
            let near = all().min_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
            near.map(|q| (q.0, [0, 0])).into_iter().collect()
        })
    }
}

/// Which point of a plate goes on as which of the new one at each corner: of those at the corner the two that are most alike there. Of
/// two that are as much alike the corner itself, or else the one that lies deepest in the plate, not the end of its first finger (one
/// out of the plate on one side and into it on the other is the last to be that): the same two, whichever of them came first. None when
/// the corners do not follow each other: a piece of a plate.
fn same_corners(a: &[P], b: &[P], plates: [Plate; 2]) -> Option<([usize; 4], [usize; 4])> {
    let (was, now) = (plates[0].corners(a), plates[1].corners(b));
    let (mut from, mut to) = ([0; 4], [0; 4]);
    for k in 0..4 {
        let pairs = (was[k].iter()).flat_map(|x| now[k].iter().map(move |y| (x, y)));
        let (x, y) = pairs.min_by_key(|((_, p), (_, q))| {
            let off = (p[0] - q[0]).abs().max((p[1] - q[1]).abs());
            let both = [*p, *q];
            let end = both.iter().filter(|v| v[0] * v[1] < 0).count();
            let beside = both.iter().filter(|v| **v != [0, 0]).count();
            (off, end, beside, -both.as_flattened().iter().sum::<i8>())
        })?;
        (from[k], to[k]) = (x.0, y.0);
    }
    let round = |at: &[usize; 4], n| (0..4).map(|k| long(at, k, n)).sum::<usize>() == n;
    (round(&from, a.len()) && round(&to, b.len())).then_some((from, to))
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

/// Which way the outline turns at each point, not at all at one that only its rounding takes off the line.
fn turns(p: &[P]) -> Vec<i8> {
    let n = p.len();
    let side = |i: usize| {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let across = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if across.abs() <= 2.0 * (c[0] - a[0]).hypot(c[1] - a[1]) {
            0
        } else {
            across.signum() as i8
        }
    };
    (0..n).map(side).collect()
}

/// The points of the closed outline `old` that `new`, made in its place, still has, as pairs of their places in the two lists: those of
/// every side that has as many as it had and turns the same way at each, in their order, and where the others begin. `plates` is what the
/// tool cut each from. Nothing when one of them has no four sides. The second is true when the two run in opposite directions.
pub(crate) fn kept(old: &[P], new: &[P], plates: [Plate; 2]) -> (Vec<(usize, usize)>, bool) {
    // (where the fingers of two sides cross, more of the outline can run the other way than not: then its corners tell)
    let upright = |p: &[P], other: bool| -> (Vec<P>, bool) {
        let back = (twice_area(p) < 0.0) != other;
        let mut p = p.to_vec();
        if back {
            p.reverse();
        }
        (p, back)
    };
    let found = [(false, false), (false, true), (true, false), (true, true)]
        .into_iter()
        .find_map(|(x, y)| {
            let (a, b) = (upright(old, x), upright(new, y));
            let at = same_corners(&a.0, &b.0, plates)?;
            Some((a, b, at))
        });
    let Some(((a, a_back), (b, b_back), (from, to))) = found else {
        return (vec![], twice_area(old) * twice_area(new) < 0.0);
    };
    let (n, m) = (a.len(), b.len());
    let pair = |(i, j): (usize, usize)| {
        let i = if a_back { n - 1 - i } else { i };
        (i, if b_back { m - 1 - j } else { j })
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
    (out, a_back != b_back)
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

    /// Fingers that go in or stand out, as wide as they are deep, narrower and wider, with round reliefs and without: a side goes on as
    /// that side, and one with as many fingers has all its points.
    #[test]
    fn every_side_of_a_plate_with_other_fingers_goes_on_as_that_side() {
        use super::super::{make_fingers, FingerSpec};
        let rect = [0.0, 0.0, 160.0, 100.0];
        let cut = |edges: [u8; 4], width: f64, depth: f64, dog: Option<f64>| {
            let spec = FingerSpec {
                id: 1,
                edges,
                width,
                clearance: 0.05,
                depth,
                dog,
                undercut: None,
            };
            let (mut all, _) = make_fingers(rect, &spec, None).expect("fingers");
            let points = |l: crate::model::LoopData| -> Vec<P> {
                l.nodes().iter().map(|p| p.map(|v| v as f64)).collect()
            };
            (all.len() == 1).then(|| points(all.remove(0)))
        };
        let strips = |q: P, depth: f64| {
            let at = [q[1], 160e3 - q[0], 100e3 - q[1], q[0]];
            at.map(|v| v.abs() <= depth * 1e3 + 200.0)
        };
        let mut looked = 0;
        for code in 0..81u32 {
            let edges = [1, 3, 9, 27].map(|k| (code / k % 3) as u8);
            for width in [4.0, 10.0, 15.0] {
                for [a, b] in [[12.0, 4.0], [12.0, 9.0], [4.0, 10.0], [12.0, 12.0]] {
                    for dog in [None, Some(1.0)] {
                        let (Some(old), Some(new)) =
                            (cut(edges, width, a, dog), cut(edges, width, b, dog))
                        else {
                            continue;
                        };
                        let rect = rect.map(|v| v * 1e3);
                        let plates = [a, b].map(|d| Plate {
                            rect,
                            deep: d * 1e3,
                        });
                        let (pairs, _) = super::kept(&old, &new, plates);
                        let what = format!("{edges:?} {width} {a} {b} {dog:?}");
                        assert!(pairs.len() >= 4, "{what}: {pairs:?}");
                        let as_many = old.len() == new.len();
                        assert!(
                            !as_many || pairs.len() == old.len(),
                            "{what}: {} of {}",
                            pairs.len(),
                            old.len()
                        );
                        for (i, j) in &pairs {
                            let (was, now) = (strips(old[*i], a), strips(new[*j], b));
                            let same = (0..4).any(|k| was[k] && now[k]);
                            assert!(same, "{what}: {:?} {:?}", old[*i], new[*j]);
                        }
                        looked += 1;
                    }
                }
            }
        }
        assert!(looked > 1000, "{looked}");
    }

    #[test]
    fn a_small_plate_whose_fingers_cross_keeps_its_corners() {
        // 32 by 29 mm with fingers 12 mm deep that go in on all sides: more of the outline runs round the other way
        let spec = super::super::FingerSpec {
            id: 1,
            edges: [2; 4],
            width: 8.19,
            clearance: 0.05,
            depth: 12.0,
            dog: None,
            undercut: None,
        };
        let (all, _) = super::super::make_fingers([0.0, 0.0, 32.329, 28.582], &spec, None).unwrap();
        let new: Vec<P> = (all[0].nodes().iter())
            .map(|p| p.map(|v| v as f64))
            .collect();
        let old = vec![
            [0.0, 0.0],
            [32329.0, 0.0],
            [32329.0, 28582.0],
            [0.0, 28582.0],
        ];
        let plates = [0.0, 12e3].map(|deep| Plate {
            rect: [0.0, 0.0, 32329.0, 28582.0],
            deep,
        });
        let (pairs, _) = super::kept(&old, &new, plates);
        assert_eq!(pairs.len(), 4);
        assert!(pairs.iter().all(|(i, j)| old[*i] == new[*j]), "{pairs:?}");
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
