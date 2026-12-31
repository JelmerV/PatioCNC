//! Independent R5.2 property, boundary, and operational robustness regression tests.
//!
//! Deterministic seeded PRNG (no external dependency), bounded execution, explicit tolerances,
//! and reproducible failure diagnostics naming the exact failing seed.
//!
//! Coverage:
//! - Geometry: transform/inverse round-trips, mirror & winding semantics, bounding-box containment,
//!   translation invariance, degenerate/empty/near-overflow integer coordinates, integer Boolean
//!   identities (`clip`), and hit-test equivalence oracle (`shapes::pick_where`, `parts::pick_feature`).
//! - Project & parser boundaries: save/load round-trips with shared ops/layers/arrays/Parts,
//!   malformed/extreme JSON & duplicate/dangling references, hostile SVG & DXF inputs.
//! - Operational robustness: deterministic repeated execution, pre-cancelled and mid-flight
//!   cancellation without partial output, empty inputs, and cache recovery after rejected inputs.

use patiocnc_core::cleanup;
use patiocnc_core::clip::{self, BoolKind};
use patiocnc_core::dxf;
use patiocnc_core::expand;
use patiocnc_core::ids;
use patiocnc_core::ids::LayerId;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::Points;
use patiocnc_core::model::{
    Clamp, GridArray, Layer, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    Units,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::parts;
use patiocnc_core::sample::{fill_kind, Kind as SampleKind};
use patiocnc_core::shapes::{self, S};
use patiocnc_core::svg;
use patiocnc_core::toolpath::{self, Cache, Cancel, GenError};
use patiocnc_core::{generate, load_project, replay, save_project, verify};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Watchdog for runaway computation in normal (debug, shared-runner) test runs: generous enough that
/// a loaded CI machine never trips it, small enough that an unbounded loop or blow-up fails the test.
/// Latency targets live in the benchmark suite (`examples/bench_r5.rs`, `examples/bench_baseline.rs`).
const RUNAWAY: Duration = Duration::from_secs(30);

/// Deterministic SplitMix64-seeded xorshift PRNG for reproducible property cases.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        let mut r = Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        r
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn f(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }

    fn i(&mut self, a: usize, b: usize) -> usize {
        a + (self.next() % (b - a + 1) as u64) as usize
    }

    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
}

fn signed_area_mm2(l: &LoopData) -> f64 {
    let pts: Vec<[f64; 2]> = shapes::iter_points(l).collect();
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut a = 0.0;
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        a += p[0] * q[1] - q[0] * p[1];
    }
    0.5 * a
}

fn random_star_poly(r: &mut Rng, cx: f64, cy: f64, rx: f64, ry: f64) -> LoopData {
    let n = r.i(4, 14);
    let pts: Vec<[f64; 2]> = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            let rad = r.f(0.4, 1.0);
            [cx + rad * rx * a.cos(), cy + rad * ry * a.sin()]
        })
        .collect();
    shapes::new_poly(&pts, true, None).expect("valid random polygon")
}

// -----------------------------------------------------------------------------
// 1. Geometry properties
// -----------------------------------------------------------------------------

#[test]
fn geometry_transform_inverse_and_translation_invariance() {
    for seed in 0..120u64 {
        let mut r = Rng::new(seed + 10_000);
        let orig = match seed % 4 {
            0 => shapes::new_rect(
                [r.f(-50.0, 50.0), r.f(-50.0, 50.0)],
                [r.f(60.0, 120.0), r.f(60.0, 120.0)],
                r.f(0.0, 4.0),
                None,
            ),
            1 => shapes::new_circle([r.f(-40.0, 80.0), r.f(-40.0, 80.0)], r.f(3.0, 30.0), None),
            2 => {
                let (cx, cy, rx, ry) = (
                    r.f(-30.0, 50.0),
                    r.f(-30.0, 50.0),
                    r.f(5.0, 30.0),
                    r.f(5.0, 30.0),
                );
                random_star_poly(&mut r, cx, cy, rx, ry)
            }
            _ => shapes::new_poly(
                &[
                    [r.f(0.0, 40.0), r.f(0.0, 40.0)],
                    [r.f(45.0, 90.0), r.f(0.0, 40.0)],
                    [r.f(45.0, 90.0), r.f(45.0, 90.0)],
                ],
                false,
                None,
            )
            .expect("open poly"),
        };

        // Bounding-box containment for every vertex.
        let bb = shapes::bbox(&orig).expect("non-empty bbox");
        for pt in shapes::iter_points(&orig) {
            assert!(
                pt[0] >= bb[0] - 1e-12
                    && pt[0] <= bb[2] + 1e-12
                    && pt[1] >= bb[1] - 1e-12
                    && pt[1] <= bb[3] + 1e-12,
                "seed {seed}: point {pt:?} outside bbox {bb:?}"
            );
        }

        // Exact translate(+d) then translate(-d) round-trip.
        let dx = (r.f(-200.0, 200.0) * 1000.0).round() / 1000.0;
        let dy = (r.f(-200.0, 200.0) * 1000.0).round() / 1000.0;
        let mut shifted = orig.clone();
        shapes::translate(&mut shifted, dx, dy);
        let bb_s = shapes::bbox(&shifted).expect("shifted bbox");
        for (got, want) in [
            (bb_s[0], bb[0] + dx),
            (bb_s[1], bb[1] + dy),
            (bb_s[2], bb[2] + dx),
            (bb_s[3], bb[3] + dy),
        ] {
            assert!(
                (got - want).abs() <= 0.002,
                "seed {seed}: bbox translation drift got={got} want={want}"
            );
        }

        // Distance & containment translation invariance.
        let probe = [r.f(-100.0, 150.0), r.f(-100.0, 150.0)];
        let d0 = shapes::dist_to_loop(&orig, probe);
        let d1 = shapes::dist_to_loop(&shifted, [probe[0] + dx, probe[1] + dy]);
        assert!(
            (d0 - d1).abs() <= 0.002,
            "seed {seed}: dist invariance d0={d0} d1={d1}"
        );
        if d0 > 0.05 {
            assert_eq!(
                shapes::point_in_loop(&orig, probe),
                shapes::point_in_loop(&shifted, [probe[0] + dx, probe[1] + dy]),
                "seed {seed}: containment invariance failed for probe {probe:?}"
            );
        }

        shapes::translate(&mut shifted, -dx, -dy);
        assert_eq!(
            shifted.pts, orig.pts,
            "seed {seed}: translate(+d) then translate(-d) must be integer-exact"
        );

        // Rotate(+deg) then rotate(-deg) round-trip within 2x integer quantization (0.002 mm).
        let (cx, cy, deg) = (r.f(-50.0, 100.0), r.f(-50.0, 100.0), r.f(-360.0, 360.0));
        let mut rot = orig.clone();
        shapes::rotate_about(&mut rot, cx, cy, deg);
        shapes::rotate_about(&mut rot, cx, cy, -deg);
        for (a, b) in shapes::iter_points(&orig).zip(shapes::iter_points(&rot)) {
            let err = (a[0] - b[0]).hypot(a[1] - b[1]);
            assert!(
                err <= 0.003,
                "seed {seed}: rotate round-trip error {err:.6} mm (deg={deg})"
            );
        }

        // Part placement to_world / to_local & shape_world / shape_local round-trip.
        let inst = PartInstance {
            id: ObjectId::from_wire(1),
            part: ObjectId::from_wire(1),
            x: r.f(-150.0, 150.0),
            y: r.f(-150.0, 150.0),
            rot_deg: r.f(0.0, 360.0),
            mirror: r.chance(0.5),
            ..PartInstance::default()
        };
        let w = parts::to_world(&inst, probe);
        let back = parts::to_local(&inst, w);
        assert!(
            (back[0] - probe[0]).hypot(back[1] - probe[1]) < 1e-9,
            "seed {seed}: to_world/to_local drift {probe:?} -> {back:?}"
        );

        let mut with_start = orig.clone();
        if with_start.closed() {
            with_start.start = Some(r.f(0.05, 0.95));
        }
        let placed = parts::shape_world(&inst, &with_start);
        let unplaced = parts::shape_local(&inst, &placed);
        assert_eq!(unplaced.pts.len(), with_start.pts.len());
        assert_eq!(unplaced.closed(), with_start.closed());
        for (a, b) in shapes::iter_points(&with_start).zip(shapes::iter_points(&unplaced)) {
            let err = (a[0] - b[0]).hypot(a[1] - b[1]);
            assert!(
                err <= 0.003,
                "seed {seed}: shape_world/shape_local vertex drift {err:.6} mm"
            );
        }
        if let (Some(f0), Some(f1)) = (with_start.start, unplaced.start) {
            if let (Some(p0), Some(p1)) = (
                shapes::point_at_fraction(&with_start, f0),
                shapes::point_at_fraction(&unplaced, f1),
            ) {
                assert!(
                    (p0[0] - p1[0]).hypot(p0[1] - p1[1]) <= 0.02,
                    "seed {seed}: start point drift after round-trip: {p0:?} vs {p1:?}"
                );
            }
        }
    }
}

#[test]
fn geometry_mirror_winding_and_part_placement_semantics() {
    for seed in 0..80u64 {
        let mut r = Rng::new(seed + 20_000);
        let orig = random_star_poly(&mut r, 30.0, 40.0, 18.0, 12.0);
        let area0 = signed_area_mm2(&orig);
        assert!(area0.abs() > 1.0, "seed {seed}: non-degenerate polygon");

        // Single mirror_x preserves signed area sign (vertex order is reversed so climb/conv stays valid).
        let mut mx = orig.clone();
        let axis = r.f(-20.0, 80.0);
        shapes::mirror_x(&mut mx, axis);
        let area_mx = signed_area_mm2(&mx);
        assert!(
            area_mx.signum() == area0.signum() && (area_mx.abs() - area0.abs()).abs() < 0.05,
            "seed {seed}: mirror_x area/winding mismatch: orig={area0} mirrored={area_mx}"
        );

        // Mirroring twice restores vertices within integer rounding (<= 0.002 mm).
        shapes::mirror_x(&mut mx, axis);
        for (a, b) in shapes::iter_points(&orig).zip(shapes::iter_points(&mx)) {
            assert!(
                (a[0] - b[0]).hypot(a[1] - b[1]) <= 0.002,
                "seed {seed}: double mirror_x drift: {a:?} vs {b:?}"
            );
        }

        // Single mirror_y also preserves winding sign and area magnitude.
        let mut my = orig.clone();
        shapes::mirror_y(&mut my, axis);
        let area_my = signed_area_mm2(&my);
        assert!(
            area_my.signum() == area0.signum() && (area_my.abs() - area0.abs()).abs() < 0.05,
            "seed {seed}: mirror_y area/winding mismatch: orig={area0} mirrored={area_my}"
        );

        // Part mirror_placement twice is an exact identity on placement parameters.
        let mut inst = PartInstance {
            id: ObjectId::from_wire(1),
            part: ObjectId::from_wire(1),
            x: r.f(-100.0, 100.0),
            y: r.f(-100.0, 100.0),
            rot_deg: parts::canonical_rot(r.f(0.0, 360.0)),
            mirror: r.chance(0.5),
            ..PartInstance::default()
        };
        let inst0 = inst.clone();
        let lr = r.chance(0.5);
        parts::mirror_placement(&mut inst, lr, axis);
        parts::mirror_placement(&mut inst, lr, axis);
        assert_eq!(inst.mirror, inst0.mirror, "seed {seed}");
        assert!(
            (inst.x - inst0.x).abs() < 1e-9 && (inst.y - inst0.y).abs() < 1e-9,
            "seed {seed}"
        );
        let drot = (inst.rot_deg - inst0.rot_deg).rem_euclid(360.0);
        assert!(
            drot < 1e-6 || (360.0 - drot) < 1e-6,
            "seed {seed}: rot {drot}"
        );
    }
}

#[test]
fn geometry_integer_boolean_identities_and_determinism() {
    let region_area = |ps: &[clip::Path]| -> f64 {
        ps.iter().map(|p| clip::area(p)).sum::<f64>().abs() / (S * S)
    };
    for seed in 0..60u64 {
        let mut r = Rng::new(seed + 30_000);
        let a = shapes::new_rect(
            [r.f(0.0, 40.0), r.f(0.0, 40.0)],
            [r.f(50.0, 90.0), r.f(50.0, 90.0)],
            0.0,
            None,
        )
        .path();
        let b = shapes::new_rect(
            [r.f(20.0, 60.0), r.f(20.0, 60.0)],
            [r.f(70.0, 110.0), r.f(70.0, 110.0)],
            0.0,
            None,
        )
        .path();
        let pa = vec![a];
        let pb = vec![b];

        let u_ab = clip::boolean(BoolKind::Union, &pa, &pb);
        let u_ba = clip::boolean(BoolKind::Union, &pb, &pa);
        let i_ab = clip::boolean(BoolKind::Intersect, &pa, &pb);
        let i_ba = clip::boolean(BoolKind::Intersect, &pb, &pa);
        let d_ab = clip::boolean(BoolKind::Difference, &pa, &pb);

        // Determinism: identical call produces identical integer point vectors.
        assert_eq!(
            u_ab,
            clip::boolean(BoolKind::Union, &pa, &pb),
            "seed {seed}"
        );

        let aa = region_area(&pa);
        let ab = region_area(&pb);
        let au = region_area(&u_ab);
        let ai = region_area(&i_ab);
        let ad = region_area(&d_ab);

        // Commutativity and inclusion-exclusion within 0.05 mm².
        assert!(
            (au - region_area(&u_ba)).abs() < 1e-3,
            "seed {seed}: union commutativity"
        );
        assert!(
            (ai - region_area(&i_ba)).abs() < 1e-3,
            "seed {seed}: intersection commutativity"
        );
        assert!(
            ((au + ai) - (aa + ab)).abs() < 0.05,
            "seed {seed}: inclusion-exclusion failed: U={au} I={ai} A={aa} B={ab}"
        );
        assert!(
            ((ad + ai) - aa).abs() < 0.05,
            "seed {seed}: difference identity failed: D={ad} I={ai} A={aa}"
        );
    }
}

#[test]
fn geometry_degenerate_empty_and_overflow_coordinates_never_panic() {
    let cases: Vec<LoopData> = vec![
        LoopData::default(),
        LoopData {
            c: 1,
            pts: Points::new(vec![1000]),
            ..Default::default()
        }, // odd-length slice
        LoopData {
            c: 1,
            pts: Points::new(vec![1000, 2000]),
            ..Default::default()
        }, // 1 point
        LoopData {
            c: 1,
            pts: Points::new(vec![0, 0, 0, 0, 0, 0]),
            ..Default::default()
        }, // zero-area closed
        LoopData {
            c: 0,
            pts: Points::new(vec![5000, 5000, 5000, 5000]),
            ..Default::default()
        }, // zero-length open
        LoopData {
            c: 1,
            pts: Points::new(vec![
                i64::MAX / 4,
                0,
                i64::MAX / 4,
                i64::MAX / 4,
                0,
                i64::MAX / 4,
            ]),
            ..Default::default()
        },
        LoopData {
            c: 1,
            pts: Points::new(vec![i64::MIN / 4, i64::MIN / 4, 0, i64::MIN / 4, 0, 0]),
            ..Default::default()
        },
    ];
    for (idx, l) in cases.iter().enumerate() {
        let _ = shapes::bbox(l);
        let _ = shapes::iter_points(l).count();
        let _ = shapes::corner_count(l);
        let _ = shapes::dist_to_loop(l, [0.0, 0.0]);
        let _ = shapes::dist_to_loop(l, [f64::NAN, 0.0]);
        let _ = shapes::dist_to_loop(l, [1e200, -1e200]);
        let _ = shapes::point_in_loop(l, [0.0, 0.0]);
        let _ = shapes::point_in_loop(l, [f64::INFINITY, f64::NEG_INFINITY]);
        let _ = shapes::touches_box(l, [-10.0, -10.0, 10.0, 10.0]);
        let _ = shapes::inside_box(l, [-10.0, -10.0, 10.0, 10.0]);
        let _ = shapes::nearest_on_loop(l, [0.0, 0.0]);
        let _ = shapes::point_at_fraction(l, 0.5);
        let _ = shapes::point_at_fraction(l, f64::NAN);
        let _ = shapes::fraction_at(l, [0.0, 0.0]);
        let p = l.path();
        let _ = clip::simplify_even_odd(std::slice::from_ref(&p));
        let _ = clip::offset(std::slice::from_ref(&p), 1000.0, 10.0);
        assert!(idx < 100);
    }
    let _ = shapes::pick(&cases, [0.0, 0.0], 1.0);
    let _ = shapes::pick(&cases, [f64::NAN, 0.0], 1.0);
    let _ = cleanup::clean(
        &cases,
        None,
        cleanup::Options {
            join: true,
            duplicates: true,
            tiny: true,
            tol: 0.05,
        },
    );
}

#[test]
fn hittest_pruning_matches_naive_oracle_on_dense_and_arrayed_parts() {
    let mut r = Rng::new(42_4242);
    let mut loops = Vec::with_capacity(200);
    for i in 0..200usize {
        let x = r.f(0.0, 180.0);
        let y = r.f(0.0, 180.0);
        let w = r.f(2.0, 35.0);
        let h = r.f(2.0, 35.0);
        let mut lp = match i % 3 {
            0 => shapes::new_rect([x, y], [x + w, y + h], 0.0, None),
            1 => shapes::new_circle([x + w / 2.0, y + h / 2.0], w.min(h) / 2.0, None),
            _ => shapes::new_poly(&[[x, y], [x + w, y + h]], false, None).expect("line"),
        };
        lp.id = ObjectId::from_wire((i + 1) as u64);
        loops.push(lp);
    }
    for k in 0..100usize {
        let p = [r.f(-5.0, 210.0), r.f(-5.0, 210.0)];
        let tol = if k % 5 == 0 { 3.5 } else { 0.8 };
        assert_eq!(
            shapes::pick(&loops, p, tol),
            reference::pick(&loops, p, tol),
            "probe {k} at {p:?} tol={tol}"
        );
    }

    // Parts + live-arrayed instances + hidden instances/shapes oracle.
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    let mut outer = shapes::new_rect([-15.0, -10.0], [15.0, 10.0], 2.0, None);
    outer.id = ObjectId::from_wire(101);
    let mut hole = shapes::new_circle([0.0, 0.0], 4.0, None);
    hole.id = ObjectId::from_wire(102);
    let mut hidden = shapes::new_rect([-5.0, -5.0], [5.0, 5.0], 0.0, None);
    hidden.id = ObjectId::from_wire(103);
    hidden.hide = true;
    d.parts.push(PartDef {
        id: ObjectId::from_wire(100),
        name: "Bracket".into(),
        loops: vec![outer, hole, hidden],
        groups: vec![],
        tabs: vec![],
        children: vec![],
        whole: false,
    });
    d.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 2,
        sx: 12.0,
        sy: 12.0,
        mir_col_x: true,
        ..GridArray::default()
    });
    for idx in 0..24usize {
        d.instances.push(PartInstance {
            id: ObjectId::from_wire(200 + idx as u64),
            part: ObjectId::from_wire(100),
            x: 30.0 + (idx % 6) as f64 * 40.0,
            y: 30.0 + (idx / 6) as f64 * 35.0,
            rot_deg: (idx % 8) as f64 * 45.0,
            mirror: idx % 2 == 1,
            hide: idx % 7 == 0,
            lock: false,
            skip: idx % 5 == 0,
            arr: if idx == 0 { Some(1) } else { None },
            name: String::new(),
        });
    }
    let shown = expand::for_display(&d);
    let (expanded_loops, refs): (Vec<_>, Vec<_>) = shown
        .shapes
        .into_iter()
        .filter(|s| s.source.instance.is_some())
        .map(|s| (s.geometry, s.source))
        .unzip();

    for k in 0..80usize {
        let p = [r.f(0.0, 260.0), r.f(0.0, 180.0)];
        let tol = 1.2;
        let expected = reference::pick(&expanded_loops, p, tol).and_then(|hit| {
            let rf = &refs[hit];
            Some((rf.shape.get(), rf.instance?.get()))
        });
        assert_eq!(
            pick_feature_wire(&d, p, tol),
            expected,
            "part probe {k} at {p:?}"
        );
    }
}

// -----------------------------------------------------------------------------
// 2. Project, parser, and hostile boundary tests
// -----------------------------------------------------------------------------

#[test]
fn project_save_load_roundtrip_preserves_complex_data_and_gcode() {
    let mut pf = shapes::blank_project();
    pf.name = "R5 roundtrip".into();
    let d = &mut pf.data;
    d.stock.w = 240.0;
    d.stock.h = 160.0;
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    d.machine = Some(Machine {
        id: "m1".into(),
        name: "Test".into(),
        post: Some("builtin:grbl".into()),
        x: 300.0,
        y: 200.0,
        z: 60.0,
        safe: Some(5.0),
        ..Machine::default()
    });
    d.layers.push(Layer {
        id: LayerId::from_wire(2),
        name: "Pockets".into(),
        color: "#2266cc".into(),
        hidden: false,
        locked: false,
    });
    d.clamps.push(Clamp {
        x: 200.0,
        y: 120.0,
        w: 20.0,
        h: 15.0,
        height: 18.0,
    });
    d.loops.clear();
    let tool = d.tools[0].id.clone();
    let mut p1 = shapes::default_op_params(&tool);
    p1.kind = OpKind::Outside;
    p1.depth = 4.0;
    let mut p2 = shapes::default_op_params(&tool);
    p2.kind = OpKind::Pocket;
    p2.depth = 3.0;
    p2.layers = vec![LayerId::from_wire(2)];
    d.ops.push(Operation {
        name: "Cut".into(),
        id: OperationId::from_wire(1).unwrap(),
        p: p1,
    });
    d.ops.push(Operation {
        name: "Clear".into(),
        id: OperationId::from_wire(2).unwrap(),
        p: p2,
    });

    // Shared shape in both op 1 and op 2, plus a live array shape on layer 2, plus a Part instance.
    let mut shared = shapes::new_rect([15.0, 15.0], [55.0, 55.0], 3.0, OperationId::from_wire(1));
    shared.id = ObjectId::from_wire(10);
    shared.add_operation(OperationId::from_wire(2).unwrap());
    d.loops.push(shared);

    let mut arrayed = shapes::new_circle([80.0, 35.0], 8.0, None);
    arrayed.id = ObjectId::from_wire(11);
    arrayed.lay = Some(LayerId::from_wire(2));
    arrayed.arr = Some(1);
    d.loops.push(arrayed);
    d.arrays.push(GridArray {
        id: 1,
        cols: 2,
        rows: 2,
        sx: 6.0,
        sy: 6.0,
        ..GridArray::default()
    });

    let mut part_rect =
        shapes::new_rect([-10.0, -10.0], [10.0, 10.0], 0.0, OperationId::from_wire(1));
    part_rect.id = ObjectId::from_wire(101);
    d.parts.push(PartDef {
        id: ObjectId::from_wire(100),
        name: "Tile".into(),
        loops: vec![part_rect],
        groups: vec![],
        tabs: vec![],
        children: vec![],
        whole: false,
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(200),
        part: ObjectId::from_wire(100),
        x: 160.0,
        y: 50.0,
        rot_deg: 45.0,
        mirror: true,
        ..PartInstance::default()
    });

    let out1 = generate(&pf.data, Units::Metric).expect("initial generate");
    let saved = save_project(&pf).expect("save project");
    let loaded = load_project(&saved).expect("load project");

    assert_eq!(loaded.name, pf.name);
    assert_eq!(loaded.data.loops.len(), pf.data.loops.len());
    assert_eq!(loaded.data.ops.len(), pf.data.ops.len());
    assert_eq!(loaded.data.layers.len(), pf.data.layers.len());
    assert_eq!(loaded.data.arrays.len(), pf.data.arrays.len());
    assert_eq!(loaded.data.parts.len(), pf.data.parts.len());
    assert_eq!(loaded.data.instances.len(), pf.data.instances.len());
    assert_eq!(loaded.data.clamps.len(), pf.data.clamps.len());
    assert_eq!(
        loaded.data.loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap()),
        "shared ops preserved"
    );

    let out2 = generate(&loaded.data, Units::Metric).expect("reloaded generate");
    assert_eq!(
        out1.lines, out2.lines,
        "save/load round-trip must preserve exact G-code"
    );
    let tr = verify::trace(&out2.lines);
    assert!(
        tr.hazards.is_empty(),
        "unexpected hazards: {:?}",
        tr.hazards
    );
}

#[test]
fn malformed_json_and_duplicate_or_dangling_references_fail_safely() {
    // Malformed payloads must return Err cleanly, never panic.
    for bad in [
        "",
        "{",
        "null",
        "[]",
        r#"{"data": "not-an-object"}"#,
        r#"{"data": {"stock": {"w": "wide"}}}"#,
        r#"{"data": {"loops": [{"pts": [1e999]}]}}"#,
    ] {
        assert!(
            load_project(bad).is_err(),
            "expected Err for malformed payload: {bad:?}"
        );
    }

    // Duplicate IDs + dangling operation/layer/part/array references must normalize without panicking.
    let mut d = shapes::blank_project().data;
    d.machine = Some(Machine {
        post: Some("builtin:grbl".into()),
        ..Machine::default()
    });
    let mut a = shapes::new_rect([10.0, 10.0], [30.0, 30.0], 0.0, OperationId::from_wire(999));
    a.id = ObjectId::from_wire(7);
    a.lay = Some(LayerId::from_wire(999));
    a.arr = Some(888);
    let mut b = shapes::new_rect([40.0, 10.0], [60.0, 30.0], 0.0, None);
    b.id = ObjectId::from_wire(7); // duplicate ID!
    d.loops = vec![a, b];
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(7), // collides with shape id AND points to missing Part 555!
        part: ObjectId::from_wire(555),
        ..PartInstance::default()
    });
    ids::normalize(&mut d);
    let all = ids::all_ids(&d);
    let unique: patiocnc_core::selection::Selection = all.iter().copied().collect();
    assert_eq!(
        all.len(),
        unique.len(),
        "ids::normalize must eliminate all duplicate IDs"
    );

    let exp = expand::for_cutting(&d);
    assert!(exp.data.loops.iter().all(|l| l.id > ObjectId::NONE));
    let _ = generate(&d, Units::Metric); // ok or clean Err, never panic
}

#[test]
fn hostile_svg_and_dxf_inputs_stay_bounded_and_never_panic() {
    let hostile_svgs: &[&[u8]] = &[
        b"",
        b"not xml at all",
        b"<svg><path d=\"M 0 0 L 1e309 1e309 Z\"/></svg>",
        b"<svg width=\"100mm\" height=\"100mm\"><path d=\"M NaN NaN C 1 2 3 4 5 6 Z\"/></svg>",
        b"<svg width=\"0\" height=\"0\"><rect width=\"-5\" height=\"-5\"/></svg>",
        b"<svg viewBox=\"0 0 100 100\"><g transform=\"matrix(1e200,0,0,1e200,0,0)\"><rect width=\"10\" height=\"10\"/></g></svg>",
    ];
    for (i, data) in hostile_svgs.iter().enumerate() {
        let t0 = Instant::now();
        if let Ok(imp) = svg::import(data) {
            assert!(
                imp.width_mm.is_finite() && imp.height_mm.is_finite(),
                "svg {i}"
            );
        }
        assert!(
            t0.elapsed() < RUNAWAY,
            "svg {i} ran away ({:?})",
            t0.elapsed()
        );
    }

    // Cyclic DXF INSERT blocks, binary DXF rejection, huge bulges/splines, truncated records.
    let cyclic_dxf = concat!(
        "0\nSECTION\n2\nBLOCKS\n",
        "0\nBLOCK\n2\nA\n10\n0\n20\n0\n",
        "0\nINSERT\n2\nB\n10\n1\n20\n1\n",
        "0\nENDBLK\n",
        "0\nBLOCK\n2\nB\n10\n0\n20\n0\n",
        "0\nINSERT\n2\nA\n10\n1\n20\n1\n",
        "0\nLINE\n10\n0\n20\n0\n11\n10\n21\n0\n",
        "0\nENDBLK\n",
        "0\nENDSEC\n",
        "0\nSECTION\n2\nENTITIES\n",
        "0\nINSERT\n2\nA\n10\n0\n20\n0\n",
        "0\nLWPOLYLINE\n70\n1\n10\n0\n20\n0\n42\n1e300\n10\n10\n20\n0\n42\n-1e300\n",
        "0\nSPLINE\n71\n99\n10\n0\n20\n0\n10\n10\n20\n10\n40\n0\n40\n1\n",
        "0\nENDSEC\n0\nEOF\n",
    );
    let hostile_dxfs: &[&[u8]] = &[
        b"",
        b"AutoCAD Binary DXF\r\n\x1a\x00garbage",
        b"not-an-int\nvalue\n",
        b"0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n",
        cyclic_dxf.as_bytes(),
    ];
    for (i, data) in hostile_dxfs.iter().enumerate() {
        let t0 = Instant::now();
        if let Ok(imp) = dxf::import(data) {
            assert!(
                imp.width_mm.is_finite() && imp.height_mm.is_finite(),
                "dxf {i}"
            );
        }
        assert!(
            t0.elapsed() < RUNAWAY,
            "dxf {i} ran away ({:?})",
            t0.elapsed()
        );
    }
}

// -----------------------------------------------------------------------------
// 3. Operational robustness: determinism, empty inputs, cancellation & recovery
// -----------------------------------------------------------------------------

fn sample_with_machine(kind: SampleKind) -> ProjectData {
    let mut pf = shapes::blank_project();
    pf.data.job.safe = 5.0;
    pf.data.machine = Some(Machine {
        id: "m".into(),
        name: "Test".into(),
        post: Some("builtin:grbl".into()),
        x: 300.0,
        y: 200.0,
        z: 60.0,
        safe: Some(5.0),
        ..Machine::default()
    });
    fill_kind(&mut pf.data, false, kind).expect("fill sample");
    pf.data
}

#[test]
fn operational_cancellation_never_publishes_partial_output() {
    let data = Arc::new(sample_with_machine(SampleKind::ShapedRelief));

    // Pre-cancelled token must fail immediately with Cancelled and never emit partial G-code.
    let pre = Cancel::new();
    pre.cancel();
    let cache = Cache::new();
    let t0 = Instant::now();
    let res = toolpath::generate_cached(&data, Units::Metric, &cache, &pre);
    assert!(
        matches!(res, Err(GenError::Cancelled)),
        "expected Cancelled, got {res:?}"
    );
    // a pre-cancelled run must stop at its first check, not finish the job: bounded by the watchdog
    // only (its latency is measured by `bench_baseline`'s cancellation scenario)
    assert!(
        t0.elapsed() < RUNAWAY,
        "pre-cancel ran away ({:?})",
        t0.elapsed()
    );

    // Mid-flight cancellation on worker thread.
    let cancel = Cancel::new();
    let w_cancel = cancel.clone();
    let w_data = Arc::clone(&data);
    let handle = std::thread::spawn(move || {
        let c = Cache::new();
        toolpath::generate_cached(&w_data, Units::Metric, &c, &w_cancel)
    });
    std::thread::sleep(Duration::from_millis(5));
    let t_sig = Instant::now();
    cancel.cancel();
    match handle.join().expect("worker did not panic") {
        Err(GenError::Cancelled) => {
            assert!(
                t_sig.elapsed() < RUNAWAY,
                "mid-flight cancellation ran away ({:?})",
                t_sig.elapsed()
            );
        }
        Ok(out) => {
            // If it completed before the cancel signal arrived, it must be a complete, valid program.
            assert!(verify::trace(&out.lines).hazards.is_empty());
        }
        Err(other) => panic!("unexpected error during cancellation: {other:?}"),
    }
}

#[test]
fn operational_empty_inputs_and_recovery_after_rejected_input() {
    // 1. Empty project with an operation but no shapes produces controlled output (no panic, no NaN).
    let mut empty = shapes::blank_project().data;
    empty.loops.clear();
    empty.machine = Some(Machine {
        post: Some("builtin:grbl".into()),
        ..Machine::default()
    });
    let tool = empty.tools[0].id.clone();
    empty.ops.push(Operation {
        name: "Empty op".into(),
        id: OperationId::from_wire(1).unwrap(),
        p: shapes::default_op_params(&tool),
    });
    if let Ok(out) = generate(&empty, Units::Metric) {
        assert!(out.time_min.is_finite() && out.cut_len_mm.is_finite());
        let rp = replay::replay(&out.lines, &empty);
        assert!(rp.moves.iter().all(|m| m.dt.is_finite()));
    }

    // 2. Shared cache recovers cleanly after a rejected invalid project and produces identical output.
    let valid = sample_with_machine(SampleKind::NamePlate);
    let mut bad = valid.clone();
    bad.tools[0].dia = 1e300; // absurd tool diameter -> must fail closed

    let cache = Cache::new();
    let never = Cancel::never();
    let baseline = toolpath::generate_cached(&valid, Units::Metric, &Cache::new(), &never)
        .expect("baseline valid generate");

    assert!(
        toolpath::generate_cached(&bad, Units::Metric, &cache, &never).is_err(),
        "invalid tool diameter must be rejected"
    );

    let after_cold = toolpath::generate_cached(&valid, Units::Metric, &cache, &never)
        .expect("cache recovers cleanly after rejected input");
    let after_warm = toolpath::generate_cached(&valid, Units::Metric, &cache, &never)
        .expect("warm cached generate after recovery");

    assert_eq!(
        after_cold.lines, baseline.lines,
        "post-rejection cold output matches baseline"
    );
    assert_eq!(
        after_warm.lines, baseline.lines,
        "post-rejection warm output matches baseline"
    );
}

#[test]
fn resource_budgets_cap_grid_arrays_and_number_expressions() {
    // 1. Live grid array cell count is strictly bounded by arrays::MAX_CELLS even for hostile dimensions.
    let huge = GridArray {
        id: 1,
        cols: u32::MAX,
        rows: u32::MAX,
        sx: 10.0,
        sy: 10.0,
        ..GridArray::default()
    };
    assert_eq!(huge.cell_count(), patiocnc_core::arrays::MAX_CELLS);
    let cells = patiocnc_core::arrays::cells(&huge, [0.0, 0.0, 10.0, 10.0]);
    assert_eq!(cells.len(), patiocnc_core::arrays::MAX_CELLS - 1);

    // 2. Number expression parser enforces length (>4096), depth (>=64), and finiteness budgets without panicking.
    let deep = format!("{}1{}", "(".repeat(80), ")".repeat(80));
    let long = "1+".repeat(2500) + "1";
    for bad in [
        deep.as_str(),
        long.as_str(),
        "1/0",
        "1e308*1e308",
        "0/0",
        "",
    ] {
        assert!(
            patiocnc_core::number::evaluate(bad).is_none(),
            "hostile expression must return None: len={}",
            bad.len()
        );
    }
    assert_eq!(patiocnc_core::number::evaluate("(80-2*6)/2"), Some(34.0));
}

// -----------------------------------------------------------------------------
// Test-only reference geometry: verbatim copies of the pre-R5 (allocating) query functions from
// `src/shapes/query.rs` at `4230f55`, so a regression in the optimized code cannot also change the
// oracle it is compared against.
// -----------------------------------------------------------------------------

mod reference {
    use patiocnc_core::model::LoopData;
    use patiocnc_core::shapes::S;

    pub fn points(l: &LoopData) -> Vec<[f64; 2]> {
        l.pts
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
            .collect()
    }

    pub fn bbox(l: &LoopData) -> Option<[f64; 4]> {
        if l.pts.len() < 2 {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for c in l.pts.as_chunks::<2>().0 {
            x0 = x0.min(c[0]);
            x1 = x1.max(c[0]);
            y0 = y0.min(c[1]);
            y1 = y1.max(c[1]);
        }
        Some([x0 as f64 / S, y0 as f64 / S, x1 as f64 / S, y1 as f64 / S])
    }

    fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let t = if l2 < 1e-18 {
            0.0
        } else {
            (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
        };
        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
    }

    pub fn dist_to_loop(l: &LoopData, p: [f64; 2]) -> f64 {
        let v = points(l);
        if v.is_empty() {
            return f64::INFINITY;
        }
        if v.len() == 1 {
            return (p[0] - v[0][0]).hypot(p[1] - v[0][1]);
        }
        let mut d = f64::INFINITY;
        for w in v.windows(2) {
            d = d.min(seg_dist(p, w[0], w[1]));
        }
        if l.closed() {
            d = d.min(seg_dist(p, v[v.len() - 1], v[0]));
        }
        d
    }

    fn ring_mm(l: &LoopData) -> Vec<[f64; 2]> {
        let mut v = points(l);
        if let Some(&f) = v.first() {
            v.push(f);
        }
        v
    }

    pub fn point_at_fraction(l: &LoopData, f: f64) -> Option<[f64; 2]> {
        if !l.closed() || l.pt.is_some() || l.pts.len() < 6 || !f.is_finite() {
            return None;
        }
        let ring = ring_mm(l);
        let total: f64 = ring
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        if total <= 0.0 {
            return None;
        }
        let mut left = f.rem_euclid(1.0) * total;
        for w in ring.windows(2) {
            let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            if left <= len && len > 0.0 {
                let t = left / len;
                return Some([
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]);
            }
            left -= len;
        }
        ring.last().copied()
    }

    pub fn fraction_at(l: &LoopData, p: [f64; 2]) -> Option<(f64, [f64; 2])> {
        if !l.closed() || l.pt.is_some() || l.pts.len() < 6 {
            return None;
        }
        let ring = ring_mm(l);
        let total: f64 = ring
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        if total <= 0.0 {
            return None;
        }
        let (mut best, mut along, mut walked) = ((f64::INFINITY, 0.0, ring[0]), 0.0, 0.0);
        for w in ring.windows(2) {
            let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 0.0 {
                (((p[0] - w[0][0]) * dx + (p[1] - w[0][1]) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = [w[0][0] + dx * t, w[0][1] + dy * t];
            let d = (p[0] - q[0]).hypot(p[1] - q[1]);
            if d < best.0 {
                best = (d, walked + t * len2.sqrt(), q);
                along = best.1;
            }
            walked += len2.sqrt();
        }
        Some(((along / total).rem_euclid(1.0), best.2))
    }

    pub fn point_in_loop(l: &LoopData, p: [f64; 2]) -> bool {
        if !l.closed() {
            return false;
        }
        let v = points(l);
        let mut inside = false;
        let mut j = v.len().wrapping_sub(1);
        for i in 0..v.len() {
            let (a, b) = (v[i], v[j]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// The outline only: a box wholly inside a closed shape touches nothing.
    pub fn touches_box(l: &LoopData, r: [f64; 4]) -> bool {
        let Some(b) = bbox(l) else { return false };
        if b[2] < r[0] || b[0] > r[2] || b[3] < r[1] || b[1] > r[3] {
            return false;
        }
        let pts = points(l);
        if pts
            .iter()
            .any(|p| p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3])
        {
            return true;
        }
        let n = if l.closed() {
            pts.len()
        } else {
            pts.len().saturating_sub(1)
        };
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
            let mut hit = true;
            for axis in 0..2 {
                let d = b[axis] - a[axis];
                if d.abs() < 1e-12 {
                    if a[axis] < r[axis] || a[axis] > r[axis + 2] {
                        hit = false;
                        break;
                    }
                } else {
                    let (u, v) = ((r[axis] - a[axis]) / d, (r[axis + 2] - a[axis]) / d);
                    t0 = t0.max(u.min(v));
                    t1 = t1.min(u.max(v));
                    if t0 > t1 {
                        hit = false;
                        break;
                    }
                }
            }
            if hit {
                return true;
            }
        }
        false
    }

    pub fn nearest_on_loop(l: &LoopData, p: [f64; 2]) -> Option<([f64; 2], f64, [f64; 2])> {
        let pts = points(l);
        if pts.len() < 2 {
            return None;
        }
        let n = if l.closed() { pts.len() } else { pts.len() - 1 };
        let mut best: Option<([f64; 2], f64, [f64; 2])> = None;
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            if l2 < 1e-18 {
                continue;
            }
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
            let q = [a[0] + t * dx, a[1] + t * dy];
            let d = (p[0] - q[0]).hypot(p[1] - q[1]);
            if best.is_none_or(|bb| d < bb.1) {
                let len = l2.sqrt();
                best = Some((q, d, [dx / len, dy / len]));
            }
        }
        best
    }

    /// The nearest outline within `tol`, the first of equal ones, unpruned. The inside of a closed shape picks nothing (G7 in
    /// docs/plans/groups-and-layers.md).
    pub fn pick(loops: &[LoopData], p: [f64; 2], tol: f64) -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for (i, l) in loops.iter().enumerate() {
            let d = dist_to_loop(l, p);
            if d <= tol && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }
}

// -----------------------------------------------------------------------------
// 4. Numerical equivalence of the zero-allocation queries against the pre-R5 reference
// -----------------------------------------------------------------------------

fn raw_loop(pts: &[[i64; 2]], closed: bool) -> LoopData {
    LoopData {
        pts: Points::new(pts.iter().flat_map(|p| [p[0], p[1]]).collect()),
        c: u8::from(closed),
        ..LoopData::default()
    }
}

/// A deterministic adversarial corpus: random polygons of both windings, open polylines, repeated
/// vertices, zero-length closing edges, collinear runs, single points and two-point "closed" loops,
/// all-coincident loops, and shapes at large finite coordinates.
fn adversarial_corpus(r: &mut Rng) -> Vec<LoopData> {
    let mut out = Vec::new();
    for k in 0..60 {
        let scale = match k % 6 {
            0 => 1.0,
            1 => 1_000.0,
            2 => 1e6,
            3 => 1e9, // 1e9 mm = 1e12 integer units, far beyond any machine but still exact in f64
            _ => 100.0,
        };
        let (cx, cy) = (r.f(-scale, scale), r.f(-scale, scale));
        let n = r.i(1, 12);
        let mut pts: Vec<[i64; 2]> = (0..n)
            .map(|_| {
                [
                    ((cx + r.f(-1.0, 1.0) * scale * 0.1) * S).round() as i64,
                    ((cy + r.f(-1.0, 1.0) * scale * 0.1) * S).round() as i64,
                ]
            })
            .collect();
        if r.chance(0.4) && !pts.is_empty() {
            let at = r.i(0, pts.len() - 1);
            pts.insert(at, pts[at]); // repeated vertex: a zero-length segment
        }
        if r.chance(0.2) && !pts.is_empty() {
            pts.push(pts[0]); // explicit closing vertex: a zero-length closing edge
        }
        if r.chance(0.2) {
            pts.reverse(); // other winding
        }
        out.push(raw_loop(&pts, r.chance(0.6)));
    }
    let star = random_star_poly(r, 40.0, -20.0, 25.0, 15.0);
    let mut rev = star.clone();
    shapes::mirror_x(&mut rev, 40.0);
    out.push(star);
    out.push(rev);
    out.push(shapes::new_circle([5.0, 5.0], 3.0, None));
    out.push(shapes::new_rect([-10.0, -10.0], [10.0, 10.0], 2.5, None));
    out.push(raw_loop(&[], true));
    out.push(raw_loop(&[[1000, 1000]], true));
    out.push(raw_loop(&[[0, 0], [10_000, 0]], true));
    out.push(raw_loop(&[[0, 0], [0, 0], [0, 0]], true));
    out.push(raw_loop(
        &[[0, 0], [5_000, 0], [10_000, 0], [20_000, 0]],
        true,
    )); // collinear, zero area
    out.push(raw_loop(
        &[[0, 0], [10_000, 0], [10_000, 10_000], [0, 10_000]],
        false,
    ));
    out.push(raw_loop(
        &[
            [-4_000_000_000_000, -4_000_000_000_000],
            [4_000_000_000_000, -4_000_000_000_000],
            [0, 4_000_000_000_000],
        ],
        true,
    ));
    out
}

/// Probes around one shape: every vertex, segment midpoints, points pushed off each segment along its
/// normal, near-ties between two segments (bisectors), and random points in and around the bbox.
fn probes_for(r: &mut Rng, l: &LoopData) -> Vec<[f64; 2]> {
    let v = reference::points(l);
    let mut ps = Vec::new();
    let b = reference::bbox(l).unwrap_or([-1.0, -1.0, 1.0, 1.0]);
    let span = (b[2] - b[0]).max(b[3] - b[1]).max(1.0);
    for i in 0..v.len() {
        let a = v[i];
        let c = v[(i + 1) % v.len()];
        ps.push(a);
        let mid = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0];
        ps.push(mid);
        let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
        let len = dx.hypot(dy);
        if len > 0.0 {
            for off in [1e-9, 1e-3, 0.5, span * 0.01] {
                ps.push([mid[0] - dy / len * off, mid[1] + dx / len * off]);
                ps.push([mid[0] + dy / len * off, mid[1] - dx / len * off]);
            }
            // equidistant from the two ends of the segment, far off: a near-tie between neighbours
            ps.push([mid[0] - dy / len * span, mid[1] + dx / len * span]);
        }
    }
    for _ in 0..12 {
        ps.push([
            r.f(b[0] - span * 0.2, b[2] + span * 0.2),
            r.f(b[1] - span * 0.2, b[3] + span * 0.2),
        ]);
    }
    ps
}

#[test]
fn geometry_queries_match_pre_r5_reference_on_adversarial_corpus() {
    let mut r = Rng::new(0x5EED_0005);
    let corpus = adversarial_corpus(&mut r);
    let mut checked = 0usize;
    for (li, l) in corpus.iter().enumerate() {
        let probes = probes_for(&mut r, l);
        for (pi, &p) in probes.iter().enumerate() {
            let ctx = format!(
                "loop {li} (closed={}, n={}) probe {pi} {p:?}",
                l.closed(),
                l.pts.len() / 2
            );
            // distance: bit-identical, including near-equal segments (`MinHypot` in `query.rs`)
            let (want, got) = (reference::dist_to_loop(l, p), shapes::dist_to_loop(l, p));
            assert_eq!(
                want.to_bits(),
                got.to_bits(),
                "dist_to_loop {ctx}: ref {want:e} got {got:e}"
            );
            assert_eq!(
                reference::point_in_loop(l, p),
                shapes::point_in_loop(l, p),
                "point_in_loop {ctx}"
            );
            // nearest point, distance and tangent: the same segment wins (first of equal distances)
            let bits = |n: Option<([f64; 2], f64, [f64; 2])>| {
                n.map(|(q, d, t)| (q.map(f64::to_bits), d.to_bits(), t.map(f64::to_bits)))
            };
            assert_eq!(
                bits(reference::nearest_on_loop(l, p)),
                bits(shapes::nearest_on_loop(l, p)),
                "nearest_on_loop {ctx}"
            );
            assert_eq!(
                reference::fraction_at(l, p),
                shapes::fraction_at(l, p),
                "fraction_at {ctx}"
            );
            let half = (pi % 7) as f64 * 0.3 + 1e-6;
            let rbox = [p[0] - half, p[1] - half, p[0] + half, p[1] + half];
            assert_eq!(
                reference::touches_box(l, rbox),
                shapes::touches_box(l, rbox),
                "touches_box {ctx}"
            );
            checked += 1;
        }
        for f in [
            0.0,
            1e-12,
            0.1,
            0.25,
            0.5,
            0.75,
            0.999_999_999,
            1.0,
            -0.3,
            7.25,
            f64::NAN,
            f64::INFINITY,
        ] {
            let (want, got) = (
                reference::point_at_fraction(l, f),
                shapes::point_at_fraction(l, f),
            );
            assert_eq!(
                want.map(|q| q.map(f64::to_bits)),
                got.map(|q| q.map(f64::to_bits)),
                "point_at_fraction loop {li} f={f}"
            );
        }
    }
    assert!(checked > 2_000, "only {checked} probes");
}

#[test]
fn shapes_pick_matches_pre_r5_reference_on_ties_and_tolerance_boundaries() {
    let mut r = Rng::new(0x5EED_0006);
    let base = random_star_poly(&mut r, 50.0, 50.0, 20.0, 12.0);
    let mut loops = vec![
        base.clone(),
        base.clone(), // exact duplicate: ties must go to the first
        shapes::new_rect([30.0, 30.0], [70.0, 70.0], 0.0, None),
        shapes::new_rect([30.0, 30.0], [70.0, 70.0], 0.0, None), // the same again
        shapes::new_circle([50.0, 50.0], 3.0, None),
        shapes::new_poly(&[[0.0, 0.0], [100.0, 0.0]], false, None).expect("line"),
        shapes::new_poly(&[[0.0, 0.001], [100.0, 0.001]], false, None).expect("line one unit up"),
    ];
    let mut shifted = base.clone();
    for v in shifted.pts.moving().iter_mut().step_by(2) {
        *v += 1; // one integer unit (1 µm) to the right: near-equal distances everywhere
    }
    loops.push(shifted);
    loops.extend(adversarial_corpus(&mut r).into_iter().take(20));

    let mut probes: Vec<[f64; 2]> = Vec::new();
    for l in &loops {
        probes.extend(probes_for(&mut r, l).into_iter().step_by(3));
    }
    probes.extend([
        [50.0, 0.0005],
        [50.0, 0.0005 + 1e-12],
        [30.0, 50.0],
        [50.0, 50.0],
        [0.0, 0.0],
    ]);
    let mut hits = 0;
    for (k, &p) in probes.iter().enumerate() {
        for tol in [0.0, 1e-9, 0.25, 1.2, 25.0] {
            let want = reference::pick(&loops, p, tol);
            assert_eq!(
                shapes::pick(&loops, p, tol),
                want,
                "probe {k} {p:?} tol={tol}"
            );
            hits += usize::from(want.is_some());
        }
        // exactly at, and one ulp inside/outside, the reference distance of every shape
        for (i, l) in loops.iter().enumerate().take(8) {
            let d = reference::dist_to_loop(l, p);
            if !d.is_finite() {
                continue;
            }
            for tol in [d, d.next_down(), d.next_up()] {
                assert_eq!(
                    shapes::pick(&loops, p, tol),
                    reference::pick(&loops, p, tol),
                    "boundary probe {k} {p:?} shape {i} tol={tol:e}"
                );
            }
        }
    }
    assert!(
        hits > 100,
        "too few hits ({hits}) for a meaningful comparison"
    );
    // the documented behaviour: exact duplicates resolve to the first, and an inside is not a hit
    assert_eq!(
        shapes::pick(&loops, reference::points(&base)[0], 0.5),
        Some(0)
    );
    assert_eq!(shapes::pick(&loops, [30.0, 31.0], 0.1), Some(2));
    assert_eq!(shapes::pick(&loops[2..4], [31.0, 31.0], 0.1), None);
    // a non-finite probe never picks (the pre-R5 code could only pick one with an infinite tolerance)
    assert_eq!(shapes::pick(&loops, [f64::NAN, 1.0], 1.0), None);
    assert_eq!(shapes::pick(&loops, [f64::INFINITY, 1.0], 1.0), None);
}

// -----------------------------------------------------------------------------
// 5. Parts hit-testing against the pre-R5 `expand::for_display` reference
// -----------------------------------------------------------------------------

/// `parts::pick_feature` as wire ids, to compare with the reference picker and literal fixture ids.
fn pick_feature_wire(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<(u64, u64)> {
    parts::pick_feature(d, p, tol).map(|(shape, inst)| (shape.get(), inst.get()))
}

/// The pre-R5 `parts::pick_feature`: pick on what the canvas draws (`expand::for_display`), with the
/// reference (unpruned, allocating) geometry.
fn reference_pick_feature(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<(u64, u64)> {
    if d.instances.is_empty() {
        return None;
    }
    let shown = expand::for_display(d);
    let (loops, refs): (Vec<_>, Vec<_>) = shown
        .shapes
        .into_iter()
        .filter(|s| s.source.instance.is_some())
        .map(|s| (s.geometry, s.source))
        .unzip();
    let hit = reference::pick(&loops, p, tol)?;
    let r = &refs[hit];
    Some((r.shape.get(), r.instance?.get()))
}

/// The pre-R5 `parts::shape_world` (per-point `to_world`, allocating reversal).
fn reference_shape_world(inst: &PartInstance, l: &LoopData) -> LoopData {
    let mut o = l.clone();
    for c in o.pts.moving().as_chunks_mut::<2>().0 {
        let w = parts::to_world(inst, [c[0] as f64 / S, c[1] as f64 / S]);
        c[0] = (w[0] * S).round() as i64;
        c[1] = (w[1] * S).round() as i64;
    }
    if inst.mirror && o.closed() && o.pts.len() / 2 > 2 {
        let mut v: Vec<[i64; 2]> = o
            .pts
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| [c[0], c[1]])
            .collect();
        v.reverse();
        o.pts = Points::new(v.into_iter().flatten().collect());
    }
    o
}

fn inst(id: u64, part: u64, x: f64, y: f64, rot_deg: f64, mirror: bool) -> PartInstance {
    PartInstance {
        id: ObjectId::from_wire(id),
        part: ObjectId::from_wire(part),
        x,
        y,
        rot_deg,
        mirror,
        hide: false,
        lock: false,
        skip: false,
        arr: None,
        name: String::new(),
    }
}

/// A Part of an asymmetric outline (so mirrored and rotated copies are distinguishable), a hole, an
/// open slot line, a hidden shape and a shape on a hidden layer.
fn bracket_part(part_id: u64, first_shape: u64) -> PartDef {
    let mut outer = shapes::new_poly(
        &[
            [-15.0, -10.0],
            [15.0, -10.0],
            [15.0, 2.0],
            [5.0, 10.0],
            [-15.0, 10.0],
        ],
        true,
        None,
    )
    .expect("outline");
    outer.id = ObjectId::from_wire(first_shape);
    let mut hole = shapes::new_circle([-6.0, 0.0], 3.0, None);
    hole.id = ObjectId::from_wire(first_shape + 1);
    let mut slot = shapes::new_poly(&[[2.0, -6.0], [10.0, -6.0]], false, None).expect("slot");
    slot.id = ObjectId::from_wire(first_shape + 2);
    let mut hidden = shapes::new_rect([4.0, -2.0], [9.0, 2.0], 0.0, None);
    hidden.id = ObjectId::from_wire(first_shape + 3);
    hidden.hide = true;
    let mut on_hidden_layer = shapes::new_rect([-12.0, 5.0], [-8.0, 8.0], 0.0, None);
    on_hidden_layer.id = ObjectId::from_wire(first_shape + 4);
    on_hidden_layer.lay = Some(LayerId::from_wire(7));
    PartDef {
        id: ObjectId::from_wire(part_id),
        name: format!("Bracket {part_id}"),
        loops: vec![outer, hole, slot, hidden, on_hidden_layer],
        groups: vec![],
        tabs: vec![],
        children: vec![],
        whole: false,
    }
}

fn parts_project() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.layers.clear();
    d.layers.push(Layer {
        id: LayerId::FIRST,
        name: "Default".into(),
        color: String::new(),
        hidden: false,
        locked: false,
    });
    d.layers.push(Layer {
        id: LayerId::from_wire(7),
        name: "Hidden".into(),
        color: String::new(),
        hidden: true,
        locked: false,
    });
    d.parts.push(bracket_part(100, 101));
    d.parts.push(bracket_part(300, 301));
    d
}

/// Probes for every drawn instance shape: vertices, points just inside and just outside the hit
/// tolerance along each segment's normal, and the shape's interior, plus a random sweep.
fn part_probes(r: &mut Rng, d: &ProjectData, tol: f64) -> Vec<[f64; 2]> {
    let shown = expand::for_display(d);
    let mut ps = Vec::new();
    for shape in &shown.shapes {
        let rf = &shape.source;
        if rf.instance.is_none() {
            continue;
        }
        let v = reference::points(&shape.geometry);
        for i in 0..v.len() {
            let (a, c) = (v[i], v[(i + 1) % v.len()]);
            ps.push(a);
            let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
            let len = dx.hypot(dy);
            if len == 0.0 || i % 3 != 0 {
                continue;
            }
            let mid = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0];
            for off in [tol - 1e-6, tol + 1e-6, -(tol - 1e-6), -(tol + 1e-6)] {
                ps.push([mid[0] - dy / len * off, mid[1] + dx / len * off]);
            }
        }
    }
    let b = shapes::bbox_many(shown.shapes.iter().map(|s| &s.geometry))
        .unwrap_or([0.0, 0.0, 100.0, 100.0]);
    for _ in 0..150 {
        ps.push([r.f(b[0] - 5.0, b[2] + 5.0), r.f(b[1] - 5.0, b[3] + 5.0)]);
    }
    ps
}

fn assert_pick_feature_matches_reference(
    d: &ProjectData,
    probes: &[[f64; 2]],
    tol: f64,
    label: &str,
) -> usize {
    let mut hits = 0;
    for (k, &p) in probes.iter().enumerate() {
        let want = reference_pick_feature(d, p, tol);
        assert_eq!(
            pick_feature_wire(d, p, tol),
            want,
            "{label}: probe {k} at {p:?} tol={tol}"
        );
        hits += usize::from(want.is_some());
    }
    hits
}

#[test]
fn parts_pick_matches_reference_on_visible_mirrored_and_rotated_array_copies() {
    let mut d = parts_project();
    // two visible originals of one live array: one plain, one mirrored and turned (non-quarter turn)
    let mut a = inst(200, 100, 30.0, 30.0, 0.0, false);
    a.arr = Some(1);
    let mut b = inst(201, 300, 30.0, 70.0, 33.0, true);
    b.arr = Some(1);
    let lone = inst(202, 100, 200.0, 30.0, 270.0, false);
    d.instances.extend([a, b, lone]);
    d.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 2,
        sx: 8.0,
        sy: 6.0,
        mir_col_x: true,
        mir_row_y: true,
        ..GridArray::default()
    });
    let placements = expand::placements(&d);
    let copies: Vec<&(PartInstance, Option<expand::CellId>)> =
        placements.iter().filter(|(_, c)| c.is_some()).collect();
    assert!(copies.len() >= 10, "array made {} copies", copies.len());
    assert!(
        copies.iter().all(|(i, _)| !i.hide),
        "copies of visible originals are visible"
    );
    assert!(
        copies.iter().any(|(i, _)| i.mirror) && copies.iter().any(|(i, _)| !i.mirror),
        "mirrored and plain copies"
    );

    let tol = 0.8;
    let mut r = Rng::new(0x5EED_0007);
    let probes = part_probes(&mut r, &d, tol);
    let hits = assert_pick_feature_matches_reference(&d, &probes, tol, "arrayed");
    assert!(
        hits > probes.len() / 3,
        "only {hits} of {} probes hit",
        probes.len()
    );

    // picking on a copy returns the copy's ORIGINAL instance id and the Part's own shape id
    let shown = expand::for_display(&d);
    let mut copy_hits = 0;
    for shape in &shown.shapes {
        let rf = &shape.source;
        let (Some(inst_id), Some(_cell)) = (rf.instance, rf.cell) else {
            continue;
        };
        let v = reference::points(&shape.geometry);
        let mid = [(v[0][0] + v[1][0]) / 2.0, (v[0][1] + v[1][1]) / 2.0];
        // only where that edge is not shared with an overlapping neighbour
        let others = shown
            .shapes
            .iter()
            .filter(|o| reference::dist_to_loop(&o.geometry, mid) <= 0.05)
            .count();
        if others != 1 {
            continue;
        }
        assert_eq!(
            pick_feature_wire(&d, mid, 0.05),
            Some((rf.shape.get(), inst_id.get())),
            "copy edge at {mid:?}"
        );
        assert!(
            d.instances
                .iter()
                .any(|i| i.id == inst_id && i.arr == Some(1)),
            "{inst_id} is an original"
        );
        assert!(
            d.parts
                .iter()
                .any(|p| p.loops.iter().any(|pl| pl.id == rf.shape)),
            "{} is a Part shape id",
            rf.shape
        );
        copy_hits += 1;
    }
    assert!(copy_hits >= 10, "only {copy_hits} copy edges checked");
}

#[test]
fn parts_pick_overlaps_hidden_skipped_and_tie_breaking_are_deterministic() {
    let mut d = parts_project();
    // two identical overlapping instances: every tie goes to the first in placement order
    d.instances.push(inst(200, 100, 50.0, 50.0, 90.0, false));
    d.instances.push(inst(201, 100, 50.0, 50.0, 90.0, false));
    // hidden instance, exactly on top of a skipped (still drawn) one
    let mut hidden = inst(202, 300, 120.0, 50.0, 0.0, true);
    hidden.hide = true;
    let mut skipped = inst(203, 300, 120.0, 50.0, 0.0, true);
    skipped.skip = true;
    d.instances.extend([hidden, skipped]);
    // a partly overlapping, rotated neighbour
    d.instances.push(inst(204, 100, 62.0, 55.0, 17.5, false));

    let tol = 0.6;
    let mut r = Rng::new(0x5EED_0008);
    let probes = part_probes(&mut r, &d, tol);
    let hits = assert_pick_feature_matches_reference(&d, &probes, tol, "overlap");
    assert!(
        hits > probes.len() / 3,
        "only {hits} of {} probes hit",
        probes.len()
    );

    // ties go to the first instance, on the outline and on the hole; inside the hole is nothing
    let outline_vertex = parts::to_world(&d.instances[0], [-15.0, -10.0]);
    assert_eq!(pick_feature_wire(&d, outline_vertex, 0.1), Some((101, 200)));
    let on_hole = parts::to_world(&d.instances[0], [-3.0, 0.0]);
    assert_eq!(pick_feature_wire(&d, on_hole, 0.1), Some((102, 200)));
    let in_hole = parts::to_world(&d.instances[0], [-6.0, 0.0]);
    assert_eq!(pick_feature_wire(&d, in_hole, 0.1), None);
    d.instances.swap(0, 1);
    assert_eq!(
        pick_feature_wire(&d, outline_vertex, 0.1),
        Some((101, 201)),
        "order decides, not the id"
    );
    assert_eq!(pick_feature_wire(&d, on_hole, 0.1), Some((102, 201)));
    assert_eq!(reference_pick_feature(&d, on_hole, 0.1), Some((102, 201)));

    // the hidden instance never picks; the skipped one on top of it does
    let sk = d
        .instances
        .iter()
        .find(|i| i.id.get() == 203)
        .cloned()
        .expect("skipped instance");
    let on_skipped = parts::to_world(&sk, [-15.0, 0.0]);
    assert_eq!(pick_feature_wire(&d, on_skipped, 0.1), Some((301, 203)));
    // hidden shape and hidden-layer shape: never picked, and nor is the outline around them
    let in_hidden_shape = parts::to_world(&sk, [6.5, 0.0]);
    assert_eq!(pick_feature_wire(&d, in_hidden_shape, 0.01), None);
    let hidden_edge = parts::to_world(&sk, [4.0, 0.0]);
    assert_eq!(pick_feature_wire(&d, hidden_edge, 0.01), None);
    let layer_edge = parts::to_world(&sk, [-12.0, 6.5]);
    assert_eq!(pick_feature_wire(&d, layer_edge, 0.01), None);
    // unhiding the layer makes its shape pickable again, in both implementations
    d.layers[1].hidden = false;
    assert_eq!(pick_feature_wire(&d, layer_edge, 0.01), Some((305, 203)));
    assert_eq!(
        reference_pick_feature(&d, layer_edge, 0.01),
        Some((305, 203))
    );
    // hiding the skipped instance too leaves nothing at that spot
    d.instances
        .iter_mut()
        .filter(|i| i.id.get() == 203)
        .for_each(|i| i.hide = true);
    assert_eq!(pick_feature_wire(&d, on_skipped, 0.1), None);
    assert_eq!(reference_pick_feature(&d, on_skipped, 0.1), None);
}

/// What the canvas draws of a shape, its own id and the instance that places it.
type Drawn = (LoopData, ObjectId, Option<ObjectId>);

/// `pick::target` over loose shapes and Parts at once, against a reference that looks at everything the canvas draws: the nearest
/// outline (a selected one when equally near, then loose before placed, then project order), else the smallest selected shape
/// around the point.
#[test]
fn picking_over_loose_shapes_and_parts_matches_the_drawn_reference() {
    use patiocnc_core::pick;
    let mut d = parts_project();
    let mut r = Rng::new(0x5EED_0012);
    for i in 0..60u64 {
        let (x, y) = (r.f(0.0, 220.0), r.f(0.0, 120.0));
        let (w, h) = (r.f(2.0, 60.0), r.f(2.0, 60.0));
        let mut l = match i % 3 {
            0 => shapes::new_rect([x, y], [x + w, y + h], 0.0, None),
            1 => shapes::new_circle([x, y], w / 2.0, None),
            _ => shapes::new_poly(&[[x, y], [x + w, y + h]], false, None).expect("line"),
        };
        l.id = ObjectId::from_wire(1000 + i);
        l.hide = i % 7 == 0;
        l.lay = (i % 11 == 0).then(|| LayerId::from_wire(7));
        d.loops.push(l);
    }
    for i in 0..12u64 {
        let part = if i % 2 == 0 { 100 } else { 300 };
        let at = [r.f(20.0, 200.0), r.f(20.0, 100.0)];
        let mut n = inst(200 + i, part, at[0], at[1], r.f(0.0, 360.0), i % 3 == 0);
        n.hide = i % 5 == 4;
        n.arr = (i == 0).then_some(1);
        d.instances.push(n);
    }
    // an exact copy of a loose shape, to tie
    let mut twin = d.loops[1].clone();
    twin.id = ObjectId::from_wire(2000);
    d.loops.push(twin);
    d.arrays.push(GridArray {
        id: 1,
        cols: 2,
        rows: 2,
        sx: 5.0,
        sy: 5.0,
        ..GridArray::default()
    });

    let mut drawn: Vec<Drawn> = d
        .loops
        .iter()
        .filter(|l| !d.shape_hidden(l))
        .map(|l| (l.clone(), l.id, None))
        .collect();
    drawn.extend(
        expand::for_display(&d)
            .shapes
            .into_iter()
            .filter(|s| s.source.instance.is_some())
            .map(|s| (s.geometry, s.source.shape, s.source.instance)),
    );
    let (mut edges, mut inside, mut empty) = (0, 0, 0);
    for k in 0..1500usize {
        let features = k % 2 == 0;
        let unit = |s: &Drawn| match s.2 {
            Some(i) if !features => i,
            _ => s.1,
        };
        let sel: std::collections::BTreeSet<ObjectId> = drawn
            .iter()
            .map(unit)
            .filter(|id| (id.get() + k as u64).is_multiple_of(6))
            .collect();
        let p = if k % 5 == 0 {
            reference::points(&drawn[k % drawn.len()].0)[0]
        } else {
            [r.f(-5.0, 280.0), r.f(-5.0, 180.0)]
        };
        let tol = 0.7;
        let near = drawn
            .iter()
            .map(|s| (reference::dist_to_loop(&s.0, p), s))
            .filter(|(dist, _)| *dist <= tol)
            .collect::<Vec<_>>();
        let least = near.iter().map(|n| n.0).fold(f64::INFINITY, f64::min);
        let mut best: Option<(f64, &Drawn)> = None;
        for &(dist, s) in near.iter().filter(|n| sel.contains(&unit(n.1))) {
            // equally near: within the rounding of placed points
            if dist <= least + 0.002 && best.is_none_or(|(b, _)| dist < b) {
                best = Some((dist, s));
            }
        }
        let mut want = best
            .or_else(|| near.iter().find(|n| n.0 == least).copied())
            .map(|(_, s)| (s.1, s.2));
        edges += usize::from(want.is_some());
        if want.is_none() {
            let mut smallest = f64::INFINITY;
            for s in drawn.iter().filter(|s| sel.contains(&unit(s))) {
                let b = shapes::bbox(&s.0).expect("bbox");
                let area = (b[2] - b[0]) * (b[3] - b[1]);
                if reference::point_in_loop(&s.0, p) && area < smallest {
                    smallest = area;
                    want = Some((s.1, s.2));
                }
            }
            inside += usize::from(want.is_some());
            empty += usize::from(want.is_none());
        }
        let got = pick::target(&d, p, tol, features, &sel).map(|h| (h.shape, h.instance));
        assert_eq!(got, want, "probe {k} at {p:?} features={features}");
    }
    assert!(
        edges > 300 && inside > 50 && empty > 50,
        "a meaningful mix: {edges} edges, {inside} inside, {empty} empty"
    );
}

#[test]
fn parts_pick_tolerance_boundary_and_rounded_world_aabb_pruning() {
    let mut d = parts_project();
    // positions and turns chosen so the 1/1000 mm rounding of `shape_world` moves extreme vertices
    // outward past the unrounded transform of the local bbox
    let placements = [
        (200, 100.000_499_9, 100.000_499_9, 0.0, false),
        (201, 160.000_5, 99.999_5, 30.000_000_7, true),
        (202, 220.000_25, 100.000_75, 89.999_999_9, false),
        (203, 280.0, 100.0, 179.999_999, true),
        (204, 340.000_4, 100.000_6, 225.123_456, false),
    ];
    for (id, x, y, rot, mirror) in placements {
        d.instances.push(inst(
            id,
            if id % 2 == 0 { 100 } else { 300 },
            x,
            y,
            rot,
            mirror,
        ));
    }
    // placing still matches the pre-R5 transform bit for bit
    for i in &d.instances {
        let part = parts::part_of(&d, i).expect("part");
        for pl in &part.loops {
            assert_eq!(
                *parts::shape_world(i, pl).pts,
                *reference_shape_world(i, pl).pts,
                "instance {}",
                i.id
            );
        }
    }

    for tol in [0.0_f64, 1e-3, 0.4, 2.0] {
        for i in d.instances.clone() {
            let part = parts::part_of(&d, &i).expect("part").clone();
            let world: Vec<LoopData> = part
                .loops
                .iter()
                .filter(|l| !d.shape_hidden(l))
                .map(|l| parts::shape_world(&i, l))
                .collect();
            let wb = shapes::bbox_many(world.iter()).expect("bbox");
            // the instance's rounded world extremes, approached from outside along each axis and diagonal
            let mut probes = Vec::new();
            for l in &world {
                for v in reference::points(l) {
                    let on_edge = [v[0] == wb[0], v[1] == wb[1], v[0] == wb[2], v[1] == wb[3]];
                    for (side, &hit) in on_edge.iter().enumerate() {
                        if !hit {
                            continue;
                        }
                        let dir = match side {
                            0 => [-1.0, 0.0],
                            1 => [0.0, -1.0],
                            2 => [1.0, 0.0],
                            _ => [0.0, 1.0],
                        };
                        for off in [
                            0.0,
                            tol,
                            tol.next_down(),
                            tol.next_up(),
                            tol + 1e-6,
                            (tol - 1e-6).max(0.0),
                        ] {
                            probes.push([v[0] + dir[0] * off, v[1] + dir[1] * off]);
                        }
                    }
                }
            }
            for (cx, sx) in [(wb[0], -1.0), (wb[2], 1.0)] {
                for (cy, sy) in [(wb[1], -1.0), (wb[3], 1.0)] {
                    for off in [tol * 0.7, tol * 0.7072, tol] {
                        probes.push([cx + sx * off, cy + sy * off]);
                    }
                }
            }
            assert!(!probes.is_empty());
            for (k, &p) in probes.iter().enumerate() {
                let want = reference_pick_feature(&d, p, tol);
                assert_eq!(
                    pick_feature_wire(&d, p, tol),
                    want,
                    "instance {} probe {k} at {p:?} tol={tol}",
                    i.id
                );
            }
            // a probe exactly on a rounded extreme vertex always picks this instance
            let v = reference::points(&world[0])
                .into_iter()
                .find(|v| v[0] == wb[2] || v[0] == wb[0])
                .expect("extreme vertex");
            assert_eq!(
                pick_feature_wire(&d, v, tol).map(|h| h.1),
                Some(i.id.get()),
                "extreme vertex of {}",
                i.id
            );
        }
    }
}
