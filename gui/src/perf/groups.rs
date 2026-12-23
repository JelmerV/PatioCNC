//! The 2D view of a drawing as loose shapes against the same drawing grouped, frame by frame in turn, so that whatever else the
//! machine does slows both. The pointer moves over the drawing, as it does while someone works.
use super::{stats, Stats};
use crate::app::{App, Step};
use eframe::egui::{self, Pos2, Vec2};
use patiocnc_core::model::ProjectData;
use patiocnc_core::{parts, shapes};

const SIZE: Vec2 = Vec2::new(1500.0, 900.0);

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

    /// One frame with the pointer somewhere else on the canvas; the milliseconds until its triangles are made.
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
        let start = std::time::Instant::now();
        let out = crate::headless::run_ui(&self.ctx, input, |ui| app.ui_frame(ui));
        std::hint::black_box(self.ctx.tessellate(out.shapes, out.pixels_per_point));
        start.elapsed().as_secs_f64() * 1000.0
    }
}

fn compare(d: &ProjectData, step: Step, look: Option<([f64; 2], f32)>, n: usize) -> [Stats; 2] {
    let mut views = [false, true].map(|grouped| View2d::new(d.clone(), grouped, step));
    if let Some((at, scale)) = look {
        views.iter_mut().for_each(|v| v.look(at, scale));
    }
    let mut ms = [vec![], vec![]];
    for i in 0..n {
        for k in [i % 2, 1 - i % 2] {
            ms[k].push(views[k].frame(i));
        }
    }
    ms.map(stats)
}

/// `cargo test --release -p patiocnc-gui perf::groups -- --ignored --nocapture`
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
            for (zoom, look) in [
                ("at fit", None),
                ("at 20 px/mm", Some((on, 20.0))),
                ("at the closest zoom", Some((on, 500.0))),
            ] {
                let [loose, grouped] = compare(&d, step, look, n);
                eprintln!(
                    "{name}, {at} {zoom}: loose {:.2} ms (p95 {:.2}), grouped {:.2} ms (p95 {:.2}); load {}",
                    loose.median, loose.p95, grouped.median, grouped.p95, load().trim()
                );
                if grouped.median > 1.1 * loose.median + 0.5 {
                    slow.push(format!("{name}, {at} {zoom}"));
                }
            }
        }
    }
    if !cfg!(debug_assertions) {
        assert!(slow.is_empty(), "slower than loose shapes: {slow:?}");
    }
}
