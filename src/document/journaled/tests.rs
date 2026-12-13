use super::*;
use crate::document::edit::ListEdit;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation};
use crate::shapes;

fn id(value: u64) -> ObjectId {
    ObjectId::from_wire(value)
}

fn shape(value: u64) -> LoopData {
    let mut shape = shapes::new_circle([value as f64, 0.0], 1.0, None);
    shape.id = id(value);
    shape
}

fn insert(at: usize, value: u64) -> Change {
    Change::Shape(ListEdit::Insert {
        at,
        value: shape(value),
    })
}

fn remove(value: u64) -> Change {
    Change::Shape(ListEdit::Remove { id: id(value) })
}

fn replace(value: LoopData) -> Change {
    Change::Shape(ListEdit::Replace {
        id: value.id,
        value,
    })
}

fn move_to(value: u64, to: usize) -> Change {
    Change::Shape(ListEdit::Move { id: id(value), to })
}

fn notes(value: &str) -> Vec<Change> {
    vec![Change::SetNotes(value.into())]
}

fn project(shape_count: u64) -> JournaledProject {
    let mut data = shapes::blank_project().data;
    data.loops = (1..=shape_count).map(shape).collect();
    data.sid = shape_count;
    JournaledProject::new(data, Budget::default())
}

#[test]
fn compound_gesture_coalesces_replacements_and_moves_and_round_trips() {
    let mut p = project(3);
    let initial = p.data().clone();
    p.record("Select", Vec::new(), Some([id(1)].into()))
        .unwrap();
    p.begin_gesture("Duplicate and rearrange").unwrap();
    p.update_gesture(
        vec![insert(3, 4), Change::SetShapeCounter(4)],
        Some([id(4)].into()),
    )
    .unwrap();
    let mut a = shape(4);
    shapes::translate(&mut a, 5.0, 0.0);
    p.update_gesture(vec![replace(a), move_to(1, 3)], None)
        .unwrap();
    p.update_gesture(vec![move_to(1, 2), move_to(1, 1)], None)
        .unwrap();

    let mut b = shape(2);
    shapes::translate(&mut b, 0.0, 5.0);
    p.update_gesture(vec![replace(b), Change::SetNotes("mixed".into())], None)
        .unwrap();
    p.update_gesture(vec![remove(2)], None).unwrap();
    p.update_gesture(vec![insert(2, 2)], None).unwrap();
    let final_data = p.data().clone();
    p.commit_gesture().unwrap();

    let changed = p.undo(Scope::All).unwrap().unwrap();
    assert!(changed.drawing && changed.rest);
    assert_eq!(p.data().loops, initial.loops);
    assert_eq!(p.data().notes, initial.notes);
    assert_eq!(p.data().sid, 4);
    assert_eq!(p.selection(), &[id(1)].into());
    assert!(p.undo(Scope::All).unwrap().is_none());
    p.redo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data(), &final_data);
    assert_eq!(p.selection(), &[id(4)].into());
}

#[test]
fn net_zero_gesture_keeps_redo_even_with_a_new_allocation() {
    let mut p = project(2);
    p.record("Notes", notes("redo"), None).unwrap();
    p.undo(Scope::All).unwrap().unwrap();
    p.begin_gesture("No net effect").unwrap();
    p.update_gesture(vec![insert(2, 3), Change::SetShapeCounter(3)], None)
        .unwrap();
    p.update_gesture(
        vec![move_to(1, 1), Change::SetNotes("temporary".into())],
        None,
    )
    .unwrap();
    p.update_gesture(
        vec![move_to(1, 0), remove(3), Change::SetNotes(String::new())],
        None,
    )
    .unwrap();
    p.commit_gesture().unwrap();
    assert!(!p.dirty());
    assert_eq!(p.data().sid, 3);
    assert!(p.undo(Scope::All).unwrap().is_none());
    assert!(p.redo(Scope::All).unwrap().is_some());
    assert_eq!(p.data().notes, "redo");
}

#[test]
fn invalid_frame_and_cancel_restore_content_selection_and_keep_high_water_marks() {
    let mut p = project(1);
    p.record("Select", Vec::new(), Some([id(1)].into()))
        .unwrap();
    let initial = p.data().clone();
    p.begin_gesture("Operation and shape").unwrap();
    let op_id = OperationId::from_wire(2).unwrap();
    let operation = Operation {
        id: op_id,
        name: "Cut".into(),
        p: shapes::default_op_params(&p.data().tools[0].id),
    };
    p.update_gesture(
        vec![
            Change::Operation(Box::new(ListEdit::Insert {
                at: 0,
                value: operation,
            })),
            Change::SetActiveOperation(Some(op_id)),
            Change::SetHiddenOperations(vec![op_id]),
            Change::SetOpCounter(2),
            Change::SetShapeCounter(2),
            insert(1, 2),
        ],
        Some([id(2)].into()),
    )
    .unwrap();
    let revision = p.revision();
    let valid = p.data().clone();
    let error = p
        .update_gesture(
            vec![remove(8), Change::SetNotes("invalid".into())],
            Some(Selection::new()),
        )
        .unwrap_err();
    assert_eq!(error, EditError::MissingId("loops"));
    assert_eq!(p.revision(), revision);
    assert_eq!(p.data(), &valid);
    assert_eq!(p.selection(), &[id(2)].into());

    p.cancel_gesture().unwrap();
    assert!(p.revision() > revision);
    assert_eq!(p.selection(), &[id(1)].into());
    assert_eq!(
        p.data(),
        &ProjectData {
            sid: 2,
            oid: 2,
            ..initial
        }
    );
    assert!(!p.dirty());
    assert!(p.undo(Scope::All).unwrap().is_none());
}

#[test]
fn gesture_commit_invalidates_same_scope_redo_and_preserves_disjoint_redo() {
    let mut p = project(1);
    p.record("Notes", notes("redo disjoint"), None).unwrap();
    p.record(
        "Shape",
        vec![move_to(1, 0), insert(1, 2), Change::SetShapeCounter(2)],
        None,
    )
    .unwrap();
    p.undo(Scope::All).unwrap().unwrap();
    p.undo(Scope::All).unwrap().unwrap();
    p.begin_gesture("New drawing").unwrap();
    p.update_gesture(vec![remove(1)], None).unwrap();
    p.commit_gesture().unwrap();
    assert!(p.redo(Scope::Drawing).unwrap().is_none());
    assert!(p.redo(Scope::All).unwrap().is_some());
    assert_eq!(p.data().notes, "redo disjoint");
    assert!(p.data().loops.is_empty());
}

#[test]
fn save_while_editing_marks_the_snapshot_clean_not_the_later_same_length_branch() {
    let mut p = project(0);
    p.record("A", notes("A"), None).unwrap();
    let save_a = p.begin_save();
    p.undo(Scope::All).unwrap().unwrap();
    p.record("B", notes("B"), None).unwrap();
    assert_eq!(save_a.data().notes, "A");
    assert!(p.complete_save(save_a));
    assert!(p.dirty());
    p.record("A again", notes("A"), None).unwrap();
    assert!(!p.dirty());
    p.undo(Scope::All).unwrap().unwrap();
    assert!(p.dirty());
    p.redo(Scope::All).unwrap().unwrap();
    assert!(!p.dirty());
}

#[test]
fn newer_success_and_replacement_supersede_older_save_tokens() {
    let mut p = project(0);
    let old = p.begin_save();
    p.record("A", notes("A"), None).unwrap();
    let new = p.begin_save();
    assert!(p.complete_save(new));
    assert!(!p.complete_save(old));
    assert!(!p.dirty());

    let before_replace = p.begin_save();
    let revision = p.revision();
    p.replace(shapes::blank_project().data);
    assert!(p.revision() > revision);
    assert!(!p.complete_save(before_replace));
    assert!(!p.dirty());
}

#[test]
fn silent_sync_rebases_saved_and_in_flight_content_after_undo() {
    let mut p = project(0);
    let cut = |safe| Machine {
        name: "Library".into(),
        safe: Some(safe),
        ..Machine::default()
    };
    let pending = p.begin_save();
    p.record("Notes", notes("unsaved"), None).unwrap();
    let result = p.sync_machine(&cut(17.0), None, false);
    assert!(matches!(
        result,
        SyncResult::Applied(SyncReport { changed: true, .. })
    ));
    assert!(p.dirty());
    assert!(pending.data().machine.is_none());
    assert!(p.complete_save(pending));
    assert!(p.dirty());
    p.undo(Scope::All).unwrap().unwrap();
    assert!(!p.dirty());
    assert_eq!(p.data().job.safe, 17.0);
    assert!(p.undo(Scope::All).unwrap().is_none());

    p.sync_machine(&cut(19.0), None, true);
    assert!(p.dirty());
    assert!(p.undo(Scope::All).unwrap().is_none());
    let saved = p.begin_save();
    assert!(p.complete_save(saved));
    assert!(!p.dirty());
}

#[test]
fn deferred_syncs_apply_in_order_after_commit_and_after_cancel() {
    let mut p = project(1);
    let mut fewer = p.data().tools.clone();
    fewer.truncate(1);
    let machine = Machine {
        safe: Some(17.0),
        ..Machine::default()
    };
    p.begin_gesture("Move").unwrap();
    p.update_gesture(vec![remove(1)], None).unwrap();
    assert_eq!(p.sync_tools(fewer.clone(), false), SyncResult::Deferred);
    assert_eq!(p.sync_machine(&machine, None, false), SyncResult::Deferred);
    assert_ne!(p.data().tools, fewer);
    assert!(p.data().machine.is_none());
    p.commit_gesture().unwrap();
    let reports = p.take_sync_reports();
    assert_eq!(reports.len(), 2);
    assert!(reports
        .iter()
        .all(|report| report.changed && report.invalidated_steps.is_empty()));
    assert_eq!(p.data().tools, fewer);
    assert_eq!(p.data().job.safe, 17.0);
    p.undo(Scope::Drawing).unwrap().unwrap();
    assert_eq!(p.data().loops.len(), 1);
    assert!(!p.dirty());

    p.begin_gesture("Cancel with a waiting sync").unwrap();
    p.update_gesture(vec![remove(1)], None).unwrap();
    let replacement = Machine {
        safe: Some(21.0),
        ..machine
    };
    assert_eq!(
        p.sync_machine(&replacement, None, false),
        SyncResult::Deferred
    );
    p.cancel_gesture().unwrap();
    assert_eq!(p.data().loops.len(), 1);
    assert_eq!(p.data().job.safe, 21.0);
    assert_eq!(p.take_sync_reports().len(), 1);
    assert!(!p.dirty());
    assert!(p.redo(Scope::Drawing).unwrap().is_some());
}

#[test]
fn tool_sync_reports_unsafe_steps_and_keeps_unrelated_undo_and_redo() {
    let mut data = shapes::blank_project().data;
    let operation = Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: "Cut".into(),
        p: shapes::default_op_params(&data.tools[0].id),
    };
    data.ops.push(operation.clone());
    data.oid = 1;
    let mut p = JournaledProject::new(data, Budget::default());
    let mut edited = operation.clone();
    edited.p.depth = 11.0;
    p.record(
        "Retune",
        vec![Change::Operation(Box::new(ListEdit::Replace {
            id: operation.id,
            value: edited,
        }))],
        None,
    )
    .unwrap();
    p.record("Notes", notes("can undo"), None).unwrap();
    p.record("Draw", vec![insert(0, 1), Change::SetShapeCounter(1)], None)
        .unwrap();
    p.undo(Scope::Drawing).unwrap().unwrap();
    let fewer = p.data().tools[1..].to_vec();
    let first = fewer[0].id.clone();
    let report = p.sync_tools(fewer, false);
    assert_eq!(
        report,
        SyncResult::Applied(SyncReport {
            changed: true,
            reassigned_operations: 1,
            invalidated_steps: vec!["Retune".into()],
        })
    );
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data().notes, "");
    assert_eq!(p.data().ops[0].p.depth, 11.0);
    assert_eq!(p.data().ops[0].p.tool, first);
    assert!(p.undo(Scope::All).unwrap().is_none());
    assert!(p.redo(Scope::Drawing).unwrap().is_some());
}

#[test]
fn tool_sync_discards_redo_that_would_recreate_a_removed_cutter_reference() {
    let mut p = project(0);
    let operation = Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: "Cut".into(),
        p: shapes::default_op_params(&p.data().tools[0].id),
    };
    p.record(
        "Cut",
        vec![Change::Operation(Box::new(ListEdit::Insert {
            at: 0,
            value: operation,
        }))],
        None,
    )
    .unwrap();
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(
        p.sync_tools(p.data().tools[1..].to_vec(), false),
        SyncResult::Applied(SyncReport {
            changed: true,
            reassigned_operations: 0,
            invalidated_steps: vec!["Cut".into()],
        })
    );
    assert!(p.redo(Scope::All).unwrap().is_none());
    assert!(!p.dirty());
}

#[test]
fn repeated_updates_keep_one_inverse_per_value() {
    let mut p = project(1);
    p.begin_gesture("Move").unwrap();
    for x in 1..=1_000 {
        let mut moved = shape(1);
        shapes::translate(&mut moved, f64::from(x), 0.0);
        p.update_gesture(vec![replace(moved)], None).unwrap();
    }
    p.commit_gesture().unwrap();
    let repeated_bytes = p.journal.retained_bytes();
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data().loops, vec![shape(1)]);

    let mut once = project(1);
    once.begin_gesture("Move").unwrap();
    once.update_gesture(
        vec![replace(p.data().loops[0].clone()), move_to(1, 0)],
        None,
    )
    .unwrap();
    let mut moved = shape(1);
    shapes::translate(&mut moved, 1_000.0, 0.0);
    once.update_gesture(vec![replace(moved)], None).unwrap();
    once.commit_gesture().unwrap();
    assert_eq!(repeated_bytes, once.journal.retained_bytes());
}

#[test]
fn library_sync_preserves_an_operation_using_a_retained_cutter() {
    let mut data = shapes::blank_project().data;
    let operation = Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: "Cut".into(),
        p: shapes::default_op_params(&data.tools[0].id),
    };
    data.ops.push(operation.clone());
    data.oid = 1;
    let mut p = JournaledProject::new(data, Budget::default());
    let mut deeper = operation.clone();
    deeper.p.depth += 1.0;
    p.record(
        "Depth",
        vec![Change::Operation(Box::new(ListEdit::Replace {
            id: operation.id,
            value: deeper,
        }))],
        None,
    )
    .unwrap();
    let original_tools = p.data().tools.clone();
    let mut tools = original_tools.clone();
    let mut spare = tools[0].clone();
    spare.id = "temporary-cutter".into();
    tools.push(spare);
    p.record("Project cutter list", vec![Change::SetTools(tools)], None)
        .unwrap();
    assert_eq!(
        p.sync_tools(original_tools.clone(), false),
        SyncResult::Applied(SyncReport {
            changed: true,
            reassigned_operations: 0,
            invalidated_steps: vec!["Project cutter list".into()],
        })
    );
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data().ops, vec![operation]);
    assert_eq!(p.data().tools, original_tools);
    assert!(!p.dirty());
}

#[test]
fn an_unrelated_edit_commits_the_gesture_before_recording_its_own_step() {
    let mut p = project(1);
    p.begin_gesture("Move").unwrap();
    let mut moved = shape(1);
    shapes::translate(&mut moved, 3.0, 0.0);
    p.update_gesture(vec![replace(moved.clone())], None)
        .unwrap();
    p.record("Notes", notes("separate"), None).unwrap();
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data().notes, "");
    assert_eq!(p.data().loops, vec![moved]);
    p.undo(Scope::All).unwrap().unwrap();
    assert_eq!(p.data().loops, vec![shape(1)]);
}
