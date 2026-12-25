//! Pocket rings against an exact oracle: an inward offset of a polygon by `D` is the set of its points at least `D` from its
//! edges, so a ring of generation `g` may come no closer to the shape's own edges than the cutter radius plus `g` stepovers.
//! The rounding of adaptive rings only ever moves them inward. And a pocket symmetric about a line gets rings symmetric about it.
use super::*;
use crate::toolpath::oppath::Cancel;

/// How a pocket is cleared.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Plain,
    Adaptive,
    /// Trochoidal loops along the wall, with the loop radius the strategy gives them (a fifth of the cutter).
    Trochoidal,
}

fn ctx(dia: f64, so: f64, mode: Mode) -> OpCtx {
    let adapt = mode == Mode::Adaptive;
    OpCtx {
        tool: PlanTool {
            op: 0,
            role: ToolRole::Main,
            id: "t".into(),
            setting: Setting::Tool,
        },
        kind: OpKind::Pocket,
        dia,
        so,
        plunge: 300.0,
        feed: 1000.0,
        ramp: false,
        rev: false,
        helix: None,
        adapt,
        z0: 0.0,
        sz: 5.0,
        zs: vec![-1.0],
        tabs_on: false,
        ztab: 0.0,
        tab_w: 5.0,
        tab_n: 4.0,
        lead: 0.0,
        slow: 0.0,
        troch: (mode == Mode::Trochoidal).then_some(Loops {
            r: dia * 0.2,
            adv: dia * 0.2,
            ccw: true,
        }),
        corners: None,
        kern: None,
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
/// With trochoidal loops, generation 0 is the wall pass, 1 the loop ring a loop radius inside it, and the rings after it a
/// stepover apart.
fn worst_intrusion(region: &[Path], dia: f64, so: f64, mode: Mode) -> (f64, usize, usize) {
    let c = ctx(dia, so, mode);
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
        let keep = match c.troch {
            Some(Loops { r: rl, .. }) if gen > 0 => (rm + rl) * S + (gen - 1) as f64 * st2,
            _ => rm * S + gen as f64 * st2,
        };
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

fn rect(a: [i64; 2], b: [i64; 2]) -> Path {
    vec![a, [b[0], a[1]], b, [a[0], b[1]]]
}

/// A raw offset chained ring after ring over a smooth 1500-point ellipse piled up near-collinear points: an adaptive ring
/// bulged 1.5 mm outward at generation 14 (and the pocket took 8 s), and a plain pocket (40 %) got two zero-area sliver rings at
/// generation 10, a stepover out of place. Each ring keeps its distance within the 0.02 mm the rings are thinned to, plus the
/// integer rounding of the offsets (0.03 mm in all).
#[test]
fn pocket_rings_keep_their_distance_from_the_walls() {
    let ellipse = crate::shapes::new_ellipse([20.0, 20.0], [130.0, 100.0], None);
    // a star: sharp reflex corners, where the rounding of adaptive rings does the most
    let star: Path = (0..14)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 14.0;
            let r = if i % 2 == 0 { 50_000.0 } else { 22_000.0 };
            [70_000 + (r * a.cos()) as i64, 60_000 + (r * a.sin()) as i64]
        })
        .collect();
    // the golden case `opt-adaptive`: a 55 x 38 mm pocket around a 14 x 12 mm island
    let island = clip::simplify_even_odd(&[
        rect([10_000, 10_000], [65_000, 48_000]),
        rect([30_000, 23_000], [44_000, 35_000]),
    ]);
    let ellipse = ring(&ellipse.pts.iter().map(|&v| v as f64).collect::<Vec<_>>());
    for (name, region, dia, so, mode, min_gens) in [
        (
            "adaptive ellipse 6 mm",
            vec![ellipse.clone()],
            6.0,
            12.0,
            Mode::Adaptive,
            50,
        ),
        (
            "adaptive star 3 mm",
            vec![star.clone()],
            3.0,
            12.0,
            Mode::Adaptive,
            20,
        ),
        (
            "adaptive island 6 mm",
            island.clone(),
            6.0,
            18.0,
            Mode::Adaptive,
            5,
        ),
        (
            "ellipse 6 mm",
            vec![ellipse.clone()],
            6.0,
            40.0,
            Mode::Plain,
            15,
        ),
        (
            "ellipse 6 mm, 10 %",
            vec![ellipse.clone()],
            6.0,
            10.0,
            Mode::Plain,
            60,
        ),
        ("star 3 mm", vec![star.clone()], 3.0, 40.0, Mode::Plain, 8),
        ("island 6 mm", island.clone(), 6.0, 40.0, Mode::Plain, 3),
        (
            "trochoidal ellipse 6 mm",
            vec![ellipse.clone()],
            6.0,
            40.0,
            Mode::Trochoidal,
            15,
        ),
        (
            "trochoidal ellipse 6 mm, 10 %",
            vec![ellipse],
            6.0,
            10.0,
            Mode::Trochoidal,
            60,
        ),
        (
            "trochoidal star 3 mm",
            vec![star],
            3.0,
            40.0,
            Mode::Trochoidal,
            8,
        ),
        (
            "trochoidal island 6 mm",
            island,
            6.0,
            40.0,
            Mode::Trochoidal,
            3,
        ),
    ] {
        let (worst, gen, gens) = worst_intrusion(&region, dia, so, mode);
        assert!(gens >= min_gens, "{name}: only {gens} generations of rings");
        assert!(
            worst <= 30.0,
            "{name}: generation {gen} comes {:.3} mm closer to the wall than it should",
            worst / S
        );
    }
}

/// The farthest any point of `a` (its vertices and the middles of its edges) lies from the edges of `b`, in integer units.
fn reach(a: &[Path], b: &[Path]) -> f64 {
    let mut worst: f64 = 0.0;
    for p in a {
        for i in 0..p.len() {
            let (u, v) = (p[i], p[(i + 1) % p.len()]);
            for q in [
                [u[0] as f64, u[1] as f64],
                [(u[0] + v[0]) as f64 / 2.0, (u[1] + v[1]) as f64 / 2.0],
            ] {
                let d = b
                    .iter()
                    .flat_map(|r| (0..r.len()).map(move |k| to_seg(q, r[k], r[(k + 1) % r.len()])))
                    .fold(f64::MAX, f64::min);
                worst = worst.max(d);
            }
        }
    }
    worst
}

/// The `pocket_island` snapshot and the `opt-corner-slow` golden: a 70 x 50 mm pocket around a round island, both centred on
/// y = 45. Every generation holds rings that are the mirror images of each other, plain, adaptive and trochoidal, within the
/// 0.03 mm above.
/// (Which ring a lobe is cut after is a near tie between mirror images; `ring_order` settles it by distance, so it can differ.)
#[test]
fn a_symmetric_pocket_gets_symmetric_rings() {
    let circle = crate::shapes::new_circle([55.0, 45.0], 10.0, None);
    let region = clip::simplify_even_odd(&[
        rect([20_000, 20_000], [90_000, 70_000]),
        ring(&circle.pts.iter().map(|&v| v as f64).collect::<Vec<_>>()),
    ]);
    for (mode, so) in [
        (Mode::Plain, 40.0),
        (Mode::Adaptive, 12.0),
        (Mode::Trochoidal, 40.0),
    ] {
        let c = ctx(6.0, so, mode);
        let jobs = mk_jobs_cancel(&c, &region, &region, &[], 3.0, &Cancel::never())
            .expect("not cancelled");
        let gens = jobs
            .iter()
            .filter_map(|j| match j.role {
                Role::PocketRing { gen, .. } => Some(gen + 1),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        assert!(gens >= 3, "{mode:?}: only {gens} generations");
        for g in 0..gens {
            let rings: Vec<Path> = jobs
                .iter()
                .filter(|j| matches!(j.role, Role::PocketRing { gen, .. } if gen == g))
                .map(|j| j.p.clone())
                .collect();
            let mirrored: Vec<Path> = rings
                .iter()
                .map(|p| p.iter().map(|q| [q[0], 90_000 - q[1]]).collect())
                .collect();
            let worst = reach(&rings, &mirrored).max(reach(&mirrored, &rings));
            assert!(
                worst <= 30.0,
                "{mode:?}, generation {g} ({} rings): {:.3} mm from its mirror image",
                rings.len(),
                worst / S
            );
        }
    }
}

#[test]
fn a_descent_is_held_to_the_plunge_feed() {
    // a slope of 3 down over 5: at 1000 mm/min it goes down at 600
    assert_eq!(descent_feed(1000.0, 600.0, 5.0, 3.0), 1000.0);
    assert_eq!(descent_feed(1000.0, 300.0, 5.0, 3.0), 500.0);
    // straight down is a plunge; a gentle slope, a level move and a rise keep the feed
    assert_eq!(descent_feed(1000.0, 300.0, 2.0, 2.0), 300.0);
    assert_eq!(descent_feed(1000.0, 300.0, 5.0, 0.01), 1000.0);
    assert_eq!(descent_feed(1000.0, 300.0, 5.0, 0.0), 1000.0);
    assert_eq!(descent_feed(1000.0, 300.0, 5.0, -3.0), 1000.0);
}
