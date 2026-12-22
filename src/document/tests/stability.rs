//! Regression tests for the PR #126 stabilization pass: net-zero replacement steps, gestures that cannot be closed, undo
//! and redo replays that fail, and refreshes of linked features that are refused.

use super::super::*;
use super::{doc, first_id, with_failing_linked_refresh};
use crate::commands;
use crate::history::{Kind, Scope};
use crate::shapes::linked::{self, Feature};
use crate::shapes::{new_rect, LinkedOffset, OffsetSide};

fn replace(value: LoopData) -> Change {
    Change::Shape(edit::ListEdit::Replace {
        id: value.id,
        value,
    })
}

fn shifted(d: &Document, id: ObjectId, dx: i64) -> LoopData {
    let mut s = d.data().loops.iter().find(|l| l.id == id).unwrap().clone();
    for p in s.pts.chunks_mut(2) {
        p[0] += dx;
    }
    s
}

/// A document with one undone notes step, so it has a step to redo.
fn doc_with_redo() -> Document {
    let mut d = doc();
    d.apply(Some("Notes"), vec![Change::SetNotes("redo me".into())])
        .unwrap();
    d.undo(Scope::All).unwrap();
    d.clear_dirty();
    assert_eq!(d.history().redo_len(), 1);
    d
}

// ------------------------------------------------------------------------------------------------- finding 1: net zero

#[test]
fn a_step_that_replaces_and_restores_a_shape_records_nothing_and_keeps_redo() {
    let mut d = doc_with_redo();
    let (id, ver, before) = (first_id(&d), d.edit_ver(), d.data().clone());
    let original = shifted(&d, id, 0);
    let batch = vec![
        replace(shifted(&d, id, 5000)),
        replace(shifted(&d, id, 9000)),
        replace(original),
    ];
    // a refresh of linked features would be refused here: a step that changed nothing must not ask for one
    let changed = with_failing_linked_refresh(|| d.apply(None, batch)).unwrap();
    assert!(!changed.any());
    assert_eq!(*d.data(), before);
    assert_eq!(d.history().undo_len(), 0, "no step");
    assert_eq!(d.history().redo_len(), 1, "redo kept");
    assert!(!d.dirty(), "still saved");
    assert_eq!(d.edit_ver(), ver, "nothing to regenerate");
    assert_eq!(d.redo(Scope::All).map(|c| c.rest), Some(true));
    assert_eq!(d.data().notes, "redo me");
}

#[test]
fn a_mixed_step_with_a_restored_shape_is_a_step_of_the_rest_only() {
    let mut d = doc();
    let id = first_id(&d);
    let batch = vec![
        replace(shifted(&d, id, 5000)),
        Change::SetNotes("only this".into()),
        replace(shifted(&d, id, 0)),
    ];
    let changed = d.apply(None, batch).unwrap();
    assert_eq!(
        changed,
        Changed {
            drawing: false,
            rest: true
        }
    );
    assert_eq!(d.history().undo_kinds(), vec![Kind::Project]);
    assert!(
        d.undo(Scope::Drawing).is_none(),
        "nothing for the drawing undo"
    );
    assert!(d.undo(Scope::All).is_some_and(|c| c.rest && !c.drawing));
    assert!(d.data().notes.is_empty());
}

// --------------------------------------------------------------------------------- finding 2: gestures that cannot close

/// A drag of the first shape, then that shape taken out of the project behind the history's back: the gesture's net
/// change can be neither recorded nor taken back.
fn stranded_drag() -> (Document, ObjectId) {
    let mut d = doc();
    d.apply(Some("Notes"), vec![Change::SetNotes("earlier".into())])
        .unwrap();
    let id = first_id(&d);
    commands::drag_selection(&mut d, &[id].into(), 3.0, 0.0).unwrap();
    d.file.data.loops.retain(|l| l.id != id);
    (d, id)
}

#[test]
fn a_gesture_that_can_be_neither_recorded_nor_taken_back_is_reported_and_clears_the_history() {
    let (mut d, _) = stranded_drag();
    let ver = d.edit_ver();
    d.clear_dirty();
    d.end_continuous();
    assert!(!d.in_continuous());
    assert_eq!(
        d.take_gesture_failure(),
        Some(GestureFailure::Stranded {
            error: EditError::MissingId("loops")
        })
    );
    assert!(d.take_gesture_failure().is_none(), "reported once");
    assert!(d.dirty(), "the change stays and is unsaved");
    assert!(d.edit_ver() > ver);
    assert_eq!(
        (d.history().undo_len(), d.history().redo_len()),
        (0, 0),
        "no step left that would replay over the change"
    );
}

#[test]
fn a_gesture_that_cannot_be_cancelled_is_reported_too() {
    let (mut d, _) = stranded_drag();
    let changed = d.cancel_continuous();
    assert!(!changed.any());
    assert!(!d.in_continuous());
    assert!(matches!(
        d.take_gesture_failure(),
        Some(GestureFailure::Stranded { .. })
    ));
    assert_eq!(d.history().undo_len(), 0);
    assert!(d.dirty());
}

#[test]
fn a_step_that_closes_a_stranded_gesture_still_runs_and_is_undoable() {
    let (mut d, id) = stranded_drag();
    d.apply(Some("Notes"), vec![Change::SetNotes("after".into())])
        .unwrap();
    assert!(matches!(
        d.take_gesture_failure(),
        Some(GestureFailure::Stranded { .. })
    ));
    assert_eq!(d.history().undo_len(), 1);
    assert!(d.undo(Scope::All).is_some());
    assert_eq!(d.data().notes, "earlier");
    assert!(d.data().loops.iter().all(|l| l.id != id));
}

#[test]
fn a_gesture_that_closes_normally_reports_nothing() {
    let mut d = doc();
    let id = first_id(&d);
    commands::drag_selection(&mut d, &[id].into(), 3.0, 0.0).unwrap();
    d.end_continuous();
    commands::drag_selection(&mut d, &[id].into(), 3.0, 0.0).unwrap();
    d.cancel_continuous();
    assert!(d.take_gesture_failure().is_none());
    assert_eq!(d.history().undo_len(), 1);
}

/// What the usage recorder counts as one edit: a gesture, however many frames it took and whoever closed it.
#[test]
fn a_closed_gesture_is_counted_once_by_what_it_came_to() {
    let mut d = doc();
    let sel = [first_id(&d)].into();
    let ends = |changed, unchanged| GestureEnds { changed, unchanged };
    for _ in 0..5 {
        commands::drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    }
    assert_eq!(d.take_gesture_ends(), ends(0, 0), "still open");
    d.end_continuous();
    d.end_continuous();
    assert_eq!(d.take_gesture_ends(), ends(1, 0));
    assert_eq!(d.take_gesture_ends(), ends(0, 0), "reported once");
    // back where it began, then cancelled
    commands::drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    commands::drag_selection(&mut d, &sel, -1.0, 0.0).unwrap();
    d.end_continuous();
    commands::drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    d.cancel_continuous();
    assert_eq!(d.take_gesture_ends(), ends(0, 2));
    // a step and an undo close the gesture before them
    commands::drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    d.apply(Some("Notes"), vec![Change::SetNotes("a".into())])
        .unwrap();
    commands::drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    d.undo(Scope::All);
    assert_eq!(d.take_gesture_ends(), ends(2, 0));
    // one that could not be closed is a failure, not an end
    let (mut d, _) = stranded_drag();
    d.end_continuous();
    assert_eq!(d.take_gesture_ends(), ends(0, 0));
}

// --------------------------------------------------------------------------------------- finding 4: replay errors

#[test]
fn an_undo_whose_replay_fails_says_why_and_changes_nothing() {
    let mut d = doc();
    let id = first_id(&d);
    assert_eq!(
        d.try_undo(Scope::All),
        Ok(None),
        "an empty list is not an error"
    );
    commands::translate_selection(&mut d, &[id].into(), 2.0, 0.0).unwrap();
    let shape = d.file.data.loops.remove(0);
    d.clear_dirty();
    let (ver, before) = (d.edit_ver(), d.data().clone());
    assert_eq!(
        d.try_undo(Scope::All),
        Err(StepFailure::Invalid(EditError::MissingId("loops")))
    );
    assert_eq!(*d.data(), before);
    assert_eq!(d.history().undo_len(), 1, "the step stays on its list");
    assert_eq!(d.edit_ver(), ver);
    assert!(!d.dirty());
    assert!(d.undo(Scope::All).is_none());

    // recoverable: with the shape back the same step replays
    d.file.data.loops.insert(0, shape);
    assert!(d.try_undo(Scope::All).unwrap().is_some_and(|c| c.drawing));
    assert_eq!(d.history().redo_len(), 1);
}

#[test]
fn a_redo_whose_replay_fails_says_why_and_changes_nothing() {
    let mut d = doc();
    let id = first_id(&d);
    commands::translate_selection(&mut d, &[id].into(), 2.0, 0.0).unwrap();
    d.undo(Scope::All).unwrap();
    let shape = d.file.data.loops.remove(0);
    let before = d.data().clone();
    assert_eq!(
        d.try_redo(Scope::All),
        Err(StepFailure::Invalid(EditError::MissingId("loops")))
    );
    assert_eq!(*d.data(), before);
    assert_eq!(d.history().redo_len(), 1);
    d.file.data.loops.insert(0, shape);
    assert!(d.try_redo(Scope::All).unwrap().is_some());
}

#[test]
fn a_refused_step_is_an_error_too() {
    let mut d = doc();
    let id = first_id(&d);
    // a drawing step that changed the rest as well, then a step of the rest: the drawing undo would have to skip it (M1)
    d.apply(
        None,
        vec![
            replace(shifted(&d, id, 1000)),
            Change::SetNotes("both".into()),
        ],
    )
    .unwrap();
    d.apply(None, vec![Change::SetNotes("rest".into())])
        .unwrap();
    assert_eq!(
        d.try_undo(Scope::Drawing),
        Err(StepFailure::Refused(StepRefusal::Skips))
    );
    assert_eq!(d.history().undo_len(), 2);
}

// ------------------------------------------------------------------------------------ finding 3: linked refresh failures

/// A rectangle with a linked inset offset of it, and an undone notes step to redo.
fn linked_doc() -> (Document, ObjectId) {
    let mut file = shapes::blank_project();
    let mut outline = new_rect([0.0, 0.0], [60.0, 40.0], 0.0, None);
    outline.id = crate::ids::fresh(&mut file.data);
    let source = outline.id;
    file.data.loops.push(outline);
    let mut d = Document::new(file, String::new());
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source,
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    commands::linked::put(&mut d, None, offset, None).unwrap();
    d.apply(Some("Notes"), vec![Change::SetNotes("redo me".into())])
        .unwrap();
    d.undo(Scope::All).unwrap();
    d.clear_dirty();
    (d, source)
}

#[test]
fn a_refused_refresh_refuses_the_edit_it_follows_and_leaves_everything_as_it_was() {
    let (mut d, source) = linked_doc();
    let (ver, before) = (d.edit_ver(), d.data().clone());
    let (undo, redo) = (d.history().undo_len(), d.history().redo_len());
    let err = with_failing_linked_refresh(|| {
        commands::translate_selection(&mut d, &[source].into(), 5.0, 0.0)
    })
    .unwrap_err();
    assert!(matches!(err, EditError::FollowUp(_)), "{err:?}");
    assert_eq!(d.take_refusal(), Some(err), "reported");
    assert_eq!(
        *d.data(),
        before,
        "the source did not move without its result"
    );
    assert_eq!(
        (d.history().undo_len(), d.history().redo_len()),
        (undo, redo)
    );
    assert_eq!(d.edit_ver(), ver);
    assert!(!d.dirty());
    assert!(linked::check_cutting(d.data()).is_ok());

    // recoverable: once the refresh works, the same edit moves the source and its result in one step
    let result_before = d.data().loops.iter().find(|l| l.grp.is_some()).cloned();
    commands::translate_selection(&mut d, &[source].into(), 5.0, 0.0).unwrap();
    assert_eq!(d.history().undo_len(), undo + 1);
    assert_ne!(
        d.data().loops.iter().find(|l| l.grp.is_some()).cloned(),
        result_before,
        "the result followed"
    );
    assert!(linked::check_cutting(d.data()).is_ok());
}

#[test]
fn a_refused_refresh_refuses_the_gesture_frame_and_keeps_the_frames_before_it() {
    let (mut d, source) = linked_doc();
    let before = d.data().clone();
    let sel: Selection = [source].into();
    commands::drag_selection(&mut d, &sel, 2.0, 0.0).unwrap();
    let after_first = d.data().clone();
    assert!(linked::check_cutting(&after_first).is_ok());
    let err = with_failing_linked_refresh(|| commands::drag_selection(&mut d, &sel, 2.0, 0.0))
        .unwrap_err();
    assert!(matches!(err, EditError::FollowUp(_)));
    assert_eq!(*d.data(), after_first, "the refused frame changed nothing");
    assert!(d.in_continuous(), "the gesture stays open");
    assert!(linked::check_cutting(d.data()).is_ok());
    commands::drag_selection(&mut d, &sel, 2.0, 0.0).unwrap();
    d.end_continuous();
    assert!(d.take_gesture_failure().is_none());
    let undo = d.history().undo_len();
    assert!(d.undo(Scope::All).is_some());
    assert_eq!(d.history().undo_len(), undo - 1, "the drag is one step");
    let mut back = d.data().clone();
    back.sid = before.sid;
    assert_eq!(back, before);
}

#[test]
fn a_refused_refresh_on_the_first_frame_leaves_an_empty_gesture_that_records_nothing() {
    let (mut d, source) = linked_doc();
    let before = d.data().clone();
    let redo = d.history().redo_len();
    with_failing_linked_refresh(|| commands::drag_selection(&mut d, &[source].into(), 2.0, 0.0))
        .unwrap_err();
    d.end_continuous();
    assert_eq!(*d.data(), before);
    assert_eq!(d.history().redo_len(), redo, "redo kept");
    assert!(!d.dirty());
}
