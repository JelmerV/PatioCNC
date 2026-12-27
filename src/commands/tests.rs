//! Pilot equivalence (Ext 2a-1): each command through the typed path gives the same data, history label, `Changed`, selection
//! and undo/redo as the same edit made by the old project helper on a working copy (`derived`, which runs the reference
//! repairs the closure writers ran). Each step's label is also checked against the full before/after comparison
//! (`changes::label`), which named the steps of the snapshot history.

use super::*;
use crate::document::Document;
use crate::history::Scope;
use crate::model::{GridArray, PartDef, PartInstance, TabPt};

mod curve_commands;
mod curve_convert;
mod curve_nodes;
mod curve_tabs;
mod first_curve_edit;
mod gesture_pairs;
mod hand_edits;
mod lost_values;
mod panel_intents;
mod picked_corners;
mod regen;
mod stacked_corners;
mod tab_succession;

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
    let before = a.data().clone();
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
    assert_eq!(
        b.history().undo_label(0),
        crate::changes::label(&before, b.data()),
        "the label the snapshot history gave the same edit"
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
                p.instances.retain(|i| !s.contains(&i.id));
                crate::parts::cleanup_orphans(p);
                crate::arrays::prune(p);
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
        OpKind::Inside,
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
            let mut any = Changed::default();
            for _ in 0..3 {
                let c = crate::commands::run_continuous(d, None, |p| {
                    crate::parts::translate_selection(p, &s, 1.0, 0.5)
                })
                .unwrap()
                .changed;
                any.drawing |= c.drawing;
                any.rest |= c.rest;
            }
            // a frame that changes nothing reports nothing and keeps the gesture open
            let idle = crate::commands::run_continuous(d, None, |_| ())
                .unwrap()
                .changed;
            assert!(!idle.any() && d.in_continuous());
            d.end_continuous();
            any
        },
        |d| {
            let s = d.selection().clone();
            let mut any = Changed::default();
            for _ in 0..3 {
                let c = drag_selection(d, &s, 1.0, 0.5).unwrap().changed;
                any.drawing |= c.drawing;
                any.rest |= c.rest;
            }
            d.end_continuous();
            any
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

// ------------------------------------------------------------------------------------- later hand-built commands (2a-2..2b)
// Each typed batch against the old project helper run on a working copy with the reference repairs (`run`/`run_continuous`).

fn any(a: Changed, b: Changed) -> Changed {
    Changed {
        drawing: a.drawing || b.drawing,
        rest: a.rest || b.rest,
    }
}

#[test]
fn rotate_frame_and_rotate_drag_match_rotating_the_selection_with_its_tabs() {
    let (pivot, deg) = ([30.0, 25.0], 30.0);
    equivalent(
        &[1, 2],
        |d| {
            let s = d.selection().clone();
            let c = run_continuous(d, None, |p| {
                let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &s);
                shapes::rotate_selection(&mut p.loops, &mut p.ops, &s, pivot, deg, &tabs0);
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let s = d.selection().clone();
            let c = modify::rotate_frame(d, &s, pivot, deg).unwrap().changed;
            d.end_continuous();
            c
        },
    );
    // a handle drag: every frame starts again from the shapes and tabs taken when it began
    equivalent(
        &[1],
        |d| {
            let s = d.selection().clone();
            let c = run_continuous(d, None, |p| {
                let tabs0 = shapes::tab_positions(&p.loops, &p.ops, &s);
                shapes::rotate_selection(&mut p.loops, &mut p.ops, &s, pivot, 45.0, &tabs0);
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let s = d.selection().clone();
            let start = modify::TurnStart::of(d.data(), &s);
            let mut c = Changed::default();
            for deg in [10.0, 30.0, 45.0] {
                let f = modify::rotate_drag(d, &s, &start, pivot, deg).unwrap();
                c = any(c, f.changed);
            }
            d.end_continuous();
            c
        },
    );
}

#[test]
fn resize_drag_matches_fitting_the_selection_to_the_new_box() {
    let (old, new) = ([10.0, 10.0, 85.0, 45.0], [0.0, 0.0, 150.0, 60.0]);
    equivalent(
        &[1, 2],
        |d| {
            let s = d.selection().clone();
            let c = run_continuous(d, None, |p| {
                let mut ls: Vec<&mut LoopData> =
                    p.loops.iter_mut().filter(|l| s.contains(&l.id)).collect();
                shapes::fit_to_bbox(&mut ls, old, new);
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let s = d.selection().clone();
            let orig: Vec<(ObjectId, LoopData)> = d
                .data()
                .loops
                .iter()
                .filter(|l| s.contains(&l.id))
                .map(|l| (l.id, l.clone()))
                .collect();
            let mut c = Changed::default();
            for k in [0.25, 0.5, 1.0] {
                let mid = [
                    old[0] + (new[0] - old[0]) * k,
                    old[1] + (new[1] - old[1]) * k,
                    old[2] + (new[2] - old[2]) * k,
                    old[3] + (new[3] - old[3]) * k,
                ];
                c = any(
                    c,
                    modify::resize_drag(d, &s, &orig, old, mid).unwrap().changed,
                );
            }
            d.end_continuous();
            c
        },
    );
}

#[test]
fn translate_each_matches_moving_each_group_in_turn_even_when_groups_share_objects() {
    let moves = vec![(sel(&[1, 2]), 5.0, 0.0), (sel(&[2, 12]), 0.0, -3.0)];
    equivalent(
        &[],
        |d| {
            run(d, None, |p| {
                for (ids, dx, dy) in &moves {
                    crate::parts::translate_selection(p, ids, *dx, *dy);
                }
            })
            .unwrap()
            .changed
        },
        |d| translate_each(d, None, &moves).unwrap().changed,
    );
}

#[test]
fn manual_tab_commands_match_editing_the_tab_list() {
    let anchor = TabPt {
        s: ObjectId::from_wire(1),
        u: 0.25,
        v: 0.0,
    };
    equivalent(
        &[],
        |d| {
            run(d, None, |p| {
                if let Some(v) = p.ops[0].p.tab_pts.as_mut() {
                    v.push(anchor);
                }
            })
            .unwrap()
            .changed
        },
        |d| tabs::add(d, op1(), anchor).unwrap().changed,
    );
    equivalent(
        &[],
        |d| {
            let c = run_continuous(d, None, |p| {
                if let Some(t) = p.ops[0].p.tab_pts.as_mut().and_then(|v| v.get_mut(0)) {
                    *t = anchor;
                }
            })
            .unwrap()
            .changed;
            d.end_continuous();
            c
        },
        |d| {
            let mut c = Changed::default();
            for u in [0.4, 0.3, 0.25] {
                let a = TabPt { u, ..anchor };
                c = any(c, tabs::drag(d, op1(), 0, a).unwrap().changed);
            }
            d.end_continuous();
            c
        },
    );
    equivalent(
        &[],
        |d| {
            run(d, None, |p| {
                if let Some(v) = p.ops[0].p.tab_pts.as_mut() {
                    v.remove(0);
                }
            })
            .unwrap()
            .changed
        },
        |d| tabs::remove(d, op1(), 0).unwrap().changed,
    );
}

#[test]
fn reassign_missing_tools_and_set_machine_match_the_project_helpers() {
    let tools: Vec<crate::model::Tool> = {
        let d = doc();
        let used = d.data().ops[0].p.tool.clone();
        d.data()
            .tools
            .iter()
            .filter(|t| t.id != used)
            .cloned()
            .collect()
    };
    assert!(!tools.is_empty(), "the fixture has a second cutter");
    equivalent(
        &[],
        |d| {
            run(d, None, |p| {
                crate::toollib::reassign_missing(&mut p.ops, &tools);
            })
            .unwrap()
            .changed
        },
        |d| {
            let o = project::reassign_missing_tools(d, &tools).unwrap();
            assert_eq!(o.value, 1);
            o.changed
        },
    );
    let m = crate::model::Machine {
        id: "m".into(),
        safe: Some(17.0),
        ..crate::model::Machine::default()
    };
    equivalent(
        &[],
        |d| {
            run(d, None, |p| crate::machines::apply_to_project(p, &m))
                .unwrap()
                .changed
        },
        |d| project::set_machine(d, &m).unwrap().changed,
    );
}

/// The working copy kept between frames (`Document::take_working_copy`) is dropped by every write, including those that do
/// not move the edit version (a view-only step, a gesture commit or cancel): the next command always starts from the project.
#[test]
fn the_kept_working_copy_follows_every_kind_of_write() {
    fn sees_project(doc: &mut Document) {
        let current = doc.data().clone();
        let fresh = run_continuous(doc, None, |w| *w == current).expect("an idle frame is valid");
        assert!(fresh.value, "the working copy is the project");
    }
    type Write = Box<dyn Fn(&mut Document)>;
    let mut doc = doc();
    let writes: Vec<(&str, Write)> = vec![
        (
            "view-only step",
            Box::new(|d| {
                d.apply(None, vec![Change::SetActiveOperation(None)])
                    .expect("valid");
            }),
        ),
        (
            "view-only gesture frame",
            Box::new(|d| {
                d.apply_continuous(None, vec![Change::SetActiveOperation(Some(op1()))])
                    .expect("valid");
            }),
        ),
        (
            "gesture commit",
            Box::new(|d| {
                run_continuous(d, None, |w| w.notes.push('x')).expect("valid");
                d.end_continuous();
            }),
        ),
        (
            "gesture cancel",
            Box::new(|d| {
                run_continuous(d, None, |w| w.notes.push('y')).expect("valid");
                d.cancel_continuous();
            }),
        ),
        (
            "undo",
            Box::new(|d| {
                d.undo(Scope::All);
            }),
        ),
        ("active operation", Box::new(|d| d.set_active_op(None))),
        (
            "working-copy step",
            Box::new(|d| {
                run(d, None, |w| w.notes.push('z')).expect("valid");
            }),
        ),
    ];
    for (what, write) in &writes {
        // keep a copy first: an idle frame keeps it
        sees_project(&mut doc);
        write(&mut doc);
        doc.end_continuous();
        let current = doc.data().clone();
        let fresh = run(&mut doc, None, |w| *w == current).expect("valid");
        assert!(
            fresh.value,
            "after a {what} the working copy is the project"
        );
    }
}

#[test]
fn a_command_that_selects_its_results_puts_the_earlier_selection_back_on_undo() {
    // the selection is part of the step: after Duplicate and Undo the originals are selected again, not nothing
    let mut d = doc();
    let picked = sel(&[1, 2]);
    d.set_selection(picked.clone());
    let copies = modify::duplicate(&mut d, &picked).unwrap().value;
    assert_eq!(copies.len(), 2);
    assert_eq!(d.selection(), &copies);
    assert_eq!(d.history().undo_len(), 1);
    assert!(d.undo(Scope::All).is_some());
    assert_eq!(d.selection(), &picked);
    assert!(d.redo(Scope::All).is_some());
    assert_eq!(d.selection(), &copies);
}

#[test]
fn drill_assignments_require_points_even_for_presets_parts_and_replacements() {
    let mut f = file();
    let mut point = shapes::new_point([10., 10.], None);
    point.id = ObjectId::from_wire(13);
    f.data.loops.push(point);
    let mut line = shapes::new_poly(&[[0., 0.], [10., 10.]], false, None).unwrap();
    line.id = ObjectId::from_wire(14);
    f.data.loops.push(line);
    let mut d = Document::new(f, String::new());
    let (id, _) = add_operation(&mut d, &sel(&[13]), OpKind::Drill)
        .unwrap()
        .value
        .unwrap();
    let mut data = d.data().clone();
    let preset =
        crate::op_presets::Preset::capture("Drill".into(), data.ops.last().unwrap(), &data)
            .unwrap();
    assert!(!preset.reapply(&mut data, op1()));
    for invalid in [sel(&[1]), sel(&[2]), sel(&[12]), sel(&[14]), sel(&[13, 1])] {
        assert!(crate::why::add_operation(&data, &invalid, OpKind::Drill).is_some());
        assert!(add_operation(&mut d, &invalid, OpKind::Drill)
            .unwrap()
            .value
            .is_none());
        assert!(!shapes::edit_operation_shapes(
            &mut data,
            &invalid,
            id,
            shapes::Membership::Replace
        ));
        assert!(preset.apply(&mut data, &invalid).is_none());
        assert_eq!(&data, d.data());
    }
}
