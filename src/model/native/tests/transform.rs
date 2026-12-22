//! CV2a increment 2: transforms and expansion keep native geometry.
use super::super::*;
use crate::curve::Affine;
use crate::model::{GridArray, PartInstance};
use crate::{arrays, parts, shapes};

/// A closed slot: two lines and two half circles, counter-clockwise.
fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes")
}

fn native(c: Contour) -> LoopData {
    let mut l = LoopData::default();
    l.set_native(c, None).expect("valid");
    l
}

/// The shape is native, its contour is `want` to within rounding, and its points are the ones derived from it.
fn assert_native(l: &LoopData, want: &Contour) {
    let n = l.native().expect("still native");
    let got = n.contour();
    assert_eq!(got.closed, want.closed);
    assert_eq!(got.segs.len(), want.segs.len(), "{got:?}");
    let close = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    assert!(close(got.start, want.start), "{got:?} vs {want:?}");
    for (g, w) in got.segs.iter().zip(&want.segs) {
        match (g, w) {
            (Seg::Line { to: a }, Seg::Line { to: b }) => assert!(close(*a, *b)),
            (Seg::Arc { to: a, bulge: p }, Seg::Arc { to: b, bulge: q }) => {
                assert!(close(*a, *b) && (p - q).abs() < 1e-12, "{g:?} vs {w:?}")
            }
            (
                Seg::Cubic { c1, c2, to },
                Seg::Cubic {
                    c1: d1,
                    c2: d2,
                    to: t,
                },
            ) => {
                assert!(close(*c1, *d1) && close(*c2, *d2) && close(*to, *t))
            }
            _ => panic!("{g:?} vs {w:?}"),
        }
    }
    assert_eq!(l.pts, derive_pts(got).expect("derives"));
}

fn mapped(c: &Contour, m: Affine) -> Contour {
    c.transformed(&m, TRANSFORM_TOL_MM).expect("maps").0.contour
}

#[test]
fn moving_rotating_and_uniform_scaling_keep_the_contour_exact() {
    let mut l = native(slot());
    shapes::translate(&mut l, 3.5, -2.25);
    let moved = mapped(
        &slot(),
        Affine {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: 3.5,
            f: -2.25,
        },
    );
    assert_native(&l, &moved);

    let mut r = native(slot());
    shapes::rotate_about(&mut r, 10.0, 5.0, 90.0);
    // 90° about (10, 5): (x, y) -> (15 - y, x - 5)
    let turned = mapped(
        &slot(),
        Affine {
            a: 0.0,
            b: 1.0,
            c: -1.0,
            d: 0.0,
            e: 15.0,
            f: -5.0,
        },
    );
    assert_native(&r, &turned);
    assert!(
        matches!(r.native().unwrap().contour().segs[1], Seg::Arc { .. }),
        "arcs stay arcs"
    );

    let mut s = native(slot());
    shapes::scale_about(&mut s, 0.0, 0.0, 2.0, 2.0);
    assert_native(
        &s,
        &mapped(
            &slot(),
            Affine {
                a: 2.0,
                b: 0.0,
                c: 0.0,
                d: 2.0,
                e: 0.0,
                f: 0.0,
            },
        ),
    );
    assert_eq!(
        s.native().unwrap().error_bound(),
        None,
        "a similarity approximates nothing"
    );
}

#[test]
fn a_mirror_keeps_the_direction_of_a_closed_shape_and_its_start() {
    let mut l = native(slot());
    l.start = Some(0.25);
    let before = shapes::point_at_fraction(&l, 0.25).expect("start");
    let area = slot().signed_area();
    shapes::mirror_x(&mut l, 50.0);
    let n = l.native().expect("native");
    assert!(n.contour().signed_area() * area > 0.0, "same direction");
    assert_eq!(l.pts, derive_pts(n.contour()).expect("derives"));
    let after = shapes::point_at_fraction(&l, l.start.expect("start")).expect("start");
    assert!((after[0] - (100.0 - before[0])).abs() < 0.01 && (after[1] - before[1]).abs() < 0.01);

    let mut t = native(slot());
    shapes::mirror_y(&mut t, 0.0);
    assert!(t.native().expect("native").contour().signed_area() * area > 0.0);
}

#[test]
fn a_non_uniform_scale_turns_arcs_into_cubics_and_spends_the_bound() {
    let mut l = native(slot());
    shapes::scale_about(&mut l, 0.0, 0.0, 2.0, 1.0);
    let n = l.native().expect("native");
    assert!(n
        .contour()
        .segs
        .iter()
        .all(|s| !matches!(s, Seg::Arc { .. })));
    let ce = n.error_bound().expect("an approximation was made");
    assert!(ce > 0.0 && ce <= TRANSFORM_TOL_MM, "{ce}");
    // cubics map exactly, but what was spent stretches with the shape
    shapes::scale_about(&mut l, 0.0, 0.0, 1.0, 1.5);
    let ce2 = l.native().expect("native").error_bound().expect("bound");
    assert!((ce2 - 1.5 * ce).abs() < 1e-15, "{ce2} vs {ce}");
    shapes::scale_about(&mut l, 0.0, 0.0, 50.0, 50.0);
    let ce3 = l.native().expect("native").error_bound().expect("bound");
    assert!((ce3 - 50.0 * ce2).abs() < 1e-12, "{ce3} vs {ce2}");
    // a move or a turn stretches nothing
    shapes::rotate_about(&mut l, 3.0, 4.0, 33.0);
    shapes::translate(&mut l, 1.0, 2.0);
    let ce4 = l.native().expect("native").error_bound().expect("bound");
    assert!((ce4 - ce3).abs() < 1e-12, "{ce4} vs {ce3}");
}

#[test]
fn a_map_that_cannot_keep_it_native_makes_a_polyline() {
    let mut l = native(slot());
    shapes::scale_about(&mut l, 0.0, 0.0, 0.0, 1.0);
    assert!(!l.is_native(), "a singular map is not kept native");
    assert!(l.pts.chunks_exact(2).all(|p| p[0] == 0));
}

#[test]
fn a_part_instance_places_the_contour_and_brings_it_back() {
    let l = native(slot());
    for (mirror, rot) in [(false, 0.0), (false, 30.0), (true, 0.0), (true, 135.0)] {
        let inst = PartInstance {
            x: 100.0,
            y: 50.0,
            rot_deg: rot,
            mirror,
            ..Default::default()
        };
        let w = parts::shape_world(&inst, &l);
        let n = w.native().expect("placed native");
        assert!(
            n.contour().signed_area() * slot().signed_area() > 0.0,
            "same direction"
        );
        assert_eq!(w.pts, derive_pts(n.contour()).expect("derives"));
        let back = parts::shape_local(&inst, &w);
        let b = back.native().expect("native");
        // a mirrored contour was reversed twice: the same nodes, rotated round to the same start
        assert!((b.contour().signed_area() - slot().signed_area()).abs() < 1e-6);
        let bb = b.contour().bounds();
        let ob = slot().bounds();
        for k in 0..4 {
            assert!(
                (bb[k] - ob[k]).abs() < 1e-9,
                "{mirror} {rot}: {bb:?} vs {ob:?}"
            );
        }
    }
}

#[test]
fn array_copies_are_native() {
    let mut l = native(slot());
    l.id = crate::ids::ObjectId::from_wire(7);
    let g = GridArray {
        id: 1,
        cols: 2,
        rows: 2,
        sx: 5.0,
        sy: 5.0,
        centres: false,
        row_shift: 0.0,
        col_shift: 0.0,
        mir_col_x: true,
        mir_col_y: false,
        mir_row_x: false,
        mir_row_y: false,
        rev_x: false,
        rev_y: false,
    };
    let copies = arrays::place(std::slice::from_ref(&l), &[l.id], &g);
    assert_eq!(copies.len(), 3, "the original cell is the original");
    for c in &copies {
        let n = c.shape.native().expect("native copy");
        assert!(n.contour().signed_area() * slot().signed_area() > 0.0);
    }
}
