//! CV1a oracles: analytic values (circle radius, sweep, area, extrema) and dense independent
//! sampling, never the module's own subdivision compared with itself.
use super::*;
mod corners;
mod edit;
mod gestures;
mod node_types;
mod nodes;
mod numbers;
mod parts;
mod snap;

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

/// `c` with new numbers for its nodes: to compare the geometry of an edited one with a contour made at once.
fn plain(mut c: Contour) -> Contour {
    c.renumber(Numbers::default());
    c
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}
fn pclose(a: Pt, b: Pt, tol: f64) -> bool {
    dist(a, b) <= tol
}

fn quarter() -> Contour {
    // r = 10 about the origin, (10, 0) -> (0, 10), counter-clockwise.
    Contour::new([10.0, 0.0]).arc([0.0, 10.0], (FRAC_PI_2 / 4.0).tan())
}

fn s_curve() -> Contour {
    Contour::new([0.0, 0.0]).cubic([30.0, 40.0], [-10.0, 40.0], [20.0, 0.0])
}

/// Dense independent samples of one segment.
fn samples(c: &Contour, i: usize, n: usize) -> Vec<Pt> {
    (0..=n)
        .map(|k| c.eval(i, k as f64 / n as f64).unwrap())
        .collect()
}

#[test]
fn arc_geometry_matches_the_circle() {
    let c = quarter();
    c.validate().unwrap();
    let g = arc_geom(c.start, [0.0, 10.0], (FRAC_PI_2 / 4.0).tan());
    assert!(pclose(g.center, [0.0, 0.0], 1e-12));
    assert!(close(g.radius, 10.0, 1e-12));
    assert!(close(g.sweep, FRAC_PI_2, 1e-12));
    let m = c.eval(0, 0.5).unwrap();
    assert!(pclose(
        m,
        [10.0 * FRAC_PI_4.cos(), 10.0 * FRAC_PI_4.sin()],
        1e-12
    ));
    // Tangent at the start is +Y for a counter-clockwise arc starting on +X.
    assert!(pclose(c.tangent(0, 0.0).unwrap(), [0.0, 1.0], 1e-12));
}

#[test]
fn clockwise_and_large_arcs() {
    // 270° counter-clockwise from (10,0) to (0,-10), and the clockwise quarter between the same ends.
    let big = Contour::new([10.0, 0.0]).arc([0.0, -10.0], (3.0 * FRAC_PI_2 / 4.0).tan());
    let small = Contour::new([10.0, 0.0]).arc([0.0, -10.0], -(FRAC_PI_2 / 4.0).tan());
    for c in [&big, &small] {
        c.validate().unwrap();
        for p in samples(c, 0, 64) {
            assert!(close(len(p), 10.0, 1e-9), "{p:?}");
        }
    }
    assert!(close(big.length(1e-9).unwrap(), 10.0 * 1.5 * PI, 1e-9));
    assert!(close(small.length(1e-9).unwrap(), 10.0 * FRAC_PI_2, 1e-9));
    // The big arc passes through (-10, 0) and (0, 10); the small one through (7.07, -7.07).
    assert_eq!(big.bounds(), [-10.0, -10.0, 10.0, 10.0]);
    let b = small.bounds();
    assert!(close(b[0], 0.0, 1e-12) && close(b[1], -10.0, 1e-12));
    assert!(close(b[2], 10.0, 1e-12) && close(b[3], 0.0, 1e-12));
}

#[test]
fn a_circle_of_two_half_arcs_reads_back_as_its_circle() {
    let c = Contour::circle_of([3.0, -2.0], 7.5).unwrap();
    assert_eq!(
        c,
        Contour::new([10.5, -2.0])
            .arc([-4.5, -2.0], 1.0)
            .arc([10.5, -2.0], 1.0)
            .close()
            .unwrap()
    );
    assert_eq!(c.circle(), Some(([3.0, -2.0], 7.5)));
    assert!(close(c.signed_area(), PI * 7.5 * 7.5, 1e-9));
    assert_eq!(c.bounds(), [-4.5, -9.5, 10.5, 5.5]);
    for r in [0.0, -1.0, 1e-7, f64::NAN, 1e9] {
        assert!(Contour::circle_of([0.0, 0.0], r).is_err(), "{r}");
    }
}

#[test]
fn full_circle_area_and_square() {
    let circle = Contour::new([5.0, 0.0])
        .arc([-5.0, 0.0], 1.0)
        .arc([5.0, 0.0], 1.0)
        .close()
        .unwrap();
    circle.validate().unwrap();
    assert!(close(circle.signed_area(), PI * 25.0, 1e-9));
    assert!(close(circle.length(1e-9).unwrap(), TAU * 5.0, 1e-9));
    let (rev, _) = circle.reversed();
    assert!(close(rev.signed_area(), -PI * 25.0, 1e-9));
    let sq = Contour::new([0.0, 0.0])
        .line([2.0, 0.0])
        .line([2.0, 3.0])
        .line([0.0, 3.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    assert!(close(sq.signed_area(), 6.0, 1e-12));
}

#[test]
fn cubic_area_matches_dense_shoelace() {
    let c = Contour::new([0.0, 0.0])
        .cubic([30.0, 40.0], [-10.0, 40.0], [20.0, 0.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    let pts = samples(&c, 0, 200_000);
    let mut a = 0.0;
    for w in pts.windows(2) {
        a += cross(w[0], w[1]) / 2.0;
    }
    a += cross(*pts.last().unwrap(), pts[0]) / 2.0;
    assert!(
        close(c.signed_area(), a, 1e-6),
        "{} vs {a}",
        c.signed_area()
    );
}

#[test]
fn cubic_bounds_cover_dense_samples_tightly() {
    let c = s_curve();
    let b = c.bounds();
    let pts = samples(&c, 0, 100_000);
    let mut s = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in &pts {
        assert!(p[0] >= b[0] - 1e-12 && p[0] <= b[2] + 1e-12);
        assert!(p[1] >= b[1] - 1e-12 && p[1] <= b[3] + 1e-12);
        s = [
            s[0].min(p[0]),
            s[1].min(p[1]),
            s[2].max(p[0]),
            s[3].max(p[1]),
        ];
    }
    for k in 0..4 {
        assert!(close(b[k], s[k], 1e-6), "{b:?} vs {s:?}");
    }
    // The control polygon reaches y = 40; the curve's top is 30 (3/4 of it).
    assert!(close(b[3], 30.0, 1e-9));
}

#[test]
fn cubic_length_within_tolerance() {
    let c = s_curve();
    let pts = samples(&c, 0, 1_000_000);
    let reference: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    for tol in [1e-2, 1e-4, 1e-6] {
        let l = c.length(tol).unwrap();
        assert!(
            close(l, reference, tol + 1e-6),
            "tol {tol}: {l} vs {reference}"
        );
    }
    assert_eq!(c.length(0.0), Err(CurveError::BadTolerance));
    assert_eq!(c.length(f64::NAN), Err(CurveError::BadTolerance));
}

#[test]
fn split_keeps_the_geometry() {
    let mixed = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .arc([10.0, 10.0], 0.7)
        .cubic([5.0, 20.0], [0.0, 0.0], [-3.0, 8.0]);
    mixed.validate().unwrap();
    for i in 0..3 {
        for t in [0.1, 0.37, 0.5, 0.9] {
            let (s, remap) = mixed.split(i, t).unwrap();
            s.validate().unwrap();
            assert_eq!(s.segs.len(), 4);
            assert!(pclose(
                s.node(i + 1).unwrap(),
                mixed.eval(i, t).unwrap(),
                1e-9
            ));
            // Each half matches the original over its parameter range.
            for k in 0..=20 {
                let u = k as f64 / 20.0;
                assert!(pclose(
                    s.eval(i, u).unwrap(),
                    mixed.eval(i, t * u).unwrap(),
                    1e-9
                ));
                assert!(pclose(
                    s.eval(i + 1, u).unwrap(),
                    mixed.eval(i, t + (1.0 - t) * u).unwrap(),
                    1e-9
                ));
            }
            assert_eq!(remap.node(0), Some(0));
            assert_eq!(remap.node(i), Some(i));
            assert_eq!(remap.node(i + 1), Some(i + 2));
            assert!(close(
                s.length(1e-7).unwrap(),
                mixed.length(1e-7).unwrap(),
                1e-6
            ));
        }
    }
    assert_eq!(mixed.split(3, 0.5), Err(CurveError::NoSuchSeg));
    assert_eq!(mixed.split(0, 0.0), Err(CurveError::BadParam));
    assert_eq!(mixed.split(0, 1.0), Err(CurveError::BadParam));
}

#[test]
fn reverse_is_the_same_curve_backwards() {
    let open = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .arc([10.0, 10.0], -0.4)
        .cubic([5.0, 20.0], [0.0, 0.0], [-3.0, 8.0]);
    let (r, remap) = open.reversed();
    r.validate().unwrap();
    let n = open.segs.len();
    for i in 0..n {
        for k in 0..=10 {
            let t = k as f64 / 10.0;
            assert!(pclose(
                r.eval(n - 1 - i, 1.0 - t).unwrap(),
                open.eval(i, t).unwrap(),
                1e-9
            ));
        }
    }
    assert_eq!(remap.nodes, vec![3, 2, 1, 0]);
    assert_eq!(r.reversed().0, open);

    let closed = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .cubic([12.0, 5.0], [5.0, 12.0], [0.0, 10.0])
        .line([0.0, 0.0])
        .close()
        .unwrap();
    let (rc, remap) = closed.reversed();
    rc.validate().unwrap();
    assert_eq!(rc.start, closed.start);
    assert_eq!(remap.nodes, vec![0, 2, 1]);
    for old in 0..3 {
        assert_eq!(rc.node(remap.node(old).unwrap()), closed.node(old));
    }
    assert!(close(rc.signed_area(), -closed.signed_area(), 1e-9));
}

#[test]
fn similarity_keeps_arcs_and_reflection_flips_them() {
    let c = Contour::new([5.0, 0.0])
        .arc([-5.0, 0.0], 1.0)
        .arc([5.0, 0.0], 1.0)
        .close()
        .unwrap();
    let (rot, s) = (0.3f64, 2.0);
    let m = Affine {
        a: s * rot.cos(),
        b: s * rot.sin(),
        c: -s * rot.sin(),
        d: s * rot.cos(),
        e: 7.0,
        f: -3.0,
    };
    let (t, remap) = c.transformed(&m, 0.01).unwrap();
    assert_eq!(t.converted_arcs, 0);
    assert_eq!(remap.nodes, vec![0, 1]);
    t.contour.validate().unwrap();
    assert!(close(t.contour.signed_area(), PI * 100.0, 1e-8));
    for k in 0..=16 {
        let u = k as f64 / 16.0;
        assert!(pclose(
            t.contour.eval(0, u).unwrap(),
            m.apply(c.eval(0, u).unwrap()),
            1e-9
        ));
    }
    // Mirror in Y: still arcs, opposite winding, the image of every point.
    let mirror = Affine {
        a: -1.0,
        ..Affine::IDENTITY
    };
    let (t, _) = c.transformed(&mirror, 0.01).unwrap();
    assert_eq!(t.converted_arcs, 0);
    assert!(matches!(t.contour.segs[0], Seg::Arc { bulge, .. } if bulge == -1.0));
    assert!(close(t.contour.signed_area(), -PI * 25.0, 1e-9));
    for k in 0..=16 {
        let u = k as f64 / 16.0;
        assert!(pclose(
            t.contour.eval(1, u).unwrap(),
            mirror.apply(c.eval(1, u).unwrap()),
            1e-9
        ));
    }
}

#[test]
fn nonuniform_scale_converts_arcs_within_tolerance() {
    let c = Contour::new([10.0, 0.0])
        .line([20.0, 0.0])
        .arc([-20.0, 0.0], 1.0)
        .line([-10.0, 0.0])
        .arc([10.0, 0.0], -1.0)
        .close()
        .unwrap();
    let m = Affine {
        a: 3.0,
        d: 0.5,
        ..Affine::IDENTITY
    };
    for tol in [0.05, 0.005, 0.0005] {
        let (t, remap) = c.transformed(&m, tol).unwrap();
        t.contour.validate().unwrap();
        assert_eq!(t.converted_arcs, 2);
        assert!(t.max_err_mm <= tol);
        assert_eq!(remap.nodes.len(), 4);
        for old in 0..4 {
            let new = remap.node(old).unwrap();
            assert!(pclose(
                t.contour.node(new).unwrap(),
                m.apply(c.node(old).unwrap()),
                1e-9
            ));
        }
        // Distance from each converted piece to the exact image (the ellipse), densely sampled.
        let exact: Vec<Pt> = (0..=40_000)
            .map(|k| m.apply(c.eval(1, k as f64 / 40_000.0).unwrap()))
            .chain((0..=40_000).map(|k| m.apply(c.eval(3, k as f64 / 40_000.0).unwrap())))
            .collect();
        let mut worst = 0.0f64;
        for (i, s) in t.contour.segs.iter().enumerate() {
            if !matches!(s, Seg::Cubic { .. }) {
                continue;
            }
            for p in samples(&t.contour, i, 50) {
                let d = exact.iter().map(|&q| dist(p, q)).fold(f64::MAX, f64::min);
                worst = worst.max(d);
            }
        }
        // The dense oracle adds at most its own sample spacing.
        assert!(worst <= tol + 0.005, "tol {tol}: {worst}");
        assert!(close(
            t.contour.signed_area(),
            c.signed_area() * 1.5,
            1.5 * 60.0 * tol
        ));
    }
    assert_eq!(c.transformed(&m, 0.0), Err(CurveError::BadTolerance));
    let flat = Affine {
        d: 0.0,
        ..Affine::IDENTITY
    };
    assert!(c.transformed(&flat, 0.01).is_err());
}

#[test]
fn arc_to_cubics_bound_holds() {
    for (sweep, r) in [(0.3, 1.0), (FRAC_PI_2, 10.0), (PI, 50.0), (1.9 * PI, 200.0)] {
        let b = (sweep / 4.0).tan();
        let from = [r, 0.0];
        let to = [r * sweep.cos(), r * sweep.sin()];
        for tol in [0.01, 0.001] {
            let (pieces, err) = arc_to_cubics(from, to, b, tol).unwrap();
            assert!(err <= tol);
            let c = Contour::of(from, pieces, false);
            assert_eq!(c.end(), to);
            for i in 0..c.segs.len() {
                for p in samples(&c, i, 200) {
                    assert!((len(p) - r).abs() <= err + 1e-9, "{sweep} {r} {tol}");
                }
            }
        }
    }
    let huge = (1.9 * PI / 4.0).tan();
    assert_eq!(
        arc_to_cubics([100.0, 0.0], [-100.0, 1e-3], huge, 1e-13),
        Err(CurveError::TooMuchWork)
    );
}

#[test]
fn validation_refuses_bad_contours() {
    let ok = Contour::new([0.0, 0.0]).line([1.0, 0.0]);
    ok.validate().unwrap();
    assert_eq!(Contour::new([0.0, 0.0]).validate(), Err(CurveError::Empty));
    let nan = Contour::new([0.0, f64::NAN]).line([1.0, 0.0]);
    assert_eq!(nan.validate(), Err(CurveError::NotFinite { seg: None }));
    let far = Contour::new([0.0, 0.0]).line([MAX_ABS_MM * 2.0, 0.0]);
    assert_eq!(far.validate(), Err(CurveError::OutOfRange { seg: Some(0) }));
    let zero = Contour::new([1.0, 1.0]).line([1.0, 1.0]);
    assert_eq!(zero.validate(), Err(CurveError::Degenerate { seg: 0 }));
    let flat_arc = Contour::new([0.0, 0.0]).arc([1.0, 0.0], 1e-12);
    assert_eq!(
        flat_arc.validate(),
        Err(CurveError::BulgeTooSmall { seg: 0 })
    );
    let full = Contour::new([0.0, 0.0]).arc([1.0, 0.0], 1e6);
    assert_eq!(full.validate(), Err(CurveError::BulgeTooLarge { seg: 0 }));
    let inf_bulge = Contour::new([0.0, 0.0]).arc([1.0, 0.0], f64::INFINITY);
    assert_eq!(
        inf_bulge.validate(),
        Err(CurveError::NotFinite { seg: Some(0) })
    );
    // An arc whose circle leaves the range, although its ends are inside.
    let wide = Contour::new([0.0, 0.0]).arc([1.0, 0.0], 5e-7);
    assert_eq!(
        wide.validate(),
        Err(CurveError::OutOfRange { seg: Some(0) })
    );
    let point_cubic = Contour::new([2.0, 2.0]).cubic([2.0, 2.0], [2.0, 2.0], [2.0, 2.0]);
    assert_eq!(
        point_cubic.validate(),
        Err(CurveError::Degenerate { seg: 0 })
    );
    // Closure: within MIN_LEN snaps, farther refuses, and a hand-set flag is checked.
    let almost = Contour::new([0.0, 0.0])
        .line([5.0, 0.0])
        .line([0.0, 5.0])
        .line([0.0, 1e-8]);
    let snapped = almost.clone().close().unwrap();
    assert_eq!(snapped.end(), snapped.start);
    snapped.validate().unwrap();
    let open_end = Contour::new([0.0, 0.0]).line([5.0, 0.0]).line([0.0, 5.0]);
    assert_eq!(open_end.clone().close(), Err(CurveError::NotClosed));
    let lying = Contour {
        closed: true,
        ..open_end
    };
    assert_eq!(lying.validate(), Err(CurveError::NotClosed));
}

#[test]
fn cusps_and_loops_have_defined_tangents() {
    // Handle on the start point: the derivative vanishes there; the tangent is the limit direction.
    let c = Contour::new([0.0, 0.0]).cubic([0.0, 0.0], [10.0, 10.0], [20.0, 0.0]);
    c.validate().unwrap();
    assert_eq!(c.deriv(0, 0.0).unwrap(), [0.0, 0.0]);
    let t = c.tangent(0, 0.0).unwrap();
    assert!(pclose(t, [FRAC_PI_4.cos(), FRAC_PI_4.sin()], 1e-12));
    // A cusp: crossed handles make the derivative vanish at t = 0.5.
    let cusp = Contour::new([0.0, 0.0]).cubic([10.0, 10.0], [0.0, 10.0], [10.0, 0.0]);
    cusp.validate().unwrap();
    let d = cusp.deriv(0, 0.5).unwrap();
    assert!(len(d) < 1e-12);
    assert_eq!(cusp.tangent(0, 0.5), None);
    // Bounds still cover every sample around the cusp.
    let b = cusp.bounds();
    for p in samples(&cusp, 0, 1000) {
        assert!(p[1] <= b[3] + 1e-12 && p[0] >= b[0] - 1e-12 && p[0] <= b[2] + 1e-12);
    }
}

#[test]
fn nodes_are_addressed_by_index() {
    let open = Contour::new([0.0, 0.0]).line([1.0, 0.0]).line([1.0, 1.0]);
    assert_eq!(open.node_count(), 3);
    assert_eq!(open.node(2), Some([1.0, 1.0]));
    assert_eq!(open.node(3), None);
    let closed = open.line([0.0, 0.0]).close().unwrap();
    assert_eq!(closed.node_count(), 3);
    assert_eq!(closed.node(3), None);
}

#[test]
fn length_work_is_bounded() {
    // Many cubics and a hostile tolerance: refused quickly, never minutes of work.
    let mut c = Contour::new([0.0, 0.0]);
    for k in 0..10_000 {
        let x = k as f64 * 20.0;
        c = c.cubic([x + 30.0, 40.0], [x - 10.0, 40.0], [x + 20.0, 0.0]);
    }
    let started = std::time::Instant::now();
    assert_eq!(c.length(1e-9), Err(CurveError::TooMuchWork));
    assert!(started.elapsed().as_secs() < 30);
    // A sensible tolerance on the same contour succeeds (0.01 mm per 67 mm cubic on average).
    let one = s_curve().length(1e-6).unwrap();
    assert!(close(c.length(100.0).unwrap(), 10_000.0 * one, 100.0 + 0.1));
}

#[test]
fn splits_near_ends_and_at_the_seam() {
    let c = Contour::new([0.0, 0.0]).line([10.0, 0.0]);
    assert_eq!(c.split(0, 1e-9), Err(CurveError::Degenerate { seg: 0 }));
    assert_eq!(
        c.split(0, 1.0 - 1e-9),
        Err(CurveError::Degenerate { seg: 1 })
    );
    let shallow = Contour::new([0.0, 0.0]).arc([10.0, 0.0], 1e-6);
    assert!(shallow.split(0, 1e-4).is_err());
    // Splitting a closed contour's last segment: the seam stays node 0, closure exact.
    let sq = Contour::new([0.0, 0.0])
        .line([2.0, 0.0])
        .line([2.0, 2.0])
        .cubic([1.0, 3.0], [-1.0, 1.0], [0.0, 0.0])
        .close()
        .unwrap();
    let (s, remap) = sq.split(2, 0.5).unwrap();
    assert_eq!(s.node_count(), 4);
    assert_eq!(remap.nodes, vec![0, 1, 2]);
    assert_eq!(s.end(), s.start);
    assert!(close(s.signed_area(), sq.signed_area(), 1e-12));
}

#[test]
fn open_major_arc_under_nonuniform_scale() {
    let sweep = 1.5 * PI;
    let c = Contour::new([10.0, 0.0]).arc(
        [10.0 * sweep.cos(), 10.0 * sweep.sin()],
        (sweep / 4.0).tan(),
    );
    let m = Affine {
        a: 1.0,
        b: 0.5,
        c: 0.0,
        d: 2.0,
        e: 1.0,
        f: 1.0,
    };
    let (t, remap) = c.transformed(&m, 0.001).unwrap();
    assert_eq!(t.converted_arcs, 1);
    assert!(t.contour.segs.len() >= 3);
    assert_eq!(remap.nodes, vec![0, t.contour.segs.len()]);
    assert_eq!(t.contour.end(), m.apply(c.end()));
    let exact: Vec<Pt> = (0..=60_000)
        .map(|k| m.apply(c.eval(0, k as f64 / 60_000.0).unwrap()))
        .collect();
    for i in 0..t.contour.segs.len() {
        for p in samples(&t.contour, i, 40) {
            let d = exact.iter().map(|&q| dist(p, q)).fold(f64::MAX, f64::min);
            assert!(d <= 0.001 + 0.002, "{d}");
        }
    }
}

#[test]
fn bounds_across_the_angle_wrap() {
    // From 135° to 225° counter-clockwise: crosses ±π, so the leftmost point is (-r, 0).
    let r = 5.0;
    let (a0, a1) = (0.75 * PI, 1.25 * PI);
    let c = Contour::new([r * a0.cos(), r * a0.sin()])
        .arc([r * a1.cos(), r * a1.sin()], (FRAC_PI_2 / 4.0).tan());
    c.validate().unwrap();
    let b = c.bounds();
    assert!(close(b[0], -r, 1e-12), "{b:?}");
    assert!(close(b[2], r * a0.cos(), 1e-12));
    assert!(close(b[3], r * a0.sin(), 1e-12) && close(b[1], r * a1.sin(), 1e-12));
}

#[test]
fn singular_and_far_transforms_are_refused() {
    let c = Contour::new([1.0, 1.0]).line([2.0, 3.0]);
    let flat = Affine {
        a: 1.0,
        b: 2.0,
        c: 2.0,
        d: 4.0,
        e: 0.0,
        f: 0.0,
    };
    assert_eq!(c.transformed(&flat, 0.01), Err(CurveError::SingularMap));
    // A tiny uniform scale is a legitimate similarity.
    let tiny = Affine {
        a: 1e-6,
        d: 1e-6,
        ..Affine::IDENTITY
    };
    assert!(c.transformed(&tiny, 0.01).is_ok());
    let huge = Affine {
        a: 1e6,
        d: 1e6,
        ..Affine::IDENTITY
    };
    assert_eq!(
        c.transformed(&huge, 0.01),
        Err(CurveError::OutOfRange { seg: None })
    );
}

#[test]
fn cubic_evaluation_matches_bernstein_by_hand() {
    // (0,0) (30,40) (-10,40) (20,0) at t = 0.25: weights 27/64, 27/64, 9/64, 1/64.
    let p = s_curve().eval(0, 0.25).unwrap();
    assert!(pclose(
        p,
        [
            (27.0 * 30.0 - 9.0 * 10.0 + 20.0) / 64.0,
            (27.0 * 40.0 + 9.0 * 40.0) / 64.0
        ],
        1e-12
    ));
    assert_eq!(s_curve().eval(1, 0.5), None);
}

#[test]
fn length_and_arc_conversion_refuse_bad_input() {
    let nan = Contour::new([0.0, 0.0]).cubic([f64::NAN, 1.0], [2.0, 2.0], [3.0, 0.0]);
    assert_eq!(
        nan.length(0.01),
        Err(CurveError::NotFinite { seg: Some(0) })
    );
    assert!(arc_to_cubics([0.0, 0.0], [1.0, 0.0], f64::NAN, 0.01).is_err());
    assert!(arc_to_cubics([0.0, 0.0], [0.0, 0.0], 1.0, 0.01).is_err());
    assert_eq!(
        CurveError::Degenerate { seg: 2 }.to_string(),
        "segment 3 has no length"
    );
}

#[test]
fn unvalidated_arcs_terminate() {
    // Constructible but invalid: bounds must return (no extrema), length must refuse.
    for b in [f64::NAN, 0.0, f64::INFINITY, -f64::INFINITY, 1e-310] {
        let c = Contour::new([0.0, 0.0]).arc([1.0, 0.0], b);
        assert!(c.validate().is_err());
        let bb = c.bounds();
        assert!(bb[0] <= 0.0 && bb[2] >= 1.0, "{b}: {bb:?}");
        assert!(c.length(0.01).is_err(), "{b}");
    }
}

#[test]
fn close_and_builder_refuse_nan_instead_of_overwriting() {
    let nan_end = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([f64::NAN, 0.0]);
    assert!(matches!(
        nan_end.clone().close(),
        Err(CurveError::NotFinite { .. })
    ));
    assert!(matches!(
        nan_end.with_closed(true),
        Err(CurveError::NotFinite { .. })
    ));

    let mut b = super::Builder::default();
    b.push([0.0, 0.0], Seg::Line { to: [10.0, 0.0] });
    b.push([f64::NAN, 0.0], Seg::Line { to: [20.0, 0.0] });
    assert!(matches!(b.finish(false), Err(CurveError::NotFinite { .. })));

    let mut b2 = super::Builder::default();
    b2.push([0.0, 0.0], Seg::Line { to: [10.0, 0.0] });
    b2.push(
        [10.0, 0.0],
        Seg::Line {
            to: [f64::NAN, 0.0],
        },
    );
    assert!(matches!(b2.finish(true), Err(CurveError::NotFinite { .. })));
}

#[test]
fn split_and_transformed_validate_input_contour() {
    // Open contour falsely marked closed with a 50 mm gap must be refused by transformed.
    let bad_closed = Contour::of([0.0, 0.0], vec![Seg::Line { to: [50.0, 0.0] }], true);
    assert_eq!(
        bad_closed.transformed(&Affine::IDENTITY, 0.01),
        Err(CurveError::NotClosed)
    );
    // Out-of-range bulge must be refused by split instead of silently becoming valid.
    let bad_bulge = Contour::new([0.0, 0.0]).arc([10.0, 0.0], 3000.0);
    assert!(bad_bulge.split(0, 0.5).is_err());
    // Non-finite translation is a singular map.
    let ok = Contour::new([0.0, 0.0]).line([10.0, 0.0]);
    let bad_t = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: f64::NAN,
        f: 0.0,
    };
    assert_eq!(ok.transformed(&bad_t, 0.01), Err(CurveError::SingularMap));
}
