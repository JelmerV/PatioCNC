//! *Nest on sheets* in the window: nothing new with one sheet and parts that fit, *Add sheets for them* when they do not, the new sheets
//! before Apply, the choice of sheets and the lock.
use super::*;
use crate::app::ToolWin;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::tools::nest::{self, on_sheets};

fn text(rig: &Rig, text: &str) -> Option<egui::Pos2> {
    let there = |t: &str| t == text;
    (rig.labels.iter())
        .find(|(t, _)| there(t))
        .map(|(_, at)| *at)
}

/// Six parts of `w` × 40 mm, all selected, `sheets` sheets, and the tool open with its first plan.
fn open(sheets: usize, w: f64, scale: f32) -> Rig {
    let mut rig = rig(sheets, scale);
    rig.app.edit(None, |d| {
        for (i, l) in d.loops.iter_mut().enumerate() {
            let (id, ops, y) = (l.id, l.ops.clone(), 200. + 50. * i as f64);
            *l = patiocnc_core::shapes::new_rect([0., y], [w, y + 40.], 0., None);
            (l.id, l.ops) = (id, ops);
        }
    });
    let all = rig.app.doc.data().loops.iter().map(|l| l.id).collect();
    rig.app.doc.set_selection(all);
    rig.app.open_tool_window(ToolWin::Shape(nest::ID));
    found(&mut rig);
    rig
}

/// Frames until the tool has a plan for the values as they are.
fn found(rig: &mut Rig) {
    let start = std::time::Instant::now();
    rig.settle();
    while rig.app.tools.host.search_why().is_some() {
        assert!(start.elapsed().as_secs() < 60, "it never comes");
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.settle();
    }
    rig.settle();
}

fn fill(rig: &Rig) -> Option<&'static str> {
    let values = rig.app.tools.host.values_of(nest::ID)?;
    values.choice(on_sheets::SHEETS)
}

#[test]
fn one_sheet_that_holds_the_parts_shows_nothing_new() {
    let rig = open(1, 30., 1.);
    assert!(text(&rig, "Nest on the stock").is_some());
    for not in ["Fill", "Add sheets for them", "Nest on sheets"] {
        assert!(text(&rig, not).is_none(), "{not}");
    }
}

#[test]
fn what_does_not_fit_can_get_sheets_that_are_shown_before_apply() {
    for scale in [1., 1.5] {
        // two parts of 90 × 40 mm go on a sheet of 200 × 100 mm twice over
        let mut rig = open(1, 90., scale);
        let more = text(&rig, "Add sheets for them").expect("the offer");
        rig.click(more);
        found(&mut rig);
        assert_eq!(fill(&rig), Some(on_sheets::MORE));
        assert!(text(&rig, "Nest on sheets").is_some());
        assert!(text(&rig, "Add sheets for them").is_none());
        let shown = rig.app.canvas.ghost.sheets.clone();
        assert_eq!(shown.len(), 1);
        assert!(rig.app.doc.data().sheets.is_empty(), "not there yet");
        assert!(text(&rig, "New sheet").is_some(), "it is in view");
        let undo = rig.app.doc.history().undo_len();
        assert!(rig.app.apply_shape_tool(nest::ID));
        rig.settle();
        let made: Vec<_> = (sheets::all(rig.app.doc.data()).iter().skip(1))
            .map(|s| s.rect())
            .collect();
        assert_eq!(made, shown);
        assert!(rig.app.canvas.ghost.sheets.is_empty());
        assert_eq!(rig.app.doc.history().undo_len(), undo + 1);
        let ctx = rig.ctx.clone();
        rig.app.run_action(&ctx, A::Undo);
        rig.settle();
        assert!(rig.app.doc.data().sheets.is_empty(), "with the same step");
    }
}

/// After Apply too, as what did not fit still has no place; but not for parts that no sheet could hold.
#[test]
fn sheets_are_offered_after_apply_and_only_where_they_help() {
    let mut rig = open(1, 90., 1.);
    assert!(rig.app.apply_shape_tool(nest::ID));
    rig.settle();
    let more = text(&rig, "Add sheets for them").expect("the offer stays");
    rig.click(more);
    found(&mut rig);
    assert!(rig.app.apply_shape_tool(nest::ID));
    rig.settle();
    assert_eq!(rig.app.doc.data().sheets.len(), 1);
    let rig = open(1, 210., 1.);
    assert!(text(&rig, "Add sheets for them").is_none());
}

/// Another selection on one sheet starts without the wish for more sheets.
#[test]
fn more_sheets_are_asked_for_once() {
    let mut rig = open(1, 90., 1.);
    let more = text(&rig, "Add sheets for them").unwrap();
    rig.click(more);
    found(&mut rig);
    let one = rig.app.doc.data().loops[0].id;
    rig.app.doc.set_selection([one].into_iter().collect());
    found(&mut rig);
    assert_eq!(fill(&rig), Some(on_sheets::ALL));
    assert!(text(&rig, "Nest on the stock").is_some());
}

#[test]
fn several_sheets_give_a_choice_and_a_lock() {
    let mut rig = open(2, 90., 1.);
    assert!(text(&rig, "Nest on sheets").is_some());
    assert!(text(&rig, "Fill").is_some());
    assert!(text(&rig, "Keep groups together").is_none(), "no group");
    let second = rig.app.doc.data().sheets[0].id;
    rig.app.set_active_sheet(second);
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::LockSheetNesting);
    assert_eq!(sheets::nest_locked(rig.app.doc.data()), [second]);
    assert!(rig.app.nest_sheet_why().is_some());
    found(&mut rig);
    assert!(rig.app.apply_shape_tool(nest::ID));
    let places = sheets::Places::new(rig.app.doc.data());
    let on = |k| {
        let boxes = (rig.app.doc.data().loops.iter()).filter_map(patiocnc_core::shapes::bbox);
        boxes.filter(|b| places.of(*b) == Some(k)).count()
    };
    assert_eq!((on(0), on(1)), (4, 0));
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::LockSheetNesting);
    assert!(sheets::nest_locked(rig.app.doc.data()).is_empty());
}

/// *Nest this sheet* takes what lies on the sheet and keeps it there, whatever was chosen before.
#[test]
fn this_sheet_is_nested_alone() {
    let mut rig = open(2, 90., 1.);
    let fctx = Default::default();
    let more = FieldValue::Choice(on_sheets::MORE);
    assert!((rig.app.tools.host).set(nest::ID, on_sheets::SHEETS, more, &fctx));
    let (a, b) = {
        let l = &rig.app.doc.data().loops;
        (l[0].id, l[1].id)
    };
    rig.app.edit(None, |d| {
        patiocnc_core::shapes::translate(&mut d.loops[0], 260., -190.);
        patiocnc_core::shapes::translate(&mut d.loops[1], 300., -195.);
    });
    let second = rig.app.doc.data().sheets[0].id;
    rig.app.set_active_sheet(second);
    let ctx = rig.ctx.clone();
    rig.app.run_action(&ctx, A::NestSheet);
    found(&mut rig);
    assert_eq!(*rig.app.doc.selection(), [a, b].into_iter().collect());
    assert_eq!(fill(&rig), Some(on_sheets::THIS));
    assert!(rig.app.apply_shape_tool(nest::ID));
    assert_eq!(rig.app.doc.data().sheets.len(), 1);
}

/// Looking at a detail while a value is tuned: the view goes out once, when a new sheet comes, and stays where it is put.
#[test]
fn tuning_a_value_leaves_the_view_alone() {
    let mut rig = open(1, 90., 1.);
    let more = text(&rig, "Add sheets for them").unwrap();
    rig.click(more);
    found(&mut rig);
    assert_eq!(rig.app.canvas.ghost.sheets.len(), 1);
    rig.app.canvas.scale *= 6.;
    rig.app.canvas.view_touched = true;
    rig.settle();
    let view = |rig: &Rig| (rig.app.canvas.scale, rig.app.canvas.offset);
    let was = view(&rig);
    for gap in [6.1, 6.2] {
        let gap = FieldValue::Length(gap);
        assert!((rig.app.tools.host).set(nest::ID, "gap", gap, &Default::default()));
        found(&mut rig);
        assert_eq!(rig.app.canvas.ghost.sheets.len(), 1);
        assert_eq!(view(&rig), was);
    }
}
