//! Curves everywhere AC4a: a handle dragged alone, handles pulled out of a node, a segment bent by a point of it, a handle given
//! by length and angle, and a node dragged onto another. Fixed cases with values worked out by hand, and seeded random ones.
use super::super::*;
use super::node_types::{check, rand_contour, Rng};
use std::collections::BTreeSet;
use Handle::{End, Start};
use NodeType::{Corner, Smooth, Symmetric};

fn near(a: Pt, b: Pt) -> bool {
    dist(a, b) < 1e-9
}

fn nodes(c: &Contour) -> Vec<Pt> {
    (0..c.node_count()).filter_map(|n| c.node(n)).collect()
}

/// 40 x 20, nodes at (0, 0), (40, 0), (40, 20), (0, 20).
fn rect() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .line([0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes")
}

/// Two curves that meet at (20, 0) with handles 6 mm long to the left and 3 mm to the right.
fn wave() -> Contour {
    Contour::new([0.0, 0.0])
        .cubic([5.0, 10.0], [14.0, 0.0], [20.0, 0.0])
        .cubic([23.0, 0.0], [35.0, 10.0], [40.0, 0.0])
}

fn pt_at(c: &Contour, i: usize, t: f64) -> Pt {
    c.eval(i, t).expect("a point")
}

#[test]
fn a_handle_dragged_alone_makes_a_corner_also_when_it_stays_in_line() {
    for c in [
        wave(),
        wave().with_node_type(1, Smooth).unwrap(),
        wave().with_node_type(1, Symmetric).unwrap(),
    ] {
        let was = c.handles_at(1).0;
        for to in [[30.0, 0.0], [23.0, 9.0]] {
            let m = c.with_handle_alone(1, Start, to).unwrap();
            check(&m);
            assert_eq!(m.handles_at(1), (was, Some((1, to))));
            assert_eq!(m.node_type(1), Some(Corner));
            // dragged once more it is still alone
            let m = m.with_handle_smooth(1, Start, [20.0, 7.0]).unwrap();
            assert_eq!(m.handles_at(1).0, was);
        }
        let (_, Some((_, now))) = c.handles_at(1) else {
            panic!("a handle")
        };
        assert_eq!(c.with_handle_alone(1, Start, now).unwrap(), c);
    }
    let l = rect().with_handle_alone(1, Start, [1.0, 1.0]);
    assert_eq!(l, Err(CurveError::NoSuchSeg));
}

#[test]
fn a_pair_of_handles_comes_out_of_a_node_between_lines() {
    let c = rect();
    // from (40, 20) up and to the left: towards (0, 20), so the handle after the node follows the pointer
    assert_eq!(c.handle_towards(2, [-9.0, 3.0]), Start);
    assert_eq!(c.handle_towards(2, [3.0, -9.0]), End);
    let m = c.with_handles_pulled(2, Start, [30.0, 25.0]).unwrap();
    check(&m);
    assert_eq!(nodes(&m), nodes(&c));
    let Seg::Cubic { c1, c2, .. } = m.segs[1] else {
        panic!("{m:?}")
    };
    assert!(near(c1, [40.0, 20.0 / 3.0]) && near(c2, [50.0, 15.0]));
    let Seg::Cubic { c1, c2, .. } = m.segs[2] else {
        panic!("{m:?}")
    };
    assert!(near(c1, [30.0, 25.0]) && near(c2, [40.0 / 3.0, 20.0]));
    assert_eq!((m.segs[0], m.segs[3]), (c.segs[0], c.segs[3]));
    assert_eq!(m.types(), [Corner, Corner, Symmetric, Corner]);
    // the other handle pulled to the same place: the mirror image
    let e = c.with_handles_pulled(2, End, [30.0, 25.0]).unwrap();
    assert!(near(e.handles_at(2).0.unwrap().1, [30.0, 25.0]));
    assert!(near(e.handles_at(2).1.unwrap().1, [50.0, 15.0]));
    // back on the node: nothing happened
    assert_eq!(c.with_handles_pulled(2, Start, [40.0, 20.0]).unwrap(), c);
    // it has handles now
    assert!(!m.is_bare(2) && m.is_bare(0));
    assert_eq!(
        m.with_handles_pulled(2, Start, [0.0, 0.0]),
        Err(CurveError::NoHandle)
    );
}

#[test]
fn an_end_and_a_node_beside_an_arc_get_one_handle_and_one_between_arcs_none() {
    let c = Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .arc([20.0, 20.0], 1.0)
        .arc([20.0, 50.0], 0.5);
    let m = c.with_handles_pulled(0, Start, [5.0, 9.0]).unwrap();
    assert_eq!(m.handles_at(0), (None, Some((0, [5.0, 9.0]))));
    assert!(m.types().is_empty());
    let m = c.with_handles_pulled(1, Start, [12.0, 9.0]).unwrap();
    assert_eq!(m.handles_at(1), (Some((0, [12.0, 9.0])), None));
    assert_eq!(&m.segs[1..], &c.segs[1..]);
    assert!(!c.is_bare(2) && !c.is_bare(3) && !c.is_bare(9));
    // handles that lie on their node do not show either: they come out too
    let hidden = Contour::new([0.0, 0.0])
        .cubic([5.0, 5.0], [20.0, 0.0], [20.0, 0.0])
        .cubic([20.0, 0.0], [35.0, 5.0], [40.0, 0.0]);
    assert!(hidden.is_bare(1) && !hidden.is_bare(0));
    let m = hidden.with_handles_pulled(1, Start, [25.0, 5.0]).unwrap();
    assert_eq!(
        m.handles_at(1),
        (Some((0, [15.0, -5.0])), Some((1, [25.0, 5.0])))
    );
}

#[test]
fn a_line_bends_into_a_curve_through_the_pointer_and_stays_a_line_along_itself() {
    let c = rect();
    let m = c.with_seg_bent(0, 0.5, [0.0, -6.0]).unwrap();
    // the middle moves by three quarters of what both handles do
    let Seg::Cubic { c1, c2, .. } = m.segs[0] else {
        panic!("{m:?}")
    };
    assert!(near(c1, [40.0 / 3.0, -8.0]) && near(c2, [80.0 / 3.0, -8.0]));
    assert!(near(pt_at(&m, 0, 0.5), [20.0, -6.0]));
    assert_eq!(nodes(&m), nodes(&c));
    assert_eq!(m.segs[1..], c.segs[1..]);
    for d in [[0.0, 0.0], [7.0, 0.0]] {
        assert_eq!(c.with_seg_bent(0, 0.3, d).unwrap(), c, "{d:?}");
    }
    for t in [0.0, 1.0, f64::NAN] {
        assert_eq!(c.with_seg_bent(0, t, [0.0, 1.0]), Err(CurveError::BadParam));
    }
    assert_eq!(
        c.with_seg_bent(4, 0.5, [0.0, 1.0]),
        Err(CurveError::NoSuchSeg)
    );
}

#[test]
fn a_node_that_was_a_corner_between_two_lines_in_a_row_is_free_when_one_bends() {
    // a node added on a straight side, then half of the side pulled
    let (c, _) = rect().split(0, 0.5).unwrap();
    let m = c.with_seg_bent(0, 0.5, [0.0, -3.0]).unwrap();
    assert!(near(pt_at(&m, 0, 0.5), [10.0, -3.0]));
    assert_eq!(m.node_type(1), Some(Corner));
}

#[test]
fn an_arc_gets_the_radius_that_reaches_the_pointer_and_flat_it_is_a_line() {
    let c = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 1.0)
        .line([20.0, 30.0])
        .line([0.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    // the half circle of radius 10 below the chord, its middle pulled up from 10 to 5 below: radius (10² + 5²) / (2·5)
    let m = c.with_seg_bent(0, 0.5, [0.0, 5.0]).unwrap();
    assert!((m.arc_radius(0).unwrap() - 12.5).abs() < 1e-9);
    assert!(near(pt_at(&m, 0, 0.5), [10.0, -5.0]));
    assert_eq!((nodes(&m), &m.segs[1..]), (nodes(&c), &c.segs[1..]));
    // on to the other side
    let m = c.with_seg_bent(0, 0.5, [0.0, 15.0]).unwrap();
    assert!((m.arc_radius(0).unwrap() - 12.5).abs() < 1e-9);
    assert!(near(pt_at(&m, 0, 0.5), [10.0, 5.0]));
    // onto the chord, exactly or by less than a circle can show
    for up in [10.0, 10.0 + 1e-5] {
        let m = c.with_seg_bent(0, 0.5, [0.0, up]).unwrap();
        assert_eq!(m.segs[0], Seg::Line { to: [20.0, 0.0] });
    }
    // past an end of the chord no arc between the ends passes
    assert!(c.with_seg_bent(0, 0.5, [15.0, 10.0]).is_err());
    // a half circle and its chord: nothing would be left
    let half = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 1.0)
        .line([0.0, 0.0])
        .close()
        .unwrap();
    assert_eq!(
        half.with_seg_bent(0, 0.5, [0.0, 10.0]),
        Err(CurveError::NoArea)
    );
    // nor of a circle of two arcs, when the one goes onto the other; a little beside it is a thin sickle
    let circle = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 1.0)
        .arc([0.0, 0.0], 1.0)
        .close()
        .unwrap();
    let across = circle.with_seg_bent(0, 0.5, [0.0, 20.0]);
    assert_eq!(across, Err(CurveError::NoArea));
    let across = circle.with_seg_bent(1, 0.5, [0.0, -20.0]);
    assert_eq!(across, Err(CurveError::NoArea));
    for up in [5.0, 19.9, 20.1] {
        let m = circle.with_seg_bent(0, 0.5, [0.0, up]).unwrap();
        assert!(near(pt_at(&m, 0, 0.5), [10.0, up - 10.0]));
        assert_eq!(m.segs[1], circle.segs[1]);
    }
    // a smooth node beside it follows
    let s = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 0.5)
        .cubic([24.0, 0.0], [35.0, 10.0], [40.0, 0.0])
        .with_node_type(1, Smooth)
        .unwrap();
    for up in [2.0, 5.0] {
        let m = s.with_seg_bent(0, 0.5, [0.0, up]).unwrap();
        assert_eq!(m.node_type(1), Some(Smooth), "{m:?}");
        let (h, dir) = (m.handles_at(1).1.unwrap().1, m.tangent(0, 1.0).unwrap());
        assert!(near(unit(sub(h, [20.0, 0.0])), dir));
    }
}

#[test]
fn bending_a_curve_keeps_its_smooth_nodes_smooth() {
    let c = wave().with_node_type(1, Smooth).unwrap();
    let m = c.with_seg_bent(1, 0.5, [0.0, 6.0]).unwrap();
    assert!(near(pt_at(&m, 1, 0.5), add(pt_at(&c, 1, 0.5), [0.0, 6.0])));
    assert_eq!(m.node_type(1), Some(Smooth));
    let (Some((_, hi)), Some((_, ho))) = m.handles_at(1) else {
        panic!("handles")
    };
    let p = [20.0, 0.0];
    assert!(near(ho, [23.0, 8.0]));
    assert!((dist(hi, p) - 6.0).abs() < 1e-9 && cross(sub(hi, p), sub(ho, p)).abs() < 1e-9);
    // beside a line only the length of the handle is free: the far handle does the rest
    let l = Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .cubic([25.0, 0.0], [40.0, 5.0], [40.0, 20.0])
        .line([40.0, 40.0]);
    let m = l.with_seg_bent(1, 0.5, [2.0, -2.0]).unwrap();
    assert!(near(pt_at(&m, 1, 0.5), add(pt_at(&l, 1, 0.5), [2.0, -2.0])));
    assert_eq!([1, 2].map(|n| m.node_type(n)), [Some(Smooth); 2]);
    assert!(near(m.handles_at(1).1.unwrap().1, [25.0 + 16.0 / 3.0, 0.0]));
    assert!(near(m.handles_at(2).0.unwrap().1, [40.0, 5.0 - 16.0 / 3.0]));
    // both handles across the pull: nothing to give
    let u = Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .cubic([25.0, 0.0], [25.0, 20.0], [20.0, 20.0])
        .line([0.0, 20.0]);
    let m = u.with_seg_bent(1, 0.5, [3.0, 50.0]).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [29.0, 0.0]));
    assert!(near(m.handles_at(2).0.unwrap().1, [29.0, 20.0]));
}

fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}

/// A closed curve of one segment: its one node keeps its type, and the point goes along.
#[test]
fn a_curve_of_one_segment_keeps_its_type_when_it_bends() {
    let c = Contour::new([0.0, 0.0])
        .cubic([20.0, 30.0], [-20.0, 30.0], [0.0, 0.0])
        .close()
        .unwrap();
    let m = c.with_seg_bent(0, 0.5, [3.0, 5.0]).unwrap();
    let was = pt_at(&c, 0, 0.5);
    assert!(near(pt_at(&m, 0, 0.5), [was[0] + 3.0, was[1] + 5.0]));
    for t in [Smooth, Symmetric] {
        let s = c.with_node_type(0, t).unwrap();
        assert_eq!(s.node_type(0), Some(t));
        for (at, d) in [(0.25, [3.0, 5.0]), (0.8, [-2.0, 4.0]), (0.02, [1.0, 1.0])] {
            let m = s.with_seg_bent(0, at, d).unwrap();
            assert_eq!(m.node_type(0), Some(t), "{at}: {m:?}");
            let at = at.clamp(0.1, 0.9);
            let was = pt_at(&s, 0, at);
            assert!(near(pt_at(&m, 0, at), [was[0] + d[0], was[1] + d[1]]));
        }
        // in the middle the handles pull equally hard: it stays
        assert_eq!(s.with_seg_bent(0, 0.5, [3.0, 5.0]).unwrap(), s);
    }
}
#[test]
fn random_bends_and_pulls_keep_the_nodes_the_types_and_the_other_segments() {
    let mut r = Rng(0x5eed_0004);
    let (mut bent, mut exact) = (0, 0);
    for k in 0..3000 {
        let mut c = rand_contour(&mut r);
        if k % 3 == 0 {
            c = Contour::of(c.start, c.segs, c.closed);
        }
        let (i, t) = (r.below(c.segs.len()), r.within(0.02, 0.98));
        let d = [r.within(-12.0, 12.0), r.within(-12.0, 12.0)];
        let Ok(m) = c.with_seg_bent(i, t, d) else {
            assert!(matches!(c.segs[i], Seg::Arc { .. }), "only an arc refuses");
            continue;
        };
        bent += 1;
        check(&m);
        assert_eq!(nodes(&m), nodes(&c));
        let ends = [i, (i + 1) % c.node_count()];
        for n in 0..c.node_count() {
            let (was, now) = (c.node_type(n), m.node_type(n));
            // a corner beside a line that is a curve now can come to be in line by chance
            assert!(was == now || ends.contains(&n) && was == Some(Corner));
        }
        for (j, s) in c.segs.iter().enumerate().filter(|(j, _)| *j != i) {
            let moved = ends.iter().any(|&n| {
                let at = c.segs_of_node(n);
                c.is_smooth(n) && (at.0 == Some(j) || at.1 == Some(j))
            });
            assert!(moved || m.segs[j] == *s, "segment {j} of {c:?}");
        }
        let free = ends.iter().all(|&n| !c.handle_follows(n));
        let arc = matches!(c.segs[i], Seg::Arc { .. });
        if !arc && free && (0.1..=0.9).contains(&t) {
            exact += 1;
            assert!(near(pt_at(&m, i, t), add(pt_at(&c, i, t), d)));
        }
        if arc {
            let want = add(pt_at(&c, i, t), d);
            let off = m.nearest(want).expect("near").dist;
            assert!(off < 1e-3, "{off}");
        }
        let n = r.below(c.node_count());
        let h = c.handle_towards(n, d);
        let p = c.node(n).expect("a node");
        match c.with_handles_pulled(n, h, add(p, d)) {
            Ok(m) => {
                check(&m);
                assert!(c.is_bare(n) && !m.is_bare(n) && nodes(&m) == nodes(&c));
                if let (Some((_, a)), Some((_, b))) = m.handles_at(n) {
                    assert_eq!(m.node_type(n), Some(Symmetric));
                    assert!(near(add(a, b), add(p, p)));
                }
                for k in (0..c.node_count()).filter(|k| *k != n && c.is_smooth(*k)) {
                    assert_eq!(m.node_type(k), c.node_type(k));
                }
            }
            Err(_) => assert!(!c.is_bare(n)),
        }
    }
    assert!(bent > 2000 && exact > 800, "{bent} {exact}");
}

#[test]
fn a_handle_is_read_and_typed_as_a_length_and_an_angle() {
    let c = wave();
    assert_eq!(c.handle_polar(1, Start), Some((3.0, 0.0)));
    assert_eq!(c.handle_polar(0, End), Some((6.0, 180.0)));
    assert_eq!(rect().handle_polar(0, Start), None);
    // the length alone keeps the direction, the angle alone the length; the other handle turns
    let m = c.with_handle_polar(1, Start, Some(8.0), None).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [28.0, 0.0]));
    assert_eq!(m.handles_at(1).0, c.handles_at(1).0);
    let m = c.with_handle_polar(1, Start, None, Some(90.0)).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [20.0, 3.0]));
    assert!(near(m.handles_at(1).0.unwrap().1, [20.0, -6.0]));
    let m = c.with_handle_polar(0, End, Some(2.0), Some(270.0)).unwrap();
    let (l, a) = m.handle_polar(0, End).unwrap();
    assert!((l - 2.0).abs() < 1e-9 && (a + 90.0).abs() < 1e-9);
    // typing "0.5" passes 0 on the way: the direction is kept, and the node stays smooth
    let zero = c.with_handle_polar(1, Start, Some(0.0), None).unwrap();
    assert_eq!(zero.node_type(1), Some(Smooth));
    let back = zero.with_handle_polar(1, Start, Some(3.0), None).unwrap();
    assert!(near(back.handles_at(1).1.unwrap().1, [23.0, 0.0]));
    // a handle on its node: the way the curve leaves, and a third of the chord when only an angle is given
    let k = Contour::new([0.0, 0.0]).cubic([0.0, 0.0], [30.0, 10.0], [30.0, 0.0]);
    let (l, a) = k.handle_polar(0, Start).unwrap();
    assert!(l == 0.0 && (a - 10f64.atan2(30.0).to_degrees()).abs() < 1e-9);
    let m = k.with_handle_polar(0, Start, None, Some(90.0)).unwrap();
    assert!(near(m.handles_at(0).1.unwrap().1, [0.0, 10.0]));
    // beside a line the line gives the direction, and a length is that length, also a little off the line
    let l =
        Contour::new([0.0, 0.0])
            .line([20.0, 0.0])
            .cubic([25.0, 0.04], [40.0, 5.0], [40.0, 20.0]);
    assert!(l.handle_follows(1) && !l.handle_follows(2) && !c.handle_follows(1));
    let m = l
        .with_handle_polar(1, Start, Some(10.0), Some(45.0))
        .unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [30.0, 0.0]));
}

#[test]
fn a_dragged_node_goes_onto_the_nearest_node_it_can_be_on() {
    let c = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .line([0.5, 20.0])
        .line([0.5, 3.0]);
    let end = BTreeSet::from([4]);
    let (p, m) = (c.with_nodes_onto_another(&end, 4, [0.4, 0.6], 2.0)).expect("the start");
    assert_eq!((p, m.end()), ([0.0, 0.0], [0.0, 0.0]));
    // out of reach, and the node beside it
    assert!(c
        .with_nodes_onto_another(&end, 4, [0.4, 0.6], 0.5)
        .is_none());
    assert!(c
        .with_nodes_onto_another(&end, 4, [0.5, 19.0], 2.0)
        .is_none());
    // the nodes that move along are no target
    let both = BTreeSet::from([0, 4]);
    assert!(c
        .with_nodes_onto_another(&both, 4, [0.4, 0.6], 2.0)
        .is_none());
}

/// Setting the type of many nodes takes one pass, and says the same as one by one.
#[test]
fn many_nodes_take_a_type_together_as_one_by_one() {
    let mut r = Rng(0x5eed_0005);
    for k in 0..600 {
        let c = rand_contour(&mut r);
        let c = if k % 2 == 0 {
            Contour::of(c.start, c.segs, c.closed)
        } else {
            c
        };
        let nodes: BTreeSet<usize> = (0..c.node_count()).filter(|_| r.unit() < 0.6).collect();
        for t in [Corner, Smooth, Symmetric] {
            let (mut one, mut no) = (c.clone(), vec![]);
            for &n in &nodes {
                assert_eq!(one.type_refused(n, t), one.with_node_type(n, t).err());
                match one.with_node_type(n, t) {
                    Ok(next) => one = next,
                    Err(e) => no.push((n, e)),
                }
            }
            let (all, refused) = c.with_node_types(&nodes, t);
            check(&all);
            assert_eq!((all, refused), (one, no));
        }
    }
    // a node whose handle would leave the range is refused and put back
    let far = MAX_ABS_MM - 1.0;
    let c = Contour::new([0.0, 0.0])
        .cubic([0.0, 5.0], [far - 900.0, 0.0], [far, 0.0])
        .cubic([far, 5.0], [9.0, 0.0], [9.0, 9.0]);
    let (m, refused) = c.with_node_types(&BTreeSet::from([1]), Symmetric);
    assert_eq!((m, refused.len()), (c, 1));
}
