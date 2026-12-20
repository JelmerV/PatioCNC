//! The snap points of a contour (CV2d increment 3): read from its segments, never from its flattening.
use super::super::*;
use std::f64::consts::PI;

fn near(a: Pt, b: Pt, tol: f64) -> bool {
    dist(a, b) <= tol
}

fn of(c: &Contour, kind: SnapKind) -> Vec<Pt> {
    c.snap_points()
        .into_iter()
        .filter(|s| s.kind == kind)
        .map(|s| s.p)
        .collect()
}

/// A slot: a line, a half circle of radius 10 about (40, 10), a line back and a half circle about (0, 10).
fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes")
}

#[test]
fn a_slot_offers_its_nodes_arc_centres_midpoints_and_quadrants() {
    let c = slot();
    assert_eq!(
        of(&c, SnapKind::Node),
        vec![[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]
    );
    // two arc centres and the centre of the bounds
    let centres = of(&c, SnapKind::Centre);
    assert_eq!(centres.len(), 3, "{centres:?}");
    assert!(near(centres[0], [40.0, 10.0], 1e-9) && near(centres[1], [0.0, 10.0], 1e-9));
    assert!(near(centres[2], [20.0, 10.0], 1e-9));
    // each segment's middle: the arcs' at their outermost point
    let mids = of(&c, SnapKind::Midpoint);
    for (m, want) in mids
        .iter()
        .zip([[20.0, 0.0], [50.0, 10.0], [20.0, 20.0], [-10.0, 10.0]])
    {
        assert!(near(*m, want, 1e-9), "{m:?} {want:?}");
    }
    // a half circle from the bottom to the top passes one quadrant point inside it (its ends are nodes)
    let quads = of(&c, SnapKind::Quadrant);
    assert_eq!(quads.len(), 2, "{quads:?}");
    assert!(near(quads[0], [50.0, 10.0], 1e-9) && near(quads[1], [-10.0, 10.0], 1e-9));
}

/// A circle of four arcs has one centre; a clockwise arc finds its quadrants the other way round; an arc that turns less
/// than a quarter between quadrants has none.
#[test]
fn circles_clockwise_arcs_and_short_arcs() {
    let b = (PI / 8.0).tan();
    let circle = Contour::new([10.0, 0.0])
        .arc([0.0, 10.0], b)
        .arc([-10.0, 0.0], b)
        .arc([0.0, -10.0], b)
        .arc([10.0, 0.0], b)
        .close()
        .expect("closes");
    assert_eq!(of(&circle, SnapKind::Centre).len(), 1);
    assert!(near(of(&circle, SnapKind::Centre)[0], [0.0, 0.0], 1e-9));
    assert!(
        of(&circle, SnapKind::Quadrant).is_empty(),
        "they are its nodes"
    );
    // clockwise three quarters from (10, 0) round by -y: through (0, -10) and (-10, 0) to (0, 10)
    let cw = Contour::new([10.0, 0.0]).arc([0.0, 10.0], -(3.0 * PI / 8.0).tan());
    let q = of(&cw, SnapKind::Quadrant);
    assert_eq!(q.len(), 2, "{q:?}");
    assert!(near(q[0], [0.0, -10.0], 1e-9) && near(q[1], [-10.0, 0.0], 1e-9));
    assert!(of(&cw, SnapKind::Centre)
        .iter()
        .all(|p| near(*p, [0.0, 0.0], 1e-9)));
    // 30° to 60°: no quadrant
    let short_from = [10.0 * (PI / 6.0).cos(), 10.0 * (PI / 6.0).sin()];
    let short = Contour::new(short_from).arc(
        [10.0 * (PI / 3.0).cos(), 10.0 * (PI / 3.0).sin()],
        (PI / 24.0).tan(),
    );
    assert!(of(&short, SnapKind::Quadrant).is_empty());
    // an open contour has no centre of its bounds
    let open = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([10.0, 10.0]);
    assert!(of(&open, SnapKind::Centre).is_empty());
    assert_eq!(of(&open, SnapKind::Node).len(), 3);
}

/// A cubic's midpoint is on the cubic, with half its length behind it, which is not its middle parameter when its handles
/// are uneven.
#[test]
fn a_cubics_midpoint_is_at_half_its_length() {
    let c = Contour::new([0.0, 0.0]).cubic([2.0, 30.0], [60.0, 40.0], [100.0, 0.0]);
    let m = of(&c, SnapKind::Midpoint)[0];
    // on the curve
    assert!(c.nearest(m).expect("a segment").dist < 1e-9);
    // half the length on either side, measured on a fine flattening
    let n = 20_000;
    let pts: Vec<Pt> = (0..=n)
        .map(|k| c.eval(0, k as f64 / n as f64).unwrap())
        .collect();
    let total: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    let t = c.nearest(m).unwrap().t;
    let upto = (t * n as f64) as usize;
    let before: f64 = pts[..=upto]
        .windows(2)
        .map(|w| dist(w[0], w[1]))
        .sum::<f64>()
        + dist(pts[upto], m);
    assert!((before - total / 2.0).abs() < 1e-3, "{before} of {total}");
    assert!(
        !near(m, c.eval(0, 0.5).unwrap(), 0.5),
        "not the middle parameter"
    );
}

/// None of the snap points is a vertex of the flattening that is not a node, a midpoint or a quadrant of the contour.
#[test]
fn no_snap_point_comes_from_the_flattening() {
    let c = slot();
    let snaps = c.snap_points();
    let lowered = c
        .lower(0.005, LowerLimits::default(), &|| false)
        .expect("lowers");
    let inner: Vec<Pt> = lowered
        .pts
        .iter()
        .copied()
        .filter(|p| !c.snap_points().iter().any(|s| near(s.p, *p, 1e-3)))
        .collect();
    assert!(inner.len() > 20, "the flattening has many vertices between");
    assert_eq!(snaps.len(), 4 + 4 + 3 + 2);
}

/// The points near a place are those of all the snap points within reach, in the same order.
#[test]
fn the_points_near_a_place_are_the_snap_points_within_reach() {
    let c = Contour::new([0.0, 0.0])
        .cubic([2.0, 30.0], [60.0, 40.0], [100.0, 0.0])
        .arc([100.0, -40.0], -1.0)
        .line([0.0, 0.0])
        .close()
        .expect("closes");
    let all = c.snap_points();
    for (p, r) in [
        ([50.0, 25.0], 5.0),
        ([120.0, -20.0], 1.0),
        ([500.0, 0.0], 3.0),
        ([100.0, 0.0], 0.5),
    ] {
        let want: Vec<SnapPoint> = all.iter().copied().filter(|s| dist(s.p, p) <= r).collect();
        assert_eq!(c.snap_points_near(p, r), want, "{p:?}");
    }
    assert!(c.snap_points_near([500.0, 0.0], 3.0).is_empty());
}

/// A bulged polyline: `n` arcs, each on a circle of its own.
fn wavy(n: usize) -> Contour {
    let mut c = Contour::new([0.0, 0.0]);
    for k in 0..n {
        let b = if k % 2 == 0 { 0.5 } else { -0.5 };
        c = c.arc([(k + 1) as f64, 0.0], b);
    }
    c
}

/// Review of #257: a contour of many arcs on their own circles (a bulged DXF polyline, a fitted outline) is asked for its
/// points near the pointer every frame; centres out of reach are dropped before the duplicate check, so the query stays
/// linear in the arcs. Nothing is near a pointer far away, and only the centres in reach come back.
#[test]
fn many_arcs_on_their_own_circles_stay_cheap_and_keep_only_centres_in_reach() {
    let c = wavy(50_000);
    let t = std::time::Instant::now();
    assert!(c.snap_points_near([0.0, 1000.0], 1.0).is_empty());
    let took = t.elapsed();
    // linear: a few milliseconds; the square of 50 000 centres (before the review of #257) took seconds
    assert!(took.as_secs_f64() < 0.25, "{took:?}");
    let centres = of_near(&c, [10.5, 0.0], 1.0);
    assert!(
        !centres.is_empty() && centres.iter().all(|q| (q[0] - 10.5).hypot(q[1]) <= 1.0),
        "{centres:?}"
    );
}

/// Every centre in reach (extreme zoom-out over a dense contour of arcs): each is kept once, in linear time (review of
/// #257, cycle 2: the duplicate check over the centres kept so far took 0.6 s a query).
#[test]
fn many_centres_in_reach_are_kept_once_in_linear_time() {
    let mut c = wavy(50_000);
    // and the same circles again, backwards: every centre is a duplicate once
    let back = c.reversed().0;
    for s in back.segs {
        c.segs.push(s);
    }
    let t = std::time::Instant::now();
    let centres = of_near(&c, [25_000.0, 0.0], 1e9);
    let took = t.elapsed();
    assert!(took.as_secs_f64() < 0.5, "{took:?}");
    assert_eq!(centres.len(), 50_000, "one per circle");
    let mut keys: Vec<(i64, i64)> = centres
        .iter()
        .map(|q| ((q[0] * 1e3).round() as i64, (q[1] * 1e3).round() as i64))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 50_000, "no two the same");
}

/// A drawn circle (two half arcs) offers its centre once and its four quadrant points: the ends of its halves and their
/// middles.
#[test]
fn a_drawn_circle_offers_its_centre_and_four_quadrant_points() {
    let c = Contour::circle_of([10.0, 20.0], 5.0).unwrap();
    assert_eq!(of(&c, SnapKind::Centre), vec![[10.0, 20.0]]);
    let mut round: Vec<Pt> = c
        .snap_points()
        .into_iter()
        .filter(|s| s.kind != SnapKind::Centre)
        .map(|s| s.p)
        .collect();
    round.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    round.dedup_by(|a, b| near(*a, *b, 1e-9));
    let want = [[5.0, 20.0], [10.0, 15.0], [10.0, 25.0], [15.0, 20.0]];
    assert_eq!(round.len(), 4, "{round:?}");
    assert!(
        round.iter().zip(want).all(|(a, b)| near(*a, b, 1e-9)),
        "{round:?}"
    );
}

fn of_near(c: &Contour, p: Pt, r: f64) -> Vec<Pt> {
    c.snap_points_near(p, r)
        .into_iter()
        .filter(|s| s.kind == SnapKind::Centre)
        .map(|s| s.p)
        .collect()
}
