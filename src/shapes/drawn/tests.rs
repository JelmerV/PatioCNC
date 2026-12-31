use super::*;
use crate::shapes::{
    bbox, corner_count, fillet_radius, new_ellipse, new_point, new_polygon, new_rect, rotate_about,
    round_corners, scale_about, set_corner_radius, translate, CornerKind,
};

fn rect(b: Pt, radius: f64) -> LoopData {
    let a = [0.0, 0.0];
    Drawing::Rect { a, b, radius }.shape().expect("a rectangle")
}

#[test]
fn a_drawn_shape_is_native_and_answers_as_the_legacy_one() {
    for r in [0.0, 6.0, 90.0] {
        let (n, l) = (
            rect([50.0, 30.0], r),
            new_rect([0.0, 0.0], [50.0, 30.0], r, None),
        );
        assert!(n.is_native() && !l.is_native());
        assert_eq!(drawn_as(&n), drawn_as(&l), "radius {r}");
        assert_eq!(bbox(&n), bbox(&l));
        assert_eq!(corner_count(&n), corner_count(&l));
        assert_eq!(fillet_radius(&n), fillet_radius(&l));
        if r == 0.0 {
            assert_eq!(n.pts, l.pts);
        }
    }
    let (a, b) = ([5.0, 5.0], [45.0, 25.0]);
    let n = Drawing::Ellipse { a, b }.shape().unwrap();
    assert_eq!(drawn_as(&n), drawn_as(&new_ellipse(a, b, None)));
    assert_eq!(drawn_as(&n), Some(DrawnAs::Ellipse));
    assert!(round_corners(&n, CornerKind::Fillet, 2.0).is_none());
    let n = Drawing::Ellipse {
        a,
        b: [45.0, 45.00001],
    }
    .shape()
    .unwrap();
    let c = Drawing::Circle {
        centre: [25.0, 25.0],
        radius: 20.0,
    }
    .shape();
    assert_eq!(drawn_as(&n), Some(DrawnAs::Circle));
    assert_eq!(c.map(|c| c.pts), Some(n.pts));

    for ratio in [None, Some(0.4)] {
        let n = Drawing::Polygon {
            centre: [9.0, 8.0],
            radius: 12.0,
            angle: 0.4,
            corners: 7,
            ratio,
        };
        let l = new_polygon([9.0, 8.0], 12.0, 0.4, 7, ratio, None).unwrap();
        assert_eq!(n.shape().unwrap().pts, l.pts);
        assert_eq!(drawn_as(&l), None);
        assert_eq!(corner_count(&n.shape().unwrap()), corner_count(&l));
    }
    let points = vec![[0.0, 0.0], [0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 0.0]];
    let line = |points: &[Pt], closed| {
        let points = points.to_vec();
        Drawing::Line { points, closed }.shape()
    };
    assert_eq!(line(&points, true).unwrap().pts.len(), 6);
    assert_eq!(line(&points, false).unwrap().pts.len(), 8);
    assert!(!line(&points[..3], true).unwrap().closed());
    assert_eq!(line(&points[..2], false), None);
}

#[test]
fn nothing_is_drawn_from_no_size_or_a_hostile_number() {
    let a = [0.0, 0.0];
    for d in [
        Drawing::Rect {
            a,
            b: [5.0, 0.0],
            radius: 0.0,
        },
        Drawing::Rect {
            a,
            b: [f64::NAN, 5.0],
            radius: 0.0,
        },
        Drawing::Ellipse { a, b: [0.0, 5.0] },
        Drawing::Ellipse {
            a,
            b: [f64::INFINITY, 5.0],
        },
        Drawing::Circle {
            centre: a,
            radius: 0.0,
        },
        Drawing::Circle {
            centre: a,
            radius: f64::NAN,
        },
        Drawing::Circle {
            centre: a,
            radius: 6e5,
        },
        Drawing::Polygon {
            centre: a,
            radius: -1.0,
            angle: 0.0,
            corners: 5,
            ratio: None,
        },
        Drawing::Line {
            points: vec![a, [f64::NAN, 1.0]],
            closed: false,
        },
    ] {
        assert_eq!(d.shape(), None, "{d:?}");
    }
}

#[test]
fn a_rectangle_keeps_its_radius_through_every_transform_and_the_fillet_changes_it() {
    let mut l = rect([60.0, 30.0], 5.0);
    scale_about(&mut l, 0.0, 0.0, 2.0, 1.0);
    translate(&mut l, 3.0, 4.0);
    assert_eq!(corner_radius(&l), Some(5.0));
    assert!(is_rect(&l) && bbox(&l) == Some([3.0, 4.0, 123.0, 34.0]));
    rotate_about(&mut l, 0.0, 0.0, 90.0);
    assert!(is_rect(&l));
    rotate_about(&mut l, 0.0, 0.0, 30.0);
    assert!(!is_rect(&l), "its box is not the rectangle");
    assert_eq!(corner_radius(&l), Some(5.0));
    set_corner_radius(&mut l, 9.0);
    assert_eq!((corner_radius(&l), l.is_native()), (Some(9.0), true));
    set_corner_radius(&mut l, -9.0);
    assert_eq!((corner_radius(&l), corner_count(&l)), (Some(0.0), 4));
    // across a turned one an uneven scale makes no rectangle: the curve stays, the record goes
    scale_about(&mut l, 0.0, 0.0, 2.0, 1.0);
    assert!(l.is_native() && drawn_as(&l).is_none());
    assert_eq!(drawn_as(&new_point([0.0, 0.0], None)), None);
}

#[test]
fn a_turned_circle_that_is_stretched_is_an_ellipse_with_its_start_in_place() {
    let c = [20.0, 10.0];
    let mut l = Drawing::Circle {
        centre: c,
        radius: 10.0,
    }
    .shape()
    .unwrap();
    rotate_about(&mut l, c[0], c[1], 37.0);
    l.start = crate::shapes::places::round(&l, 0.3);
    let was = crate::shapes::places::point_round(&l, 0.3).unwrap();
    let circle = l.clone();
    scale_about(&mut l, 0.0, 0.0, 2.0, 1.0);
    l.start = (l.start).map(|s| crate::shapes::places::moved(&circle, &l, s));
    assert_eq!(drawn_as(&l), Some(DrawnAs::Ellipse));
    let is = crate::shapes::places::start_point(&l).unwrap();
    assert!(dist(is, [2.0 * was[0], was[1]]) < 0.02, "{was:?} {is:?}");
}

/// The few points of a round corner of some hundredths of a mm turn so much from one to the next that they look like corners. The
/// rectangle has none to round or bevel.
#[test]
fn a_small_round_corner_has_no_corners_of_its_own() {
    for r in [0.01, 0.02] {
        let l = rect([50.0, 30.0], r);
        let plain = LoopData {
            pts: l.pts.clone(),
            c: 1,
            ..LoopData::default()
        };
        assert!(corner_count(&plain) >= 4, "they look like corners");
        for kind in [CornerKind::Fillet, CornerKind::Chamfer] {
            assert!(round_corners(&l, kind, 1.0).is_none(), "radius {r}");
        }
        assert_eq!(corner_count(&l), 0);
    }
}
