//! Reproducible R0.2 baseline benchmark runner for `patiocnc-core`.
//!
//! Measures cold generation, warm unchanged cache reuse, single-operation edit invalidation,
//! expansion cost (`expand::for_cutting` / `expand::for_display`), independent readback
//! (`verify` + `crosscheck` + `replay`), cooperative cancellation latency, and peak RSS.
//!
//! Usage:
//!   cargo run --locked --release --example bench_baseline -- [--runs 5] [--json path.json] [--only substr]

use patiocnc_core::crosscheck;
use patiocnc_core::expand;
use patiocnc_core::ids::OperationId;
use patiocnc_core::machines;
use patiocnc_core::model::{
    GridArray, Machine, Operation, PartDef, PartInstance, ProjectData, ProjectFile, Units,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::post::{self, Post};
use patiocnc_core::replay;
use patiocnc_core::sample::{fill_kind, Kind as SampleKind};
use patiocnc_core::sha256;
use patiocnc_core::shapes;
use patiocnc_core::toolpath::{self, Cache, Cancel, GenError};
use patiocnc_core::verify;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Fixture {
    name: &'static str,
    description: &'static str,
    data: ProjectData,
    units: Units,
    fixture_sha256: String,
    runs_override: Option<usize>,
    measure_readback: bool,
    measure_single_op_edit: bool,
}

#[derive(Clone, Debug)]
struct Stats {
    runs: usize,
    min_ms: f64,
    median_ms: f64,
    p95_ms: f64,
    max_ms: f64,
    iqr_ms: f64,
}

impl Stats {
    fn from_samples(mut xs: Vec<f64>) -> Self {
        xs.sort_by(|a, b| a.total_cmp(b));
        let n = xs.len();
        if n == 0 {
            return Self {
                runs: 0,
                min_ms: 0.0,
                median_ms: 0.0,
                p95_ms: 0.0,
                max_ms: 0.0,
                iqr_ms: 0.0,
            };
        }
        let pct = |num: usize, den: usize| -> f64 {
            let idx = (num * (n - 1)) / den;
            xs[idx]
        };
        let q1 = pct(1, 4);
        let q3 = pct(3, 4);
        Self {
            runs: n,
            min_ms: xs[0],
            median_ms: pct(1, 2),
            p95_ms: pct(95, 100),
            max_ms: xs[n - 1],
            iqr_ms: q3 - q1,
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "runs": self.runs,
            "min_ms": round3(self.min_ms),
            "median_ms": round3(self.median_ms),
            "p95_ms": round3(self.p95_ms),
            "max_ms": round3(self.max_ms),
            "iqr_ms": round3(self.iqr_ms),
        })
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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

fn load_project_file(rel: &str) -> Result<ProjectFile, String> {
    let path = repo_root().join(rel);
    let raw =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    patiocnc_core::load_project(&raw)
}

fn fixture_digest(data: &ProjectData) -> String {
    let bytes = serde_json::to_vec(data).unwrap_or_default();
    sha256::hex(&bytes)
}

fn build_sample_fixture(
    name: &'static str,
    description: &'static str,
    kind: SampleKind,
    runs_override: Option<usize>,
    measure_single_op_edit: bool,
) -> Result<Fixture, String> {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    f.data.job.safe = 5.0;
    f.data.machine = Some(golden_machine());
    fill_kind(&mut f.data, false, kind)?;
    let digest = fixture_digest(&f.data);
    Ok(Fixture {
        name,
        description,
        data: f.data,
        units: Units::Metric,
        fixture_sha256: digest,
        runs_override,
        measure_readback: true,
        measure_single_op_edit,
    })
}

fn build_grid_fixture(count: usize, name: &'static str, description: &'static str) -> Fixture {
    let mut f = shapes::blank_project();
    let cols = (count as f64).sqrt().ceil().max(1.0) as usize;
    let rows = count.div_ceil(cols);
    let d = &mut f.data;
    d.stock.w = (cols as f64 * 12.0 + 20.0).max(100.0);
    d.stock.h = (rows as f64 * 12.0 + 20.0).max(100.0);
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    let mut m = golden_machine();
    m.x = d.stock.w + 100.0;
    m.y = d.stock.h + 100.0;
    d.machine = Some(m);
    let tool = d.tools[0].id.clone();
    let mut p = shapes::default_op_params(&tool);
    p.kind = OpKind::Outside;
    p.depth = 3.0;
    d.ops.push(Operation {
        name: "Grid profile".into(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.loops.clear();
    for i in 0..count {
        let (c, r) = (i % cols, i / cols);
        let x0 = 10.0 + c as f64 * 12.0;
        let y0 = 10.0 + r as f64 * 12.0;
        let mut lp = shapes::new_rect(
            [x0, y0],
            [x0 + 8.0, y0 + 8.0],
            0.0,
            OperationId::from_wire(1),
        );
        lp.id = patiocnc_core::ids::ObjectId::from_wire((i + 1) as u64);
        d.loops.push(lp);
    }
    let digest = fixture_digest(d);
    Fixture {
        name,
        description,
        data: f.data,
        units: Units::Metric,
        fixture_sha256: digest,
        runs_override: Some(3),
        measure_readback: false,
        measure_single_op_edit: false,
    }
}

fn build_array_parts_fixture() -> Fixture {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 400.0;
    d.stock.h = 300.0;
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    let mut m = golden_machine();
    m.x = 500.0;
    m.y = 400.0;
    d.machine = Some(m);
    let tool = d.tools[0].id.clone();

    let mut p1 = shapes::default_op_params(&tool);
    p1.kind = OpKind::Outside;
    p1.depth = 6.0;
    d.ops.push(Operation {
        name: "Part outline".into(),
        id: OperationId::from_wire(1).unwrap(),
        p: p1,
    });

    let mut p2 = shapes::default_op_params(&tool);
    p2.kind = OpKind::Pocket;
    p2.depth = 4.0;
    d.ops.push(Operation {
        name: "Array pockets".into(),
        id: OperationId::from_wire(2).unwrap(),
        p: p2,
    });

    d.loops.clear();
    // 5x5 live grid array of pocket circles
    let mut arr_shape = shapes::new_circle([20.0, 20.0], 6.0, OperationId::from_wire(2));
    arr_shape.id = patiocnc_core::ids::ObjectId::from_wire(10);
    arr_shape.arr = Some(1);
    d.loops.push(arr_shape);
    d.arrays.push(GridArray {
        id: 1,
        cols: 5,
        rows: 5,
        sx: 10.0,
        sy: 10.0,
        centres: false,
        row_shift: 0.0,
        col_shift: 0.0,
        mir_col_x: false,
        mir_col_y: false,
        mir_row_x: false,
        mir_row_y: false,
        rev_x: false,
        rev_y: false,
    });

    // Linked PartDef with outer rect + inner hole, placed 12 times (rotated & mirrored)
    let mut outer = shapes::new_rect([-12.0, -8.0], [12.0, 8.0], 2.0, OperationId::from_wire(1));
    outer.id = patiocnc_core::ids::ObjectId::from_wire(101);
    let mut inner = shapes::new_circle([0.0, 0.0], 3.5, OperationId::from_wire(2));
    inner.id = patiocnc_core::ids::ObjectId::from_wire(102);
    d.parts.push(PartDef {
        whole: false,
        id: patiocnc_core::ids::ObjectId::from_wire(100),
        name: "Bracket".into(),
        loops: vec![outer, inner],
        groups: vec![],
        tabs: vec![],
        children: vec![],
    });
    for idx in 0..12usize {
        let col = idx % 4;
        let row = idx / 4;
        d.instances.push(PartInstance {
            id: patiocnc_core::ids::ObjectId::from_wire(200 + idx as u64),
            part: patiocnc_core::ids::ObjectId::from_wire(100),
            x: 170.0 + col as f64 * 45.0,
            y: 35.0 + row as f64 * 45.0,
            rot_deg: (idx % 4) as f64 * 90.0,
            mirror: idx % 2 == 1,
            hide: false,
            lock: false,
            skip: idx == 11,
            arr: None,
            name: String::new(),
        });
    }
    let digest = fixture_digest(d);
    Fixture {
        name: "array-parts-expand",
        description: "5x5 live grid array + 12 linked Part instances (1 skipped, rotated/mirrored)",
        data: f.data,
        units: Units::Metric,
        fixture_sha256: digest,
        runs_override: None,
        measure_readback: true,
        measure_single_op_edit: true,
    }
}

/// How the ellipse pocket is cleared.
#[derive(Clone, Copy, PartialEq)]
enum Clearing {
    Plain,
    Adaptive,
    Trochoidal,
}

/// A pocket on a smooth ellipse (`shapes::new_ellipse`, about 1,500 points) with a 6 mm end mill, 3 mm deep in two passes:
/// plain, adaptive (12 % stepover, rounded inner rings) or trochoidal (loops along the wall, plain rings inside). Its rings
/// are each offset from the one before, so this measures how the offsets cope with a dense outline over many rings.
fn build_ellipse_pocket_fixture(clearing: Clearing) -> Fixture {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    let d = &mut f.data;
    d.stock.w = 150.0;
    d.stock.h = 120.0;
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    d.machine = Some(golden_machine());
    let tool = d
        .tools
        .iter()
        .find(|t| t.shape == "flat" && (t.dia - 6.0).abs() < 1e-9)
        .map(|t| t.id.clone())
        .unwrap_or_default();
    let mut p = shapes::default_op_params(&tool);
    p.kind = OpKind::Pocket;
    p.depth = 3.0;
    p.pass_depth = Some(1.5);
    p.adaptive = clearing == Clearing::Adaptive;
    p.troch = clearing == Clearing::Trochoidal;
    d.ops.push(Operation {
        name: "Ellipse pocket".into(),
        id: OperationId::from_wire(1).unwrap(),
        p,
    });
    d.loops.push(shapes::new_ellipse(
        [20.0, 20.0],
        [130.0, 100.0],
        OperationId::from_wire(1),
    ));
    let digest = fixture_digest(d);
    Fixture {
        name: match clearing {
            Clearing::Plain => "pocket-ellipse",
            Clearing::Adaptive => "adaptive-ellipse",
            Clearing::Trochoidal => "trochoidal-ellipse",
        },
        description: match clearing {
            Clearing::Plain => "Plain pocket on the same ellipse, 6 mm end mill",
            Clearing::Adaptive => {
                "Adaptive pocket (12 %) on a 110 x 80 mm ellipse of about 1,500 points, 6 mm end mill"
            }
            Clearing::Trochoidal => "Trochoidal clearing of the same ellipse, 6 mm end mill",
        },
        data: f.data,
        units: Units::Metric,
        fixture_sha256: digest,
        runs_override: None,
        measure_readback: true,
        measure_single_op_edit: false,
    }
}

fn build_fixtures() -> Result<Vec<Fixture>, String> {
    let mut out = Vec::new();

    let mut small = load_project_file("tests/data/outside_holes.project.json")?;
    if small.data.machine.is_none() {
        small.data.machine = Some(golden_machine());
    }
    let small_digest = fixture_digest(&small.data);
    out.push(Fixture {
        name: "small-cli",
        description: "tests/data/outside_holes.project.json",
        data: small.data,
        units: Units::Metric,
        fixture_sha256: small_digest,
        runs_override: None,
        measure_readback: true,
        measure_single_op_edit: false,
    });

    let mut mixed = load_project_file("tests/data/two_ops_toolchange.project.json")?;
    if mixed.data.machine.is_none() {
        mixed.data.machine = Some(golden_machine());
    }
    let mixed_digest = fixture_digest(&mixed.data);
    out.push(Fixture {
        name: "mixed-toolchange",
        description: "tests/data/two_ops_toolchange.project.json",
        data: mixed.data,
        units: Units::Metric,
        fixture_sha256: mixed_digest,
        runs_override: None,
        measure_readback: true,
        measure_single_op_edit: true,
    });

    let mut tx = load_project_file("tests/data/tx35_two_tools.project.json")?;
    let (tx_machine, _) =
        machines::read_folder(&repo_root().join("examples/machines/tx35"), "tx35")?;
    tx.data.machine = Some(tx_machine);
    let tx_digest = fixture_digest(&tx.data);
    out.push(Fixture {
        name: "tx35-atc",
        description: "tests/data/tx35_two_tools.project.json + examples/machines/tx35",
        data: tx.data,
        units: Units::Metric,
        fixture_sha256: tx_digest,
        runs_override: None,
        measure_readback: true,
        measure_single_op_edit: true,
    });

    out.push(build_sample_fixture(
        "complex-vcarve",
        "Built-in sample: Oval sign (V-carve + flat clearing + profile)",
        SampleKind::Oval,
        None,
        true,
    )?);

    out.push(build_sample_fixture(
        "large-relief",
        "Built-in sample: ShapedRelief (3D heightmap roughing + finishing)",
        SampleKind::ShapedRelief,
        None,
        false,
    )?);

    out.push(build_array_parts_fixture());
    out.push(build_ellipse_pocket_fixture(Clearing::Adaptive));
    out.push(build_ellipse_pocket_fixture(Clearing::Plain));
    out.push(build_ellipse_pocket_fixture(Clearing::Trochoidal));

    out.push(build_grid_fixture(
        5000,
        "grid-5k-shapes",
        "5,000 square shapes with outside profile (2D/generation scale fixture)",
    ));

    Ok(out)
}

/// Reads Linux peak resident set size (`VmHWM`) in KiB from `/proc/self/status`.
fn peak_rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

fn readback_ms(data: &ProjectData, units: Units, out: &toolpath::Output) -> Result<f64, String> {
    let mut machine = data.machine.clone().unwrap_or_default();
    machines::normalize(&mut machine);
    let p = post::for_machine(&machine)?;
    let rb = p.read_back(units);
    let tol = crosscheck::Tol::new(&rb, units.factor());
    let t0 = Instant::now();
    let mut checker = crosscheck::Checker::new(&out.program.events, &out.source, &rb, tol);
    let traced = verify::read(&out.lines, &rb, &mut |f| checker.fact(f));
    checker.finish().map_err(|e| e.text)?;
    let rep = replay::replay(&out.lines, data);
    std::hint::black_box((traced.hazards.len(), rep.moves.len()));
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

fn measure_cancellation(data: &ProjectData, units: Units, runs: usize) -> Value {
    let mut cancel_latencies = Vec::with_capacity(runs);
    let mut cancelled_count = 0usize;
    let mut completed_before_cancel = 0usize;
    for _ in 0..runs {
        let snap = Arc::new(data.clone());
        let cancel = Cancel::new();
        let cancel_worker = cancel.clone();
        let cache = Cache::new();
        let handle = std::thread::spawn(move || {
            toolpath::generate_cached(&snap, units, &cache, &cancel_worker)
        });
        std::thread::sleep(Duration::from_millis(8));
        let t_signal = Instant::now();
        cancel.cancel();
        match handle.join() {
            Ok(Err(GenError::Cancelled)) => {
                cancel_latencies.push(t_signal.elapsed().as_secs_f64() * 1000.0);
                cancelled_count += 1;
            }
            Ok(Ok(_)) => {
                completed_before_cancel += 1;
            }
            Ok(Err(other)) => {
                eprintln!("warning: cancellation probe returned error: {other:?}");
            }
            Err(_) => {
                eprintln!("warning: cancellation probe worker panicked");
            }
        }
    }
    json!({
        "fixture": "large-relief",
        "delay_before_signal_ms": 8,
        "runs": runs,
        "cancelled_count": cancelled_count,
        "completed_before_cancel": completed_before_cancel,
        "latency": Stats::from_samples(cancel_latencies).to_json(),
    })
}

fn run_fixture(fx: &Fixture, default_runs: usize) -> Result<Value, String> {
    let runs = fx.runs_override.unwrap_or(default_runs);
    let cancel = Cancel::never();

    let mut expand_cut_ms = Vec::with_capacity(runs);
    let mut expand_disp_ms = Vec::with_capacity(runs);
    let mut cold_gen_ms = Vec::with_capacity(runs);
    let mut warm_gen_ms = Vec::with_capacity(runs);
    let mut render_text_ms = Vec::with_capacity(runs);
    let mut rb_ms = Vec::with_capacity(runs);
    let mut edit_gen_ms = Vec::new();

    let mut last_moves = 0usize;
    let mut last_lines = 0usize;
    let mut last_bytes = 0usize;
    let mut last_notes = 0usize;
    let mut last_gcode_sha = String::new();
    let mut cold_stats = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut warm_stats = (0usize, 0usize, 0usize, 0usize);
    let mut edit_stats = (0usize, 0usize, 0usize, 0usize);

    for _ in 0..runs {
        let t_ec = Instant::now();
        let cut_proj = expand::for_cutting(&fx.data);
        std::hint::black_box(cut_proj.data.loops.len());
        expand_cut_ms.push(t_ec.elapsed().as_secs_f64() * 1000.0);

        let t_ed = Instant::now();
        let disp_proj = expand::for_display(&fx.data);
        std::hint::black_box(disp_proj.shapes.len());
        expand_disp_ms.push(t_ed.elapsed().as_secs_f64() * 1000.0);

        // Cold generation (fresh cache)
        let cache = Cache::new();
        let t_cold = Instant::now();
        let out = toolpath::generate_cached(&fx.data, fx.units, &cache, &cancel)
            .map_err(|e| format!("{}: cold generate failed: {e:?}", fx.name))?;
        cold_gen_ms.push(t_cold.elapsed().as_secs_f64() * 1000.0);
        let st_cold = cache.stats();
        cold_stats = (
            st_cold.prepare_hits,
            st_cold.prepare_runs,
            st_cold.plan_hits,
            st_cold.plan_runs,
            st_cold.prep_bytes,
            st_cold.plan_bytes,
        );

        let t_txt = Instant::now();
        let text = out.program_text();
        render_text_ms.push(t_txt.elapsed().as_secs_f64() * 1000.0);

        if fx.measure_readback {
            rb_ms.push(readback_ms(&fx.data, fx.units, &out)?);
        }

        last_moves = out.moves.len();
        last_lines = out.lines.len();
        last_bytes = text.len();
        last_notes = out.notes.len();
        last_gcode_sha = sha256::hex(text.as_bytes());

        // Warm unchanged generation (same cache)
        let before = cache.stats();
        let t_warm = Instant::now();
        let out_warm = toolpath::generate_cached(&fx.data, fx.units, &cache, &cancel)
            .map_err(|e| format!("{}: warm generate failed: {e:?}", fx.name))?;
        warm_gen_ms.push(t_warm.elapsed().as_secs_f64() * 1000.0);
        let after = cache.stats();
        warm_stats = (
            after.prepare_hits.saturating_sub(before.prepare_hits),
            after.prepare_runs.saturating_sub(before.prepare_runs),
            after.plan_hits.saturating_sub(before.plan_hits),
            after.plan_runs.saturating_sub(before.plan_runs),
        );
        if out_warm.lines != out.lines {
            return Err(format!(
                "{}: warm cached output differed from cold output",
                fx.name
            ));
        }

        // Single-op edit invalidation (mutate last operation's depth slightly)
        if fx.measure_single_op_edit && fx.data.ops.len() >= 2 {
            let mut edited = fx.data.clone();
            let last_idx = edited.ops.len() - 1;
            edited.ops[last_idx].p.depth += 0.25;
            let b_ed = cache.stats();
            let t_edit = Instant::now();
            let out_edit = toolpath::generate_cached(&edited, fx.units, &cache, &cancel)
                .map_err(|e| format!("{}: edited generate failed: {e:?}", fx.name))?;
            edit_gen_ms.push(t_edit.elapsed().as_secs_f64() * 1000.0);
            let a_ed = cache.stats();
            edit_stats = (
                a_ed.prepare_hits.saturating_sub(b_ed.prepare_hits),
                a_ed.prepare_runs.saturating_sub(b_ed.prepare_runs),
                a_ed.plan_hits.saturating_sub(b_ed.plan_hits),
                a_ed.plan_runs.saturating_sub(b_ed.plan_runs),
            );
            std::hint::black_box(out_edit.moves.len());
        }
    }

    let cold_s = Stats::from_samples(cold_gen_ms);
    let warm_s = Stats::from_samples(warm_gen_ms);
    let exp_cut_s = Stats::from_samples(expand_cut_ms);
    let exp_disp_s = Stats::from_samples(expand_disp_ms);
    let txt_s = Stats::from_samples(render_text_ms);
    let rb_s = Stats::from_samples(rb_ms);
    let edit_s = Stats::from_samples(edit_gen_ms);

    eprintln!(
        "{:<20} runs={:<2} cold={:>8.2}ms (iqr {:>6.2}) warm={:>7.2}ms edit={:>7.2}ms rb={:>7.2}ms moves={:>7} bytes={:>8} cache_warm=({}h/{}m)",
        fx.name,
        runs,
        cold_s.median_ms,
        cold_s.iqr_ms,
        warm_s.median_ms,
        edit_s.median_ms,
        rb_s.median_ms,
        last_moves,
        last_bytes,
        warm_stats.0,
        warm_stats.1,
    );

    Ok(json!({
        "name": fx.name,
        "description": fx.description,
        "ops": fx.data.ops.len(),
        "loops": fx.data.loops.len(),
        "fixture_sha256": fx.fixture_sha256,
        "gcode_sha256": last_gcode_sha,
        "moves": last_moves,
        "lines": last_lines,
        "output_bytes": last_bytes,
        "notes": last_notes,
        "expand_cutting": exp_cut_s.to_json(),
        "expand_display": exp_disp_s.to_json(),
        "cold_generate": cold_s.to_json(),
        "warm_generate": warm_s.to_json(),
        "single_op_edit_generate": if fx.measure_single_op_edit && fx.data.ops.len() >= 2 { edit_s.to_json() } else { Value::Null },
        "render_text": txt_s.to_json(),
        "readback": if fx.measure_readback { rb_s.to_json() } else { Value::Null },
        "cache_cold": {
            "prep_hits": cold_stats.0,
            "prep_misses": cold_stats.1,
            "plan_hits": cold_stats.2,
            "plan_misses": cold_stats.3,
            "prep_bytes": cold_stats.4,
            "plan_bytes": cold_stats.5,
        },
        "cache_warm_delta": {
            "prep_hits": warm_stats.0,
            "prep_misses": warm_stats.1,
            "plan_hits": warm_stats.2,
            "plan_misses": warm_stats.3,
        },
        "cache_single_op_edit_delta": if fx.measure_single_op_edit && fx.data.ops.len() >= 2 {
            json!({
                "prep_hits": edit_stats.0,
                "prep_misses": edit_stats.1,
                "plan_hits": edit_stats.2,
                "plan_misses": edit_stats.3,
            })
        } else {
            Value::Null
        },
    }))
}

fn parse_args() -> (usize, Option<PathBuf>, Option<String>) {
    let mut runs = 5usize;
    let mut json_out = None;
    let mut only = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--runs" => {
                if let Some(v) = it.next().and_then(|s| s.parse::<usize>().ok()) {
                    runs = v.max(1);
                }
            }
            "--json" => {
                if let Some(p) = it.next() {
                    json_out = Some(PathBuf::from(p));
                }
            }
            "--only" => {
                only = it.next();
            }
            _ => {}
        }
    }
    (runs, json_out, only)
}

fn main() -> Result<(), String> {
    let (runs, json_out, only) = parse_args();
    let fixtures = build_fixtures()?;
    let mut results = Vec::new();
    let mut cancel_report = Value::Null;

    for fx in &fixtures {
        if let Some(filter) = &only {
            if !fx.name.contains(filter.as_str()) {
                continue;
            }
        }
        results.push(run_fixture(fx, runs)?);
        if fx.name == "large-relief" {
            cancel_report = measure_cancellation(&fx.data, fx.units, runs);
            eprintln!(
                "cancellation         runs={} cancelled={} completed_early={} median={}ms p95={}ms",
                cancel_report["runs"],
                cancel_report["cancelled_count"],
                cancel_report["completed_before_cancel"],
                cancel_report["latency"]["median_ms"],
                cancel_report["latency"]["p95_ms"],
            );
        }
    }

    let rss = peak_rss_kib();
    eprintln!(
        "peak_rss_kib={}",
        rss.map_or_else(|| "unavailable".into(), |v| v.to_string())
    );

    if let Some(path) = json_out {
        let report = json!({
            "schema_version": 1,
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "rayon_threads": rayon::current_num_threads(),
            "peak_rss_kib": rss,
            "peak_rss_method": "linux /proc/self/status VmHWM",
            "fixtures": results,
            "cancellation": cancel_report,
        });
        let formatted = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        if path.as_os_str() == "-" {
            println!("{formatted}");
        } else {
            if let Some(parent) = Path::new(&path).parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            std::fs::write(&path, formatted)
                .map_err(|e| format!("write {}: {e}", path.display()))?;
            eprintln!("wrote {}", path.display());
        }
    }
    Ok(())
}
