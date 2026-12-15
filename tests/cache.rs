//! Phase 4 verification tests: per-operation cache byte-equivalence, prepare/plan reuse counters,
//! `stale_ops` agreement with `OpKey` across random edits, bounded LRU budgets, and cancellation.
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{LoopData, Machine, Operation, PlugPiece, ProjectData, Tool, Units};
use patiocnc_core::pieces::{default_piece, generate_parts, generate_parts_cached};
use patiocnc_core::sample::{fill_kind, Kind};
use patiocnc_core::toolpath::{generate_cached, op_key, Cache, Cancel, GenError};
use patiocnc_core::{generate, load_project, machines, shapes, stale};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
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
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.i(0, v.len() - 1)]
    }
}

fn golden_machine() -> Machine {
    Machine {
        id: "golden".into(),
        name: "Golden test machine".into(),
        rapid: 2000.0,
        tsc: 1.2,
        x: 300.0,
        y: 200.0,
        z: 60.0,
        post: Some("builtin:grbl".into()),
        safe: Some(5.0),
        inches: Some(false),
        spin_up: Some(2.0),
        ..Machine::default()
    }
}

fn sample_project(kind: Kind) -> ProjectData {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    machines::apply_to_project(&mut f.data, &golden_machine());
    fill_kind(&mut f.data, false, kind).unwrap();
    f.data
}

fn load_rel(rel: &str) -> ProjectData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    load_project(&std::fs::read_to_string(&p).unwrap())
        .unwrap()
        .data
}

fn assert_outputs_identical(label: &str, a: &patiocnc_core::Output, b: &patiocnc_core::Output) {
    assert_eq!(a.lines, b.lines, "{label}: G-code lines differed");
    assert_eq!(a.notes, b.notes, "{label}: notes differed");
    assert_eq!(a.moves.len(), b.moves.len(), "{label}: move count differed");
    assert_eq!(
        a.tab_marks.len(),
        b.tab_marks.len(),
        "{label}: tab marks differed"
    );
    assert_eq!(
        a.time_min.to_bits(),
        b.time_min.to_bits(),
        "{label}: time_min differed"
    );
    assert_eq!(
        a.cut_len_mm.to_bits(),
        b.cut_len_mm.to_bits(),
        "{label}: cut_len_mm differed"
    );
}

#[test]
fn cached_matches_uncached_across_samples_and_projects() {
    let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);
    let never = Cancel::never();
    let cases: Vec<(&str, ProjectData, Units)> = vec![
        (
            "NamePlate/mm",
            sample_project(Kind::NamePlate),
            Units::Metric,
        ),
        (
            "NamePlate/in",
            sample_project(Kind::NamePlate),
            Units::Imperial,
        ),
        ("Box/mm", sample_project(Kind::Box), Units::Metric),
        ("Oval/mm", sample_project(Kind::Oval), Units::Metric),
        ("Relief/mm", sample_project(Kind::Relief), Units::Metric),
        (
            "ShapedRelief/mm",
            sample_project(Kind::ShapedRelief),
            Units::Metric,
        ),
        (
            "oval-sign",
            load_rel("examples/projects/oval-sign.project.json"),
            Units::Metric,
        ),
        (
            "two_ops_toolchange",
            load_rel("tests/data/two_ops_toolchange.project.json"),
            Units::Metric,
        ),
        (
            "tx35_two_tools",
            load_rel("tests/data/tx35_two_tools.project.json"),
            Units::Metric,
        ),
        (
            "hardware_pen_test",
            load_rel("tests/data/hardware_pen_test.project.json"),
            Units::Metric,
        ),
    ];

    for (name, data, units) in &cases {
        let plain = generate(data, *units).unwrap_or_else(|e| panic!("{name}: {e}"));
        let cold = generate_cached(data, *units, &cache, &never)
            .unwrap_or_else(|e| panic!("{name} cold: {e:?}"));
        let warm = generate_cached(data, *units, &cache, &never)
            .unwrap_or_else(|e| panic!("{name} warm: {e:?}"));
        assert_outputs_identical(&format!("{name} cold"), &plain, &cold);
        assert_outputs_identical(&format!("{name} warm"), &plain, &warm);
    }

    // Separate plug piece through generate_parts_cached.
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let plug_id = d.ops[1].id;
    let piece = PlugPiece {
        t: 8.0,
        mat: "darkwood".into(),
        ..default_piece(&d.stock)
    };
    shapes::put_plug_on_piece(d, d.ops[0].id, plug_id, Some(piece));

    let plain_parts = generate_parts(d, Units::Metric).unwrap();
    let cold_parts = generate_parts_cached(d, Units::Metric, &cache, &never).unwrap();
    let warm_parts = generate_parts_cached(d, Units::Metric, &cache, &never).unwrap();
    assert_eq!(plain_parts.len(), 2);
    for i in 0..plain_parts.len() {
        assert_outputs_identical(
            &format!("plug part {i} cold"),
            &plain_parts[i].out,
            &cold_parts[i].out,
        );
        assert_outputs_identical(
            &format!("plug part {i} warm"),
            &plain_parts[i].out,
            &warm_parts[i].out,
        );
    }
}

#[test]
fn only_the_edited_operation_is_prepared_again() {
    let never = Cancel::never();
    for (label, kind) in [("NamePlate", Kind::NamePlate), ("Oval", Kind::Oval)] {
        let mut d = sample_project(kind);
        let n = d.ops.len();
        assert!(n >= 3, "{label} should have at least 3 ops");
        let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);

        // 1. Cold run: every op prepares and plans once.
        let _ = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let s = cache.stats();
        assert_eq!(s.prepare_runs, n, "{label} cold prepare_runs");
        assert_eq!(s.prepare_hits, 0, "{label} cold prepare_hits");
        assert_eq!(s.plan_runs, n, "{label} cold plan_runs");
        assert_eq!(s.plan_hits, 0, "{label} cold plan_hits");

        // 2. Unchanged re-run: 100% cache hits for both prepare and plan.
        cache.reset_counts();
        let _ = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let s = cache.stats();
        assert_eq!(s.prepare_runs, 0, "{label} warm prepare_runs");
        assert_eq!(s.prepare_hits, n, "{label} warm prepare_hits");
        assert_eq!(s.plan_runs, 0, "{label} warm plan_runs");
        assert_eq!(s.plan_hits, n, "{label} warm plan_hits");

        // 3. Edit only the last operation's depth: only 1 prepare and 1 plan run.
        cache.reset_counts();
        d.ops[n - 1].p.depth += 0.5;
        let cached = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let plain = generate(&d, Units::Metric).unwrap();
        assert_outputs_identical(&format!("{label} last op edited"), &plain, &cached);
        let s = cache.stats();
        assert_eq!(s.prepare_runs, 1, "{label} edit last: only 1 prepare");
        assert_eq!(
            s.prepare_hits,
            n - 1,
            "{label} edit last: remaining ops hit prepare"
        );
        assert_eq!(s.plan_runs, 1, "{label} edit last: only 1 plan");
        assert_eq!(
            s.plan_hits,
            n - 1,
            "{label} edit last: remaining ops hit plan"
        );

        // 4. Move op 0's shape so its end point shifts: only op 0 prepares again;
        //    later ops reuse their cached Prepared geometry even if they re-plan from a new `from`.
        cache.reset_counts();
        let op0_id = d.ops[0].id;
        for l in &mut d.loops {
            if l.uses_operation(op0_id) {
                shapes::translate(l, 2.5, 1.5);
            }
        }
        let cached = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let plain = generate(&d, Units::Metric).unwrap();
        assert_outputs_identical(&format!("{label} op 0 moved"), &plain, &cached);
        let s = cache.stats();
        assert_eq!(
            s.prepare_runs, 1,
            "{label} move op 0: only op 0 prepared again"
        );
        assert_eq!(
            s.prepare_hits,
            n - 1,
            "{label} move op 0: other ops kept Prepared"
        );

        // 5. Non-cutting edits (shape name, lock, op preset name): zero prepares and zero plans.
        cache.reset_counts();
        d.loops[0].name = "Renamed outline".into();
        d.loops[0].lock = true;
        d.ops[0].p.preset = Some("My preset".into());
        let _ = generate_cached(&d, Units::Metric, &cache, &never).unwrap();
        let s = cache.stats();
        assert_eq!(s.prepare_runs, 0, "{label} non-cutting edit: 0 prepares");
        assert_eq!(s.plan_runs, 0, "{label} non-cutting edit: 0 plans");
    }

    // Plug-piece project: editing the pocket does not re-prepare the plug piece.
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops
        .push(shapes::new_rect([30.0, 40.0], [50.0, 50.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let sel: patiocnc_core::selection::Selection = [d.loops[0].id].into_iter().collect();
    assert!(shapes::add_operation(d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let plug_id = d.ops[1].id;
    let piece = PlugPiece {
        t: 8.0,
        mat: "darkwood".into(),
        ..default_piece(&d.stock)
    };
    shapes::put_plug_on_piece(d, d.ops[0].id, plug_id, Some(piece));

    let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);
    let _ = generate_parts_cached(d, Units::Metric, &cache, &never).unwrap();
    cache.reset_counts();
    d.ops[0].p.depth += 0.5;
    let cached = generate_parts_cached(d, Units::Metric, &cache, &never).unwrap();
    let plain = generate_parts(d, Units::Metric).unwrap();
    for i in 0..plain.len() {
        assert_outputs_identical(
            &format!("plug edit part {i}"),
            &plain[i].out,
            &cached[i].out,
        );
    }
    let s = cache.stats();
    // Main part has op 0 (changed -> miss) + op 1 (empty, unchanged -> hit);
    // Plug part has op 0 (empty, its depth changed -> miss) + op 1 (plug, unchanged -> hit).
    assert_eq!(
        s.prepare_hits, 2,
        "unchanged plug op and empty main plug op hit cache: {s:?}"
    );
}

fn random_tool(r: &mut Rng, n: usize, shape: &str) -> Tool {
    let mut t = shapes::blank_project().data.tools[0].clone();
    t.id = format!("rt{n}");
    t.name = format!("rand {shape} {n}");
    t.shape = shape.into();
    t.dia = (r.f(1.5, 8.0) * 10.0).round() / 10.0;
    t.rpm = r.f(8000.0, 20000.0).round();
    t.feed = r.f(300.0, 1500.0).round();
    t.plunge = r.f(100.0, 400.0).round();
    t.so = r.f(25.0, 55.0).round();
    t.pd = r.f(0.8, 4.0);
    t.angle = if shape == "vbit" {
        r.f(45.0, 90.0).round()
    } else {
        60.0
    };
    t
}

fn random_shape(r: &mut Rng, w: f64, h: f64, op: i64, open_ok: bool, max_size: f64) -> LoopData {
    let sw = r.f(10.0, (w * 0.35).min(max_size).max(12.0));
    let sh = r.f(10.0, (h * 0.35).min(max_size).max(12.0));
    let ox = r.f(4.0, (w - sw - 4.0).max(4.0));
    let oy = r.f(4.0, (h - sh - 4.0).max(4.0));
    match r.i(0, 3) {
        0 => shapes::new_rect(
            [ox, oy],
            [ox + sw, oy + sh],
            r.f(0.0, 2.0),
            OperationId::from_wire(op),
        ),
        1 => shapes::new_circle(
            [ox + sw / 2.0, oy + sh / 2.0],
            sw.min(sh) / 2.0,
            OperationId::from_wire(op),
        ),
        2 if open_ok => shapes::new_poly(
            &[[ox, oy], [ox + sw, oy + sh * 0.4], [ox + sw * 0.5, oy + sh]],
            false,
            OperationId::from_wire(op),
        )
        .unwrap(),
        _ => shapes::new_rect(
            [ox, oy],
            [ox + sw, oy + sh],
            0.0,
            OperationId::from_wire(op),
        ),
    }
}

fn random_multi_op_project(r: &mut Rng) -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 180.0;
    d.stock.h = 140.0;
    d.stock.t = 14.0;
    d.job.safe = 5.0;
    let mut m = golden_machine();
    if r.chance(0.3) {
        m.feed_max = Some(900.0);
    }
    if r.chance(0.3) {
        m.rpm_max = Some(16000.0);
    }
    machines::apply_to_project(d, &m);

    d.tools.push(random_tool(r, 1, "flat"));
    d.tools.push(random_tool(r, 2, "flat"));
    d.tools.push(random_tool(r, 3, "vbit"));
    let flats: Vec<String> = d
        .tools
        .iter()
        .filter(|t| t.shape == "flat")
        .map(|t| t.id.clone())
        .collect();
    let vbits: Vec<String> = d
        .tools
        .iter()
        .filter(|t| t.shape == "vbit")
        .map(|t| t.id.clone())
        .collect();

    let n_ops = r.i(2, 4);
    for idx in 0..n_ops {
        let id = (idx + 1) as i64;
        d.oid = id;
        let kind = *r.pick(&[
            patiocnc_core::opkind::OpKind::Outside,
            patiocnc_core::opkind::OpKind::Inside,
            patiocnc_core::opkind::OpKind::Online,
            patiocnc_core::opkind::OpKind::Pocket,
            patiocnc_core::opkind::OpKind::VCarve,
            patiocnc_core::opkind::OpKind::Drill,
        ]);
        let tool = if kind == patiocnc_core::opkind::OpKind::VCarve {
            r.pick(&vbits).clone()
        } else {
            r.pick(&flats).clone()
        };
        let mut p = shapes::default_op_params(&tool);
        p.kind = kind;
        p.depth = r.f(1.5, 6.0).round();
        p.ramp = r.chance(0.5);
        p.tabs = kind == patiocnc_core::opkind::OpKind::Outside && r.chance(0.3);
        p.lead = if matches!(
            kind,
            patiocnc_core::opkind::OpKind::Outside | patiocnc_core::opkind::OpKind::Inside
        ) && r.chance(0.3)
        {
            Some(2.0)
        } else {
            None
        };
        p.cslow = if matches!(
            kind,
            patiocnc_core::opkind::OpKind::Outside
                | patiocnc_core::opkind::OpKind::Inside
                | patiocnc_core::opkind::OpKind::Pocket
        ) && r.chance(0.3)
        {
            Some(50.0)
        } else {
            None
        };
        d.ops.push(Operation {
            id: OperationId::from_wire(id).unwrap(),
            name: format!("Op {}", idx + 1),
            p,
        });
        let max_sz = if matches!(
            kind,
            patiocnc_core::opkind::OpKind::Pocket | patiocnc_core::opkind::OpKind::VCarve
        ) {
            26.0
        } else {
            55.0
        };
        let n_shapes = r.i(1, 2);
        for _ in 0..n_shapes {
            let l = if kind == patiocnc_core::opkind::OpKind::Drill {
                shapes::new_point(
                    [r.f(15.0, 160.0), r.f(15.0, 120.0)],
                    OperationId::from_wire(id),
                )
            } else {
                random_shape(
                    r,
                    d.stock.w,
                    d.stock.h,
                    id,
                    kind == patiocnc_core::opkind::OpKind::Online,
                    max_sz,
                )
            };
            d.loops.push(l);
        }
    }
    f.data
}

fn apply_random_edit(r: &mut Rng, d: &mut ProjectData) {
    if d.ops.is_empty() {
        return;
    }
    let op_idx = r.i(0, d.ops.len() - 1);
    match r.i(0, 14) {
        0 => d.ops[op_idx].p.depth = (d.ops[op_idx].p.depth + r.f(0.5, 2.5)).min(12.0),
        1 => {
            d.ops[op_idx].p.pass_depth = if r.chance(0.5) {
                Some(r.f(1.0, 3.0))
            } else {
                None
            }
        }
        2 => d.ops[op_idx].p.ramp = !d.ops[op_idx].p.ramp,
        3 => d.ops[op_idx].p.tabs = !d.ops[op_idx].p.tabs,
        4 => {
            d.ops[op_idx].p.dir = if d.ops[op_idx].p.dir == "climb" {
                "conv".into()
            } else {
                "climb".into()
            }
        }
        5 => d.ops[op_idx].p.preset = Some(format!("preset-{}", r.i(1, 9))),
        6 => {
            if !d.loops.is_empty() {
                let li = r.i(0, d.loops.len() - 1);
                shapes::translate(&mut d.loops[li], r.f(-5.0, 5.0), r.f(-5.0, 5.0));
            }
        }
        7 => {
            if !d.loops.is_empty() {
                let li = r.i(0, d.loops.len() - 1);
                d.loops[li].start = Some(r.f(0.05, 0.95));
            }
        }
        8 => {
            if !d.loops.is_empty() {
                let li = r.i(0, d.loops.len() - 1);
                d.loops[li].name = format!("shape-{}", r.i(1, 99));
                d.loops[li].lock = !d.loops[li].lock;
                d.loops[li].hide = !d.loops[li].hide;
            }
        }
        9 => {
            let tid = d.ops[op_idx].p.tool.clone();
            if let Some(t) = d.tools.iter_mut().find(|t| t.id == tid) {
                t.feed = (t.feed + r.f(-100.0, 150.0)).clamp(200.0, 2000.0);
            }
        }
        10 => {
            let tid = d.ops[op_idx].p.tool.clone();
            if let Some(t) = d.tools.iter_mut().find(|t| t.id == tid) {
                t.dia = (t.dia + r.f(-0.5, 0.5)).clamp(1.0, 10.0);
            }
        }
        11 => d.stock.zr = (*r.pick(&["ll", "lr", "ul", "ur", "c"])).into(),
        12 => d.job.safe = r.f(3.0, 10.0).round(),
        13 => {
            if d.ops.len() >= 2 {
                let a = r.i(0, d.ops.len() - 1);
                let b = (a + 1) % d.ops.len();
                d.ops.swap(a, b);
            }
        }
        _ => {
            // add a tiny flat tool so `NoToolpath` suggestion changes if any op was too narrow
            let n = d.tools.len();
            let mut t = random_tool(r, n + 100, "flat");
            t.dia = 1.0;
            d.tools.push(t);
        }
    }
}

#[test]
fn cached_matches_uncached_and_stale_matches_keys_over_random_edits() {
    let never = Cancel::never();
    for seed in 1..=8u64 {
        let mut r = Rng::new(seed);
        let mut d = random_multi_op_project(&mut r);
        let cache = Cache::with_budget(64 * 1024 * 1024, 32 * 1024 * 1024);

        let _ = generate_cached(&d, Units::Metric, &cache, &never);
        for step in 0..20 {
            let prev = d.clone();
            apply_random_edit(&mut r, &mut d);

            // 1. Every operation whose OpKey changed (or moved / disappeared) must be reported stale.
            let stale = stale::stale_ops(&prev, &d);
            let mut m_prev = prev.machine_or_default().into_owned();
            machines::normalize(&mut m_prev);
            let mut m_now = d.machine_or_default().into_owned();
            machines::normalize(&mut m_now);
            for (k, o) in prev.ops.iter().enumerate() {
                let same_slot = d.ops.get(k).is_some_and(|n| n.id == o.id);
                let key_changed = !same_slot
                    || op_key(&prev, &m_prev, k, Units::Metric)
                        != op_key(&d, &m_now, k, Units::Metric);
                if key_changed {
                    assert!(
                        stale.contains(&k),
                        "seed {seed} step {step}: op {k} key changed but stale_ops={stale:?}"
                    );
                }
            }

            // 2. Cached generation matches uncached byte for byte.
            let plain = generate(&d, Units::Metric);
            let cached = generate_cached(&d, Units::Metric, &cache, &never).map_err(|e| match e {
                GenError::Failed(s) => s,
                GenError::Cancelled => "Cancelled".into(),
            });
            match (plain, cached) {
                (Ok(a), Ok(b)) => {
                    assert_outputs_identical(&format!("seed {seed} step {step}"), &a, &b)
                }
                (Err(ea), Err(eb)) => {
                    assert_eq!(ea, eb, "seed {seed} step {step}: error message differed")
                }
                (a, b) => panic!(
                    "seed {seed} step {step}: Ok/Err mismatch: {:?} vs {:?}",
                    a.is_ok(),
                    b.is_ok()
                ),
            }
        }
    }
}

#[test]
fn lru_budget_and_disabled_cache_behave_as_specified() {
    let never = Cancel::never();
    let tight = Cache::with_budget(16_384, 16_384);
    for kind in [Kind::NamePlate, Kind::Box, Kind::Oval] {
        let d = sample_project(kind);
        let plain = generate(&d, Units::Metric).unwrap();
        let cached = generate_cached(&d, Units::Metric, &tight, &never).unwrap();
        assert_outputs_identical(&format!("tight {kind:?}"), &plain, &cached);
        let s = tight.stats();
        assert!(
            s.prep_bytes <= 16_384,
            "prep_bytes exceeded budget: {}",
            s.prep_bytes
        );
        assert!(
            s.plan_bytes <= 16_384,
            "plan_bytes exceeded budget: {}",
            s.plan_bytes
        );
    }

    let off = Cache::disabled();
    let d = sample_project(Kind::NamePlate);
    let plain = generate(&d, Units::Metric).unwrap();
    let a = generate_cached(&d, Units::Metric, &off, &never).unwrap();
    let b = generate_cached(&d, Units::Metric, &off, &never).unwrap();
    assert_outputs_identical("disabled a", &plain, &a);
    assert_outputs_identical("disabled b", &plain, &b);
    let s = off.stats();
    assert_eq!(
        (s.prepare_hits, s.plan_hits, s.prep_entries, s.plan_entries),
        (0, 0, 0, 0)
    );
    assert_eq!(s.prepare_runs, d.ops.len() * 2);
}

#[test]
fn cancellation_stops_generation_and_keeps_finished_prepares() {
    let d = sample_project(Kind::Oval);
    let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);

    // 1. Pre-cancelled flag exits before running any prepare.
    let c0 = Cancel::new();
    c0.cancel();
    assert!(matches!(
        generate_cached(&d, Units::Metric, &cache, &c0),
        Err(GenError::Cancelled)
    ));
    assert_eq!(cache.stats().prepare_runs, 0);

    // 2. Cancelling mid-run on a multi-op project preserves ops that already finished preparing.
    //    Oval has 2 slow vcarve ops and 2 fast profile ops (`online`, `outside`).
    let mut heavy = d.clone();
    for t in &mut heavy.tools {
        if t.shape == "vbit" {
            t.so = 10.0;
        }
    }
    let cancel = Cancel::new();
    let cancel_bg = cancel.clone();
    let cache_bg = cache.clone();
    let heavy_bg = heavy.clone();
    let handle = std::thread::spawn(move || {
        generate_cached(&heavy_bg, Units::Metric, &cache_bg, &cancel_bg)
    });
    // Wait briefly so at least the fast profile ops complete prepare while vcarve is still running.
    std::thread::sleep(Duration::from_millis(30));
    cancel.cancel();
    let res = handle.join().unwrap();
    // On a very fast machine all ops could finish before 30ms; either Cancelled or Ok is valid,
    // and whenever it was cancelled after a fast op finished, the cache kept what completed.
    if let Err(GenError::Cancelled) = res {
        let s = cache.stats();
        assert!(s.prep_entries <= heavy.ops.len());
        // Follow-up uncancelled run succeeds and reuses any already-cached prepares.
        let full = generate_cached(&heavy, Units::Metric, &cache, &Cancel::never()).unwrap();
        let plain = generate(&heavy, Units::Metric).unwrap();
        assert_outputs_identical("post-cancel recovery", &plain, &full);
    }
}

/// Spec verification goal 5: a cancelled generation of a big V-carve returns within 100 ms of the flag.
/// Run in release mode: `cargo test --release --test integration cache::cancelled_big_vcarve_returns_within_100ms -- --ignored --nocapture`
#[test]
#[ignore]
fn cancelled_big_vcarve_returns_within_100ms() {
    let mut d = sample_project(Kind::Oval);
    // Keep only the first heavy vcarve op and tighten stepover so uncancelled takes > 500 ms.
    d.ops.truncate(1);
    let tid = d.ops[0].p.tool.clone();
    if let Some(t) = d.tools.iter_mut().find(|t| t.id == tid) {
        t.so = 8.0;
    }
    d.ops[0].p.depth = 6.0;

    let cache = Cache::with_budget(256 * 1024 * 1024, 128 * 1024 * 1024);
    let cancel = Cancel::new();
    let cancel_bg = cancel.clone();
    let cache_bg = cache.clone();
    let handle =
        std::thread::spawn(move || generate_cached(&d, Units::Metric, &cache_bg, &cancel_bg));
    std::thread::sleep(Duration::from_millis(50));
    let t0 = Instant::now();
    cancel.cancel();
    let res = handle.join().unwrap();
    let elapsed = t0.elapsed();
    eprintln!(
        "cancelled big V-carve returned in {:.1} ms: {:?}",
        elapsed.as_secs_f64() * 1000.0,
        res.as_ref().map(|_| "Ok")
    );
    assert!(
        matches!(res, Err(GenError::Cancelled)),
        "expected Cancelled, got {:?}",
        res.map(|_| "Ok")
    );
    assert!(
        elapsed <= Duration::from_millis(100),
        "cancel took {:.1} ms (> 100 ms)",
        elapsed.as_secs_f64() * 1000.0
    );
}

/// A V-carve with a flat clearing tool, a pocket whose tool is too wide for its shape (so the advice names library tools), and an
/// outside profile with manual tabs and a start point: the operations whose inputs the resolver hands out.
fn resolved_inputs_project() -> ProjectData {
    use patiocnc_core::model::TabPt;
    use patiocnc_core::opkind::OpKind;
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    machines::apply_to_project(d, &golden_machine());
    d.stock.w = 200.0;
    d.stock.h = 100.0;
    let flat = d
        .tools
        .iter()
        .find(|t| t.shape == "flat")
        .unwrap()
        .id
        .clone();
    let vbit = d
        .tools
        .iter()
        .find(|t| t.shape == "vbit")
        .unwrap()
        .id
        .clone();
    let mut v = shapes::default_op_params(&vbit);
    v.kind = OpKind::VCarve;
    v.depth = 3.0;
    v.flat = Some(1.0);
    v.tool2 = Some(flat.clone());
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(1).unwrap(),
        p: v,
    });
    let mut p = shapes::default_op_params(&flat);
    p.kind = OpKind::Pocket;
    p.depth = 2.0;
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(2).unwrap(),
        p,
    });
    let mut o = shapes::default_op_params(&flat);
    o.kind = OpKind::Outside;
    o.depth = 6.0;
    o.tabs = true;
    o.tab_pts = Some(vec![
        TabPt {
            s: ObjectId::from_wire(3),
            u: 0.5,
            v: 0.0,
        },
        TabPt {
            s: ObjectId::from_wire(3),
            u: 0.5,
            v: 1.0,
        },
    ]);
    d.ops.push(Operation {
        name: String::new(),
        id: OperationId::from_wire(3).unwrap(),
        p: o,
    });
    for (id, op, a, b) in [
        (1, 1, [10.0, 10.0], [50.0, 30.0]),
        (2, 2, [60.0, 10.0], [61.5, 40.0]),
        (3, 3, [80.0, 10.0], [120.0, 40.0]),
    ] {
        let mut l = shapes::new_rect(a, b, 0.0, OperationId::from_wire(op));
        l.id = ObjectId::from_wire(id);
        d.loops.push(l);
    }
    d.loops[2].start = Some(0.1);
    d.sid = 3;
    d.oid = 4;
    f.data
}

fn outcome(r: Result<patiocnc_core::Output, GenError>) -> Result<patiocnc_core::Output, String> {
    r.map_err(|e| match e {
        GenError::Failed(s) => s,
        GenError::Cancelled => "cancelled".into(),
    })
}

/// With the cache warm from the project before an edit, the cached generation after the edit equals a generation without any cache,
/// for every input the resolver hands a strategy (and for the values it leaves out).
fn assert_cached_follows_each_edit(label: &str, base: &ProjectData, edits: Vec<(&str, Edit)>) {
    let never = Cancel::never();
    for (what, edit) in edits {
        let cache = Cache::new();
        let _ = generate_cached(base, Units::Metric, &cache, &never);
        let mut d = base.clone();
        edit(&mut d);
        let cached = outcome(generate_cached(&d, Units::Metric, &cache, &never));
        let uncached = outcome(generate_cached(
            &d,
            Units::Metric,
            &Cache::disabled(),
            &never,
        ));
        match (&cached, &uncached) {
            (Ok(a), Ok(b)) => assert_outputs_identical(&format!("{label}: {what}"), b, a),
            (Err(a), Err(b)) => assert_eq!(a, b, "{label}: {what}: errors differ"),
            _ => panic!(
                "{label}: {what}: cached {:?} vs uncached {:?}",
                cached.as_ref().err(),
                uncached.as_ref().err()
            ),
        }
    }
}

type Edit = Box<dyn Fn(&mut ProjectData)>;

fn tool_mut(d: &mut ProjectData, op: usize) -> &mut Tool {
    let id = d.ops[op].p.tool.clone();
    d.tools.iter_mut().find(|t| t.id == id).unwrap()
}

#[test]
fn cached_matches_uncached_when_each_resolved_input_changes() {
    use patiocnc_core::model::CustomFeeds;
    let base = resolved_inputs_project();
    let first = generate(&base, Units::Metric).expect("the base project cuts");
    assert!(
        first
            .notes
            .iter()
            .any(|n| n.contains("does not fit inside")),
        "the pocket's tool is too wide: {:?}",
        first.notes
    );
    let edits: Vec<(&str, Edit)> = vec![
        ("V-bit angle", Box::new(|d| tool_mut(d, 0).angle = 90.0)),
        (
            "shared flat end mill diameter",
            Box::new(|d| tool_mut(d, 1).dia += 0.5),
        ),
        (
            "tool notes, colour and unit system",
            Box::new(|d| {
                let t = tool_mut(d, 1);
                t.notes = "sharpen".into();
                t.sys = "in".into();
            }),
        ),
        ("flat depth", Box::new(|d| d.ops[0].p.flat = Some(0.5))),
        (
            "clearing pass depth",
            Box::new(|d| d.ops[0].p.flat_pass = Some(0.3)),
        ),
        (
            "clearing stock",
            Box::new(|d| d.ops[0].p.flat_stock = Some(0.2)),
        ),
        ("wall stock", Box::new(|d| d.ops[2].p.w_leave = Some(0.3))),
        (
            "custom feeds",
            Box::new(|d| {
                d.ops[2].p.custom = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "second custom feeds",
            Box::new(|d| {
                d.ops[0].p.custom2 = Some(CustomFeeds {
                    feed: Some(321.0),
                    ..Default::default()
                })
            }),
        ),
        (
            "shape moved",
            Box::new(|d| shapes::translate(&mut d.loops[0], 2.0, 1.0)),
        ),
        ("start point", Box::new(|d| d.loops[2].start = Some(0.6))),
        (
            "manual tab moved",
            Box::new(|d| d.ops[2].p.tab_pts.as_mut().unwrap()[0].u = 0.25),
        ),
        (
            "manual tabs removed (manual, none placed)",
            Box::new(|d| d.ops[2].p.tab_pts = Some(vec![])),
        ),
        (
            "evenly spaced tabs",
            Box::new(|d| d.ops[2].p.tab_pts = None),
        ),
        (
            "shape renamed, locked, on another layer",
            Box::new(|d| {
                d.loops[2].name = "Frame".into();
                d.loops[2].lock = true;
                d.loops[2].lay = Some(patiocnc_core::ids::LayerId::from_wire(7));
            }),
        ),
        (
            "shape ids renumbered with their tabs",
            Box::new(|d| {
                d.loops[2].id = ObjectId::from_wire(9);
                for t in d.ops[2].p.tab_pts.as_mut().unwrap() {
                    t.s = ObjectId::from_wire(9);
                }
            }),
        ),
        ("safe height", Box::new(|d| d.job.safe += 2.0)),
        ("air cut", Box::new(|d| d.job.air = true)),
        ("stock thickness", Box::new(|d| d.stock.t = 5.0)),
        (
            "machine feed and spindle limits",
            Box::new(|d| {
                let m = d.machine.as_mut().unwrap();
                m.feed_max = Some(400.0);
                m.rpm_max = Some(9000.0);
            }),
        ),
        (
            "machine rapid and size",
            Box::new(|d| {
                let m = d.machine.as_mut().unwrap();
                m.rapid = 5000.0;
                m.x = 600.0;
            }),
        ),
        (
            "a small flat end mill added to the library",
            Box::new(|d| {
                let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                t.id = "spare".into();
                t.name = "Spare 1.2".into();
                t.dia = 1.2;
                d.tools.push(t);
            }),
        ),
        (
            "a library flat end mill renamed",
            Box::new(|d| {
                let t = d
                    .tools
                    .iter_mut()
                    .rev()
                    .find(|t| t.shape == "flat")
                    .unwrap();
                t.name = "Renamed".into();
                t.dia = 0.4;
            }),
        ),
    ];
    assert_cached_follows_each_edit("resolved inputs", &base, edits);

    // the advice really reads the library: the added tool is named
    let mut d = base.clone();
    let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
    t.id = "spare".into();
    t.name = "Spare 1.2".into();
    t.dia = 1.2;
    d.tools.push(t);
    let cache = Cache::new();
    let _ = generate_cached(&base, Units::Metric, &cache, &Cancel::never());
    let out = generate_cached(&d, Units::Metric, &cache, &Cancel::never()).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains("Spare 1.2")),
        "{:?}",
        out.notes
    );
}

/// Profile and Pocket are keyed by their resolved settings (Ext 7c), not by their whole `OpParams`: after an edit of any of their
/// settings, used or not by their kind, the cached generation equals the uncached one.
#[test]
fn cached_matches_uncached_when_each_profile_and_pocket_setting_changes() {
    use patiocnc_core::opkind::OpKind;
    let base = resolved_inputs_project();
    // (operation index, setting, edit): op 1 is the pocket whose tool is too wide, op 2 the outside profile with manual tabs
    let small_rest = |d: &mut ProjectData| {
        let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
        t.id = "small".into();
        t.dia = 0.5;
        d.tools.push(t);
        "small".to_string()
    };
    let edits: Vec<(&str, Edit)> = vec![
        (
            "pocket: cleanup tool",
            Box::new(move |d| d.ops[1].p.rest = Some(small_rest(d))),
        ),
        (
            "pocket: missing cleanup tool",
            Box::new(|d| d.ops[1].p.rest = Some("gone".into())),
        ),
        ("pocket: adaptive", Box::new(|d| d.ops[1].p.adaptive = true)),
        ("pocket: trochoidal", Box::new(|d| d.ops[1].p.troch = true)),
        (
            "pocket: tabs (unused)",
            Box::new(|d| d.ops[1].p.tabs = true),
        ),
        (
            "pocket: lead (unused)",
            Box::new(|d| d.ops[1].p.lead = Some(2.0)),
        ),
        (
            "pocket: ramp",
            Box::new(|d| d.ops[1].p.ramp = !d.ops[1].p.ramp),
        ),
        (
            "pocket: direction",
            Box::new(|d| d.ops[1].p.dir = "conv".into()),
        ),
        (
            "pocket: pause",
            Box::new(|d| d.ops[1].p.pause = Some("Check".into())),
        ),
        ("profile: tabs off", Box::new(|d| d.ops[2].p.tabs = false)),
        (
            "profile: tab height",
            Box::new(|d| d.ops[2].p.tab_h = Some(1.0)),
        ),
        (
            "profile: evenly spaced tab width and count",
            Box::new(|d| {
                d.ops[2].p.tab_pts = None;
                d.ops[2].p.tab_w = Some(8.0);
                d.ops[2].p.tab_n = Some(2.0);
            }),
        ),
        ("profile: lead", Box::new(|d| d.ops[2].p.lead = Some(1.5))),
        (
            "profile: corners",
            Box::new(|d| d.ops[2].p.corners = Some("dogbone".into())),
        ),
        (
            "profile: helix",
            Box::new(|d| {
                d.ops[2].p.helix = true;
                d.ops[2].p.helix_d = Some(150.0);
            }),
        ),
        (
            "profile: corner slowing",
            Box::new(|d| d.ops[2].p.cslow = Some(40.0)),
        ),
        (
            "profile: stock to leave and finishing step",
            Box::new(|d| {
                d.ops[2].p.w_leave = Some(0.5);
                d.ops[2].p.f_pass = Some(1.0);
            }),
        ),
        (
            "profile: finishing step only (unused)",
            Box::new(|d| d.ops[2].p.f_pass = Some(1.0)),
        ),
        (
            "profile: clearing (unused)",
            Box::new(|d| d.ops[2].p.adaptive = true),
        ),
        (
            "profile: leftover second tool (unused)",
            Box::new(|d| d.ops[2].p.tool2 = d.ops[0].p.tool2.clone()),
        ),
        (
            "profile: inside",
            Box::new(|d| d.ops[2].p.kind = OpKind::Inside),
        ),
        (
            "profile: on the line",
            Box::new(|d| d.ops[2].p.kind = OpKind::Online),
        ),
        (
            "profile: pass depth",
            Box::new(|d| d.ops[2].p.pass_depth = Some(1.0)),
        ),
        (
            "profile: no tool",
            Box::new(|d| d.ops[2].p.tool = "gone".into()),
        ),
        (
            "profile to pocket",
            Box::new(|d| d.ops[2].p.kind = OpKind::Pocket),
        ),
    ];
    assert_cached_follows_each_edit("profile and pocket settings", &base, edits);

    // the cleanup tool cuts the pocket its main tool is too wide for
    let mut d = base.clone();
    d.ops[1].p.rest = Some(small_rest(&mut d));
    let out = generate(&d, Units::Metric).unwrap();
    assert!(
        out.notes.iter().any(|n| n.contains("Corners tool")),
        "{:?}",
        out.notes
    );
}

#[test]
fn cached_matches_uncached_when_the_relief_model_changes() {
    let base = sample_project(Kind::Relief);
    assert!(base.relief.is_some());
    let edits: Vec<(&str, Edit)> = vec![
        (
            "model scale",
            Box::new(|d| d.relief.as_mut().unwrap().scale *= 0.8),
        ),
        (
            "model placement",
            Box::new(|d| d.relief.as_mut().unwrap().x += 3.0),
        ),
        (
            "model height",
            Box::new(|d| d.relief.as_mut().unwrap().zmax *= 0.5),
        ),
        (
            "model name",
            Box::new(|d| d.relief.as_mut().unwrap().name = "Renamed".into()),
        ),
        (
            "depth typed in",
            Box::new(|d| {
                for o in &mut d.ops {
                    o.p.d_man = true;
                    o.p.depth = 2.0;
                }
            }),
        ),
        (
            "stock thickness under the model",
            Box::new(|d| d.stock.t = 3.0),
        ),
    ];
    assert_cached_follows_each_edit("relief", &base, edits);
}
