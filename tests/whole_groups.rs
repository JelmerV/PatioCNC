//! A placed group that is selected does what its shapes do when they are selected: it is locked like them, it turns and mirrors with
//! the rest of the selection as one piece, and an operation added to it cuts everything in it. This is what a group of an older
//! project did before it became a Part, so each test sets the group beside the same shapes drawn loose.
use patiocnc_core::commands::panel::{self, Intent};
use patiocnc_core::commands::{self, modify};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::op_presets::Preset;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::Membership;
use patiocnc_core::{parts, pick, setup, shapes, why};

const OPS: [OpKind; 3] = [OpKind::Outside, OpKind::Pocket, OpKind::VCarve];

fn document(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

/// A lone rectangle and two more shapes at some distance; one operation with a manual tab on the first of those two.
fn loose() -> (ProjectData, Vec<ObjectId>) {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.tools = setup::starter_tools(Default::default());
    let flat = d.tools.iter().find(|t| t.shape == "flat").unwrap();
    let mut p = shapes::default_op_params(&flat.id);
    p.tabs = true;
    let op = OperationId::from_wire(1).unwrap();
    d.oid = 1;
    d.loops = vec![
        shapes::new_rect([10.0, 10.0], [30.0, 25.0], 0.0, None),
        shapes::new_rect([60.0, 40.0], [100.0, 60.0], 0.0, Some(op)),
        shapes::new_poly(&[[65.0, 70.0], [85.0, 70.0], [67.0, 95.0]], true, None).unwrap(),
    ];
    patiocnc_core::ids::normalize(&mut d);
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    p.tab_pts = Some(vec![TabPt {
        s: ids[1],
        place: patiocnc_core::model::Place::new(1, 0.25),
    }]);
    d.ops = vec![Operation {
        id: op,
        name: String::new(),
        p,
    }];
    (d, ids)
}

/// [`loose`] with the last two shapes as a group: the project, the lone shape and the placed group.
fn grouped() -> (ProjectData, ObjectId, ObjectId) {
    let (mut d, ids) = loose();
    let inst = parts::make_part(&mut d, &Selection::from([ids[1], ids[2]]), "Group").unwrap();
    (d, ids[0], inst)
}

/// [`grouped`] put in one more group: the shapes are two levels down.
fn nested() -> (ProjectData, ObjectId, ObjectId) {
    let (mut d, lone, inst) = grouped();
    let i = d.instances.iter().position(|i| i.id == inst).unwrap();
    let mut child = d.instances.remove(i);
    child.id = patiocnc_core::ids::fresh(&mut d);
    let part = ObjectId::from_wire(child.id.get() + 1);
    let top = ObjectId::from_wire(child.id.get() + 2);
    d.parts.push(PartDef {
        id: part,
        name: "Outer".into(),
        children: vec![child],
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: top,
        part,
        ..PartInstance::default()
    });
    (d, lone, top)
}

/// Every shape as it lies on the stock: its box, in the order of the boxes.
fn placed(d: &ProjectData) -> Vec<[f64; 4]> {
    let mut out: Vec<[f64; 4]> = (d.loops.iter().cloned())
        .chain(parts::placed_shapes(d, |_| true).into_iter().map(|p| p.1))
        .map(|l| shapes::bbox(&l).unwrap())
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

fn assert_same_place(a: &ProjectData, b: &ProjectData, what: &str) {
    let (a, b) = (placed(a), placed(b));
    let near = |(p, q): (&[f64; 4], &[f64; 4])| p.iter().zip(q).all(|(x, y)| (x - y).abs() < 0.003);
    assert!(
        a.len() == b.len() && a.iter().zip(&b).all(near),
        "{what}:\n{a:?}\n{b:?}"
    );
}

fn lock_layer(d: &mut ProjectData) -> LayerId {
    let id = d.add_layer("Fixed");
    d.layer_mut(id).unwrap().locked = true;
    id
}

/// The commands that move the selection, by name.
type Edit = fn(&mut Document, &Selection);
const EDITS: [(&str, Edit); 9] = [
    ("move", |d, s| {
        commands::translate_selection(d, s, 5.0, 3.0).unwrap();
    }),
    ("drag", |d, s| {
        commands::drag_selection(d, s, 5.0, 3.0).unwrap();
        d.end_continuous();
    }),
    ("mirror left to right", |d, s| {
        modify::mirror(d, s, true).unwrap();
    }),
    ("mirror top to bottom", |d, s| {
        modify::mirror(d, s, false).unwrap();
    }),
    ("mirror-copy left to right", |d, s| {
        modify::mirror_copy(d, s, true, 7.0).unwrap();
    }),
    ("mirror-copy top to bottom", |d, s| {
        modify::mirror_copy(d, s, false, 7.0).unwrap();
    }),
    ("turn", |d, s| {
        modify::rotate(d, s, [55.0, 52.5], 30.0).unwrap();
    }),
    ("angle field", |d, s| {
        modify::rotate_frame(d, s, [55.0, 52.5], 30.0).unwrap();
        d.end_continuous();
    }),
    ("duplicate", |d, s| {
        modify::duplicate(d, s).unwrap();
    }),
];

#[test]
fn a_group_and_a_loose_shape_are_edited_as_one_piece() {
    let (l, ids) = loose();
    for (kind, (g, lone, inst)) in [("group", grouped()), ("nested", nested())] {
        assert_same_place(&l, &g, "before");
        for (name, edit) in EDITS {
            // together, and the group on its own
            for with_lone in [true, false] {
                let mut a = document(l.clone());
                let mut b = document(g.clone());
                let mut of_shapes: Selection = ids[1..].iter().copied().collect();
                let mut of_group = Selection::from([inst]);
                if with_lone {
                    of_shapes.insert(ids[0]);
                    of_group.insert(lone);
                }
                edit(&mut a, &of_shapes);
                edit(&mut b, &of_group);
                let what = format!("{kind}, {name}, with the lone shape: {with_lone}");
                assert_ne!(placed(a.data()), placed(&l), "{what}: something happened");
                assert_same_place(a.data(), b.data(), &what);
                assert_eq!(b.history().undo_len(), 1, "{what}: one step");
                b.undo(Scope::All);
                let now = b.data();
                assert_eq!(
                    (&now.loops, &now.instances, &now.parts, &now.ops),
                    (&g.loops, &g.instances, &g.parts, &g.ops),
                    "{what}: undone"
                );
            }
        }
    }
}

#[test]
fn a_group_with_a_shape_on_a_locked_layer_is_locked_at_any_depth() {
    for (mut d, lone, inst) in [grouped(), nested()] {
        let sel = Selection::from([lone, inst]);
        assert!(!document_with(&d, &sel).sel_locked());
        let fixed = lock_layer(&mut d);
        assert_eq!(why::editable(&d, &sel), None, "nothing is on that layer");
        let part = d.parts.iter_mut().find(|p| !p.loops.is_empty()).unwrap();
        part.loops[1].lay = Some(fixed);
        let mut doc = document_with(&d, &sel);
        assert!(doc.sel_locked());
        assert_eq!(why::editable(&d, &sel), Some(why::LOCKED));
        let before = doc.data().clone();
        for (name, edit) in EDITS.into_iter().filter(|e| e.0 != "duplicate") {
            edit(&mut doc, &sel);
            assert_eq!(doc.data(), &before, "{name} left everything where it was");
        }
        let only = Selection::from([inst]);
        commands::translate_selection(&mut doc, &only, 5.0, 0.0).unwrap();
        assert_eq!(doc.data(), &before, "the group stays");
        // the object list shows it, with the lock on the layer
        let rows = patiocnc_core::objects::rows(&d);
        let row = rows.iter().find(|r| r.shapes == [inst]).unwrap();
        assert!(row.layer_locked && !row.locked);
        // a shape in it is locked by its layer; the other shape is not, until every placement of the group is
        let shape = |k: usize| d.parts.iter().find(|p| !p.loops.is_empty()).unwrap().loops[k].id;
        assert!(doc.loop_locked(shape(1)) && !doc.loop_locked(shape(0)));
        let mut by_row = d.clone();
        by_row.instances[0].lock = true;
        assert!(document(by_row).loop_locked(shape(0)));
        // unlocking the layer frees it
        d.layer_mut(fixed).unwrap().locked = false;
        assert!(!document_with(&d, &sel).sel_locked());
        // and so does its own lock hold it
        d.instances[0].lock = true;
        assert!(document_with(&d, &sel).sel_locked());
    }
}

fn document_with(d: &ProjectData, sel: &Selection) -> Document {
    let mut doc = document(d.clone());
    doc.set_selection(sel.clone());
    doc
}

#[test]
fn a_box_takes_a_group_unless_all_of_it_is_locked() {
    let (mut d, lone, inst) = grouped();
    let all = [-10.0, -10.0, 200.0, 200.0];
    let fixed = lock_layer(&mut d);
    d.parts[0].loops[0].lay = Some(fixed);
    assert_eq!(
        pick::in_box(&d, all, false, false),
        Selection::from([lone, inst])
    );
    d.parts[0].loops[1].lay = Some(fixed);
    let only = Selection::from([lone]);
    assert_eq!(pick::in_box(&d, all, false, false), only);
    assert_eq!(pick::in_box(&d, all, false, true), only);
}

/// Shapes of a group change layer like loose ones, in one step; with a whole group beside them, or the group locked, nothing does.
#[test]
fn a_move_to_a_layer_takes_the_shapes_of_a_group_along_or_nothing() {
    for (d, lone, top) in [grouped(), nested()] {
        let inside = d.parts.iter().flat_map(|p| &p.loops).next().unwrap().id;
        let mut start = d.clone();
        let other = start.add_layer("Other");
        let on = |d: &ProjectData| -> Selection {
            let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
            all.filter(|l| d.layer_of(l) == other)
                .map(|l| l.id)
                .collect()
        };
        let mut doc = document(start.clone());
        commands::project::move_to_layer(&mut doc, &[lone, inside], other).unwrap();
        assert_eq!(on(doc.data()), Selection::from([lone, inside]));
        assert_eq!(doc.history().undo_len(), 1);
        for (ids, locked) in [(vec![lone, top], false), (vec![lone, inside], true)] {
            let mut start = start.clone();
            start.instances[0].lock = locked;
            let mut doc = document(start);
            let before = doc.data().clone();
            commands::project::move_to_layer(&mut doc, &ids, other).unwrap();
            assert_eq!(doc.data(), &before, "{ids:?}");
        }
    }
}

fn cut_by(d: &ProjectData, op: OperationId) -> usize {
    let placed = parts::placed_shapes(d, |_| true);
    (d.loops.iter().chain(placed.iter().map(|p| &p.1)))
        .filter(|l| l.uses_operation(op))
        .count()
}

#[test]
fn an_operation_added_to_a_group_cuts_all_its_shapes() {
    for (d, lone, inst) in [grouped(), nested()] {
        for kind in OPS {
            for (sel, n) in [
                (Selection::from([inst]), 2),
                (Selection::from([inst, lone]), 3),
            ] {
                assert_eq!(why::add_operation(&d, &sel, kind), None, "{kind:?}");
                let mut doc = document(d.clone());
                panel::apply(&mut doc, &Intent::AddOperation(sel.clone(), kind)).unwrap();
                let new = doc.data().ops.last().unwrap().id;
                assert_eq!(doc.data().ops.len(), 2);
                assert_eq!(cut_by(doc.data(), new), n, "{kind:?}");
                // and taking it off the group takes it off every shape
                let off = Intent::UseShapes(sel, new, Membership::Remove);
                panel::apply(&mut doc, &off).unwrap();
                assert_eq!(cut_by(doc.data(), new), 0);
            }
        }
        // what needs a closed outline or drill points still says so
        let sel = Selection::from([inst]);
        assert!(why::add_operation(&d, &sel, OpKind::Drill).is_some());
        assert_eq!(
            why::add_operation(&d, &Selection::new(), OpKind::Outside),
            Some("Select one or more shapes first")
        );
    }
}

#[test]
fn an_inlay_on_a_group_has_its_pocket_and_plug_on_every_shape() {
    for (d, _, inst) in [grouped(), nested()] {
        let sel = Selection::from([inst]);
        assert_eq!(why::add_operation(&d, &sel, OpKind::Inlay), None);
        let mut doc = document(d.clone());
        panel::apply(&mut doc, &Intent::AddOperation(sel.clone(), OpKind::Inlay)).unwrap();
        let ops: Vec<OperationId> = doc.data().ops[1..].iter().map(|o| o.id).collect();
        assert_eq!(ops.len(), 2);
        assert_eq!(cut_by(doc.data(), ops[0]), 2, "pocket");
        assert_eq!(cut_by(doc.data(), ops[1]), 2, "plug");
        // placed twice, the group is refused with the reason
        let mut twice = d;
        parts::duplicate_instance(&mut twice, inst, 80.0, 0.0).unwrap();
        assert!(why::add_operation(&twice, &sel, OpKind::Inlay)
            .is_some_and(|w| w.starts_with("An inlay needs one place: ")));
        // and so is a whole group that a live array repeats (`arrayed_inlays` selects the shape in it)
        let mut row = twice;
        row.instances.truncate(1);
        row.arrays =
            vec![serde_json::from_str(r#"{"id":1,"cols":3,"rows":1,"sx":5,"sy":5}"#).unwrap()];
        row.instances[0].arr = Some(1);
        assert!(why::add_operation(&row, &sel, OpKind::Inlay)
            .is_some_and(|w| w.contains("flatten the live array")));
    }
}

#[test]
fn a_preset_applies_to_a_group() {
    for (d, lone, inst) in [grouped(), nested()] {
        let preset = Preset::capture("Mine".into(), &d.ops[0], &d).unwrap();
        for (sel, n) in [
            (Selection::from([inst]), 2),
            (Selection::from([inst, lone]), 3),
        ] {
            let mut doc = document(d.clone());
            let new = commands::project::apply_preset(&mut doc, &preset, &sel).unwrap();
            let new = new.value.expect("an operation");
            assert_eq!(cut_by(doc.data(), new), n);
        }
    }
}

/// A new operation starts with the last one's settings, its manual tabs on the same shapes among them.
#[test]
fn a_new_operation_takes_the_manual_tabs_of_a_group_along() {
    let (l, ids) = loose();
    let mut a = document(l);
    let of_shapes: Selection = ids[1..].iter().copied().collect();
    panel::apply(&mut a, &Intent::AddOperation(of_shapes, OpKind::Outside)).unwrap();
    let tabs = |o: &Operation| o.p.tab_pts.as_ref().map_or(0, Vec::len);
    assert_eq!(tabs(a.data().ops.last().unwrap()), 1, "loose");

    let (d, _, inst) = grouped();
    let had = d.parts[0].tabs[0];
    let mut b = document(d);
    let of_group = Selection::from([inst]);
    panel::apply(&mut b, &Intent::AddOperation(of_group, OpKind::Outside)).unwrap();
    let new = b.data().ops.last().unwrap().id;
    let copied: Vec<PartTabPt> = (b.data().parts[0].tabs.iter().copied())
        .filter(|t| t.op == new)
        .collect();
    assert_eq!(copied, [PartTabPt { op: new, ..had }]);
    b.undo(Scope::All);
    assert_eq!(b.data().parts[0].tabs, [had]);
}

const FROM: [f64; 4] = [10.0, 10.0, 100.0, 95.0];
const TO: [f64; 4] = [10.0, 10.0, 145.0, 137.5];

/// The commands behind the size fields and the handles, which only loose shapes on their own have or which follow a drag.
const DRAGS: [(&str, Edit); 3] = [
    ("size fields", |d, s| {
        let fit = Some((FROM, TO));
        let edit = modify::BarEdit {
            fit,
            ..Default::default()
        };
        modify::selection_bar_frame(d, s, edit).unwrap();
        d.end_continuous();
    }),
    ("resize handles", |d, s| {
        let shapes = d.data().loops.iter().filter(|l| s.contains(&l.id));
        let orig: Vec<_> = shapes.map(|l| (l.id, l.clone())).collect();
        modify::resize_drag(d, s, &orig, FROM, TO).unwrap();
        d.end_continuous();
    }),
    ("rotate handles", |d, s| {
        let start = modify::TurnStart::of(d.data(), s);
        modify::rotate_drag(d, s, &start, [55.0, 52.5], 30.0).unwrap();
        d.end_continuous();
    }),
];

/// Whatever moves, turns or resizes the selection refuses it when that would pull a group and the rest apart: a shape of the group is
/// selected and not the group (as a box does in Operations), or the group is locked.
#[test]
fn no_command_pulls_a_group_and_the_rest_apart() {
    let mut apart = vec![];
    let edits = || EDITS.iter().chain(&DRAGS).filter(|e| e.0 != "duplicate");
    for (kind, (g, lone, inst)) in [("group", grouped()), ("nested", nested())] {
        let mut locked = g.clone();
        locked.instances[0].lock = true;
        let inner = g.parts.iter().flat_map(|p| &p.loops).next().unwrap().id;
        for (what, d, other, reason) in [
            ("a shape of it", &g, inner, why::GROUP_SHAPE),
            ("locked", &locked, inst, why::LOCKED),
        ] {
            let sel = Selection::from([lone, other]);
            assert_eq!(why::movable(d, &sel), Some(reason));
            for (name, edit) in edits() {
                let mut doc = document(d.clone());
                let before = doc.data().clone();
                edit(&mut doc, &sel);
                if doc.data() != &before || doc.history().undo_len() != 0 {
                    apart.push(format!("{kind}, {what}: {name}"));
                    continue;
                }
                // the loose shape on its own still follows (a mirrored rectangle is the same one)
                if name.starts_with("mirror ") {
                    continue;
                }
                edit(&mut doc, &Selection::from([lone]));
                assert_ne!(
                    doc.data(),
                    &before,
                    "{kind}, {what}: {name} on the loose shape"
                );
            }
        }
        // a whole group has no size to set, so the loose shape beside it is not resized either
        let sel = Selection::from([lone, inst]);
        for (name, edit) in &DRAGS[..2] {
            let mut doc = document(g.clone());
            let before = doc.data().clone();
            edit(&mut doc, &sel);
            if doc.data() != &before {
                apart.push(format!("{kind}, the whole group: {name}"));
            }
        }
    }
    assert!(apart.is_empty(), "{apart:#?}");
}
