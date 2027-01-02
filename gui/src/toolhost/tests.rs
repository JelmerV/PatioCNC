//! The registered tools in the app (Ext 3, E1/E2): the action list reads the registry, the host's preview is the applied
//! result, Apply never writes a stale plan, and the tool keeps its values.
use super::*;

mod groups;
mod layout;
mod search;
use crate::app::actions::{action, ActionId, ACTIONS};
use crate::app::ToolWin;
use eframe::egui::{Pos2, Rect};
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes;
use patiocnc_core::tools::offset;

/// A rectangle 20 × 10 and a circle r = 4, both selected, and Offset open.
fn app() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [20.0, 10.0], 0.0, None),
            shapes::new_circle([50.0, 5.0], 4.0, None),
        ];
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a.open_tool_window(ToolWin::Shape(offset::ID));
    a
}

fn frame(a: &mut App) {
    let ctx = egui::Context::default();
    for i in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        let _ = crate::headless::run_pass(&ctx, input, |ctx| follow(ctx, a));
    }
}

fn set(a: &mut App, key: &str, v: FieldValue) {
    let t = tools::find(offset::ID).expect("registered");
    a.tools
        .host
        .values(t)
        .set(key, v, &FieldContext::default())
        .unwrap();
}

#[test]
fn every_registered_tool_has_one_action_built_from_its_descriptor() {
    for t in tools::REGISTRY {
        let d = t.descriptor();
        let acts: Vec<_> = ACTIONS
            .iter()
            .filter(|a| a.tool.is_some_and(|x| x.id == d.id))
            .collect();
        assert_eq!(acts.len(), 1, "{:?}", d.id);
        let a = acts[0];
        assert_eq!(a.label, d.name);
        assert_eq!(a.palette, Some(d.palette));
        assert_eq!(a.step, d.step);
    }
    // and no action names a tool the registry lacks
    for a in ACTIONS.iter().filter_map(|a| a.tool) {
        assert!(tools::find(a.id).is_some(), "{:?}", a.id);
    }
    let off = action(ActionId::Offset);
    assert_eq!(off.tool.map(|d| d.id), Some(offset::ID));
}

#[test]
fn the_offset_action_needs_a_selection_and_opens_the_host() {
    let ctx = egui::Context::default();
    let mut a = app();
    a.tools.host.close();
    a.doc.set_selection(Default::default());
    assert!((action(ActionId::Offset).why)(&a).is_some());
    a.run_action(&ctx, ActionId::Offset);
    assert!(a.tools.host.open.is_none());
    let first = a.doc.data().loops[0].id;
    a.doc.set_selection([first].into_iter().collect());
    assert!((action(ActionId::Offset).why)(&a).is_none());
    a.run_action(&ctx, ActionId::Offset);
    assert!(a.tool_window_open(ToolWin::Shape(offset::ID)));
    // another tool ends it: one tool at a time
    a.open_tool_window(ToolWin::Array);
    assert!(a.tools.host.open.is_none());
}

#[test]
fn the_preview_is_what_apply_writes() {
    let mut a = app();
    set(&mut a, offset::KEEP, FieldValue::Bool(true));
    frame(&mut a);
    assert_eq!(a.canvas.ghost.owner, "offset");
    let ghost = a.canvas.ghost.loops.clone();
    assert_eq!(ghost.len(), 2, "one result per shape");
    let before = a.doc.data().loops.len();
    assert!(a.apply_shape_tool(offset::ID));
    let added: Vec<_> = a.doc.data().loops[before..].to_vec();
    let strip = |v: &[patiocnc_core::model::LoopData]| -> Vec<Vec<i64>> {
        v.iter().map(|l| l.pts.to_vec()).collect()
    };
    assert_eq!(strip(&added), strip(&ghost));
    assert_eq!(
        a.doc.history().undo_label(a.doc.history().undo_len() - 1),
        "Offset"
    );
    // the result is selected, and one undo takes it back
    assert_eq!(a.doc.selection().len(), 2);
    a.do_undo();
    assert_eq!(a.doc.data().loops.len(), before);
}

#[test]
fn apply_after_a_change_writes_a_fresh_plan_not_the_shown_one() {
    let mut a = app();
    frame(&mut a);
    let shown = a.tools.host.plan.clone().expect("a plan for the preview");
    // the selection changes after the preview: Apply plans again for the circle alone
    let circle = a.doc.data().loops[1].id;
    a.doc.set_selection([circle].into_iter().collect());
    assert!(!patiocnc_core::commands::tools::is_current(
        &a.doc, &shown, None
    ));
    let before = a.doc.data().loops.len();
    assert!(a.apply_shape_tool(offset::ID));
    assert_eq!(
        a.doc.data().loops.len(),
        before + 1,
        "only the circle was offset"
    );
    // a changed setting is a new plan too
    let mut a = app();
    frame(&mut a);
    let k1 = a.tools.host.plan.as_ref().map(|p| p.key.clone());
    set(&mut a, offset::DISTANCE, FieldValue::Length(2.5));
    frame(&mut a);
    let k2 = a.tools.host.plan.as_ref().map(|p| p.key.clone());
    assert_ne!(k1, k2);
}

#[test]
fn notes_stay_with_the_tool_when_nothing_changed_and_values_are_kept() {
    let mut a = app();
    set(
        &mut a,
        offset::DIRECTION,
        FieldValue::Choice(offset::INWARD),
    );
    set(&mut a, offset::DISTANCE, FieldValue::Length(50.0));
    set(&mut a, offset::KEEP, FieldValue::Bool(false));
    let before = a.doc.data().clone();
    assert!(!a.apply_shape_tool(offset::ID));
    assert_eq!(a.doc.data(), &before);
    let note = a.tools.note_for("offset").expect("a note").clone();
    assert!(note.contains("too small"), "{note}");
    // closing and opening again keeps the values
    a.tools.host.close();
    a.open_tool_window(ToolWin::Shape(offset::ID));
    let t = tools::find(offset::ID).expect("registered");
    assert_eq!(a.tools.host.values(t).length(offset::DISTANCE), Some(50.0));
}

#[test]
fn a_tool_key_reads_as_a_shortcut() {
    let c = patiocnc_core::tools::Chord {
        command: true,
        shift: true,
        key: 'Q',
    };
    let s = crate::app::actions::chord(c).expect("a key");
    assert_eq!(
        s.text(),
        if cfg!(target_os = "macos") {
            "Cmd+Shift+Q"
        } else {
            "Ctrl+Shift+Q"
        }
    );
}

/// Two overlapping rectangles and a far circle, all selected.
fn three() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = vec![
            shapes::new_rect([0.0, 0.0], [20.0, 10.0], 0.0, None),
            shapes::new_rect([10.0, 0.0], [30.0, 10.0], 0.0, None),
            shapes::new_circle([80.0, 40.0], 4.0, None),
        ];
    });
    a.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a
}

#[test]
fn apply_ends_a_once_tool_after_a_change_and_keeps_it_open_with_a_note_otherwise() {
    use patiocnc_core::tools::combine;
    let mut a = three();
    let ids: Vec<_> = a.doc.data().loops.iter().map(|l| l.id).collect();
    // the two rectangles do not meet the circle: no intersection, the tool stays with the note
    a.open_tool_window(ToolWin::Shape(combine::ID));
    a.tools.host.set(
        combine::ID,
        combine::OP,
        FieldValue::Choice(combine::INTERSECT),
        &FieldContext::default(),
    );
    frame(&mut a);
    assert!(!a.apply_shape_tool(combine::ID));
    assert!(a.tools.host.is_open(combine::ID));
    assert!(a
        .tools
        .note_for("combine")
        .is_some_and(|n| n.contains("overlap")));
    // the two rectangles do: Apply makes one step and ends the tool
    a.doc.set_selection([ids[0], ids[1]].into_iter().collect());
    assert!(a.apply_shape_tool(combine::ID));
    assert!(a.tools.host.open.is_none());
    assert_eq!(
        a.doc.history().undo_label(a.doc.history().undo_len() - 1),
        "Combine shapes"
    );
    // a Repeat tool stays open after Apply
    let mut a = app();
    assert!(a.apply_shape_tool(offset::ID));
    assert!(a.tools.host.is_open(offset::ID));
}

#[test]
fn a_tool_without_what_it_needs_keeps_its_action_greyed_and_stays_shut() {
    use patiocnc_core::tools::{combine, corners};
    let ctx = egui::Context::default();
    let mut a = three();
    let circle = a.doc.data().loops[2].id;
    a.doc.set_selection([circle].into_iter().collect());
    assert!((action(ActionId::Combine).why)(&a).is_some());
    assert!(
        (action(ActionId::Corners).why)(&a).is_some(),
        "a circle has no corner"
    );
    a.run_action(&ctx, ActionId::Combine);
    assert!(a.tools.host.open.is_none());
    // two rectangles: both open
    let rect = a.doc.data().loops[0].id;
    let rect2 = a.doc.data().loops[1].id;
    a.doc.set_selection([rect, rect2].into_iter().collect());
    a.run_action(&ctx, ActionId::Corners);
    assert!(a.tools.host.is_open(corners::ID));
    a.run_action(&ctx, ActionId::Combine);
    assert!(a.tools.host.is_open(combine::ID), "one tool at a time");
}

#[test]
fn esc_ends_the_open_tool() {
    let mut a = app();
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0))),
        events: vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = crate::headless::run_pass(&ctx, input, |ctx| crate::canvas::handle_keys(ctx, &mut a));
    assert!(a.tools.host.open.is_none());
}

#[test]
fn clean_up_works_on_the_whole_drawing_and_its_message_goes_to_the_banner() {
    use patiocnc_core::tools::clean;
    let mut a = three();
    // a copy of the first rectangle: a duplicate
    a.edit(None, |d| {
        let mut c = d.loops[0].clone();
        c.id = patiocnc_core::ids::ObjectId::NONE;
        d.loops.push(c);
    });
    a.edit(None, |d| {
        patiocnc_core::ids::normalize(d);
    });
    a.doc.sel_mut().clear();
    a.open_tool_window(ToolWin::Shape(clean::ID));
    frame(&mut a);
    assert!(a.apply_shape_tool(clean::ID));
    assert_eq!(a.doc.data().loops.len(), 3);
    let banner = a.ui.error.clone().unwrap_or_default();
    assert!(banner.contains("duplicate"), "{banner}");
    assert!(
        a.tools.host.is_open(clean::ID),
        "Clean up stays open, to go again"
    );
}

#[test]
fn opening_another_tool_takes_the_first_ones_ghost_away() {
    let mut a = app();
    frame(&mut a);
    assert_eq!(a.canvas.ghost.owner, "offset");
    assert!(!a.canvas.ghost.loops.is_empty());
    // Align has no panel and draws no ghost: Offset's must not stay on the canvas under it
    a.open_tool_window(ToolWin::Shape(tools::align::ID));
    frame(&mut a);
    assert!(a.canvas.ghost.loops.is_empty() && a.canvas.ghost.hide.is_empty());
}

#[test]
fn align_buttons_commit_one_step_each_and_keep_the_selection() {
    let mut a = three();
    let sel = a.doc.selection().clone();
    let before = a.doc.history().undo_len();
    assert!(
        crate::align::align_selection(&mut a, false, 2),
        "to the stock's right edge"
    );
    assert!(
        crate::align::align_selection(&mut a, true, 5),
        "bottoms to each other"
    );
    assert!(crate::align::align_selection(&mut a, true, 6), "equal gaps");
    assert_eq!(a.doc.history().undo_len(), before + 3);
    assert_eq!(a.doc.selection(), &sel);
    assert_eq!(
        a.doc.history().undo_label(a.doc.history().undo_len() - 1),
        "Align"
    );
}

#[test]
fn a_kept_cutter_the_project_no_longer_has_goes_back_to_none() {
    use patiocnc_core::tools::corners;
    let mut a = three();
    let id = a.doc.data().tools[0].id.clone();
    let tools = a.doc.data().tools.clone();
    a.open_tool_window(ToolWin::Shape(corners::ID));
    assert!(a.tools.host.set(
        corners::ID,
        corners::TOOL,
        FieldValue::Tool(Some(id.clone())),
        &FieldContext { tools: &tools },
    ));
    // the cutter leaves the project (another project is opened, or it is deleted)
    a.edit(None, |d| d.tools.retain(|t| t.id != id));
    frame(&mut a);
    let v = a.tools.host.values_of(corners::ID).unwrap();
    assert_eq!(v.get(corners::TOOL), Some(&FieldValue::Tool(None)));
}

#[test]
fn the_box_tool_opened_on_a_box_edits_it_and_gives_the_own_values_back() {
    use patiocnc_core::model::Generated;
    use patiocnc_core::tools::boxes;
    let mut a = App::new(None);
    a.edit(None, |d| d.loops.clear());
    let t = tools::find(boxes::ID).expect("registered");
    let ctx = FieldContext::default();
    let size = |a: &mut App, k: &str, mm: f64| {
        assert!(a.tools.host.set(boxes::ID, k, FieldValue::Length(mm), &ctx));
    };
    a.open_tool_window(ToolWin::Shape(boxes::ID));
    size(&mut a, boxes::WIDTH, 120.0);
    size(&mut a, boxes::DEPTH, 80.0);
    size(&mut a, boxes::HEIGHT, 100.0);
    assert!(a.apply_shape_tool(boxes::ID), "a new box");
    let key = a
        .doc
        .data()
        .groups
        .last()
        .map(|g| g.id)
        .expect("the box's group");
    let plates = |a: &App| match a
        .doc
        .data()
        .groups
        .iter()
        .find(|g| g.id == key)
        .and_then(|g| g.generated.as_ref())
    {
        Some(Generated::Box(b)) => b.plates.len(),
        _ => 0,
    };
    assert_eq!(plates(&a), 5);
    // the person's own values differ from the box's
    a.open_tool_window(ToolWin::Shape(boxes::ID));
    size(&mut a, boxes::WIDTH, 200.0);
    let width = |a: &App| {
        a.tools
            .host
            .values_of(boxes::ID)
            .and_then(|v| v.length(boxes::WIDTH))
    };
    let one: Selection = a
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| l.grp == Some(key))
        .map(|l| l.id)
        .take(1)
        .collect();
    a.doc.set_selection(one);
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), Some(key));
    assert_eq!(width(&a), Some(120.0), "the box's own settings");
    assert!(a
        .tools
        .host
        .set(boxes::ID, boxes::DIV_W, FieldValue::Count(1), &ctx));
    let steps = a.doc.history().undo_len();
    let r = a.follow_reopen(t).expect("editing");
    assert!(a.apply_reopen(t, &r));
    assert_eq!(plates(&a), 6, "a divider more");
    assert_eq!(a.doc.history().undo_len(), steps + 1, "one step");
    assert!(!a.tools.host.is_open(boxes::ID), "Apply ends it");
    assert_eq!(width(&a), Some(200.0), "the person's own values are back");
    // nothing selected: the tool adds a new box again
    a.doc.set_selection(Selection::new());
    a.open_tool_window(ToolWin::Shape(boxes::ID));
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), None);
}

#[test]
fn fit_joints_makes_a_set_in_one_step_and_opened_on_it_fits_it_again_with_a_new_fit() {
    use patiocnc_core::model::Generated;
    use patiocnc_core::tools::fit_joints::{self as fj, FIT, LOOSE, SNUG};
    let mut a = crate::fitjoints::box_sample();
    let t = tools::find(fj::ID).expect("registered");
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), None, "loose shapes: a new set");
    let found = a.joint_marks();
    let found = found.as_ref().as_ref().expect("joints found");
    assert_eq!(
        found.summary(&|mm| format!("{mm} mm")),
        "3 mm design: 24 finger edges."
    );
    let steps = a.doc.history().undo_len();
    assert!(a.apply_shape_tool(fj::ID), "Apply fits them");
    assert_eq!(a.doc.history().undo_len(), steps + 1, "one step");
    assert!(!a.tools.host.is_open(fj::ID), "Apply ends the tool");
    let set = |a: &App| {
        a.doc.data().groups.iter().find_map(|g| match &g.generated {
            Some(Generated::FitJoints(r)) => Some((g.id, r.groups[0].fit)),
            _ => None,
        })
    };
    let (key, fit) = set(&a).expect("a fitted set");
    assert_eq!(fit, patiocnc_core::model::FitChoice::Snug);
    // the person's own values differ from the set's
    a.open_tool_window(ToolWin::Shape(fj::ID));
    let ctx = FieldContext::default();
    a.doc.set_selection(Selection::new());
    frame(&mut a);
    assert!(a
        .tools
        .host
        .set(fj::ID, FIT, FieldValue::Choice(LOOSE), &ctx));
    // the set selected (as a click selects it): the tool edits it with its own settings
    let members: Selection = a
        .doc
        .data()
        .loops
        .iter()
        .filter(|l| l.grp == Some(key))
        .map(|l| l.id)
        .collect();
    a.doc.set_selection(members.clone());
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), Some(key));
    let fit_of = |a: &App| a.tools.host.values_of(fj::ID).and_then(|v| v.choice(FIT));
    assert_eq!(fit_of(&a), Some(SNUG), "the set's own settings");
    assert!(a
        .tools
        .host
        .set(fj::ID, FIT, FieldValue::Choice(LOOSE), &ctx));
    // the sample has finger edges only, whose depth the fit leaves alone: an offset makes them deeper
    let deeper = FieldValue::Length(0.5);
    assert!(a.tools.host.set(fj::ID, fj::DEPTH_OFFSET, deeper, &ctx));
    let steps = a.doc.history().undo_len();
    let before = a.doc.data().loops.clone();
    let r = a.follow_reopen(t).expect("editing");
    assert!(a.apply_reopen(t, &r));
    assert_eq!(a.doc.history().undo_len(), steps + 1, "one step");
    assert_eq!(set(&a), Some((key, patiocnc_core::model::FitChoice::Loose)));
    assert_ne!(a.doc.data().loops, before, "deeper fingers");
    assert!(!a.tools.host.is_open(fj::ID), "Apply ends it");
    assert_eq!(a.doc.selection(), &members);
}

#[test]
fn fit_joints_choices_for_single_joints_start_again_on_another_selection() {
    use patiocnc_core::tools::fit_joints::{self as fj};
    let mut a = crate::fitjoints::box_sample();
    let all = a.doc.selection().clone();
    let features = |a: &App| match a
        .tools
        .host
        .values_of(fj::ID)
        .and_then(|v| v.get(fj::FEATURES).cloned())
    {
        Some(FieldValue::Text(s)) => s,
        other => panic!("{other:?}"),
    };
    let switch_first_off = |a: &mut App| {
        let key = a.joint_marks().as_ref().as_ref().expect("joints").rows[0].key;
        let v = a.tools.host.values_of(fj::ID).expect("values");
        let text = fj::with_feature(&v, key, false, None, false);
        let ctx = FieldContext::default();
        assert!(a
            .tools
            .host
            .set(fj::ID, fj::FEATURES, FieldValue::Text(text.clone()), &ctx));
        text
    };
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    let off = switch_first_off(&mut a);
    assert!(!off.is_empty());
    frame(&mut a);
    assert_eq!(features(&a), off, "the same selection keeps the choice");
    // shut and opened again on the same shapes: still there
    a.tools.host.close();
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    assert_eq!(features(&a), off);
    // other shapes: the choice made on the first ones is gone
    let three: Selection = all.iter().copied().take(3).collect();
    a.doc.set_selection(three);
    frame(&mut a);
    assert_eq!(features(&a), "");
    // fitted with a joint off, then selected with the rest: the set's choice comes with its shapes
    let off = switch_first_off(&mut a);
    assert!(a.apply_shape_tool(fj::ID));
    a.doc.set_selection(all);
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), None, "a set and more: a new set");
    assert_eq!(features(&a), off);
}

#[test]
fn fit_joints_says_why_a_changed_set_shows_nothing_and_fits_it_afresh() {
    use patiocnc_core::tools::fit_joints::{self as fj, Lost};
    let mut a = crate::fitjoints::box_sample();
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    assert!(a.apply_shape_tool(fj::ID));
    let members = a.doc.selection().clone();
    let key = a.doc.data().groups[0].id;
    a.edit(None, |d| d.loops[0].pts.moving()[0] += 2000);
    a.doc.set_selection(members);
    a.open_tool_window(ToolWin::Shape(fj::ID));
    frame(&mut a);
    assert_eq!(a.tools.host.editing(), Some(key));
    let lost = a.joint_marks().as_ref().as_ref().and_then(|f| f.lost);
    assert_eq!(lost, Some(Lost::Changed));
    let steps = a.doc.history().undo_len();
    assert!(a.fit_joints_afresh(key));
    assert_eq!(a.doc.history().undo_len(), steps + 1, "one step");
    assert!(!a.tools.host.is_open(fj::ID));
    let f = a.joint_marks();
    let f = f.as_ref().as_ref().expect("still a fitted set");
    assert_eq!((f.set, f.lost), (Some(key), None));
    assert!(f.marks.iter().all(|m| !m.lines.is_empty()));
}

/// The texts drawn in the last of a few frames of the inspector, where the open tool is.
fn panel_texts(a: &mut App) -> Vec<String> {
    let ctx = egui::Context::default();
    let mut out = None;
    for i in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0))),
            time: Some(0.1 * (i + 1) as f64),
            ..Default::default()
        };
        out = Some(crate::headless::run_ui(&ctx, input, |ui| {
            a.show_right(ui);
        }));
    }
    let mut texts = Vec::new();
    for s in out.map(|o| o.shapes).unwrap_or_default() {
        collect_texts(&s.shape, &mut texts);
    }
    texts
}

fn collect_texts(s: &egui::Shape, out: &mut Vec<String>) {
    match s {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
        _ => {}
    }
}

#[test]
fn the_preview_switch_gives_way_to_words_while_a_set_is_edited() {
    use patiocnc_core::tools::fit_joints as fj;
    let mut a = crate::fitjoints::box_sample();
    a.open_tool_window(ToolWin::Shape(fj::ID));
    let texts = panel_texts(&mut a);
    assert!(texts.iter().any(|t| t == "Preview"), "{texts:?}");
    assert!(a.apply_shape_tool(fj::ID));
    a.open_tool_window(ToolWin::Shape(fj::ID));
    let texts = panel_texts(&mut a);
    assert!(a.tools.host.editing().is_some());
    assert!(!texts.iter().any(|t| t == "Preview"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "No preview"), "{texts:?}");
}

#[test]
fn fit_joints_on_more_shapes_than_a_preview_takes_plans_on_apply_only() {
    use patiocnc_core::tools::fit_joints as fj;
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops = (0..crate::preview::MAX_SHAPES + 1)
            .map(|i| {
                let x = (i % 100) as f64 * 3.0;
                let y = (i / 100) as f64 * 3.0;
                patiocnc_core::shapes::new_rect([x, y], [x + 2.0, y + 2.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a.open_tool_window(ToolWin::Shape(fj::ID));
    let texts = panel_texts(&mut a);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Too many shapes for a preview.")),
        "{texts:?}"
    );
    assert!(a.tools.host.plan.is_none(), "no plan for a typed value");
    assert!(a.joint_marks().is_none(), "and no detection for the list");
    // one shape fewer: planned and found as usual
    let fewer: Selection = a.doc.selection().iter().copied().skip(1).collect();
    a.doc.set_selection(fewer);
    panel_texts(&mut a);
    assert!(a.tools.host.plan.is_some());
    assert!(a.joint_marks().is_some());
}

#[test]
fn offset_both_copies_and_corners_preview_and_apply() {
    let mut a = app();
    let rect_id = a.doc.data().loops[0].id;
    a.doc.set_selection([rect_id].into_iter().collect());
    set(&mut a, offset::DIRECTION, FieldValue::Choice(offset::BOTH));
    set(&mut a, offset::DISTANCE, FieldValue::Length(1.0));
    set(&mut a, offset::COPIES, FieldValue::Count(2));
    set(&mut a, offset::CORNERS, FieldValue::Choice(offset::SHARP));
    set(&mut a, offset::KEEP, FieldValue::Bool(true));
    frame(&mut a);
    // 2 outward + 2 inward = 4 ghost loops, each a 4-vertex sharp rectangle
    assert_eq!(a.canvas.ghost.loops.len(), 4);
    assert!(a.canvas.ghost.loops.iter().all(|l| l.pts.len() == 8));
    let before = a.doc.data().loops.len();
    assert!(a.apply_shape_tool(offset::ID));
    assert_eq!(a.doc.data().loops.len(), before + 4);
    assert_eq!(a.doc.selection().len(), 4);
}

#[test]
fn reopening_a_fillet_restores_its_radius_and_edits_the_same_corners() {
    use tools::corners::{ID, RADIUS};
    let mut a = App::new(None);
    let polygon =
        shapes::new_poly(&[[0., 0.], [20., 0.], [20., 10.], [0., 10.]], true, None).unwrap();
    a.add_loop(polygon.clone());
    assert!(a.apply_shape_tool_with(ID, &[(RADIUS, FieldValue::Length(3.))]));
    a.tools.host.close();

    a.tools
        .host
        .set(ID, RADIUS, FieldValue::Length(1.), &FieldContext::default());
    a.open_tool_window(ToolWin::Shape(ID));
    frame(&mut a);
    assert_eq!(a.tools.host.values_of(ID).unwrap().length(RADIUS), Some(3.));
    assert!(a.apply_shape_tool_with(ID, &[(RADIUS, FieldValue::Length(2.))]));
    let expected = shapes::round_corners(&polygon, shapes::CornerKind::Fillet, 2.)
        .unwrap()
        .0;
    assert_eq!(*a.doc.data().loops.last().unwrap().pts, *expected.pts);
}

/// A fillet rounds the corner at the picked node of a curve, which stays one: the picked nodes are let go, so applying another radius changes the
/// saved fillet instead of rounding whatever points now have those numbers.
#[test]
fn a_curves_fillet_lets_go_of_its_picked_nodes_and_can_be_changed() {
    use patiocnc_core::curve::Contour;
    use tools::corners::{ID, RADIUS};
    let mut a = App::new(None);
    let c = Contour::new([0., 0.])
        .line([40., 0.])
        .cubic([40., 20.], [20., 40.], [0., 40.])
        .line([0., 0.])
        .close()
        .unwrap();
    let id = patiocnc_core::commands::curves::add_contour(&mut a.doc, c)
        .unwrap()
        .value;
    let curve = a.doc.data().loops.last().unwrap().clone();
    a.doc.set_selection([id].into_iter().collect());
    a.canvas.node_edit = Some(id);
    a.canvas.node_sel = [1].into_iter().collect();
    assert!(a.apply_shape_tool_with(ID, &[(RADIUS, FieldValue::Length(3.))]));
    assert!(a.canvas.node_sel.is_empty());
    assert!(a.apply_shape_tool_with(ID, &[(RADIUS, FieldValue::Length(5.))]));
    // the corner picked, no other
    let corner = curve.numbers_of_nodes(&[1].into());
    let kind = shapes::CornerKind::Fillet;
    let expected = shapes::round_corners_at(&curve, kind, 5., Some(&corner)).unwrap();
    assert_eq!(expected.1, 1);
    let last = a.doc.data().loops.last().unwrap();
    assert!(last.is_native());
    assert_eq!(*last.pts, *expected.0.pts);
}
