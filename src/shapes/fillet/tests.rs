use super::*;
use crate::curve::{Contour, Seg};
use crate::shapes::{blank_project, linked::Feature, new_poly, new_rect, translate};

fn square() -> LoopData {
    new_poly(&[[0., 0.], [10., 0.], [10., 10.], [0., 10.]], true, None).unwrap()
}

fn contour(l: &LoopData) -> &Contour {
    l.native().expect("a curve").contour()
}

/// The issue's own example: four lines and four arcs of exactly the typed radius, tangent where they meet.
#[test]
fn a_filleted_rectangle_is_four_lines_and_four_arcs() {
    for radius in [0.5, 3.0, 7.77, 15.0] {
        let (l, done, limited) = round_corners(
            &new_rect([0., 0.], [60., 40.], 0., None),
            CornerKind::Fillet,
            radius,
        )
        .unwrap();
        assert_eq!((done, limited), (4, 0));
        let c = contour(&l);
        let arcs = (c.segs.iter()).filter(|s| matches!(s, Seg::Arc { .. }));
        assert_eq!((arcs.count(), c.segs.len()), (4, 8), "{radius}");
        for i in 0..c.segs.len() {
            if let Seg::Arc { to, bulge } = c.segs[i] {
                let r = crate::curve::arc_geom(c.seg_from(i), to, bulge).radius;
                assert!((r - radius).abs() < 1e-9, "{r} for {radius}");
            }
            let end = c.tangent(i, 1.0).unwrap();
            let next = c.tangent((i + 1) % 8, 0.0).unwrap();
            let apart = (end[0] * next[1] - end[1] * next[0]).abs();
            assert!(apart < 1e-9, "{apart} at {i}");
        }
        assert_eq!(fillet_radius(&l), Some(radius));
    }
}

#[test]
fn a_fillet_crosses_short_samples_on_a_curve_but_stops_at_the_next_corner() {
    let mut f = blank_project();
    let pts = [
        [0., 0.],
        [0.2, 0.],
        [1., 0.02],
        [4., 0.3],
        [10., 1.],
        [10., 10.],
        [0., 10.],
        [0., 0.2],
    ];
    let mut l = new_poly(&pts, true, None).unwrap();
    l.id = crate::ids::ObjectId::from_wire(1);
    let picked = l.numbers_of_nodes(&[0].into());
    let (r, done, limited) = round_corners_at(&l, CornerKind::Fillet, 2., Some(&picked)).unwrap();
    assert_eq!((done, limited), (1, 0));
    let p: Vec<[f64; 2]> = crate::shapes::iter_points(&r).collect();
    assert!(p[0][1] > 2. && p[0][1] < 2.2);
    assert!(p.iter().all(|q| q[0] > 1. || q[1] > 0.3));
    let feature = |radius_mm| Feature::Fillet {
        source: l.id,
        radius_mm,
        corners: Some(picked.clone()),
    };
    f.data.loops.push(l.clone());
    assert!(feature(2.).contours(&f.data).is_ok());
    assert!(feature(20.).contours(&f.data).is_err());
}

#[test]
fn changing_a_saved_fillet_uses_its_unrounded_outline_and_corner_selection() {
    let mut f = blank_project();
    let mut l = square();
    l.id = crate::ids::ObjectId::from_wire(1);
    let picked = l.numbers_of_nodes(&[1].into());
    let make = |r| {
        let made = round_corners_at(&l, CornerKind::Fillet, r, Some(&picked));
        made.unwrap().0
    };
    f.data.loops.push(make(2.));
    let back = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
    let mut saved = back.data.loops[0].clone();
    assert_eq!(saved, f.data.loops[0]);
    assert_eq!(fillet_radius(&saved), Some(2.));
    translate(&mut saved, 5., 7.);
    let mut expected = make(3.);
    translate(&mut expected, 5., 7.);
    let again = round_corners(&saved, CornerKind::Fillet, 3.).unwrap().0;
    assert_eq!(again.pts[..], expected.pts[..]);
    // an edit of the outline itself ends it
    let c = contour(&saved).clone();
    saved.set_native(c, None).unwrap();
    assert_eq!(fillet_radius(&saved), None);
}

/// A curve shape's fillet is a curve, whose radius can still be changed after a save.
#[test]
fn a_curve_shapes_fillet_stays_a_curve_and_editable() {
    let c = Contour::new([0., 0.])
        .line([40., 0.])
        .cubic([40., 20.], [20., 40.], [0., 40.])
        .line([0., 0.])
        .close()
        .unwrap();
    let mut l = LoopData::default();
    l.set_native(c, None).unwrap();
    let make = |r| round_corners(&l, CornerKind::Fillet, r).unwrap().0;
    let first = make(3.);
    let kinds = |l: &LoopData| {
        let of = |k: fn(&Seg) -> bool| contour(l).segs.iter().filter(|s| k(s)).count();
        [
            of(|s| matches!(s, Seg::Line { .. })),
            of(|s| matches!(s, Seg::Arc { .. })),
            of(|s| matches!(s, Seg::Cubic { .. })),
        ]
    };
    assert_eq!(kinds(&first), [2, 3, 1]);
    let mut f = blank_project();
    f.data.loops.push(first);
    let back = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
    let saved = &back.data.loops[0];
    assert_eq!(fillet_radius(saved), Some(3.));
    let again = round_corners(saved, CornerKind::Fillet, 5.).unwrap().0;
    assert_eq!(contour(&again).segs, contour(&make(5.)).segs);
}

/// A chamfer is a line between two points the same distance from the corner, and nothing to change later.
#[test]
fn a_chamfer_is_a_line() {
    let (l, done, _) = round_corners(&square(), CornerKind::Chamfer, 2.).unwrap();
    assert_eq!(done, 4);
    let c = contour(&l);
    assert!(c.segs.len() == 8 && c.segs.iter().all(|s| matches!(s, Seg::Line { .. })));
    assert_eq!((l.pts.len(), fillet_radius(&l)), (16, None));
}
