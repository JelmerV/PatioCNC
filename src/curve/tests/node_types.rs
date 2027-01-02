//! Curves everywhere AC1b: what a node's type means, what setting it moves, and that every edit and transform keeps the types
//! with their nodes. The random cases are seeded; `rand_contour` is shared with the tests of [`super::parts`].
use super::super::ops::Affine;
use super::super::*;
use std::collections::BTreeSet;
use NodeType::{Corner, Smooth, Symmetric};

/// xorshift: small and the same everywhere.
pub(super) struct Rng(pub u64);
impl Rng {
    pub fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn within(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    pub fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n - 1)
    }
}

/// A wavy ring (or most of one, open) of 4 to 9 nodes with segments of every kind, and types on its nodes set by the rules, so
/// that every type the geometry allows occurs.
pub(super) fn rand_contour(r: &mut Rng) -> Contour {
    let n = 4 + r.below(6);
    let closed = r.unit() < 0.5;
    let at: Vec<Pt> = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + r.within(-0.2, 0.2)) / n as f64;
            let d = r.within(25.0, 45.0);
            [100.0 + d * a.cos(), 80.0 + d * a.sin()]
        })
        .collect();
    let mut c = Contour::new(at[0]);
    for k in 1..=(if closed { n } else { n - 1 }) {
        let (a, b) = (at[k - 1], at[k % n]);
        let mut near = |p: Pt| [p[0] + r.within(-9.0, 9.0), p[1] + r.within(-9.0, 9.0)];
        let (c1, c2) = (near(a), near(b));
        c = match r.below(5) {
            0 => c.line(b),
            1 => c.arc(b, r.within(-0.6, 0.6).max(0.05)),
            _ => c.cubic(c1, c2, b),
        };
    }
    if closed {
        c = c.close().expect("closes");
    }
    for k in 0..c.node_count() {
        let t = [Corner, Smooth, Symmetric][r.below(3)];
        if let Ok(next) = c.with_node_type(k, t) {
            c = next;
        }
    }
    c.validate().expect("valid");
    c
}

/// The contour is valid and each type stored is one that its geometry agrees with.
pub(super) fn check(c: &Contour) {
    c.validate().expect("valid");
    if !c.types().is_empty() {
        assert_eq!(c.types().len(), c.node_count());
        for n in 0..c.node_count() {
            assert_eq!(c.node_type(n), Some(c.types()[n]), "node {n} of {c:?}");
        }
    }
}

fn untyped(c: &Contour) -> Contour {
    let mut c = c.clone();
    c.forget_types();
    c
}

fn near(a: Pt, b: Pt) -> bool {
    dist(a, b) < 1e-9
}

/// Two cubics that meet at (20, 0) with handles to `a` and `b`.
fn two(a: Pt, b: Pt) -> Contour {
    Contour::new([0.0, 0.0])
        .cubic([5.0, 10.0], a, [20.0, 0.0])
        .cubic(b, [35.0, 10.0], [40.0, 0.0])
}

fn handles(c: &Contour, n: usize) -> (Pt, Pt) {
    let (a, b) = c.handles_at(n);
    (a.expect("in").1, b.expect("out").1)
}

#[test]
fn without_stored_types_a_node_is_what_its_handles_say() {
    let c = two([14.0, 0.0], [23.0, 0.0]);
    assert!(c.types().is_empty());
    assert_eq!(
        [0, 1, 2].map(|n| c.node_type(n)),
        [Some(Corner), Some(Smooth), Some(Corner)]
    );
    assert_eq!(c.node_type(3), None);
    assert_eq!(two([14.0, 0.0], [23.0, 2.0]).node_type(1), Some(Corner));
}

#[test]
fn a_type_the_geometry_contradicts_is_a_corner_and_moves_nothing() {
    let bent = two([14.0, 3.0], [23.0, 2.0]);
    let uneven = two([14.0, 0.0], [23.0, 0.0]);
    let even = two([14.0, 0.0], [26.0, 0.0]);
    for (c, asked, want) in [
        (&bent, Smooth, Corner),
        (&bent, Symmetric, Corner),
        (&uneven, Smooth, Smooth),
        (&uneven, Symmetric, Corner),
        (&even, Symmetric, Symmetric),
        (&even, Corner, Corner),
    ] {
        // a type at an end of an open contour is no type either
        let t = c.clone().with_types(vec![asked; 3]).expect("one per node");
        assert_eq!(t.types(), [Corner, want, Corner], "{asked:?}");
        assert_eq!(untyped(&t), *c);
        check(&t);
    }
    for n in [1, 2, 4] {
        assert_eq!(
            bent.clone().with_types(vec![Corner; n]),
            Err(CurveError::NodeTypes)
        );
    }
    assert!(bent
        .clone()
        .with_types(vec![])
        .expect("none")
        .types()
        .is_empty());
}

#[test]
fn setting_a_type_moves_only_what_the_type_needs() {
    let c = two([14.0, 3.0], [23.0, 2.0]);
    let corner = c.with_node_type(1, Corner).expect("corner");
    assert_eq!(untyped(&corner), c, "corner moves nothing");
    assert_eq!(corner.types(), [Corner; 3]);

    // smooth: on one line along the mean direction, each with its length
    let smooth = c.with_node_type(1, Smooth).expect("smooth");
    let p = [20.0, 0.0];
    let (hi, ho) = handles(&smooth, 1);
    let ((wi, wo), mean) = (handles(&c, 1), {
        let (a, b) = handles(&c, 1);
        unit(sub(unit(sub(b, p)), unit(sub(a, p))))
    });
    assert!((dist(hi, p) - dist(wi, p)).abs() < 1e-9 && (dist(ho, p) - dist(wo, p)).abs() < 1e-9);
    assert!(near(unit(sub(ho, p)), mean) && near(unit(sub(p, hi)), mean));

    // symmetric: the same line, and the mean of the lengths
    let sym = c.with_node_type(1, Symmetric).expect("symmetric");
    let (si, so) = handles(&sym, 1);
    let l = (dist(wi, p) + dist(wo, p)) / 2.0;
    assert!(near(so, [p[0] + mean[0] * l, p[1] + mean[1] * l]));
    assert!(near(si, [p[0] - mean[0] * l, p[1] - mean[1] * l]));
    assert_eq!(sym.types(), [Corner, Symmetric, Corner]);

    // a node that is that already does not move, not even by a rounding
    assert_eq!(
        untyped(&smooth.with_node_type(1, Smooth).unwrap()),
        untyped(&smooth)
    );
    assert_eq!(sym.with_node_type(1, Symmetric).unwrap(), sym);
    assert_eq!(
        untyped(&sym.with_node_type(1, Corner).unwrap()),
        untyped(&sym)
    );
}

#[test]
fn a_node_beside_a_line_or_an_arc_can_be_smooth_but_not_symmetric() {
    let line =
        Contour::new([0.0, 0.0])
            .line([20.0, 0.0])
            .cubic([24.0, 3.0], [35.0, 10.0], [40.0, 0.0]);
    let arc = Contour::new([0.0, 0.0]).arc([20.0, 0.0], 0.4).cubic(
        [24.0, 3.0],
        [35.0, 10.0],
        [40.0, 0.0],
    );
    for c in [&line, &arc] {
        assert_eq!(c.with_node_type(1, Symmetric), Err(CurveError::OneHandle));
        let s = c.with_node_type(1, Smooth).expect("smooth");
        let dir = c.tangent(0, 1.0).unwrap();
        let h = s.handles_at(1).1.unwrap().1;
        assert!(near(h, [20.0 + 5.0 * dir[0], 5.0 * dir[1]]), "{h:?}");
        assert_eq!(s.types(), [Corner, Smooth, Corner]);
        for end in [0, 2] {
            for t in [Smooth, Symmetric] {
                assert_eq!(c.with_node_type(end, t), Err(CurveError::EndNode));
            }
            assert_eq!(c.with_node_type(end, Corner).as_ref(), Ok(c));
        }
    }
    let lines = Contour::new([0.0, 0.0]).line([20.0, 0.0]).line([20.0, 9.0]);
    for t in [Smooth, Symmetric] {
        assert_eq!(lines.with_node_type(1, t), Err(CurveError::NoHandle));
    }
    assert_eq!(lines.with_node_type(3, Corner), Err(CurveError::NoSuchSeg));
}

#[test]
fn a_handle_drag_does_what_the_type_says() {
    let p = [20.0, 0.0];
    let c = two([14.0, 0.0], [23.0, 0.0]);
    let to = [20.0, 4.0];
    let drag = |c: &Contour| c.with_handle_smooth(1, Handle::Start, to).expect("drags");

    // a stored corner: alone, also when the handles are in line
    let m = drag(&c.with_node_type(1, Corner).unwrap());
    assert_eq!(
        (handles(&m, 1), m.node_type(1)),
        (([14.0, 0.0], to), Some(Corner))
    );
    // smooth: the other turns and keeps its length
    let m = drag(&c.with_node_type(1, Smooth).unwrap());
    assert!(near(handles(&m, 1).0, [20.0, -6.0]));
    assert_eq!(m.node_type(1), Some(Smooth));
    // symmetric: the other mirrors it
    let s = c.with_node_type(1, Symmetric).unwrap();
    let m = drag(&s);
    assert!(near(handles(&m, 1).0, [20.0, -4.0]));
    assert_eq!(m.node_type(1), Some(Symmetric));
    // and from the other side
    let m = s.with_handle_smooth(0, Handle::End, [13.0, 1.0]).unwrap();
    assert!(near(handles(&m, 1).1, [27.0, -1.0]));
    // one handle dragged alone makes the node a corner, even when it is still in line
    let m = s.with_handle(1, Handle::Start, [30.0, 0.0]).unwrap();
    assert_eq!(
        (handles(&m, 1).0, m.node_type(1)),
        ([15.5, 0.0], Some(Corner))
    );
    // onto the node: no direction is left
    let m = s.with_handle_smooth(1, Handle::Start, p).unwrap();
    assert_eq!(
        (handles(&m, 1).0, m.node_type(1)),
        ([15.5, 0.0], Some(Corner))
    );
    check(&m);
}

#[test]
fn a_handle_at_a_smooth_node_beside_a_line_stays_on_its_tangent() {
    let c =
        Contour::new([0.0, 0.0])
            .line([20.0, 0.0])
            .cubic([24.0, 0.0], [35.0, 10.0], [40.0, 0.0]);
    let s = c.with_node_type(1, Smooth).unwrap();
    // a stored corner is free
    let free = c.with_node_type(1, Corner).unwrap();
    let m = (free.with_handle_smooth(1, Handle::Start, [30.0, 5.0])).unwrap();
    assert_eq!(m.handles_at(1).1.unwrap().1, [30.0, 5.0]);
    let m = free.with_node(0, [20.0, -30.0]).unwrap();
    assert_eq!(m.handles_at(1).1.unwrap().1, [24.0, 0.0]);
    let m = s.with_handle_smooth(1, Handle::Start, [30.0, 5.0]).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [30.0, 0.0]));
    // behind the node it stops just in front of it
    let m = s.with_handle_smooth(1, Handle::Start, [3.0, 5.0]).unwrap();
    assert!(near(m.handles_at(1).1.unwrap().1, [20.001, 0.0]));
    assert_eq!(m.node_type(1), Some(Smooth));
    // when the line turns, the handle turns with it and keeps its length, also at a node that only reads as smooth
    for m in [
        c.with_node(0, [20.0, -30.0]).unwrap(),
        s.with_node(0, [20.0, -30.0]).unwrap(),
        s.with_nodes_moved(&BTreeSet::from([0]), [20.0, -30.0])
            .unwrap(),
    ] {
        assert!(near(m.handles_at(1).1.unwrap().1, [20.0, 4.0]));
        assert_eq!(m.node_type(1), Some(Smooth));
        check(&m);
    }
    // an arc whose radius changes turns its tangent
    let c = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 0.5)
        .cubic([24.0, 0.0], [35.0, 10.0], [40.0, 0.0])
        .with_node_type(1, Smooth)
        .unwrap();
    let m = c.with_arc_radius(0, 40.0).unwrap();
    let dir = m.tangent(0, 1.0).unwrap();
    let was = c.handles_at(1).1.unwrap().1;
    let l = dist(was, [20.0, 0.0]);
    assert!(near(
        m.handles_at(1).1.unwrap().1,
        [20.0 + l * dir[0], l * dir[1]]
    ));
    assert_eq!(m.node_type(1), Some(Smooth));
}

#[test]
fn a_segment_made_a_line_or_an_arc_makes_its_nodes_what_the_geometry_says() {
    // a corner on purpose where the handles are in line, then a symmetric node
    let c = Contour::new([0.0, 0.0])
        .cubic([5.0, 5.0], [14.0, 0.0], [20.0, 0.0])
        .cubic([26.0, 0.0], [34.0, 0.0], [40.0, 0.0])
        .cubic([46.0, 0.0], [55.0, 9.0], [60.0, 0.0])
        .with_types(vec![Corner, Corner, Symmetric, Corner])
        .unwrap();
    // the middle one becomes a line: both its nodes have one handle, which follows the line
    let m = c.with_kind(1, edit::SegKind::Line, 0.01).unwrap();
    assert_eq!(m.types(), [Corner, Smooth, Smooth, Corner]);
    // changed at node 2 only: the last segment's line leaves node 3 an end
    let (m, _, _) = c
        .with_seg_kinds(&BTreeSet::from([3]), SegType::Line, 0.01)
        .unwrap();
    assert_eq!(m.types(), [Corner, Corner, Smooth, Corner]);
    // to a cubic: a node that had a choice keeps it
    let back = c.with_kind(1, edit::SegKind::Cubic, 0.01).unwrap();
    assert_eq!(back, c);
}

/// What an edit may make of a type when its handles kept their directions but not their lengths.
fn may_become(was: NodeType, now: NodeType) -> bool {
    was == now || (was == Symmetric && now == Smooth)
}

#[test]
fn random_edits_and_maps_keep_every_type_with_its_node() {
    let mut r = Rng(0x5eed_0001);
    let mut seen = [0usize; 3];
    for _ in 0..400 {
        let c = rand_contour(&mut r);
        check(&c);
        for t in c.types() {
            seen[*t as usize] += 1;
        }
        let same = |m: &Contour, remap: &Remap, exact: bool, what: &str| {
            check(m);
            for n in 0..c.node_count() {
                let (was, to) = (c.node_type(n).unwrap(), remap.node(n).unwrap());
                let now = m.node_type(to).unwrap();
                assert!(
                    was == now || (!exact && may_become(was, now)),
                    "{what}: node {n} {was:?} -> {now:?}\n{c:?}"
                );
            }
        };
        let (rev, map) = c.reversed();
        same(&rev, &map, true, "reversed");
        assert_eq!(rev.reversed().0.types(), {
            // twice round starts a closed contour where it started
            c.types()
        });

        let (i, t) = (r.below(c.segs.len()), r.within(0.1, 0.9));
        let (s, map) = c.split(i, t).unwrap();
        same(&s, &map, false, "split");
        if matches!(c.segs[i], Seg::Cubic { .. }) {
            assert_ne!(s.node_type(i + 1), Some(Symmetric));
        }

        let a = r.within(0.0, 7.0);
        let k = r.within(0.2, 4.0);
        let (sin, cos) = (k * a.sin(), k * a.cos());
        let flip = if r.unit() < 0.5 { -1.0 } else { 1.0 };
        let turn = Affine {
            a: cos,
            b: sin,
            c: -sin * flip,
            d: cos * flip,
            e: r.within(-50.0, 50.0),
            f: 3.0,
        };
        let (m, map) = c.transformed(&turn, 1e-3).unwrap();
        same(&m.contour, &map, true, "similarity");

        let stretch = Affine {
            a: r.within(0.3, 3.0),
            b: 0.0,
            c: r.within(-0.5, 0.5),
            d: r.within(0.3, 3.0),
            e: 0.0,
            f: 0.0,
        };
        let (m, map) = c.transformed(&stretch, 1e-3).unwrap();
        check(&m.contour);
        for n in 0..c.node_count() {
            let now = m.contour.node_type(map.node(n).unwrap()).unwrap();
            // an affine map keeps a line a line and halves halves; where an arc became a curve the geometry decides
            let (i, o) = c.segs_of_node(n);
            let arc = [i, o].into_iter().flatten();
            if !arc
                .into_iter()
                .any(|s| matches!(c.segs[s], Seg::Arc { .. }))
            {
                assert_eq!(c.node_type(n), Some(now), "stretch: node {n} of {c:?}");
            }
        }

        let n = r.below(c.node_count());
        if let Ok(m) = c.with_node(n, [r.within(60.0, 140.0), r.within(40.0, 120.0)]) {
            let map = Remap {
                nodes: (0..c.node_count()).collect(),
            };
            same(&m, &map, true, "node moved");
        }
        let gone = BTreeSet::from([n]);
        let kept: Vec<usize> = (0..c.node_count()).filter(|k| *k != n).collect();
        for m in [c.without_nodes(&gone), c.without_nodes_refit(&gone)] {
            let Ok(m) = m else { continue };
            check(&m);
            for (new, &old) in kept.iter().enumerate() {
                // the nodes beside the gap have a new segment; the others are as they were
                let (i, o) = c.segs_of_node(n);
                let beside = [i, o].into_iter().flatten().any(|s| {
                    let (a, b) = c.segs_of_node(old);
                    a == Some(s) || b == Some(s)
                });
                if !beside {
                    assert_eq!(m.node_type(new), c.node_type(old));
                }
            }
        }
        // the segment beside a node becomes another kind
        for kind in [SegType::Line, SegType::Arc, SegType::Cubic] {
            if let Ok((m, map, _)) = c.with_seg_kinds(&gone, kind, 0.01) {
                check(&m);
                let touched = c.segs_at(&gone);
                for old in 0..c.node_count() {
                    let (a, b) = c.segs_of_node(old);
                    if ![a, b].into_iter().flatten().any(|s| touched.contains(&s)) {
                        assert_eq!(m.node_type(map.node(old).unwrap()), c.node_type(old));
                    }
                }
            }
        }
    }
    assert!(seen.iter().all(|n| *n > 100), "every type occurs: {seen:?}");
}

/// Types are no geometry: with them, every edit but a drag puts the points where it puts them without.
#[test]
fn random_edits_move_the_same_points_with_types_and_without() {
    let mut r = Rng(0x5eed_0002);
    for _ in 0..300 {
        let c = rand_contour(&mut r);
        let u = untyped(&c);
        assert_eq!(untyped(&c.reversed().0), u.reversed().0);
        let (i, t) = (r.below(c.segs.len()), r.within(0.1, 0.9));
        assert_eq!(untyped(&c.split(i, t).unwrap().0), u.split(i, t).unwrap().0);
        let n = BTreeSet::from([r.below(c.node_count())]);
        assert_eq!(
            c.without_nodes(&n).map(|m| untyped(&m)),
            u.without_nodes(&n)
        );
        for closed in [true, false] {
            let m = c.with_closed(closed);
            assert_eq!(
                m.as_ref().map(untyped),
                u.with_closed(closed).as_ref().map(untyped)
            );
            if let Ok(m) = m {
                check(&m);
            }
        }
        for kind in [SegType::Line, SegType::Arc, SegType::Cubic] {
            assert_eq!(
                c.with_seg_kinds(&n, kind, 0.01).map(|m| untyped(&m.0)),
                u.with_seg_kinds(&n, kind, 0.01).map(|m| m.0)
            );
        }
        assert!(u.reversed().0.types().is_empty());
    }
}

#[test]
fn a_builder_keeps_the_types_of_the_pieces_it_joins() {
    let a = two([14.0, 0.0], [26.0, 0.0])
        .with_node_type(1, Symmetric)
        .unwrap();
    let b = Contour::new([50.0, 0.0])
        .cubic([55.0, 5.0], [64.0, 0.0], [70.0, 0.0])
        .cubic([73.0, 0.0], [80.0, 9.0], [90.0, 0.0])
        .with_node_type(1, Corner)
        .unwrap();
    let mut j = Builder::default();
    j.extend(&a);
    j.extend(&b); // a line across the gap
    let (c, _) = j.finish(false).unwrap();
    assert_eq!(c.types()[1], Symmetric);
    assert_eq!(c.types()[4], Corner, "in line, and a corner on purpose");
    check(&c);
    let mut j = Builder::default();
    j.extend(&untyped(&a));
    assert!(j.finish(false).unwrap().0.types().is_empty());
}

#[test]
fn an_extended_path_keeps_its_types() {
    let c = two([14.0, 0.0], [26.0, 0.0])
        .with_node_type(1, Symmetric)
        .unwrap();
    let e = c.extended(true, [50.0, -20.0]);
    assert_eq!((e.segs.len(), e.types()[1]), (3, Symmetric));
    check(&e);
    let s = c.extended(false, [-5.0, -10.0]);
    assert_eq!((s.start, s.types()[2]), ([-5.0, -10.0], Symmetric));
    check(&s);
    let again = s.extended(false, [-10.0, -20.0]);
    assert_eq!((again.start, again.segs.len()), ([-10.0, -20.0], 3));
    check(&again);
}
