//! Reproducible R5 performance & reliability workload benchmark runner for `patiocnc-core`.
//!
//! Complements `examples/bench_baseline.rs` by covering workloads outside core CAM generation:
//! - Project loading & serialization (`load_project`, `save_project`) across small/medium/large projects
//! - Shape iteration, bounding boxes, corners, and transforms (`translate`, `rotate_about`, `mirror_x`)
//! - Geometry expansion for live arrays & linked Parts (`expand::for_cutting`, `expand::for_display`, `parts::part_bbox`)
//! - Selection & hit testing (`shapes::pick`, `shapes::touches_box`, `shapes::inside_box`, `shapes::nearest_on_loop`, `parts::pick_instance`)
//! - Vector import & cleanup (`svg::import`, `dxf::import`, `cleanup::loose_ends`, `cleanup::clean`)
//! - Independent verification, crosscheck, replay, heightmap simulation, and toolpath checks at scale
//! - Undo history memory footprint and `Arc<str>` relief sharing
//!
//! Usage:
//!   cargo run --locked --release --example bench_r5 -- [--runs 5] [--json path.json] [--only substr]

use patiocnc_core::checks;
use patiocnc_core::cleanup;
use patiocnc_core::crosscheck;
use patiocnc_core::dxf;
use patiocnc_core::expand;
use patiocnc_core::history::History;
use patiocnc_core::ids::OperationId;
use patiocnc_core::machines;
use patiocnc_core::model::{
    Clamp, GridArray, LoopData, Machine, Operation, PartDef, PartInstance, ProjectData,
    ProjectFile, Relief, Units,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::parts;
use patiocnc_core::post::{self, Post};
use patiocnc_core::replay;
use patiocnc_core::sample::{fill_kind, Kind as SampleKind};
use patiocnc_core::sha256;
use patiocnc_core::shapes;
use patiocnc_core::sim::Sim;
use patiocnc_core::svg;
use patiocnc_core::toolpath::{self, Cache, Cancel};
use patiocnc_core::verify;
use patiocnc_core::{load_project, save_project};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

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

fn proc_status_kib(key: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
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

fn load_file(rel: &str) -> Result<(String, ProjectFile), String> {
    let path = repo_root().join(rel);
    let raw =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let pf = load_project(&raw)?;
    Ok((raw, pf))
}

fn build_oval_project() -> Result<ProjectFile, String> {
    let mut f = shapes::blank_project();
    for (i, t) in f.data.tools.iter_mut().enumerate() {
        t.id = format!("t{:02}", i + 1);
    }
    f.data.job.safe = 5.0;
    f.data.machine = Some(golden_machine());
    fill_kind(&mut f.data, false, SampleKind::Oval)?;
    Ok(f)
}

fn build_mixed_5k_loops() -> Vec<LoopData> {
    let mut loops = Vec::with_capacity(5000);
    let cols = 71usize;
    for i in 0..5000usize {
        let (c, r) = (i % cols, i / cols);
        let x0 = 10.0 + c as f64 * 14.0;
        let y0 = 10.0 + r as f64 * 14.0;
        let mut lp = if i % 2 == 0 {
            shapes::new_rect(
                [x0, y0],
                [x0 + 9.0, y0 + 9.0],
                0.0,
                OperationId::from_wire(1),
            )
        } else {
            shapes::new_circle([x0 + 4.5, y0 + 4.5], 4.5, OperationId::from_wire(1))
        };
        lp.id = patiocnc_core::ids::ObjectId::from_wire((i + 1) as u64);
        loops.push(lp);
    }
    loops
}

fn build_grid_5k_project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let cols = 71usize;
    let rows = 5000usize.div_ceil(cols);
    let d = &mut f.data;
    d.stock.w = cols as f64 * 12.0 + 20.0;
    d.stock.h = rows as f64 * 12.0 + 20.0;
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
    for i in 0..5000usize {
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
    f
}

fn build_large_parts_array_project() -> ProjectData {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.stock.w = 1200.0;
    d.stock.h = 900.0;
    d.stock.t = 12.0;
    d.job.safe = 5.0;
    let mut m = golden_machine();
    m.x = 1300.0;
    m.y = 1000.0;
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
        name: "Pockets".into(),
        id: OperationId::from_wire(2).unwrap(),
        p: p2,
    });
    d.loops.clear();

    // 10x10 live grid array of pocket circles
    let mut arr_shape = shapes::new_circle([20.0, 20.0], 6.0, OperationId::from_wire(2));
    arr_shape.id = patiocnc_core::ids::ObjectId::from_wire(10);
    arr_shape.arr = Some(1);
    d.loops.push(arr_shape);
    d.arrays.push(GridArray {
        id: 1,
        cols: 10,
        rows: 10,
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

    // Linked PartDef with 6 shapes (outer rounded rect + 5 holes)
    let mut part_loops = Vec::with_capacity(6);
    let mut outer = shapes::new_rect([-20.0, -14.0], [20.0, 14.0], 3.0, OperationId::from_wire(1));
    outer.id = patiocnc_core::ids::ObjectId::from_wire(101);
    part_loops.push(outer);
    for (k, c) in [
        [-12.0, -7.0],
        [12.0, -7.0],
        [-12.0, 7.0],
        [12.0, 7.0],
        [0.0, 0.0],
    ]
    .iter()
    .enumerate()
    {
        let mut hole = shapes::new_circle(*c, 3.0, OperationId::from_wire(2));
        hole.id = patiocnc_core::ids::ObjectId::from_wire(102 + k as u64);
        part_loops.push(hole);
    }
    d.parts.push(PartDef {
        id: patiocnc_core::ids::ObjectId::from_wire(100),
        name: "Plate".into(),
        loops: part_loops,
        groups: vec![],
        tabs: vec![],
    });
    for idx in 0..100usize {
        let col = idx % 10;
        let row = idx / 10;
        d.instances.push(PartInstance {
            id: patiocnc_core::ids::ObjectId::from_wire(200 + idx as u64),
            part: patiocnc_core::ids::ObjectId::from_wire(100),
            x: 260.0 + col as f64 * 60.0,
            y: 40.0 + row as f64 * 50.0,
            rot_deg: (idx % 8) as f64 * 45.0,
            mirror: idx % 2 == 1,
            hide: false,
            lock: false,
            skip: idx % 10 == 9,
            arr: None,
            name: String::new(),
        });
    }
    f.data
}

fn build_synthetic_svg(count: usize) -> Vec<u8> {
    let mut s = String::with_capacity(count * 120 + 512);
    s.push_str(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="500mm" height="500mm" viewBox="0 0 500 500">"#,
    );
    let per_layer = (count / 5).max(1);
    for layer in 0..5usize {
        s.push_str(&format!(
            r#"<g id="layer{layer}" inkscape:groupmode="layer" inkscape:label="Layer {layer}">"#
        ));
        let start = layer * per_layer;
        let end = if layer == 4 {
            count
        } else {
            (layer + 1) * per_layer
        };
        for i in start..end {
            let x = 10.0 + (i % 32) as f64 * 14.0;
            let y = 10.0 + (i / 32) as f64 * 14.0;
            if i % 2 == 0 {
                s.push_str(&format!(
                    r#"<path d="M {x:.2} {y:.2} C {:.2} {:.2}, {:.2} {:.2}, {:.2} {:.2} C {:.2} {:.2}, {:.2} {:.2}, {x:.2} {y:.2} Z"/>"#,
                    x + 3.0,
                    y - 4.0,
                    x + 7.0,
                    y - 4.0,
                    x + 10.0,
                    y,
                    x + 7.0,
                    y + 4.0,
                    x + 3.0,
                    y + 4.0
                ));
            } else {
                s.push_str(&format!(
                    r#"<rect x="{x:.2}" y="{y:.2}" width="9" height="9" rx="2"/>"#
                ));
            }
        }
        s.push_str("</g>");
    }
    s.push_str("</svg>");
    s.into_bytes()
}

/// Generates a deterministic ASCII DXF with `chains` closed polygons each broken into `segs_per_chain`
/// loose LINE segments in scrambled order (a realistic CAD export that exercises `dxf::join`).
fn build_synthetic_dxf(chains: usize, segs_per_chain: usize) -> Vec<u8> {
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::with_capacity(chains * segs_per_chain);
    let cols = (chains as f64).sqrt().ceil().max(1.0) as usize;
    for c in 0..chains {
        let cx = 20.0 + (c % cols) as f64 * 30.0;
        let cy = 20.0 + (c / cols) as f64 * 30.0;
        let r = 10.0;
        for k in 0..segs_per_chain {
            let a0 = std::f64::consts::TAU * k as f64 / segs_per_chain as f64;
            let a1 =
                std::f64::consts::TAU * ((k + 1) % segs_per_chain) as f64 / segs_per_chain as f64;
            let p0 = [cx + r * a0.cos(), cy + r * a0.sin()];
            let p1 = [cx + r * a1.cos(), cy + r * a1.sin()];
            // Flip alternate segments so reverse-endpoint matching is exercised too.
            if (c + k) % 2 == 0 {
                segs.push((p0, p1));
            } else {
                segs.push((p1, p0));
            }
        }
    }
    // Deterministic permutation (stride coprime with segs.len() via simple LCG sort key)
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by_key(|&i| (i as u64).wrapping_mul(6364136223846793005).wrapping_add(1));

    let mut out = String::with_capacity(segs.len() * 80 + 256);
    out.push_str(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
    );
    for idx in order {
        let (a, b) = segs[idx];
        out.push_str(&format!(
            "0\nLINE\n8\n0\n10\n{:.4}\n20\n{:.4}\n11\n{:.4}\n21\n{:.4}\n",
            a[0], a[1], b[0], b[1]
        ));
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out.into_bytes()
}

fn build_open_segments_for_cleanup(chains: usize, segs_per_chain: usize) -> Vec<LoopData> {
    let mut loops = Vec::with_capacity(chains * segs_per_chain);
    let cols = (chains as f64).sqrt().ceil().max(1.0) as usize;
    let mut id = 1u64;
    for c in 0..chains {
        let cx = 20.0 + (c % cols) as f64 * 30.0;
        let cy = 20.0 + (c / cols) as f64 * 30.0;
        let r = 10.0;
        for k in 0..segs_per_chain {
            let a0 = std::f64::consts::TAU * k as f64 / segs_per_chain as f64;
            let a1 =
                std::f64::consts::TAU * ((k + 1) % segs_per_chain) as f64 / segs_per_chain as f64;
            let p0 = [cx + r * a0.cos(), cy + r * a0.sin()];
            let p1 = [cx + r * a1.cos(), cy + r * a1.sin()];
            if let Some(mut lp) = shapes::new_poly(&[p0, p1], false, None) {
                lp.id = patiocnc_core::ids::ObjectId::from_wire(id);
                id += 1;
                loops.push(lp);
            }
        }
    }
    loops
}

fn measure<F, R>(runs: usize, mut f: F) -> (Stats, R)
where
    F: FnMut() -> R,
{
    let mut times = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let t0 = Instant::now();
        let r = f();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        last = Some(r);
    }
    // `runs` is always >= 1.
    let res = match last {
        Some(r) => r,
        None => f(),
    };
    (Stats::from_samples(times), res)
}

fn record(
    results: &mut Vec<Value>,
    only: Option<&str>,
    name: &str,
    category: &str,
    runs: usize,
    meta: Value,
    f: impl FnMut() -> u64,
) {
    if let Some(sub) = only {
        if !name.contains(sub) && !category.contains(sub) {
            return;
        }
    }
    let (stats, checksum) = measure(runs, f);
    eprintln!(
        "{:<34} [{:<10}] runs={:<2} median={:>8.3}ms  p95={:>8.3}ms  iqr={:>6.3}ms  check={}",
        name, category, stats.runs, stats.median_ms, stats.p95_ms, stats.iqr_ms, checksum
    );
    results.push(json!({
        "name": name,
        "category": category,
        "checksum": checksum,
        "meta": meta,
        "timing": stats.to_json(),
    }));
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
    let only_ref = only.as_deref();
    let mut results = Vec::new();

    // --- 1. Project loading & serialization ---
    let (small_json, small_pf) = load_file("tests/data/outside_holes.project.json")?;
    let oval_pf = build_oval_project()?;
    let oval_json = save_project(&oval_pf)?;
    let grid5k_pf = build_grid_5k_project();
    let grid5k_json = save_project(&grid5k_pf)?;

    record(
        &mut results,
        only_ref,
        "project_load_small",
        "persist",
        runs,
        json!({"bytes": small_json.len(), "sha256": sha256::hex(small_json.as_bytes())}),
        || load_project(&small_json).map_or(0, |p| p.data.loops.len() as u64),
    );
    record(
        &mut results,
        only_ref,
        "project_save_small",
        "persist",
        runs,
        json!({"loops": small_pf.data.loops.len()}),
        || save_project(&small_pf).map_or(0, |s| s.len() as u64),
    );
    record(
        &mut results,
        only_ref,
        "project_load_oval",
        "persist",
        runs,
        json!({"bytes": oval_json.len(), "sha256": sha256::hex(oval_json.as_bytes())}),
        || load_project(&oval_json).map_or(0, |p| p.data.loops.len() as u64),
    );
    record(
        &mut results,
        only_ref,
        "project_save_oval",
        "persist",
        runs,
        json!({"loops": oval_pf.data.loops.len()}),
        || save_project(&oval_pf).map_or(0, |s| s.len() as u64),
    );
    record(
        &mut results,
        only_ref,
        "project_load_5k",
        "persist",
        runs,
        json!({"bytes": grid5k_json.len(), "sha256": sha256::hex(grid5k_json.as_bytes())}),
        || load_project(&grid5k_json).map_or(0, |p| p.data.loops.len() as u64),
    );
    record(
        &mut results,
        only_ref,
        "project_save_5k",
        "persist",
        runs,
        json!({"loops": grid5k_pf.data.loops.len()}),
        || save_project(&grid5k_pf).map_or(0, |s| s.len() as u64),
    );

    // --- 2. Shape iteration & transforms (5,000 mixed rects + 64-pt circles) ---
    let mixed_5k = build_mixed_5k_loops();
    let total_verts: usize = mixed_5k.iter().map(|l| l.pts.len() / 2).sum();
    record(
        &mut results,
        only_ref,
        "shapes_bbox_many_5k",
        "geometry",
        runs,
        json!({"loops": mixed_5k.len(), "vertices": total_verts}),
        || {
            let mut acc = 0u64;
            for _ in 0..10 {
                if let Some(b) = shapes::bbox_many(mixed_5k.iter()) {
                    acc = acc.wrapping_add((b[2] - b[0]).round() as u64);
                }
            }
            acc
        },
    );
    record(
        &mut results,
        only_ref,
        "shapes_transform_5k",
        "geometry",
        runs,
        json!({"loops": mixed_5k.len(), "vertices": total_verts, "ops": "translate+rotate+mirror_x"}),
        || {
            let mut work = mixed_5k.clone();
            for l in &mut work {
                shapes::translate(l, 5.0, -3.0);
                shapes::rotate_about(l, 500.0, 500.0, 15.0);
                shapes::mirror_x(l, 500.0);
            }
            work.iter().map(|l| l.pts.len() as u64).sum()
        },
    );
    record(
        &mut results,
        only_ref,
        "shapes_corner_count_5k",
        "geometry",
        runs,
        json!({"loops": mixed_5k.len(), "vertices": total_verts}),
        || {
            mixed_5k
                .iter()
                .map(|l| shapes::corner_count(l) as u64)
                .sum()
        },
    );

    // --- 3. Selection & hit testing (5,000 mixed shapes) ---
    let probes: Vec<[f64; 2]> = (0..50usize)
        .map(|k| {
            let idx = (k * 97) % 5000;
            let (c, r) = (idx % 71, idx / 71);
            let x0 = 10.0 + c as f64 * 14.0;
            let y0 = 10.0 + r as f64 * 14.0;
            match k % 3 {
                0 => [x0 + 4.5, y0 + 4.5],   // interior hit
                1 => [x0 + 9.0, y0 + 4.5],   // edge hit
                _ => [x0 + 11.5, y0 + 11.5], // miss (in gap between shapes)
            }
        })
        .collect();
    record(
        &mut results,
        only_ref,
        "hittest_pick_50x5k",
        "hittest",
        runs,
        json!({"probes": probes.len(), "loops": mixed_5k.len(), "vertices": total_verts}),
        || {
            let mut hits = 0u64;
            for &p in &probes {
                if let Some(i) = shapes::pick(&mixed_5k, p, 0.8) {
                    hits += i as u64 + 1;
                }
            }
            hits
        },
    );
    let boxes: Vec<[f64; 4]> = (0..50usize)
        .map(|k| {
            let x0 = 50.0 + (k % 10) as f64 * 80.0;
            let y0 = 50.0 + (k / 10) as f64 * 150.0;
            [x0, y0, x0 + 65.0, y0 + 65.0]
        })
        .collect();
    record(
        &mut results,
        only_ref,
        "hittest_touches_box_50x5k",
        "hittest",
        runs,
        json!({"boxes": boxes.len(), "loops": mixed_5k.len()}),
        || {
            let mut count = 0u64;
            for &r in &boxes {
                for l in &mixed_5k {
                    if shapes::touches_box(l, r) {
                        count += 1;
                    }
                }
            }
            count
        },
    );
    record(
        &mut results,
        only_ref,
        "hittest_inside_box_50x5k",
        "hittest",
        runs,
        json!({"boxes": boxes.len(), "loops": mixed_5k.len()}),
        || {
            let mut count = 0u64;
            for &r in &boxes {
                for l in &mixed_5k {
                    if shapes::inside_box(l, r) {
                        count += 1;
                    }
                }
            }
            count
        },
    );
    record(
        &mut results,
        only_ref,
        "hittest_nearest_on_loop_5k",
        "hittest",
        runs,
        json!({"loops": mixed_5k.len()}),
        || {
            let mut acc = 0u64;
            for l in &mixed_5k {
                if let Some((_, d, _)) = shapes::nearest_on_loop(l, [500.0, 500.0]) {
                    acc = acc.wrapping_add((d * 100.0) as u64);
                }
            }
            acc
        },
    );

    // --- 4. Geometry expansion for Parts & live arrays ---
    let large_parts = build_large_parts_array_project();
    let part_probes: Vec<[f64; 2]> = (0..50usize)
        .map(|k| {
            let col = k % 10;
            let row = (k * 3) % 10;
            [260.0 + col as f64 * 60.0 + 3.0, 40.0 + row as f64 * 50.0]
        })
        .collect();
    record(
        &mut results,
        only_ref,
        "expand_cutting_100inst_10x10",
        "expand",
        runs,
        json!({"arrays": large_parts.arrays.len(), "instances": large_parts.instances.len()}),
        || expand::for_cutting(&large_parts).data.loops.len() as u64,
    );
    record(
        &mut results,
        only_ref,
        "expand_display_100inst_10x10",
        "expand",
        runs,
        json!({"arrays": large_parts.arrays.len(), "instances": large_parts.instances.len()}),
        || expand::for_display(&large_parts).shapes.len() as u64,
    );
    record(
        &mut results,
        only_ref,
        "parts_bbox_100inst",
        "expand",
        runs,
        json!({"instances": large_parts.instances.len()}),
        || {
            let mut acc = 0u64;
            for _ in 0..10 {
                for inst in &large_parts.instances {
                    if let Some(b) = parts::part_bbox(&large_parts, inst) {
                        acc = acc.wrapping_add((b[2] - b[0]).round() as u64);
                    }
                }
            }
            acc
        },
    );
    record(
        &mut results,
        only_ref,
        "parts_pick_instance_50x100",
        "hittest",
        runs,
        json!({"probes": part_probes.len(), "instances": large_parts.instances.len()}),
        || {
            let mut acc = 0u64;
            for &p in &part_probes {
                if let Some(id) = parts::pick_instance(&large_parts, p, 1.0) {
                    acc = acc.wrapping_add(id);
                }
            }
            acc
        },
    );

    // --- 5. Import & cleanup processing ---
    let svg_bytes = build_synthetic_svg(1000);
    record(
        &mut results,
        only_ref,
        "import_svg_1k_paths",
        "import",
        runs,
        json!({"bytes": svg_bytes.len(), "sha256": sha256::hex(&svg_bytes)}),
        || svg::import(&svg_bytes).map_or(0, |r| r.loops.len() as u64),
    );

    let dxf_bytes = build_synthetic_dxf(50, 40);
    record(
        &mut results,
        only_ref,
        "import_dxf_2k_loose_lines",
        "import",
        runs,
        json!({"bytes": dxf_bytes.len(), "chains": 50, "segs_per_chain": 40, "sha256": sha256::hex(&dxf_bytes)}),
        || dxf::import(&dxf_bytes).map_or(0, |r| r.loops.len() as u64),
    );

    let open_1k = build_open_segments_for_cleanup(50, 20);
    record(
        &mut results,
        only_ref,
        "cleanup_loose_ends_1k",
        "cleanup",
        runs,
        json!({"open_segments": open_1k.len()}),
        || {
            cleanup::loose_ends(&open_1k, 0.05)
                .iter()
                .filter(|x| x.3)
                .count() as u64
        },
    );
    record(
        &mut results,
        only_ref,
        "cleanup_clean_join_1k",
        "cleanup",
        runs,
        json!({"open_segments": open_1k.len()}),
        || {
            let (out, _, rep) = cleanup::clean(
                &open_1k,
                None,
                cleanup::Options {
                    join: true,
                    duplicates: true,
                    tiny: true,
                    tol: 0.05,
                },
            );
            (out.len() as u64) * 1000 + rep.closed as u64
        },
    );

    // --- 6. Independent verification, crosscheck, replay, sim & checks at scale ---
    let cancel = Cancel::never();
    let cache = Cache::new();
    let oval_out = toolpath::generate_cached(&oval_pf.data, Units::Metric, &cache, &cancel)
        .map_err(|e| format!("oval generate failed: {e:?}"))?;
    let mut oval_machine = oval_pf.data.machine.clone().unwrap_or_default();
    machines::normalize(&mut oval_machine);
    let oval_post = post::for_machine(&oval_machine)?;
    let oval_rb = oval_post.read_back(Units::Metric);
    let oval_tol = crosscheck::Tol::new(&oval_rb, Units::Metric.factor());

    record(
        &mut results,
        only_ref,
        "verify_crosscheck_oval",
        "verify",
        runs,
        json!({"lines": oval_out.lines.len(), "moves": oval_out.moves.len()}),
        || {
            let mut ck = crosscheck::Checker::new(
                &oval_out.program.events,
                &oval_out.source,
                &oval_rb,
                oval_tol,
            );
            let tr = verify::read(&oval_out.lines, &oval_rb, &mut |f| ck.fact(f));
            let ok = ck.finish().is_ok() as u64;
            ok * 1_000_000 + tr.cut_moves as u64
        },
    );
    record(
        &mut results,
        only_ref,
        "replay_oval",
        "verify",
        runs,
        json!({"lines": oval_out.lines.len()}),
        || replay::replay(&oval_out.lines, &oval_pf.data).moves.len() as u64,
    );
    record(
        &mut results,
        only_ref,
        "sim_advance_oval",
        "sim",
        runs,
        json!({"moves": oval_out.moves.len(), "cells": 200_000}),
        || {
            let mut s = Sim::new(&oval_pf.data, 200_000);
            s.advance(&oval_out.moves, oval_out.moves.len());
            s.done as u64
        },
    );

    // Scale verification & replay on 5,000-shape G-code (~520k lines)
    let grid5k_out = toolpath::generate_cached(&grid5k_pf.data, Units::Metric, &cache, &cancel)
        .map_err(|e| format!("grid5k generate failed: {e:?}"))?;
    let mut g5_machine = grid5k_pf.data.machine.clone().unwrap_or_default();
    machines::normalize(&mut g5_machine);
    let g5_post = post::for_machine(&g5_machine)?;
    let g5_rb = g5_post.read_back(Units::Metric);
    let g5_tol = crosscheck::Tol::new(&g5_rb, Units::Metric.factor());

    record(
        &mut results,
        only_ref,
        "verify_crosscheck_520k_lines",
        "verify",
        runs,
        json!({"lines": grid5k_out.lines.len(), "moves": grid5k_out.moves.len()}),
        || {
            let mut ck = crosscheck::Checker::new(
                &grid5k_out.program.events,
                &grid5k_out.source,
                &g5_rb,
                g5_tol,
            );
            let tr = verify::read(&grid5k_out.lines, &g5_rb, &mut |f| ck.fact(f));
            let ok = ck.finish().is_ok() as u64;
            ok * 10_000_000 + tr.cut_moves as u64
        },
    );
    record(
        &mut results,
        only_ref,
        "replay_520k_lines",
        "verify",
        runs,
        json!({"lines": grid5k_out.lines.len()}),
        || {
            replay::replay(&grid5k_out.lines, &grid5k_pf.data)
                .moves
                .len() as u64
        },
    );

    // Replay allocation shapes: arc-heavy (many moves per line) and comment/setup-heavy (few moves per
    // line) programs, with the bytes the returned `Replay` keeps (capacity) against what it uses (len).
    let replay_data = patiocnc_core::shapes::blank_project().data;
    let arc_lines = synthetic_arc_program(40_000);
    let comment_lines = synthetic_comment_program(500_000);
    for (name, lines) in [
        ("replay_arc_heavy_40k_lines", &arc_lines),
        ("replay_comment_heavy_500k_lines", &comment_lines),
        ("replay_move_heavy_520k_lines", &grid5k_out.lines),
    ] {
        let data = if name.contains("520k") {
            &grid5k_pf.data
        } else {
            &replay_data
        };
        let rp = replay::replay(lines, data);
        let used = rp.moves.len() * std::mem::size_of::<patiocnc_core::moves::Move>()
            + rp.info.len() * std::mem::size_of::<replay::Info>();
        let kept = rp.moves.capacity() * std::mem::size_of::<patiocnc_core::moves::Move>()
            + rp.info.capacity() * std::mem::size_of::<replay::Info>();
        drop(rp);
        record(
            &mut results,
            only_ref,
            name,
            "verify",
            runs,
            json!({"lines": lines.len(), "replay_used_bytes": used, "replay_kept_bytes": kept}),
            || replay::replay(lines, data).moves.len() as u64,
        );
        if only_ref.is_none_or(|sub| name.contains(sub) || "verify".contains(sub)) {
            eprintln!("{name:<34} replay used {used} B, kept {kept} B");
        }
    }

    let mut oval_clamps = oval_pf.data.clone();
    oval_clamps.clamps.push(Clamp {
        x: 5.0,
        y: 5.0,
        w: 20.0,
        h: 20.0,
        height: 15.0,
    });
    record(
        &mut results,
        only_ref,
        "checks_run_oval_with_clamp",
        "checks",
        runs,
        json!({"moves": oval_out.moves.len(), "clamps": oval_clamps.clamps.len()}),
        || checks::run(&oval_clamps, &oval_out).len() as u64,
    );

    // --- 7. History memory consumption ---
    let hist_report = if only_ref.is_none_or(|sub| "history_memory".contains(sub)) {
        let rss_before = proc_status_kib("VmRSS:").unwrap_or(0);
        let mut d = shapes::blank_project().data;
        let hm_bytes = 600_000 * 2 * 4 / 3;
        d.relief = Some(Relief {
            name: "hill.stl".into(),
            nx: 1000,
            ny: 600,
            res: 0.2,
            zmax: 20.0,
            hm: "A".repeat(hm_bytes).into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            edge: false,
        });
        d.loops = (0..1000usize)
            .map(|i| {
                let mut lp = shapes::new_rect(
                    [(i % 40) as f64 * 10.0, (i / 40) as f64 * 10.0],
                    [(i % 40) as f64 * 10.0 + 6.0, (i / 40) as f64 * 10.0 + 6.0],
                    0.0,
                    None,
                );
                lp.id = patiocnc_core::ids::ObjectId::from_wire((i + 1) as u64);
                lp
            })
            .collect();
        let mut hist = History::default();
        let t0 = Instant::now();
        for _ in 0..60 {
            hist.record(&d);
            shapes::translate(&mut d.loops[0], 1.0, 0.0);
            hist.classify(&d);
        }
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rss_after = proc_status_kib("VmRSS:").unwrap_or(0);
        let mut unique_relief: BTreeSet<(usize, usize)> = BTreeSet::new();
        let mut total_pts_i64 = 0usize;
        for e in &hist.undo {
            if let Some(r) = &e.snap.relief {
                unique_relief.insert((r.hm.as_ptr() as usize, r.hm.len()));
            }
            total_pts_i64 += e.snap.loops.iter().map(|l| l.pts.len()).sum::<usize>();
        }
        let est_loop_kib = (total_pts_i64 * std::mem::size_of::<i64>()
            + hist.undo.len() * 1000 * std::mem::size_of::<LoopData>())
            / 1024;
        eprintln!(
            "{:<34} [{:<10}] steps={} elapsed={:.2}ms unique_relief={} est_loops={}KiB rss_delta={}KiB",
            "history_memory_60x1k_relief",
            "memory",
            hist.undo.len(),
            elapsed_ms,
            unique_relief.len(),
            est_loop_kib,
            rss_after.saturating_sub(rss_before)
        );
        json!({
            "steps": hist.undo.len(),
            "shapes_per_step": 1000,
            "elapsed_ms": round3(elapsed_ms),
            "unique_relief_buffers": unique_relief.len(),
            "relief_bytes": hm_bytes,
            "est_loop_storage_kib": est_loop_kib,
            "rss_before_kib": rss_before,
            "rss_after_kib": rss_after,
            "rss_delta_kib": rss_after.saturating_sub(rss_before),
        })
    } else {
        Value::Null
    };

    let peak_rss = proc_status_kib("VmHWM:");
    eprintln!(
        "peak_rss_kib={}",
        peak_rss.map_or_else(|| "unavailable".into(), |v| v.to_string())
    );

    if let Some(path) = json_out {
        let report = json!({
            "schema_version": 1,
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "rayon_threads": rayon::current_num_threads(),
            "peak_rss_kib": peak_rss,
            "peak_rss_method": "linux /proc/self/status VmHWM",
            "workloads": results,
            "history_memory": hist_report,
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

/// Quarter arcs (G2/G3 alternating) on a 5 mm radius: each line replays as a dozen or so chords.
fn synthetic_arc_program(n: usize) -> Vec<String> {
    let mut v = vec![
        "G21 G90".to_string(),
        "G0 Z5".into(),
        "G0 X0 Y0".into(),
        "M3 S10000".into(),
        "G1 Z-1 F300".into(),
    ];
    let (mut x, mut y) = (0.0_f64, 0.0_f64);
    for k in 0..n {
        // a quarter turn about a centre 5 mm to the left, then back the other way
        let (nx, ny, i, j, g) = if k % 2 == 0 {
            (x - 5.0, y + 5.0, -5.0, 0.0, 3)
        } else {
            (x + 5.0, y - 5.0, 0.0, -5.0, 2)
        };
        v.push(format!("G{g} X{nx:.3} Y{ny:.3} I{i:.3} J{j:.3} F800"));
        x = nx;
        y = ny;
    }
    v.push("M5".into());
    v
}

/// Mostly comments, setup and dwell lines, one short move in twenty.
fn synthetic_comment_program(n: usize) -> Vec<String> {
    let mut v = vec!["G21 G90".to_string(), "G0 Z5".into()];
    for k in 0..n {
        v.push(match k % 20 {
            0 => format!("G1 X{:.3} Y0 F800", (k % 1000) as f64 * 0.1),
            1 => "(Pass 1)".into(),
            2 => "G4 P0".into(),
            3 => "M3 S12000".into(),
            4 => "M5".into(),
            _ => format!("(setup note {k}: fixture check, no motion)"),
        });
    }
    v
}
