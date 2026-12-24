//! How long a frame of the 3D preview takes with big toolpaths.
//!
//! What runs here is the CPU side of the window, the same code the program runs every frame: building the interface, drawing every
//! move of the toolpath, advancing the cut simulation, and egui turning the shapes into triangles. The GPU drawing of the wood
//! (a paint callback) is recorded but not run, because there is no GPU here; a slow graphics card is not measured.
//!
//! `cargo test --release perf -- --nocapture` prints the numbers (with `PERF_COUNT=1` also how many paths and points egui gets each frame). The limits are checked in release builds only (a debug build is
//! 10 times slower and says nothing about the real thing), and the big cases are `#[ignore]`d: `--ignored` runs them.
mod groups;

use crate::app::App;
use eframe::egui;
use patiocnc_core::ids::OperationId;
use patiocnc_core::{model::Operation, shapes};

/// A pocket of `n` circles on a grid, cut with a 1 mm tool at 20 % stepover in 0.5 mm passes: a lot of short moves.
pub(crate) fn busy_project(n: usize) -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.stock.w = 300.0;
        d.stock.h = 200.0;
        d.stock.t = 12.0;
        d.tools[0].dia = 1.0;
        d.tools[0].so = 20.0;
        d.tools[0].pd = 0.5;
        let tool = d.tools[0].id.clone();
        let mut p = shapes::default_op_params(&tool);
        p.kind = patiocnc_core::opkind::OpKind::Pocket;
        p.depth = 6.0;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.loops.clear();
        for i in 0..n {
            let (col, row) = (i % 18, i / 18);
            d.loops.push(shapes::new_circle(
                [14.0 + col as f64 * 16.0, 14.0 + row as f64 * 16.0],
                7.0,
                OperationId::from_wire(1),
            ));
        }
    });
    a
}

thread_local! { static SPLIT: std::cell::RefCell<(f64, f64, usize)> = const { std::cell::RefCell::new((0.0, 0.0, 0)) }; }

fn count(v: &[egui::Shape], paths: &mut usize, pts: &mut usize, other: &mut usize) {
    for s in v {
        match s {
            egui::Shape::Vec(x) => count(x, paths, pts, other),
            egui::Shape::Path(p) => {
                *paths += 1;
                *pts += p.points.len();
            }
            _ => *other += 1,
        }
    }
}

struct Stats {
    median: f64,
    p95: f64,
    max: f64,
    n: usize,
}

fn stats(mut ms: Vec<f64>) -> Stats {
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = ms.len().max(1);
    Stats {
        median: ms.get(n / 2).copied().unwrap_or(0.0),
        p95: ms.get((n * 95 / 100).min(n - 1)).copied().unwrap_or(0.0),
        max: ms.last().copied().unwrap_or(0.0),
        n: ms.len(),
    }
}

/// Zooming in on the 3D preview, every frame a new camera: the toolpath is projected again each time. The closer the camera, the
/// less of it is on screen, so a close frame has to cost no more than one that shows the whole job.
#[test]
fn zooming_in_on_a_busy_toolpath_does_not_slow_down() {
    let release = !cfg!(debug_assertions);
    let mut a = busy_project(if release { 12 } else { 4 });
    crate::fuzz::settle(&mut a).expect("the toolpath settles");
    let ctx = egui::Context::default();
    let mut clock = 0.0;
    a.ui.step = crate::app::Step::Export;
    for _ in 0..20000 {
        frame(&ctx, &mut a, &mut clock);
        if a.ui.v3.sim.is_some() && !a.ui.v3.catching_up && a.ui.v3.ver == a.tp.state.out_ver {
            break;
        }
    }
    a.ui.v3.target = [30.0, 14.0, 0.0];
    let mut at = |dist: f32| {
        let ms = (0..if release { 30 } else { 3 })
            .map(|i| {
                a.ui.v3.dist = dist * (1.0 - i as f32 * 0.002);
                frame(&ctx, &mut a, &mut clock)
            })
            .collect();
        stats(ms).median
    };
    let (far, near, close) = (at(700.0), at(60.0), at(15.0));
    eprintln!(
        "zooming, median frame: whole job {far:.1} ms, near {near:.1} ms, close {close:.1} ms"
    );
    if release {
        assert!(
            near < 1.3 * far + 5.0 && close < 1.3 * far + 5.0,
            "a frame zoomed in costs {near:.0} and {close:.0} ms, the whole job {far:.0} ms"
        );
    }
}

/// One frame of the window at 60 frames a second of the clock; the milliseconds it took, with the triangles made.
pub(crate) fn frame(ctx: &egui::Context, a: &mut App, t: &mut f64) -> f64 {
    *t += 1.0 / 60.0;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1500.0, 900.0),
        )),
        time: Some(*t),
        ..Default::default()
    };
    let t0 = std::time::Instant::now();
    let out = crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui));
    let built = t0.elapsed().as_secs_f64() * 1000.0;
    if std::env::var_os("PERF_COUNT").is_some() {
        let (mut paths, mut pts, mut other) = (0, 0, 0);
        count(
            &out.shapes
                .iter()
                .map(|c| c.shape.clone())
                .collect::<Vec<_>>(),
            &mut paths,
            &mut pts,
            &mut other,
        );
        eprintln!("  shapes: {paths} paths with {pts} points, {other} others");
    }
    let _tris = ctx.tessellate(out.shapes, out.pixels_per_point);
    let total = t0.elapsed().as_secs_f64() * 1000.0;
    SPLIT.with(|s| {
        let mut s = s.borrow_mut();
        s.0 += built;
        s.1 += total - built;
        s.2 += 1;
    });
    total
}

struct Run {
    moves: usize,
    gen_s: f64,
    catch: Stats,
    catch_s: f64,
    idle: Stats,
    play: Stats,
}

fn measure(n_circles: usize) -> Run {
    let mut a = busy_project(n_circles);
    let t0 = std::time::Instant::now();
    crate::fuzz::settle(&mut a).expect("the toolpath settles");
    let gen_s = t0.elapsed().as_secs_f64();
    let moves = a.tp.state.output.as_ref().map_or(0, |o| o.moves.len());
    let ctx = egui::Context::default();
    let mut clock = 0.0;
    a.ui.step = crate::app::Step::Export;
    // the preview builds the cut simulation of the whole program in slices; every one of those frames counts
    let mut catch = vec![];
    let c0 = std::time::Instant::now();
    for _ in 0..20000 {
        catch.push(frame(&ctx, &mut a, &mut clock));
        if a.ui.v3.sim.is_some() && !a.ui.v3.catching_up && a.ui.v3.ver == a.tp.state.out_ver {
            break;
        }
    }
    let catch_s = c0.elapsed().as_secs_f64();
    assert!(!a.ui.v3.catching_up, "the simulation never caught up");
    // nothing moves: the cost of drawing the picture again
    SPLIT.with(|s| *s.borrow_mut() = (0.0, 0.0, 0));
    let idle: Vec<f64> = (0..60).map(|_| frame(&ctx, &mut a, &mut clock)).collect();
    SPLIT.with(|s| {
        let s = s.borrow();
        eprintln!(
            "  idle split: building the window {:.1} ms, tessellating {:.1} ms (per frame)",
            s.0 / s.2 as f64,
            s.1 / s.2 as f64
        );
    });
    // playing from the start at 200 times speed: the simulation has to cut as the cutter goes
    a.ui.v3.t = 0.0;
    a.ui.v3.playing = true;
    a.ui.v3.speed_idx = 4;
    let mut play = vec![];
    for _ in 0..120 {
        play.push(frame(&ctx, &mut a, &mut clock));
    }
    Run {
        moves,
        gen_s,
        catch: stats(catch),
        catch_s,
        idle: stats(idle),
        play: stats(play),
    }
}

fn report(name: &str, r: &Run) {
    eprintln!("{name}: {} moves (generated in {:.1} s)", r.moves, r.gen_s);
    eprintln!(
        "  catching up  {:>4} frames in {:>5.1} s   median {:>6.1} ms   p95 {:>6.1}   max {:>6.1}",
        r.catch.n, r.catch_s, r.catch.median, r.catch.p95, r.catch.max
    );
    eprintln!(
        "  idle         {:>4} frames             median {:>6.1} ms   p95 {:>6.1}   max {:>6.1}",
        r.idle.n, r.idle.median, r.idle.p95, r.idle.max
    );
    eprintln!(
        "  playing 200x {:>4} frames             median {:>6.1} ms   p95 {:>6.1}   max {:>6.1}",
        r.play.n, r.play.median, r.play.p95, r.play.max
    );
}

#[test]
fn the_preview_of_a_busy_toolpath_keeps_a_usable_frame_time() {
    // release: 12 circles, about 140,000 moves (measured on a laptop-class CPU: catching up 40 ms a frame, idle 40 ms, playing 17 ms);
    // a debug build is 10 times slower, so it only runs a small project to see that nothing breaks
    let release = !cfg!(debug_assertions);
    let r = measure(if release { 12 } else { 4 });
    report(
        if release {
            "12 circles"
        } else {
            "4 circles (debug build)"
        },
        &r,
    );
    assert!(
        r.moves > 20_000,
        "the project is busy enough to mean something: {} moves",
        r.moves
    );
    if release {
        // about four times what was measured: a slower machine passes, a frame that costs ten times more does not
        assert!(r.catch.max < 400.0, "a frame while the simulation catches up took {:.0} ms; it works in slices so the window keeps answering", r.catch.max);
        assert!(
            r.idle.median < 150.0,
            "drawing the picture again took {:.0} ms (median)",
            r.idle.median
        );
        assert!(
            r.play.p95 < 120.0,
            "playing at 200x: 1 frame in 20 took over {:.0} ms",
            r.play.p95
        );
    }
}

#[test]
fn the_split_view_with_a_busy_toolpath_costs_about_the_two_views_together() {
    let release = !cfg!(debug_assertions);
    let mut a = busy_project(if release { 12 } else { 4 });
    crate::fuzz::settle(&mut a).expect("the toolpath settles");
    let ctx = egui::Context::default();
    let mut clock = 0.0;
    // (step, split): the drawing alone, the 3D preview alone, and the two side by side
    let mut median_of = |a: &mut App, tab: (crate::app::Step, bool)| {
        (a.ui.step, a.ui.ops_split) = tab;
        for _ in 0..20000 {
            frame(&ctx, a, &mut clock);
            if tab.0 == crate::app::Step::Design
                || (a.ui.v3.sim.is_some()
                    && !a.ui.v3.catching_up
                    && a.ui.v3.ver == a.tp.state.out_ver)
            {
                break;
            }
        }
        stats((0..40).map(|_| frame(&ctx, a, &mut clock)).collect()).median
    };
    let (d, p, sp) = (
        median_of(&mut a, (crate::app::Step::Design, false)),
        median_of(&mut a, (crate::app::Step::Export, false)),
        median_of(&mut a, (crate::app::Step::Operations, true)),
    );
    eprintln!("idle frame, median: 2D {d:.1} ms, 3D {p:.1} ms, split {sp:.1} ms");
    assert!(a.canvas.split_rect.is_some(), "the split view was drawn");
    if release {
        assert!(
            sp < 1.5 * (d + p) + 20.0,
            "the split view costs {sp:.0} ms where the two views alone cost {d:.0} and {p:.0}"
        );
    }
}

#[test]
#[ignore]
fn frame_times_for_small_medium_and_large_toolpaths() {
    for n in [4, 12, 30, 60] {
        let r = measure(n);
        report(&format!("{n} circles"), &r);
    }
}

/// An outside profile on a grid of `n` 8 mm squares (the spec's 2D scale benchmark).
fn grid_project(n: usize) -> App {
    let mut a = App::new(None);
    let cols = (n as f64).sqrt().ceil().max(1.0) as usize;
    let rows = n.div_ceil(cols);
    a.edit(None, |d| {
        d.stock.w = (cols as f64 * 12.0 + 20.0).max(100.0);
        d.stock.h = (rows as f64 * 12.0 + 20.0).max(100.0);
        d.stock.t = 12.0;
        let tool = d.tools[0].id.clone();
        let mut p = shapes::default_op_params(&tool);
        p.kind = patiocnc_core::opkind::OpKind::Outside;
        p.depth = 3.0;
        d.ops.push(Operation {
            name: String::new(),
            id: OperationId::from_wire(1).unwrap(),
            p,
        });
        d.oid = 1;
        d.act = OperationId::from_wire(1);
        d.loops.clear();
        for i in 0..n {
            let (col, row) = (i % cols, i / cols);
            let (x, y) = (10.0 + col as f64 * 12.0, 10.0 + row as f64 * 12.0);
            d.loops.push(shapes::new_rect(
                [x, y],
                [x + 8.0, y + 8.0],
                0.0,
                OperationId::from_wire(1),
            ));
        }
    });
    a
}

struct Split2d {
    rest: Stats,
    build_ms: f64,
    tess_ms: f64,
    left_ms: f64,
    objlist_ms: f64,
    canvas_ms: f64,
    updating: Stats,
    all_sel: Stats,
    moves: usize,
}

fn measure_2d(n: usize, frames: usize) -> Split2d {
    let mut a = grid_project(n);
    crate::fuzz::settle(&mut a).expect("the toolpath settles");
    let moves = a.tp.state.output.as_ref().map_or(0, |o| o.moves.len());
    let ctx = egui::Context::default();
    let mut clock = 0.0;
    a.ui.step = crate::app::Step::Design;
    // warm up layout & fit
    for _ in 0..3 {
        frame(&ctx, &mut a, &mut clock);
    }

    SPLIT.with(|s| *s.borrow_mut() = (0.0, 0.0, 0));
    let rest: Vec<f64> = (0..frames)
        .map(|_| frame(&ctx, &mut a, &mut clock))
        .collect();
    let (build_ms, tess_ms) = SPLIT.with(|s| {
        let s = s.borrow();
        let d = s.2.max(1) as f64;
        (s.0 / d, s.1 / d)
    });

    // finer timing split: left panel, object list alone, and 2D canvas alone
    let mut left_v = Vec::with_capacity(frames);
    let mut obj_v = Vec::with_capacity(frames);
    let mut canvas_v = Vec::with_capacity(frames);
    for _ in 0..frames {
        clock += 1.0 / 60.0;
        let inp = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            time: Some(clock),
            ..Default::default()
        };
        let t0 = std::time::Instant::now();
        let _ = crate::headless::run_ui(&ctx, inp, |root| {
            egui::Panel::left("perf_left")
                .exact_size(crate::LEFT_W)
                .show(root, |ui| crate::panels::left_panel(ui, &mut a));
        });
        left_v.push(t0.elapsed().as_secs_f64() * 1000.0);

        clock += 1.0 / 60.0;
        let inp = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            time: Some(clock),
            ..Default::default()
        };
        let mut asked = Vec::new();
        let t0 = std::time::Instant::now();
        let _ = crate::headless::run_ui(&ctx, inp, |root| {
            egui::Panel::left("perf_obj")
                .exact_size(crate::LEFT_W)
                .show(root, |ui| {
                    let (mut sel, ver) = (a.doc.selection().clone(), a.doc.edit_ver());
                    let _ = crate::objlist::section(ui, a.doc.data(), &mut sel, ver, &mut asked);
                });
        });
        obj_v.push(t0.elapsed().as_secs_f64() * 1000.0);

        clock += 1.0 / 60.0;
        let inp = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1500.0, 900.0),
            )),
            time: Some(clock),
            ..Default::default()
        };
        let t0 = std::time::Instant::now();
        let _ = crate::headless::run_ui(&ctx, inp, |ui| {
            egui::CentralPanel::default().show(ui, |ui| crate::canvas::canvas(ui, &mut a));
        });
        canvas_v.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    // updating state: toolpath on screen is stale while a new one is pending
    let saved_depth = a.doc.data().ops[0].p.depth;
    a.edit(None, |d| {
        d.ops[0].p.depth = saved_depth + 1.0;
    });
    a.after_doc_edit();
    a.tp.state.gen_pending = true;
    // prevent ui_frame from starting a background generation while measuring the stale-overlay frame
    let (_tx, job) = crate::jobs::Job::pending();
    a.tp.jobs.gen_job = Some(job);
    let updating: Vec<f64> = (0..frames)
        .map(|_| frame(&ctx, &mut a, &mut clock))
        .collect();
    a.tp.jobs.gen_job = None;
    a.tp.state.gen_pending = false;
    a.edit(None, |d| {
        d.ops[0].p.depth = saved_depth;
    });
    a.after_doc_edit();

    // all shapes selected
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    let all_sel: Vec<f64> = (0..frames)
        .map(|_| frame(&ctx, &mut a, &mut clock))
        .collect();

    Split2d {
        rest: stats(rest),
        build_ms,
        tess_ms,
        left_ms: stats(left_v).median,
        objlist_ms: stats(obj_v).median,
        canvas_ms: stats(canvas_v).median,
        updating: stats(updating),
        all_sel: stats(all_sel),
        moves,
    }
}

fn report_2d(n: usize, r: &Split2d) {
    eprintln!("2D {n} shapes ({} moves):", r.moves);
    eprintln!(
        "  at rest      median {:>6.1} ms  p95 {:>6.1}  max {:>6.1}  (build {:.1} + tess {:.1}; left {:.1}, objlist {:.1}, canvas {:.1})",
        r.rest.median, r.rest.p95, r.rest.max, r.build_ms, r.tess_ms, r.left_ms, r.objlist_ms, r.canvas_ms
    );
    eprintln!(
        "  updating     median {:>6.1} ms  p95 {:>6.1}  max {:>6.1}",
        r.updating.median, r.updating.p95, r.updating.max
    );
    eprintln!(
        "  all selected median {:>6.1} ms  p95 {:>6.1}  max {:>6.1}",
        r.all_sel.median, r.all_sel.p95, r.all_sel.max
    );
}

#[test]
fn the_2d_frame_baseline_runs() {
    let release = !cfg!(debug_assertions);
    let n = if release { 500 } else { 40 };
    let r = measure_2d(n, if release { 15 } else { 4 });
    report_2d(n, &r);
    assert!(r.moves > 0);
}

#[test]
#[ignore]
fn frame_times_2d_at_scale() {
    for n in [500, 2000, 5000] {
        let r = measure_2d(n, 20);
        report_2d(n, &r);
        if !cfg!(debug_assertions) {
            if n == 2000 {
                assert!(
                    r.rest.median <= 20.0,
                    "2000 shapes at rest median {:.1} ms > 20 ms",
                    r.rest.median
                );
            } else if n == 5000 {
                assert!(
                    r.rest.median <= 33.0,
                    "5000 shapes at rest median {:.1} ms > 33 ms",
                    r.rest.median
                );
                assert!(
                    r.updating.median <= 40.0,
                    "5000 shapes updating median {:.1} ms > 40 ms",
                    r.updating.median
                );
                assert!(
                    r.all_sel.median <= 40.0,
                    "5000 shapes all selected median {:.1} ms > 40 ms",
                    r.all_sel.median
                );
            }
        }
    }
}

#[test]
fn export_wait_baseline() {
    let mut a = App::new(None);
    let path = if cfg!(debug_assertions) {
        format!(
            "{}/../tests/data/outside_holes.project.json",
            env!("CARGO_MANIFEST_DIR")
        )
    } else {
        format!(
            "{}/../examples/projects/oval-sign.project.json",
            env!("CARGO_MANIFEST_DIR")
        )
    };
    a.open(&path);
    crate::fuzz::settle(&mut a).expect("initial toolpath settles");
    a.tp.state.checks.clear();
    a.tp.state.checks_ver = a.tp.state.out_ver;
    // Edit right before pressing Export: Export opens immediately without waiting for generation.
    a.edit(None, |d| {
        d.stock.t += 1.0;
    });
    a.after_doc_edit();
    let t0 = std::time::Instant::now();
    a.export_gcode_dialog();
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "export_wait_baseline: {ms:.2} ms (export_open={}, gen_stale={})",
        a.ui.win.export,
        a.gen_stale()
    );
    assert!(
        a.ui.win.export,
        "Export window must open immediately while updating"
    );
    assert!(
        a.gen_stale(),
        "Export must not block inside finish_generation"
    );
    assert!(
        ms < 50.0,
        "opening Export took {ms:.1} ms (must be < 50 ms)"
    );
}

#[test]
fn export_during_generation_keeps_frames_responsive_and_writes_snapshot() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.ctx = ctx.clone();
    let path = if cfg!(debug_assertions) {
        format!(
            "{}/../tests/data/outside_holes.project.json",
            env!("CARGO_MANIFEST_DIR")
        )
    } else {
        format!(
            "{}/../examples/projects/oval-sign.project.json",
            env!("CARGO_MANIFEST_DIR")
        )
    };
    a.open(&path);
    crate::fuzz::settle(&mut a).expect("initial toolpath settles");
    let before_gcode =
        a.tp.state
            .output
            .as_ref()
            .expect("initial output")
            .program_text();

    // Warm up the window (font atlas, initial layout, relief texture) before editing and exporting.
    let mut clock = 1.0;
    for _ in 0..2 {
        let _ = frame(&ctx, &mut a, &mut clock);
    }

    // Capture the snapshot as pressing Export… does, then make an edit while the file dialog is open.
    let snap = a.capture_export_snapshot().expect("snapshot");
    a.tp.export.export_snap = Some(snap);
    a.edit(None, |d| {
        d.ops[0].p.depth += 2.0;
    });
    a.after_doc_edit();
    a.export_gcode_dialog();
    assert!(a.ui.win.export);

    // Run frames while generation runs in the background; every frame must stay responsive.
    a.start_generation();
    let mut times = Vec::new();
    for _ in 0..8 {
        times.push(frame(&ctx, &mut a, &mut clock));
    }
    let max_ms = times.iter().copied().fold(0.0_f64, f64::max);
    eprintln!("export_during_generation frames: {times:?} (max {max_ms:.1} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            max_ms < 50.0,
            "frame during generation took {max_ms:.1} ms (>= 50 ms)"
        );
    }

    // Finish the file dialog while the newer edit exists: the file must match the captured snapshot.
    let out_path = std::env::temp_dir().join(format!(
        "patio-snap-export-{}.nc",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    a.finish_dialog(crate::app::DlgKind::ExportGcode, out_path.clone());
    for _ in 0..400 {
        if !a.poll_export() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let written = std::fs::read_to_string(&out_path).expect("snapshot written");
    assert_eq!(
        written, before_gcode,
        "export must write the captured snapshot, not the later edit"
    );
    let _ = std::fs::remove_file(&out_path);
}

#[test]
fn output_handoff_baseline() {
    let n = if cfg!(debug_assertions) { 4 } else { 12 };
    let mut a = busy_project(n);
    crate::fuzz::settle(&mut a).expect("toolpath settles");
    let out = a.tp.state.output.as_ref().expect("output");
    let t0 = std::time::Instant::now();
    let copy = std::sync::Arc::clone(out);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "output_handoff_baseline ({} moves): {ms:.4} ms",
        copy.moves.len()
    );
    assert!(std::sync::Arc::ptr_eq(out, &copy));
    assert_eq!(copy.moves.len(), out.moves.len());
}

#[test]
fn undo_memory_with_relief_baseline() {
    let mut d = shapes::blank_project().data;
    // 600,000-cell height map (~1.6 MB base64), the import limit described in the spec
    let hm_bytes = 600_000 * 2 * 4 / 3;
    d.relief = Some(patiocnc_core::model::Relief {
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
    d.loops = vec![shapes::new_rect([10.0, 10.0], [50.0, 50.0], 0.0, None)];
    let mut file = shapes::blank_project();
    file.data = d;
    let mut doc = patiocnc_core::document::Document::new(file, String::new());
    for _ in 0..60 {
        patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
            shapes::translate(&mut d.loops[0], 1.0, 0.0)
        })
        .unwrap();
    }
    let retained = doc.history().retained_bytes();
    eprintln!(
        "undo_memory_with_relief_baseline: {} steps, {:.3} MB retained by the history",
        doc.history().undo_len(),
        retained as f64 / (1024.0 * 1024.0)
    );
    assert_eq!(doc.history().undo_len(), 60);
    assert!(
        retained < hm_bytes,
        "the history keeps the moved shape, never a copy of the relief map"
    );
}
