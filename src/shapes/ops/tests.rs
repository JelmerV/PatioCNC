use super::*;
use crate::shapes::*;
use crate::{generate, load_project, save_project, Units};
use std::f64::consts::PI;

mod tabs;

#[test]
fn mirroring_a_selection_flips_it_about_its_own_centre() {
    let mut loops = vec![
        new_rect([10.0, 20.0], [30.0, 40.0], 0.0, None),
        new_rect([50.0, 20.0], [60.0, 25.0], 0.0, None),
    ];
    for (i, l) in loops.iter_mut().enumerate() {
        l.id = crate::ids::ObjectId::from_wire((i + 1) as u64);
    }
    let sel: Selection = [1, 2].into_iter().map(ObjectId::from_wire).collect();
    let mut ops: Vec<Operation> = vec![];
    assert!(mirror_selection(&mut loops, &mut ops, &sel, true, &[]));
    // the pair spans x 10 to 60, so the left rectangle (10..30) lands on 40..60 and the right one (50..60) on 10..20; y stays
    let b0 = bbox(&loops[0]).unwrap();
    let b1 = bbox(&loops[1]).unwrap();
    assert!(
        (b0[0] - 40.0).abs() < 1e-6
            && (b0[2] - 60.0).abs() < 1e-6
            && (b0[1] - 20.0).abs() < 1e-6
            && (b0[3] - 40.0).abs() < 1e-6,
        "{b0:?}"
    );
    assert!(
        (b1[0] - 10.0).abs() < 1e-6 && (b1[2] - 20.0).abs() < 1e-6,
        "{b1:?}"
    );
    assert!(mirror_selection(&mut loops, &mut ops, &sel, false, &[]));
    let b0 = bbox(&loops[0]).unwrap();
    assert!(
        (b0[1] - 20.0).abs() < 1e-6 && (b0[3] - 40.0).abs() < 1e-6,
        "the pair spans y 20 to 40, so a top-bottom mirror keeps this one in place: {b0:?}"
    );
    assert!(!mirror_selection(
        &mut loops,
        &mut ops,
        &std::collections::BTreeSet::new(),
        true,
        &[]
    ));
}

#[test]
fn mirror_y_flips_top_to_bottom() {
    let mut l = new_poly(&[[0.0, 0.0], [10.0, 0.0], [10.0, 4.0]], true, None).unwrap();
    mirror_y(&mut l, 5.0);
    let b = bbox(&l).unwrap();
    assert!((b[1] - 6.0).abs() < 1e-6 && (b[3] - 10.0).abs() < 1e-6);
    assert_eq!(l.pts.len(), 6);
}

#[test]
fn notes_are_saved_with_the_project() {
    let mut f = blank_project();
    f.data.notes = "Cherry, vacuum table".into();
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    assert_eq!(back.data.notes, "Cherry, vacuum table");
}

fn area_mm2(l: &LoopData) -> f64 {
    crate::clip::area(&l.path()).abs() / (S * S)
}

#[test]
fn only_the_chosen_corners_are_rounded() {
    let sq = new_poly(
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        true,
        OperationId::from_wire(1),
    )
    .unwrap();
    let mut only = std::collections::BTreeSet::new();
    only.insert(2usize);
    let (c, n, _) = round_corners_at(&sq, CornerKind::Chamfer, 2.0, Some(&only)).unwrap();
    assert_eq!(n, 1);
    assert_eq!(c.pts.len() / 2, 5); // three corners stay, one becomes two points
                                    // an empty choice does nothing
    assert!(round_corners_at(
        &sq,
        CornerKind::Chamfer,
        2.0,
        Some(&std::collections::BTreeSet::new())
    )
    .is_none());
}

#[test]
fn corners_are_rounded_and_bevelled() {
    let sq = new_rect([0.0, 0.0], [20.0, 20.0], 0.0, OperationId::from_wire(1));
    assert_eq!(corner_count(&sq), 4);
    assert_eq!(
        corner_count(&new_circle([5.0, 5.0], 3.0, OperationId::from_wire(1))),
        0
    );
    assert_eq!(
        corner_count(&new_ellipse(
            [0.0, 0.0],
            [10.0, 6.0],
            OperationId::from_wire(1)
        )),
        0
    );
    let (f, n, lim) = round_corners(&sq, CornerKind::Fillet, 3.0).unwrap();
    assert_eq!((n, lim), (4, 0));
    assert!(
        (area_mm2(&f) - (400.0 - (4.0 - PI) * 9.0)).abs() < 0.5,
        "{}",
        area_mm2(&f)
    ); // the arc is a polygon within 0.02 mm of the true one
    let b = bbox(&f).unwrap();
    assert!(b[0] >= -1e-6 && b[1] >= -1e-6 && b[2] <= 20.0 + 1e-6 && b[3] <= 20.0 + 1e-6);
    let (c, n, _) = round_corners(&sq, CornerKind::Chamfer, 2.0).unwrap();
    assert_eq!(n, 4);
    assert!(
        (area_mm2(&c) - 392.0).abs() < 1e-3,
        "{} {:?}",
        area_mm2(&c),
        c.pts
    );
    // too big for the sides: every corner shrinks to what fits (a full semicircle-ish round)
    let (big, _, lim) = round_corners(&sq, CornerKind::Fillet, 15.0).unwrap();
    assert_eq!(lim, 4);
    assert!((area_mm2(&big) - (400.0 - (4.0 - PI) * 100.0)).abs() < 3.0);
    // an open L: only the inner vertex is a corner
    let l = new_poly(
        &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]],
        false,
        OperationId::from_wire(1),
    )
    .unwrap();
    assert_eq!(corner_count(&l), 1);
    let (lr, n, _) = round_corners(&l, CornerKind::Chamfer, 2.0).unwrap();
    assert_eq!(n, 1);
    assert_eq!(lr.pts.len() / 2, 4);
    assert!(!lr.closed());
    // smooth outlines have no corners
    assert!(round_corners(&sq_to_circleish(), CornerKind::Fillet, 1.0).is_none());
}

fn sq_to_circleish() -> LoopData {
    let mut l = new_ellipse([0.0, 0.0], [10.0, 6.0], OperationId::from_wire(1));
    l.el = None; // a plain polygon, as after node editing
    l
}

#[test]
fn rotation_turns_a_shape_about_a_point() {
    let mut l = new_rect([10.0, 0.0], [20.0, 4.0], 0.0, OperationId::from_wire(1));
    rotate_about(&mut l, 0.0, 0.0, 90.0);
    let b = bbox(&l).unwrap();
    assert!(
        (b[0] + 4.0).abs() < 1e-3
            && (b[1] - 10.0).abs() < 1e-3
            && b[2].abs() < 1e-3
            && (b[3] - 20.0).abs() < 1e-3,
        "{b:?}"
    );
    assert!(l.rc.is_none());
    let mut c = new_circle([5.0, 0.0], 2.0, OperationId::from_wire(1));
    rotate_about(&mut c, 0.0, 0.0, 180.0);
    assert!(is_circle(&c));
    let bc = bbox(&c).unwrap();
    assert!((bc[0] + 7.0).abs() < 1e-3, "{bc:?}");
}

#[test]
fn rect_bbox_and_radius() {
    let l = new_rect([10.0, 20.0], [50.0, 40.0], 5.0, OperationId::from_wire(1));
    assert_eq!(bbox(&l).unwrap(), [10.0, 20.0, 50.0, 40.0]);
    assert_eq!(l.rc, Some(5.0));
    let l2 = new_rect([0.0, 0.0], [10.0, 4.0], 99.0, OperationId::from_wire(1));
    assert_eq!(l2.rc, Some(2.0)); // clamped
    assert_eq!(
        new_rect([0.0, 0.0], [10.0, 4.0], 0.0, OperationId::from_wire(1))
            .pts
            .len(),
        8
    );
}

#[test]
fn polygons_and_stars() {
    let hex = new_polygon([0.0, 0.0], 10.0, 0.0, 6, None, OperationId::from_wire(1)).unwrap();
    assert_eq!(hex.pts.len(), 12);
    assert_eq!(&hex.pts[0..2], &[10000, 0]);
    let star = new_polygon(
        [5.0, 5.0],
        10.0,
        std::f64::consts::FRAC_PI_2,
        5,
        Some(0.5),
        OperationId::from_wire(1),
    )
    .unwrap();
    assert_eq!(star.pts.len(), 20);
    assert_eq!(&star.pts[0..2], &[5000, 15000]); // the first point is straight up
    assert!(new_polygon([0.0, 0.0], 0.0, 0.0, 6, None, OperationId::from_wire(1)).is_none());
    assert_eq!(
        new_polygon([0.0, 0.0], 5.0, 0.0, 1, None, OperationId::from_wire(1))
            .unwrap()
            .pts
            .len(),
        6
    ); // at least a triangle
}

#[test]
fn points_are_shapes_that_keep_their_size() {
    let mut p = new_point([10.0, 20.0], OperationId::from_wire(3));
    assert!(is_point(&p) && p.first_operation() == OperationId::from_wire(3) && p.closed());
    translate(&mut p, 5.0, 0.0);
    let b = bbox(&p).unwrap();
    assert!(((b[0] + b[2]) / 2.0 - 15.0).abs() < 1e-6);
    scale_about(&mut p, 0.0, 0.0, 4.0, 4.0);
    let b = bbox(&p).unwrap();
    assert!(is_point(&p) && (b[2] - b[0]) < 0.5 && ((b[0] + b[2]) / 2.0 - 60.0).abs() < 1e-6);
}

#[test]
fn bolt_circle_spaces_points_evenly() {
    let v = bolt_circle([50.0, 50.0], 20.0, 0.0, 4, 360.0, OperationId::from_wire(2));
    assert_eq!(v.len(), 4);
    assert!(v
        .iter()
        .all(|l| is_point(l) && l.first_operation() == OperationId::from_wire(2)));
    let cs: Vec<[f64; 2]> = v
        .iter()
        .map(|l| {
            let b = bbox(l).unwrap();
            [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
        })
        .collect();
    assert!((cs[0][0] - 70.0).abs() < 1e-3 && (cs[0][1] - 50.0).abs() < 1e-3);
    assert!((cs[1][0] - 50.0).abs() < 1e-3 && (cs[1][1] - 70.0).abs() < 1e-3);
    assert!(bolt_circle([0.0, 0.0], 0.0, 0.0, 4, 360.0, None).is_empty());
    // a quarter arc: the last hole sits at the end of the arc, 90 degrees round
    let q = bolt_circle([0.0, 0.0], 10.0, 0.0, 3, 90.0, None);
    let c = |l: &LoopData| {
        let b = bbox(l).unwrap();
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    };
    assert!((c(&q[2])[0]).abs() < 1e-3 && (c(&q[2])[1] - 10.0).abs() < 1e-3);
    assert!((c(&q[1])[0] - 7.071).abs() < 1e-2);
    // negative sweeps go clockwise
    let cw = bolt_circle([0.0, 0.0], 10.0, 0.0, 2, -90.0, None);
    assert!((c(&cw[1])[1] + 10.0).abs() < 1e-3);
}

#[test]
fn point_grid_fills_the_box() {
    let g = point_grid([10.0, 10.0], [30.0, 20.0], 3, 2, OperationId::from_wire(1));
    assert_eq!(g.len(), 6);
    let c = |l: &LoopData| {
        let b = bbox(l).unwrap();
        [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
    };
    assert!(
        (c(&g[0])[0] - 10.0).abs() < 1e-3
            && (c(&g[1])[0] - 20.0).abs() < 1e-3
            && (c(&g[2])[0] - 30.0).abs() < 1e-3
    );
    assert!((c(&g[3])[1] - 20.0).abs() < 1e-3);
    // dragging towards the lower left works the same way
    let r = point_grid([30.0, 20.0], [10.0, 10.0], 2, 1, None);
    assert!((c(&r[1])[0] - 10.0).abs() < 1e-3 && (c(&r[1])[1] - 20.0).abs() < 1e-3);
}

#[test]
fn circle_flags() {
    let c = new_circle([5.0, 5.0], 3.0, None);
    assert!(is_circle(&c) && c.el.is_some());
    let b = bbox(&c).unwrap();
    assert!((b[2] - b[0] - 6.0).abs() < 0.01);
    assert!(!is_circle(&new_ellipse([0.0, 0.0], [10.0, 4.0], None)));
}

/// The Circle tool's native circle (CV2d increment 4) is a circle wherever a drawn one was: no corners, left alone by Clean
/// up, and its box is the circle's own, not its lowering's (whose points can miss the top by the lowering tolerance).
#[test]
fn a_native_circle_is_a_circle_with_its_own_box() {
    let c = circle_shape([100.0, 100.0], 6.0).unwrap();
    assert!(is_circle(&c) && c.is_native() && c.cr.is_none());
    assert_eq!(bbox(&c), Some([94.0, 94.0, 106.0, 106.0]));
    // the lowering alone gives a smaller box: the case the native box is for
    let lowered = new_poly(&points(&c), true, None).unwrap();
    let lb = bbox(&lowered).unwrap();
    assert!(lb[3] < 106.0 - 1e-3 || lb[1] > 94.0 + 1e-3, "{lb:?}");
    assert_eq!(corner_count(&c), 0);
    let mut v = vec![c.clone()];
    assert_eq!(
        crate::cleanup::simplify(&mut v, &[0].into_iter().collect(), 0.5),
        0
    );
    assert!(v[0].is_native());
    assert!(circle_shape([0.0, 0.0], 0.0).is_none());
}

#[test]
fn scaling_rebuilds_rect_and_moves() {
    let mut l = new_rect([0.0, 0.0], [20.0, 10.0], 4.0, OperationId::from_wire(1));
    let old = bbox(&l).unwrap();
    fit_to_bbox(&mut [&mut l], old, [5.0, 5.0, 65.0, 35.0]);
    let b = bbox(&l).unwrap();
    for (x, y) in b.iter().zip([5.0, 5.0, 65.0, 35.0]) {
        assert!((x - y).abs() < 1e-3, "{b:?}");
    }
    assert!((l.rc.unwrap() - 12.0).abs() < 1e-3);
    let mut c = new_circle([0.0, 0.0], 5.0, None);
    let ob = bbox(&c).unwrap();
    fit_to_bbox(&mut [&mut c], ob, [0.0, 0.0, 20.0, 10.0]);
    assert!(!is_circle(&c));
}

#[test]
fn picking() {
    let ls = vec![
        new_rect([0.0, 0.0], [100.0, 100.0], 0.0, None),
        new_rect([40.0, 40.0], [60.0, 60.0], 0.0, None),
    ];
    assert_eq!(pick(&ls, [0.2, 50.0], 1.0), Some(0)); // on the outer edge
    assert_eq!(pick(&ls, [40.5, 50.0], 1.0), Some(1)); // on the inner edge
    assert_eq!(pick(&ls, [50.0, 50.0], 1.0), None); // inside both
    assert_eq!(pick(&ls, [20.0, 20.0], 1.0), None);
    assert_eq!(pick(&ls, [200.0, 200.0], 1.0), None);
}

#[test]
fn poly_rules() {
    assert!(new_poly(&[[0.0, 0.0], [0.0, 0.0]], false, None).is_none());
    let l = new_poly(&[[0.0, 0.0], [5.0, 0.0]], true, None).unwrap();
    assert!(!l.closed()); // two points can't close
    assert!(new_poly(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], true, None)
        .unwrap()
        .closed());
}

#[test]
fn save_load_generate_roundtrip() {
    let mut p = blank_project();
    p.data.oid = 1;
    p.data.act = OperationId::from_wire(1);
    p.data.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p: default_op_params(&p.data.tools[1].id.clone()),
    });
    p.data.loops.push(new_rect(
        [20.0, 20.0],
        [80.0, 60.0],
        5.0,
        OperationId::from_wire(1),
    ));
    p.data
        .loops
        .push(new_circle([100.0, 40.0], 10.0, OperationId::from_wire(1)));
    let s = save_project(&p).unwrap();
    assert!(
        !s.contains("null"),
        "no nulls expected for the browser app: {s}"
    );
    let q = load_project(&s).unwrap();
    assert_eq!(q.data.loops.len(), 2);
    let out = generate(&q.data, Units::Metric).unwrap();
    assert!(out.lines.iter().any(|l| l.starts_with("G1")));
    assert!(out.cut_len_mm > 100.0);
}

#[test]
fn a_new_operation_of_another_kind_does_not_take_a_through_cut_depth() {
    // U0 audit P0-1: a pocket added after an 18 mm through-cut on 18 mm stock was 18 mm deep, and the checks stayed green
    let mut d = blank_project().data;
    d.stock.t = 18.0;
    let tool = d.tools[0].id.clone();
    let mut through = default_op_params(&tool);
    through.depth = 18.0;
    d.ops.push(Operation {
        id: crate::ids::OperationId::from_wire(1).expect("an id"),
        name: String::new(),
        p: through,
    });
    for kind in [OpKind::Pocket, OpKind::VCarve, OpKind::Drill, OpKind::Flute] {
        let p = new_op_params(&d, &Default::default(), kind);
        assert!(
            p.depth < d.stock.t,
            "{kind:?} took the through depth {}",
            p.depth
        );
    }
    // another profile may cut through like the last one did
    assert_eq!(
        new_op_params(&d, &Default::default(), OpKind::Inside).depth,
        18.0
    );
    // a through-cut deeper than the stock counts too
    d.ops[0].p.depth = 18.5;
    assert!(new_op_params(&d, &Default::default(), OpKind::Pocket).depth < d.stock.t);
}

/// A file whose shapes name an import group that is not there, or whose groups, layers or arrays share an id, opened, and then every
/// edit was refused.
#[test]
fn a_file_with_dangling_or_shared_ids_can_be_edited() {
    let mut d = blank_project().data;
    let mut shape = |grp, arr| {
        let mut l = new_rect([0.0, 0.0], [5.0, 5.0], 0.0, None);
        (l.grp, l.arr) = (grp, arr);
        d.loops.push(l);
    };
    shape(Some(9), None);
    shape(Some(1), Some(4));
    let group = |name: &str| ShapeGroup {
        id: 1,
        name: name.into(),
        locked: false,
        text: None,
        linked: None,
        generated: None,
    };
    d.groups = vec![group("first"), group("second")];
    let layer = d.add_layer("Cut");
    d.layers.push(d.layers.last().unwrap().clone());
    let array = crate::model::GridArray {
        id: 4,
        ..Default::default()
    };
    d.arrays = vec![array.clone(), array];
    crate::persistence::validate_and_normalize(&mut d);
    assert_eq!((d.loops[0].grp, d.loops[1].grp), (None, Some(1)));
    assert_eq!((d.groups.len(), d.groups[0].name.as_str()), (1, "first"));
    assert_eq!(d.layers.iter().filter(|l| l.id == layer).count(), 1);
    assert_eq!(d.arrays.len(), 1);
    let mut file = blank_project();
    file.data = d;
    let mut doc = crate::document::Document::new(file, String::new());
    let mut w = doc.data().clone();
    w.stock.w += 10.0;
    let changes = crate::document::derive_changes(doc.data(), &w);
    assert!(doc.apply(None, changes).unwrap().any());
}
