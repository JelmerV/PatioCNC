//! One edit per field of `ProjectData`, so the history's two parts stay exhaustive: a new field does not compile until it is
//! given a place here, and the drawing/rest fields make one undo step that restores them while the view fields (`act`,
//! `hidden_ops`) and the id counters (`sid`, `oid`) make none and are left alone by undo and redo.
use patiocnc_core::backdrop::Backdrop;
use patiocnc_core::document::{Changed, Document};
use patiocnc_core::history::{Kind, Scope};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::*;
use patiocnc_core::shapes;

fn project() -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.loops.push(shapes::new_circle([20.0, 20.0], 5.0, None));
    // a second layer, so the active layer can be set to one that exists (`repair_refs` resets one that does not)
    d.add_layer("Engrave");
    d
}

/// A Part of one circle, id `id`, and an instance of it, `id + 2`.
fn part_with_instance(d: &mut ProjectData, id: u64) {
    let mut l = shapes::new_circle([0.0, 0.0], 5.0, None);
    l.id = ObjectId::from_wire(id + 1);
    d.parts.push(PartDef {
        id: ObjectId::from_wire(id),
        name: format!("Part {id}"),
        loops: vec![l],
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(id + 2),
        part: ObjectId::from_wire(id),
        x: 50.0,
        y: 50.0,
        ..PartInstance::default()
    });
    d.sid = d.sid.max(id + 2);
}

type FieldEdit = (&'static str, Kind, fn(&mut ProjectData));

/// Every compared field of `ProjectData`, once, with an edit that changes only that field and the part it belongs to.
///
/// The `let ProjectData { .. } = d` below names every field, so this file stops compiling when a new one is added: place it
/// in `Drawing`, in `Rest`, or in `View` (a field that is not an undo step), and add its edit. That check is the point of
/// this test; the edits themselves only prove the split is what it says.
fn one_field_edits() -> Vec<FieldEdit> {
    let d = project();
    // Every field of ProjectData, named. The `_` ones are not compared by the history.
    let ProjectData {
        stock: _,
        job: _,
        machine: _,
        ops: _,
        tools: _,
        loops: _,
        groups: _,
        clamps: _,
        sheets: _,
        backdrop: _,
        relief: _,
        notes: _,
        act: _,
        oid: _,
        hidden_ops: _,
        layers: _,
        active_layer: _,
        arrays: _,
        parts: _,
        instances: _,
        cut_order: _,
        sid: _,
        // of the group editor's drawing alone, never stored and set by no edit
        opened: _,
    } = &d;

    vec![
        // Drawing
        ("loops", Kind::Drawing, |d| {
            d.loops.push(shapes::new_circle([50.0, 20.0], 5.0, None))
        }),
        ("groups", Kind::Drawing, |d| {
            d.groups.push(ShapeGroup {
                id: 1,
                name: "logo.svg".into(),
                locked: false,
                linked: None,
                generated: None,
                text: None,
            })
        }),
        ("layers", Kind::Drawing, |d| {
            d.add_layer("Cut");
        }),
        ("active_layer", Kind::Drawing, |d| {
            d.active_layer = patiocnc_core::ids::LayerId::from_wire(1)
        }),
        // an array is kept only while a shape is its original (`arrays::prune`), so the circle becomes one: both are drawing
        ("arrays", Kind::Drawing, |d| {
            d.arrays.push(GridArray {
                id: 1,
                ..GridArray::default()
            });
            if let Some(l) = d.loops.first_mut() {
                l.arr = Some(1);
            }
        }),
        // a Part is kept only while one of its instances is (`parts::repair_refs`), and an instance needs its Part: each edit makes
        // both, with its own ids, so the two compose in the restore test below
        ("parts", Kind::Drawing, |d| part_with_instance(d, 100)),
        ("instances", Kind::Drawing, |d| part_with_instance(d, 200)),
        ("cut_order", Kind::Drawing, |d| {
            // it is kept only while it moves a grouped shape (`cut_order::tidy`): this one is cut first
            part_with_instance(d, 300);
            d.cut_order.push(ObjectId::from_wire(302))
        }),
        ("backdrop", Kind::Drawing, |d| {
            d.backdrop = Some(Backdrop {
                name: "photo.png".into(),
                x: 0.0,
                y: 0.0,
                w: 100.0,
                aspect: 0.5,
                opacity: 0.4,
                visible: true,
                locked: false,
                img: std::sync::Arc::from(""),
            })
        }),
        ("relief", Kind::Drawing, |d| {
            d.relief = Some(Relief {
                name: "model.stl".into(),
                nx: 1,
                ny: 1,
                res: 1.0,
                zmax: 1.0,
                hm: std::sync::Arc::from(""),
                x: 0.0,
                y: 0.0,
                scale: 1.0,
                edge: false,
            })
        }),
        // Rest
        ("stock", Kind::Project, |d| d.stock.w += 10.0),
        ("job", Kind::Project, |d| d.job.safe += 1.0),
        ("machine", Kind::Project, |d| {
            d.machine = Some(Machine::default())
        }),
        ("ops", Kind::Project, |d| {
            let p = shapes::default_op_params(&d.tools[0].id);
            d.ops.push(Operation {
                id: OperationId::from_wire(1).unwrap(),
                name: String::new(),
                p,
            });
        }),
        ("tools", Kind::Project, |d| d.tools[0].dia += 1.0),
        ("clamps", Kind::Project, |d| {
            d.clamps.push(Clamp {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
                height: 20.0,
            })
        }),
        ("sheets", Kind::Project, |d| {
            d.sheets.push(Sheet {
                id: ObjectId::NONE,
                x: 1000.0,
                y: 0.0,
                stock: d.stock.clone(),
                clamps: None,
            })
        }),
        ("notes", Kind::Project, |d| {
            d.notes = "Use the 6 mm cutter".into()
        }),
    ]
}

type ViewEdit = (&'static str, fn(&mut ProjectData));

/// The view fields: changing one is not an undo step and undo leaves it as it is.
fn view_edits() -> Vec<ViewEdit> {
    // `sid` and `oid` are the id counters: they only ever grow, so undo never lowers them and they are not part of either scope.
    vec![
        ("act", |d| d.act = OperationId::from_wire(7)),
        ("hidden_ops", |d| {
            d.hidden_ops = vec![OperationId::from_wire(1).unwrap()]
        }),
        ("sid", |d| d.sid += 1),
        ("oid", |d| d.oid += 1),
    ]
}

/// A document over `project()` with an operation of id 7, so the view fields can name a live operation (an edit's
/// `repair_refs` resets `act` and `hidden_ops` that name none).
fn doc() -> Document {
    let mut f = shapes::blank_project();
    f.data = project();
    let p = shapes::default_op_params(&f.data.tools[0].id);
    f.data.ops.push(Operation {
        id: OperationId::from_wire(7).unwrap(),
        name: String::new(),
        p,
    });
    f.data.oid = 7;
    Document::new(f, String::new())
}

#[test]
fn every_compared_field_is_one_undo_step_through_the_document_that_restores_its_part() {
    let covered: Vec<&str> = one_field_edits().iter().map(|(n, _, _)| *n).collect();
    assert_eq!(covered.len(), 18, "one edit per compared field: loops, groups, layers, active_layer, arrays, parts, instances, cut_order, backdrop, relief, stock, job, machine, ops, tools, clamps, sheets, notes");
    assert_eq!(
        view_edits().len(),
        4,
        "and one per view field or id counter: act, hidden_ops, sid, oid"
    );

    for (name, kind, edit) in one_field_edits() {
        let mut d = doc();
        let before = d.data().clone();
        let patiocnc_core::commands::Outcome {
            value: _, changed, ..
        } = patiocnc_core::commands::scripted::run(&mut d, None, edit).unwrap();
        assert_ne!(d.data(), &before, "{name}: the edit changes the project");
        assert_eq!(
            changed,
            Changed {
                drawing: kind == Kind::Drawing,
                rest: kind == Kind::Project
            },
            "{name}: what changed"
        );
        let after = d.data().clone();
        let h = d.history();
        assert_eq!(h.undo_len(), 1, "{name}: one undo step");
        assert_eq!(h.undo_kinds()[0], kind, "{name}: the part it belongs to");
        assert_eq!(
            h.can_undo(Scope::Drawing),
            kind == Kind::Drawing,
            "{name}: the toolbar undoes drawing edits only"
        );

        let s = if kind == Kind::Drawing {
            Scope::Drawing
        } else {
            Scope::All
        };
        assert!(d.undo(s).is_some(), "{name}: undone");
        // the shape-id counter is never lowered, so the new shape's id stays counted
        let before = ProjectData {
            sid: d.data().sid,
            oid: d.data().oid,
            ..before.clone()
        };
        assert_eq!(
            d.data(),
            &before,
            "{name}: the drawing/rest field is put back"
        );
        assert_eq!(
            d.history().redo_kinds()[0],
            kind,
            "{name}: the redo entry carries the same part"
        );
        assert!(d.redo(s).is_some(), "{name}: redone");
        assert_eq!(d.data(), &after, "{name}: and forward again");
    }
}

/// A view field set the way the app sets it: `act` and `hidden_ops` through their view methods, `sid` and `oid` by an edit
/// that only hands out an id.
fn set_view(d: &mut Document, name: &str) {
    match name {
        "act" => d.set_active_op(OperationId::from_wire(7)),
        "hidden_ops" => d.set_hidden_ops(vec![OperationId::from_wire(7).unwrap()]),
        "oid" => {
            patiocnc_core::commands::scripted::run(d, None, |p| p.oid += 1).unwrap();
        }
        _ => {
            patiocnc_core::commands::scripted::run(d, None, |p| p.sid += 1).unwrap();
        }
    }
}

#[test]
fn drawing_and_rest_fields_go_back_together_but_a_view_field_is_not_a_step() {
    for (name, _) in view_edits() {
        let mut d = doc();
        let v = d.edit_ver();
        set_view(&mut d, name);
        assert!(
            d.history().undo_len() == 0,
            "{name}: changing only a view field leaves no step"
        );
        assert!(
            !d.history().can_undo(Scope::All) && !d.history().can_undo(Scope::Drawing),
            "{name}: nothing to undo"
        );
        assert_eq!((d.edit_ver(), d.dirty()), (v, false), "{name}: not an edit");

        // A view change made next to a real one is not touched by that step's undo and redo.
        let mut d = doc();
        set_view(&mut d, name);
        patiocnc_core::commands::scripted::run(&mut d, None, |p| {
            p.loops.push(shapes::new_circle([60.0, 20.0], 3.0, None))
        })
        .unwrap();
        let view = (
            d.data().act,
            d.data().hidden_ops.clone(),
            d.data().sid,
            d.data().oid,
        );
        assert_eq!(
            d.history().undo_len(),
            1,
            "{name}: only the drawing field is a step"
        );
        assert!(d.undo(Scope::All).is_some());
        assert_eq!(
            (
                d.data().act,
                d.data().hidden_ops.clone(),
                d.data().sid,
                d.data().oid
            ),
            view,
            "{name}: undo does not touch a view field"
        );
        assert_eq!(
            d.data().loops.len(),
            1,
            "{name}: the drawing change goes back"
        );
        assert!(d.redo(Scope::All).is_some());
        assert_eq!(
            (
                d.data().act,
                d.data().hidden_ops.clone(),
                d.data().sid,
                d.data().oid
            ),
            view,
            "{name}: redo does not touch it either"
        );
        assert_eq!(d.data().loops.len(), 2);
    }
}

/// The parts are exhaustive and disjoint: one edit of every field of a part is one journal step of that kind, and its undo puts
/// back exactly the fields of that part. View fields stay as they are and the id counters are never lowered.
#[test]
fn undo_puts_back_exactly_the_fields_of_its_part() {
    for kind in [Kind::Drawing, Kind::Project] {
        let mut d = doc();
        let before = d.data().clone();
        patiocnc_core::commands::scripted::run(&mut d, None, |p| {
            for (_, part, edit) in one_field_edits() {
                if part == kind {
                    edit(p);
                }
            }
        })
        .unwrap();
        assert_eq!(d.history().undo_kinds(), vec![kind], "{kind:?}");
        let counters = (d.data().sid, d.data().oid);
        for (name, _) in view_edits() {
            set_view(&mut d, name);
        }
        let view = (d.data().act, d.data().hidden_ops.clone());
        let counters = (counters.0.max(d.data().sid), counters.1.max(d.data().oid));
        d.undo(Scope::All).unwrap();
        let mut want = before.clone();
        want.sid = counters.0;
        want.oid = counters.1;
        (want.act, want.hidden_ops) = (d.data().act, d.data().hidden_ops.clone());
        assert_eq!(
            d.data(),
            &want,
            "{kind:?}: the part goes back, nothing else"
        );
        assert_eq!(
            (d.data().act, d.data().hidden_ops.clone()),
            view,
            "{kind:?}: undo leaves the view fields alone"
        );
        assert_eq!(
            (d.data().sid, d.data().oid),
            counters,
            "{kind:?}: counters never lowered"
        );
    }
}
