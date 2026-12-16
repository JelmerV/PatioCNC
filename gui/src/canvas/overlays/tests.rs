use super::*;
use crate::app::actions::action;
use eframe::egui::{Rect, Vec2};
use patiocnc_core::model::Clamp;
use patiocnc_core::shapes;

/// An app with one clamp and one open line on the stock, and a view that shows them.
fn app() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops.clear();
        d.loops
            .extend(shapes::new_poly(&[[20.0, 20.0], [80.0, 40.0]], false, None));
        d.clamps.push(Clamp {
            x: 100.0,
            y: 10.0,
            w: 30.0,
            h: 20.0,
            height: 20.0,
        });
    });
    a.canvas.fit_pending = false;
    a.canvas.view_touched = true;
    a.canvas.scale = 2.0;
    a.canvas.offset = Vec2::new(0.0, 700.0);
    a
}

/// Runs one frame of the canvas and gives the ids of the overlays it painted, in order.
fn painted(a: &mut App) -> Vec<&'static str> {
    let ctx = egui::Context::default();
    trace::take();
    let _ = crate::headless::run_ui(
        &ctx,
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 800.0))),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| crate::canvas::canvas(ui, a));
        },
    );
    trace::take()
}

/// What the registry says a frame paints now: the shown overlays, in registry order.
fn expected(a: &App) -> Vec<&'static str> {
    OVERLAYS
        .iter()
        .filter(|o| o.shown(a))
        .map(|o| o.id)
        .collect()
}

#[test]
fn ids_are_unique_and_the_registry_is_in_paint_order() {
    for (i, o) in OVERLAYS.iter().enumerate() {
        assert!(!o.id.is_empty() && !o.steps.is_empty(), "{}", o.id);
        assert!(OVERLAYS[..i].iter().all(|p| p.id != o.id), "{} twice", o.id);
        // the slice is the paint order: a later entry never goes in an earlier layer
        if let Some(p) = OVERLAYS[..i].last() {
            assert!(p.layer <= o.layer, "{} before {}", p.id, o.id);
        }
    }
    let switched: Vec<ActionId> = OVERLAYS
        .iter()
        .filter_map(|o| o.switch.as_ref())
        .map(|s| s.action)
        .collect();
    for (i, a) in switched.iter().enumerate() {
        assert!(!switched[..i].contains(a), "{a:?} switches two overlays");
    }
}

/// The View menu's toggle of an overlay is its switch: the same label, the same check, and running it shows or hides the
/// overlay.
#[test]
fn every_switch_is_its_toggle_action_and_turns_its_overlay_on_and_off() {
    let ctx = egui::Context::default();
    for o in OVERLAYS.iter().filter(|o| o.switch.is_some()) {
        let s = o.switch();
        let act = action(s.action);
        assert_eq!(act.label, s.label, "{}", o.id);
        let mut a = app();
        a.ui.step = o.steps[0];
        let before = o.shown(&a);
        assert_eq!(act.checked.map(|c| c(&a)), Some((s.on)(&a)), "{}", o.id);
        a.run_action(&ctx, s.action);
        assert_eq!(o.shown(&a), !before, "{} after its action", o.id);
        assert_eq!(act.checked.map(|c| c(&a)), Some((s.on)(&a)), "{}", o.id);
        o.flip(&mut a);
        assert_eq!(o.shown(&a), before, "{} flipped back", o.id);
    }
}

/// A frame paints exactly the overlays that are shown, in registry order; each step shows its own.
#[test]
fn a_frame_paints_the_shown_overlays_in_registry_order() {
    let mut a = app();
    a.canvas.overlays.open_ends = true;
    let got = painted(&mut a);
    assert_eq!(got, expected(&a));
    for id in ["clamps", "check_markers", "loose_ends"] {
        assert!(got.contains(&id), "{id} in Design: {got:?}");
    }
    // Operations has no check markers; a switch that is off paints nothing
    a.ui.step = Step::Operations;
    a.canvas.overlays.clamps = false;
    let got = painted(&mut a);
    assert_eq!(got, expected(&a));
    assert!(
        !got.contains(&"check_markers") && !got.contains(&"clamps"),
        "{got:?}"
    );
    assert!(of("check_markers").is_some_and(|o| !o.shown(&a)));
}
