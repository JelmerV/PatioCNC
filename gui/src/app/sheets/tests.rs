//! The commands on sheets as the window gives them: which sheet is active after each, and what is said.
use super::*;
use crate::app::{actions, actions::ActionId as A, Step};
use patiocnc_core::ids::{self, OperationId};
use patiocnc_core::model::Operation;
use patiocnc_core::shapes;

/// One sheet of 200 × 100 mm with a part on it, and `more` parts above it.
fn app(more: usize) -> (App, egui::Context) {
    let mut a = App::new(None);
    a.edit(None, |d| {
        (d.stock.w, d.stock.h) = (200.0, 100.0);
        d.loops.clear();
        let op = OperationId::from_wire(1).unwrap();
        d.ops = vec![Operation {
            id: op,
            name: String::new(),
            p: shapes::default_op_params(&d.tools[0].id),
        }];
        d.oid = 1;
        for y in [10.0, 150.0].into_iter().take(1 + more) {
            (d.loops).push(shapes::new_rect([10.0, y], [40.0, y + 30.0], 0.0, Some(op)));
        }
        ids::normalize(d);
    });
    a.ui.step = Step::Design;
    (a, egui::Context::default())
}

fn boards(a: &App) -> usize {
    sheets::all(a.doc.data()).len()
}

fn why(a: &App, id: A) -> Option<String> {
    (actions::action(id).why)(a)
}

#[test]
fn the_actions_say_why_they_cannot_run() {
    let (mut a, ctx) = app(0);
    assert_eq!(why(&a, A::AddSheet), None);
    for id in [
        A::RenameSheet,
        A::ZoomToSheet,
        A::MoveToNextSheet,
        A::RemoveSheet,
    ] {
        let said = why(&a, id);
        assert_eq!(said.as_deref(), Some("The project has one sheet"), "{id:?}");
    }
    a.run_action(&ctx, A::AddSheet);
    for id in [
        A::AddSheet,
        A::DuplicateSheet,
        A::RenameSheet,
        A::ZoomToSheet,
        A::RemoveSheet,
    ] {
        assert_eq!(why(&a, id), None, "{id:?}");
    }
    assert!(why(&a, A::MoveToNextSheet).is_some(), "nothing is selected");
    let part = a.doc.data().loops[0].id;
    a.doc.set_selection([part].into_iter().collect());
    assert_eq!(why(&a, A::MoveToNextSheet), None);
}

#[test]
fn a_new_sheet_is_the_active_one_and_one_undo_takes_it_back() {
    let (mut a, ctx) = app(1);
    let steps = a.doc.history().undo_len();
    a.run_action(&ctx, A::AddSheet);
    assert_eq!((boards(&a), a.doc.history().undo_len()), (2, steps + 1));
    assert_eq!(a.active_sheet(), a.doc.data().sheets[0].id);
    assert!(a.canvas.fit_pending);
    // the part above the sheet was cut until now
    let said = a.ui.error.clone().expect("a message");
    assert!(said.contains("1 object beside the sheets"), "{said}");
    a.run_action(&ctx, A::Undo);
    assert_eq!(boards(&a), 1);
    assert_eq!(a.active_sheet(), ObjectId::NONE);
}

#[test]
fn a_sheet_added_here_says_nothing_since_nothing_stops() {
    let (mut a, _) = app(1);
    assert!(a.sheet_fits_here());
    a.add_sheet_here();
    assert_eq!(boards(&a), 2);
    assert!(a.ui.error.is_none());
    assert!(a.waiting_parts().boxes.is_empty());
    assert!(!a.sheet_fits_here());
}

#[test]
fn a_removed_sheet_offers_undo_until_something_else_is_done() {
    let (mut a, ctx) = app(0);
    a.run_action(&ctx, A::DuplicateSheet);
    assert_eq!(a.doc.data().loops.len(), 2);
    assert!(a.ui.error.is_none());
    a.run_action(&ctx, A::AddSheet);
    // an empty one goes without a word
    a.run_action(&ctx, A::RemoveSheet);
    assert!(a.ui.error.is_none() && a.ui.undo_offer.is_none());
    // the last was removed: the one before it is active, and removing that leaves one sheet, from which everything is cut
    let second = a.doc.data().sheets[0].id;
    assert_eq!(a.active_sheet(), second);
    a.run_action(&ctx, A::AddSheet);
    a.pick_sheet(second);
    a.run_action(&ctx, A::RemoveSheet);
    let said = a.ui.error.clone().expect("a message");
    assert!(said.starts_with("Sheet 2 is removed. 1 object"), "{said}");
    assert_eq!(a.ui.undo_offer, Some(a.doc.edit_ver()));
    assert_eq!(a.active_sheet(), a.doc.data().sheets[0].id);
    a.run_action(&ctx, A::AddSheet);
    let shown = |a: &mut App| {
        let mut rect = egui::Vec2::ZERO;
        let _ = crate::headless::run_ui(&ctx, Default::default(), |ui| {
            ui.scope(|ui| a.undo_button(ui));
            rect = ui.min_rect().size();
        });
        rect.x > 0.0
    };
    assert!(!shown(&mut a), "it would undo something else");
    assert_eq!(a.ui.undo_offer, None);
    assert!(a.ui.error.is_none(), "nor is it so any more");
}

/// With one sheet left everything is cut, also what lay on the sheet that went or on none: that is said, with an Undo.
#[test]
fn removing_one_of_two_sheets_says_what_is_cut_from_the_other() {
    for first in [false, true] {
        let (mut a, ctx) = app(0);
        a.run_action(&ctx, A::DuplicateSheet);
        if first {
            a.pick_sheet(ObjectId::NONE);
        }
        a.run_action(&ctx, A::RemoveSheet);
        assert_eq!(boards(&a), 1);
        let said = a.ui.error.clone().expect("a message");
        assert!(said.contains("everything is cut, so 1 object"), "{said}");
        assert_eq!(a.ui.undo_offer, Some(a.doc.edit_ver()));
    }
    // a part that waited beside both
    let (mut a, ctx) = app(1);
    a.run_action(&ctx, A::AddSheet);
    assert_eq!(a.waiting_parts().boxes.len(), 1);
    a.run_action(&ctx, A::RemoveSheet);
    let said = a.ui.error.clone().expect("a message");
    assert!(said.contains("so 1 object"), "{said}");
}

/// The form of a picked sheet stays with it: an edit there does not bring back the sheet of what is still selected.
#[test]
fn a_picked_sheet_stays_active_while_it_is_edited() {
    for step in [Step::Design, Step::Operations, Step::Export] {
        let (mut a, ctx) = app(0);
        a.run_action(&ctx, A::AddSheet);
        let second = a.active_sheet();
        let part = a.doc.data().loops[0].id;
        a.ui.step = step;
        a.doc.set_selection([part].into_iter().collect());
        a.follow_selection();
        assert_eq!(a.active_sheet(), ObjectId::NONE);
        a.pick_sheet(second);
        for w in [320.0, 330.0] {
            a.edit(None, |d| d.sheets[0].stock.w = w);
            a.follow_selection();
            assert_eq!(a.active_sheet(), second, "{step:?}");
        }
        // it goes to where the selection goes
        a.doc.set_selection([part].into_iter().collect());
        a.run_action(&ctx, A::MoveToNextSheet);
        a.follow_selection();
        assert_eq!(a.active_sheet(), second);
        a.run_action(&ctx, A::MoveToNextSheet);
        a.follow_selection();
        assert_eq!(a.active_sheet(), ObjectId::NONE);
    }
}

/// The first sheet goes: the next takes its place, and the active one is the sheet that stands there now.
#[test]
fn removing_the_first_sheet_leaves_an_active_one() {
    let (mut a, ctx) = app(0);
    a.run_action(&ctx, A::DuplicateSheet);
    a.regenerate();
    assert_eq!(a.part_places().len(), 2);
    a.pick_sheet(ObjectId::NONE);
    a.run_action(&ctx, A::RemoveSheet);
    assert_eq!((boards(&a), a.active_sheet()), (1, ObjectId::NONE));
    // what was cut from the sheet that went is not drawn on the one in its place
    assert!(a.part_places().is_empty());
}

#[test]
fn a_selection_moves_to_the_next_sheet_and_round() {
    let (mut a, ctx) = app(0);
    a.run_action(&ctx, A::AddSheet);
    let second = a.active_sheet();
    let part = a.doc.data().loops[0].id;
    a.doc.set_selection([part].into_iter().collect());
    a.follow_selection();
    assert_eq!(a.active_sheet(), ObjectId::NONE);
    let on = |a: &App| sheets::holding(a.doc.data(), a.doc.selection());
    for want in [second, ObjectId::NONE] {
        a.run_action(&ctx, A::MoveToNextSheet);
        a.follow_selection();
        assert_eq!((on(&a), a.active_sheet()), (vec![want], want));
    }
}

#[test]
fn in_the_group_editor_the_sheets_stay() {
    let mut a = App::new(None);
    a.doc.replace(
        patiocnc_core::load_project(include_str!("../../../../tests/data/parts.project.json"))
            .unwrap(),
        String::new(),
    );
    let ctx = egui::Context::default();
    a.run_action(&ctx, A::AddSheet);
    let group = a.doc.data().instances[0].id;
    a.enter_part_edit(group);
    assert!(a.part_editing());
    for id in [A::AddSheet, A::DuplicateSheet, A::RemoveSheet] {
        let said = why(&a, id);
        assert_eq!(
            said.as_deref(),
            Some("Finish editing the group first"),
            "{id:?}"
        );
    }
}
