//! Characterization of `Document` undo/redo, scopes, dirty state and the automatic syncs, pinned before the typed edit journal
//! and the writer migration: what a scoped undo does when the steps it crosses touched the other part, what a new edit does to
//! the redo lists, when the project counts as changed, and that the syncs record no step (and what undo does to them).
//!
//! These tests assert what the code does now; a test that pins a surprising behaviour says so in a
//! `// characterization: current behaviour, see ...` comment.
use patiocnc_core::document::{Changed, Document};
use patiocnc_core::history::{Kind, Scope};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{LoopData, Machine, Operation, ProjectData, TabPt};
use patiocnc_core::shapes;

/// A project with one closed rectangle (id 1) cut by one outside profile (id 1), saved and clean.
fn doc() -> Document {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    let mut r = shapes::new_rect([10.0, 10.0], [40.0, 30.0], 0.0, OperationId::from_wire(1));
    r.id = ObjectId::from_wire(1);
    f.data.loops.push(r);
    f.data.ops.push(Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    f.data.oid = 1;
    f.data.act = OperationId::from_wire(1);
    let mut d = Document::new(f, "a.project.json".into());
    d.mark_saved("a.project.json");
    d
}

fn circle(id: u64, op: i64) -> LoopData {
    let mut l = shapes::new_circle([80.0, 40.0], 5.0, OperationId::from_wire(op));
    l.id = ObjectId::from_wire(id);
    l
}

fn kinds(d: &Document) -> Vec<Kind> {
    d.history().undo_kinds().into_iter().collect()
}

#[test]
fn a_drawing_undo_refuses_a_mixed_step_while_a_later_project_step_is_there() {
    let mut d = doc();
    let w0 = d.data().stock.w;
    let depth0 = d.data().ops[0].p.depth;
    // step 1: both parts at once (a shape and the stock width)
    patiocnc_core::commands::scripted::run(&mut d, Some("Mixed"), |p| {
        p.loops.push(circle(2, 0));
        p.stock.w += 10.0;
    })
    .unwrap();
    // step 2: the rest only
    patiocnc_core::commands::scripted::run(&mut d, Some("Depth"), |p| p.ops[0].p.depth = 7.0)
        .unwrap();
    assert_eq!(kinds(&d), vec![Kind::Both, Kind::Project]);
    // fixed (phase-0 baseline F3, decision M1): putting back step 1's rest would revert the later depth too, so the drawing
    // scope refuses the step and says why; nothing changes
    let before = d.data().clone();
    assert!(!d.history().can_undo(Scope::Drawing));
    assert!(d.history().blocked(Scope::Drawing, true));
    assert_eq!(d.history().next_label(Scope::Drawing, true), None);
    assert!(d.undo(Scope::Drawing).is_none());
    assert!(d.step_refused(Scope::Drawing, true));
    assert_eq!(d.data(), &before);
    assert_eq!(kinds(&d), vec![Kind::Both, Kind::Project]);
    // the Edit menu takes both back in order, and each comes back whole
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    assert_eq!(
        (
            d.data().loops.len(),
            d.data().stock.w,
            d.data().ops[0].p.depth
        ),
        (1, w0, depth0)
    );
    // with step 2 on the redo list a drawing redo of step 1 is allowed: nothing later in that list is skipped
    assert!(d.history().can_redo(Scope::Drawing));
    d.redo(Scope::All).unwrap();
    d.redo(Scope::All).unwrap();
    assert_eq!(
        (
            d.data().loops.len(),
            d.data().stock.w,
            d.data().ops[0].p.depth
        ),
        (2, w0 + 10.0, 7.0)
    );
}

#[test]
fn a_drawing_undo_that_would_drop_a_later_tab_is_refused() {
    let mut d = doc();
    // step 1, drawing: a new circle already cut by the profile
    patiocnc_core::commands::scripted::run(&mut d, Some("Add circle"), |p| {
        p.loops.push(circle(2, 1))
    })
    .unwrap();
    // step 2, rest: a manual tab on that circle
    let tab = vec![TabPt {
        s: ObjectId::from_wire(2),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }];
    patiocnc_core::commands::scripted::run(&mut d, Some("Tab"), |p| {
        p.ops[0].p.tab_pts = Some(tab.clone())
    })
    .unwrap();
    assert_eq!(kinds(&d), vec![Kind::Drawing, Kind::Project]);
    // fixed (phase-0 baseline F3): the reference repair after the step would drop the tab, and a drawing redo would not bring
    // it back, so the step is refused and nothing changes
    let before = d.data().clone();
    assert!(d.undo(Scope::Drawing).is_none());
    assert!(d.step_refused(Scope::Drawing, true));
    assert_eq!(d.data(), &before);
    assert_eq!(d.data().ops[0].p.tab_pts.as_ref(), Some(&tab));
    // the Edit menu undoes the tab, then the circle; redo brings both back
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().loops.len(), 1);
    d.redo(Scope::All).unwrap();
    d.redo(Scope::All).unwrap();
    assert_eq!(d.data().ops[0].p.tab_pts.as_ref(), Some(&tab));
    // a drawing step that leaves the rest alone is still taken
    patiocnc_core::commands::scripted::run(&mut d, Some("Another circle"), |p| {
        p.loops.push(circle(3, 0))
    })
    .unwrap();
    assert!(!d.step_refused(Scope::Drawing, true));
    assert!(d.undo(Scope::Drawing).is_some());
    assert_eq!(d.data().loops.len(), 2);
}

#[test]
fn a_new_edit_forgets_the_redo_steps_of_its_own_part_only() {
    // drawing-only redo survives a rest edit, rest-only redo survives a drawing edit, a mixed edit forgets every redo step
    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 0))).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 5.0).unwrap();
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    assert_eq!(d.history().redo_len(), 2);
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.notes = "n".into()).unwrap();
    let left: Vec<Kind> = d.history().redo_kinds().into_iter().collect();
    assert_eq!(
        left,
        vec![Kind::Drawing],
        "the rest edit forgets the rest redo, keeps the drawing redo"
    );
    assert!(d.redo(Scope::Drawing).is_some());
    assert_eq!(d.data().loops.len(), 2);

    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 0))).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 5.0).unwrap();
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops[0].name = "Edge".into())
        .unwrap();
    let left: Vec<Kind> = d.history().redo_kinds().into_iter().collect();
    assert_eq!(
        left,
        vec![Kind::Project],
        "the drawing edit forgets the drawing redo, keeps the rest redo"
    );

    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 0))).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 5.0).unwrap();
    d.undo(Scope::All).unwrap();
    d.undo(Scope::All).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| {
        p.loops[0].name = "Edge".into();
        p.notes = "n".into();
    })
    .unwrap();
    assert!(
        d.history().redo_len() == 0,
        "a mixed edit forgets every redo step"
    );
    assert!(d.redo(Scope::All).is_none());
}

#[test]
fn a_kept_drawing_redo_after_a_rest_edit_restores_only_the_drawing() {
    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 0))).unwrap();
    d.undo(Scope::All).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w = 321.0).unwrap();
    d.redo(Scope::All).unwrap();
    assert_eq!(
        (d.data().loops.len(), d.data().stock.w),
        (2, 321.0),
        "the rest edit made after the undo stays"
    );
}

#[test]
fn nothing_to_step_returns_none_and_changes_nothing() {
    let mut d = doc();
    let v = d.edit_ver();
    assert!(d.undo(Scope::All).is_none());
    assert!(d.redo(Scope::All).is_none());
    assert_eq!((d.edit_ver(), d.dirty()), (v, false));
    // a rest-only history has nothing for the drawing scope
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    d.clear_dirty();
    let v = d.edit_ver();
    assert!(d.undo(Scope::Drawing).is_none());
    assert_eq!((d.edit_ver(), d.dirty()), (v, false));
    assert!(d.undo(Scope::All).is_some());
}

#[test]
fn undo_back_to_the_saved_state_is_still_dirty() {
    let mut d = doc();
    let saved = d.data().clone();
    assert!(!d.dirty());
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    assert!(d.dirty());
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data(), &saved);
    // characterization: current behaviour, see `Document::step`, which sets the flag on every undo and redo: returning to the
    // saved data does not count as clean (the saved copy is there, `saved_data`, but is not compared).
    assert!(d.dirty());
    assert_eq!(d.saved_data(), Some(&saved));
    d.redo(Scope::All).unwrap();
    assert!(d.dirty());
    d.mark_saved("b.project.json");
    assert!(!d.dirty());
    assert_eq!(d.path(), "b.project.json");
    assert_eq!(d.saved_data(), Some(d.data()));
    // saving keeps the history
    assert!(d.history().can_undo(Scope::All));
    d.undo(Scope::All).unwrap();
    assert!(d.dirty());
}

#[test]
fn an_edit_that_ends_where_the_document_was_saved_is_dirty_and_one_step() {
    let mut d = doc();
    let w = d.data().stock.w;
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    d.mark_saved("a.project.json");
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w = w).unwrap();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w = w + 1.0).unwrap();
    // characterization: current behaviour, see `Document::edit`: the flag is set by any change, not by a comparison with the
    // saved copy.
    assert!(d.dirty());
    assert_eq!(d.saved_data().map(|s| s.stock.w), Some(w + 1.0));
    assert_eq!(d.history().undo_len(), 3);
}

#[test]
fn a_tool_sync_records_no_step_and_discards_a_step_that_would_revert_it() {
    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, Some("Depth"), |p| p.ops[0].p.depth = 6.0)
        .unwrap();
    patiocnc_core::commands::scripted::run(&mut d, Some("Notes"), |p| p.notes = "n".into())
        .unwrap();
    let mut fewer = d.data().tools.clone();
    let used = d.data().ops[0].p.tool.clone();
    fewer.retain(|t| t.id != used);
    let moved = d.sync_tools(fewer.clone(), true);
    assert_eq!(moved, 1);
    assert!(d.dirty());
    let new_tool = d.data().ops[0].p.tool.clone();
    assert_ne!(new_tool, used);
    // re-pinned at Ext 2a-0 (decision M16; editing plan, phase 1c and "History storage": a sync never has its values
    // overwritten by a replayed project edit). Before the journal, undoing the Depth step put back the tool list and the operation's cutter
    // from before the sync. Now the sync records no step and discards the Depth step, which rewrote the reassigned
    // operation; the unrelated Notes step survives.
    assert_eq!(d.history().undo_len(), 1, "no step, one discarded");
    assert_eq!(
        d.take_dropped_steps(),
        vec!["Depth".to_string()],
        "the dropped step is reported once"
    );
    assert!(d.take_dropped_steps().is_empty());
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().notes, "");
    assert_eq!(d.data().tools, fewer);
    assert_eq!(d.data().ops[0].p.tool, new_tool);
    assert_eq!(d.data().ops[0].p.depth, 6.0);
    assert!(d.undo(Scope::All).is_none());
}

#[test]
fn a_drawing_undo_leaves_a_tool_sync_alone() {
    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 0))).unwrap();
    let mut fewer = d.data().tools.clone();
    fewer.truncate(1);
    d.sync_tools(fewer.clone(), false);
    d.undo(Scope::Drawing).unwrap();
    assert_eq!(d.data().tools, fewer);
}

#[test]
fn a_machine_sync_records_no_step_follows_the_dirty_flag_it_is_given_and_survives_an_undo() {
    let mut d = doc();
    let safe0 = d.data().job.safe;
    patiocnc_core::commands::scripted::run(&mut d, Some("Width"), |p| p.stock.w += 1.0).unwrap();
    d.clear_dirty();
    let n = d.history().undo_len();
    let v = d.edit_ver();
    let m = Machine {
        id: "m".into(),
        name: "M".into(),
        safe: Some(17.0),
        ..Machine::default()
    };
    assert!(d.sync_machine(&m, None, false));
    assert!(d.edit_ver() > v);
    assert!(!d.dirty(), "not marked when not asked");
    assert_eq!(d.history().undo_len(), n);
    assert_eq!(d.data().job.safe, 17.0);
    assert_eq!(d.data().machine.as_ref().map(|m| m.id.as_str()), Some("m"));
    d.undo(Scope::All).unwrap();
    // re-pinned at Ext 2a-0 (decision M16), see `a_tool_sync_records_no_step_and_discards_a_step_that_would_revert_it`: the Width step
    // does not touch the machine or safe Z, so it survives and its undo leaves the synced machine alone.
    assert_ne!(d.data().job.safe, safe0);
    assert_eq!(d.data().job.safe, 17.0);
    assert_eq!(d.data().machine.as_ref().map(|m| m.id.as_str()), Some("m"));
}

#[test]
fn a_compound_edit_of_drawing_and_operations_is_one_step_under_either_scope() {
    for scope in [Scope::Drawing, Scope::All] {
        let mut d = doc();
        patiocnc_core::commands::scripted::run(&mut d, None, |p| p.loops.push(circle(2, 1)))
            .unwrap();
        patiocnc_core::commands::scripted::run(&mut d, None, |p| {
            p.ops[0].p.tab_pts = Some(vec![
                TabPt {
                    s: ObjectId::from_wire(1),
                    place: patiocnc_core::model::Place::new(1, 0.5),
                },
                TabPt {
                    s: ObjectId::from_wire(2),
                    place: patiocnc_core::model::Place::new(1, 0.5),
                },
            ])
        })
        .unwrap();
        let before = d.data().clone();
        let gone: patiocnc_core::selection::Selection =
            [2].into_iter().map(ObjectId::from_wire).collect();
        let patiocnc_core::commands::Outcome {
            value: _,
            changed: c,
            ..
        } = patiocnc_core::commands::scripted::run(&mut d, Some("Delete and retune"), |p| {
            shapes::delete_shapes(p, &gone);
            p.ops[0].p.depth = 9.0;
            let l = p.add_layer("Cut");
            p.ops[0].p.layers = vec![l];
        })
        .unwrap();
        assert_eq!(
            c,
            Changed {
                drawing: true,
                rest: true
            }
        );
        assert_eq!(d.history().undo_kinds().last().copied(), Some(Kind::Both));
        let after = d.data().clone();
        assert_eq!(after.ops[0].p.tab_pts.as_ref().map(Vec::len), Some(1));
        d.undo(scope).unwrap();
        assert_eq!(
            d.data(),
            &before,
            "{scope:?}: one undo reverts the shapes, the layer, the tabs and the operation"
        );
        d.redo(scope).unwrap();
        assert_eq!(d.data(), &after, "{scope:?}");
    }
}

#[test]
fn a_gesture_over_both_parts_is_one_mixed_step() {
    let mut d = doc();
    let before = d.data().clone();
    patiocnc_core::commands::scripted::run_continuous(&mut d, Some("Drag"), |p| {
        shapes::translate(&mut p.loops[0], 1.0, 0.0)
    })
    .unwrap();
    patiocnc_core::commands::scripted::run_continuous(&mut d, Some("Drag"), |p| p.stock.w += 2.0)
        .unwrap();
    patiocnc_core::commands::scripted::run_continuous(&mut d, Some("Drag"), |p| {
        shapes::translate(&mut p.loops[0], 1.0, 0.0)
    })
    .unwrap();
    assert!(d.in_continuous());
    assert_eq!(
        kinds(&d),
        vec![],
        "the open gesture's step is recorded when it closes"
    );
    d.end_continuous();
    assert_eq!(kinds(&d), vec![Kind::Both]);
    assert_eq!(d.history().undo_step(0).map(|s| s.0), Some("Drag"));
    d.undo(Scope::Drawing).unwrap();
    assert_eq!(
        d.data(),
        &before,
        "the drawing scope takes the whole gesture back"
    );
}

#[test]
fn a_gesture_open_during_a_view_change_or_selection_stays_open() {
    let mut d = doc();
    patiocnc_core::commands::scripted::run_continuous(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 1.0, 0.0)
    })
    .unwrap();
    d.set_active_op(OperationId::from_wire(1));
    d.toggle_hidden_op(OperationId::from_wire(1).unwrap());
    d.set_selection([1].into_iter().map(ObjectId::from_wire).collect());
    assert!(
        d.in_continuous(),
        "view state and the selection do not close a gesture"
    );
    // an automatic sync does not close it either
    let mut fewer = d.data().tools.clone();
    fewer.truncate(1);
    d.sync_tools(fewer, false);
    assert!(d.in_continuous());
    d.end_continuous();
    assert_eq!(d.history().undo_len(), 1);
}

#[test]
fn a_tool_sync_inside_a_gesture_stays_out_of_the_gesture_step() {
    let mut d = doc();
    let tools0 = d.data().tools.clone();
    patiocnc_core::commands::scripted::run_continuous(&mut d, None, |p| {
        shapes::translate(&mut p.loops[0], 1.0, 0.0)
    })
    .unwrap();
    let mut fewer = tools0.clone();
    fewer.truncate(1);
    d.sync_tools(fewer.clone(), false);
    d.end_continuous();
    // re-pinned at Ext 2a-0 (decision M16: syncs apply without history entries and are never reverted by replay): a sync
    // that arrives during a gesture waits until the gesture closes, so the drag is a drawing step and undoing it keeps the
    // synced cutters. Before the journal, the sync became part of a mixed step and undo restored the old cutter list.
    assert_eq!(kinds(&d), vec![Kind::Drawing]);
    d.undo(Scope::Drawing).unwrap();
    assert_eq!(d.data().tools, fewer);
}

#[test]
fn edit_versions_only_grow_and_steps_bump_them() {
    let mut d = doc();
    let mut vs = vec![d.edit_ver()];
    patiocnc_core::commands::scripted::run(&mut d, None, |p| p.stock.w += 1.0).unwrap();
    vs.push(d.edit_ver());
    d.undo(Scope::All).unwrap();
    vs.push(d.edit_ver());
    d.redo(Scope::All).unwrap();
    vs.push(d.edit_ver());
    d.mark_dirty();
    vs.push(d.edit_ver());
    assert!(vs.windows(2).all(|w| w[1] > w[0]), "{vs:?}");
    // saving and clearing the flag do not bump it
    let v = d.edit_ver();
    d.mark_saved("x");
    d.clear_dirty();
    assert_eq!(d.edit_ver(), v);
}

#[test]
fn undo_labels_travel_and_a_mixed_drawing_undo_reports_its_label() {
    let mut d = doc();
    patiocnc_core::commands::scripted::run(&mut d, Some("Mixed"), |p| {
        p.loops.push(circle(2, 0));
        p.notes = "x".into();
    })
    .unwrap();
    patiocnc_core::commands::scripted::run(&mut d, Some("Width"), |p| p.stock.w += 1.0).unwrap();
    let h = d.history();
    // the drawing scope refuses the mixed step under the later width step (phase-0 baseline F3), so it names no step
    assert_eq!(h.next_label(Scope::Drawing, true), None);
    assert_eq!(h.next_label(Scope::All, true), Some("Width"));
    d.undo(Scope::All).unwrap();
    assert_eq!(d.history().next_label(Scope::Drawing, true), Some("Mixed"));
    d.undo(Scope::Drawing).unwrap();
    assert_eq!(d.history().next_label(Scope::All, false), Some("Mixed"));
}

#[test]
fn every_edit_runs_the_load_fix_ups() {
    let mut d = doc();
    let patiocnc_core::commands::Outcome {
        value: _,
        changed: c,
        ..
    } = patiocnc_core::commands::scripted::run(&mut d, None, |p: &mut ProjectData| {
        let mut a = circle(0, 1);
        a.ops = vec![
            OperationId::from_wire(1).unwrap(),
            OperationId::from_wire(1).unwrap(),
            OperationId::from_wire(42).unwrap(),
        ];
        p.loops.push(a);
        p.act = OperationId::from_wire(99);
    })
    .unwrap();
    assert!(c.drawing);
    let l = d.data().loops.last().unwrap();
    assert_eq!(
        l.id,
        ObjectId::from_wire(2),
        "a shape with no id gets the next one"
    );
    assert_eq!(
        l.ops,
        vec![OperationId::from_wire(1).unwrap()],
        "repeated and missing operation ids are repaired"
    );
    assert_eq!(
        d.data().act,
        OperationId::from_wire(1),
        "an active operation that does not exist falls back to the first"
    );
    assert_eq!(d.data().sid, 2);
}

#[test]
fn undo_never_lowers_the_operation_counter_so_an_undone_operation_id_is_not_handed_out_again() {
    let mut d = doc();
    let sel: patiocnc_core::selection::Selection =
        [1].into_iter().map(ObjectId::from_wire).collect();
    let new_op = |d: &Document| d.data().ops.last().map(|o| o.id);
    patiocnc_core::commands::scripted::run(&mut d, Some("add"), |p| {
        shapes::add_operation(p, &sel, patiocnc_core::opkind::OpKind::Pocket)
    })
    .unwrap();
    let first = new_op(&d);
    assert_eq!((first, d.data().oid), (OperationId::from_wire(2), 2));
    d.undo(Scope::All);
    // fixed (phase-0 baseline F4, decision M3): `history::restore` keeps the larger `oid`, like `sid`
    assert_eq!(d.data().oid, 2);
    patiocnc_core::commands::scripted::run(&mut d, Some("add"), |p| {
        shapes::add_operation(p, &sel, patiocnc_core::opkind::OpKind::Inside)
    })
    .unwrap();
    assert_eq!(
        new_op(&d),
        OperationId::from_wire(3),
        "an id once handed out is not handed out again"
    );
}

#[test]
fn duplicate_or_missing_operation_ids_are_refused_on_load() {
    let mut f = doc().file().clone();
    let mut twin = f.data.ops[0].clone();
    twin.name = "twin".into();
    f.data.ops.push(twin);
    // fixed (phase-0 baseline F7, decision M5): two operations with one id would both claim every shape linked to it
    let err = patiocnc_core::load_project(&patiocnc_core::save_project(&f).unwrap()).unwrap_err();
    assert_eq!(
        err,
        "Operation 2 has the id 1, which an earlier operation has too."
    );
    f.data.ops[1].id = serde_json::from_str("0").unwrap();
    let err = patiocnc_core::load_project(&patiocnc_core::save_project(&f).unwrap()).unwrap_err();
    assert_eq!(err, "Operation 2 has no id.");
    f.data.ops[1].id = OperationId::from_wire(2).unwrap();
    assert!(patiocnc_core::load_project(&patiocnc_core::save_project(&f).unwrap()).is_ok());
}
