//! Routes over grids, scattered holes and nested outlines, checked against what they promise: every place once, what lies inside
//! first, a grid in rows from the top, and never far from the shortest route.
use super::*;

fn holes(at: &[[f64; 2]]) -> Vec<Place<'static>> {
    at.iter().map(|&p| Place::point(p)).collect()
}

fn order(places: &[Place], from: [f64; 2]) -> Vec<usize> {
    let o = visit_order(places, from, &Cancel::never()).expect("not cancelled");
    let mut all = o.clone();
    all.sort_unstable();
    assert_eq!(
        all,
        (0..places.len()).collect::<Vec<_>>(),
        "each place once"
    );
    o
}

fn length(places: &[Place], route: &[usize], from: [f64; 2]) -> f64 {
    travel(places, route, from, None).1
}

/// Numbers that jump about, for a drawing order that says nothing.
fn scramble(n: usize) -> Vec<usize> {
    (0..n).map(|i| (i * 7919) % n).collect()
}

fn square(x: i64, y: i64, w: i64) -> Path {
    let (x, y, w) = (x * 1000, y * 1000, w * 1000);
    vec![[x, y], [x + w, y], [x + w, y + w], [x, y + w]]
}

fn outline(p: &Path) -> Place<'_> {
    Place::contour(p, true, [p[0][0] as f64 / S, p[0][1] as f64 / S])
}

#[test]
fn a_grid_is_swept_in_rows_from_the_top() {
    for (nx, ny) in [(4, 4), (7, 5), (10, 10), (40, 30)] {
        let at: Vec<[f64; 2]> = scramble(nx * ny)
            .into_iter()
            .map(|i| [(i % nx) as f64 * 20.0 + 5.0, (i / nx) as f64 * 20.0 + 5.0])
            .collect();
        let p = holes(&at);
        let o = order(&p, [0.0, 0.0]);
        let rows: Vec<i64> = o.iter().map(|&i| (at[i][1] / 20.0) as i64).collect();
        assert!(
            rows.windows(2).all(|w| w[1] == w[0] || w[1] == w[0] - 1),
            "{nx}x{ny}: {rows:?}"
        );
        // inside a row, and from a row to the next, always to a neighbour
        assert!(
            o.windows(2).all(|w| dist(at[w[0]], at[w[1]]) < 20.1),
            "{nx}x{ny}"
        );
    }
}

/// On a few places the way to the far side is most of the travel: the sweep starts at the side the tool is on.
#[test]
fn a_few_places_are_swept_from_the_near_side() {
    let at: Vec<[f64; 2]> = [2, 5, 0, 3, 1, 4]
        .map(|i| [(i % 2) as f64 * 20.0 + 5.0, (i / 2) as f64 * 20.0 + 5.0])
        .to_vec();
    let rows = |from| -> Vec<f64> {
        let o = order(&holes(&at), from);
        o.iter().map(|&i| at[i][1]).collect()
    };
    assert_eq!(rows([0.0, 0.0]), [5.0, 5.0, 25.0, 25.0, 45.0, 45.0]);
    assert_eq!(rows([0.0, 60.0]), [45.0, 45.0, 25.0, 25.0, 5.0, 5.0]);
}

/// Parts of a grid that are a little out of line still make rows.
#[test]
fn an_uneven_grid_is_still_swept_in_rows() {
    let paths: Vec<Path> = scramble(30)
        .into_iter()
        .map(|i| {
            let (c, r) = ((i % 6) as i64, (i / 6) as i64);
            square(c * 50 + (i as i64 * 3) % 5, r * 50 + (i as i64 * 5) % 7, 40)
        })
        .collect();
    let p: Vec<Place> = paths.iter().map(outline).collect();
    let rows: Vec<i64> = order(&p, [0.0, 0.0])
        .iter()
        .map(|&i| paths[i][0][1] / 50_000)
        .collect();
    assert!(rows.windows(2).all(|w| w[1] <= w[0]), "{rows:?}");
}

/// Scattered holes: no longer than going to the nearest one each time, which leaves holes behind and comes back for them.
#[test]
fn scattered_places_are_not_worse_than_nearest_first() {
    let mut s = 1u64;
    let mut r = || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (s >> 33) as f64 / (1u64 << 31) as f64
    };
    for n in [2, 3, 5, 12, 60, 300] {
        let at: Vec<[f64; 2]> = (0..n).map(|_| [r() * 400.0, r() * 300.0]).collect();
        let p = holes(&at);
        let near = crate::toolpath::geom::nearest_order(&at, [0.0, 0.0]);
        let (got, was) = (
            length(&p, &order(&p, [0.0, 0.0]), [0.0, 0.0]),
            length(&p, &near, [0.0, 0.0]),
        );
        // a sweep may be taken when it is a little longer; on many places the improved route has to win clearly
        let most = if n >= 60 { 0.95 } else { SWEEP_TOTAL };
        assert!(
            got <= was * most,
            "{n} holes: {got:.0} mm, nearest first {was:.0} mm"
        );
    }
}

/// Each part of a grid is finished before the next: its holes, then its outline.
#[test]
fn what_lies_inside_goes_first_part_by_part() {
    let mut paths = Vec::new();
    for i in scramble(12) {
        let (x, y) = ((i % 4) as i64 * 60, (i / 4) as i64 * 60);
        // the outline is drawn before its holes, one of which holds a part of its own
        paths.push((i, square(x, y, 50)));
        paths.push((i, square(x + 5, y + 5, 20)));
        paths.push((i, square(x + 10, y + 10, 8)));
        paths.push((i, square(x + 35, y + 35, 6)));
    }
    let p: Vec<Place> = paths.iter().map(|(_, q)| outline(q)).collect();
    let o = order(&p, [0.0, 0.0]);
    for part in o.chunks(4) {
        assert!(
            part.iter().all(|&i| paths[i].0 == paths[part[0]].0),
            "{o:?}"
        );
        assert_eq!(part[3] % 4, 0, "the outline last: {o:?}");
        let pos = |k| part.iter().position(|&i| i % 4 == k);
        assert!(
            pos(2) < pos(1),
            "the part in the hole before the hole: {o:?}"
        );
    }
}

/// Outlines that overlap can both hold a third: it goes before either, whichever is cut first.
#[test]
fn a_shape_inside_two_overlapping_outlines_goes_before_both() {
    let (a, b, c) = (square(0, 0, 50), square(30, 0, 60), square(35, 10, 5));
    for from in [[0.0, 0.0], [100.0, 0.0], [40.0, 60.0]] {
        assert_eq!(order(&[outline(&a), outline(&b), outline(&c)], from)[0], 2);
    }
}

#[test]
fn a_deep_nest_of_outlines_goes_from_the_inside_out() {
    let paths: Vec<Path> = (0..300).map(|i| square(i, i, 700 - 2 * i)).collect();
    let p: Vec<Place> = paths.iter().map(outline).collect();
    assert_eq!(order(&p, [0.0, 0.0]), (0..300).rev().collect::<Vec<_>>());
}

#[test]
fn a_cancelled_order_stops() {
    let at: Vec<[f64; 2]> = (0..200)
        .map(|i| [(i * 37 % 101) as f64, i as f64])
        .collect();
    assert!(visit_order(&holes(&at), [0.0, 0.0], &Cancel::after_checks(3)).is_err());
}
