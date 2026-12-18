use super::*;
use crate::shapes::*;

#[test]
fn auto_points_lie_on_the_outline_and_are_spread() {
    let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
    let pts = auto_tab_points(
        std::slice::from_ref(&l),
        OperationId::from_wire(1).unwrap(),
        4,
    );
    assert_eq!(pts.len(), 4);
    for p in &pts {
        assert!(nearest_on_loop(&l, *p).unwrap().1 < 1e-6);
    }
    assert!((pts[0][0] - pts[1][0]).abs() + (pts[0][1] - pts[1][1]).abs() > 10.0);
}

#[test]
fn nearest_point_and_tangent() {
    let l = new_rect([0.0, 0.0], [100.0, 50.0], 0.0, OperationId::from_wire(1));
    let (q, d, t) = nearest_on_loop(&l, [40.0, -3.0]).unwrap();
    assert!((q[1]).abs() < 1e-9 && (q[0] - 40.0).abs() < 1e-9 && (d - 3.0).abs() < 1e-9);
    assert!(t[1].abs() < 1e-9);
}
