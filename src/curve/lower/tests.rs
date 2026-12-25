//! CV1b oracles: the Hausdorff distance between curve and polyline is measured independently by
//! dense sampling of the exact curve (not the lowering's own subdivision), both ways.
use super::*;
use std::cell::Cell;
use std::f64::consts::FRAC_PI_2;

const NONE: &dyn Fn() -> bool = &|| false;

fn lower(c: &Contour, tol: f64) -> Lowered {
    c.lower(tol, LowerLimits::default(), NONE).unwrap()
}

/// Distance to a segment, written here so the oracle does not share the implementation's.
fn oracle_seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let (ux, uy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = ux * ux + uy * uy;
    let t = if l2 > 0.0 {
        (((p[0] - a[0]) * ux + (p[1] - a[1]) * uy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p[0] - a[0] - t * ux).hypot(p[1] - a[1] - t * uy)
}

fn poly_dist(p: Pt, l: &Lowered) -> f64 {
    let n = l.pts.len();
    let segs = if l.closed { n } else { n - 1 };
    (0..segs)
        .map(|k| oracle_seg_dist(p, l.pts[k], l.pts[(k + 1) % n]))
        .fold(f64::MAX, f64::min)
}

/// Distance from `p` to segment `i` of the exact curve: the 8 nearest of `n` samples (a curve
/// that crosses itself has several near branches), each refined by golden-section search on the
/// parameter between its neighbouring samples.
fn curve_dist(c: &Contour, i: usize, p: Pt, n: usize) -> f64 {
    let f = |t: f64| dist(p, c.eval(i, t).unwrap());
    let mut near: Vec<(f64, usize)> = (0..=n).map(|k| (f(k as f64 / n as f64), k)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let g = 0.618_033_988_749_895;
    near.iter()
        .take(8)
        .map(|&(d0, k)| {
            let (mut lo, mut hi) = (
                k.saturating_sub(1) as f64 / n as f64,
                (k + 1).min(n) as f64 / n as f64,
            );
            for _ in 0..80 {
                let (a, b) = (hi - g * (hi - lo), lo + g * (hi - lo));
                if f(a) < f(b) {
                    hi = b;
                } else {
                    lo = a;
                }
            }
            f((lo + hi) / 2.0).min(d0)
        })
        .fold(f64::MAX, f64::min)
}

/// Measured Hausdorff distance, both ways: dense curve samples to the polyline, and polyline
/// points and chord midpoints and quarter points to the exact curve (refined, not just samples).
fn hausdorff(c: &Contour, l: &Lowered, per_seg: usize) -> (f64, f64) {
    let mut a = 0.0f64;
    for i in 0..c.segs.len() {
        for k in 0..=per_seg {
            a = a.max(poly_dist(c.eval(i, k as f64 / per_seg as f64).unwrap(), l));
        }
    }
    let n = l.pts.len();
    let mut probes: Vec<Pt> = l.pts.clone();
    let chords = if l.closed { n } else { n - 1 };
    for k in 0..chords {
        for t in [0.25, 0.5, 0.75] {
            probes.push(lerp(l.pts[k], l.pts[(k + 1) % n], t));
        }
    }
    let b = probes
        .iter()
        .map(|&p| {
            (0..c.segs.len())
                .map(|i| curve_dist(c, i, p, 400))
                .fold(f64::MAX, f64::min)
        })
        .fold(0.0, f64::max);
    (a, b)
}

fn fixtures() -> Vec<(&'static str, Contour)> {
    vec![
        (
            "s-curve",
            Contour::new([0.0, 0.0]).cubic([30.0, 40.0], [-10.0, 40.0], [20.0, 0.0]),
        ),
        (
            "cusp",
            Contour::new([0.0, 0.0]).cubic([10.0, 10.0], [0.0, 10.0], [10.0, 0.0]),
        ),
        (
            "loop",
            Contour::new([0.0, 0.0]).cubic([30.0, 20.0], [-20.0, 20.0], [10.0, 0.0]),
        ),
        (
            // Collinear overshoot: x runs from -11.38 to 31.38 on the chord's own line while the
            // chord spans 0..20. Distance to the infinite line is 0; to the segment it is 11.38.
            "overshoot",
            Contour::new([0.0, 0.0]).cubic([100.0, 0.0], [-80.0, 0.0], [20.0, 0.0]),
        ),
        (
            "near-collinear",
            Contour::new([0.0, 0.0]).cubic([10.0, 1e-4], [20.0, -1e-4], [30.0, 0.0]),
        ),
        (
            "inflection",
            Contour::new([0.0, 0.0]).cubic([5.0, 20.0], [5.0, -20.0], [10.0, 0.0]),
        ),
        (
            "major-arc-cw",
            Contour::new([10.0, 0.0]).arc([0.0, 10.0], -(3.0 * FRAC_PI_2 / 4.0).tan()),
        ),
        (
            "tiny-radius",
            Contour::new([0.01, 0.0]).arc([-0.01, 0.0], 1.0),
        ),
        (
            "huge-radius",
            Contour::new([0.0, 0.0]).arc([200.0, 0.0], 1e-3),
        ),
        (
            "mixed-closed",
            Contour::new([0.0, 0.0])
                .line([40.0, 0.0])
                .arc([40.0, 20.0], 1.0)
                .cubic([20.0, 40.0], [10.0, 0.0], [0.0, 20.0])
                .line([0.0, 0.0])
                .close()
                .unwrap(),
        ),
    ]
}

#[test]
fn every_fixture_is_within_its_bound_both_ways() {
    for (name, c) in fixtures() {
        for tol in [0.05, 0.005, 0.0005] {
            let l = lower(&c, tol);
            assert!(l.max_err_mm <= tol, "{name} {tol}: bound {}", l.max_err_mm);
            let (a, b) = hausdorff(&c, &l, 4000);
            assert!(a <= l.max_err_mm + 1e-9, "{name} {tol}: curve->poly {a}");
            assert!(b <= l.max_err_mm + 1e-9, "{name} {tol}: poly->curve {b}");
        }
    }
}

#[test]
fn a_sparse_reading_keeps_the_tolerance_with_fewer_points() {
    for (name, c) in fixtures() {
        for tol in [0.05, 0.005, 0.0005] {
            let l = c.lower_sparse(tol, LowerLimits::default(), NONE).unwrap();
            assert!(l.max_err_mm <= tol, "{name} {tol}: bound {}", l.max_err_mm);
            let (a, b) = hausdorff(&c, &l, 4000);
            assert!(a <= l.max_err_mm + 1e-9, "{name} {tol}: curve->poly {a}");
            assert!(b <= l.max_err_mm + 1e-9, "{name} {tol}: poly->curve {b}");
            for (i, &k) in l.seg_start.iter().enumerate() {
                assert_eq!(l.pts[k], c.node(i).unwrap(), "{name} {tol}: node {i}");
            }
            let halved = lower(&c, tol).pts.len();
            assert!(l.pts.len() <= halved, "{name} {tol}: {}", l.pts.len());
        }
    }
    // a smooth curve: at least a fifth fewer than halving it gives
    let s = &fixtures()[0].1;
    let sparse = s
        .lower_sparse(0.0007, LowerLimits::default(), NONE)
        .unwrap();
    let (n, halved) = (sparse.pts.len(), lower(s, 0.0007).pts.len());
    assert!(n * 5 <= halved * 4, "{n} of {halved}");
}

#[test]
fn subdivision_follows_curvature_not_a_fixed_density() {
    let straightish = &fixtures()[4].1;
    let tight = &fixtures()[1].1;
    assert!(lower(straightish, 0.005).pts.len() <= 3);
    assert!(lower(tight, 0.005).pts.len() > 20);
    // Tighter tolerance, more points; and the count grows roughly as 1 / sqrt(tol) for smooth curves.
    let s = &fixtures()[0].1;
    let (n1, n2) = (lower(s, 0.01).pts.len(), lower(s, 0.0001).pts.len());
    assert!(n2 > n1 * 5 && n2 < n1 * 20, "{n1} {n2}");
}

#[test]
fn ends_nodes_and_closure_are_exact() {
    let c = &fixtures()[9].1;
    let l = lower(c, 0.001);
    assert!(l.closed);
    assert_eq!(l.pts[0], c.start);
    assert_ne!(*l.pts.last().unwrap(), c.start);
    assert_eq!(l.seg_start.len(), c.segs.len());
    for (i, &k) in l.seg_start.iter().enumerate() {
        assert_eq!(l.pts[k], c.node(i).unwrap(), "node {i}");
    }
    let open = &fixtures()[0].1;
    let l = lower(open, 0.001);
    assert_eq!(*l.pts.last().unwrap(), open.end());
}

#[test]
fn arcs_use_the_sagitta_step() {
    // r = 10, quarter turn, tol 0.01: step 4 asin(sqrt(0.0005)) = 0.0894 rad, so 18 chords.
    let c = Contour::new([10.0, 0.0]).arc([0.0, 10.0], (FRAC_PI_2 / 4.0).tan());
    let l = lower(&c, 0.01);
    assert_eq!(l.pts.len(), 19);
    let d = FRAC_PI_2 / 18.0;
    assert!((l.max_err_mm - 10.0 * (1.0 - (d / 2.0).cos())).abs() < 1e-9);
    for p in &l.pts {
        assert!((len(*p) - 10.0).abs() < 1e-9);
    }
    // A loose tolerance on a tiny arc: one chord, no minimum count.
    let tiny = Contour::new([0.01, 0.0]).arc([0.0, 0.01], (FRAC_PI_2 / 4.0).tan());
    assert_eq!(lower(&tiny, 0.05).pts.len(), 2);
}

#[test]
fn work_and_cancellation_are_bounded() {
    let c = &fixtures()[0].1;
    let few = LowerLimits { max_points: 10 };
    assert_eq!(c.lower(1e-6, few, NONE), Err(LowerError::TooMuchWork));
    let arc = Contour::new([0.0, 0.0]).arc([200.0, 0.0], 1.0);
    assert_eq!(arc.lower(1e-9, few, NONE), Err(LowerError::TooMuchWork));
    let polls = Cell::new(0usize);
    let cancel = || {
        polls.set(polls.get() + 1);
        polls.get() > 2
    };
    let big = Contour::new([0.0, 0.0]).arc([400.0, 0.0], 1.0);
    assert_eq!(
        big.lower(1e-7, LowerLimits::default(), &cancel),
        Err(LowerError::Cancelled)
    );
    assert_eq!(polls.get(), 3);
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            c.lower(bad, LowerLimits::default(), NONE),
            Err(LowerError::Curve(CurveError::BadTolerance))
        );
    }
    let invalid = Contour::new([0.0, 0.0]).line([0.0, 0.0]);
    assert_eq!(
        invalid.lower(0.01, LowerLimits::default(), NONE),
        Err(LowerError::Curve(CurveError::Degenerate { seg: 0 }))
    );
}

#[test]
fn lowering_is_deterministic_and_frame_independent() {
    let c = &fixtures()[9].1;
    assert_eq!(lower(c, 0.002), lower(c, 0.002));
    // Translating far away keeps the point count and the bound (rounding term aside).
    let far = c
        .transformed(
            &Affine {
                e: 300_000.0,
                f: -200_000.0,
                ..Affine::IDENTITY
            },
            0.001,
        )
        .unwrap()
        .0
        .contour;
    let (a, b) = (lower(c, 0.002), lower(&far, 0.002));
    assert_eq!(a.pts.len(), b.pts.len());
    assert!(b.max_err_mm <= 0.002);
}

#[test]
fn kernel_rounding_is_once_and_bounded() {
    let c = &fixtures()[9].1;
    let l = lower(c, 0.004);
    let (k, bound) = l.to_kernel().unwrap();
    assert!((bound - (l.max_err_mm + QUANT_ERR_MM)).abs() < 1e-15);
    assert!(bound <= 0.004 + 0.000_71);
    assert_eq!(k.len() % 2, 0);
    // Every kernel point is within half a unit per axis of a lowered point, in order.
    let mut j = 0;
    for q in k.chunks_exact(2) {
        let qp = [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0];
        while (qp[0] - l.pts[j][0]).abs() > 0.000_5 + 1e-12
            || (qp[1] - l.pts[j][1]).abs() > 0.000_5 + 1e-12
        {
            j += 1;
        }
    }
    // No repeated consecutive point and no repeated closing point.
    for w in k.chunks_exact(2).collect::<Vec<_>>().windows(2) {
        assert_ne!(w[0], w[1]);
    }
    assert_ne!(&k[..2], &k[k.len() - 2..]);
}

#[test]
fn legacy_points_round_trip_exactly() {
    let pts: Vec<i64> = vec![0, 0, 10_000, 0, 10_000, 0, 10_001, 5_003, -7, 4_999, 0, 0];
    let c = Contour::from_kernel(&pts, true).unwrap();
    assert!(c.closed);
    assert_eq!(c.segs.len(), 4);
    let (k, bound) = lower(&c, 0.001).to_kernel().unwrap();
    assert_eq!(k, vec![0, 0, 10_000, 0, 10_001, 5_003, -7, 4_999]);
    assert!(bound < 0.001);
    let open = Contour::from_kernel(&pts[..8], false).unwrap();
    let (k, _) = lower(&open, 0.001).to_kernel().unwrap();
    assert_eq!(k, vec![0, 0, 10_000, 0, 10_001, 5_003]);
    assert_eq!(Contour::from_kernel(&[], false), Err(CurveError::Empty));
    assert_eq!(
        Contour::from_kernel(&[5, 5, 5, 5], false),
        Err(CurveError::Empty)
    );
}

#[test]
fn collinear_overshoot_is_followed_to_its_ends() {
    // A lowering measured against the infinite chord line would return one chord 0..20.
    let c = &fixtures()[3].1;
    let l = lower(c, 0.01);
    let (lo, hi) = l
        .pts
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (bx0, bx1) = (c.bounds()[0], c.bounds()[2]);
    assert!(bx0 < -11.0 && bx1 > 31.0);
    assert!(lo <= bx0 + 0.01 && hi >= bx1 - 0.01, "{lo} {hi}");
}

#[test]
fn collapsed_results_are_refused() {
    // Two arcs 0.6 µm across: valid, but nothing is left at 1/1000 mm.
    let tiny = Contour::new([0.0, 0.0])
        .arc([0.0006, 0.0], 1.0)
        .arc([0.0, 0.0], 1.0)
        .close()
        .unwrap();
    for tol in [0.0005, 0.00005] {
        assert_eq!(lower(&tiny, tol).to_kernel(), Err(LowerError::Collapsed));
    }
    let short = Contour::new([0.0, 0.0]).line([0.0004, 0.0]);
    assert_eq!(lower(&short, 0.001).to_kernel(), Err(LowerError::Collapsed));
    // Points on one line: closed, but no extent across it.
    let flat = Contour::from_kernel(&[0, 0, 5, 0, 10, 0, 3, 0], true).unwrap();
    assert_eq!(lower(&flat, 0.001).to_kernel(), Err(LowerError::Collapsed));
    // A mirror-symmetric figure eight: zero net area, but a real 30 mm shape. Kept.
    let eight = Contour::new([0.0, 0.0])
        .cubic([20.0, 20.0], [20.0, -20.0], [0.0, 0.0])
        .cubic([-20.0, 20.0], [-20.0, -20.0], [0.0, 0.0])
        .close()
        .unwrap();
    let (k, _) = lower(&eight, 0.005).to_kernel().unwrap();
    assert!(k.len() > 100);
    let legacy = Contour::from_kernel(&k, true).unwrap();
    assert_eq!(lower(&legacy, 0.001).to_kernel().unwrap().0, k);
    assert_eq!(
        Contour::from_kernel(&[0, 0, 5], false),
        Err(CurveError::OddCoordinates)
    );
    assert_eq!(
        LowerError::Collapsed.to_string(),
        "the shape is too small to keep at 1/1000 mm"
    );
}
