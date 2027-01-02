use std::sync::Arc;

use super::*;
use crate::document::edit::ListEdit;
use crate::ids::OperationId;
use crate::model::{Operation, Points, Relief, TabPt};
use crate::shapes;

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

fn op(n: i64) -> OperationId {
    OperationId::from_wire(n).unwrap()
}

fn shape(at: usize, n: u64, operation: Option<OperationId>) -> Change {
    let mut value = shapes::new_circle([n as f64, 0.0], 1.0, operation);
    value.id = id(n);
    Change::Shape(ListEdit::Insert { at, value })
}

fn operation(at: usize, value: Operation) -> Change {
    Change::Operation(Box::new(ListEdit::Insert { at, value }))
}

fn cut(data: &ProjectData, n: i64) -> Operation {
    Operation {
        id: op(n),
        name: format!("Cut {n}"),
        p: shapes::default_op_params(&data.tools[0].id),
    }
}

#[test]
fn scoped_undo_refuses_a_tab_dependency_and_leaves_everything_in_place() {
    let mut data = shapes::blank_project().data;
    data.ops.push(cut(&data, 1));
    data.oid = 1;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(0, 1, Some(op(1))), Change::SetShapeCounter(1)],
        Some([id(1)].into()),
    )
    .unwrap();
    let mut value = data.ops[0].clone();
    value.p.tab_pts = Some(vec![TabPt {
        s: id(1),
        place: crate::model::Place::new(1, 0.5),
    }]);
    h.record(
        &mut data,
        &mut sel,
        "Add tab",
        vec![Change::Operation(Box::new(ListEdit::Replace {
            id: op(1),
            value,
        }))],
        None,
    )
    .unwrap();

    let before = data.clone();
    let bytes = h.retained_bytes();
    assert_eq!(
        h.undo(&mut data, &mut sel, Scope::Drawing),
        Err(StepError::Conflict {
            intervening: "Add tab".into()
        }),
    );
    assert_eq!(data, before);
    assert_eq!(sel, [id(1)].into());
    assert_eq!(h.retained_bytes(), bytes);
    assert_eq!((h.undo.len(), h.redo.len()), (2, 0));

    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    h.undo(&mut data, &mut sel, Scope::Drawing)
        .unwrap()
        .unwrap();
    assert!(data.loops.is_empty());
    assert!(sel.is_empty());
    assert_eq!(
        h.redo(&mut data, &mut sel, Scope::Drawing).unwrap(),
        Some(Changed {
            drawing: true,
            rest: false
        }),
    );
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data, before);
    assert_eq!(sel, [id(1)].into());
}

#[test]
fn scoped_redo_refuses_an_operation_prerequisite_even_if_the_shape_has_no_tab() {
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    let mut data = shapes::blank_project().data;
    let cut = cut(&data, 1);
    h.record(
        &mut data,
        &mut sel,
        "Add operation",
        vec![operation(0, cut), Change::SetOpCounter(1)],
        None,
    )
    .unwrap();
    h.record(
        &mut data,
        &mut sel,
        "Add linked shape",
        vec![shape(0, 1, Some(op(1))), Change::SetShapeCounter(1)],
        None,
    )
    .unwrap();
    for _ in 0..2 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    assert_eq!(
        h.redo(&mut data, &mut sel, Scope::Drawing),
        Err(StepError::Conflict {
            intervening: "Add operation".into()
        }),
    );
    assert!(data.ops.is_empty() && data.loops.is_empty());
    assert_eq!((data.sid, data.oid), (1, 1));
    for _ in 0..2 {
        h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    assert_eq!(data.loops[0].ops, vec![op(1)]);
}

#[test]
fn branching_clears_transitive_redo_dependencies_but_keeps_disjoint_redo() {
    let mut data = shapes::blank_project().data;
    data.sid = 1;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    let cut = cut(&data, 1);
    h.record(&mut data, &mut sel, "Shape", vec![shape(0, 1, None)], None)
        .unwrap();
    let mut tabbed = cut;
    tabbed.p.tab_pts = Some(vec![TabPt {
        s: id(1),
        place: crate::model::Place::new(1, 0.5),
    }]);
    let mut linked = data.loops[0].clone();
    linked.ops.push(op(1));
    h.record(
        &mut data,
        &mut sel,
        "Tab and operation",
        vec![
            operation(0, tabbed),
            Change::SetOpCounter(1),
            Change::Shape(ListEdit::Replace {
                id: id(1),
                value: linked,
            }),
        ],
        None,
    )
    .unwrap();
    h.record(
        &mut data,
        &mut sel,
        "Notes",
        vec![Change::SetNotes("Read me".into())],
        None,
    )
    .unwrap();
    for _ in 0..3 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    h.record(
        &mut data,
        &mut sel,
        "Different shape",
        vec![shape(0, 2, None), Change::SetShapeCounter(2)],
        None,
    )
    .unwrap();
    assert_eq!(
        h.redo.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
        ["Notes"]
    );
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.notes, "Read me");
    assert_eq!(data.loops[0].id, id(2));
    assert!(data.ops.is_empty());
}

#[test]
fn redo_invalidation_follows_a_removed_predecessor_into_the_other_scope() {
    // The branch does not reference the operation, but the removed shape
    // insertion does. Its dependent tab edit must go with it.
    let mut data = shapes::blank_project().data;
    data.ops.push(cut(&data, 1));
    data.sid = 2;
    data.oid = 1;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Shape",
        vec![shape(0, 1, Some(op(1)))],
        None,
    )
    .unwrap();
    let mut value = data.ops[0].clone();
    value.p.tab_pts = Some(vec![TabPt {
        s: id(1),
        place: crate::model::Place::new(1, 0.5),
    }]);
    h.record(
        &mut data,
        &mut sel,
        "Tab",
        vec![Change::Operation(Box::new(ListEdit::Replace {
            id: op(1),
            value,
        }))],
        None,
    )
    .unwrap();
    for _ in 0..2 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    h.record(
        &mut data,
        &mut sel,
        "New shape",
        vec![shape(0, 2, None)],
        None,
    )
    .unwrap();
    assert!(h.redo.is_empty());
}

#[test]
fn view_selection_and_counters_are_atomic_and_follow_history_policy() {
    let mut data = shapes::blank_project().data;
    data.ops.push(cut(&data, 1));
    let cut = cut(&data, 2);
    let reserved = id(crate::ids::EXPANDED_ID);
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add geometry and operation",
        vec![
            shape(0, 1, Some(op(2))),
            operation(1, cut),
            Change::SetActiveOperation(Some(op(2))),
            Change::SetHiddenOperations(vec![op(2), op(1)]),
            Change::SetShapeCounter(1),
            Change::SetOpCounter(2),
        ],
        Some([id(1), id(99), reserved].into()),
    )
    .unwrap();
    assert_eq!(sel, [id(1)].into());
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.act, Some(op(1)));
    assert_eq!(data.hidden_ops, vec![op(1)]);
    assert_eq!((data.sid, data.oid), (1, 2));
    assert!(sel.is_empty());

    assert!(!h
        .record(
            &mut data,
            &mut sel,
            "View only",
            vec![
                Change::SetActiveOperation(None),
                Change::SetOpCounter(0),
                Change::SetShapeCounter(0)
            ],
            None,
        )
        .unwrap()
        .any());
    assert_eq!(data.act, None);
    assert_eq!((data.sid, data.oid), (1, 2));
    assert_eq!(h.redo.len(), 1);
    let before = data.clone();
    assert!(h
        .record(
            &mut data,
            &mut sel,
            "Invalid compound",
            vec![Change::SetNotes("do not commit".into()), shape(9, 1, None)],
            Some([id(1)].into()),
        )
        .is_err());
    assert_eq!(data, before);
    assert!(sel.is_empty());
    assert_eq!(h.redo.len(), 1);

    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.act, None);
    assert_eq!(data.hidden_ops, vec![op(1)]);
    assert_eq!(sel, [id(1)].into());
}

fn note(h: &mut Journal, d: &mut ProjectData, s: &mut Selection, notes: String) {
    h.record(d, s, "Notes", vec![Change::SetNotes(notes)], None)
        .unwrap();
}

#[test]
fn budget_keeps_nearest_replay_and_newest_oversized_entry() {
    let mut data = shapes::blank_project().data;
    let (mut h, mut sel) = (
        Journal::new(Budget {
            entries: NonZeroUsize::new(2).unwrap(),
            bytes: 2048,
        }),
        Selection::new(),
    );
    for name in ["one", "two", "three"] {
        note(&mut h, &mut data, &mut sel, name.into());
    }
    assert_eq!(h.undo.len(), 2);
    for expected in ["two", "one"] {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
        assert_eq!(data.notes, expected);
    }
    assert!(h.undo(&mut data, &mut sel, Scope::All).unwrap().is_none());
    for expected in ["two", "three"] {
        h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
        assert_eq!(data.notes, expected);
    }

    let long = "x".repeat(4096);
    note(&mut h, &mut data, &mut sel, long.clone());
    assert!(!h.over_budget(), "only the replaced short note is retained");
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.notes, "three");
    assert!(h.over_budget());
    assert_eq!((h.undo.len(), h.redo.len()), (0, 1));
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.notes, long);
    assert!(!h.over_budget());
}

#[test]
fn journal_counts_shared_blobs_once_across_both_stacks() {
    let mut data = shapes::blank_project().data;
    let size = 1 << 20;
    let blob: Arc<str> = "x".repeat(size).into();
    data.relief = Some(Relief {
        name: "height map".into(),
        nx: 1,
        ny: 1,
        res: 1.0,
        zmax: 1.0,
        hm: blob.clone(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    let budget = Budget {
        bytes: size + 65536,
        ..Budget::default()
    };
    let (mut h, mut sel) = (Journal::new(budget), Selection::new());
    for _ in 0..30 {
        let mut r = data.relief.clone().unwrap();
        r.x += 1.0;
        h.record(
            &mut data,
            &mut sel,
            "Move relief",
            vec![Change::SetRelief(Some(r))],
            None,
        )
        .unwrap();
    }
    for _ in 0..15 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    assert_eq!((h.undo.len(), h.redo.len()), (15, 15));
    assert!(h.retained_bytes() >= size);
    assert!(!h.over_budget());
    assert!(Arc::ptr_eq(&data.relief.as_ref().unwrap().hm, &blob));
}

#[test]
fn failed_replay_validation_preserves_the_entry_and_the_whole_project() {
    let mut data = shapes::blank_project().data;
    data.ops.push(cut(&data, 1));
    data.sid = 1;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add shape and notes",
        vec![shape(0, 1, Some(op(1))), Change::SetNotes("Keep".into())],
        Some([id(1)].into()),
    )
    .unwrap();

    // Simulate a detached caller supplying a project that already has a
    // reference the journal never observed.
    data.ops[0].p.tab_pts = Some(vec![TabPt {
        s: id(1),
        place: crate::model::Place::new(1, 0.5),
    }]);
    let before = data.clone();
    let bytes = h.retained_bytes();
    assert_eq!(
        h.undo(&mut data, &mut sel, Scope::All),
        Err(StepError::Invalid(EditError::InvalidReference(
            "operation tab"
        ))),
    );
    assert_eq!(data, before);
    assert_eq!(sel, [id(1)].into());
    assert_eq!(h.retained_bytes(), bytes);
    assert_eq!((h.undo.len(), h.redo.len()), (1, 0));
}

#[test]
fn compound_payload_budget_counts_geometry_order_labels_and_selection() {
    let mut data = shapes::blank_project().data;
    let (mut h, mut sel) = (
        Journal::new(Budget {
            bytes: 16_384,
            ..Budget::default()
        }),
        Selection::new(),
    );
    let mut batch = vec![Change::SetShapeCounter(64)];
    for n in 1..=64 {
        let Change::Shape(ListEdit::Insert { at, mut value }) = shape((n - 1) as usize, n, None)
        else {
            unreachable!()
        };
        value.pts = Points::new(vec![0; 128]);
        batch.push(Change::Shape(ListEdit::Insert { at, value }));
    }
    h.record(
        &mut data,
        &mut sel,
        "Compound",
        batch,
        Some((1..=64).map(id).collect()),
    )
    .unwrap();
    let before = h.retained_bytes();
    assert!(before > 64 * size_of::<ObjectId>());
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert!(h.retained_bytes() >= before + 64 * 128 * size_of::<i64>());
    assert!(h.over_budget());
    assert!(sel.is_empty() && data.loops.is_empty());
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(sel.len(), 64);
    assert_eq!(data.loops.len(), 64);
    assert_eq!(h.retained_bytes(), before);
}

#[test]
fn drawing_steps_commute_with_parameters_of_an_existing_operation() {
    let mut data = shapes::blank_project().data;
    data.ops.push(cut(&data, 1));
    data.sid = 1;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add linked shape",
        vec![shape(0, 1, Some(op(1)))],
        None,
    )
    .unwrap();
    let mut value = data.ops[0].clone();
    let depth = value.p.depth + 1.0;
    value.p.depth = depth;
    h.record(
        &mut data,
        &mut sel,
        "Change depth",
        vec![Change::Operation(Box::new(ListEdit::Replace {
            id: op(1),
            value,
        }))],
        None,
    )
    .unwrap();

    h.undo(&mut data, &mut sel, Scope::Drawing)
        .unwrap()
        .unwrap();
    assert_eq!(data.ops[0].p.depth, depth);
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    h.redo(&mut data, &mut sel, Scope::Drawing)
        .unwrap()
        .unwrap();
    assert_eq!(data.loops[0].ops, vec![op(1)]);
    assert_ne!(data.ops[0].p.depth, depth);
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data.ops[0].p.depth, depth);
}

#[test]
fn a_new_project_edit_cannot_replay_half_an_invalidated_mixed_edit() {
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    let mut data = shapes::blank_project().data;
    data.sid = 1;
    edit::apply(&mut data, [shape(0, 1, None)]).unwrap();
    let original = data.loops[0].clone();
    let mut value = original.clone();
    shapes::translate(&mut value, 1.0, 0.0);
    h.record(
        &mut data,
        &mut sel,
        "Move and add notes",
        vec![
            Change::Shape(ListEdit::Replace {
                id: id(1),
                value: value.clone(),
            }),
            Change::SetNotes("first setup".into()),
        ],
        None,
    )
    .unwrap();
    shapes::translate(&mut value, 0.0, 1.0);
    h.record(
        &mut data,
        &mut sel,
        "Move again",
        vec![Change::Shape(ListEdit::Replace { id: id(1), value })],
        None,
    )
    .unwrap();
    for _ in 0..2 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    note(&mut h, &mut data, &mut sel, "different setup".into());
    assert!(h
        .redo(&mut data, &mut sel, Scope::Drawing)
        .unwrap()
        .is_none());
    assert_eq!(data.loops[0], original);
    assert_eq!(data.notes, "different setup");
}

#[test]
fn scoped_round_trip_restores_selection_pruned_during_replay() {
    let mut d = shapes::blank_project().data;
    let (mut h, mut s) = (Journal::default(), Selection::new());
    h.record(
        &mut d,
        &mut s,
        "add",
        vec![shape(0, 1, None), Change::SetShapeCounter(1)],
        None,
    )
    .unwrap();
    h.record(
        &mut d,
        &mut s,
        "note",
        vec![Change::SetNotes("note".into())],
        Some([id(1)].into()),
    )
    .unwrap();
    for _ in 0..2 {
        h.undo(&mut d, &mut s, Scope::Drawing).unwrap().unwrap();
        assert!(s.is_empty());
        h.redo(&mut d, &mut s, Scope::Drawing).unwrap().unwrap();
        assert_eq!(s, [id(1)].into());
        assert_eq!(d.notes, "note");
    }
}

#[test]
fn unchanged_fields_neither_drop_redo_nor_overwrite_replayed_values() {
    let mut d = shapes::blank_project().data;
    let (mut h, mut s) = (Journal::default(), Selection::new());
    note(&mut h, &mut d, &mut s, "new".into());
    h.undo(&mut d, &mut s, Scope::All).unwrap().unwrap();
    let notes = d.notes.clone();
    h.record(
        &mut d,
        &mut s,
        "add",
        vec![
            shape(0, 1, None),
            Change::SetShapeCounter(1),
            Change::SetNotes(notes),
        ],
        None,
    )
    .unwrap();
    h.redo(&mut d, &mut s, Scope::All).unwrap().unwrap();
    h.undo(&mut d, &mut s, Scope::Drawing).unwrap().unwrap();
    assert_eq!(d.notes, "new");
    assert!(d.loops.is_empty());
}

/// [`Journal::record_followed`] with a fixed follow-up batch.
fn followed(
    h: &mut Journal,
    data: &mut ProjectData,
    sel: &mut Selection,
    label: &str,
    changes: Vec<Change>,
    select: Option<Selection>,
    more: Vec<Change>,
) -> Result<Changed, EditError> {
    h.record_followed(data, sel, Some(label.into()), changes, select, |_| more)
}

#[test]
fn a_followed_step_takes_its_follow_up_back_and_forth_with_it() {
    let mut data = shapes::blank_project().data;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    // a writer that follows the step (the refresh of linked features) adds a shape of its own
    let changed = followed(
        &mut h,
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(0, 1, None), Change::SetShapeCounter(1)],
        Some([id(1)].into()),
        vec![shape(1, 2, None), Change::SetShapeCounter(2)],
    )
    .unwrap();
    assert!(changed.drawing && !changed.rest);
    assert_eq!((h.undo.len(), data.loops.len()), (1, 2));
    assert_eq!(h.next_label(Scope::All, true), Some("Add shape"));
    let after = data.clone();
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert!(data.loops.is_empty(), "one undo takes both back");
    assert!(sel.is_empty());
    h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data, after);
    assert_eq!(sel, [id(1)].into());

    // a step of the rest whose follow-up changes the drawing is a step of both, and its removal prunes the selection
    sel = [id(1), id(2)].into();
    followed(
        &mut h,
        &mut data,
        &mut sel,
        "Notes",
        vec![Change::SetNotes("x".into())],
        None,
        vec![Change::Shape(ListEdit::Remove { id: id(2) })],
    )
    .unwrap();
    assert_eq!(h.undo_kinds().last(), Some(&Kind::Both));
    assert_eq!(sel, [id(1)].into());
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!(data, after);
    assert_eq!(sel, [id(1), id(2)].into());
}

#[test]
fn a_follow_up_forgets_the_redo_it_conflicts_with_and_a_refused_one_refuses_the_step() {
    let mut data = shapes::blank_project().data;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(0, 1, None), Change::SetShapeCounter(1)],
        None,
    )
    .unwrap();
    note(&mut h, &mut data, &mut sel, "x".into());
    h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    assert_eq!((h.undo.len(), h.redo.len()), (1, 1));

    // a refused follow-up refuses the step: the project (counters included), the selection and both lists stay as they
    // were, even the redo step this one would have forgotten
    let (before, bytes) = (data.clone(), h.retained_bytes());
    sel = [id(1)].into();
    let err = followed(
        &mut h,
        &mut data,
        &mut sel,
        "Notes",
        vec![
            Change::SetNotes("z".into()),
            shape(1, 3, None),
            Change::SetShapeCounter(3),
        ],
        Some(Selection::new()),
        vec![shape(0, 1, None)],
    )
    .unwrap_err();
    assert_eq!(
        err,
        EditError::FollowUp(Box::new(EditError::DuplicateId("loops")))
    );
    assert_eq!(data, before);
    assert_eq!(sel, [id(1)].into());
    assert_eq!((h.undo.len(), h.redo.len()), (1, 1));
    assert_eq!(h.retained_bytes(), bytes);

    // a new drawing step keeps the redo of the rest it does not touch
    followed(
        &mut h,
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(1, 2, None), Change::SetShapeCounter(2)],
        None,
        Vec::new(),
    )
    .unwrap();
    assert_eq!((h.undo.len(), h.redo.len()), (2, 1));
    // unless its follow-up writes what that redo step would write
    followed(
        &mut h,
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(2, 4, None), Change::SetShapeCounter(4)],
        None,
        vec![Change::SetNotes("y".into())],
    )
    .unwrap();
    assert_eq!((h.undo.len(), h.redo.len()), (3, 0));
    assert_eq!(h.undo_kinds().last(), Some(&Kind::Both));

    // a step that changes nothing asks for no follow-up
    let before = data.clone();
    let changed = h
        .record_followed(&mut data, &mut sel, None, Vec::new(), None, |_| {
            panic!("no follow-up for a step that changed nothing")
        })
        .unwrap();
    assert!(!changed.any());
    assert_eq!(data, before);
}

#[test]
fn a_step_is_tried_on_a_copy_with_the_states_the_edit_menu_passes_next() {
    let mut data = shapes::blank_project().data;
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    h.record(
        &mut data,
        &mut sel,
        "Add shape",
        vec![shape(0, 1, None), Change::SetShapeCounter(1)],
        None,
    )
    .unwrap();
    note(&mut h, &mut data, &mut sel, "x".into());
    note(&mut h, &mut data, &mut sel, "y".into());
    let done = data.clone();
    assert!(!h.next_writes_groups(Scope::Drawing, true));

    // the drawing step past both notes, then the notes as the Edit menu takes them back: newest first
    let mut seen = vec![];
    assert!(h.step_keeps(&data, Scope::Drawing, true, |d| {
        seen.push((d.loops.len(), d.notes.clone()));
        true
    }));
    assert_eq!(
        seen,
        [(0, "y".to_string()), (0, "x".into()), (0, String::new())]
    );
    assert_eq!(data, done);
    assert_eq!((h.undo.len(), h.redo.len()), (3, 0));
    // the first state that is not settled decides
    let mut asked = 0;
    assert!(!h.step_keeps(&data, Scope::Drawing, true, |d| {
        asked += 1;
        d.notes != "x"
    }));
    assert_eq!(asked, 2);

    // in order there is one state to ask about, and none without a step
    let mut seen = vec![];
    assert!(h.step_keeps(&data, Scope::All, true, |d| {
        seen.push((d.loops.len(), d.notes.clone()));
        true
    }));
    assert_eq!(seen, [(1, "x".to_string())]);
    assert!(h.step_keeps(&data, Scope::All, false, |_| false));
    h.undo(&mut data, &mut sel, Scope::Drawing)
        .unwrap()
        .unwrap();
    let mut seen = vec![];
    assert!(!h.step_keeps(&data, Scope::Drawing, false, |d| {
        seen.push(d.clone());
        false
    }));
    assert_eq!(seen, [done]);
}

/// A group holding a box's record with outside cut `cut`, a setting of `text` and `plates` plates.
fn boxed_group(cut: Option<OperationId>, text: &str, plates: usize) -> crate::model::ShapeGroup {
    use crate::model::{BoxRecord, Generated, PlateRef, SavedValue};
    let mut settings = crate::model::SavedSettings::new();
    settings.insert("cutter".into(), SavedValue::Text(text.to_string()));
    crate::model::ShapeGroup {
        id: 3,
        name: "Box".into(),
        locked: false,
        text: None,
        linked: None,
        generated: Some(Generated::Box(BoxRecord {
            v: 1,
            settings,
            plates: (0..plates)
                .map(|panel| PlateRef {
                    panel,
                    outline: id(panel as u64 + 1),
                    holes: vec![id(100), id(101)],
                })
                .collect(),
            cut,
            follow: true,
            t: 6.0,
            dia: None,
        })),
    }
}

#[test]
fn scoped_redo_refuses_a_box_record_whose_outside_cut_is_not_there() {
    let (mut h, mut sel) = (Journal::default(), Selection::new());
    let mut data = shapes::blank_project().data;
    let cut = cut(&data, 1);
    h.record(
        &mut data,
        &mut sel,
        "Add operation",
        vec![operation(0, cut), Change::SetOpCounter(1)],
        None,
    )
    .unwrap();
    // a box whose record names that operation as its outside cut; its plate is not cut by it
    let Change::Shape(ListEdit::Insert { at, mut value }) = shape(0, 1, None) else {
        unreachable!()
    };
    value.grp = Some(3);
    h.record(
        &mut data,
        &mut sel,
        "Box",
        vec![
            Change::Group(ListEdit::Insert {
                at: 0,
                value: boxed_group(Some(op(1)), "", 1),
            }),
            Change::Shape(ListEdit::Insert { at, value }),
            Change::SetShapeCounter(1),
        ],
        None,
    )
    .unwrap();
    for _ in 0..2 {
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    assert_eq!(
        h.redo(&mut data, &mut sel, Scope::Drawing),
        Err(StepError::Conflict {
            intervening: "Add operation".into()
        }),
    );
    assert!(data.ops.is_empty() && data.groups.is_empty() && data.loops.is_empty());
    for _ in 0..2 {
        h.redo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
    }
    assert_eq!(data.groups, [boxed_group(Some(op(1)), "", 1)]);
}

#[test]
fn the_budget_counts_what_a_generated_sets_record_keeps() {
    let retained = |group: crate::model::ShapeGroup| {
        let (mut h, mut sel) = (Journal::default(), Selection::new());
        let mut data = shapes::blank_project().data;
        h.record(
            &mut data,
            &mut sel,
            "Box",
            vec![Change::Group(ListEdit::Insert {
                at: 0,
                value: group,
            })],
            None,
        )
        .unwrap();
        // taken back, the list keeps the group to put it in again
        h.undo(&mut data, &mut sel, Scope::All).unwrap().unwrap();
        h.retained_bytes()
    };
    let mut plain = boxed_group(None, "", 0);
    plain.generated = None;
    let small = retained(boxed_group(None, "", 0));
    assert!(small > retained(plain), "the settings map");
    let text = "x".repeat(4096);
    let plates = 64;
    let big = retained(boxed_group(None, &text, plates));
    let plate = size_of::<crate::model::PlateRef>() + 2 * size_of::<ObjectId>();
    assert!(big >= small + text.len() + plates * plate, "{big} {small}");
}
