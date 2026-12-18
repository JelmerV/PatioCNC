//! How long a generation takes to stop once it is cancelled (R4.1b), per fixture and per stage.
//!
//! For each fixture: the median cold generation time T (fresh cache, three runs), then generations cancelled from this thread at
//! fractions of T while a worker runs them, with a fresh cache each time (cold) and with a cache warmed by one complete run
//! (warm, cancelled at fractions of the warm time). The latency is the time from `Cancel::cancel` to the worker's return. A run
//! that finished before the cancellation is counted, not timed. The stage a cold cancellation fell in is read from the cache's
//! counters: `prepare` (no plan started), `plan` (some operations not yet planned) or `tail` (every plan done: the last
//! emission, the program's end, rendering, the read-back and retiming). Wall-clock numbers: compare trends on one machine only.
//!
//! `cargo run --locked --release --example cancel_latency -- [--reps 3] [--only substr] [--quick]`
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Machine, Operation, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::pieces::generate_parts_cached;
use patiocnc_core::sample::{fill_kind, Kind as SampleKind};
use patiocnc_core::toolpath::{Cache, Cancel, GenError};
use patiocnc_core::{load_project, shapes, Units};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn golden_machine(w: f64, h: f64) -> Machine {
    Machine {
        id: "golden".into(),
        name: "Golden test machine".into(),
        rapid: 2000.0,
        tsc: 1.2,
        x: w.max(300.0),
        y: h.max(200.0),
        z: 60.0,
        post: Some("builtin:grbl".into()),
        safe: Some(5.0),
        inches: Some(false),
        spin_up: Some(2.0),
        ..Machine::default()
    }
}

fn data_project(name: &str) -> Result<ProjectData, String> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(format!("{name}.project.json"));
    let raw = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(load_project(&raw)?.data)
}

fn blank() -> ProjectData {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    f.data.job.safe = 5.0;
    f.data.machine = Some(golden_machine(300.0, 200.0));
    f.data
}

fn sample(kind: SampleKind) -> Result<ProjectData, String> {
    let mut d = blank();
    fill_kind(&mut d, false, kind)?;
    Ok(d)
}

fn op(d: &mut ProjectData, kind: OpKind, tool: &str, depth: f64) -> Option<OperationId> {
    let mut p = shapes::default_op_params(tool);
    p.kind = kind;
    p.depth = depth;
    let id = OperationId::from_wire(d.ops.len() as i64 + 1)?;
    d.ops.push(Operation {
        name: format!("{kind:?}"),
        id,
        p,
    });
    Some(id)
}

/// `count` shapes on a 12 mm grid, each made by `shape` from its corner, all on one operation of `kind`.
fn grid(
    count: usize,
    kind: OpKind,
    pen: bool,
    shape: impl Fn([f64; 2], Option<OperationId>) -> patiocnc_core::model::LoopData,
) -> ProjectData {
    let mut d = blank();
    let cols = (count as f64).sqrt().ceil().max(1.0) as usize;
    let rows = count.div_ceil(cols);
    d.stock.w = (cols as f64 * 12.0 + 20.0).max(100.0);
    d.stock.h = (rows as f64 * 12.0 + 20.0).max(100.0);
    d.machine = Some(golden_machine(d.stock.w + 100.0, d.stock.h + 100.0));
    if pen {
        d.tools[0].shape = "pen".into();
    }
    let tool = d.tools[0].id.clone();
    let o = op(&mut d, kind, &tool, 3.0);
    for i in 0..count {
        let (c, r) = (i % cols, i / cols);
        let mut lp = shape([10.0 + c as f64 * 12.0, 10.0 + r as f64 * 12.0], o);
        lp.id = ObjectId::from_wire(i as u64 + 1);
        d.loops.push(lp);
    }
    d
}

/// gui/src/perf.rs's busy project: a pocket of `n` circles, 1 mm tool, 20 % stepover, 0.5 mm passes (about a million moves at 60).
fn busy_pocket(n: usize) -> ProjectData {
    let mut d = blank();
    d.stock.w = 300.0;
    d.stock.h = 200.0;
    d.tools[0].dia = 1.0;
    d.tools[0].so = 20.0;
    d.tools[0].pd = 0.5;
    let tool = d.tools[0].id.clone();
    let o = op(&mut d, OpKind::Pocket, &tool, 6.0);
    // with an acceleration, so the moves are retimed after the read-back
    if let Some(m) = d.machine.as_mut() {
        m.accel = Some(500.0);
    }
    for i in 0..n {
        let (col, row) = (i % 18, i / 18);
        d.loops.push(shapes::new_circle(
            [14.0 + col as f64 * 16.0, 14.0 + row as f64 * 16.0],
            7.0,
            o,
        ));
    }
    patiocnc_core::ids::normalize(&mut d);
    d
}

/// An adaptive pocket on a dense ellipse (bench_baseline's adaptive-ellipse).
fn adaptive_ellipse() -> ProjectData {
    let mut d = blank();
    d.stock.w = 150.0;
    d.stock.h = 120.0;
    let tool = d
        .tools
        .iter()
        .find(|t| t.shape == "flat" && (t.dia - 6.0).abs() < 1e-9)
        .map(|t| t.id.clone())
        .unwrap_or_default();
    let o = op(&mut d, OpKind::Pocket, &tool, 3.0);
    if let Some(last) = d.ops.last_mut() {
        last.p.pass_depth = Some(1.5);
        last.p.adaptive = true;
    }
    d.loops
        .push(shapes::new_ellipse([20.0, 20.0], [130.0, 100.0], o));
    patiocnc_core::ids::normalize(&mut d);
    d
}

/// The id of the flat end mill of the seed tools nearest to `dia` mm.
fn flat(d: &ProjectData, dia: f64) -> String {
    d.tools
        .iter()
        .filter(|t| t.shape == "flat")
        .min_by(|a, b| (a.dia - dia).abs().total_cmp(&(b.dia - dia).abs()))
        .map(|t| t.id.clone())
        .unwrap_or_default()
}

/// A rectangular pocket with sharp corners and narrow slots, its corners cleaned up by a small Corners (rest) tool.
fn rest_pocket() -> ProjectData {
    let mut d = blank();
    d.stock.w = 200.0;
    d.stock.h = 150.0;
    let (main, small) = (flat(&d, 6.0), flat(&d, 1.0));
    let o = op(&mut d, OpKind::Pocket, &main, 4.0);
    if let Some(last) = d.ops.last_mut() {
        last.p.rest = Some(small);
    }
    for i in 0..12 {
        let x = 10.0 + i as f64 * 15.0;
        d.loops
            .push(shapes::new_rect([x, 10.0], [x + 12.0, 130.0], 0.0, o));
    }
    patiocnc_core::ids::normalize(&mut d);
    d
}

fn arcs_on(d: &mut ProjectData) {
    if let Some(m) = d.machine.as_mut() {
        m.post_props
            .insert("arcs".into(), patiocnc_core::post::PropValue::Bool(true));
    }
}

fn fixtures(quick: bool) -> Result<Vec<(String, ProjectData)>, String> {
    let mut v: Vec<(String, ProjectData)> = Vec::new();
    for name in [
        "vcarve_circle",
        "oval_sign_phase5",
        "relief-ledges",
        "flute_column",
        "pocket_island",
        "tabs",
        "two_ops_toolchange",
        "parts",
    ] {
        v.push((name.into(), data_project(name)?));
    }
    v.push(("sample-oval-vcarve".into(), sample(SampleKind::Oval)?));
    v.push((
        "sample-shaped-relief".into(),
        sample(SampleKind::ShapedRelief)?,
    ));
    v.push(("sample-relief".into(), sample(SampleKind::Relief)?));
    v.push((
        "sample-diamond-inlay".into(),
        sample(SampleKind::DiamondSign)?,
    ));
    let n = if quick { 500 } else { 5000 };
    v.push((
        format!("grid-{n}-profile"),
        grid(n, OpKind::Outside, false, |a, o| {
            shapes::new_rect(a, [a[0] + 8.0, a[1] + 8.0], 0.0, o)
        }),
    ));
    v.push((
        format!("grid-{n}-drill"),
        grid(n, OpKind::Drill, false, |a, o| {
            shapes::new_circle([a[0] + 4.0, a[1] + 4.0], 2.0, o)
        }),
    ));
    v.push((
        format!("grid-{n}-draw"),
        grid(n, OpKind::Draw, true, |a, o| {
            shapes::new_rect(a, [a[0] + 8.0, a[1] + 8.0], 0.0, o)
        }),
    ));
    let m = if quick { 100 } else { 1000 };
    let mut bore = grid(m, OpKind::Bore, false, |a, o| {
        shapes::new_circle([a[0] + 4.0, a[1] + 4.0], 4.0, o)
    });
    let small = flat(&bore, 3.0);
    if let Some(last) = bore.ops.last_mut() {
        last.p.tool = small;
    }
    v.push((format!("grid-{m}-bore"), bore));
    v.push(("rest-pocket".into(), rest_pocket()));
    v.push(("adaptive-ellipse".into(), adaptive_ellipse()));
    v.push((
        "busy-pocket-60".into(),
        busy_pocket(if quick { 10 } else { 60 }),
    ));
    // with the post's arcs on: the arc fitter runs over the whole program (and the V-carve arc guard over its candidates)
    let mut arcs = busy_pocket(if quick { 4 } else { 20 });
    arcs_on(&mut arcs);
    v.push(("busy-pocket-20-arcs".into(), arcs));
    let mut oval = sample(SampleKind::Oval)?;
    arcs_on(&mut oval);
    v.push(("sample-oval-vcarve-arcs".into(), oval));
    Ok(v)
}

fn gen(d: &ProjectData, cache: &Cache, cancel: &Cancel) -> Result<usize, GenError> {
    generate_parts_cached(d, Units::Metric, cache, cancel).map(|p| p.len())
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.total_cmp(b));
    xs.get(xs.len() / 2).copied().unwrap_or(0.0)
}

#[derive(Default)]
struct Lat {
    xs: Vec<f64>,
    done: usize,
}

impl Lat {
    fn row(&mut self) -> String {
        self.xs.sort_by(|a, b| a.total_cmp(b));
        let n = self.xs.len();
        if n == 0 {
            return format!("| 0 | {} | – | – | – |", self.done);
        }
        let at = |q: usize| self.xs[(q * (n - 1)) / 100];
        format!(
            "| {n} | {} | {:.2} | {:.2} | {:.2} |",
            self.done,
            at(50),
            at(95),
            self.xs[n - 1]
        )
    }
}

/// Runs `d` on a worker with `cache` and cancels it after `delay`; the latency, or `None` when it finished first.
fn probe(d: &Arc<ProjectData>, cache: &Cache, delay: Duration) -> Option<f64> {
    let cancel = Cancel::new();
    let (d2, c2, k2) = (Arc::clone(d), cache.clone(), cancel.clone());
    let h = std::thread::spawn(move || gen(&d2, &c2, &k2));
    std::thread::sleep(delay);
    let t = Instant::now();
    cancel.cancel();
    match h.join() {
        Ok(Err(GenError::Cancelled)) => Some(ms(t.elapsed())),
        Ok(Ok(_)) => None,
        Ok(Err(e)) => {
            eprintln!("warning: failed instead of cancelled: {e:?}");
            None
        }
        Err(_) => {
            eprintln!("warning: worker panicked");
            None
        }
    }
}

fn main() -> Result<(), String> {
    let mut reps = 3usize;
    let mut only: Option<String> = None;
    let mut quick = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--reps" => reps = args.next().and_then(|v| v.parse().ok()).unwrap_or(3),
            "--only" => only = args.next(),
            "--quick" => quick = true,
            _ => {}
        }
    }
    let fractions = [0.02, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.98];
    println!(
        "profile={} rayon_threads={} reps={reps}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        rayon::current_num_threads()
    );
    println!("\n| fixture | cold T ms | warm T ms | mode/stage | cancelled | finished first | median ms | p95 ms | max ms |");
    println!("|---|---:|---:|---|---:|---:|---:|---:|---:|");
    for (name, d) in fixtures(quick)? {
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) {
            continue;
        }
        let d = Arc::new(d);
        let never = Cancel::never();
        let mut cold = Vec::new();
        let mut full = None;
        for _ in 0..3 {
            let cache = Cache::new();
            let t = Instant::now();
            gen(&d, &cache, &never).map_err(|e| format!("{name}: {e:?}"))?;
            cold.push(ms(t.elapsed()));
            full = Some(cache.stats());
        }
        let full = full.unwrap_or_default();
        let t_cold = median(cold);
        let warm_cache = Cache::new();
        gen(&d, &warm_cache, &never).map_err(|e| format!("{name}: {e:?}"))?;
        let mut warm = Vec::new();
        for _ in 0..3 {
            let t = Instant::now();
            gen(&d, &warm_cache, &never).map_err(|e| format!("{name}: {e:?}"))?;
            warm.push(ms(t.elapsed()));
        }
        let t_warm = median(warm);
        let mut by: BTreeMap<&'static str, Lat> = BTreeMap::new();
        for &f in &fractions {
            for _ in 0..reps {
                let cache = Cache::new();
                let delay = Duration::from_secs_f64(t_cold * f / 1000.0);
                let r = probe(&d, &cache, delay);
                let s = cache.stats();
                let stage = if s.plan_runs == 0 {
                    "cold prepare"
                } else if s.plan_runs < full.plan_runs || s.plan_entries < full.plan_entries {
                    "cold plan"
                } else {
                    "cold tail"
                };
                for key in ["cold (all)", stage] {
                    let l = by.entry(key).or_default();
                    match r {
                        Some(x) => l.xs.push(x),
                        None => l.done += 1,
                    }
                }
                let delay = Duration::from_secs_f64(t_warm * f / 1000.0);
                let l = by.entry("warm (all)").or_default();
                match probe(&d, &warm_cache, delay) {
                    Some(x) => l.xs.push(x),
                    None => l.done += 1,
                }
            }
        }
        for (k, l) in by.iter_mut() {
            println!("| {name} | {t_cold:.1} | {t_warm:.1} | {k} {}", l.row());
        }
    }
    Ok(())
}
