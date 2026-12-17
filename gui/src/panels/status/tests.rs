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
    );
    assert_eq!((z.middle.width(), z.right.width()), (330.0, 600.0));
    assert!((z.right.max.x - 1347.0).abs() < 0.01 && z.left.min.x == 7.0);
    // a narrow bar: each is capped at its share, the hints keep at least a sixth of it
    for w in [662.0, 940.0, 1340.0, 1900.0] {
        let z = zones(Rect::from_min_size(Pos2::ZERO, egui::vec2(w, 20.0)), needs);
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
        let over = canvas.left_bottom() + egui::vec2(30.0, -60.0);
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
                if t.galley.text().starts_with("X ") && t.galley.text().contains("  Y ") =>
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
        // and the widest readout the zone is measured for fits too
        let widest = if inches {
            "X -999.9999  Y -999.9999 in"
        } else {
            "X -9999.99  Y -9999.99 mm"
        };
        let font = egui::TextStyle::Monospace.resolve(&ctx.global_style());
        let w = ctx.fonts_mut(|f| {
            f.layout_no_wrap(widest.into(), font, egui::Color32::WHITE)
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
        texts.iter().any(|(t, r)| t.starts_with("X ")
            && t.contains(" Y ")
            && z.middle.contains(r.center())),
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
