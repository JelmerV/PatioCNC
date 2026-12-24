//! The 2D view of a drawing as loose shapes against the same drawing grouped, frame by frame in turn, so that whatever else the
//! machine does slows both. The pointer moves over the drawing, as it does while someone works.
use super::{stats, Stats};
use crate::app::{App, Step};
use eframe::egui::{self, Pos2, Vec2};
use patiocnc_core::model::ProjectData;
use patiocnc_core::{parts, shapes};

const SIZE: Vec2 = Vec2::new(1500.0, 900.0);

/// The processor time this thread has used, in milliseconds, so that other programs on the machine do not count; elsewhere than on
/// Linux the time on the clock.
#[cfg(target_os = "linux")]
fn now_ms() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct TimeSpec {
        seconds: std::ffi::c_long,
        nanos: std::ffi::c_long,
    }
    extern "C" {
        fn clock_gettime(clock: std::ffi::c_int, now: *mut TimeSpec) -> std::ffi::c_int;
    }
    const THREAD_CPU_TIME: std::ffi::c_int = 3;
    let mut t = TimeSpec::default();
    // SAFETY: `t` is a `timespec` as 64-bit Linux lays it out, and lives through the call
    let failed = unsafe { clock_gettime(THREAD_CPU_TIME, &raw mut t) };
    assert_eq!(failed, 0);
    t.seconds as f64 * 1e3 + t.nanos as f64 / 1e6
}
#[cfg(not(target_os = "linux"))]
fn now_ms() -> f64 {
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_secs_f64() * 1e3
}

/// The star map of the website's gallery: 1,010 shapes, most of them drill points.
fn star_map() -> ProjectData {
    let path = format!(
        "{}/../website/gallery/star-map.project.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(path).expect("the star map");
    let file = patiocnc_core::load_project(&text).expect("the star map opens");
    file.data
}

/// `n` wavy outlines of 400 points, 60 mm wide, over each other.
fn outlines(n: usize) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (600.0, 400.0);
    d.loops.clear();
    for i in 0..n {
        let at = [40.0 + (i % 25) as f64 * 21.0, 40.0 + (i / 25) as f64 * 16.0];
        let pts: Vec<[f64; 2]> = (0..400)
            .map(|k| {
                let t = k as f64 / 400.0 * std::f64::consts::TAU;
                let r = 30.0 + 2.0 * (t * 9.0).sin();
                [at[0] + r * t.cos(), at[1] + r * t.sin()]
            })
            .collect();
        d.loops.extend(shapes::new_poly(&pts, true, None));
    }
    d
}

struct View2d {
    app: App,
    ctx: egui::Context,
    clock: f64,
}

impl View2d {
    fn new(d: ProjectData, grouped: bool, step: Step) -> Self {
        let mut app = App::new(None);
        app.edit(None, |now| {
            *now = d;
            // the drawing alone: no toolpath is made while the frames are timed
            now.ops.clear();
            for l in &mut now.loops {
                l.ops.clear();
            }
            patiocnc_core::ids::normalize(now);
            if grouped {
                let all = now.loops.iter().map(|l| l.id).collect();
                parts::make_part(now, &all, "All").expect("a group");
            }
        });
        app.ui.step = step;
        let mut v = Self {
            app,
            ctx: egui::Context::default(),
            clock: 0.0,
        };
        for i in 0..5 {
            v.frame(i);
        }
        v
    }

    /// Puts the point `at` (mm) in the middle of the canvas, at `scale` pixels per mm.
    fn look(&mut self, at: [f64; 2], scale: f32) {
        let c = &mut self.app.canvas;
        let middle = Vec2::new((c.canvas_right - c.canvas_left) / 2.0, SIZE.y / 2.0 - 40.0);
        c.scale = scale;
        c.offset = middle - Vec2::new(at[0] as f32, -at[1] as f32) * scale;
        c.view_touched = true;
        for i in 0..3 {
            self.frame(i);
        }
    }

    /// One frame with the pointer somewhere else on the canvas; the milliseconds of work until its triangles are made.
    fn frame(&mut self, i: usize) -> f64 {
        self.clock += 1.0 / 60.0;
        let at = Pos2::new(700.0 + (i * 7 % 60) as f32, 420.0 + (i * 3 % 40) as f32);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, SIZE)),
            time: Some(self.clock),
            events: vec![egui::Event::PointerMoved(at)],
            ..Default::default()
        };
        let app = &mut self.app;
        let start = now_ms();
        let out = crate::headless::run_ui(&self.ctx, input, |ui| app.ui_frame(ui));
        std::hint::black_box(self.ctx.tessellate(out.shapes, out.pixels_per_point));
        now_ms() - start
    }
}

/// `zooming`: the scale is another one in every frame, so that nothing kept of the frame before is of use.
fn compare(
    d: &ProjectData,
    step: Step,
    look: Option<([f64; 2], f32)>,
    zooming: bool,
    n: usize,
) -> [Stats; 2] {
    let kinds = match std::env::var("PERF_ONLY").as_deref() {
        Ok("loose") => [false; 2],
        Ok("grouped") => [true; 2],
        _ => [false, true],
    };
    let mut views = kinds.map(|grouped| View2d::new(d.clone(), grouped, step));
    if let Some((at, scale)) = look {
        views.iter_mut().for_each(|v| v.look(at, scale));
    }
    let mut ms = [vec![], vec![]];
    for i in 0..n {
        for k in [i % 2, 1 - i % 2] {
            if zooming {
                views[k].app.canvas.scale *= if i % 4 < 2 { 1.01 } else { 1.0 / 1.01 };
            }
            ms[k].push(views[k].frame(i));
        }
    }
    ms.map(stats)
}

/// `cargo test --release -p patiocnc-gui perf::groups -- --ignored --nocapture`
///
/// To compare two versions of the program, `PERF_ONLY=loose` or `PERF_ONLY=grouped` draws that kind in both columns: how much memory one
/// kind asks for changes how long the other takes to get its own.
#[test]
#[ignore]
fn a_grouped_drawing_is_drawn_as_fast_as_a_loose_one() {
    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let n = std::env::var("PERF_FRAMES").map_or(60, |n| n.parse().expect("a number"));
    let mut slow = vec![];
    for (name, d) in [("star map", star_map()), ("500 outlines", outlines(500))] {
        let l = &d.loops[d.loops.len() / 2];
        let on = [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S];
        for (step, at) in [(Step::Design, "Design"), (Step::Operations, "Operations")] {
            for (zoom, look, zooming) in [
                ("at fit", None, false),
                ("at 20 px/mm", Some((on, 20.0)), false),
                ("at the closest zoom", Some((on, 500.0)), false),
                ("zooming near fit", None, true),
            ] {
                let [loose, grouped] = compare(&d, step, look, zooming, n);
                eprintln!(
                    "{name}, {at} {zoom}: loose {:.2} ms (p95 {:.2}), grouped {:.2} ms (p95 {:.2}); load {}",
                    loose.median, loose.p95, grouped.median, grouped.p95, load().trim()
                );
                if !zooming && grouped.median > 1.1 * loose.median + 0.5 {
                    slow.push(format!("{name}, {at} {zoom}"));
                }
            }
        }
    }
    if !cfg!(debug_assertions) {
        assert!(slow.is_empty(), "slower than loose shapes: {slow:?}");
    }
}

/// What the kept triangles of a grouped drawing take, at every zoom from far out to the closest.
#[test]
#[ignore]
fn the_kept_triangles_take_this_much() {
    for (name, d) in [("star map", star_map()), ("500 outlines", outlines(500))] {
        let l = &d.loops[d.loops.len() / 2];
        let on = [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S];
        for (step, at) in [(Step::Design, "Design"), (Step::Operations, "Operations")] {
            let mut v = View2d::new(d.clone(), true, step);
            let kept = |v: &View2d| v.app.memos.placed_mesh.bytes() as f64 / 1e6;
            let fit = kept(&v);
            let mut most = (0.0, 0.0);
            let mut scale = 0.5;
            while scale <= 500.0 {
                v.look(on, scale);
                let mb = kept(&v);
                if mb > most.0 {
                    most = (mb, scale);
                }
                scale *= 1.5;
            }
            eprintln!(
                "{name}, {at}: {fit:.1} MB at fit, at most {:.1} MB, at {:.1} px/mm",
                most.0, most.1
            );
        }
    }
}
