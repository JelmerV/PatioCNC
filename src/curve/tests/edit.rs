//! CV2a increment 3: node, handle, segment-kind and closure edits.
use super::super::*;

fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .cubic([30.0, 25.0], [10.0, 25.0], [0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes")
}

#[test]
fn moving_a_node_carries_the_cubic_handles_at_it() {
    let c = slot().with_node(3, [1.0, 21.0]).expect("moves");
    match c.segs[2] {
        Seg::Cubic { c1, c2, to } => {
            assert_eq!(to, [1.0, 21.0]);
            assert_eq!(c1, [30.0, 25.0], "the far handle stays");
            assert_eq!(c2, [11.0, 26.0], "the handle at the node moves with it");
        }
        s => panic!("{s:?}"),
    }
    assert!(c.closed);
}

#[test]
fn moving_node_zero_of_a_closed_contour_moves_its_start_and_its_last_end() {
    let c = slot().with_node(0, [-1.0, -1.0]).expect("moves");
    assert_eq!(c.start, [-1.0, -1.0]);
    assert_eq!(c.end(), c.start, "still closed bitwise");
    assert!(slot().with_node(9, [0.0, 0.0]).is_err());
}

#[test]
fn a_handle_moves_only_on_a_cubic() {
    let c = slot()
        .with_handle(2, Handle::End, [5.0, 30.0])
        .expect("moves");
    assert!(matches!(
        c.segs[2],
        Seg::Cubic {
            c2: [5.0, 30.0],
            ..
        }
    ));
    assert_eq!(
        slot().with_handle(0, Handle::Start, [1.0, 1.0]),
        Err(CurveError::NoSuchSeg)
    );
}

#[test]
fn a_line_becomes_the_same_straight_cubic_and_a_long_arc_must_be_split() {
    let c = slot()
        .with_kind(0, SegKind::Cubic, 0.001)
        .expect("converts");
    let mid = c.eval(0, 0.5).expect("point");
    assert!((mid[0] - 20.0).abs() < 1e-12 && mid[1].abs() < 1e-12);
    // a half circle needs two cubics at 0.001 mm
    assert_eq!(
        slot().with_kind(1, SegKind::Cubic, 0.001),
        Err(CurveError::NeedsSplit { seg: 1 })
    );
    // a quarter circle of radius 10 is one cubic within 0.01 mm (about 0.0027 mm off), not within 0.001 mm
    let (half, _) = slot().split(1, 0.5).expect("splits");
    assert_eq!(
        half.with_kind(1, SegKind::Cubic, 0.001),
        Err(CurveError::NeedsSplit { seg: 1 })
    );
    let q = half.with_kind(1, SegKind::Cubic, 0.01).expect("one piece");
    assert!(matches!(q.segs[1], Seg::Cubic { .. }));
    // back to a line, and to an arc
    let l = slot().with_kind(2, SegKind::Line, 0.001).expect("line");
    assert!(matches!(l.segs[2], Seg::Line { to: [0.0, 20.0] }));
    let a = l.with_kind(2, SegKind::Arc(0.5), 0.001).expect("arc");
    assert!(matches!(a.segs[2], Seg::Arc { bulge, .. } if bulge == 0.5));
    assert!((a.arc_radius(2).expect("radius") - 25.0).abs() < 1e-9);
}

#[test]
fn closing_adds_a_line_back_and_opening_keeps_every_segment() {
    let open = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .arc([10.0, 10.0], 0.5);
    let closed = open.with_closed(true).expect("closes");
    assert!(closed.closed);
    assert_eq!(closed.segs.len(), 3);
    assert_eq!(closed.end(), closed.start);
    let again = closed.with_closed(false).expect("opens");
    assert!(!again.closed);
    assert_eq!(again.segs, closed.segs);
}

#[test]
fn closing_an_end_a_hair_from_the_start_moves_it_on_and_an_empty_contour_is_refused() {
    let open = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.0, 1e-7]);
    let closed = open.with_closed(true).expect("closes");
    assert_eq!(closed.segs.len(), 3, "no degenerate line added");
    assert_eq!(closed.end(), closed.start);
    assert!(Contour::new([0.0, 0.0]).with_node(0, [1.0, 1.0]).is_err());
}
