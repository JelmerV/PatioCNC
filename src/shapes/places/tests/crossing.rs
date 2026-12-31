//! Outlines that cross themselves or run back over themselves, of which every corner is cut off or rounded: no node is left, and a spot
//! can be on more than one part of the outline.
use super::*;
use crate::shapes::{new_poly, round_corners, CornerKind};

const KINDS: [CornerKind; 2] = [CornerKind::Chamfer, CornerKind::Fillet];

/// What became of the places at `ats` of each side of `v`, and how many there were: those that went from a spot where the outline still
/// passes in the same direction, first without a word and then with one.
fn astray(v: &[P], closed: bool, curve: bool, how: CornerKind, mm: f64, ats: &[f64]) -> [usize; 3] {
    let mut l = new_poly(v, closed, None).expect("an outline");
    if curve {
        l.lift_native().expect("a curve");
    }
    astray_on(&l, how, mm, ats)
}

/// The same for the edges of any outline.
fn astray_on(l: &LoopData, how: CornerKind, mm: f64, ats: &[f64]) -> [usize; 3] {
    let closed = l.closed();
    let edges = l.nodes().len() - usize::from(!closed);
    let mut out = [0; 3];
    let Some((new, done, _)) = round_corners(l, how, mm) else {
        return out;
    };
    if done < 3 {
        return out;
    }
    let drawn = points(&new);
    let pieces: Vec<[P; 2]> = (drawn.windows(2).map(|w| [w[0], w[1]]))
        .chain(closed.then(|| [drawn[drawn.len() - 1], drawn[0]]))
        .collect();
    for side in 0..edges {
        for at in ats {
            let place = Place::new(l.numbers().at(side), *at);
            let (p, along) = point_at(l, &place).expect("a point");
            let alike = |way: P| way[0] * along[0] + way[1] * along[1];
            let still = pieces.iter().any(|&[a, b]| {
                let way = [(b[0] - a[0]) / far(a, b), (b[1] - a[1]) / far(a, b)];
                far(on_piece(a, b, p).1, p) < 0.003 && alike(way) > 0.99
            });
            if !still {
                continue;
            }
            out[2] += 1;
            let went = follow(l, &new, place);
            let to = went.place().and_then(|q| point_at(&new, &q));
            if !to.is_some_and(|(q, way)| far(p, q) < 0.02 && alike(way) > 0.0) {
                out[usize::from(!matches!(went, Now::At(_)))] += 1;
            }
        }
    }
    out
}

/// A slit in a side, islands on a bridge of no width at a corner and at the middle of a side, a bow, an eight that touches itself.
#[test]
fn an_outline_that_lies_on_itself_keeps_every_place() {
    let slit = "100,100 150,100 150,150 150,100 200,100 200,200 100,200";
    let corner =
        "100,100 140,100 140,130 140,160 170,160 170,130 140,130 140,100 200,100 200,200 100,200";
    let middle = "100,100 150,100 150,130 130,130 130,160 170,160 170,130 150,130 150,100 200,100 200,200 100,200";
    let bow = "100,100 200,200 200,100 100,200";
    let eight = "100,100 150,150 200,100 200,200 150,150 100,200";
    // its area changes sign when 5 mm of every corner is cut off
    let uneven = "114,100 189,169 172,121 101,180 139,141";
    for drawn in [slit, corner, middle, bow, eight, uneven] {
        let point = |p: &str| {
            let (x, y) = p.split_once(',').expect("a point");
            [x.parse().expect("x"), y.parse().expect("y")]
        };
        let v: Vec<P> = drawn.split(' ').map(point).collect();
        for first in 0..v.len() {
            let mut v = v.clone();
            v.rotate_left(first);
            for (how, curve) in KINDS.into_iter().flat_map(|k| [(k, false), (k, true)]) {
                let mut seen = 0;
                for mm in [1.0, 2.0, 5.0] {
                    let [silent, said, of] = astray(&v, true, curve, how, mm, &[0.3, 0.5, 0.7]);
                    assert_eq!(
                        (silent, said),
                        (0, 0),
                        "{how:?} {mm} curve {curve}, of {of}: {v:?}"
                    );
                    seen += of;
                }
                assert!(seen > 2 * v.len(), "{how:?} curve {curve}: only {seen}");
            }
        }
    }
}

/// The middle of each side of random outlines, whose sides cross each other many times.
#[test]
fn a_random_outline_that_crosses_itself_keeps_every_place() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    for size in [2, 60, 4000] {
        let mut sum = [0; 3];
        for _ in 0..200 {
            let n = 5 + below(20);
            let closed = below(3) > 0;
            let v: Vec<P> = (0..n)
                .map(|_| [0; 2].map(|_: i32| below(size * 100 + 1) as f64 / 100.0))
                .collect();
            if (0..n).any(|i| far(v[i], v[(i + 1) % n]) < 0.01) {
                continue;
            }
            let (how, curve) = (KINDS[below(2)], below(4) == 0);
            let one = astray(&v, closed, curve, how, size as f64 * 0.01, &[0.5]);
            (0..3).for_each(|k| sum[k] += one[k]);
        }
        assert!(sum[2] > 1500, "only {} places", sum[2]);
        assert_eq!(
            sum[..2],
            [0, 0],
            "of {} places on outlines of {size} mm",
            sum[2]
        );
    }
}

/// A path up and down the same line: which of its sides a tab was on cannot be seen, and that is said.
#[test]
fn a_tab_on_an_outline_that_runs_over_itself_many_times_moves_with_a_message() {
    let v: Vec<P> = (0..600)
        .map(|k| [if k % 2 == 0 { 0.0 } else { 100.0 }, 0.0])
        .chain([[100.0, 50.0], [0.0, 50.0]])
        .collect();
    let old = new_poly(&v, true, None).expect("an outline");
    let to: Vec<P> = v.iter().map(|p| [2.0 + 0.96 * p[0], p[1]]).collect();
    let new = edited(&old, &to, &[]);
    let (p, moved) = goes(&old, &new, [50.0, 0.0]).expect("is there");
    assert!(moved, "{p:?}");
    stays(&old, &new, [50.0, 50.0], [50.0, 50.0]);
}

/// The bridge to the island is an arc or a curve there and back, of which the points can be drawn elsewhere on the way back.
#[test]
fn an_island_on_a_curved_bridge_keeps_every_place() {
    use crate::curve::Contour;
    for arc in [true, false] {
        for turned in [false, true] {
            let (from, to) = ([150.0, 100.0], [150.0, 140.0]);
            let c = Contour::new([100.0, 100.0]).line(from);
            let c = match arc {
                true => c.arc(to, 0.3),
                false => c.cubic([165.0, 110.0], [140.0, 128.0], to),
            };
            let c = c.line([130.0, 140.0]).line([130.0, 170.0]);
            let c = c.line([170.0, 170.0]).line([170.0, 140.0]).line(to);
            let c = match arc {
                true => c.arc(from, -0.3),
                false => c.cubic([140.0, 128.0], [165.0, 110.0], from),
            };
            let c = c.line([200.0, 100.0]).arc([200.0, 200.0], 0.2);
            let c = c.line([100.0, 200.0]).line([100.0, 100.0]);
            let mut l = LoopData::default();
            l.set_native(c.close().expect("closes"), None)
                .expect("a curve");
            if turned {
                l.reverse_native().expect("turns");
            }
            for how in KINDS {
                for mm in [0.5, 1.0, 2.0, 5.0] {
                    let [silent, said, of] = astray_on(&l, how, mm, &[0.3, 0.4, 0.5, 0.6, 0.7]);
                    let what = format!("arc {arc}, turned {turned}, {how:?} {mm}");
                    assert_eq!((silent, said), (0, 0), "{what}, of {of}");
                    assert!(of > 50, "{what}: only {of}");
                }
            }
        }
    }
}
