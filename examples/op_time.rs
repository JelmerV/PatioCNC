//! Per-operation generation time, for comparing before and after the toolpath-pipeline refactor and cache
//! (docs/architecture/cam.md).
//!
//! `cargo run --release --example op_time`: runs each built-in sample and `examples/projects/oval-sign.project.json`
//! on the fixed golden machine (GRBL, metric, arcs off) whole and one operation at a time. `N=` runs (default 3);
//! prints the best (minimum) time in milliseconds.
use patiocnc_core::model::{Machine, ProjectData};
use patiocnc_core::sample::{fill_kind, Kind};
use patiocnc_core::{generate, load_project, machines, shapes, Units};
use std::path::PathBuf;
use std::time::Instant;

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

fn sample(k: Kind) -> ProjectData {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    machines::apply_to_project(&mut f.data, &golden_machine());
    fill_kind(&mut f.data, false, k).unwrap();
    f.data
}

fn load_example(rel: &str) -> ProjectData {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    let mut d = load_project(&std::fs::read_to_string(&p).unwrap())
        .unwrap()
        .data;
    machines::apply_to_project(&mut d, &golden_machine());
    d
}

fn best_ms(d: &ProjectData, runs: usize) -> Result<f64, String> {
    let mut best = f64::INFINITY;
    for _ in 0..runs {
        let t = Instant::now();
        let o = generate(d, Units::Metric)?;
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(&o);
        if ms < best {
            best = ms;
        }
    }
    Ok(best)
}

fn measure(label: &str, d: &ProjectData, runs: usize) {
    let whole = best_ms(d, runs).unwrap_or_else(|e| panic!("{label}: {e}"));
    let mut ops = Vec::with_capacity(d.ops.len());
    for o in &d.ops {
        let mut one = d.clone();
        one.ops = vec![o.clone()];
        let label_op = match best_ms(&one, runs) {
            Ok(ms) => format!("{} {:.1} ms", o.p.kind, ms),
            Err(e) => format!("{} (err: {e})", o.p.kind),
        };
        ops.push(label_op);
    }
    println!("| {label} | {whole:.1} ms | {} |", ops.join(", "));
}

fn measure_cache(label: &str, d: &ProjectData, runs: usize) {
    use patiocnc_core::toolpath::{cache::DEFAULT_PREP_MAX_BYTES, generate_cached, Cache, Cancel};
    let never = Cancel::never();
    // 1. Cold (prepare + plan + emit + post + verify)
    let cold = best_ms(d, runs).unwrap_or_else(|e| panic!("{label}: {e}"));
    // 2. Warm prepare only (plan + emit + post + verify)
    let prep_only = Cache::with_budget(DEFAULT_PREP_MAX_BYTES, 0);
    let _ = generate_cached(d, Units::Metric, &prep_only, &never).unwrap();
    let prep_bytes = prep_only.stats().prep_bytes;
    let mut plan_emit = f64::INFINITY;
    for _ in 0..runs {
        let t = Instant::now();
        let o = generate_cached(d, Units::Metric, &prep_only, &never).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(&o);
        if ms < plan_emit {
            plan_emit = ms;
        }
    }
    // 3. Warm prepare + plan (emit + post + verify)
    let both = Cache::with_budget(DEFAULT_PREP_MAX_BYTES, DEFAULT_PREP_MAX_BYTES / 2);
    let _ = generate_cached(d, Units::Metric, &both, &never).unwrap();
    let plan_bytes = both.stats().plan_bytes;
    let mut emit_only = f64::INFINITY;
    for _ in 0..runs {
        let t = Instant::now();
        let o = generate_cached(d, Units::Metric, &both, &never).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        std::hint::black_box(&o);
        if ms < emit_only {
            emit_only = ms;
        }
    }
    let prep_ms = (cold - plan_emit).max(0.0);
    let plan_ms = (plan_emit - emit_only).max(0.0);
    let prep_share = if prep_ms + plan_ms > 0.0 {
        100.0 * prep_ms / (prep_ms + plan_ms)
    } else {
        0.0
    };
    println!(
        "| {label} | {cold:.1} ms | {prep_ms:.1} ms | {plan_ms:.1} ms | {emit_only:.1} ms | {prep_share:.1}% | {:.1} KB | {:.1} KB |",
        prep_bytes as f64 / 1024.0,
        plan_bytes as f64 / 1024.0,
    );
}

fn main() {
    let runs: usize = std::env::var("N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3)
        .max(1);
    let show_cache = std::env::args().any(|a| a == "--cache");
    let cases = [
        ("sample oval sign (Kind::Oval)", sample(Kind::Oval)),
        (
            "examples/projects/oval-sign.project.json",
            load_example("examples/projects/oval-sign.project.json"),
        ),
        ("sample relief (Kind::Relief)", sample(Kind::Relief)),
        (
            "sample shaped relief (Kind::ShapedRelief)",
            sample(Kind::ShapedRelief),
        ),
        ("sample box (Kind::Box)", sample(Kind::Box)),
        (
            "sample name plate (Kind::NamePlate)",
            sample(Kind::NamePlate),
        ),
    ];
    if show_cache {
        println!("| Project | Cold | Prepare | Plan | Emit+Post+Verify | Prepare / (Prepare+Plan) | Prep cache | Plan memo |");
        println!("|---|---|---|---|---|---|---|---|");
        for (label, d) in &cases {
            measure_cache(label, d, runs);
        }
    } else {
        println!("| Project | Whole project (best of {runs}) | Each operation alone |");
        println!("|---|---|---|");
        for (label, d) in &cases {
            measure(label, d, runs);
        }
    }
}
