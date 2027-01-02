//! Dependency-driven generators (G1, Ext 5d) through the public commands, with the finger joint generator: stable output and
//! member ids, manual edits, whole-set transformations, Parts, dependency failures, tab and reference repair, undo and redo
//! as recorded, and staged plans (stale, cancelled, atomic). The registry's own contract (order, cycles, bounds, cancellation
//! inside a run, invalid plans) and the run counters that prove undo and redo cut nothing again are unit tests in
//! `src/generators/` and `src/commands/tests/regen.rs`.
use std::sync::atomic::AtomicBool;

use patiocnc_core::commands::project::set_stock;
use patiocnc_core::commands::regen::{commit_plan, plan_edit, regenerate};
use patiocnc_core::commands::{edit_shapes, linked, modify, parts};
use patiocnc_core::document::Document;
use patiocnc_core::generators::{
    check_registry, CoordError, Dependency, DependencyIndex, GeneratorId, InstanceKey, Touched,
    REGISTRY,
};
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::joints;
use patiocnc_core::model::{FingerSpec, LoopData, Operation, ProjectData, ProjectFile, TabPt};
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::{self, LinkedOffset, OffsetSide};

fn spec(id: i64, edges: [u8; 4]) -> FingerSpec {
    FingerSpec {
        id,
        edges,
        width: 10.0,
        clearance: 0.1,
        depth: 12.0,
        dog: None,
        undercut: None,
    }
}

/// Two finger cuts for 12 mm stock: set 1 (slots at the bottom; its plate cut by operation 1, with a manual tab) and set 2
/// (tabs left and right), and a plain square.
fn file() -> ProjectFile {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    d.loops.clear();
    d.stock.t = 12.0;
    let op = OperationId::from_wire(1).unwrap();
    let tool = d.tools[0].id.clone();
    d.ops.push(Operation {
        id: op,
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    let (a, _) =
        joints::make_fingers([0.0, 0.0, 100.0, 50.0], &spec(1, [2, 0, 0, 0]), Some(op)).unwrap();
    let (b, _) =
        joints::make_fingers([150.0, 0.0, 230.0, 60.0], &spec(2, [0, 1, 0, 1]), None).unwrap();
    d.loops.extend(a);
    d.loops.extend(b);
    d.loops
        .push(shapes::new_rect([300.0, 0.0], [320.0, 20.0], 0.0, None));
    patiocnc_core::ids::normalize(d);
    let first = d.loops[0].id;
    d.ops[0].p.tab_pts = Some(vec![TabPt {
        s: first,
        place: patiocnc_core::model::Place::new(3, 0.5),
    }]);
    f
}

fn doc() -> Document {
    Document::new(file(), String::new())
}

fn thickness(doc: &mut Document, t: f64) -> Option<String> {
    let mut s = doc.data().stock.clone();
    s.t = t;
    set_stock(doc, s, false).unwrap().value
}

/// The members of finger set `id`.
fn set(d: &ProjectData, id: i64) -> Vec<&LoopData> {
    d.loops
        .iter()
        .filter(|l| l.fj.as_ref().is_some_and(|s| s.id == id))
        .collect()
}

fn depth(d: &ProjectData, id: i64) -> Option<f64> {
    set(d, id)
        .first()
        .and_then(|l| l.fj.as_ref())
        .map(|s| s.depth)
}

fn ids(d: &ProjectData) -> Vec<ObjectId> {
    d.loops.iter().map(|l| l.id).collect()
}

fn fingers_key(key: i64) -> InstanceKey {
    InstanceKey::drawing(GeneratorId("fingers"), key)
}

#[test]
fn the_registry_is_valid_and_the_fingers_read_only_the_thickness() {
    assert_eq!(check_registry(REGISTRY), Ok(()));
    let d = file().data;
    let index = DependencyIndex::build(REGISTRY, &d);
    let mut moved = d.clone();
    shapes::translate(&mut moved.loops[0], 5.0, 0.0);
    moved.stock.w += 10.0;
    assert!(
        Touched::between(&d, &moved, &index).is_empty(),
        "moving a plate or resizing the stock regenerates nothing"
    );
    let mut thicker = d.clone();
    thicker.stock.t = 9.0;
    assert_eq!(
        Touched::between(&d, &thicker, &index),
        Touched::of([Dependency::StockThickness])
    );
    let order = index
        .plan(&Touched::of([Dependency::StockThickness]), &[])
        .unwrap();
    assert_eq!(order, [fingers_key(1), fingers_key(2)]);
}

#[test]
fn members_keep_their_ids_and_a_round_trip_gives_the_same_shapes() {
    let mut doc = doc();
    let before = doc.data().clone();
    assert_eq!(thickness(&mut doc, 9.0), None);
    let thin = doc.data().clone();
    assert_eq!(
        ids(&thin),
        ids(&before),
        "same shapes, same ids, same order"
    );
    assert_eq!((depth(&thin, 1), depth(&thin, 2)), (Some(9.0), Some(9.0)));
    assert_ne!(set(&thin, 1)[0].pts, set(&before, 1)[0].pts);
    assert_eq!(
        thin.loops[0].ops, before.loops[0].ops,
        "operation 1 still cuts plate 1"
    );
    // back to 12 mm: the shapes are exactly the ones cut for 12 mm, in a second step
    thickness(&mut doc, 12.0);
    assert_eq!(*doc.data(), before);
    assert_eq!(doc.history().undo_len(), 2);
}

#[test]
fn undo_restores_stock_and_fingers_together_and_redo_is_identical() {
    let mut doc = doc();
    let before = doc.data().clone();
    thickness(&mut doc, 9.0);
    let after = doc.data().clone();
    assert_eq!(doc.history().undo_len(), 1);
    for _ in 0..3 {
        assert!(doc.undo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), before);
        assert!(doc.redo(Scope::All).is_some_and(|c| c.any()));
        assert_eq!(*doc.data(), after);
    }
}

#[test]
fn a_hand_edited_set_is_detached_and_keeps_its_outline() {
    let mut doc = doc();
    // plate 2's first point moves: set 2 no longer matches its fingers
    let plate2 = set(doc.data(), 2)[0].id;
    edit_shapes(&mut doc, None, &Selection::from([plate2]), false, |l| {
        l.pts.moving()[0] += 2000
    })
    .unwrap();
    let edited = doc.data().clone();
    let note = thickness(&mut doc, 9.0);
    assert_eq!(
        note.as_deref(),
        Some("The fingers of 1 shape were changed by hand and were not cut again."),
        "a detached set says why (O4)"
    );
    let d = doc.data();
    assert!(set(d, 2).is_empty(), "set 2 forgot its fingers");
    let outline = |d: &ProjectData| {
        d.loops
            .iter()
            .find(|l| l.id == plate2)
            .map(|l| l.pts.clone())
    };
    assert_eq!(outline(d), outline(&edited), "and kept its outline");
    assert_eq!(depth(d, 1), Some(9.0), "set 1 followed");
    // detached for good: back to 12 mm, set 2 stays a plain shape
    thickness(&mut doc, 12.0);
    assert!(set(doc.data(), 2).is_empty());
    assert_eq!(outline(doc.data()), outline(&edited));
}

fn pts_of(d: &ProjectData, ids: &[ObjectId]) -> Vec<Vec<i64>> {
    ids.iter()
        .filter_map(|id| d.loops.iter().find(|l| l.id == *id))
        .map(|l| l.pts.to_vec())
        .collect()
}

/// The largest difference (µm) between two lists of shapes with the same points, or `None` when the points differ in number.
fn off_by(a: &[Vec<i64>], b: &[Vec<i64>]) -> Option<i64> {
    (a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.len() == y.len())).then(|| {
        a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .map(|(x, y)| (x - y).abs())
            .max()
            .unwrap_or(0)
    })
}

#[test]
fn a_moved_set_follows_where_it_is() {
    let mut doc = doc();
    let set2: Selection = set(doc.data(), 2).iter().map(|l| l.id).collect();
    edit_shapes(&mut doc, None, &set2, false, |l| {
        shapes::translate(l, 40.0, 25.0)
    })
    .unwrap();
    thickness(&mut doc, 9.0);
    assert_eq!(
        depth(doc.data(), 2),
        Some(9.0),
        "moved as a whole, it is cut again where it is"
    );
    let b = shapes::bbox_many(set(doc.data(), 2)).unwrap();
    assert!((b[1] - 25.0).abs() < 1e-6, "{b:?}");
}

/// Ext 5e: every turn in 15° steps, each mirrored left to right, top to bottom or not, of both sets at once (turned about a
/// point off their centres): the fingers follow a thinner stock in place, every shape keeps its id, and back at 12 mm the
/// sets are where they were, within 2 µm (the new points are rounded to whole µm in the turned frame).
#[test]
fn a_set_turned_or_mirrored_as_a_whole_keeps_its_fingers() {
    let ids1: Vec<ObjectId> = set(&file().data, 1).iter().map(|l| l.id).collect();
    let ids2: Vec<ObjectId> = set(&file().data, 2).iter().map(|l| l.id).collect();
    let both: Selection = ids1.iter().chain(&ids2).copied().collect();
    let all: Vec<ObjectId> = ids1.iter().chain(&ids2).copied().collect();
    for k in 0..24 {
        let deg = 15.0 * k as f64;
        for mirror in [None, Some(true), Some(false)] {
            let mut doc = doc();
            if k > 0 {
                modify::rotate(&mut doc, &both, [70.0, -20.0], deg).unwrap();
            }
            if let Some(left_right) = mirror {
                modify::mirror(&mut doc, &both, left_right).unwrap();
            }
            let placed = doc.data().clone();
            let case = format!("{deg}° mirrored {mirror:?}");
            assert_eq!(thickness(&mut doc, 9.0), None, "{case}");
            let d = doc.data();
            assert_eq!((depth(d, 1), depth(d, 2)), (Some(9.0), Some(9.0)), "{case}");
            assert_eq!(ids(d), ids(&placed), "{case}");
            assert_ne!(pts_of(d, &all), pts_of(&placed, &all), "{case}: cut again");
            let tab = d.ops[0].p.tab_pts.as_ref().map(|v| v[0].s);
            assert_eq!(tab, Some(ids1[0]), "{case}: the tab stays on its plate");
            // turned back by the same frame, the 9 mm sets are the upright ones, moved
            assert_eq!(thickness(&mut doc, 12.0), None, "{case}");
            let back = pts_of(doc.data(), &all);
            let off = off_by(&back, &pts_of(&placed, &all));
            assert!(off.is_some_and(|o| o <= 2), "{case}: back off by {off:?}");
            assert_eq!(
                set(doc.data(), 1).len() + set(doc.data(), 2).len(),
                all.len(),
                "{case}"
            );
        }
    }
}

#[test]
fn a_turned_set_follows_many_times_without_drifting() {
    let mut doc = doc();
    let set1: Selection = set(doc.data(), 1).iter().map(|l| l.id).collect();
    let ids1: Vec<ObjectId> = set(doc.data(), 1).iter().map(|l| l.id).collect();
    modify::rotate(&mut doc, &set1, [10.0, 10.0], 33.0).unwrap();
    modify::mirror(&mut doc, &set1, true).unwrap();
    let placed = pts_of(doc.data(), &ids1);
    for t in [9.0, 15.5, 6.0, 12.0, 9.0, 12.0, 3.0, 12.0] {
        thickness(&mut doc, t);
        assert_eq!(depth(doc.data(), 1), Some(t));
    }
    let off = off_by(&pts_of(doc.data(), &ids1), &placed);
    assert!(off.is_some_and(|o| o <= 2), "off by {off:?}");
}

#[test]
fn a_turned_set_that_is_then_stretched_is_detached() {
    let mut doc = doc();
    let set1: Selection = set(doc.data(), 1).iter().map(|l| l.id).collect();
    let ids1: Vec<ObjectId> = set1.iter().copied().collect();
    modify::rotate(&mut doc, &set1, [50.0, 25.0], 30.0).unwrap();
    // stretched along x after the turn: sheared in the set's own frame
    edit_shapes(&mut doc, None, &set1, false, |l| {
        shapes::scale_about(l, 0.0, 0.0, 1.05, 1.0)
    })
    .unwrap();
    let sheared = doc.data().clone();
    let note = thickness(&mut doc, 9.0);
    assert!(note.is_some_and(|n| n.contains("changed by hand")));
    assert!(set(doc.data(), 1).is_empty());
    assert_eq!(pts_of(doc.data(), &ids1), pts_of(&sheared, &ids1));
    assert_eq!(depth(doc.data(), 2), Some(9.0));
}

/// O1 (Ext 5f): a finger set inside a Part follows the thickness in the Part's definition, so every instance follows; the
/// shapes keep their ids, and undo puts the Part back with the stock.
#[test]
fn fingers_in_a_part_follow_the_thickness_and_every_instance_with_them() {
    let mut doc = doc();
    let set2: Selection = set(doc.data(), 2).iter().map(|l| l.id).collect();
    let inst = parts::make_part(&mut doc, &set2).unwrap().value;
    assert!(inst.is_some());
    let before = doc.data().clone();
    let part = &before.parts[0];
    let ids2: Vec<ObjectId> = part.loops.iter().map(|l| l.id).collect();
    assert!(part
        .loops
        .iter()
        .all(|l| l.fj.as_ref().is_some_and(|s| s.id == 2)));
    let expanded = |d: &ProjectData| patiocnc_core::expand::cutting(d).loops.clone();
    let steps = doc.history().undo_len();
    let shown_before = expanded(&before);
    assert_eq!(thickness(&mut doc, 9.0), None);
    let d = doc.data();
    assert_eq!(depth(d, 1), Some(9.0));
    let part = &d.parts[0];
    assert_eq!(part.loops.iter().map(|l| l.id).collect::<Vec<_>>(), ids2);
    assert!(part
        .loops
        .iter()
        .all(|l| l.fj.as_ref().is_some_and(|s| s.depth == 9.0)));
    assert_ne!(part.loops, before.parts[0].loops, "cut again");
    assert_ne!(
        expanded(d),
        shown_before,
        "the instance shows the new fingers"
    );
    assert_eq!(doc.history().undo_len(), steps + 1, "one step");
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before, "stock and Part come back together");
}

#[test]
fn fingers_that_do_not_fit_keep_their_shapes_and_the_thickness_is_set() {
    let mut doc = doc();
    let before = doc.data().clone();
    let note = thickness(&mut doc, 80.0);
    assert!(note.is_some_and(|m| m.contains("80")));
    assert_eq!(doc.data().stock.t, 80.0);
    assert_eq!(doc.data().loops, before.loops);
    assert_eq!(doc.history().undo_len(), 1);
    // asked for again at the same thickness, they still do not fit: nothing changes, no step
    let o = regenerate(&mut doc, None, &[fingers_key(1).into()]).unwrap();
    let r = o.value.unwrap();
    assert_eq!(
        (r.changed.len(), r.findings.len(), o.changed.any()),
        (0, 1, false)
    );
    assert_eq!(doc.history().undo_len(), 1);
}

#[test]
fn an_out_of_date_set_is_brought_up_to_date_when_asked() {
    // a project saved with fingers for another thickness (the stock changed outside this version's commands)
    let mut f = file();
    f.data.stock.t = 9.0;
    let mut doc = Document::new(f, String::new());
    let before = doc.data().clone();
    let o = regenerate(
        &mut doc,
        Some("Cut the fingers again"),
        &[fingers_key(2).into()],
    )
    .unwrap();
    assert_eq!(o.value.unwrap().changed, [fingers_key(2)]);
    assert_eq!(
        (depth(doc.data(), 1), depth(doc.data(), 2)),
        (Some(12.0), Some(9.0)),
        "only the set asked for"
    );
    assert_eq!(doc.history().undo_len(), 1);
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
}

#[test]
fn tabs_stay_on_their_plate_and_a_linked_result_follows_in_the_same_step() {
    let mut doc = doc();
    let plate1 = set(doc.data(), 1)[0].id;
    let feature = Feature::Offset {
        offset: LinkedOffset {
            source: plate1,
            distance_mm: 3.0,
            side: OffsetSide::Outside,
        },
    };
    let placed = linked::put(&mut doc, None, feature, None)
        .unwrap()
        .value
        .unwrap();
    let result: Vec<ObjectId> = placed.iter().copied().collect();
    let outline = |d: &ProjectData| -> Vec<Vec<i64>> {
        d.loops
            .iter()
            .filter(|l| result.contains(&l.id))
            .map(|l| l.pts.to_vec())
            .collect()
    };
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    thickness(&mut doc, 9.0);
    let d = doc.data();
    assert_eq!(
        d.ops[0].p.tab_pts.as_ref().map(|v| v[0].s),
        Some(plate1),
        "the tab is still on plate 1"
    );
    assert_ne!(
        outline(d),
        outline(&before),
        "the offset follows the plate's new slots"
    );
    assert_eq!(
        doc.history().undo_len(),
        steps + 1,
        "thickness, fingers and offset are one step"
    );
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
}

#[test]
fn a_staged_plan_commits_atomically_only_at_its_revision() {
    let mut doc = doc();
    let snap = doc.edit_snapshot();
    let rev = doc.edit_ver();
    let never = AtomicBool::new(false);
    // worked out on another thread from the snapshot
    let plan = std::thread::scope(|s| {
        s.spawn(|| plan_edit(&snap, rev, &[], &never, |d| d.stock.t = 9.0))
            .join()
            .unwrap()
    })
    .unwrap();
    assert_eq!(plan.report.changed, [fingers_key(1), fingers_key(2)]);
    let mut sync = self::doc();
    thickness(&mut sync, 9.0);
    // stale: the project moved on meanwhile; nothing changes
    let before = doc.data().clone();
    let plate = set(doc.data(), 1)[0].id;
    edit_shapes(&mut doc, None, &Selection::from([plate]), false, |l| {
        l.name = "plate".into()
    })
    .unwrap();
    let now = doc.data().clone();
    let o = commit_plan(&mut doc, None, plan.clone()).unwrap();
    assert!(matches!(o.value, Err(CoordError::Stale { .. })));
    assert_eq!((doc.data(), doc.history().undo_len()), (&now, 1));
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before);
    // at its revision again (the rename taken back moves the version on, so stage afresh): one step, the same result as
    // the command made synchronously
    let snap = doc.edit_snapshot();
    let plan = plan_edit(&snap, doc.edit_ver(), &[], &never, |d| d.stock.t = 9.0).unwrap();
    let o = commit_plan(&mut doc, None, plan).unwrap();
    assert!(o.value.is_ok() && o.changed.any());
    assert_eq!(doc.data().loops, sync.data().loops);
    assert_eq!(doc.data().stock, sync.data().stock);
    doc.undo(Scope::All);
    assert_eq!(*doc.data(), before, "stock and fingers go back together");
}

#[test]
fn a_cancelled_plan_stages_nothing() {
    let mut doc = doc();
    let snap = doc.edit_snapshot();
    let stop = AtomicBool::new(true);
    let r = plan_edit(&snap, doc.edit_ver(), &[], &stop, |d| d.stock.t = 9.0);
    assert_eq!(r.unwrap_err(), CoordError::Cancelled);
    assert_eq!(*doc.data(), *snap);
}
