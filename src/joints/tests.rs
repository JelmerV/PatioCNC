fn poly_area(p: &[[f64; 2]]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

fn crossings(p: &[[f64; 2]]) -> usize {
    let o = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let n = p.len();
    let mut bad = 0;
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            if o(c, d, a) * o(c, d, b) < -1e-9 && o(a, b, c) * o(a, b, d) < -1e-9 {
                bad += 1;
            }
        }
    }
    bad
}

#[test]
fn slots_on_neighbouring_edges_do_not_cross_at_their_corner() {
    let es = [Edge::Flat, Edge::Tabs, Edge::Slots];
    for clearance in [0.0, 0.1] {
        for a in 0..81usize {
            let e = [es[a % 3], es[a / 3 % 3], es[a / 9 % 3], es[a / 27]];
            let Some(p) = finger_outline(
                [0.0, 0.0, 95.96, 79.87],
                e,
                Fingers {
                    width: 10.0,
                    depth: 3.0,
                    clearance,
                },
            ) else {
                continue;
            };
            assert_eq!(crossings(&p), 0, "{e:?} clearance {clearance}");
            assert!(poly_area(&p) > 0.0, "{e:?}");
        }
    }
}

#[test]
fn slots_all_round_cut_the_union_of_the_notches() {
    let f = Fingers {
        width: 10.0,
        depth: 3.0,
        clearance: 0.0,
    };
    let p = finger_outline([0.0, 0.0, 100.0, 80.0], [Edge::Slots; 4], f).unwrap();
    let notch = |len: f64| {
        let n = finger_count(len, 10.0);
        n.div_ceil(2)
    }; // slots on an edge of that length
    let fw = |len: f64| len / finger_count(len, 10.0) as f64;
    let slots =
        2.0 * (notch(100.0) as f64 * fw(100.0) * 3.0) + 2.0 * (notch(80.0) as f64 * fw(80.0) * 3.0);
    // each corner has a slot on both of its edges, and the two overlap in a 3 x 3 square
    let expect = 100.0 * 80.0 - slots + 4.0 * 9.0;
    assert!(
        (poly_area(&p) - expect).abs() < 1e-6,
        "{} vs {}",
        poly_area(&p),
        expect
    );
}

use super::*;
use crate::shapes::{bbox, new_rect};

fn area_mm2(ls: &[LoopData]) -> f64 {
    // signed sum: outers add, holes subtract (the result is oriented as a region)
    ls.iter()
        .map(|l| {
            let p: Path = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
            clip::area(&p)
        })
        .sum::<f64>()
        .abs()
        / (S * S)
}

#[test]
fn a_square_pocket_gets_four_reliefs_that_reach_the_corners() {
    let sq = new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None);
    let (out, n) = dogbones(&[&sq], 3.0, Cut::Inside, None).unwrap();
    assert_eq!(n, 4);
    assert_eq!(out.len(), 1);
    // each relief adds a little to the area, and the shape stays inside a box a cutter radius larger on each side
    let a = area_mm2(&out);
    assert!(a > 400.0 + 4.0 * 0.3 && a < 400.0 + 4.0 * 5.0, "{a}");
    let b = bbox(&out[0]).unwrap();
    assert!(
        b[0] < 10.0 && b[0] > 10.0 - 1.5 && b[3] > 30.0 && b[3] < 30.0 + 1.5,
        "{b:?}"
    );
    // the cutter centre goes to 1.5 mm from the corner: the relief circle of radius 1.5 there passes through the corner
    let pts: Vec<[f64; 2]> = out[0]
        .pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
        .collect();
    let c = [10.0 + 1.5 * 0.5_f64.sqrt(), 10.0 + 1.5 * 0.5_f64.sqrt()];
    // some vertex of the result lies a radius from that centre and beyond the walls
    assert!(
        pts.iter()
            .any(|p| ((p[0] - c[0]).hypot(p[1] - c[1]) - 1.5).abs() < 0.05 && p[0] < 10.0),
        "overcut into the wall"
    );
}

#[test]
fn an_undercut_stops_the_relief_short_of_the_corner_for_a_press_fit() {
    let sq = new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None);
    let r = 1.5;
    let full = reliefs_with_undercut(&[&sq], 3.0, Cut::Inside, None, Relief::Dogbone, 0.0).unwrap();
    let under =
        reliefs_with_undercut(&[&sq], 3.0, Cut::Inside, None, Relief::Dogbone, 0.2).unwrap();
    assert_eq!(
        full.0,
        dogbones(&[&sq], 3.0, Cut::Inside, None).unwrap().0,
        "no undercut is the plain dogbone"
    );
    assert_eq!(under.1, 4);
    // smaller notches: less is cut beyond the square, but still something
    let (af, au) = (area_mm2(&full.0), area_mm2(&under.0));
    assert!(au > 400.0 + 0.1 && au < af, "{au} vs {af}");
    // the relief circle's centre is r + 0.2 from the corner on the diagonal, so it goes out (r + 0.03) - (r + 0.2)/sqrt 2 past the wall
    let b = bbox(&under.0[0]).unwrap();
    let expect = 10.0 + (r + 0.2) / 2.0_f64.sqrt() - (r + 0.03);
    assert!((b[0] - expect).abs() < 0.02, "{} vs {expect}", b[0]);
    // a huge undercut is held back: there is always a notch left for the cutter to enter
    let most =
        reliefs_with_undercut(&[&sq], 3.0, Cut::Inside, None, Relief::Dogbone, 50.0).unwrap();
    assert!(area_mm2(&most.0) > 400.0 + 0.01 && area_mm2(&most.0) < au);
    assert!((max_undercut(3.0) - 0.8 * 1.5 * (2.0_f64.sqrt() - 1.0)).abs() < 1e-12);
    // T-bones take it too: a shorter slot into the long wall
    let r_ = new_rect([0.0, 0.0], [40.0, 20.0], 0.0, None);
    let (tf, _) = reliefs(&[&r_], 3.0, Cut::Inside, None, Relief::TBone).unwrap();
    let (tu, _) =
        reliefs_with_undercut(&[&r_], 3.0, Cut::Inside, None, Relief::TBone, 0.3).unwrap();
    assert!(area_mm2(&tu) < area_mm2(&tf) && area_mm2(&tu) > 800.0);
}

#[test]
fn fingers_with_an_undercut_keep_it_when_refitted() {
    let spec = FingerSpec {
        id: 1,
        edges: [2, 0, 0, 0],
        width: 10.0,
        clearance: 0.0,
        depth: 3.0,
        dog: Some(3.175),
        undercut: Some(0.2),
    };
    let (full, n) = make_fingers(
        [0.0, 0.0, 100.0, 50.0],
        &FingerSpec {
            undercut: None,
            ..spec.clone()
        },
        None,
    )
    .unwrap();
    let (under, m) = make_fingers([0.0, 0.0, 100.0, 50.0], &spec, None).unwrap();
    assert_eq!(n, m);
    assert!(
        area_mm2(&under) > area_mm2(&full),
        "less is cut out of the plate"
    );
    assert!(under
        .iter()
        .all(|l| l.fj.as_ref().and_then(|f| f.undercut) == Some(0.2)));
    let refs: Vec<&LoopData> = under.iter().collect();
    match refit(&refs, 4.0) {
        Refit::Done(ls) => assert!(ls
            .iter()
            .all(|l| l.fj.as_ref().and_then(|f| f.undercut) == Some(0.2))),
        r => panic!("{r:?}"),
    }
}

#[test]
fn a_part_with_a_notch_gets_reliefs_only_in_the_notch_corners_when_cut_around() {
    // a 40 x 30 plate with a 10 x 5 notch in the top edge
    let plate = crate::shapes::new_poly(
        &[
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 30.0],
            [25.0, 30.0],
            [25.0, 25.0],
            [15.0, 25.0],
            [15.0, 30.0],
            [0.0, 30.0],
        ],
        true,
        None,
    )
    .unwrap();
    let (out, n) = dogbones(&[&plate], 3.0, Cut::Outside, None).unwrap();
    assert_eq!(n, 2, "the two corners at the bottom of the notch");
    // material is taken out of the plate
    assert!(
        area_mm2(&out) < 40.0 * 30.0 - 50.0 && area_mm2(&out) > 40.0 * 30.0 - 50.0 - 4.0 * 3.0,
        "{}",
        area_mm2(&out)
    );
    // cut inside (a pocket of this shape) the same corners are the outer ones: six corners of the outline are convex
    let (_, m) = dogbones(&[&plate], 3.0, Cut::Inside, None).unwrap();
    assert_eq!(m, 6);
}

#[test]
fn holes_inside_a_pocket_count_from_the_region_not_the_shape() {
    let outer = new_rect([0.0, 0.0], [40.0, 40.0], 0.0, None);
    let island = new_rect([15.0, 15.0], [25.0, 25.0], 0.0, None);
    // an island in a pocket: its corners point into the pocket, so only the four outer corners are inside corners
    let (out, n) = dogbones(&[&outer, &island], 3.0, Cut::Inside, None).unwrap();
    assert_eq!(n, 4);
    assert_eq!(out.len(), 2, "the pocket and the island");
    // a hole in a part, cut around: the hole's corners are the part's reflex corners
    let (_, m) = dogbones(&[&outer, &island], 3.0, Cut::Outside, None).unwrap();
    assert_eq!(m, 4);
}

#[test]
fn round_shapes_obtuse_corners_and_bad_sizes_get_nothing() {
    let circle = crate::shapes::new_ellipse([10.0, 10.0], [30.0, 30.0], None);
    assert!(dogbones(&[&circle], 3.0, Cut::Inside, None).is_none());
    // a hexagon's 120 degree corners still need a relief for a nut to go in; the 150 degree corners of a 12-sided shape do not
    let hex = crate::shapes::new_polygon([0.0, 0.0], 10.0, 0.0, 6, None, None).unwrap();
    assert_eq!(dogbones(&[&hex], 3.0, Cut::Inside, None).unwrap().1, 6);
    let dodecagon = crate::shapes::new_polygon([0.0, 0.0], 10.0, 0.0, 12, None, None).unwrap();
    assert!(dogbones(&[&dodecagon], 3.0, Cut::Inside, None).is_none());
    let sq = new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
    assert!(dogbones(&[&sq], 0.0, Cut::Inside, None).is_none());
    assert!(dogbones(&[], 3.0, Cut::Inside, None).is_none());
    let line = crate::shapes::new_poly(&[[0.0, 0.0], [5.0, 5.0]], false, None).unwrap();
    assert!(dogbones(&[&line], 3.0, Cut::Inside, None).is_none());
}

#[test]
fn finger_counts_are_odd_and_near_the_wanted_width() {
    assert_eq!(finger_count(100.0, 10.0), 11);
    assert_eq!(finger_count(100.0, 12.0), 9);
    assert_eq!(finger_count(100.0, 9.0), 11);
    assert_eq!(finger_count(5.0, 10.0), 3);
    for len in [20.0, 37.5, 80.0, 123.4] {
        for w in [3.0, 6.0, 10.0] {
            assert_eq!(finger_count(len, w) % 2, 1);
        }
    }
}

fn poly(pts: &[[f64; 2]]) -> Path {
    pts.iter()
        .map(|p| [(p[0] * S).round() as i64, (p[1] * S).round() as i64])
        .collect()
}

#[test]
fn tabs_fit_the_slots_of_the_plate_they_meet_with_the_clearance_to_spare() {
    let f = Fingers {
        width: 10.0,
        depth: 3.0,
        clearance: 0.1,
    };
    // plate A (above the line y = 0) has tabs on its bottom edge, standing out below it; plate B (below the line) has slots in its top edge
    let a = finger_outline(
        [0.0, 0.0, 90.0, 40.0],
        [Edge::Tabs, Edge::Flat, Edge::Flat, Edge::Flat],
        f,
    )
    .unwrap();
    let b = finger_outline(
        [0.0, -40.0, 90.0, 0.0],
        [Edge::Flat, Edge::Flat, Edge::Slots, Edge::Flat],
        f,
    )
    .unwrap();
    // 9 fingers: 5 tabs, 5 slots
    assert_eq!(a.len(), 4 + 5 * 4 - 2, "{}", a.len());
    let (pa, pb) = (poly(&a), poly(&b));
    let ra = clip::simplify_even_odd(std::slice::from_ref(&pa));
    let rb = clip::simplify_even_odd(std::slice::from_ref(&pb));
    let both = clip::boolean(BoolKind::Intersect, &ra, &rb);
    let overlap: f64 = both.iter().map(|p| clip::area(p)).sum::<f64>().abs() / (S * S);
    assert!(overlap < 1e-6, "the plates overlap by {overlap} mm2");
    // what is left of the slots round the tabs is the clearance: 0.05 mm each side of a tab (end slots touch one wall only at the corners)
    let area = |p: &Path| clip::area(p).abs() / (S * S);
    let (aa, ab) = (area(&pa), area(&pb));
    assert!((aa - (90.0 * 40.0 + 5.0 * 10.0 * 3.0)).abs() < 1e-3, "{aa}");
    assert!(
        (ab - (90.0 * 40.0
            - (5.0 * 10.0 * 3.0 + 3.0 * (4.0 * 0.1) + 2.0 * 0.05 * 3.0 * 0.0 + 0.0)))
            .abs()
            < 1.0,
        "{ab}"
    );
    let gap = 90.0 * 40.0 - ab - 5.0 * 10.0 * 3.0;
    assert!(
        gap > 0.0 && gap < 5.0 * 0.1 * 3.0 + 1e-6,
        "clearance area {gap}"
    );
}

#[test]
fn a_plate_with_all_four_edges_cut_is_a_simple_closed_outline() {
    let f = Fingers {
        width: 8.0,
        depth: 3.0,
        clearance: 0.0,
    };
    let o = finger_outline(
        [0.0, 0.0, 60.0, 40.0],
        [Edge::Tabs, Edge::Slots, Edge::Tabs, Edge::Slots],
        f,
    )
    .unwrap();
    let p = poly(&o);
    let r = clip::simplify_even_odd(std::slice::from_ref(&p));
    assert_eq!(r.len(), 1, "the outline crosses itself");
    assert!(clip::area(&p) > 0.0, "counter-clockwise");
    // too thin to cut
    assert!(finger_outline(
        [0.0, 0.0, 60.0, 5.0],
        [Edge::Tabs, Edge::Flat, Edge::Tabs, Edge::Flat],
        f
    )
    .is_none());
    assert!(
        finger_outline([0.0, 0.0, 60.0, 40.0], [Edge::Flat; 4], f)
            .unwrap()
            .len()
            == 4
    );
}

fn inside(poly: &[[f64; 2]], x: f64, y: f64) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// Every cell of the box's walls is filled by exactly one plate, and no cell elsewhere is.
fn check_box(b: BoxSpec) {
    let ps = box_panels(b).unwrap();
    let t = b.t;
    let (xl, yl) = (
        divider_positions(b.w, b.div_w, t),
        divider_positions(b.d, b.div_d, t),
    );
    let wall = |x: f64, y: f64, z: f64| {
        let in_x = x < t || x > b.w - t;
        let in_y = y < t || y > b.d - t;
        let bottom = z < t;
        let top = b.lid && z > b.h - t;
        let div = z > t
            && z < b.h - t
            && (xl
                .iter()
                .any(|&d| x > d && x < d + t && y > t && y < b.d - t)
                || yl
                    .iter()
                    .any(|&d| y > d && y < d + t && x > t && x < b.w - t));
        in_x || in_y || bottom || top || div
    };
    let (mut bad, mut cells) = (0, 0);
    let step = 1.0;
    let (nx, ny, nz) = (
        (b.w / step) as usize,
        (b.d / step) as usize,
        (b.h / step) as usize,
    );
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let (x, y, z) = (
                    (i as f64 + 0.5) * step,
                    (j as f64 + 0.5) * step,
                    (k as f64 + 0.5) * step,
                );
                let hit = |p: &Panel, u: f64, v: f64| {
                    inside(&p.outline, u, v) && !p.holes.iter().any(|h| inside(h, u, v))
                };
                let n = ps
                    .iter()
                    .filter(|p| match p.side {
                        Side::Front => y < t && hit(p, x, z),
                        Side::Back => y > b.d - t && hit(p, x, z),
                        Side::Left => x < t && hit(p, y, z),
                        Side::Right => x > b.w - t && hit(p, y, z),
                        Side::Bottom => z < t && hit(p, x, y),
                        Side::Top => z > b.h - t && hit(p, x, y),
                        Side::Divider => match p.pos {
                            Some((true, d)) => x > d && x < d + t && hit(p, y, z),
                            Some((false, d)) => y > d && y < d + t && hit(p, x, z),
                            None => false,
                        },
                    })
                    .count();
                let want = if wall(x, y, z) { 1 } else { 0 };
                let n = if n > 0 && !wall(x, y, z) { 99 } else { n };
                cells += 1;
                if n != want {
                    bad += 1;
                }
            }
        }
    }
    assert_eq!(bad, 0, "{bad} of {cells} cells are overlapped or empty");
}

#[test]
fn the_plates_of_a_closed_box_fill_its_walls_exactly() {
    check_box(BoxSpec {
        w: 96.0,
        d: 56.0,
        h: 36.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: true,
        div_w: 0,
        div_d: 0,
    });
}

#[test]
fn the_plates_of_an_open_box_fill_its_walls_exactly() {
    check_box(BoxSpec {
        w: 96.0,
        d: 56.0,
        h: 33.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: false,
        div_w: 0,
        div_d: 0,
    });
    // sizes that do not divide evenly into fingers still have no overlap or gap
    check_box(BoxSpec {
        w: 100.0,
        d: 61.0,
        h: 40.0,
        t: 3.0,
        finger: 9.0,
        clearance: 0.0,
        lid: true,
        div_w: 0,
        div_d: 0,
    });
}

#[test]
fn a_box_too_small_for_its_material_is_refused() {
    assert!(box_panels(BoxSpec {
        w: 10.0,
        d: 56.0,
        h: 30.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: true,
        div_w: 0,
        div_d: 0
    })
    .is_err());
    assert!(box_panels(BoxSpec {
        w: 50.0,
        d: 50.0,
        h: 30.0,
        t: 0.0,
        finger: 10.0,
        clearance: 0.0,
        lid: true,
        div_w: 0,
        div_d: 0
    })
    .is_err());
}

#[test]
fn layout_wraps_rows() {
    let ps = box_panels(BoxSpec {
        w: 60.0,
        d: 40.0,
        h: 30.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.1,
        lid: true,
        div_w: 0,
        div_d: 0,
    })
    .unwrap();
    assert_eq!(ps.len(), 6);
    let pos = layout(&ps, 5.0, 150.0);
    assert!(pos.iter().all(|p| p[0] + 1.0 > 0.0));
    assert!(
        pos.iter().any(|p| p[1] > 0.0),
        "narrow stock needs a second row"
    );
    let one = layout(&ps, 5.0, 10_000.0);
    assert!(one.iter().all(|p| p[1] == 0.0));
}

#[test]
fn a_tbone_goes_into_the_longer_wall_only() {
    let r = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
    let (out, n) = reliefs(&[&r], 3.0, Cut::Inside, None, Relief::TBone).unwrap();
    assert_eq!(n, 4);
    let b = bbox(&out[0]).unwrap();
    // the long walls (bottom and top) are cut into by about a radius; the short ones are not
    assert!(
        (b[0] - 10.0).abs() < 0.05 && (b[2] - 40.0).abs() < 0.05,
        "{b:?}"
    );
    assert!(
        (b[1] - (10.0 - 1.53)).abs() < 0.02 && (b[3] - (30.0 + 1.53)).abs() < 0.02,
        "{b:?}"
    );
    // a hexagon's corners are not right angles: it gets dogbones instead
    let hex = crate::shapes::new_polygon([0.0, 0.0], 10.0, 0.0, 6, None, None).unwrap();
    assert_eq!(
        reliefs(&[&hex], 3.0, Cut::Inside, None, Relief::TBone)
            .unwrap()
            .1,
        6
    );
}

#[test]
fn dividers_sit_in_slots_and_fill_their_place_exactly() {
    // two dividers splitting the width, with a lid; and one splitting the depth, open
    check_box(BoxSpec {
        w: 99.0,
        d: 66.0,
        h: 36.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: true,
        div_w: 1,
        div_d: 0,
    });
    check_box(BoxSpec {
        w: 99.0,
        d: 63.0,
        h: 39.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: false,
        div_w: 0,
        div_d: 1,
    });
    let ps = box_panels(BoxSpec {
        w: 120.0,
        d: 80.0,
        h: 40.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.05,
        lid: false,
        div_w: 2,
        div_d: 0,
    })
    .unwrap();
    assert_eq!(ps.iter().filter(|p| p.side == Side::Divider).count(), 2);
    assert!(
        ps.iter()
            .find(|p| p.side == Side::Front)
            .unwrap()
            .holes
            .len()
            >= 2
    );
    // too crowded or too low
    assert!(box_panels(BoxSpec {
        w: 40.0,
        d: 80.0,
        h: 40.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: false,
        div_w: 4,
        div_d: 0
    })
    .is_err());
    assert!(box_panels(BoxSpec {
        w: 120.0,
        d: 80.0,
        h: 15.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: false,
        div_w: 1,
        div_d: 0
    })
    .is_err());
}

#[test]
fn dividers_in_both_directions_cross_in_half_laps() {
    // one each way, closed and open; two by one, with clearance zero so every cell can be checked
    check_box(BoxSpec {
        w: 99.0,
        d: 63.0,
        h: 36.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: true,
        div_w: 1,
        div_d: 1,
    });
    check_box(BoxSpec {
        w: 129.0,
        d: 63.0,
        h: 39.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.0,
        lid: false,
        div_w: 2,
        div_d: 1,
    });
    // with clearance the plates still come out whole
    let ps = box_panels(BoxSpec {
        w: 120.0,
        d: 80.0,
        h: 40.0,
        t: 3.0,
        finger: 10.0,
        clearance: 0.05,
        lid: false,
        div_w: 2,
        div_d: 2,
    })
    .unwrap();
    assert_eq!(ps.iter().filter(|p| p.side == Side::Divider).count(), 4);
    // a crossing divider has a slot cut in from one edge: its outline is not just a rectangle with tabs
    let (a, b) = (
        ps.iter().find(|p| p.pos.is_some_and(|q| q.0)).unwrap(),
        ps.iter().find(|p| p.pos.is_some_and(|q| !q.0)).unwrap(),
    );
    assert!(a.outline.len() > 20 && b.outline.len() > 20);
}

/// Ext 5e: a set with dogbones (many short edges round each relief), turned and mirrored, is cut again in its frame: the same
/// as cutting the upright set and turning that, within 1 µm, with each shape's layer, group and direction kept.
#[test]
fn a_turned_and_mirrored_set_with_dogbones_is_refitted_in_its_frame() {
    let spec = FingerSpec {
        id: 1,
        edges: [2, 1, 0, 1],
        width: 12.0,
        clearance: 0.05,
        depth: 6.0,
        dog: Some(3.175),
        undercut: Some(0.1),
    };
    let bx = [10.0, 20.0, 130.0, 95.0];
    let place = |ls: &mut Vec<LoopData>| {
        for l in ls.iter_mut() {
            crate::shapes::rotate_about(l, 40.0, -5.0, 27.0);
            crate::shapes::mirror_y(l, 12.5);
        }
    };
    let (mut set, _) = make_fingers(bx, &spec, None).unwrap();
    place(&mut set);
    for l in &mut set {
        l.lay = Some(crate::ids::LayerId::from_wire(3));
        l.ug = Some(7);
    }
    let refs: Vec<&LoopData> = set.iter().collect();
    let Refit::Done(got) = refit(&refs, 9.0) else {
        panic!("not refitted")
    };
    let (mut want, _) = make_fingers(
        bx,
        &FingerSpec {
            depth: 9.0,
            ..spec.clone()
        },
        None,
    )
    .unwrap();
    place(&mut want);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(
            (g.lay, g.ug),
            (Some(crate::ids::LayerId::from_wire(3)), Some(7))
        );
        assert_eq!(g.fj.as_ref().map(|s| s.depth), Some(9.0));
        assert_eq!(g.pts.len(), w.pts.len());
        let off = g.pts.iter().zip(&w.pts).map(|(a, b)| (a - b).abs()).max();
        assert!(off.is_some_and(|o| o <= 1), "off by {off:?}");
    }
}

/// A set whose loops were reversed (or whose start moved) is still the tool's set: it is cut again, running the same way
/// and starting at the same corner.
#[test]
fn a_reversed_set_keeps_its_direction_and_start() {
    let spec = FingerSpec {
        id: 1,
        edges: [1, 2, 0, 0],
        width: 10.0,
        clearance: 0.0,
        depth: 5.0,
        dog: None,
        undercut: None,
    };
    let bx = [0.0, 0.0, 80.0, 40.0];
    let (mut set, _) = make_fingers(bx, &spec, None).unwrap();
    let pairs = |l: &LoopData| -> Vec<[i64; 2]> { l.pts.chunks(2).map(|c| [c[0], c[1]]).collect() };
    let mut p = pairs(&set[0]);
    p.reverse();
    p.rotate_left(3);
    set[0].pts = p.iter().flatten().copied().collect();
    let refs: Vec<&LoopData> = set.iter().collect();
    let Refit::Done(once) = refit(&refs, 7.0) else {
        panic!("not refitted")
    };
    assert!(crate::clip::area(&pairs(&once[0])) < 0.0, "still clockwise");
    let refs: Vec<&LoopData> = once.iter().collect();
    let Refit::Done(back) = refit(&refs, 5.0) else {
        panic!("not refitted back")
    };
    assert_eq!(back[0].pts, set[0].pts, "back where it started");
}
