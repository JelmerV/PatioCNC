//! CV2d increment 2: nearest point, node moves, smooth handles, node deletion, segment kinds and arc radius.
use super::super::*;
use super::plain;
use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, PI};

fn set(v: &[usize]) -> BTreeSet<usize> {
    v.iter().copied().collect()
}

fn near(a: Pt, b: Pt, tol: f64) -> bool {
    dist(a, b) <= tol
}

/// A closed shape of a line, a half circle, a cubic and a line.
fn mixed() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .cubic([30.0, 30.0], [10.0, 30.0], [0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes")
}

/// Brute force: the nearest of many samples of every segment.
fn brute(c: &Contour, p: Pt) -> f64 {
    (0..c.segs.len())
        .flat_map(|i| (0..=20_000).map(move |k| (i, k as f64 / 20_000.0)))
        .map(|(i, t)| dist(c.eval(i, t).unwrap(), p))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn the_nearest_point_matches_dense_sampling_on_every_kind() {
    let c = mixed();
    let s = Contour::new([0.0, 0.0]).cubic([30.0, 40.0], [-10.0, 40.0], [20.0, 0.0]);
    for (c, p) in [
        (&c, [20.0, -3.0]),
        (&c, [55.0, 10.0]),
        (&c, [41.0, 25.0]),
        (&c, [20.0, 31.0]),
        (&c, [-2.0, 10.0]),
        (&c, [20.0, 10.0]),
        (&s, [8.0, 30.0]),
        (&s, [10.0, 0.0]),
        (&s, [25.0, -5.0]),
    ] {
        let n = c.nearest(p).expect("a point");
        let want = brute(c, p);
        assert!(
            (n.dist - want).abs() < 1e-6,
            "{p:?}: {} against {want}",
            n.dist
        );
        assert!(near(c.eval(n.seg, n.t).unwrap(), n.point, 1e-9));
        assert!((0.0..=1.0).contains(&n.t));
    }
    // on the half circle, a point straight out from its middle is nearest its middle
    let n = c.nearest([55.0, 10.0]).unwrap();
    assert_eq!(n.seg, 1);
    assert!((n.t - 0.5).abs() < 1e-9, "{}", n.t);
    // past an arc's end the nearer end is taken
    let q = Contour::new([10.0, 0.0]).arc([0.0, 10.0], (FRAC_PI_2 / 4.0).tan());
    let n = q.nearest([5.0, -20.0]).unwrap();
    assert_eq!((n.seg, n.t), (0, 0.0));
    assert!(Contour::new([0.0, 0.0]).nearest([1.0, 1.0]).is_none());
}

#[test]
fn moving_several_nodes_carries_the_handles_between_them() {
    let c = mixed();
    let m = c
        .with_nodes_moved(&set(&[2, 3]), [0.0, 5.0])
        .expect("moves");
    match (c.segs[2], m.segs[2]) {
        (
            Seg::Cubic { c1, c2, to },
            Seg::Cubic {
                c1: d1,
                c2: d2,
                to: t2,
            },
        ) => {
            assert_eq!(
                [d1, d2, t2],
                [
                    [c1[0], c1[1] + 5.0],
                    [c2[0], c2[1] + 5.0],
                    [to[0], to[1] + 5.0]
                ]
            );
        }
        s => panic!("{s:?}"),
    }
    // the arc keeps its bulge, the lines follow
    assert_eq!(
        m.segs[1],
        Seg::Arc {
            to: [40.0, 25.0],
            bulge: 1.0
        }
    );
    assert_eq!(m.segs[3], Seg::Line { to: [0.0, 0.0] });
    assert!(m.closed && m.validate().is_ok());
    // a move that would collapse a segment is refused
    assert!(c.with_nodes_moved(&set(&[1]), [-40.0, 0.0]).is_err());
}

#[test]
fn a_smooth_node_turns_its_other_handle_and_keeps_its_length() {
    use pen::Node;
    let c = pen::contour(
        &[
            Node::corner([0.0, 0.0]),
            Node::smooth([20.0, 10.0], [30.0, 10.0]),
            Node::corner([40.0, 0.0]),
        ],
        false,
    )
    .unwrap();
    assert!(c.is_smooth(1));
    assert!(!c.is_smooth(0) && !c.is_smooth(2));
    // the outgoing handle (start of segment 1) goes up and out: the incoming one points the opposite way, 10 mm long
    let m = c
        .with_handle_smooth(1, Handle::Start, [26.0, 18.0])
        .unwrap();
    let (Some((_, hi)), Some((_, ho))) = m.handles_at(1) else {
        panic!("two handles")
    };
    assert_eq!(ho, [26.0, 18.0]);
    assert!(near(hi, [14.0, 2.0], 1e-12), "{hi:?}");
    assert!(m.is_smooth(1));
    // the incoming handle dragged: the outgoing turns
    let m = c.with_handle_smooth(0, Handle::End, [20.0, 0.0]).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [20.0, 20.0], 1e-12));
    // a corner keeps its other handle: make node 1 a corner by moving one handle off the line, plainly
    let k = c.with_handle(1, Handle::Start, [30.0, 20.0]).unwrap();
    assert!(!k.is_smooth(1));
    let m = k.with_handle_smooth(1, Handle::Start, [30.0, 0.0]).unwrap();
    assert_eq!(m.handles_at(1).0.unwrap().1, [10.0, 10.0]);
    // a handle moved onto its node leaves the other alone
    let m = c
        .with_handle_smooth(1, Handle::Start, [20.0, 10.0])
        .unwrap();
    assert_eq!(m.handles_at(1).0.unwrap().1, [10.0, 10.0]);
    // across the seam of a closed contour: node 0's handles are the last segment's c2 and the first's c1
    let lens = pen::contour(
        &[
            Node::smooth([0.0, 0.0], [0.0, 10.0]),
            Node::smooth([20.0, 0.0], [20.0, -10.0]),
        ],
        true,
    )
    .unwrap();
    assert!(lens.is_smooth(0) && lens.is_smooth(1));
    let m = lens
        .with_handle_smooth(0, Handle::Start, [5.0, 10.0])
        .unwrap();
    let hi = m.handles_at(0).0.unwrap().1;
    assert!(
        near(
            hi,
            [-10.0 / 125f64.sqrt() * 5.0, -10.0 / 125f64.sqrt() * 10.0],
            1e-12
        ),
        "{hi:?}"
    );
}

#[test]
fn deleting_a_node_joins_its_segments_by_a_fixed_rule() {
    // two lines: one line
    let l = Contour::new([0.0, 0.0]).line([10.0, 5.0]).line([20.0, 0.0]);
    let one = l.without_nodes(&set(&[1])).unwrap();
    assert_eq!([one.numbers().at(0), one.numbers().at(1)], [1, 3]);
    assert_eq!(plain(one), Contour::new([0.0, 0.0]).line([20.0, 0.0]));
    // two cubics: one cubic with the outer handles
    let cc = Contour::new([0.0, 0.0])
        .cubic([0.0, 10.0], [5.0, 10.0], [10.0, 10.0])
        .cubic([15.0, 10.0], [20.0, 5.0], [20.0, 0.0]);
    assert_eq!(
        cc.without_nodes(&set(&[1])).unwrap().segs,
        vec![Seg::Cubic {
            c1: [0.0, 10.0],
            c2: [20.0, 5.0],
            to: [20.0, 0.0]
        }]
    );
    // an arc split in two comes back whole; arcs of two circles, and a cubic and a line, become a line
    let half = Contour::new([10.0, 0.0]).arc([-10.0, 0.0], 1.0);
    let (split, _) = half.split(0, 0.3).unwrap();
    let back = split.without_nodes(&set(&[1])).unwrap();
    match back.segs[0] {
        Seg::Arc { to, bulge } => {
            assert_eq!(to, [-10.0, 0.0]);
            assert!((bulge - 1.0).abs() < 1e-12, "{bulge}");
        }
        s => panic!("{s:?}"),
    }
    let two = Contour::new([0.0, 0.0])
        .arc([10.0, 0.0], 0.5)
        .arc([20.0, 0.0], -0.5);
    assert_eq!(
        two.without_nodes(&set(&[1])).unwrap().segs,
        vec![Seg::Line { to: [20.0, 0.0] }]
    );
    let m = mixed();
    let j = m.without_nodes(&set(&[3])).unwrap();
    assert_eq!(j.segs[2], Seg::Line { to: [0.0, 0.0] });
    // an open contour's end nodes take their segment with them
    assert_eq!(
        plain(l.without_nodes(&set(&[0])).unwrap()),
        Contour::new([10.0, 5.0]).line([20.0, 0.0])
    );
    assert_eq!(
        plain(l.without_nodes(&set(&[2])).unwrap()),
        Contour::new([0.0, 0.0]).line([10.0, 5.0])
    );
    // node 0 of a closed contour: the last segment and the first join, the contour starts at the old node 1
    let z = m.without_nodes(&set(&[0])).unwrap();
    assert_eq!(z.start, [40.0, 0.0]);
    assert_eq!(z.segs.len(), 3);
    assert_eq!(z.segs[2], Seg::Line { to: [40.0, 0.0] });
    assert!(z.closed && z.validate().is_ok());
    // several at once, all or nothing: two lines there and back are no shape
    assert_eq!(m.without_nodes(&set(&[1, 3])), Err(CurveError::NoArea));
}

#[test]
fn a_deletion_that_leaves_no_valid_shape_is_refused() {
    let l = Contour::new([0.0, 0.0]).line([10.0, 5.0]);
    assert_eq!(l.without_nodes(&set(&[0])), Err(CurveError::TooFewNodes));
    let m = mixed();
    assert_eq!(
        m.without_nodes(&set(&[0, 1, 2])),
        Err(CurveError::TooFewNodes)
    );
    // a square down to two corners is a line there and back: no area
    let sq = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    assert_eq!(sq.without_nodes(&set(&[1, 3])), Err(CurveError::NoArea));
    assert!(sq.without_nodes(&set(&[1])).is_ok(), "a triangle is left");
    assert_eq!(sq.without_nodes(&set(&[7])), Err(CurveError::NoSuchSeg));
}

#[test]
fn segment_kinds_change_at_the_selected_nodes() {
    let m = mixed();
    assert_eq!(m.segs_at(&set(&[0])), vec![0, 3]);
    assert_eq!(m.segs_at(&set(&[1, 2])), vec![0, 1, 2]);
    // to lines: every segment touching node 2
    let (l, map, err) = m.with_seg_kinds(&set(&[2]), SegType::Line, 0.005).unwrap();
    assert_eq!(err, None, "no arc was approximated");
    assert_eq!(l.segs[1], Seg::Line { to: [40.0, 20.0] });
    assert_eq!(l.segs[2], Seg::Line { to: [0.0, 20.0] });
    assert_eq!(map.nodes, vec![0, 1, 2, 3]);
    // a line to an arc: a quarter circle turning counter-clockwise; a cubic to the arc through its ends and middle
    let (a, _, _) = m.with_seg_kinds(&set(&[0]), SegType::Arc, 0.005).unwrap();
    match a.segs[0] {
        Seg::Arc { bulge, .. } => assert!((bulge - (PI / 8.0).tan()).abs() < 1e-12),
        s => panic!("{s:?}"),
    }
    let (a, _, _) = m.with_seg_kinds(&set(&[3]), SegType::Arc, 0.005).unwrap();
    let mid = m.eval(2, 0.5).unwrap();
    let n = a.nearest(mid).unwrap();
    assert!(n.dist < 1e-9 && n.seg == 2, "{n:?}");
    assert!(matches!(a.segs[2], Seg::Arc { .. }));
    // the half circle to cubics within the tolerance, nodes between them, the later nodes move up
    let (cu, map, err) = m.with_seg_kinds(&set(&[1]), SegType::Cubic, 0.005).unwrap();
    let err = err.expect("an arc was approximated");
    assert!(err > 0.0 && err <= 0.005, "{err}");
    let k = cu.segs.len() - 4;
    assert!(k >= 1, "at least two pieces for a half turn");
    assert_eq!(map.nodes, vec![0, 1, 2 + k, 3 + k]);
    assert_eq!(cu.node(2 + k), m.node(2));
    for k in 0..=20 {
        let p = m.eval(1, k as f64 / 20.0).unwrap();
        assert!(cu.nearest(p).unwrap().dist <= err + 1e-9, "{p:?}");
    }
    // a finer tolerance takes more pieces and keeps to it
    let (fine, _, fe) = m
        .with_seg_kinds(&set(&[1]), SegType::Cubic, 0.0004)
        .unwrap();
    assert!(fine.segs.len() > cu.segs.len() && fe.unwrap() <= 0.0004);
    // a line to a cubic: the same straight segment
    let (lc, _, le) = m.with_seg_kinds(&set(&[0]), SegType::Cubic, 0.005).unwrap();
    assert_eq!(le, None, "a line becomes a cubic exactly");
    assert!(matches!(lc.segs[0], Seg::Cubic { .. }));
    assert!(near(lc.eval(0, 0.5).unwrap(), [20.0, 0.0], 1e-12));
    // a closed shape that would lose its area is refused
    let lens = Contour::new([0.0, 0.0])
        .arc([10.0, 0.0], 0.5)
        .arc([0.0, 0.0], 0.5)
        .close()
        .unwrap();
    assert_eq!(
        lens.with_seg_kinds(&set(&[0]), SegType::Line, 0.005),
        Err(CurveError::NoArea)
    );
}

/// An S-shaped cubic whose middle lies on its chord becomes the arc through its ends and its point farthest from the chord;
/// only a cubic that is straight becomes the counter-clockwise quarter circle a line becomes.
#[test]
fn an_s_shaped_cubic_becomes_an_arc_through_its_first_lobe() {
    // symmetric about its middle (10, 0), which is on the chord; its first lobe bulges up (left of the chord)
    let s = Contour::new([0.0, 0.0]).cubic([5.0, 10.0], [15.0, -10.0], [20.0, 0.0]);
    assert!(near(s.eval(0, 0.5).unwrap(), [10.0, 0.0], 1e-12));
    let (a, _, _) = s.with_seg_kinds(&set(&[0]), SegType::Arc, 0.005).unwrap();
    let Seg::Arc { bulge, .. } = a.segs[0] else {
        panic!("{:?}", a.segs[0])
    };
    // the farthest point of the first lobe, sampled as the conversion does
    let top = (1..64)
        .map(|k| s.eval(0, k as f64 / 64.0).unwrap())
        .fold(
            [0.0, f64::MIN],
            |b, p| if p[1] > b[1] + 1e-12 { p } else { b },
        );
    let n = a.nearest(top).unwrap();
    assert!(n.dist < 1e-9, "the arc passes through the lobe: {n:?}");
    assert!(
        bulge < 0.0,
        "bulging left of the chord is clockwise: {bulge}"
    );
    assert!(
        (bulge - (PI / 8.0).tan()).abs() > 1e-3,
        "not the quarter circle"
    );
    // a straight cubic (handles on the chord) still becomes the quarter circle turning counter-clockwise
    let st = Contour::new([0.0, 0.0]).cubic([5.0, 0.0], [12.0, 0.0], [20.0, 0.0]);
    let (q, _, _) = st.with_seg_kinds(&set(&[0]), SegType::Arc, 0.005).unwrap();
    match q.segs[0] {
        Seg::Arc { bulge, .. } => assert!((bulge - (PI / 8.0).tan()).abs() < 1e-12),
        s => panic!("{s:?}"),
    }
}

#[test]
fn an_arc_takes_a_typed_radius_and_keeps_its_way_round() {
    let m = mixed();
    let r = m.with_arc_radius(1, 15.0).unwrap();
    assert!((r.arc_radius(1).unwrap() - 15.0).abs() < 1e-9);
    match r.segs[1] {
        Seg::Arc { to, bulge } => {
            assert_eq!(to, [40.0, 20.0]);
            assert!(
                bulge > 0.0 && bulge < 1.0,
                "the short way, counter-clockwise: {bulge}"
            );
        }
        s => panic!("{s:?}"),
    }
    // the long way round stays long
    let long = Contour::new([0.0, 0.0]).arc([10.0, 0.0], -2.0);
    let r = long.with_arc_radius(0, 8.0).unwrap();
    match r.segs[0] {
        Seg::Arc { bulge, .. } => assert!(bulge < -1.0, "{bulge}"),
        s => panic!("{s:?}"),
    }
    assert!((r.arc_radius(0).unwrap() - 8.0).abs() < 1e-9);
    assert_eq!(m.with_arc_radius(1, 9.0), Err(CurveError::RadiusTooSmall));
    assert_eq!(m.with_arc_radius(0, 30.0), Err(CurveError::NoSuchSeg));
}

/// The two handles at node `n`, as vectors from the node.
fn arms(c: &Contour, n: usize) -> (Option<Pt>, Option<Pt>) {
    let p = c.node(n).unwrap();
    let (i, o) = c.handles_at(n);
    (i.map(|(_, q)| sub(q, p)), o.map(|(_, q)| sub(q, p)))
}

/// A node made smooth: the handles end collinear through the node, each keeping its length; a handle on its
/// node gets a third of its chord; a line or an arc on one side sets the direction; nothing else moves.
#[test]
fn make_smooth_aligns_the_handles_and_keeps_their_lengths() {
    // a corner between two cubics: handles up-left and up-right
    let c = Contour::new([0.0, 0.0])
        .cubic([0.0, 10.0], [7.0, 7.0], [10.0, 0.0])
        .cubic([13.0, 4.0], [20.0, 10.0], [20.0, 0.0]);
    assert!(!c.is_smooth(1));
    let s = c.with_node_smooth(1).unwrap();
    assert!(s.is_smooth(1));
    let ((bi, bo), (ai, ao)) = (arms(&c, 1), arms(&s, 1));
    let (bi, bo, ai, ao) = (bi.unwrap(), bo.unwrap(), ai.unwrap(), ao.unwrap());
    assert!((len(ai) - len(bi)).abs() < 1e-9 && (len(ao) - len(bo)).abs() < 1e-9);
    assert!(cross(ai, ao).abs() < 1e-9 && dot2(ai, ao) < 0.0);
    // the direction halves the turn between them: here straight up and right, both 45° off it
    let d = super::super::unit(ao);
    assert!(near(
        d,
        super::super::unit(sub(super::super::unit(bo), super::super::unit(bi))),
        1e-12
    ));
    // only the two handles moved
    assert_eq!(s.start, c.start);
    assert_eq!(s.segs[0].to(), c.segs[0].to());
    assert_eq!(
        s.segs[1],
        Seg::Cubic {
            c1: s.node(1).map(|p| [p[0] + ao[0], p[1] + ao[1]]).unwrap(),
            c2: [20.0, 10.0],
            to: [20.0, 0.0]
        }
    );
    // smooth already: back aligned, the same
    let again = s.with_node_smooth(1).unwrap();
    assert!(near(arms(&again, 1).1.unwrap(), ao, 1e-9));

    // a corner of the Path tool between two smooth nodes: both handles on the node; the direction from node 0 to node 2
    let k = Contour::new([0.0, 0.0])
        .cubic([0.0, 5.0], [10.0, 0.0], [10.0, 0.0])
        .cubic([10.0, 0.0], [15.0, 5.0], [30.0, 0.0]);
    let s = k.with_node_smooth(1).unwrap();
    let (i, o) = arms(&s, 1);
    assert!(near(i.unwrap(), [-10.0 / 3.0, 0.0], 1e-9), "{i:?}");
    assert!(near(o.unwrap(), [20.0 / 3.0, 0.0], 1e-9), "{o:?}");
    assert!(s.is_smooth(1));

    // a line in, a cubic out: the cubic's handle follows the line
    let l = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .cubic([12.0, 6.0], [20.0, 6.0], [20.0, 0.0]);
    let s = l.with_node_smooth(1).unwrap();
    let o = arms(&s, 1).1.unwrap();
    assert!(near(o, [40f64.sqrt(), 0.0], 1e-9), "{o:?}");
    // a cubic in, an arc out: the cubic's incoming handle follows the arc's start tangent (straight down at (10, 0))
    let a = Contour::new([0.0, 0.0])
        .cubic([3.0, 3.0], [8.0, 4.0], [10.0, 0.0])
        .arc([20.0, 0.0], -1.0);
    let s = a.with_node_smooth(1).unwrap();
    let i = arms(&s, 1).0.unwrap();
    let t = a.tangent(1, 0.0).unwrap();
    assert!(cross(i, t).abs() < 1e-9 && dot2(i, t) < 0.0, "{i:?} {t:?}");
    assert!((len(i) - 20f64.sqrt()).abs() < 1e-9);
}

#[test]
fn make_smooth_is_refused_where_it_is_not_defined() {
    let open = Contour::new([0.0, 0.0])
        .cubic([0.0, 5.0], [5.0, 5.0], [10.0, 0.0])
        .line([20.0, 0.0]);
    assert_eq!(open.with_node_smooth(0), Err(CurveError::EndNode));
    assert_eq!(open.with_node_smooth(2), Err(CurveError::EndNode));
    assert_eq!(mixed().with_node_smooth(1), Err(CurveError::NoHandle));
    assert_eq!(mixed().with_node_smooth(9), Err(CurveError::NoSuchSeg));
    // there and back along a line, handles on the nodes: no direction through node 1 (its neighbours are one point)
    let back = Contour::new([0.0, 0.0])
        .cubic([0.0, 0.0], [10.0, 0.0], [10.0, 0.0])
        .cubic([10.0, 0.0], [0.0, 0.0], [0.0, 0.0]);
    back.validate().expect("valid");
    assert_eq!(back.with_node_smooth(1), Err(CurveError::NoDirection));
    // the closing node of a closed contour has two sides
    let closed = mixed();
    assert!(closed.with_node_smooth(3).is_ok());
}

/// A cubic with a small loop: a point on one branch beside the crossing was given one on the other branch.
#[test]
fn a_point_on_a_curve_that_crosses_itself_is_its_own_nearest() {
    let c = Contour::new([91.45, 132.43])
        .cubic([97.43, 138.26], [64.77, 108.15], [71.82, 110.39])
        .cubic([110.0, 140.0], [40.0, 140.0], [80.0, 110.0]);
    for i in 0..2 {
        for k in 0..=500 {
            let p = c.eval(i, f64::from(k) / 500.0).unwrap();
            let n = c.nearest(p).unwrap();
            assert!(n.dist < 1e-7, "{i} {k}: {n:?}");
        }
    }
}

/// Beside a handle that lies on its node a curve hardly moves with its parameter: the point found is still the nearest.
#[test]
fn the_nearest_point_beside_a_handle_on_its_node() {
    let (a, b) = ([0.0, 0.0], [40.0, 10.0]);
    for (c1, c2) in [
        (a, [30.0, 40.0]),
        ([5.0, 30.0], b),
        (a, b),
        (a, [-20.0, 25.0]),
    ] {
        let c = Contour::new(a).cubic(c1, c2, b);
        let on: Vec<Pt> = (0..=200_000)
            .map(|k| c.eval(0, f64::from(k) / 200_000.0).unwrap())
            .collect();
        for k in 0..60 {
            let (r, turn) = (0.02 * f64::from(k % 12) + 0.01, f64::from(k) * 0.7);
            for n in [a, b] {
                let p = [n[0] + r * turn.cos(), n[1] + r * turn.sin()];
                let far = |q: &Pt| (q[0] - p[0]).hypot(q[1] - p[1]);
                let least = on.iter().map(far).fold(f64::INFINITY, f64::min);
                let found = c.nearest(p).unwrap().dist;
                assert!(found < least + 1e-6, "{c1:?} {c2:?} {p:?}: {found} {least}");
            }
        }
    }
}

fn dot2(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

#[test]
fn near_straight_arc_falls_back_instead_of_out_of_range() {
    // 1000 mm chord with 0.02 mm sagitta has radius ~6.25e6 mm > MAX_ABS_MM:
    // 3-point pen arc must fall back to a line rather than failing validate() with OutOfRange.
    let nodes = [
        crate::curve::pen::Node::corner([0.0, 0.0]),
        crate::curve::pen::Node::arc_end([1000.0, 0.0], [500.0, 0.02]),
    ];
    let c = crate::curve::pen::contour(&nodes, false).expect("falls back to valid line");
    assert!(matches!(c.segs.as_slice(), [Seg::Line { .. }]));

    // Nearly straight cubic converted to Arc must fall back to quarter-circle arc instead of OutOfRange.
    let flat_cubic = Contour::new([0.0, 0.0]).cubic([33.0, 0.001], [67.0, 0.001], [100.0, 0.0]);
    let (converted, _, _) = flat_cubic
        .with_seg_kinds(&[0].into_iter().collect(), SegType::Arc, 0.01)
        .expect("falls back to valid arc");
    assert!(matches!(converted.segs.as_slice(), [Seg::Arc { .. }]));
}
