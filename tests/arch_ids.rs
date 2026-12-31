//! Characterization of shape ids, the shared id space of shapes, Parts and instances, and the ids expansion makes, pinned
//! before the typed-id refactor (R2.1): the counter's high-water mark across save and load, the exact ids `normalize` hands out
//! on collisions between collections, the provenance and determinism of `expand`, and that expansion allocates nothing.
//!
//! These tests assert what the code does now; a test that pins a surprising behaviour says so in a
//! `// characterization: current behaviour, see ...` comment.
use patiocnc_core::document::Document;
use patiocnc_core::expand::{self, ShapeRef};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::ids::{self, EXPANDED_ID};
use patiocnc_core::model::{
    GridArray, LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ProjectFile, TabPt,
};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{load_project, save_project, shapes};
use std::collections::{HashMap, HashSet};

fn fixture(name: &str) -> ProjectFile {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    load_project(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn round_trip(f: &ProjectFile) -> ProjectFile {
    load_project(&save_project(f).unwrap()).unwrap()
}

fn rect_at(x: f64) -> LoopData {
    shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, None)
}

#[test]
fn the_shape_id_counter_survives_deletion_save_and_load_so_no_id_is_reused() {
    let mut doc = Document::new(shapes::blank_project(), String::new());
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
        shapes::with_fresh_ids(d, |d| {
            d.loops.extend([rect_at(0.0), rect_at(20.0), rect_at(40.0)])
        })
    })
    .unwrap();
    let ids: Vec<u64> = doc.data().loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(ids, vec![1, 2, 3]);
    let gone: patiocnc_core::selection::Selection =
        [2, 3].into_iter().map(ObjectId::from_wire).collect();
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| shapes::delete_shapes(d, &gone))
        .unwrap();
    assert_eq!(
        doc.data().sid,
        3,
        "deleting shapes does not lower the counter"
    );
    let back = round_trip(doc.file());
    assert_eq!(
        back.data.sid, 3,
        "the counter is saved and read back above the largest id left"
    );
    let mut d = back.data;
    assert_eq!(
        ids::fresh(&mut d),
        ObjectId::from_wire(4),
        "a deleted shape's id is never handed out again, even after a reload"
    );
}

#[test]
fn undo_keeps_the_counter_and_a_reopened_document_has_no_history() {
    let mut doc = Document::new(shapes::blank_project(), String::new());
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
        shapes::with_fresh_ids(d, |d| d.loops.push(rect_at(0.0)))
    })
    .unwrap();
    patiocnc_core::commands::scripted::run(&mut doc, None, |d| {
        shapes::with_fresh_ids(d, |d| d.loops.push(rect_at(20.0)))
    })
    .unwrap();
    assert_eq!(doc.data().sid, 2);
    doc.undo(Scope::All).unwrap();
    doc.undo(Scope::All).unwrap();
    assert!(doc.data().loops.is_empty());
    assert_eq!(doc.data().sid, 2, "undo keeps the counter");
    let v = serde_json::to_value(doc.file()).unwrap();
    assert_eq!(
        v["data"]["sid"],
        serde_json::json!(2),
        "and it is saved with no shape left"
    );
    // a reloaded document starts with no history
    let reopened = Document::new(round_trip(doc.file()), "x".into());
    assert!(!reopened.history().can_undo(Scope::All));
    assert_eq!(reopened.data().sid, 2);
}

/// Shapes, a Part, its shapes and an instance that all claim id 5, the Part placed by the instance.
fn colliding_project() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    let mut top = rect_at(0.0);
    top.id = ObjectId::from_wire(5);
    let mut inner = rect_at(0.0);
    inner.id = ObjectId::from_wire(5);
    d.loops.push(top);
    d.parts.push(PartDef {
        id: ObjectId::from_wire(5),
        name: "P".into(),
        loops: vec![inner],
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: ObjectId::from_wire(5),
        part: ObjectId::from_wire(5),
        x: 50.0,
        y: 50.0,
        ..PartInstance::default()
    });
    d.sid = 5;
    f
}

#[test]
fn colliding_ids_across_collections_are_renumbered_in_slot_order() {
    let mut d = colliding_project().data;
    ids::normalize(&mut d);
    // slot order: top-level shapes, then each Part's id and its shapes, then the instances; the first keeps the id and the
    // others take the next free ids above the largest id in use (and above `sid`)
    assert_eq!(d.loops[0].id, ObjectId::from_wire(5));
    assert_eq!(d.parts[0].id, ObjectId::from_wire(6));
    assert_eq!(d.parts[0].loops[0].id, ObjectId::from_wire(7));
    assert_eq!(d.instances[0].id, ObjectId::from_wire(8));
    assert_eq!(d.sid, 8);
    // fixed (phase-0 baseline F6, decision M10): the instance follows its renumbered Part
    assert_eq!(d.instances[0].part, ObjectId::from_wire(6));
}

#[test]
fn loading_a_part_whose_id_collides_with_a_shape_keeps_the_part_and_its_instance() {
    let back = round_trip(&colliding_project());
    let d = &back.data;
    // fixed (phase-0 baseline F6, decision M10): the Part is renumbered to 6 and its instance follows it, so
    // `parts::repair_refs` keeps both
    assert_eq!(d.loops.len(), 1);
    assert_eq!(d.loops[0].id, ObjectId::from_wire(5));
    assert_eq!(
        d.parts.iter().map(|p| p.id.get()).collect::<Vec<_>>(),
        vec![6]
    );
    assert_eq!(
        d.instances
            .iter()
            .map(|i| (i.id.get(), i.part.get()))
            .collect::<Vec<_>>(),
        vec![(8, 6)]
    );
    assert_eq!(d.sid, 8);
}

#[test]
fn a_tab_on_a_repeated_shape_id_stays_with_the_first_shape() {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    let mut a = rect_at(0.0);
    let mut b = rect_at(20.0);
    a.id = ObjectId::from_wire(7);
    b.id = ObjectId::from_wire(7);
    a.ops = vec![OperationId::from_wire(1).unwrap()];
    b.ops = vec![OperationId::from_wire(1).unwrap()];
    f.data.loops = vec![a, b];
    let mut p = shapes::default_op_params(&tool);
    p.tab_pts = Some(vec![TabPt {
        s: ObjectId::from_wire(7),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    f.data.ops.push(patiocnc_core::model::Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p,
    });
    let d = round_trip(&f).data;
    assert_eq!(d.loops[0].id, ObjectId::from_wire(7));
    assert_eq!(d.loops[1].id, ObjectId::from_wire(8));
    assert_eq!(
        d.ops[0].p.tab_pts.as_deref(),
        Some(
            &[TabPt {
                s: ObjectId::from_wire(7),
                place: patiocnc_core::model::Place::new(1, 0.5),
            }][..]
        )
    );
}

#[test]
fn a_part_tab_follows_its_renumbered_part_shape() {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    f.data.ops.push(patiocnc_core::model::Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    let mut a = rect_at(0.0);
    let mut b = rect_at(20.0);
    a.id = ObjectId::from_wire(2);
    b.id = ObjectId::from_wire(2);
    b.ops = vec![OperationId::from_wire(1).unwrap()];
    f.data.loops.push(a);
    f.data.parts.push(PartDef {
        id: ObjectId::from_wire(3),
        name: "P".into(),
        loops: vec![b],
        tabs: vec![PartTabPt {
            op: OperationId::from_wire(1).unwrap(),
            s: ObjectId::from_wire(2),
            place: patiocnc_core::model::Place::new(1, 0.0),
        }],
        ..PartDef::default()
    });
    f.data.instances.push(PartInstance {
        id: ObjectId::from_wire(4),
        part: ObjectId::from_wire(3),
        ..PartInstance::default()
    });
    let d = round_trip(&f).data;
    assert_eq!(
        d.parts[0].loops[0].id,
        ObjectId::from_wire(5),
        "the Part shape that repeats a top-level id is renumbered"
    );
    // fixed (phase-0 baseline F6, decision M10): the Part tab follows its shape to the new id and is kept
    assert_eq!(
        d.parts[0]
            .tabs
            .iter()
            .map(|t| (t.op.get(), t.s.get()))
            .collect::<Vec<_>>(),
        vec![(1, 5)]
    );
}

#[test]
fn the_shared_id_space_counts_shapes_parts_part_shapes_and_instances() {
    let d = fixture("parts.project.json").data;
    let all = ids::all_ids(&d);
    let expect: HashSet<_> = [1, 2, 3, 4, 5, 6, 7, 8]
        .into_iter()
        .map(ObjectId::from_wire)
        .collect();
    assert_eq!(all, expect, "Part 5, its shapes 1..4 and instances 6..8");
    assert_eq!(d.sid, 8);
    let mut d = d;
    assert_eq!(ids::fresh(&mut d), ObjectId::from_wire(9));
    assert_eq!(d.sid, 9);
}

#[test]
fn expanded_ids_are_a_fixed_hash_of_where_the_shape_came_from() {
    // pinned values: the cutting projection and canvas share these stable identities
    assert_eq!(
        expand::expanded_id(0, 0, 0, 0, 0).get(),
        13_895_467_478_717_717_573
    );
    assert_eq!(
        expand::expanded_id(6, 0, 0, 0, 1).get(),
        16_475_228_942_389_861_602
    );
    assert_eq!(
        expand::expanded_id(0, 1, 0, 1, 3).get(),
        12_211_167_305_144_761_894
    );
    assert_eq!(
        expand::expanded_id(7, -1, 2, 3, 4).get(),
        10_559_330_468_709_463_647
    );
    for id in [
        expand::expanded_id(0, 0, 0, 0, 0),
        expand::expanded_id(u64::MAX, i64::MIN, u32::MAX, u32::MAX, u64::MAX),
    ] {
        assert!(id.get() >= EXPANDED_ID);
    }
}

/// A project with every source of synthetic shapes: the parts fixture (a Part placed three times, one instance in a live
/// array) plus a top-level shape that is an original of a second live array.
fn busy_project() -> ProjectData {
    let mut d = fixture("parts.project.json").data;
    let mut l = shapes::new_circle([20.0, 120.0], 4.0, None);
    l.ops = vec![OperationId::from_wire(1).unwrap()];
    l.arr = Some(2);
    d.loops.push(l);
    d.arrays.push(GridArray {
        id: 2,
        cols: 3,
        rows: 1,
        sx: 15.0,
        sy: 0.0,
        ..GridArray::default()
    });
    ids::normalize(&mut d);
    d
}

#[test]
fn expansion_provenance_maps_every_synthetic_shape_back_to_its_source() {
    let d = busy_project();
    let e = expand::for_cutting(&d);
    let x = e.as_ref();
    assert_eq!(e.provenance.len(), x.loops.len());
    let part_shapes: HashSet<u64> = d
        .parts
        .iter()
        .flat_map(|p| p.loops.iter().map(|l| l.id))
        .map(|id| id.get())
        .collect();
    let top: HashSet<u64> = d.loops.iter().map(|l| l.id.get()).collect();
    let insts: HashSet<u64> = d.instances.iter().map(|i| i.id.get()).collect();
    let arrays: HashSet<i64> = d.arrays.iter().map(|g| g.id).collect();
    let (mut own, mut copies, mut placed) = (0, 0, 0);
    for (l, r) in x.loops.iter().zip(&e.provenance) {
        if l.id.get() < EXPANDED_ID {
            // a shape of the drawing itself keeps its id and points at itself
            assert_eq!(
                *r,
                ShapeRef {
                    shape: l.id,
                    instance: None,
                    within: None,
                    cell: None,
                    skipped: false
                }
            );
            own += 1;
            continue;
        }
        match r.instance {
            Some(i) => {
                assert!(insts.contains(&i.get()), "{r:?}");
                assert!(part_shapes.contains(&r.shape.get()), "{r:?}");
                let (arr, col, row) = r.cell.unwrap_or((0, 0, 0));
                // the hash input; a collision would move the id on, which these few shapes do not hit
                assert_eq!(
                    l.id.get(),
                    expand::expanded_id(i.get(), arr, col, row, r.shape.get()).get(),
                    "{r:?}"
                );
                placed += 1;
            }
            None => {
                let (arr, col, row) = r
                    .cell
                    .unwrap_or_else(|| panic!("an array copy has its cell: {r:?}"));
                assert!(
                    arrays.contains(&arr) && top.contains(&r.shape.get()),
                    "{r:?}"
                );
                assert_eq!(
                    l.id.get(),
                    expand::expanded_id(0, arr, col, row, r.shape.get()).get(),
                    "{r:?}"
                );
                copies += 1;
            }
        }
    }
    // 1 own shape (the array original); 2 copies of it; 3 instances + 1 array copy of the first, 4 shapes each
    assert_eq!((own, copies, placed), (1, 2, 16));
    let unique: HashSet<u64> = x.loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(
        unique.len(),
        x.loops.len(),
        "every id of the expansion is unique"
    );
}

#[test]
fn expansion_is_deterministic_and_display_uses_the_cutting_ids() {
    let d = busy_project();
    let a = expand::for_cutting(&d);
    let d2 = d.clone();
    let b = expand::for_cutting(&d2);
    assert_eq!(a.as_ref(), b.as_ref());
    assert_eq!(a.provenance, b.provenance);
    assert_eq!(
        expand::cutting(&d).as_ref(),
        a.as_ref(),
        "the provenance-free entry point makes the same project"
    );
    let shown = expand::for_display(&d);
    let key = |r: &ShapeRef| (r.shape, r.instance, r.cell);
    let by_ref: HashMap<_, _> = a
        .provenance
        .iter()
        .map(key)
        .zip(a.as_ref().loops.iter().map(|l| l.id))
        .collect();
    assert!(!shown.shapes.is_empty());
    for shape in &shown.shapes {
        let r = &shape.source;
        assert_eq!(shape.geometry.id, ObjectId::NONE);
        assert_eq!(
            by_ref.get(&key(r)),
            Some(&ObjectId::from_wire(shape.id.get())),
            "the canvas and the generator give {r:?} the same id"
        );
    }
}

#[test]
fn expansion_allocates_no_id_and_leaves_the_project_alone() {
    let d = busy_project();
    let before = d.clone();
    let e = expand::for_cutting(&d);
    let _ = expand::for_display(&d);
    assert_eq!(d, before, "expansion reads the project only");
    assert_eq!(
        e.as_ref().sid,
        d.sid,
        "the expansion's copy carries the counter unchanged"
    );
    assert!(
        e.as_ref()
            .loops
            .iter()
            .filter(|l| l.id.get() >= EXPANDED_ID)
            .count()
            > 0
    );
    // a document edit after an expansion hands out the next id as if no expansion had happened
    let mut doc = Document::new(
        ProjectFile {
            data: d.clone(),
            ..shapes::blank_project()
        },
        String::new(),
    );
    let _ = expand::for_cutting(doc.data());
    patiocnc_core::commands::scripted::run(&mut doc, None, |p| {
        shapes::with_fresh_ids(p, |p| p.loops.push(rect_at(200.0)))
    })
    .unwrap();
    assert_eq!(doc.data().loops.last().map(|l| l.id.get()), Some(d.sid + 1));
}

#[test]
fn a_reserved_id_selected_from_the_canvas_selects_nothing_in_the_document() {
    let d = busy_project();
    let e = expand::for_cutting(&d);
    let synthetic = e
        .as_ref()
        .loops
        .iter()
        .find(|l| l.id.get() >= EXPANDED_ID)
        .unwrap()
        .id;
    let sel: patiocnc_core::selection::Selection = [synthetic].into_iter().collect();
    assert!(ids::positions(&d, &sel).is_empty());
    let mut doc = Document::new(
        ProjectFile {
            data: d,
            ..shapes::blank_project()
        },
        String::new(),
    );
    doc.set_selection(sel);
    assert!(
        doc.selection().is_empty(),
        "a display copy cannot be selected"
    );
    doc.sel_mut().insert(synthetic);
    // an undo step prunes the selection to ids that exist in the project; the synthetic one is not one of them
    patiocnc_core::commands::scripted::run(&mut doc, None, |p| p.stock.w += 1.0).unwrap();
    doc.undo(Scope::All).unwrap();
    assert!(doc.selection().is_empty());
}

#[test]
fn add_operation_on_a_part_shape_links_the_part_shape_not_a_synthetic_one() {
    let mut d = fixture("parts.project.json").data;
    let shape = d.parts[0].loops[1].id;
    let sel: patiocnc_core::selection::Selection = [shape].into_iter().collect();
    shapes::add_operation(&mut d, &sel, OpKind::Pocket);
    let id = OperationId::from_wire(d.oid).unwrap();
    assert!(d.parts[0].loops[1].uses_operation(id));
    let e = expand::for_cutting(&d);
    let cut: Vec<&ShapeRef> = e
        .provenance
        .iter()
        .zip(&e.as_ref().loops)
        .filter(|(_, l)| l.uses_operation(id))
        .map(|(r, _)| r)
        .collect();
    assert_eq!(
        cut.len(),
        4,
        "the three instances and the array copy of the first each cut it"
    );
    assert!(cut.iter().all(|r| r.shape == shape));
}
