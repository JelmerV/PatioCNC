//! The status bar's zones (W9): the same places in every step and at both text scales, and still when a toolpath is being worked out.
use super::*;
use crate::app::{Mode, Step};
use eframe::egui::{Pos2, Shape};

/// An app with two operations whose toolpath is in, drawn with the app's own style at text size `size` (the theme's default when None).
fn app(size: Option<f32>) -> (App, egui::Context) {
    let mut a = App::new(None);
    a.open(&format!(
        "{}/../tests/data/two_ops_toolchange.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    a.answer_tool_question(crate::toolask::Answer::Keep);
    if let Some(px) = size {
        a.ui.theme.size = px;
    }
    let ctx = egui::Context::default();
    crate::theme::apply_style(&ctx, &a.ui.theme);
    crate::theme::apply_fonts(&ctx, false);
    (a, ctx)
}

/// Draws a few frames at 1354 × 640 and returns the last frame's zones and texts (with their rectangles on screen).
fn draw(a: &mut App, ctx: &egui::Context, t0: f64) -> (Zones, Vec<(String, Rect)>) {
    let mut last = None;
    for i in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
            time: Some(t0 + 0.1 * i as f64),
            ..Default::default()
        };
        last = Some(crate::headless::run_ui(ctx, input, |ui| a.ui_frame(ui)));
        if i == 0 {
            a.finish_generation();
            a.finish_checks();
        }
    }
    let z = last_zones(ctx).expect("the status bar was drawn");
    let texts = last
        .unwrap()
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Text(t) if !t.galley.text().trim().is_empty() => Some((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect();
    (z, texts)
}

#[test]
fn the_zones_start_at_the_same_x_in_every_step_and_at_both_text_scales() {
    let mut by_size = vec![];
    for size in [None, Some(22.0)] {
        let mut seen: Vec<(Step, Zones)> = vec![];
        for step in patiocnc_core::workflow::STEPS {
            let (mut a, ctx) = app(size);
            a.ui.step = step;
            let (z, texts) = draw(&mut a, &ctx, 0.0);
            assert!(
                z.left.min.x < z.middle.min.x
                    && z.middle.min.x < z.right.min.x
                    && z.right.width() > 200.0,
                "{step:?} {size:?}: {z:?}"
            );
            // the right zone has the save state and the time, the left one the hint of the view
            let inside = |zone: Rect, text: &str| {
                texts
                    .iter()
                    .any(|(t, r)| t == text && zone.expand(1.0).contains(r.center()))
            };
            assert!(
                inside(z.right, tr("Saved")) || inside(z.right, tr("New project")),
                "{step:?} {size:?}: {texts:?}"
            );
            assert!(
                texts
                    .iter()
                    .any(|(t, r)| t.starts_with("Estimated time") && z.right.contains(r.center())),
                "{step:?} {size:?}"
            );
            let hint = super::hint(&ctx, &a).expect("navigation hints are on");
            assert!(
                texts
                    .iter()
                    .any(|(t, r)| hint.starts_with(t.trim_end_matches('…'))
                        && z.left.contains(r.center())),
                "{step:?} {size:?}: \"{hint}\" not in the left zone {:?}",
                z.left
            );
            seen.push((step, z));
        }
        let (first, z0) = seen[0];
        for (step, z) in &seen[1..] {
            for (name, a, b) in [
                ("left", z0.left.min.x, z.left.min.x),
                ("middle", z0.middle.min.x, z.middle.min.x),
                ("right", z0.right.min.x, z.right.min.x),
            ] {
                assert!(
                    (a - b).abs() < 0.5,
                    "{size:?}: the {name} zone starts at {a} in {first:?} but at {b} in {step:?}"
                );
            }
        }
        by_size.push(z0);
    }
    // the larger text was in effect (text scale 1.5): the zones it measures grew
    assert!(
        by_size[1].right.width() > by_size[0].right.width() + 30.0,
        "{by_size:?}"
    );
}

#[test]
fn the_middle_and_right_zones_get_what_they_need_and_the_hints_the_rest() {
    let needs = Needs {
        middle: 330.0,
        right: 600.0,
    };
    let z = zones(
        Rect::from_min_size(Pos2::new(7.0, 600.0), egui::vec2(1340.0, 20.0)),
        needs,
        1,
    );
    assert_eq!((z.middle.width(), z.right.width()), (330.0, 600.0));
    assert!((z.right.max.x - 1347.0).abs() < 0.01 && z.left.min.x == 7.0);
    // a narrow bar: each is capped at its share, the hints keep at least LEFT_SHARE of it
    for w in [662.0, 940.0, 1340.0, 1900.0] {
        let z = zones(
            Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 20.0)),
            needs,
            1,
        );
        assert!(z.left.width() >= w / 6.0, "{w}: {z:?}");
        assert!(
            z.left.max.x < z.middle.min.x && z.middle.max.x < z.right.min.x,
            "{w}: {z:?}"
        );
    }
}

/// The pointer readout is never cut: negative values in millimetres and in (fractional) inches, at text scale 1.5, fit the middle
/// zone whole, with their unit.
#[test]
fn the_pointer_readout_fits_whole_at_the_largest_text() {
    for inches in [false, true] {
        let (mut a, ctx) = app(Some(22.0));
        (a.ui.disp_in, a.ui.frac_in) = (inches, inches);
        a.ui.step = Step::Operations;
        let (z, _) = draw(&mut a, &ctx, 0.0);
        // the bottom left of the drawing, left of and under the stock's corner: both values negative
        let canvas = crate::canvas::central_rect(&ctx);
        // Stay below the stock even with the context row reserving vertical space.
        let over = canvas.left_bottom() + egui::vec2(30.0, -10.0);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
            time: Some(1.0),
            events: vec![egui::Event::PointerMoved(over)],
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
        let unit = if inches { " in" } else { " mm" };
        let shown = out.shapes.into_iter().find_map(|s| match s.shape {
            Shape::Text(t)
                if t.galley.text().starts_with("X ") && t.galley.text().contains("Y ") =>
            {
                Some((
                    t.galley.text().to_string(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                ))
            }
            _ => None,
        });
        let (text, r) = shown.unwrap_or_else(|| panic!("inches {inches}: no readout"));
        assert!(
            text.starts_with("X -") && text.contains("Y -") && text.ends_with(unit),
            "{text}"
        );
        assert!(
            z.middle.expand(0.5).contains_rect(r),
            "inches {inches}: \"{text}\" {r:?} is not inside {:?}",
            z.middle
        );
        assert!(!text.contains('…'), "{text}");
        // fixed decimals whatever the Fractions preference (on here with inches): 4 in inches, 2 in mm
        let decimals = if inches { 4 } else { 2 };
        assert!(!text.contains('/'), "no fraction: {text}");
        for v in text.split_whitespace().filter(|w| w.starts_with('-')) {
            assert_eq!(v.split('.').nth(1).map(str::len), Some(decimals), "{text}");
        }
        // and the widest readout the zone is measured for fits too: twice this machine's 300 mm, three figures (23.6 in: two)
        let [x, y] = if inches {
            ["X -99.9999 in", "Y -99.9999 in"]
        } else {
            ["X -999.99 mm", "Y -999.99 mm"]
        };
        let widest = if z.lines == 1 {
            format!("{x}  {y}")
        } else {
            x.to_string()
        };
        let font = egui::TextStyle::Monospace.resolve(&ctx.global_style());
        let w = ctx.fonts_mut(|f| {
            f.layout_no_wrap(widest.clone(), font, egui::Color32::WHITE)
                .size()
                .x
        });
        assert!(
            w <= z.middle.width(),
            "inches {inches}: {widest} is {w} wide, the zone {}",
            z.middle.width()
        );
    }
}

/// The texts of a frame whose centre is in `zone`, with whether each was cut short.
fn texts_in(out: &egui::FullOutput, zone: Rect) -> Vec<(String, bool)> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Text(t) if zone.contains(t.galley.rect.translate(t.pos.to_vec2()).center()) => {
                Some((t.galley.text().to_string(), t.galley.elided))
            }
            _ => None,
        })
        .collect()
}

/// In `code`, at text scale 1 and 1.5, 1354 wide: every tool's hint is drawn whole in the left zone, the longest hint there is fits
/// it, and the bar keeps its height and zones whichever tool is picked.
fn hints_are_whole(code: &str) {
    let modes = [
        Mode::Select,
        Mode::Node,
        Mode::Line,
        Mode::Path,
        Mode::Rect,
        Mode::Ellipse,
        Mode::Polygon,
        Mode::Point,
        Mode::Text,
        Mode::Trim,
        Mode::Measure,
    ];
    for size in [None, Some(22.0)] {
        let (mut a, ctx) = app(size);
        patiocnc_core::i18n::set_language(code);
        assert_eq!(
            tr("Saved") == "Saved",
            code == "en",
            "the language {code} is in use"
        );
        a.ui.step = Step::Design;
        let (z0, _) = draw(&mut a, &ctx, 0.0);
        for (i, mode) in modes.into_iter().enumerate() {
            for opt in 0..3 {
                a.choose_tool(mode);
                let s = &mut a.canvas.shapes;
                (s.circle_mode, s.point_grid, s.point_ring) = (
                    opt == 1,
                    opt == 2 && mode == Mode::Point,
                    opt == 2 && mode != Mode::Point,
                );
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
                    time: Some(1.0 + i as f64 + 0.1 * opt as f64),
                    ..Default::default()
                };
                let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
                let z = last_zones(&ctx).expect("drawn");
                assert_eq!(z, z0, "[{code}] {size:?} {mode:?}: the bar changed");
                let hint = crate::canvas::tool_hint(&a).expect("hints are on");
                let shown = texts_in(&out, z.left);
                assert!(
                    shown.iter().any(|(t, cut)| t == hint && !cut),
                    "[{code}] {size:?} {mode:?}: \"{hint}\" not whole in {shown:?}"
                );
            }
        }
        // the longest hint of all (the drags', the 3D view's) fits the lines the bar has
        let font = egui::TextStyle::Body.resolve(&ctx.global_style());
        for h in crate::canvas::HINTS {
            let rows = ctx.fonts_mut(|f| {
                f.layout(
                    tr(h).to_string(),
                    font.clone(),
                    egui::Color32::WHITE,
                    z0.left.width(),
                )
                .rows
                .len()
            });
            assert!(
                rows <= z0.lines,
                "[{code}] {size:?}: \"{}\" takes {rows} lines of {}",
                tr(h),
                z0.lines
            );
        }
    }
}

/// The child process of `the_longest_hint_is_whole_*`: the language is the whole process's, so each runs alone.
#[test]
fn hints_in_one_language() {
    if let Ok(code) = std::env::var("PATIOCNC_STATUS_LANG") {
        hints_are_whole(&code);
    }
}

fn in_child(code: &str) {
    let exe = std::env::current_exe().expect("the test binary");
    let out = std::process::Command::new(&exe)
        .args([
            "--exact",
            "panels::status::tests::hints_in_one_language",
            "--nocapture",
        ])
        .env("PATIOCNC_STATUS_LANG", code)
        .env(
            "PATIOCNC_CONFIG_DIR",
            std::env::temp_dir().join(format!("patiocnc-status-{code}")),
        )
        .output()
        .expect("the child ran");
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success() && log.contains("1 passed"),
        "{code}: {log}"
    );
}

#[test]
fn the_longest_hint_is_whole_en() {
    in_child("en");
}

#[test]
fn the_longest_hint_is_whole_it() {
    in_child("it");
}

/// The hints are in the status bar's left zone: no hint text is drawn inside the drawing or the 3D view.
#[test]
fn no_hint_text_is_drawn_inside_the_canvas() {
    let mut bad = vec![];
    for (step, mode, split) in [
        (Step::Design, Mode::Select, false),
        (Step::Design, Mode::Line, false),
        (Step::Operations, Mode::Select, true),
        (Step::Export, Mode::Select, false),
    ] {
        let (mut a, ctx, mut views) = (
            crate::audit::project_for_tests(),
            egui::Context::default(),
            vec![],
        );
        (a.ui.step, a.ui.ops_split) = (step, split);
        a.choose_tool(mode);
        let mut out = None;
        for i in 0..6 {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
                time: Some(0.1 * (i + 1) as f64),
                ..Default::default()
            };
            out = Some(crate::headless::run_ui(&ctx, input, |ui| {
                a.ui_frame(ui);
                views = [
                    Some(crate::canvas::central_rect(ui.ctx())),
                    a.canvas.split_rect,
                ]
                .to_vec();
            }));
        }
        let out = out.expect("drawn");
        let all = texts_in(&out, Rect::EVERYTHING);
        let rects: Vec<Rect> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => Some(t.galley.rect.translate(t.pos.to_vec2())),
                _ => None,
            })
            .collect();
        let of = |h: &str, t: &str| !t.trim().is_empty() && h.starts_with(t.trim_end_matches('…'));
        for h in [crate::canvas::tool_hint(&a), crate::canvas::view3d_hint(&a)]
            .into_iter()
            .flatten()
        {
            for ((t, _), r) in all.iter().zip(&rects) {
                if of(h, t) && views.iter().flatten().any(|v| v.intersects(*r)) {
                    bad.push(format!(
                        "{step:?} {mode:?}: \"{t}\" is drawn inside the view at {r:?}"
                    ));
                }
            }
        }
        // it is in the status bar's left zone instead
        let (hint, zone) = (hint(&ctx, &a), last_zones(&ctx));
        let left = zone.map(|z| texts_in(&out, z.left)).unwrap_or_default();
        if !left.iter().any(|(t, _)| hint.is_some_and(|h| of(h, t))) {
            bad.push(format!(
                "{step:?} {mode:?}: {hint:?} is not in the status bar's left zone {zone:?}"
            ));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn nothing_moves_when_a_toolpath_starts_being_worked_out() {
    let (mut a, ctx) = app(None);
    a.ui.step = Step::Operations;
    let (z0, t0) = draw(&mut a, &ctx, 0.0);
    let at = |texts: &[(String, Rect)], pre: &str| {
        texts
            .iter()
            .find(|(t, _)| t.starts_with(pre))
            .map(|(_, r)| r.min)
            .unwrap_or_else(|| panic!("no \"{pre}\" in {texts:?}"))
    };
    // a generation that has been running for a second: "Updating…" appears in the right zone, and the time is drawn faint
    a.tp.jobs.gen_started = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
    let (z1, t1) = draw(&mut a, &ctx, 1.0);
    a.tp.jobs.gen_started = None;
    assert_eq!(z0, z1);
    let updating = t1
        .iter()
        .find(|(t, _)| t == tr("Updating…"))
        .expect("the state says Updating…");
    assert!(z1.right.contains(updating.1.center()));
    for pre in ["Estimated time", tr("Saved")] {
        assert_eq!(at(&t0, pre), at(&t1, pre), "\"{pre}\" moved");
    }
}

#[test]
fn a_drawing_tool_puts_its_instructions_in_the_left_zone_and_the_pointer_in_the_middle() {
    let (mut a, ctx) = app(None);
    a.ui.step = Step::Design;
    a.choose_tool(Mode::Rect);
    let (z, _) = draw(&mut a, &ctx, 0.0);
    // the pointer over the drawing: its position from the work zero in the middle zone
    let over = Pos2::new(650.0, 300.0);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
        time: Some(1.0),
        events: vec![egui::Event::PointerMoved(over)],
        ..Default::default()
    };
    let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
    let texts: Vec<(String, Rect)> = out
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Text(t) => Some((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect();
    let hint = crate::canvas::tool_hint(&a).expect("a tool's instructions always show");
    assert!(hint.starts_with("Drag to draw"), "{hint}");
    assert!(
        texts
            .iter()
            .any(|(t, r)| hint.starts_with(t.trim_end_matches('…')) && z.left.contains(r.center())),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|(t, r)| t.starts_with("X ") && t.contains("Y ") && z.middle.contains(r.center())),
        "no pointer position in the middle zone {:?}: {texts:?}",
        z.middle
    );
}

#[test]
fn a_rounded_negative_zero_loses_its_sign() {
    assert_eq!(unsigned_zero(&format!("{:.2}", -0.001)), "0.00");
    assert_eq!(unsigned_zero(&format!("{:.4}", -0.00001)), "0.0000");
    assert_eq!(unsigned_zero("-0.50"), "-0.50");
    assert_eq!(unsigned_zero("-12.00"), "-12.00");
    assert_eq!(unsigned_zero("12.00"), "12.00");
}

/// In the split view a drawing tool keeps its instructions while the pointer crosses into the 3D half; the Select tool there shows
/// the 3D view's navigation hint.
#[test]
fn a_running_tool_keeps_its_instructions_over_the_3d_half() {
    let (mut a, ctx) = app(None);
    a.ui.step = Step::Design;
    draw(&mut a, &ctx, 0.0);
    let over = Pos2::new(650.0, 300.0);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
        time: Some(1.0),
        events: vec![egui::Event::PointerMoved(over)],
        ..Default::default()
    };
    crate::headless::run_ui(&ctx, input, |_| {});
    // the 3D half of the split is where the pointer is
    a.canvas.split_rect = Some(Rect::from_center_size(over, egui::vec2(100.0, 100.0)));
    assert!(a.pointer_in_3d(&ctx));
    assert_eq!(
        hint(&ctx, &a),
        crate::canvas::view3d_hint(&a),
        "Select: the 3D view's hint"
    );
    a.choose_tool(Mode::Rect);
    let tool = crate::canvas::tool_hint(&a);
    assert!(tool.is_some());
    assert_eq!(hint(&ctx, &a), tool, "a drawing tool keeps its own");
}

/// A picked Part feature says on how many instances it is picked while the pointer is over the drawing too (the middle zone then
/// reads the pointer, so the label goes before the hint).
#[test]
fn a_picked_part_feature_is_named_while_the_pointer_is_over_the_drawing() {
    let (mut a, ctx) = app(None);
    a.open(&format!(
        "{}/../tests/data/parts.project.json",
        env!("CARGO_MANIFEST_DIR")
    ));
    a.answer_tool_question(crate::toolask::Answer::Keep);
    a.ui.step = Step::Design;
    let feature = a.doc.data().parts[0].loops[0].id;
    a.doc
        .set_selection(patiocnc_core::selection::Selection::from([feature]));
    let label = patiocnc_core::parts::feature_label(a.doc.data(), a.doc.selection())
        .expect("a feature is picked");
    draw(&mut a, &ctx, 0.0);
    let over = Pos2::new(650.0, 300.0);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1354.0, 640.0))),
        time: Some(1.0),
        events: vec![egui::Event::PointerMoved(over)],
        ..Default::default()
    };
    let out = crate::headless::run_ui(&ctx, input, |ui| a.ui_frame(ui));
    let z = last_zones(&ctx).unwrap();
    let texts: Vec<(String, Rect)> = out
        .shapes
        .into_iter()
        .filter_map(|s| match s.shape {
            Shape::Text(t) => Some((
                t.galley.text().to_string(),
                t.galley.rect.translate(t.pos.to_vec2()),
            )),
            _ => None,
        })
        .collect();
    assert!(
        texts
            .iter()
            .any(|(t, r)| t.starts_with("X ") && z.middle.contains(r.center())),
        "the middle zone reads the pointer: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|(t, r)| t.starts_with(&label) && z.left.contains(r.center())),
        "{label:?} in the left zone: {texts:?}"
    );
}

#[test]
fn a_note_takes_the_left_and_middle_zones_whole_while_it_lasts() {
    let (mut a, ctx) = app(None);
    a.ui.step = Step::Design;
    a.choose_tool(Mode::Rect);
    let msg = "The tool list has only pens, and every operation but drawing needs a cutter: add an end mill or a V-bit \
               in the tool library to cut this job.";
    let (z, _) = draw(&mut a, &ctx, 0.0);
    a.ui.note = Some(msg.to_string());
    let (_, texts) = draw(&mut a, &ctx, 1.0);
    let both = z.left.union(z.middle);
    let (shown, r) = texts
        .iter()
        .find(|(t, _)| t.starts_with("The tool list"))
        .unwrap_or_else(|| panic!("no note: {texts:?}"));
    assert_eq!(
        shown.replace('\n', " "),
        msg.replace("\n", " "),
        "drawn whole"
    );
    assert!(both.expand(0.5).contains_rect(*r), "{r:?} not in {both:?}");
    assert!(
        r.width() > z.middle.width(),
        "wider than the readout's zone"
    );
    // the hint gives way to it, and comes back when it goes
    let hint = crate::canvas::tool_hint(&a).expect("the tool's instructions");
    assert!(
        !texts
            .iter()
            .any(|(t, _)| hint.starts_with(t.trim_end_matches('…'))),
        "{texts:?}"
    );
    let (_, later) = draw(&mut a, &ctx, 8.0);
    assert!(later
        .iter()
        .any(|(t, r)| hint.starts_with(t.trim_end_matches('…')) && z.left.contains(r.center())));
    assert!(!later.iter().any(|(t, _)| t.starts_with("The tool list")));
}
