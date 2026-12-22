use super::*;
use crate::history;
use crate::model::Operation;

mod linked;
mod stability;

thread_local! {
    /// Makes this thread's refreshes of linked features produce a batch the journal refuses ([`fail_linked_refresh`]).
    static FAIL_LINKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// True while a test on this thread has asked the refresh of linked features to fail (`linked_changes`).
pub(super) fn fail_linked_refresh() -> bool {
    FAIL_LINKED.with(std::cell::Cell::get)
}

/// Runs `f` with every refresh of linked features on this thread refused by the journal.
pub(super) fn with_failing_linked_refresh<T>(f: impl FnOnce() -> T) -> T {
    FAIL_LINKED.with(|c| c.set(true));
    let out = f();
    FAIL_LINKED.with(|c| c.set(false));
    out
}

fn doc() -> Document {
    let mut f = shapes::blank_project();
    f.data
        .loops
        .push(shapes::new_circle([20.0, 20.0], 5.0, None));
    f.data
        .loops
        .push(shapes::new_rect([40.0, 10.0], [60.0, 30.0], 0.0, None));
    Document::new(f, String::new())
}

fn first_id(d: &Document) -> ObjectId {
    d.data().loops[0].id
}

#[test]
#[ignore = "release performance gate for the phase 2 document"]
fn a_5000_shape_drag_is_one_snapshot_and_one_undo_step() {
    let mut file = shapes::blank_project();
    file.data.loops = (0..5000)
        .map(|i| shapes::new_rect([i as f64, 0.0], [i as f64 + 0.5, 0.5], 0.0, None))
        .collect();
    let mut d = Document::new(file, String::new());
    let original = d.data().clone();
    let started = std::time::Instant::now();
    for _ in 0..20 {
        let crate::commands::Outcome {
            value: _, changed, ..
        } = crate::commands::run_continuous(&mut d, Some("Move"), |data| {
            for shape in &mut data.loops {
                shapes::translate(shape, 1.0, 0.0);
            }
        })
        .unwrap();
        assert!(changed.drawing && !changed.rest);
        assert_eq!(
            d.history().undo_len(),
            0,
            "the step is recorded when the gesture closes"
        );
    }
    d.end_continuous();
    eprintln!(
        "5000 shapes, 20 continuous frames: {:.2} ms total",
        started.elapsed().as_secs_f64() * 1000.0
    );
    assert_eq!(d.history().undo_len(), 1);
    d.undo(Scope::All);
    assert!(history::drawing_eq(&original, d.data()));
    assert!(history::rest_eq(&original, d.data()));
    d.redo(Scope::All);
    assert_eq!(d.data().loops[0].pts[0], original.loops[0].pts[0] + 20_000);
}

#[test]
fn a_continuous_frame_that_changes_nothing_opens_no_gesture() {
    let mut d = doc();
    let original = d.data().clone();
    let ver = d.edit_ver();
    let snap = d.edit_snapshot();
    // a panel drawn every frame: nothing typed, nothing dragged
    for _ in 0..3 {
        let crate::commands::Outcome {
            value: _,
            changed: c,
            ..
        } = crate::commands::run_continuous(&mut d, None, |p| {
            let _ = p.loops.len();
        })
        .unwrap();
        assert!(!c.any());
    }
    assert!(!d.in_continuous() && d.history().undo_len() == 0 && !d.dirty() && d.edit_ver() == ver);
    assert!(
        Arc::ptr_eq(&snap, &d.edit_snapshot()),
        "the shared snapshot survives frames that change nothing"
    );
    drop(snap);
    // the first frame that changes something opens the gesture, with the state from before it as its undo step
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run_continuous(&mut d, Some("Move"), |p| {
        shapes::translate(&mut p.loops[0], 5.0, 0.0)
    })
    .unwrap();
    assert!(c.drawing && d.in_continuous());
    crate::commands::run_continuous(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 5.0, 0.0)
    })
    .unwrap();
    d.end_continuous();
    assert_eq!(d.history().undo_len(), 1);
    assert_eq!(d.history().undo_step(0).map(|s| s.0), Some("Move"));
    d.undo(Scope::All);
    assert_eq!(*d.data(), original, "one undo takes the whole gesture back");
}

#[test]
fn the_kept_fingerprint_follows_every_kind_of_change() {
    // after any write, a continuous frame must still see exactly what it changed (the kept fingerprint is never stale)
    fn frame_sees(d: &mut Document, f: impl FnOnce(&mut ProjectData)) -> Changed {
        let before = d.data().clone();
        let crate::commands::Outcome {
            value: _,
            changed: c,
            ..
        } = crate::commands::run_continuous(d, None, f).unwrap();
        assert_eq!(
            c.drawing,
            !history::drawing_eq(&before, d.data()),
            "drawing"
        );
        assert_eq!(c.rest, !history::rest_eq(&before, d.data()), "rest");
        d.end_continuous();
        c
    }
    let nudge = |p: &mut ProjectData| shapes::translate(&mut p.loops[0], 1.0, 0.0);
    let mut d = doc();
    assert!(!frame_sees(&mut d, |_| {}).any());
    assert!(frame_sees(&mut d, nudge).drawing);
    crate::commands::run(&mut d, None, |p| p.stock.t += 1.0).unwrap();
    assert!(frame_sees(&mut d, |p| p.stock.t -= 1.0).rest);
    d.undo(Scope::All);
    assert!(!frame_sees(&mut d, |_| {}).any());
    d.redo(Scope::All);
    assert!(frame_sees(&mut d, nudge).drawing);
    let tools = d.data().tools.iter().skip(1).cloned().collect::<Vec<_>>();
    d.sync_tools(tools, false);
    assert!(!frame_sees(&mut d, |_| {}).any());
    d.set_active_op(OperationId::from_wire(7));
    d.toggle_hidden_op(OperationId::from_wire(3).unwrap());
    assert!(
        !frame_sees(&mut d, |_| {}).any(),
        "view state is not fingerprinted"
    );
    let orig = d.take_scratch();
    assert!(frame_sees(&mut d, nudge).drawing);
    d.restore_scratch(orig);
    assert!(!frame_sees(&mut d, |_| {}).any());
    assert!(frame_sees(&mut d, nudge).drawing);
    let mut f = d.file().clone();
    f.data.loops.truncate(1);
    d.replace(f, String::new());
    assert!(frame_sees(&mut d, nudge).drawing);
    assert!(!frame_sees(&mut d, |_| {}).any());
}

#[test]
fn a_new_document_is_normalized_clean_and_has_no_history() {
    let d = doc();
    assert!(d
        .data()
        .loops
        .iter()
        .all(|l| l.id > crate::ids::ObjectId::NONE && l.id.get() < ids::EXPANDED_ID));
    assert!(!d.dirty());
    assert!(!d.history().can_undo(Scope::All));
}

#[test]
fn an_edit_that_changes_nothing_records_no_step_and_keeps_the_version() {
    let mut d = doc();
    let v = d.edit_ver();
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run(&mut d, None, |_| ()).unwrap();
    assert_eq!(c, Changed::default());
    assert_eq!(d.edit_ver(), v);
    assert!(!d.dirty());
    assert!(d.history().undo_len() == 0);
    // a change put straight back is no change either
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run(&mut d, None, |p| {
        p.stock.w += 1.0;
        p.stock.w -= 1.0;
    })
    .unwrap();
    assert!(!c.any());
    assert!(d.history().undo_len() == 0);
}

#[test]
fn an_edit_is_one_named_step_and_says_what_changed() {
    let mut d = doc();
    let v = d.edit_ver();
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run(&mut d, Some("Widen stock"), |p| p.stock.w += 10.0).unwrap();
    assert_eq!(
        c,
        Changed {
            drawing: false,
            rest: true
        }
    );
    assert!(d.edit_ver() > v && d.dirty());
    assert_eq!(d.history().undo_len(), 1);
    assert_eq!(d.history().undo_label(0), "Widen stock");
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 5.0, 0.0)
    })
    .unwrap();
    assert_eq!(
        c,
        Changed {
            drawing: true,
            rest: false
        }
    );
    assert_eq!(
        d.history().undo_label(1),
        "Move circle",
        "unnamed steps are named by changes::label"
    );
    let w = d.data().stock.w;
    assert!(d.undo(Scope::Drawing).is_some_and(|c| c.drawing && !c.rest));
    assert_eq!(d.data().stock.w, w);
    assert!(d.undo(Scope::All).is_some_and(|c| c.rest));
    assert_eq!(d.data().stock.w, w - 10.0);
}

#[test]
fn edits_normalize_ids_and_repair_references() {
    let mut d = doc();
    crate::commands::run(&mut d, None, |p| {
        p.loops.push(shapes::new_circle([80.0, 20.0], 3.0, None));
        p.loops[0].ops.push(OperationId::from_wire(99).unwrap()); // no such operation
    })
    .unwrap();
    let ls = &d.data().loops;
    assert!(ls[2].id > crate::ids::ObjectId::NONE && ls[2].id != ls[0].id && ls[2].id != ls[1].id);
    assert!(
        ls[0].ops.is_empty(),
        "a dangling operation reference is dropped"
    );
}

#[test]
fn a_drag_that_ends_moved_is_one_step() {
    let mut d = doc();
    let orig = d.data().clone();
    for _ in 0..5 {
        let crate::commands::Outcome {
            value: _,
            changed: c,
            ..
        } = crate::commands::run_continuous(&mut d, None, |p| {
            shapes::translate(&mut p.loops[0], 1.0, 0.0)
        })
        .unwrap();
        assert!(c.drawing && !c.rest);
    }
    d.end_continuous();
    assert!(d.dirty());
    assert_eq!(d.history().undo_len(), 1);
    d.undo(Scope::Drawing);
    assert_eq!(d.data(), &orig);
}

#[test]
fn a_drag_away_and_back_leaves_no_step_keeps_redo_and_restores_the_flag() {
    let mut d = doc();
    // a redo entry that must survive
    crate::commands::run(&mut d, None, |p| p.stock.w += 10.0).unwrap();
    d.undo(Scope::All);
    d.clear_dirty();
    assert_eq!(d.history().redo_len(), 1);
    let mut vers = vec![d.edit_ver()];
    for dx in [3.0, 3.0, -3.0, -3.0] {
        let crate::commands::Outcome {
            value: _,
            changed: c,
            ..
        } = crate::commands::run_continuous(&mut d, None, |p| {
            shapes::translate(&mut p.loops[0], dx, 0.0)
        })
        .unwrap();
        assert!(
            c.drawing,
            "every frame that moves the shape is a change, the way back too"
        );
        vers.push(d.edit_ver());
    }
    assert!(
        vers.windows(2).all(|w| w[1] > w[0]),
        "the version grows on every frame: {vers:?}"
    );
    assert!(d.dirty(), "dirty while the gesture is in flight");
    d.end_continuous();
    assert!(d.history().undo_len() == 0, "no empty step");
    assert_eq!(d.history().redo_len(), 1, "the redo list is kept");
    assert!(
        !d.dirty(),
        "a clean project dragged away and back stays clean"
    );
    assert!(
        d.edit_ver() >= *vers.last().unwrap_or(&0),
        "the version never goes back"
    );
}

#[test]
fn a_frame_that_changes_nothing_says_so() {
    let mut d = doc();
    let v = d.edit_ver();
    let crate::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = crate::commands::run_continuous(&mut d, None, |_| ()).unwrap();
    assert!(!c.any());
    assert_eq!(d.edit_ver(), v);
    d.end_continuous();
    assert!(d.history().undo_len() == 0);
}

#[test]
fn a_discrete_edit_or_undo_closes_an_open_gesture_first() {
    let mut d = doc();
    crate::commands::run_continuous(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 2.0, 0.0)
    })
    .unwrap();
    crate::commands::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    assert!(!d.in_continuous());
    assert_eq!(
        d.history().undo_len(),
        2,
        "the drag and the stock change are two steps"
    );

    let mut d = doc();
    let orig = d.data().clone();
    crate::commands::run_continuous(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 2.0, 0.0)
    })
    .unwrap();
    assert!(d.undo(Scope::All).is_some());
    assert!(!d.in_continuous());
    assert_eq!(d.data(), &orig, "undo takes back the gesture it closed");
}

/// Two shapes, each with a manual tab, used by one profile operation.
fn doc_with_manual_tabs() -> Document {
    let mut d = doc();
    crate::commands::run(&mut d, None, |p| {
        let o = shapes::default_op_params(&p.tools[0].id);
        p.ops.push(Operation {
            id: OperationId::from_wire(1).unwrap(),
            name: String::new(),
            p: o,
        });
        p.loops.clear();
        p.loops.push(shapes::new_rect(
            [10.0, 10.0],
            [50.0, 40.0],
            0.0,
            OperationId::from_wire(1),
        ));
        p.loops.push(shapes::new_rect(
            [60.0, 10.0],
            [100.0, 40.0],
            0.0,
            OperationId::from_wire(1),
        ));
    })
    .unwrap();
    crate::commands::run(&mut d, None, |p| {
        let mut tabs = vec![];
        for (i, along) in [(0usize, 0.25), (1, 0.75)] {
            let b = shapes::bbox(&p.loops[i]).unwrap_or([0.0; 4]);
            let id = p.loops[i].id;
            tabs.extend(shapes::tab_anchor(
                &p.loops,
                id,
                [b[0] + along * (b[2] - b[0]), b[1]],
            ));
        }
        p.ops[0].p.tab_pts = Some(tabs);
    })
    .unwrap();
    assert_eq!(d.data().ops[0].p.tab_pts.as_ref().map(Vec::len), Some(2));
    d
}

#[test]
fn tab_carrying_edits_undo_and_redo_whole_through_the_document_under_both_scopes() {
    type Edit = (&'static str, fn(&mut ProjectData));
    let edits: [Edit; 3] = [
        ("delete", |p| {
            let sel: Selection = [p.loops[1].id].into_iter().collect();
            shapes::delete_shapes(p, &sel);
        }),
        ("mirror", |p| {
            let sel: Selection = p.loops.iter().map(|l| l.id).collect();
            let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &sel);
            shapes::mirror_selection(&mut p.loops, &mut p.ops, &sel, true, &tabs0);
        }),
        ("rotate", |p| {
            let sel: Selection = p.loops.iter().map(|l| l.id).collect();
            let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &sel);
            shapes::rotate_selection(&mut p.loops, &mut p.ops, &sel, [55.0, 25.0], 90.0, &tabs0);
        }),
    ];
    for (name, edit) in edits {
        for scope in [Scope::Drawing, Scope::All] {
            let mut d = doc_with_manual_tabs();
            let old = d.data().clone();
            crate::commands::run(&mut d, None, edit).unwrap();
            let new = d.data().clone();
            assert!(d.undo(scope).is_some(), "{name}/{scope:?}");
            assert_eq!(
                d.data(),
                &old,
                "{name}/{scope:?}: shapes and tabs back together"
            );
            assert_eq!(
                d.history().redo_len(),
                1,
                "{name}/{scope:?}: one whole redo entry"
            );
            assert!(d.redo(scope).is_some(), "{name}/{scope:?}");
            assert_eq!(d.data(), &new, "{name}/{scope:?}: forward together");
            assert!(
                d.history().redo_len() == 0,
                "{name}/{scope:?}: no split entry left"
            );
        }
    }
}

#[test]
fn undo_and_redo_repair_references_and_prune_the_selection() {
    let mut d = doc_with_manual_tabs();
    let (a, b) = (d.data().loops[0].id, d.data().loops[1].id);
    // a drawing step: a third shape on the operation
    crate::commands::run(&mut d, None, |p| {
        let mut l = shapes::new_circle([120.0, 20.0], 4.0, None);
        l.ops = vec![OperationId::from_wire(1).unwrap()];
        p.loops.push(l);
    })
    .unwrap();
    let c = d.data().loops[2].id;
    d.set_selection([a, b, c].into_iter().collect());
    d.set_active_op(OperationId::from_wire(1));
    d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
    // then the operation goes (a rest step that also drops its links and tabs)
    crate::commands::run(&mut d, None, |p| p.ops.clear()).unwrap();
    assert!(d.data().loops.iter().all(|l| l.ops.is_empty()));
    // the drawing undo skips nothing it may not: the op deletion is Kind::Both (links on shapes changed), so take it back,
    // then undo the drawing step: shape c goes and leaves the selection
    assert!(d.undo(Scope::All).is_some());
    assert!(d.undo(Scope::Drawing).is_some());
    assert!(!d.data().loops.iter().any(|l| l.id == c));
    assert!(
        !d.selection().contains(&c),
        "the selection is pruned to surviving shapes"
    );
    assert!(d.selection().contains(&a) && d.selection().contains(&b));
    // redo the drawing step, then the deletion: references stay valid and the view fields follow the live operations
    assert!(d.redo(Scope::Drawing).is_some());
    assert!(d.redo(Scope::All).is_some());
    let p = d.data();
    assert!(p.ops.is_empty());
    assert!(
        p.loops.iter().all(|l| l.ops.is_empty()),
        "no shape keeps a link to the deleted operation"
    );
    assert!(
        p.hidden_ops.is_empty() && p.act.is_none(),
        "view fields name no deleted operation"
    );
}

#[test]
fn a_drawing_undo_keeps_the_view_fields() {
    let mut d = doc_with_manual_tabs();
    crate::commands::run(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 5.0, 0.0)
    })
    .unwrap();
    d.set_active_op(OperationId::from_wire(1));
    d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
    d.undo(Scope::Drawing);
    assert_eq!(
        (d.data().act, d.data().hidden_ops.clone()),
        (
            OperationId::from_wire(1),
            vec![OperationId::from_wire(1).unwrap()]
        )
    );
}

#[test]
fn the_shape_id_counter_is_never_lowered() {
    let mut d = doc();
    crate::commands::run(&mut d, None, |p| {
        p.loops.push(shapes::new_circle([80.0, 20.0], 3.0, None))
    })
    .unwrap();
    let sid = d.data().sid;
    d.undo(Scope::All);
    assert!(d.data().sid >= sid);
    crate::commands::run(&mut d, None, |p| {
        p.loops.push(shapes::new_circle([90.0, 20.0], 3.0, None))
    })
    .unwrap();
    assert!(
        d.data().loops.last().is_some_and(|l| l.id.get() > sid),
        "an id is never handed out twice"
    );
}

#[test]
fn view_changes_are_no_step_and_leave_the_version_and_flag() {
    let mut d = doc_with_manual_tabs();
    d.clear_dirty();
    let (v, n) = (d.edit_ver(), d.history().undo_len());
    d.set_active_op(OperationId::from_wire(1));
    d.toggle_hidden_op(OperationId::from_wire(1).unwrap());
    assert_eq!(
        d.data().hidden_ops,
        vec![OperationId::from_wire(1).unwrap()]
    );
    d.toggle_hidden_op(OperationId::from_wire(1).unwrap());
    assert!(d.data().hidden_ops.is_empty());
    d.set_hidden_ops(vec![OperationId::from_wire(1).unwrap()]);
    assert_eq!(
        (d.edit_ver(), d.history().undo_len(), d.dirty()),
        (v, n, false)
    );
}

#[test]
fn tool_and_machine_syncs_bump_only_when_changed_and_record_no_step() {
    let mut d = doc_with_manual_tabs();
    d.clear_dirty();
    let n0 = d.history().undo_len();
    let v = d.edit_ver();
    let same = d.data().tools.clone();
    assert_eq!(d.sync_tools(same, true), 0);
    assert_eq!(
        (d.edit_ver(), d.dirty()),
        (v, false),
        "no change: nothing bumps"
    );

    let mut other = d.data().tools.clone();
    other.retain(|t| t.id != d.data().ops[0].p.tool);
    let n = d.sync_tools(other.clone(), false);
    assert_eq!(n, 1, "the operation moves to the first cutter");
    assert!(
        d.edit_ver() > v && !d.dirty(),
        "a change bumps the version; the flag only when asked"
    );
    assert_eq!(d.data().tools, other);
    // A sync records no step; it discards the steps whose replay would overwrite what it synced (editing plan, phase 1c).
    assert!(d.history().undo_len() <= n0, "no undo step");
    let n0 = d.history().undo_len();

    let v = d.edit_ver();
    let m = Machine {
        id: "m".into(),
        name: "M".into(),
        safe: Some(12.0),
        ..Machine::default()
    };
    assert!(d.sync_machine(&m, None, true));
    assert!(d.edit_ver() > v && d.dirty());
    assert_eq!(d.data().job.safe, 12.0);
    let v = d.edit_ver();
    assert!(
        !d.sync_machine(&m, None, true),
        "the same machine again changes nothing"
    );
    assert_eq!(d.edit_ver(), v);
    assert_eq!(d.history().undo_len(), n0, "no undo step");
}

#[test]
fn a_scratch_run_leaves_the_document_untouched() {
    let mut d = doc_with_manual_tabs();
    crate::commands::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    d.set_selection([first_id(&d)].into_iter().collect());
    let (data, sel, v, dirty, n) = (
        d.data().clone(),
        d.selection().clone(),
        d.edit_ver(),
        d.dirty(),
        d.history().undo_len(),
    );
    let orig = d.take_scratch();
    assert!(
        d.history().undo_len() == 0,
        "the scratch copy has no history"
    );
    crate::commands::run(&mut d, None, |p| p.loops.clear()).unwrap();
    d.set_selection(BTreeSet::new());
    let previewed = d.restore_scratch(orig);
    assert!(
        previewed.loops.is_empty(),
        "the preview's result comes back"
    );
    assert_eq!(d.data(), &data);
    assert_eq!(
        (
            d.selection(),
            d.edit_ver(),
            d.dirty(),
            d.history().undo_len()
        ),
        (&sel, v, dirty, n)
    );
}

#[test]
fn replacing_the_document_never_lowers_the_version() {
    let mut d = doc();
    crate::commands::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    let v = d.edit_ver();
    d.replace(shapes::blank_project(), "x.json".into());
    assert!(d.edit_ver() > v);
    assert!(!d.dirty() && d.history().undo_len() == 0 && d.path() == "x.json");
}

#[test]
fn saving_keeps_the_path_clears_the_flag_and_takes_the_saved_copy() {
    let mut d = doc();
    crate::commands::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    d.mark_saved("a.project.json");
    assert!(!d.dirty());
    assert_eq!(d.path(), "a.project.json");
    assert_eq!(d.saved_data(), Some(d.data()));
}

#[test]
fn a_save_inside_a_gesture_closes_it_so_what_follows_counts_as_unsaved() {
    // typing, a save, then typing back (or Esc): the file holds the typed text, so the project is not clean afterwards
    for cancel in [false, true] {
        let mut d = doc();
        let before = d.data().clone();
        crate::commands::run_continuous(&mut d, None, |p| p.stock.w += 1.0).unwrap();
        d.mark_saved("a.project.json");
        assert!(!d.in_continuous() && !d.dirty());
        assert_eq!(d.history().undo_len(), 1, "the typed value is a step");
        crate::commands::run_continuous(&mut d, None, |p| p.stock.w -= 1.0).unwrap();
        if cancel {
            d.cancel_continuous();
            assert!(!d.dirty(), "Esc after the save puts back what was saved");
            assert_eq!(d.saved_data(), Some(d.data()));
        } else {
            d.end_continuous();
            assert_eq!(*d.data(), before);
            assert!(
                d.dirty(),
                "back to before the save is not what the file holds"
            );
        }
    }
}

#[test]
fn a_gesture_still_open_can_be_undone() {
    // a value still being typed has no step yet, and Undo takes it back all the same
    let mut d = doc();
    assert!(!d.can_undo(Scope::All));
    crate::commands::run_continuous(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    assert!(d.history().undo_len() == 0 && d.can_undo(Scope::All));
}

/// A gesture frame that adds an operation (a project-panel frame can), as the GUI writes it.
fn gesture_adding_an_operation(d: &mut Document) -> OperationId {
    let sel: crate::selection::Selection = d.data().loops.iter().map(|l| l.id).collect();
    crate::commands::run_continuous(d, None, |p| {
        shapes::add_operation(p, &sel, crate::opkind::OpKind::Pocket);
    })
    .unwrap();
    d.data().ops.last().map(|o| o.id).unwrap()
}

#[test]
fn a_gesture_that_adds_an_operation_hidden_meanwhile_is_still_one_unsaved_step() {
    // regression (PR #126 review): the eye button changes `hidden_ops` outside the gesture; the commit used to refuse the
    // net change, leaving the operation in the project with no undo step and the project marked clean
    let mut d = doc();
    let ops0 = d.data().ops.len();
    let id = gesture_adding_an_operation(&mut d);
    d.toggle_hidden_op(id);
    d.set_active_op(Some(id));
    d.end_continuous();
    assert_eq!(d.data().ops.len(), ops0 + 1);
    assert_eq!(d.history().undo_len(), 1, "one step");
    assert!(d.dirty(), "unsaved");
    d.undo(history::Scope::All).unwrap();
    assert_eq!(d.data().ops.len(), ops0);
    assert!(
        !d.data().hidden_ops.contains(&id) && d.data().act != Some(id),
        "the view choices of the removed operation are repaired"
    );
}

#[test]
fn cancelling_a_gesture_that_adds_an_operation_hidden_meanwhile_puts_everything_back() {
    let mut d = doc();
    let before = d.data().clone();
    let id = gesture_adding_an_operation(&mut d);
    d.toggle_hidden_op(id);
    d.cancel_continuous();
    assert_eq!(d.data().ops, before.ops);
    assert!(d.data().hidden_ops.is_empty());
    assert_eq!(d.history().undo_len(), 0);
    assert!(!d.dirty() && !d.in_continuous());
}

#[test]
fn a_closed_gesture_is_counted_once_by_what_it_left() {
    use crate::commands::drag_selection;
    let mut d = doc();
    let sel = Selection::from([first_id(&d)]);
    let ended = |steps, unchanged| GesturesEnded { steps, unchanged };
    for _ in 0..3 {
        drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    }
    assert_eq!(d.take_gestures_ended(), ended(0, 0), "still open");
    d.end_continuous();
    d.end_continuous();
    assert_eq!(d.take_gestures_ended(), ended(1, 0));
    assert_eq!(d.take_gestures_ended(), ended(0, 0), "taken once");
    drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    drag_selection(&mut d, &sel, -1.0, 0.0).unwrap();
    d.end_continuous();
    drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    d.cancel_continuous();
    assert_eq!(d.take_gestures_ended(), ended(0, 2));
    // an undo closes the open gesture and takes its step back
    drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    d.undo(Scope::All);
    assert_eq!(d.take_gestures_ended(), ended(1, 0));
}

#[test]
fn a_gesture_open_when_another_project_is_opened_still_counts() {
    use crate::commands::drag_selection;
    let mut d = doc();
    let sel = Selection::from([first_id(&d)]);
    drag_selection(&mut d, &sel, 1.0, 0.0).unwrap();
    let other = doc().file().clone();
    d.replace(other, String::new());
    assert!(!d.in_continuous() && !d.dirty());
    assert_eq!(d.history().undo_len(), 0, "no step of the old project");
    let one = GesturesEnded {
        steps: 1,
        unchanged: 0,
    };
    assert_eq!(d.take_gestures_ended(), one);
}
