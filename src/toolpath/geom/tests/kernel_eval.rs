//! The kernel evaluation of native curves CV4a, for the existing kernel: `clip` (the `i_overlay` crate) at an operation's
//! [`Kernel`], fed the way CAM feeds it (a native contour lowered at the motion share and rounded to the µm grid), measured
//! against the independent [`reference`](super::reference) on curved shapes with exact offsets and booleans.
//!
//! Two errors per case: the kernel's own (its result against the exact offset or boolean of the polygon it was given),
//! held to the kernel share; and the whole (against the exact curve's offset or boolean), held to the lowering's bound plus
//! that share. Deterministic, no timing; the candidate comparison and the timings are in `scripts/kernel-eval`
//! (the archived log, `git show 01a5ea8:docs/devlog/sprint-native-curves/cv4a.md`).
use super::reference::{self as r, Errors, Prim, Region, P};
use crate::clip::{self, BoolKind, Path};
use crate::curve::{Contour, LowerLimits, Seg};
use crate::toolpath::geom::{Kernel, S};

/// The kernel and motion shares at the default job accuracy (0.02 mm in four shares).
const SHARE: f64 = 0.005;
/// How finely results and targets are sampled, mm.
const STEP: f64 = 0.02;

/// The pieces of a contour: lines and arcs exactly, cubics as 8192 chords each (within about 0.00001 mm).
fn prims(c: &Contour) -> Vec<Prim> {
    let mut out = Vec::new();
    for (i, s) in c.segs.iter().enumerate() {
        let from = c.seg_from(i);
        match *s {
            Seg::Line { to } => out.push(Prim::Seg(from, to)),
            Seg::Arc { to, bulge } => out.push(Prim::bulge(from, to, bulge)),
            Seg::Cubic { c1, c2, to } => out.extend(r::cubic(from, c1, c2, to, 8192)),
        }
    }
    out
}

/// The contour as CAM reads it: lowered at the motion share, rounded to the µm grid, made a region. Also the bound.
fn lowered(c: &Contour) -> (Vec<Path>, f64) {
    let (pts, bound) = c
        .lower(SHARE, LowerLimits::default(), &|| false)
        .and_then(|l| l.to_kernel())
        .expect("lowers");
    let p: Path = pts.chunks_exact(2).map(|q| [q[0], q[1]]).collect();
    (clip::simplify_even_odd(&[p]), bound)
}

fn rings(paths: &[Path]) -> Vec<Vec<Prim>> {
    let mm = |q: [i64; 2]| -> P { [q[0] as f64 / S, q[1] as f64 / S] };
    paths
        .iter()
        .map(|p| {
            (0..p.len())
                .map(|i| Prim::Seg(mm(p[i]), mm(p[(i + 1) % p.len()])))
                .collect()
        })
        .collect()
}

fn circle(c: P, r: f64) -> Contour {
    Contour::circle_of(c, r).expect("a circle")
}

/// A 60 × 20 mm slot: two lines and two half circles of radius 10.
fn slot() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("a slot")
}

/// A half disc of radius 20: a line and a half circle, with two right-angled corners.
fn half_disc() -> Contour {
    Contour::new([-20.0, 0.0])
        .line([20.0, 0.0])
        .arc([-20.0, 0.0], 1.0)
        .close()
        .expect("a half disc")
}

/// A convex oval of four cubics (the usual quarter-ellipse handles, 40 × 25 mm).
fn oval() -> Contour {
    let (a, b, k) = (20.0, 12.5, 0.552_284_75);
    Contour::new([a, 0.0])
        .cubic([a, k * b], [k * a, b], [0.0, b])
        .cubic([-k * a, b], [-a, k * b], [-a, 0.0])
        .cubic([-a, -k * b], [-k * a, -b], [0.0, -b])
        .cubic([k * a, -b], [a, -k * b], [a, 0.0])
        .close()
        .expect("an oval")
}

/// CV0's SVG fixture: an S-shaped cubic closed by three lines, with an acute corner.
fn s_curve() -> Contour {
    Contour::new([10.0, 40.0])
        .cubic([40.0, 100.0], [60.0, -20.0], [90.0, 40.0])
        .line([90.0, 80.0])
        .line([10.0, 80.0])
        .line([10.0, 40.0])
        .close()
        .expect("an S curve")
}

/// The exact area of the region offset by `d` where it has a closed form.
fn exact_area(name: &str, d: f64) -> Option<f64> {
    use std::f64::consts::PI;
    let steiner = |a: f64, p: f64| a + p * d + PI * d * d;
    Some(match name {
        "circle" => PI * (25.0 + d).powi(2),
        "slot" => steiner(800.0 + PI * 100.0, 80.0 + 20.0 * PI),
        "half disc" if d > 0.0 => steiner(PI * 200.0, 20.0 * PI + 40.0),
        "half disc" => {
            let (q, e) = (20.0 + d, -d);
            q * q * (e / q).acos() - e * (q * q - e * e).sqrt()
        }
        // a convex smooth curve whose radius of curvature exceeds |d| everywhere
        "oval" => {
            let c = Region::new(vec![prims(&oval())]);
            let ring = &c.rings()[0];
            steiner(r::ring_area(ring), ring.iter().map(Prim::length).sum())
        }
        _ => return None,
    })
}

/// The kernel's own error and the whole error of an offset by `d` mm (positive outward) at kernel `k`, and the lowering's
/// bound.
fn offset(c: &Contour, d: f64, k: Kernel) -> (Errors, Errors, f64) {
    let (region, bound) = lowered(c);
    let out = rings(&k.off(&region, d * S));
    let poly = Region::new(rings(&region));
    let curve = Region::new(vec![prims(c)]);
    let own = r::measure(
        &out,
        &|q| poly.sdist(q) - d,
        &poly.offset_samples(d, STEP),
        STEP,
    );
    let whole = r::measure(
        &out,
        &|q| curve.sdist(q) - d,
        &curve.offset_samples(d, STEP),
        STEP,
    );
    (own, whole, bound)
}

#[test]
fn offsets_of_curves_stay_within_the_kernel_share() {
    let k = Kernel::of(Some(SHARE));
    let cases = [
        ("circle", circle([0.0, 0.0], 25.0)),
        ("slot", slot()),
        ("half disc", half_disc()),
        ("oval", oval()),
        ("S curve", s_curve()),
    ];
    for (name, c) in &cases {
        for d in [3.0, -3.0] {
            let (own, whole, bound) = offset(c, d, k);
            let what = format!("{name} offset {d}: own {own:?}, whole {whole:?}");
            assert_eq!((own.rings, own.holes), (1, 0), "{what}");
            assert!(own.hausdorff <= SHARE, "{what}");
            assert!(whole.hausdorff <= bound + SHARE, "{what}");
            if let Some(a) = exact_area(name, d) {
                // the area can be off by at most the boundary's length times the distance between the boundaries
                let len: f64 = rings(&k.off(&lowered(c).0, d * S))[0]
                    .iter()
                    .map(Prim::length)
                    .sum();
                assert!(
                    (whole.area - a).abs() <= len * whole.hausdorff,
                    "{what}: {a}"
                );
            }
        }
    }
}

/// The legacy kernel (0.01 mm joins, 0.02 mm thinning) misses the share on the same curve: the measure discriminates.
#[test]
fn the_legacy_kernel_misses_the_share_on_a_circle() {
    let (own, _, _) = offset(&circle([0.0, 0.0], 25.0), 3.0, Kernel::of(None));
    assert!(own.hausdorff > SHARE, "{own:?}");
}

/// Booleans of two circles of radius 10 whose centres are 12 mm apart: union, intersection (a lens) and difference.
#[test]
fn booleans_of_circles_stay_within_the_kernel_share() {
    use std::f64::consts::PI;
    let (ca, cb) = (circle([0.0, 0.0], 10.0), circle([12.0, 0.0], 10.0));
    let ((a, bound_a), (b, bound_b)) = (lowered(&ca), lowered(&cb));
    let (pa, pb) = (Region::new(rings(&a)), Region::new(rings(&b)));
    let (xa, xb) = (Region::new(vec![prims(&ca)]), Region::new(vec![prims(&cb)]));
    let lens = 2.0 * 100.0 * (0.6f64).acos() - 6.0 * (400.0f64 - 144.0).sqrt();
    let combine = |kind: BoolKind, s: f64, t: f64| match kind {
        BoolKind::Union => s.min(t),
        BoolKind::Intersect => s.max(t),
        _ => s.max(-t),
    };
    let on = |x: &Region, y: &Region, kind: BoolKind| -> Vec<P> {
        x.rings()
            .iter()
            .chain(y.rings())
            .flatten()
            .flat_map(|p| p.samples(STEP))
            .filter(|&q| combine(kind, x.sdist(q), y.sdist(q)).abs() <= 1e-6)
            .collect()
    };
    for (kind, area) in [
        (BoolKind::Union, 200.0 * PI - lens),
        (BoolKind::Intersect, lens),
        (BoolKind::Difference, 100.0 * PI - lens),
    ] {
        let out = rings(&clip::boolean(kind, &a, &b));
        let own = r::measure(
            &out,
            &|q| combine(kind, pa.sdist(q), pb.sdist(q)),
            &on(&pa, &pb, kind),
            STEP,
        );
        let whole = r::measure(
            &out,
            &|q| combine(kind, xa.sdist(q), xb.sdist(q)),
            &on(&xa, &xb, kind),
            STEP,
        );
        let what = format!("{kind:?}: own {own:?}, whole {whole:?}");
        assert_eq!((own.rings, own.holes), (1, 0), "{what}");
        // the kernel adds only the rounding of the crossings to the µm grid
        assert!(own.hausdorff <= crate::curve::QUANT_ERR_MM, "{what}");
        assert!(whole.hausdorff <= bound_a.max(bound_b) + SHARE, "{what}");
        let len: f64 = out.iter().flatten().map(Prim::length).sum();
        assert!((whole.area - area).abs() <= len * whole.hausdorff, "{what}");
    }
}

/// Degenerate cases: a neck that closes at exactly twice the offset, coincident outlines, arcs of a few µm and a ring that
/// touches itself. The kernel gives valid rings (no slivers, the expected count either side of the knife edge) and stays
/// within its share.
#[test]
fn degenerate_cases_give_valid_rings() {
    let k = Kernel::of(Some(SHARE));
    // two circles of radius 10, 30 mm apart, joined by a neck 6 mm wide
    let x = (100.0f64 - 9.0).sqrt();
    let bulge = ((2.0 * std::f64::consts::PI - 2.0 * (0.3f64).asin()) / 4.0).tan();
    let dumbbell = Contour::new([x, -3.0])
        .line([30.0 - x, -3.0])
        .arc([30.0 - x, 3.0], bulge)
        .line([x, 3.0])
        .arc([x, -3.0], bulge)
        .close()
        .expect("a dumbbell");
    for (d, pieces) in [(-2.9, 1), (-3.1, 2)] {
        let (own, whole, bound) = offset(&dumbbell, d, k);
        assert_eq!(own.rings, pieces, "neck at {d}: {own:?}");
        assert!(own.hausdorff <= SHARE && whole.hausdorff <= bound + SHARE);
    }
    // at the knife edge either answer is valid; the rings must still be real ones
    let (region, _) = lowered(&dumbbell);
    let edge = k.off(&region, -3.0 * S);
    assert!((1..=2).contains(&edge.len()), "{}", edge.len());
    assert!(edge.iter().all(|p| p.len() >= 3 && clip::area(p) > 0.0));

    // coincident: a circle with itself, two rectangles sharing an edge
    let (a, _) = lowered(&circle([0.0, 0.0], 10.0));
    let same = clip::boolean(BoolKind::Union, &a, &a);
    assert_eq!(same, a, "a union with itself is itself");
    let rect = |x0: i64| {
        vec![vec![
            [x0, 0],
            [x0 + 10_000, 0],
            [x0 + 10_000, 5_000],
            [x0, 5_000],
        ]]
    };
    let two = clip::boolean(BoolKind::Union, &rect(0), &rect(10_000));
    assert_eq!(two.len(), 1);
    assert_eq!(clip::area(&two[0]), 100_000_000.0);

    // a rectangle with corner arcs of radius 0.002 mm
    let (w, h, f) = (40.0, 20.0, 0.002);
    let q = (std::f64::consts::PI / 8.0).tan();
    let tiny = Contour::new([f, 0.0])
        .line([w - f, 0.0])
        .arc([w, f], q)
        .line([w, h - f])
        .arc([w - f, h], q)
        .line([f, h])
        .arc([0.0, h - f], q)
        .line([0.0, f])
        .arc([f, 0.0], q)
        .close()
        .expect("tiny arcs");
    for d in [3.0, -3.0] {
        let (own, whole, bound) = offset(&tiny, d, k);
        assert_eq!(own.rings, 1);
        assert!(
            own.hausdorff <= SHARE && whole.hausdorff <= bound + SHARE,
            "{own:?}"
        );
    }

    // two triangles meeting at one point, drawn as one ring
    let hourglass = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .line([5.0, 5.0])
        .line([10.0, 10.0])
        .line([0.0, 10.0])
        .line([5.0, 5.0])
        .line([0.0, 0.0])
        .close()
        .expect("an hourglass");
    for (d, pieces) in [(1.0, 1), (-1.0, 2)] {
        let (own, _, _) = offset(&hourglass, d, k);
        assert_eq!(
            (own.rings, own.holes),
            (pieces, 0),
            "hourglass at {d}: {own:?}"
        );
        assert!(own.hausdorff <= SHARE, "{own:?}");
    }
}
