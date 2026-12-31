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
        a.canvas.overlays.toolpath = true;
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

/// The joints overlay reads joints found once per document version, selection and window setting: idle frames find
/// nothing again, a new selection or an edit does.
#[test]
fn the_joints_are_found_once_per_edit_selection_and_setting() {
    use patiocnc_core::settings::{FieldContext, FieldValue};
    use patiocnc_core::tools::fit_joints as fj;
    use std::sync::Arc;
    let mut a = crate::fitjoints::box_sample();
    a.canvas.fit_pending = false;
    a.canvas.view_touched = true;
    a.canvas.scale = 1.0;
    a.canvas.offset = Vec2::new(0.0, 700.0);
    // loose shapes, the window shut: nothing to show
    assert!(a.joint_marks().is_none());
    a.tools.host.open = Some(fj::ID);
    let open = a.joint_marks();
    assert_eq!(open.as_ref().as_ref().map(|f| f.marks.len()), Some(24));
    assert!(painted(&mut a).contains(&"joints"));
    painted(&mut a);
    assert!(Arc::ptr_eq(&open, &a.joint_marks()), "idle frames reuse it");
    let ctx = FieldContext::default();
    assert!(a
        .tools
        .host
        .set(fj::ID, fj::DEPTH_OFFSET, FieldValue::Length(0.5), &ctx));
    let deeper = a.joint_marks();
    assert!(
        !Arc::ptr_eq(&open, &deeper),
        "a new setting finds them again"
    );
    // OK: a fitted set, shown with the window shut while it is selected
    assert!(a.apply_shape_tool(fj::ID));
    let set = a.joint_marks();
    assert!(set.as_ref().as_ref().is_some_and(|f| f.set.is_some()));
    painted(&mut a);
    painted(&mut a);
    assert!(Arc::ptr_eq(&set, &a.joint_marks()), "idle frames reuse it");
    let one: patiocnc_core::selection::Selection =
        a.doc.data().loops.iter().take(1).map(|l| l.id).collect();
    a.doc.set_selection(one);
    let part = a.joint_marks();
    assert!(
        !Arc::ptr_eq(&set, &part),
        "a new selection finds them again"
    );
    a.edit(None, |d| d.stock.t = 6.0);
    assert!(
        !Arc::ptr_eq(&part, &a.joint_marks()),
        "an edit finds them again"
    );
    // the switch hides it
    a.canvas.overlays.joints = false;
    assert!(!painted(&mut a).contains(&"joints"));
}

#[test]
fn machining_overlays_follow_step_changes_and_allow_manual_toggling() {
    let mut a = app();
    for step in [Step::Design, Step::Operations, Step::Design] {
        a.ui.step = step;
        a.canvas.enter_step(step);
        for id in ["tabs", "toolpath", "cut_cues"] {
            assert_eq!(expected(&a).contains(&id), step == Step::Operations, "{id}");
        }
        TOOLPATH.flip(&mut a);
        a.canvas.enter_step(step);
        assert_eq!(expected(&a).contains(&"tabs"), step == Step::Design);
        TOOLPATH.flip(&mut a);
    }
}

/// An app whose first line is cut by a weaving flute that tapers.
fn fluted() -> App {
    use patiocnc_core::flute::{Curve, Flute, Profile, Shape, Wave};
    let mut a = app();
    a.edit(None, |d| {
        let ball = d.tools.iter().find(|t| t.shape == "ball").unwrap();
        let mut p = shapes::default_op_params(&ball.id);
        p.kind = patiocnc_core::opkind::OpKind::Flute;
        p.depth = 2.0;
        p.flute = Some(Flute {
            profile: Profile::Taper {
                inl: 20.0,
                out: 5.0,
                curve: Curve::Linear,
            },
            side: Some(Wave {
                shape: Shape::Sine,
                amp: 3.0,
                len: 15.0,
                phase: 0.0,
            }),
            ..Flute::default()
        });
        d.ops.clear();
        d.oid = 0;
        let id = d.new_operation_id();
        d.ops.push(patiocnc_core::model::Operation {
            name: String::new(),
            id,
            p,
        });
        d.act = Some(id);
        d.loops[0].ops = vec![id];
    });
    a
}

/// The paths of the flutes are found once per edit, and shown until a toolpath shows the same: hiding the toolpaths, changing the
/// operation or having none brings them back.
#[test]
fn flute_patterns_show_until_their_toolpath_does() {
    use std::sync::Arc;
    let mut a = fluted();
    let first = a.flute_paths();
    assert_eq!((first.len(), first[0].woven.len()), (1, 1));
    assert_eq!(first[0].ins.len(), 1);
    assert!(painted(&mut a).contains(&"flute_paths"));
    assert!(
        Arc::ptr_eq(&first, &a.flute_paths()),
        "idle frames reuse it"
    );

    let op = a.doc.data().ops[0].clone();
    a.canvas.overlays.toolpath = true;
    let shown = |a: &App, stale: Option<&std::collections::BTreeSet<usize>>| {
        flute::has_toolpath(a, &op, stale)
    };
    assert!(!shown(&a, None), "nothing generated yet");
    a.tp.state.output = Some(Arc::new(
        patiocnc_core::generate(a.doc.data(), patiocnc_core::Units::Metric).unwrap(),
    ));
    a.tp.state.out_from = Some(Arc::new(a.doc.data().clone()));
    assert!(shown(&a, None) && shown(&a, Some(&Default::default())));
    assert!(!shown(&a, Some(&[0].into())), "out of date");
    a.canvas.overlays.toolpath = false;
    assert!(!shown(&a, None), "the toolpaths are hidden");

    // a flip is an edit: the paths are found again and the profile is read from the other end
    let line = a.doc.data().loops[0].id;
    a.edit(None, |d| {
        d.ops[0].p.flute.as_mut().unwrap().toggle_flip(&[line])
    });
    let turned = a.flute_paths();
    assert_eq!(first[0].ins[0].0, [20.0, 20.0]);
    assert_eq!(turned[0].ins[0].0, [80.0, 40.0]);

    a.canvas.overlays.flute = false;
    assert!(!painted(&mut a).contains(&"flute_paths"));
}

/// The lines of a sheet stand where that sheet lies, also when it was moved or has another place in the list than when the toolpath was
/// made, and those of a sheet that is gone nowhere.
#[test]
fn a_toolpath_is_drawn_where_its_own_sheet_lies() {
    let mut a = app();
    a.edit(None, |d| {
        let mut tool = patiocnc_core::setup::starter_tools(Default::default());
        d.tools.append(&mut tool);
        d.loops.clear();
        for x in [40., 120.] {
            d.loops.push(shapes::new_circle([x, 60.], 15., None));
            patiocnc_core::ids::normalize(d);
            let shape = d.loops.last().unwrap().id;
            shapes::add_inlay(d, &[shape].into_iter().collect());
            let n = d.ops.len();
            let (pocket, plug) = (d.ops[n - 2].id, d.ops[n - 1].id);
            let own = patiocnc_core::sheets::PlugPlace::OwnBoard;
            shapes::put_plug_on_sheet(d, pocket, plug, &own).unwrap();
        }
    });
    a.regenerate();
    assert_eq!(a.tp.state.parts(), 3, "{:?}", a.tp.state.gen_error);
    a.ui.step = crate::app::Step::Operations;
    let (first, second) = (a.doc.data().sheets[0].id, a.doc.data().sheets[1].id);
    let at = |a: &App| a.part_places();
    let was = at(&a);
    assert_eq!(was[0], Some([0., 0.]));
    a.edit(None, |d| {
        d.sheets.swap(0, 1);
        let moved = d.sheets.iter_mut().find(|s| s.id == first).unwrap();
        (moved.x, moved.y) = (moved.x + 5., 500.);
    });
    assert!(a.gen_stale());
    let moved = was[1].map(|p| [p[0] + 5., 500.]);
    assert_eq!(at(&a), [was[0], moved, was[2]]);
    a.edit(None, |d| d.sheets.retain(|s| s.id != second));
    assert_eq!(at(&a), [was[0], moved, None]);
}
