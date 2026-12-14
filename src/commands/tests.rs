//! Pilot equivalence (Ext 2a-1): each command through the typed path gives the same data, history label, `Changed`, selection
//! and undo/redo as the same edit through the delta adapter.

use super::*;
use crate::document::Document;
use crate::history::Scope;
use crate::model::{GridArray, PartDef, PartInstance, TabPt};

fn op1() -> OperationId {
    OperationId::from_wire(1).expect("non-zero")
}

/// Rectangle 1 (cut by operation 1, with a manual tab), circle 2, circle 3 the original of array 1, and Part 10 (shape 11)
/// placed once as instance 12.
fn doc() -> Document {
    static FILE: std::sync::OnceLock<crate::model::ProjectFile> = std::sync::OnceLock::new();
    Document::new(FILE.get_or_init(file).clone(), String::new())
}

fn file() -> crate::model::ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    let tool = d.tools[0].id.clone();
    let mut r = shapes::new_rect([10.0, 10.0], [40.0, 30.0], 0.0, Some(op1()));
    r.id = ObjectId::from_wire(1);
    let mut c = shapes::new_circle([80.0, 40.0], 5.0, None);
    c.id = ObjectId::from_wire(2);
    let mut a = shapes::new_circle([120.0, 40.0], 5.0, None);
    a.id = ObjectId::from_wire(3);
    a.arr = Some(1);
    d.loops = vec![r, c, a];
    d.arrays.push(GridArray {
        id: 1,
        ..GridArray::default()
    });
    let mut p = shapes::default_op_params(&tool);
    p.tab_pts = Some(vec![TabPt {
        s: ObjectId::from_wire(1),
        u: 0.5,
        v: 0.0,
    }]);
    d.ops.push(Operation {
        id: op1(),
        name: String::new(),
        p,
    });
    d.oid = 1;
    d.act = Some(op1());
    let mut pl = shapes::new_circle([0.0, 0.0], 4.0, None);
    pl.id = ObjectId::from_wire(11);
    d.parts.push(PartDef {
        id: ObjectId::from_wire(10),
        name: "Part 10".into(),
        loops: vec![pl],
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(12),
        part: ObjectId::from_wire(10),
        x: 50.0,
        y: 80.0,
        ..PartInstance::default()
    });
    d.sid = 12;
    f
}

fn sel(ids: &[u64]) -> Selection {
    ids.iter().copied().map(ObjectId::from_wire).collect()
}

/// Runs `adapter` on one document and `typed` on another, with the same selection, and compares everything the user sees.
fn equivalent(
    selection: &[u64],
    adapter: impl FnOnce(&mut Document) -> Changed,
    typed: impl FnOnce(&mut Document) -> Changed,
) {
    let (mut a, mut b) = (doc(), doc());
    a.set_selection(sel(selection));
    b.set_selection(sel(selection));
    let ca = adapter(&mut a);
    let cb = typed(&mut b);
    assert!(ca.any(), "the pilot edit changes something");
    assert_eq!(ca, cb, "Changed");
    assert!(
        crate::document::derive_changes(a.data(), b.data()).is_empty(),
        "data: {:?}",
        crate::document::derive_changes(b.data(), a.data())
    );
    assert_eq!(a.selection(), b.selection(), "selection");
    assert_eq!(a.history().undo_len(), 1);
    assert_eq!(b.history().undo_len(), 1);
    assert_eq!(
        a.history().undo_label(0),
        b.history().undo_label(0),
        "label"
    );
    assert_eq!(a.history().undo_kinds(), b.history().undo_kinds(), "kind");
    assert_eq!((a.dirty(), b.dirty()), (true, true));
    for scope in [Scope::Drawing, Scope::All] {
        assert_eq!(a.step_refused(scope, true), b.step_refused(scope, true));
    }
    assert_eq!(a.undo(Scope::All), b.undo(Scope::All), "undo");
    assert_eq!(a.data(), b.data(), "after undo");
    assert_eq!(a.selection(), b.selection(), "selection after undo");
    assert_eq!(a.redo(Scope::All), b.redo(Scope::All), "redo");
    assert_eq!(a.data(), b.data(), "after redo");
}

#[test]
fn p1_set_job_wcs_matches_the_adapter() {
    equivalent(
        &[],
        |d| {
            crate::commands::run(d, None, |p| p.job.wcs = 2)
                .unwrap()
                .changed
        },
        |d| set_job_wcs(d, 2).map(|o| o.changed).unwrap_or_default(),
    );
    let mut d = doc();
    let o = set_job_wcs(&mut d, 0).unwrap();
    assert!(!o.value && !o.changed.any() && d.history().undo_len() == 0);
}

#[test]
fn p2_translate_selection_matches_the_adapter() {
    equivalent(
        &[1, 3, 12],
        |d| {
            let s = d.selection().clone();
            crate::commands::run(d, None, |p| {
                crate::parts::translate_selection(p, &s, 3.0, -2.0)
            })
            .unwrap()
            .changed
        },
        |d| {
            let s = d.selection().clone();
            translate_selection(d, &s, 3.0, -2.0).unwrap().changed
        },
    );
}

#[test]
fn p3_delete_selection_matches_the_adapter_with_every_repair() {
    // the tab's shape, an array original and the only instance of a Part: tab, array and Part go too
    equivalent(
        &[1, 3, 12],
        |d| {
            let s = d.selection().clone();
            crate::commands::run(d, None, |p| {
                shapes::delete_shapes(p, &s);
                crate::parts::delete_instances(p, &s);
            })
            .unwrap()
            .changed
        },
        |d| {
            let s = d.selection().clone();
            delete_selection(d, &s).unwrap().changed
        },
    );
    let mut d = doc();
    d.set_selection(sel(&[1]));
    delete_selection(&mut d, &sel(&[1])).unwrap();
    assert!(
        d.selection().is_empty(),
        "deleted objects leave the selection (M7)"
    );
    assert_eq!(d.history().undo_kinds(), vec![crate::history::Kind::Both]);
    for scope in [Scope::Drawing, Scope::All] {
        let mut d = doc();
        delete_selection(&mut d, &sel(&[1])).unwrap();
        d.undo(scope).unwrap();
        assert_eq!(
            d.data(),
            doc().data(),
            "{scope:?}: the compound step comes back whole"
        );
    }
}

#[test]
fn p4_add_operation_matches_the_adapter_and_never_reuses_an_id() {
    for kind in [
        OpKind::Pocket,
        OpKind::Outside,
        OpKind::Drill,
        OpKind::Relief,
    ] {
        equivalent(
            &[2, 12],
            |d| {
                let s = d.selection().clone();
                crate::commands::run(d, None, |p| shapes::add_operation(p, &s, kind))
                    .unwrap()
                    .changed
            },
            |d| {
                let s = d.selection().clone();
                add_operation(d, &s, kind).unwrap().changed
            },
        );
    }
    let mut d = doc();
    let first = add_operation(&mut d, &sel(&[2]), OpKind::Pocket).unwrap();
    let id = first.value.map(|v| v.0);
    assert_eq!(d.data().act, id);
    d.undo(Scope::All).unwrap();
    let again = add_operation(&mut d, &sel(&[2]), OpKind::Pocket).unwrap();
    assert_ne!(
        again.value.map(|v| v.0),
        id,
        "undo never lowers the operation counter"
    );
    assert!(add_operation(&mut d, &sel(&[2]), OpKind::Inlay)
        .unwrap()
        .value
        .is_none());
}

#[test]
fn p5_a_drag_is_one_step_coalesced_net_zero_or_cancelled() {
    equivalent(
        &[1, 12],
        |d| {
            let s = d.selection().clone();
            for _ in 0..3 {
                crate::commands::run_continuous(d, None, |p| {
                    crate::parts::translate_selection(p, &s, 1.0, 0.5)
                })
                .unwrap();
            }
            let c = crate::commands::run_continuous(d, None, |_| ())
                .unwrap()
                .changed;
            d.end_continuous();
            Changed { drawing: true, ..c }
        },
        |d| {
            let s = d.selection().clone();
            for _ in 0..3 {
                drag_selection(d, &s, 1.0, 0.5).unwrap();
            }
            d.end_continuous();
            Changed {
                drawing: true,
                rest: false,
            }
        },
    );
    // a drag back to where it began: no step, the redo list and the clean flag kept
    let mut d = doc();
    commands_edit_notes(&mut d);
    d.undo(Scope::All).unwrap();
    d.clear_dirty();
    let s = sel(&[2]);
    drag_selection(&mut d, &s, 5.0, 0.0).unwrap();
    assert!(d.in_continuous() && d.dirty());
    drag_selection(&mut d, &s, -5.0, 0.0).unwrap();
    d.end_continuous();
    assert_eq!(d.history().undo_len(), 0);
    assert_eq!(d.history().redo_len(), 1, "redo kept");
    assert!(!d.dirty(), "flag restored");
    // Esc (M2): content and selection come back, no step, no reused id
    let mut d = doc();
    d.set_selection(sel(&[2]));
    let v = d.edit_ver();
    drag_selection(&mut d, &sel(&[2]), 5.0, 0.0).unwrap();
    d.set_selection(sel(&[1]));
    d.cancel_continuous();
    assert_eq!(d.data(), doc().data());
    assert_eq!(d.selection(), &sel(&[2]));
    assert!(d.edit_ver() > v, "the revision only grows");
    assert_eq!(d.history().undo_len(), 0);
    assert!(!d.dirty() && !d.in_continuous());
}

fn commands_edit_notes(d: &mut Document) {
    d.apply(Some("Notes"), vec![Change::SetNotes("n".into())])
        .unwrap();
}

#[test]
fn a_typed_sync_during_a_typed_gesture_waits_for_it() {
    let mut d = doc();
    let mut fewer = d.data().tools.clone();
    fewer.truncate(1);
    drag_selection(&mut d, &sel(&[2]), 1.0, 0.0).unwrap();
    assert_eq!(d.sync_tools(fewer.clone(), false), 0, "deferred");
    assert_ne!(d.data().tools, fewer);
    d.end_continuous();
    assert_eq!(d.data().tools, fewer, "applied when the gesture closed");
    assert_eq!(
        d.history().undo_kinds(),
        vec![crate::history::Kind::Drawing]
    );
}

#[test]
fn an_invalid_batch_changes_nothing() {
    let mut d = doc();
    let before = d.data().clone();
    let r = d.apply(
        None,
        vec![
            Change::SetNotes("x".into()),
            Change::Shape(ListEdit::Remove {
                id: ObjectId::from_wire(99),
            }),
        ],
    );
    assert!(r.is_err());
    assert_eq!(d.data(), &before);
    assert_eq!(d.history().undo_len(), 0);
}

#[test]
fn a_panel_frame_that_changes_nothing_keeps_a_typed_drag_open() {
    let mut d = doc();
    let s = sel(&[2]);
    drag_selection(&mut d, &s, 1.0, 0.0).unwrap();
    // a panel runs its widgets every frame: nothing typed, nothing changed
    crate::commands::run_continuous(&mut d, None, |p| {
        let _ = p.loops.len();
    })
    .unwrap();
    d.apply_continuous(None, Vec::new()).unwrap();
    drag_selection(&mut d, &s, 1.0, 0.0).unwrap();
    d.end_continuous();
    assert_eq!(d.history().undo_len(), 1, "one drag, one step");
    // a panel frame that does change something during the drag joins the open gesture: one step for both
    drag_selection(&mut d, &s, 1.0, 0.0).unwrap();
    crate::commands::run_continuous(&mut d, None, |p| p.notes = "typed".into()).unwrap();
    d.end_continuous();
    assert_eq!(d.history().undo_len(), 2);
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().notes, "");
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data(), doc().data());
}
