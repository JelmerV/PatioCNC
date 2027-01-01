//! The rules of contract 7 on one outline at a time: a square of 40 mm with the nodes 1 to 4 at its corners, edited in every way that
//! replaces edges.
use super::*;
use crate::shapes::loop_from;

mod crossing;

const SQUARE: [P; 4] = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];

fn square() -> LoopData {
    loop_from(&SQUARE, true, None)
}

/// `l` with the points `to` instead, of which each pair of `stay` says which old one is which new one.
fn edited(l: &LoopData, to: &[P], stay: &[(usize, usize)]) -> LoopData {
    let mut l = l.clone();
    let xy = to
        .iter()
        .flatten()
        .map(|v| (v * S).round() as i64)
        .collect();
    l.pts.edited(xy, stay.iter().copied());
    l
}

/// The outline `l` made again with the points `to`, which are all new, by an edit that says it is the same one in another size.
fn resized(l: &LoopData, to: &[P]) -> LoopData {
    let mut new = edited(l, to, &[]);
    new.pts = l.pts.made_again(new.pts.to_vec(), [], false);
    new
}

/// Where a place of `old` at the point `p` is on `new`, and whether it had to move along the outline; `None` when it is gone.
fn goes(old: &LoopData, new: &LoopData, p: P) -> Option<(P, bool)> {
    let place = nearest(old, p).expect("a place");
    let (moved, to) = match follow(old, new, place) {
        Now::At(q) => (false, q),
        Now::Moved(q) => (true, q),
        Now::Gone => return None,
    };
    assert!(has(new, &to), "{to:?}");
    Some((point_at(new, &to)?.0, moved))
}

fn stays(old: &LoopData, new: &LoopData, from: P, to: P) {
    let (p, moved) = goes(old, new, from).expect("is there");
    assert!(far(p, to) < 0.002 && !moved, "{from:?}: {p:?} not {to:?}");
}

#[test]
fn an_edge_that_stays_keeps_its_places_wherever_it_goes() {
    let old = square();
    let new = edited(
        &old,
        &[[0.0, 0.0], [40.0, 0.0], [60.0, 50.0], [0.0, 40.0]],
        &[(0, 0), (1, 1), (2, 2), (3, 3)],
    );
    stays(&old, &new, [10.0, 0.0], [10.0, 0.0]);
    stays(&old, &new, [40.0, 10.0], [45.0, 12.5]);
    let mut back = old.clone();
    back.pts.reverse();
    for p in [[10.0, 0.0], [40.0, 7.0], [0.0, 39.0]] {
        stays(&old, &back, p, p);
        stays(&back, &old, p, p);
    }
}

#[test]
fn a_node_more_or_less_leaves_places_where_they_are() {
    let old = square();
    let mut more = old.clone();
    more.pts.insert(1, [25_000, 0]);
    for p in [[10.0, 0.0], [30.0, 0.0], [40.0, 5.0]] {
        stays(&old, &more, p, p);
        stays(&more, &old, p, p);
    }
    // without the corner at (40, 0) its two sides are one edge, and a place is at the same share of both together
    let mut less = old.clone();
    less.pts.keep(&[0, 2, 3]);
    stays(&old, &less, [20.0, 0.0], [10.0, 10.0]);
    stays(&old, &less, [40.0, 20.0], [30.0, 30.0]);
    stays(&old, &less, [0.0, 20.0], [0.0, 20.0]);
}

/// The corner at each node is cut off, node 1 too, before which the outline ends.
#[test]
fn a_corner_that_is_cut_off_moves_nothing_on_the_sides_beside_it() {
    let old = square();
    for k in 0..4 {
        let (c, before, after) = (SQUARE[k], SQUARE[(k + 3) % 4], SQUARE[(k + 1) % 4]);
        let mut to = SQUARE.to_vec();
        to.splice(k..=k, [lerp(c, before, 0.25), lerp(c, after, 0.25)]);
        let stay = (0..4).filter(|i| *i != k);
        let stay: Vec<_> = stay.map(|i| (i, i + usize::from(i > k))).collect();
        let new = edited(&old, &to, &stay);
        for p in [lerp(c, before, 0.5), lerp(c, after, 0.4)] {
            stays(&old, &new, p, p);
        }
        // the parts cut off become the two halves of the new edge
        let mid = lerp(lerp(c, before, 0.25), lerp(c, after, 0.25), 0.5);
        stays(&old, &new, c, mid);
        let half = lerp(lerp(c, after, 0.25), mid, 0.5);
        stays(&old, &new, lerp(c, after, 0.125), half);
    }
}

#[test]
fn an_outline_with_all_new_nodes_keeps_places_on_what_lies_where_it_lay() {
    let old = square();
    let round: Vec<P> = (0..4)
        .flat_map(|k| {
            let c = SQUARE[k];
            [
                lerp(c, SQUARE[(k + 3) % 4], 0.1),
                lerp(c, SQUARE[(k + 1) % 4], 0.1),
            ]
        })
        .collect();
    stays(&old, &edited(&old, &round, &[]), [20.0, 0.0], [20.0, 0.0]);
    // twice as wide: along with it
    let wide = SQUARE.map(|p| [2.0 * p[0], p[1]]);
    stays(&old, &resized(&old, &wide), [10.0, 0.0], [20.0, 0.0]);
    stays(&old, &resized(&old, &wide), [40.0, 10.0], [80.0, 10.0]);
}

#[test]
fn an_opened_outline_loses_what_was_on_the_part_cut_away() {
    let old = square();
    // the side from (40, 0) to (40, 40) is deleted: the path begins behind it
    let mut new = edited(
        &old,
        &[[40.0, 40.0], [0.0, 40.0], [0.0, 0.0], [40.0, 0.0]],
        &[(2, 0), (3, 1), (0, 2), (1, 3)],
    );
    new.c = 0;
    assert_eq!(goes(&old, &new, [40.0, 20.0]), None);
    for p in [[10.0, 0.0], [0.0, 30.0], [30.0, 40.0]] {
        stays(&old, &new, p, p);
    }
}

#[test]
fn nothing_left_of_an_outline_is_the_same_share_of_the_way_round_and_said() {
    let old = square();
    let new = loop_from(&[[100.0, 3.0], [130.0, 9.0], [111.0, 45.0]], true, None);
    let mut new = edited(&old, &points(&new), &[]);
    new.start = None;
    let (p, moved) = goes(&old, &new, [40.0, 40.0]).expect("is there");
    let half = point_at(&new, &round(&new, 0.5).expect("a place")).expect("a point");
    assert!(moved && far(p, half.0) < 0.01, "{p:?} {half:?}");
}

fn points(l: &LoopData) -> Vec<P> {
    let xy = l.pts.as_chunks::<2>().0.iter();
    xy.map(|p| [p[0] as f64 / S, p[1] as f64 / S]).collect()
}

/// The tips of a star are cut off by the fillet, so its box is smaller. Its sides are where they were all the same, and not resized with it.
#[test]
fn a_rounded_star_keeps_places_on_its_sides() {
    let star = [
        [517.690, 327.667],
        [509.768, 328.752],
        [511.654, 336.523],
        [505.285, 331.687],
        [501.123, 338.516],
        [500.039, 330.593],
        [492.268, 332.479],
        [497.103, 326.110],
        [490.274, 321.949],
        [498.197, 320.864],
        [496.311, 313.093],
        [502.680, 317.929],
        [506.841, 311.100],
        [507.926, 319.023],
        [515.697, 317.137],
        [510.862, 323.506],
    ];
    let mut old = loop_from(&star, true, None);
    old.lift_native().expect("a curve");
    for r in [1.0, 1.1, 1.2, 2.0] {
        let new = crate::shapes::round_corners(&old, crate::shapes::CornerKind::Fillet, r);
        let new = new.expect("rounds").0;
        for k in 0..16 {
            // in the middle of what is left of the side
            let (a, b) = (star[k], star[(k + 1) % 16]);
            let (from, to) = if k % 2 == 0 { (a, b) } else { (b, a) };
            let p = lerp(from, to, 0.6);
            stays(&old, &new, p, p);
        }
    }
}

/// Of a triangle that is rounded at two corners one node stays: the outline goes from it all the way round to it.
#[test]
fn a_triangle_with_one_corner_left_keeps_its_places() {
    let corners = [[33.832, 121.880], [72.848, 121.880], [72.848, 160.280]];
    let old = loop_from(&corners, true, None);
    let mut to = vec![[37.0, 125.0], [36.0, 123.5], [38.7, 121.880]];
    to.extend([corners[1], [72.848, 155.5], [71.0, 157.4], [69.4, 156.9]]);
    let new = edited(&old, &to, &[(1, 3)]);
    stays(&old, &new, [72.848, 140.0], [72.848, 140.0]);
    stays(&old, &new, [50.0, 121.880], [50.0, 121.880]);
    for (corner, near) in [(corners[0], [36.0, 123.5]), (corners[2], [71.0, 157.4])] {
        let (p, _) = goes(&old, &new, corner).expect("is there");
        assert!(far(p, near) < 3.0, "{corner:?}: {p:?}");
    }
}

/// A plate 2.4 mm wide with cut corners, whose corners are then rounded by more than half of that: nodes that lie 0.001 mm apart do
/// not come in another order for it, and no tab goes to where the outline begins.
#[test]
fn a_narrow_plate_that_is_rounded_keeps_its_tabs_apart() {
    let plate = [
        [982.520, 278.916],
        [981.927, 278.323],
        [981.927, 269.005],
        [982.520, 268.412],
        [983.777, 268.412],
        [984.370, 269.005],
        [984.370, 278.323],
        [983.777, 278.916],
    ];
    let old = loop_from(&plate, true, None);
    let round = [
        [982.939, 278.916],
        [982.552, 278.839],
        [982.224, 278.619],
        [982.224, 278.620],
        [982.004, 278.291],
        [981.927, 277.904],
        [981.927, 269.424],
        [982.224, 268.708],
        [982.939, 268.412],
        [983.358, 268.412],
        [984.074, 268.708],
        [984.370, 269.424],
        [984.370, 277.904],
        [984.074, 278.620],
        [983.358, 278.916],
    ];
    // from every node, as where an outline begins must not matter
    for first in 0..round.len() {
        let mut round = round;
        round.rotate_left(first);
        let new = edited(&old, &round, &[]);
        stays(&old, &new, [984.370, 276.580], [984.370, 276.580]);
        stays(&old, &new, [981.927, 272.530], [981.927, 272.530]);
    }
}

/// The same with bevels: they take so much off the ends that the sides nearly fit the plate made shorter as well.
#[test]
fn a_narrow_plate_with_cut_corners_that_are_cut_again_keeps_its_start() {
    let plate = [
        [411.296, 332.486],
        [410.074, 331.265],
        [410.074, 323.203],
        [411.296, 321.981],
        [412.517, 323.203],
        [412.517, 331.265],
    ];
    let cut = [
        [411.907, 331.876],
        [410.685, 331.876],
        [410.074, 330.401],
        [410.074, 324.067],
        [410.685, 322.592],
        [411.907, 322.592],
        [412.517, 324.067],
        [412.517, 330.402],
    ];
    let old = loop_from(&plate, true, None);
    let new = edited(&old, &cut, &[]);
    for p in [[410.074, 329.052], [412.517, 325.0]] {
        stays(&old, &new, p, p);
    }
}

/// An outline that was made again in another size, all with new nodes: after rounding, the node it begins at lies on its last edge too.
#[test]
fn an_outline_made_again_in_another_size_keeps_places_apart() {
    let was = [
        [31.0, 45.0],
        [10.0, 44.0],
        [5.0, 56.0],
        [0.0, 20.0],
        [31.0, 0.0],
    ];
    let (x, y) = (39.0 / 31.0, 37.0 / 56.0);
    let mut to = was.map(|p| [p[0] * x, p[1] * y]);
    to[0][1] += 0.001;
    let old = loop_from(&was, true, None);
    let new = resized(&old, &to);
    for p in [[20.5, 44.5], [2.5, 38.0], [15.5, 10.0]] {
        let (q, _) = goes(&old, &new, p).expect("is there");
        assert!(far(q, [p[0] * x, p[1] * y]) < 0.01, "{p:?}: {q:?}");
    }
}

/// Every width of a long, narrow plate with round corners, of which each has more or fewer points than it had: a tab keeps its share
/// of the side, as the edit says that this is the plate in another size. Most of it lies where it lay, and that does not count.
#[test]
fn a_long_plate_in_another_size_keeps_every_share_of_its_sides() {
    for (w, h, r) in [
        (400.0, 60.0, 8.0),
        (300.0, 18.0, 2.0),
        (300.0, 18.0, 8.0),
        (120.0, 25.0, 4.0),
    ] {
        let old = crate::shapes::new_rect([0.0, 0.0], [w, h], r, None);
        for by in [0.995, 0.98, 0.95, 0.93, 0.9, 0.7, 1.01, 1.06, 1.4] {
            for (x, y) in [(by, 1.0), (by, by)] {
                let mut new = old.clone();
                crate::shapes::scale_about(&mut new, 0.0, 0.0, x, y);
                for (p, side) in [(0.1, 0.0), (0.5, h), (0.8, 0.0), (0.93, h)] {
                    let p = [r + p * (w - 2.0 * r), side];
                    let (q, moved) = goes(&old, &new, p).expect("is there");
                    let straight = (w - 2.0 * r) * x - 2.0 * r * (x.min(y) - x);
                    let want = [
                        r * x.min(y) + (p[0] - r) / (w - 2.0 * r) * straight,
                        side * y,
                    ];
                    assert!(
                        !moved && far(q, want) < 0.01,
                        "{w}x{h} by {x},{y}: {p:?} {q:?} {want:?}"
                    );
                }
            }
        }
    }
}
