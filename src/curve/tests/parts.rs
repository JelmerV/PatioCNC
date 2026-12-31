//! Curves everywhere AC1b: deleting nodes with a refit, deleting a segment, breaking at a node and joining ends.
use super::super::*;
use super::node_types::{check, rand_contour, Rng};
use super::plain;
use std::collections::BTreeSet;

fn cubic() -> Contour {
    Contour::new([0.0, 0.0]).cubic([10.0, 30.0], [45.0, 25.0], [60.0, -5.0])
}

fn one(c: &Contour, n: usize) -> Contour {
    c.without_nodes_refit(&BTreeSet::from([n]))
        .expect("deletes")
}

/// How far apart two segments' control points are.
fn apart(a: &Seg, b: &Seg) -> f64 {
    match (a, b) {
        (
            Seg::Cubic { c1, c2, to },
            Seg::Cubic {
                c1: d1,
                c2: d2,
                to: e,
            },
        ) => dist(*c1, *d1).max(dist(*c2, *d2)).max(dist(*to, *e)),
        _ => f64::INFINITY,
    }
}

#[test]
fn a_split_curve_comes_back_when_its_new_nodes_are_deleted() {
    let c = cubic();
    for t in [0.1, 0.35, 0.5, 0.8] {
        let (s, _) = c.split(0, t).unwrap();
        let d = apart(&one(&s, 1).segs[0], &c.segs[0]);
        assert!(d < 1e-6, "split at {t}: {d}");
    }
    let (s, _) = c.split(0, 0.6).unwrap();
    let (s, _) = s.split(0, 0.3).unwrap();
    let back = s.without_nodes_refit(&BTreeSet::from([1, 2])).unwrap();
    assert!(apart(&back.segs[0], &c.segs[0]) < 1e-6, "{back:?}");
    // without the refit the outer handles stay as short as the split made them
    assert!(
        apart(
            &s.without_nodes(&BTreeSet::from([1, 2])).unwrap().segs[0],
            &c.segs[0]
        ) > 5.0
    );
}

#[test]
fn a_refit_keeps_the_end_tangents_and_lies_near_the_removed_shape() {
    // a line into a quarter circle into a curve: one gentle bend
    let c = Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .arc([40.0, 20.0], (std::f64::consts::PI / 8.0).tan())
        .cubic([40.0, 30.0], [38.0, 40.0], [38.0, 50.0]);
    let m = c.without_nodes_refit(&BTreeSet::from([1, 2])).unwrap();
    assert_eq!(m.segs.len(), 1);
    assert!(matches!(m.segs[0], Seg::Cubic { .. }));
    assert_eq!((m.start, m.end()), (c.start, c.end()));
    for (seg, t) in [(0, 0.0), (2, 1.0)] {
        let (a, b) = (c.tangent(seg, t).unwrap(), m.tangent(0, t).unwrap());
        assert!(dist(a, b) < 1e-9, "{a:?} {b:?}");
    }
    let off = (0..=100)
        .map(|k| {
            c.nearest(m.eval(0, k as f64 / 100.0).unwrap())
                .unwrap()
                .dist
        })
        .fold(0.0, f64::max);
    assert!(off < 1.0, "{off} mm");
}

#[test]
fn lines_and_arcs_of_one_circle_join_as_without_a_refit() {
    let lines = Contour::new([0.0, 0.0]).line([10.0, 0.0]).line([10.0, 9.0]);
    assert_eq!(one(&lines, 1).segs, [Seg::Line { to: [10.0, 9.0] }]);
    let circle = Contour::circle_of([5.0, 5.0], 10.0).unwrap();
    let (c, _) = circle.split(0, 0.4).unwrap();
    let back = one(&c, 1);
    assert_eq!(back.segs.len(), 2);
    let Seg::Arc { bulge, .. } = back.segs[0] else {
        panic!("{back:?}")
    };
    assert!((bulge - 1.0).abs() < 1e-9);
    // arcs of two circles have no arc between them: a curve, not the straight line of a plain delete
    let two = Contour::new([0.0, 0.0])
        .arc([10.0, 0.0], -0.5)
        .arc([20.0, 0.0], 0.5);
    assert!(matches!(one(&two, 1).segs[0], Seg::Cubic { .. }));
    let plain = two.without_nodes(&BTreeSet::from([1])).unwrap();
    assert_eq!(plain.segs, [Seg::Line { to: [20.0, 0.0] }]);
}

#[test]
fn deleting_too_much_is_refused_and_ends_take_their_segment_along() {
    let c = cubic().line([80.0, 0.0]).line([90.0, 9.0]);
    let m = c.without_nodes_refit(&BTreeSet::from([0, 3])).unwrap();
    assert_eq!(
        (m.start, m.segs.len(), m.end()),
        ([60.0, -5.0], 1, [80.0, 0.0])
    );
    let all = BTreeSet::from([0, 1, 2]);
    assert_eq!(c.without_nodes_refit(&all), Err(CurveError::TooFewNodes));
    let none = BTreeSet::from([4]);
    assert_eq!(c.without_nodes_refit(&none), Err(CurveError::NoSuchSeg));
    let square = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    let two = BTreeSet::from([0, 2]);
    assert_eq!(square.without_nodes_refit(&two), Err(CurveError::NoArea));
    // the start goes: the outline starts at the next node
    let m = one(&square, 0);
    assert_eq!((m.start, m.closed, m.segs.len()), ([10.0, 0.0], true, 3));
}

/// Every segment `moves` says is somewhere is there with the same points, and so is every node.
fn same_places(c: &Contour, pieces: &[Contour], moves: &Moves) {
    for i in 0..c.segs.len() {
        for t in [0.0, 0.3, 1.0] {
            if let Some((p, s, u)) = moves.place(i, t) {
                let (a, b) = (c.eval(i, t).unwrap(), pieces[p].eval(s, u).unwrap());
                assert!(dist(a, b) < 1e-9, "segment {i} at {t}: {a:?} {b:?}");
            }
        }
    }
    for n in 0..c.node_count() {
        if let Some((p, k)) = moves.nodes[n] {
            assert!(dist(c.node(n).unwrap(), pieces[p].node(k).unwrap()) < 1e-9);
        }
    }
}

/// The types of inner nodes that stayed inner nodes with the same two segments.
fn same_types(c: &Contour, pieces: &[Contour], moves: &Moves) {
    for n in 0..c.node_count() {
        let Some((p, k)) = moves.nodes[n] else {
            continue;
        };
        if let ((Some(_), Some(_)), (Some(_), Some(_))) =
            (c.segs_of_node(n), pieces[p].segs_of_node(k))
        {
            assert_eq!(c.node_type(n), pieces[p].node_type(k), "node {n} of {c:?}");
        }
    }
}

#[test]
fn random_segments_deleted_and_nodes_broken_leave_the_rest_as_it_was() {
    let mut r = Rng(0x5eed_0003);
    for _ in 0..300 {
        let c = rand_contour(&mut r);
        let i = r.below(c.segs.len());
        let e = c.without_seg(i).unwrap();
        let ends = !c.closed && (i == 0 || i == c.segs.len() - 1);
        assert_eq!(e.pieces.len(), if c.closed || ends { 1 } else { 2 });
        assert_eq!(e.moves.segs.iter().filter(|s| s.is_none()).count(), 1);
        assert_eq!(e.moves.segs[i], None);
        let n = r.below(c.node_count());
        let b = c.broken_at(n);
        let end = !c.closed && (n == 0 || n == c.segs.len());
        assert_eq!(b.is_err(), end);
        for e in [Ok(e), b].into_iter().flatten() {
            for p in &e.pieces {
                assert!(!p.closed);
                assert_eq!(p.types().is_empty(), c.types().is_empty());
                check(p);
            }
            same_places(&c, &e.pieces, &e.moves);
            same_types(&c, &e.pieces, &e.moves);
        }
    }
    let c = cubic();
    assert_eq!(c.without_seg(0), Err(CurveError::TooFewNodes));
    assert_eq!(c.without_seg(1), Err(CurveError::NoSuchSeg));
    assert_eq!(c.broken_at(0), Err(CurveError::AlreadyEnd));
    assert_eq!(c.broken_at(1), Err(CurveError::AlreadyEnd));
    assert_eq!(c.broken_at(2), Err(CurveError::NoSuchSeg));
}

#[test]
fn random_curves_broken_and_joined_again_are_the_same_curve() {
    let mut r = Rng(0x5eed_0004);
    let mut both = 0;
    for _ in 0..300 {
        let c = rand_contour(&mut r);
        let n = r.below(c.node_count());
        let Ok(e) = c.broken_at(n) else { continue };
        for how in [JoinEnds::Middle, JoinEnds::Line] {
            let (back, moves) = match e.pieces.as_slice() {
                [open] => {
                    let j = open.with_ends_joined(how).unwrap();
                    (j.pieces[0].clone(), j.moves)
                }
                [a, b] => {
                    both += 1;
                    let j = a.joined_to(a.segs.len(), b, 0, how).unwrap();
                    // the other way: the second runs on, the first goes before it
                    let k = b.joined_to(0, a, a.segs.len(), how).unwrap();
                    assert_eq!(plain(k.contour), plain(j.contour.clone()));
                    same_places(b, std::slice::from_ref(&j.contour), &j.second);
                    (j.contour, j.first)
                }
                p => panic!("{p:?}"),
            };
            check(&back);
            same_places(&e.pieces[0], std::slice::from_ref(&back), &moves);
            assert_eq!(back.closed, c.closed);
            let want = if c.closed {
                let k = c.segs.len();
                (0..k).map(|i| c.segs[(n + i) % k]).collect()
            } else {
                c.segs.clone()
            };
            assert_eq!(back.segs, want);
        }
    }
    assert!(both > 50);
}

#[test]
fn ends_apart_meet_in_the_middle_or_along_a_line() {
    let a = cubic();
    let b = Contour::new([100.0, 0.0]).line([70.0, 5.0]);
    // `b` ends near the end of `a`, so it is turned round
    let j = a.joined_to(1, &b, 1, JoinEnds::Middle).unwrap();
    assert_eq!(j.contour.node(1), Some([65.0, 0.0]));
    let Seg::Cubic { c2, .. } = j.contour.segs[0] else {
        panic!()
    };
    assert_eq!(c2, [50.0, 30.0], "the handle goes along with its node");
    assert_eq!(j.contour.end(), [100.0, 0.0]);
    assert_eq!(j.second.place(0, 0.25), Some((0, 1, 0.75)));
    let j = a.joined_to(1, &b, 1, JoinEnds::Line).unwrap();
    assert_eq!(j.contour.segs.len(), 3);
    assert_eq!(j.contour.segs[0], a.segs[0]);
    assert_eq!(j.contour.segs[1], Seg::Line { to: [70.0, 5.0] });
    // at the start of `a`: it keeps its direction, and `b` comes before it
    let j = a.joined_to(0, &b, 0, JoinEnds::Line).unwrap();
    assert_eq!((j.contour.start, j.contour.end()), ([70.0, 5.0], a.end()));
    assert_eq!(j.first.place(0, 0.25), Some((0, 2, 0.25)));

    let closed = a.with_ends_joined(JoinEnds::Line).unwrap();
    assert!(closed.pieces[0].closed && closed.pieces[0].segs.len() == 2);
    let ring = &closed.pieces[0];
    assert_eq!(
        ring.with_ends_joined(JoinEnds::Line),
        Err(CurveError::NotAnEnd)
    );
    assert_eq!(
        a.joined_to(1, ring, 0, JoinEnds::Line),
        Err(CurveError::NotAnEnd)
    );
    let three = a.clone().line([90.0, 0.0]);
    assert_eq!(
        three.joined_to(1, &b, 0, JoinEnds::Line),
        Err(CurveError::NotAnEnd)
    );
    // one segment cannot close on itself, and a line back has no area
    assert_eq!(
        a.with_ends_joined(JoinEnds::Middle),
        Err(CurveError::TooFewNodes)
    );
    assert_eq!(b.with_ends_joined(JoinEnds::Line), Err(CurveError::NoArea));
}
