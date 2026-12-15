//! Adaptive pocket rings against an exact oracle: an inward offset of a polygon by `D` is the set of its points at least `D`
//! from its edges, so a ring of generation `g` may come no closer to the shape's own edges than the cutter radius plus `g`
//! stepovers. The rounding of adaptive rings only ever moves them inward.
use super::*;
use crate::toolpath::oppath::Cancel;

fn ctx(dia: f64, so: f64) -> OpCtx {
    OpCtx {
        kind: OpKind::Pocket,
        dia,
        so,
        plunge: 300.0,
        feed: 1000.0,
        ramp: false,
        rev: false,
        helix: None,
        adapt: true,
        z0: 0.0,
        sz: 5.0,
        zs: vec![-1.0],
        tabs_on: false,
        ztab: 0.0,
        tab_w: 5.0,
        tab_n: 4.0,
        lead: 0.0,
        slow: 0.0,
        troch: None,
        corners: None,
    }
}

fn to_seg(q: [f64; 2], a: [i64; 2], b: [i64; 2]) -> f64 {
    let (ax, ay, bx, by) = (a[0] as f64, a[1] as f64, b[0] as f64, b[1] as f64);
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 {
        0.0
    } else {
        (((q[0] - ax) * dx + (q[1] - ay) * dy) / l2).clamp(0.0, 1.0)
    };
    (q[0] - ax - t * dx).hypot(q[1] - ay - t * dy)
}

/// The closest any ring of each generation comes to the region's edges, less the distance it should keep (integer units).
fn worst_intrusion(region: &[Path], dia: f64, so: f64) -> (f64, usize, usize) {
    let c = ctx(dia, so);
    let rm = dia / 2.0;
    let st2 = c.dia * c.so / 100.0 * S;
    let jobs =
        mk_jobs_cancel(&c, region, region, &[], rm, &Cancel::never()).expect("not cancelled");
    let (mut worst, mut at, mut gens) = (f64::MIN, 0, 0);
    for j in &jobs {
        let Role::PocketRing { gen, .. } = j.role else {
            continue;
        };
        gens = gens.max(gen + 1);
        let keep = rm * S + gen as f64 * st2;
        let n = j.p.len();
        for i in 0..n {
            let (a, b) = (j.p[i], j.p[(i + 1) % n]);
            for t in 0..=4 {
                let f = t as f64 / 4.0;
                let q = [
                    a[0] as f64 + (b[0] - a[0]) as f64 * f,
                    a[1] as f64 + (b[1] - a[1]) as f64 * f,
                ];
                let d = region
                    .iter()
                    .flat_map(|p| (0..p.len()).map(move |k| to_seg(q, p[k], p[(k + 1) % p.len()])))
                    .fold(f64::MAX, f64::min);
                if keep - d > worst {
                    (worst, at) = (keep - d, gen);
                }
            }
        }
    }
    (worst, at, gens)
}

fn ring(pts: &[f64]) -> Path {
    pts.chunks(2).map(|c| [c[0] as i64, c[1] as i64]).collect()
}

/// A raw offset chained ring after ring over a smooth 1500-point ellipse piled up near-collinear points until a rounded ring
/// bulged 1.5 mm outward at generation 14 (and the pocket took 8 s). Each ring keeps its distance within the 0.02 mm the rings
/// are thinned to, plus the integer rounding of the offsets (0.03 mm in all).
#[test]
fn adaptive_rings_keep_their_distance_from_the_walls() {
    let ellipse = crate::shapes::new_ellipse([20.0, 20.0], [130.0, 100.0], None);
    // a star: sharp reflex corners, where the rounding of adaptive rings does the most
    let star: Path = (0..14)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 14.0;
            let r = if i % 2 == 0 { 50_000.0 } else { 22_000.0 };
            [70_000 + (r * a.cos()) as i64, 60_000 + (r * a.sin()) as i64]
        })
        .collect();
    let rect = |a: [i64; 2], b: [i64; 2]| -> Path { vec![a, [b[0], a[1]], b, [a[0], b[1]]] };
    // the golden case `opt-adaptive`: a 55 x 38 mm pocket around a 14 x 12 mm island, 18 % stepover
    let island = clip::simplify_even_odd(&[
        rect([10_000, 10_000], [65_000, 48_000]),
        rect([30_000, 23_000], [44_000, 35_000]),
    ]);
    let ellipse = ring(&ellipse.pts.iter().map(|&v| v as f64).collect::<Vec<_>>());
    for (name, region, dia, so, min_gens) in [
        ("ellipse 6 mm", vec![ellipse], 6.0, 12.0, 50),
        ("star 3 mm", vec![star], 3.0, 12.0, 20),
        ("island 6 mm", island, 6.0, 18.0, 5),
    ] {
        let (worst, gen, gens) = worst_intrusion(&region, dia, so);
        assert!(gens >= min_gens, "{name}: only {gens} generations of rings");
        assert!(
            worst <= 30.0,
            "{name}: generation {gen} comes {:.3} mm closer to the wall than it should",
            worst / S
        );
    }
}
