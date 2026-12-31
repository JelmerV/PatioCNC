use super::*;
use crate::curve::primitive::tests::Rng;
use crate::curve::Seg;
use crate::shapes::{
    drawn_as, mirror_x, mirror_y, new_ellipse, new_point, new_poly, new_rect, rotate_about,
    round_corners, scale_about, translate, CornerKind, DrawnAs,
};

fn poly(r: &mut Rng, n: usize, closed: bool) -> LoopData {
    let pts: Vec<Pt> = (0..n)
        .map(|_| [300.0 * r.unit() - 90.0, 300.0 * r.unit() - 90.0])
        .collect();
    new_poly(&pts, closed, None).expect("a polyline")
}

#[test]
fn a_polyline_becomes_lines_through_the_same_points() {
    let mut r = Rng(0x05ee_d1f7);
    for i in 0..500 {
        let closed = i % 2 == 0;
        let n = 3 + (r.unit() * 60.0) as usize;
        let l = poly(&mut r, n, closed);
        let n = l.lifted().expect("lifts");
        assert_eq!((&n.pts, n.closed()), (&l.pts, closed), "case {i}");
        let nat = n.native().expect("a curve");
        assert_eq!(nat.error_bound(), None);
        assert!((nat.contour().segs.iter()).all(|s| matches!(s, Seg::Line { .. })));
        assert_eq!(bbox(&n), bbox(&l));
    }
}

#[test]
fn what_cannot_be_carried_over_is_refused_with_its_reason() {
    let sq = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
    let curve = sq.lifted().unwrap();
    let mut fingers = sq.clone();
    fingers.fj = Some(crate::model::FingerSpec {
        id: 1,
        edges: [1; 4],
        width: 9.0,
        clearance: 0.1,
        depth: 6.0,
        dog: None,
        undercut: None,
    });
    let round = round_corners(&sq, CornerKind::Fillet, 4.0).unwrap().0;
    let dot = LoopData {
        pts: crate::model::Points::new(vec![5, 5, 5, 5]),
        ..LoopData::default()
    };
    for (l, why) in [
        (curve, LiftError::Curve),
        (new_point([3.0, 3.0], None), LiftError::DrillPoint),
        (fingers, LiftError::Fingers),
        (round.clone(), LiftError::Fillet),
        (dot, LiftError::TooFewPoints),
    ] {
        let mut same = l.clone();
        assert_eq!(same.lift_native(), Err(why));
        assert_eq!(same, l, "a refusal changes nothing");
    }
    // a fillet its points no longer show can go
    let mut edited = round;
    edited.pts.moving()[0] += 500;
    let l = edited.lifted().expect("lifts");
    assert_eq!((l.fillet, l.pts.to_vec()), (None, edited.pts.to_vec()));
    let mut far = sq;
    far.pts.moving()[2] = i64::MAX / 4;
    far.rc = None;
    assert!(matches!(far.lift_native(), Err(LiftError::Native(_))));
}

/// Whatever was done to a drawn shape, the primitive it lifts to starts where it does, goes the same way and is its outline.
#[test]
fn a_drawn_shape_becomes_the_primitive_it_was_drawn_as() {
    let mut r = Rng(0x05ee_d2f7);
    let mut primitives = 0;
    for i in 0..600 {
        let a = [100.0 * r.unit(), 100.0 * r.unit()];
        let b = [a[0] + 1.0 + 150.0 * r.unit(), a[1] + 1.0 + 150.0 * r.unit()];
        let mut l = match i % 4 {
            0 => new_rect(a, b, 0.0, None),
            1 => new_rect(a, b, 40.0 * r.unit(), None),
            2 => new_ellipse(a, b, None),
            _ => new_ellipse(a, [b[0], a[1] + b[0] - a[0]], None),
        };
        for _ in 0..(r.unit() * 4.0) as usize {
            match (r.unit() * 4.0) as usize {
                0 => translate(&mut l, 9.0 * r.unit(), -7.0 * r.unit()),
                1 => mirror_x(&mut l, 50.0 * r.unit()),
                2 => mirror_y(&mut l, 50.0 * r.unit()),
                _ => scale_about(&mut l, 0.0, 0.0, 0.5 + r.unit(), 0.5 + r.unit()),
            }
        }
        let was = drawn_as(&l).expect("still marked");
        let n = l.lifted().expect("lifts");
        let is = drawn_as(&n);
        // a radius over the half millimetre the old points were made for is coarser than the tolerance: lines then
        let Some(is) = is else {
            // it has its last point twice where a mirror folded the first onto it
            let mut pts: Vec<Pt> = iter_points(&l).collect();
            pts.dedup();
            if pts.len() > 1 && pts.first() == pts.last() {
                pts.pop();
            }
            assert_eq!(iter_points(&n).collect::<Vec<_>>(), pts, "case {i}");
            continue;
        };
        primitives += 1;
        match (was, is) {
            (DrawnAs::Rect { radius: p, .. }, DrawnAs::Rect { radius: q, .. }) => {
                assert!((p - q).abs() < 1e-3, "case {i}: {p} {q}")
            }
            (p, q) => assert_eq!(p, q, "case {i}"),
        }
        let (p, q) = (bbox(&l).unwrap(), bbox(&n).unwrap());
        assert!((0..4).all(|k| (p[k] - q[k]).abs() < 0.011), "case {i}");
        let c = n.native().unwrap().contour();
        let first = iter_points(&l).next().unwrap();
        assert!(c.signed_area() * twice_area(&l) > 0.0, "case {i}");
        if i % 4 == 0 {
            assert_eq!(
                n.pts[..],
                l.pts[..],
                "case {i}: the same corners in the same order"
            );
        } else {
            // a mirrored one starts at its last point, one step on
            assert!(dist(c.start, first) < 0.5, "case {i}");
        }
    }
    assert!(primitives > 400, "{primitives} of 600");
}

#[test]
fn a_mark_the_points_no_longer_bear_out_is_not_believed() {
    let rect = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
    let mut three = rect.clone();
    three.pts.keep(&[0, 1, 2]);
    let mut slanted = rect.clone();
    slanted.pts.moving()[4] -= 3000;
    let mut turned = new_ellipse([0.0, 0.0], [40.0, 20.0], None);
    rotate_about(&mut turned, 0.0, 0.0, 30.0);
    turned.el = Some(1.0);
    let mut gap = new_ellipse([0.0, 0.0], [40.0, 40.0], None);
    let fewer: Vec<usize> = (0..gap.pts.count() - 10).collect();
    gap.pts.keep(&fewer);
    for l in [three, slanted, turned, gap] {
        let n = l.lifted().expect("lifts");
        assert_eq!(n.pts, l.pts);
        assert!(n.primitive().is_none());
    }
    // open, so no rectangle
    let mut open = rect;
    open.c = 0;
    assert!(open
        .lifted()
        .is_ok_and(|n| n.primitive().is_none() && !n.closed()));
}
