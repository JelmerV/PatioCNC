//! Pen input: the segment kinds nodes make, closing, the degenerate cases and the preview being the commit.
use super::*;

fn corner(x: f64, y: f64) -> Node {
    Node::corner([x, y])
}

#[test]
fn corner_nodes_make_lines_open() {
    let c = contour(
        &[corner(0.0, 0.0), corner(10.0, 0.0), corner(10.0, 5.0)],
        false,
    )
    .expect("a path");
    assert_eq!(
        c,
        Contour::new([0.0, 0.0]).line([10.0, 0.0]).line([10.0, 5.0])
    );
    assert!(!c.closed);
}

#[test]
fn a_smooth_node_makes_cubics_on_both_sides_with_symmetric_handles() {
    let n = Node::smooth([10.0, 0.0], [14.0, 3.0]);
    assert_eq!(n.handle_in(), Some([6.0, -3.0]));
    let c = contour(&[corner(0.0, 0.0), n, corner(20.0, 0.0)], false).expect("a path");
    assert_eq!(
        c.segs,
        vec![
            Seg::Cubic {
                c1: [0.0, 0.0],
                c2: [6.0, -3.0],
                to: [10.0, 0.0]
            },
            Seg::Cubic {
                c1: [14.0, 3.0],
                c2: [20.0, 0.0],
                to: [20.0, 0.0]
            },
        ]
    );
    // the curve is smooth through the node: the tangents either side point the same way
    let (a, b) = (
        c.tangent(0, 1.0).expect("in"),
        c.tangent(1, 0.0).expect("out"),
    );
    assert!(
        (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12,
        "{a:?} {b:?}"
    );
    // a segment between two corners stays a line
    let c = contour(&[n, corner(20.0, 0.0), corner(30.0, 0.0)], false).expect("a path");
    assert!(matches!(c.segs[0], Seg::Cubic { .. }));
    assert_eq!(c.segs[1], Seg::Line { to: [30.0, 0.0] });
}

#[test]
fn closing_adds_the_segment_back_with_the_last_out_and_first_in_handles() {
    let first = Node::smooth([0.0, 0.0], [0.0, -4.0]);
    let last = Node::smooth([0.0, 10.0], [-4.0, 10.0]);
    let c = contour(&[first, corner(10.0, 5.0), last], true).expect("a shape");
    assert!(c.closed);
    assert_eq!(c.segs.len(), 3);
    assert_eq!(
        c.segs[2],
        Seg::Cubic {
            c1: [-4.0, 10.0],
            c2: [0.0, 4.0],
            to: [0.0, 0.0]
        }
    );
    assert_eq!(c.end(), c.start);
    // corners closed: a triangle of lines
    let t = contour(
        &[corner(0.0, 0.0), corner(10.0, 0.0), corner(0.0, 10.0)],
        true,
    )
    .expect("a triangle");
    assert_eq!(t.segs.last(), Some(&Seg::Line { to: [0.0, 0.0] }));
    assert!((t.signed_area() - 50.0).abs() < 1e-9);
    // two smooth nodes enclose a lens
    let lens = contour(
        &[
            Node::smooth([0.0, 0.0], [5.0, 5.0]),
            Node::smooth([10.0, 0.0], [5.0, -5.0]),
        ],
        true,
    )
    .expect("a lens");
    assert_eq!(lens.segs.len(), 2);
    assert!(lens.signed_area().abs() > 1.0);
}

#[test]
fn degenerate_input_is_settled_explicitly() {
    // nothing or one node: no shape
    assert_eq!(contour(&[], false), Err(PenError::TooFewNodes));
    assert_eq!(
        contour(&[corner(1.0, 1.0)], true),
        Err(PenError::TooFewNodes)
    );
    // coincident nodes merge: a double click on the last node adds nothing
    assert_eq!(
        contour(&[corner(0.0, 0.0), corner(0.0, 0.0)], false),
        Err(PenError::TooFewNodes)
    );
    let c = contour(
        &[corner(0.0, 0.0), corner(10.0, 0.0), corner(10.0, 1e-8)],
        false,
    )
    .expect("a line");
    assert_eq!(c.segs, vec![Seg::Line { to: [10.0, 0.0] }]);
    // merging keeps the earlier point and the later handle
    let c = contour(
        &[
            corner(0.0, 0.0),
            corner(10.0, 0.0),
            Node::smooth([10.0, 0.0], [12.0, 2.0]),
            corner(20.0, 0.0),
        ],
        false,
    )
    .expect("a path");
    assert_eq!(c.segs.len(), 2);
    assert_eq!(
        c.segs[1],
        Seg::Cubic {
            c1: [12.0, 2.0],
            c2: [20.0, 0.0],
            to: [20.0, 0.0]
        }
    );
    // a handle on its node is no handle
    let n = Node::smooth([5.0, 5.0], [5.0, 5.0 + 1e-9]);
    assert_eq!(n, corner(5.0, 5.0));
    assert_eq!(n.handle_in(), None);
    let raw = Node {
        p: [5.0, 0.0],
        out: Some([5.0, 0.0]),
    };
    let c = contour(&[corner(0.0, 0.0), raw, corner(10.0, 0.0)], false).expect("lines");
    assert!(c.segs.iter().all(|s| matches!(s, Seg::Line { .. })));
    // closed: two corners have no area; a last node on the first merges into it
    assert_eq!(
        contour(&[corner(0.0, 0.0), corner(10.0, 0.0)], true),
        Err(PenError::NoArea)
    );
    assert_eq!(
        contour(
            &[corner(0.0, 0.0), corner(5.0, 0.0), corner(10.0, 0.0)],
            true
        ),
        Err(PenError::NoArea),
        "collinear"
    );
    let sq = [
        corner(0.0, 0.0),
        corner(10.0, 0.0),
        corner(10.0, 10.0),
        corner(0.0, 10.0),
    ];
    let mut again = sq.to_vec();
    again.push(corner(0.0, 0.0));
    assert_eq!(contour(&again, true), contour(&sq, true));
    assert_eq!(contour(&sq, true).expect("a square").segs.len(), 4);
    // out of range is the curve's own refusal
    assert!(matches!(
        contour(&[corner(0.0, 0.0), corner(1e9, 0.0)], false),
        Err(PenError::Curve(CurveError::OutOfRange { .. }))
    ));
    assert!(matches!(
        contour(&[corner(0.0, 0.0), corner(f64::NAN, 0.0)], false),
        Err(PenError::Curve(_))
    ));
}

/// What the tool previews with the pointer's next node is exactly what it commits once that node is placed, for every
/// mix of node kinds; and the preview of the placed nodes alone is their open commit.
#[test]
fn the_preview_is_the_committed_geometry() {
    let placed = [
        corner(0.0, 0.0),
        Node::smooth([10.0, 10.0], [15.0, 10.0]),
        corner(20.0, 0.0),
        Node::smooth([30.0, 5.0], [30.0, 12.0]),
    ];
    for live in [corner(40.0, 0.0), Node::smooth([40.0, 0.0], [45.0, -5.0])] {
        for k in 0..=placed.len() {
            let mut committed = placed[..k].to_vec();
            committed.push(live);
            assert_eq!(
                with_live(&placed[..k], Some(live)),
                contour(&committed, false),
                "{k}"
            );
        }
    }
    assert_eq!(with_live(&placed, None), contour(&placed, false));
    // the closed commit starts with the same segments as the open preview
    let open = with_live(&placed, None).expect("open");
    let closed = contour(&placed, true).expect("closed");
    assert_eq!(closed.segs[..open.segs.len()], open.segs[..]);
}
