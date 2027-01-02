//! Corners cut off exactly ([`Contour::with_corners`]).
use crate::curve::{arc_geom, Contour, CornerCut, Cornered, Pt, Seg};
use std::f64::consts::PI;

fn round(c: &Contour, r: f64) -> Cornered {
    c.with_corners(CornerCut::Round, r, |_| true)
        .expect("corners")
}

/// The arcs of the corners: the segment, its radius and its centre.
fn arcs(c: &Cornered) -> Vec<(usize, f64, Pt)> {
    let arc = |&i: &usize| match c.contour.segs[i] {
        Seg::Arc { to, bulge } => {
            let g = arc_geom(c.contour.seg_from(i), to, bulge);
            Some((i, g.radius, g.center))
        }
        _ => None,
    };
    c.joins.iter().filter_map(arc).collect()
}

/// How much the direction changes at node `n`, as the sine and the sign of the cosine.
fn kink(c: &Contour, n: usize) -> f64 {
    let (Some(i), Some(o)) = c.segs_of_node(n) else {
        return 0.0;
    };
    let (a, b) = (
        c.tangent(i, 1.0).expect("in"),
        c.tangent(o, 0.0).expect("out"),
    );
    assert!(a[0] * b[0] + a[1] * b[1] > 0.0, "turns back at {n}");
    (a[0] * b[1] - a[1] * b[0]).abs()
}

/// Every new node is tangent, and what is left lies on what was there.
fn check(was: &Contour, c: &Cornered) {
    for (k, o) in c.from.iter().enumerate() {
        if o.n == 2 {
            let off = kink(&c.contour, k);
            // the widest place between two sides that hardly part is known less well
            let most = if c.limited == 0 { 1e-9 } else { 1e-6 };
            assert!(off < most, "node {k} {off}: {c:?}");
        }
    }
    let of: Vec<usize> = arcs(c).iter().map(|a| a.0).collect();
    for i in (0..c.contour.segs.len()).filter(|i| !of.contains(i)) {
        for k in 0..=8 {
            let p = c.contour.eval(i, f64::from(k) / 8.0).expect("a point");
            let off = was.nearest(p).expect("near").dist;
            assert!(off < 1e-9, "{off} at {p:?}");
        }
    }
}

fn rect() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 30.0])
        .line([0.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .expect("a rectangle")
}

#[test]
fn a_rectangle_becomes_four_lines_and_four_arcs() {
    for (c, name) in [(rect(), "ccw"), (rect().reversed().0, "cw")] {
        let r = round(&c, 5.0);
        check(&c, &r);
        assert_eq!((r.done, r.limited), (4, 0), "{name}");
        assert_eq!(r.contour.segs.len(), 8);
        let a = arcs(&r);
        assert_eq!(a.len(), 4);
        assert!(a.iter().all(|a| (a.1 - 5.0).abs() < 1e-12), "{a:?}");
        // it starts where the arc of the first corner does, as the points of a polyline always did
        assert_eq!((r.from[0].node, r.from[0].k), (0, 0));
        let area = 1200.0 - (4.0 - PI) * 25.0;
        assert!((r.contour.signed_area().abs() - area).abs() < 1e-9);
    }
}

#[test]
fn neighbours_share_an_edge_half_and_half() {
    let r = round(&rect(), 20.0);
    check(&rect(), &r);
    assert_eq!((r.done, r.limited), (4, 4));
    let a = arcs(&r);
    assert!(a.iter().all(|a| (a.1 - 15.0).abs() < 1e-12), "{a:?}");
    // four arcs and the two lines between them
    assert_eq!(r.contour.segs.len(), 6);
    // one corner alone has the whole edge, up to the node that stays
    let one = rect()
        .with_corners(CornerCut::Round, 90.0, |n| n == 1)
        .expect("one");
    assert_eq!((one.done, one.limited), (1, 1));
    assert_eq!(one.contour.segs.len(), 4);
    assert_eq!(one.from.iter().filter(|o| o.n == 0).count(), 3);
    assert_eq!(one.contour.numbers().at(2), 3);
    let bevel = rect()
        .with_corners(CornerCut::Bevel, 15.0, |_| true)
        .expect("bevels");
    assert_eq!((bevel.done, bevel.limited), (4, 0));
    assert_eq!(bevel.contour.segs.len(), 6);
    assert!(bevel.contour.only_lines());
}

#[test]
fn a_node_that_is_no_corner_is_passed() {
    // the edge has a node in its middle, near the corner
    let c = Contour::new([0.0, 0.0])
        .line([38.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 30.0])
        .line([0.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .expect("closed");
    let r = round(&c, 5.0);
    check(&c, &r);
    assert_eq!((r.done, r.limited), (4, 0));
    assert_eq!(r.contour.segs.len(), 8);
    // and half of an edge can end at a node
    let half = Contour::new([0.0, 0.0])
        .line([20.0, 0.0])
        .line([40.0, 0.0])
        .line([20.0, 30.0])
        .line([0.0, 0.0])
        .close()
        .expect("closed");
    let r = round(&half, 50.0);
    check(&half, &r);
    assert_eq!(r.limited, 3);
}

/// A tear: two cubics, or a cubic alone, or arcs, that meet in one corner.
#[test]
fn an_outline_with_one_corner_is_rounded_there() {
    let tear = Contour::new([0.0, 0.0])
        .cubic([30.0, -20.0], [30.0, 20.0], [0.0, 0.0])
        .close()
        .expect("a tear");
    for r in [0.5, 2.0, 4.0] {
        let t = round(&tear, r);
        check(&tear, &t);
        assert_eq!((t.done, t.limited), (1, 0), "{r}");
        assert_eq!(t.contour.segs.len(), 2);
        assert!((arcs(&t)[0].1 - r).abs() < 1e-10);
    }
    let most = round(&tear, 500.0);
    check(&tear, &most);
    assert_eq!((most.done, most.limited), (1, 1));
}

#[test]
fn between_curves_the_arc_is_tangent_to_both() {
    let d = Contour::new([-10.0, 0.0])
        .line([10.0, 0.0])
        .arc([-10.0, 0.0], 1.0)
        .close()
        .expect("half a disc");
    let r = round(&d, 2.0);
    check(&d, &r);
    assert_eq!((r.done, r.limited), (2, 0));
    // the centre is 2 above the line and 8 from the middle of the arc
    for (_, radius, c) in arcs(&r) {
        assert!((radius - 2.0).abs() < 1e-12);
        assert!((c[1] - 2.0).abs() < 1e-12 && (c[0].hypot(c[1]) - 8.0).abs() < 1e-12);
    }
    // the largest that fits twice touches the middle of both
    let r = round(&d, 8.0);
    check(&d, &r);
    assert_eq!((r.done, r.limited), (2, 2));
    assert!(arcs(&r).iter().all(|a| (a.1 - 5.0).abs() < 1e-9));

    let lens = Contour::new([0.0, 0.0])
        .arc([20.0, 0.0], 0.5)
        .arc([0.0, 0.0], 0.5)
        .close()
        .expect("a lens");
    for size in [0.3, 1.0, 3.0] {
        let r = round(&lens, size);
        check(&lens, &r);
        assert_eq!((r.done, r.limited), (2, 0), "{size}");
    }
}

/// Random outlines of lines, arcs and cubics: every arc tangent, of the radius that was asked or smaller when it did not fit, the
/// same one from the other direction, and again the same from the same outline.
#[test]
fn random_outlines_are_rounded_exactly() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let (mut whole, mut small) = (0, 0);
    for round_no in 0..5_000 {
        let n = 3 + (next() * 6.0) as usize;
        let scale = [1.0, 20.0, 400.0][(next() * 3.0) as usize];
        let at: Vec<Pt> = (0..n)
            .map(|k| {
                let (a, r) = (2.0 * PI * k as f64 / n as f64, scale * (0.4 + next()));
                [3.0 * scale + r * a.cos(), r * a.sin()]
            })
            .collect();
        let mut c = Contour::new(at[0]);
        for k in 0..n {
            let (a, b) = (at[k], at[(k + 1) % n]);
            let mut off = |p: Pt| [0, 1].map(|i| p[i] + 0.3 * scale * (next() - 0.5));
            let (p, q) = (off(a), off(b));
            c = match (next() * 3.0) as usize {
                0 => c.line(b),
                1 => c.arc(b, 0.9 * (next() - 0.5) + 0.01),
                _ => c.cubic(
                    [(2.0 * p[0] + b[0]) / 3.0, (2.0 * p[1] + b[1]) / 3.0],
                    [(a[0] + 2.0 * q[0]) / 3.0, (a[1] + 2.0 * q[1]) / 3.0],
                    b,
                ),
            };
        }
        if round_no % 3 > 0 {
            c = c.close().expect("closes");
        }
        let size = scale * next() * 0.4;
        let Some(r) = c.with_corners(CornerCut::Round, size, |_| true) else {
            continue;
        };
        let ok = std::panic::catch_unwind(|| check(&c, &r));
        assert!(ok.is_ok(), "{round_no} {size} {c:?}\n{r:?}");
        let a = arcs(&r);
        assert_eq!(a.len(), r.done, "{r:?}");
        let full = a
            .iter()
            .filter(|a| (a.1 - size).abs() < 1e-9 * scale)
            .count();
        assert!(full >= r.done - r.limited, "{full} {r:?}");
        assert!(a.iter().all(|a| a.1 < size + 1e-6 * scale));
        (whole, small) = (whole + r.done - r.limited, small + r.limited);
        // sides that cross each other have more than one place for a circle
        if !(c.self_crossings(Default::default(), &|| false)).is_ok_and(|x| x.is_empty()) {
            continue;
        }
        let back = (c.reversed().0).with_corners(CornerCut::Round, size, |_| true);
        let back = back.expect("the same corners");
        assert_eq!(
            (back.done, back.limited),
            (r.done, r.limited),
            "{round_no} {c:?} {size}"
        );
        let (x, y) = (r.contour.signed_area(), back.contour.signed_area());
        // where nothing but the sides themselves limits a circle, the widest place is found as near as it can be searched for
        let near = if r.limited == 0 { 1e-9 } else { 1e-4 };
        assert!(
            (x + y).abs() < near * scale * scale,
            "{x} {y} {size} {c:?}\n{:?}\n{:?}",
            arcs(&r),
            arcs(&back)
        );
    }
    assert!(whole > 4000 && small > 500, "{whole} {small}");
}
