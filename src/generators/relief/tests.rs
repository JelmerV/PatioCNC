//! Ext 5j: Build saves the recipe; a source that changes makes the relief out of date (never rebuilt on its own) and export
//! refuses while an operation carves it; Rebuild (here or staged off the thread) and new settings, each one step; Keep as built;
//! a deleted source detaches the relief.
use super::*;
use crate::commands::regen::{
    build_relief, commit_plan, keep_relief_as_built, plan_relief_rebuild, rebuild_relief,
    shapes_relief,
};
use crate::commands::translate_selection;
use crate::document::Document;
use crate::history::Scope;
use crate::ids::ObjectId;
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes;

/// Two circles, both selected for the relief.
fn doc() -> (Document, Vec<ObjectId>) {
    let mut f = shapes::blank_project();
    f.data.loops = vec![
        shapes::new_circle([40.0, 40.0], 15.0, None),
        shapes::new_circle([90.0, 40.0], 10.0, None),
    ];
    crate::ids::normalize(&mut f.data);
    let ids = f.data.loops.iter().map(|l| l.id).collect();
    (Document::new(f, String::new()), ids)
}

fn params() -> Params {
    Params {
        height: 4.0,
        profile: Profile::Dome,
        edge: 2.0,
        margin: 3.0,
    }
}

fn sel(ids: &[ObjectId]) -> Selection {
    ids.iter().copied().collect()
}

/// A 3D relief operation, which carves the relief.
fn carve(doc: &mut Document) {
    crate::commands::scripted::run(doc, None, |d| {
        let p = crate::shapes::new_op_params(d, &Default::default(), OpKind::Relief);
        let id = crate::ids::OperationId::from_wire(d.oid + 1);
        d.ops.push(crate::model::Operation {
            id: id.expect("a fresh operation id"),
            name: String::new(),
            p,
        });
    })
    .unwrap();
}

#[test]
fn build_saves_the_recipe_and_the_relief_is_the_one_the_window_made() {
    let (mut doc, ids) = doc();
    let steps = doc.history().undo_len();
    build_relief(&mut doc, &sel(&ids), &params())
        .unwrap()
        .value
        .unwrap();
    assert_eq!(doc.history().undo_len(), steps + 1, "one step");
    let d = doc.data();
    let shapes: Vec<&LoopData> = d.loops.iter().collect();
    let want =
        crate::reliefshapes::from_shapes(&shapes, &params(), crate::i18n::tr("Shapes")).unwrap();
    assert_eq!(d.relief.as_ref(), Some(&want));
    let (_, p, stale) = shapes_relief(d).expect("a relief from shapes");
    assert_eq!(
        (p.height, p.profile, p.edge, p.margin),
        (4.0, Profile::Dome, 2.0, 3.0)
    );
    assert_eq!(stale, None);
    // a second build replaces the first one's recipe too
    build_relief(&mut doc, &sel(&ids[..1]), &params()).unwrap();
    let records = doc
        .data()
        .groups
        .iter()
        .filter(|g| matches!(g.generated, Some(Generated::ReliefShapes(_))))
        .count();
    assert_eq!(records, 1);
}

#[test]
fn a_changed_source_makes_it_out_of_date_and_export_waits_until_it_is_rebuilt() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    carve(&mut doc);
    let built = doc.data().relief.clone();
    assert_eq!(crate::why::relief_out_of_date(doc.data()), None);
    translate_selection(&mut doc, &sel(&ids[..1]), 5.0, 0.0).unwrap();
    assert_eq!(doc.data().relief, built, "never rebuilt on its own");
    assert!(shapes_relief(doc.data()).is_some_and(|(_, _, s)| s.is_some()));
    assert!(crate::why::relief_out_of_date(doc.data()).is_some());
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    assert_eq!(rebuild_relief(&mut doc, None).unwrap().value, None);
    assert_eq!(doc.history().undo_len(), steps + 1);
    let d = doc.data();
    assert_ne!(d.relief, built);
    assert_eq!(shapes_relief(d).and_then(|(_, _, s)| s), None);
    assert_eq!(crate::why::relief_out_of_date(d), None);
    doc.undo(Scope::All);
    assert_eq!(
        *doc.data(),
        before,
        "undo puts the old relief and recipe back"
    );
}

#[test]
fn without_an_operation_that_carves_it_export_does_not_wait() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    translate_selection(&mut doc, &sel(&ids), 5.0, 0.0).unwrap();
    assert!(shapes_relief(doc.data()).is_some_and(|(_, _, s)| s.is_some()));
    assert_eq!(crate::why::relief_out_of_date(doc.data()), None);
}

#[test]
fn rebuild_with_new_settings_keeps_them() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    let p = Params {
        height: 7.0,
        profile: Profile::Rounded,
        edge: 1.5,
        margin: 0.0,
    };
    assert_eq!(rebuild_relief(&mut doc, Some(&p)).unwrap().value, None);
    let d = doc.data();
    let (_, saved, _) = shapes_relief(d).unwrap();
    assert_eq!(
        (saved.height, saved.profile, saved.edge, saved.margin),
        (7.0, Profile::Rounded, 1.5, 0.0)
    );
    assert!((d.relief.as_ref().unwrap().zmax - 7.0).abs() < 1e-9);
}

#[test]
fn keep_as_built_takes_the_shapes_as_they_are_without_rebuilding() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    carve(&mut doc);
    translate_selection(&mut doc, &sel(&ids[1..]), 0.0, 5.0).unwrap();
    let relief = doc.data().relief.clone();
    keep_relief_as_built(&mut doc).unwrap();
    assert_eq!(doc.data().relief, relief);
    assert_eq!(shapes_relief(doc.data()).and_then(|(_, _, s)| s), None);
    assert_eq!(crate::why::relief_out_of_date(doc.data()), None);
}

#[test]
fn a_rebuild_staged_off_the_thread_is_the_same_and_a_stale_one_changes_nothing() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    translate_selection(&mut doc, &sel(&ids), 5.0, 5.0).unwrap();
    let mut here = Document::new(doc.file().clone(), String::new());
    rebuild_relief(&mut here, None).unwrap();
    let never = std::sync::atomic::AtomicBool::new(false);
    let plan = plan_relief_rebuild(doc.data(), doc.edit_ver(), None, &never).unwrap();
    // a newer edit first: the plan is stale and changes nothing
    let late = plan.clone();
    translate_selection(&mut doc, &sel(&ids), 1.0, 0.0).unwrap();
    let before = doc.data().clone();
    assert!(commit_plan(&mut doc, None, late).unwrap().value.is_err());
    assert_eq!(*doc.data(), before);
    // made on the document as it is now, it commits what the rebuild here gives
    translate_selection(&mut doc, &sel(&ids), -1.0, 0.0).unwrap();
    let plan2 = plan_relief_rebuild(doc.data(), doc.edit_ver(), None, &never).unwrap();
    drop(plan);
    commit_plan(&mut doc, None, plan2).unwrap().value.unwrap();
    assert_eq!(doc.data().relief, here.data().relief);
}

#[test]
fn a_deleted_source_detaches_the_relief() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    carve(&mut doc);
    let relief = doc.data().relief.clone();
    crate::commands::delete_selection(&mut doc, &sel(&ids[..1])).unwrap();
    assert_eq!(doc.data().relief, relief, "the relief stays as built");
    assert!(
        shapes_relief(doc.data()).is_none(),
        "and no longer has a recipe"
    );
    assert_eq!(crate::why::relief_out_of_date(doc.data()), None);
    assert!(doc.data().groups.is_empty(), "nor a group left behind");
    doc.undo(Scope::All);
    assert!(shapes_relief(doc.data()).is_some(), "undo brings both back");
}

#[test]
fn a_saved_relief_is_not_out_of_date_when_the_project_is_opened_again() {
    // lengths typed in inches are not round in mm, and a number read back from the file may differ in its last bit
    let (mut doc, ids) = doc();
    for (height, edge, margin) in [
        (0.4 * 25.4, 0.07 * 25.4, 0.3 * 25.4),
        (0.1 + 0.2, 1.0 / 3.0, 2.0 / 3.0),
    ] {
        let p = Params {
            height,
            edge,
            margin,
            profile: Profile::Rounded,
        };
        build_relief(&mut doc, &sel(&ids), &p).unwrap();
        let text = crate::save_project(doc.file()).unwrap();
        let back = crate::load_project(&text).unwrap();
        let (_, _, stale) = shapes_relief(&back.data).expect("the recipe is saved");
        assert_eq!(stale, None, "{height} {edge} {margin}");
    }
}

#[test]
fn inputs_are_pinned() {
    // the value is in saved projects: when this changes, every saved relief reads as out of date
    // (rectangles: their points are the same whole numbers on every computer)
    let mut loops = vec![
        shapes::new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None),
        shapes::new_rect([60.0, 10.0], [20.0, 20.0], 0.0, None),
    ];
    for (i, l) in loops.iter_mut().enumerate() {
        l.id = ObjectId::from_wire(i as u64 + 1);
    }
    let ids: Vec<ObjectId> = loops.iter().map(|l| l.id).collect();
    let rec = ReliefRecord {
        v: 1,
        sources: ids
            .iter()
            .map(|id| crate::model::ReliefSource {
                shape: *id,
                height: 4.0,
                profile: ReliefProfile::Dome,
                edge: 2.0,
            })
            .collect(),
        margin: 3.0,
        inputs: 0,
    };
    assert_eq!(inputs(&loops, &rec), 4_910_451_767_318_806_195);
}

#[test]
fn a_relief_removed_or_replaced_takes_its_recipe_along() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    // moved on the stock: the same height map, the recipe stays
    let mut moved = doc.data().relief.clone().unwrap();
    moved.x += 10.0;
    crate::commands::set_relief(&mut doc, None, Some(moved)).unwrap();
    assert!(shapes_relief(doc.data()).is_some());
    crate::commands::set_relief(&mut doc, None, None).unwrap();
    assert!(doc.data().groups.iter().all(|g| g.generated.is_none()));
}

#[test]
fn a_cancelled_rebuild_stops_before_the_raster_and_changes_nothing() {
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    translate_selection(&mut doc, &sel(&ids), 5.0, 5.0).unwrap();
    let (key, ..) = shapes_relief(doc.data()).unwrap();
    let cancelled = std::sync::atomic::AtomicBool::new(true);
    // the generator itself stops: it does not make the relief first and leave the stopping to the coordinator
    let ctx = GeneratorContext::new(doc.data(), &cancelled);
    assert_eq!(
        RELIEFS.regenerate(&ctx, key, None),
        Err(RegenError::Cancelled)
    );
    // staged off the thread: no plan, and the project is as it was
    let before = doc.data().clone();
    let staged = plan_relief_rebuild(doc.data(), doc.edit_ver(), None, &cancelled);
    assert_eq!(staged.err().as_deref(), Some("Cancelled: nothing changed."));
    assert_eq!(*doc.data(), before);
    assert!(shapes_relief(doc.data()).is_some_and(|(_, _, stale)| stale.is_some()));
}

#[test]
fn many_sources_among_many_shapes_are_fingerprinted_as_one_by_one() {
    // the fingerprint looks each source up by id: the same number whatever stands between the sources, a missing source
    // and a source named twice included
    let (mut doc, ids) = doc();
    build_relief(&mut doc, &sel(&ids), &params()).unwrap();
    let d = doc.data();
    let rec = d.groups.iter().find_map(record_of).unwrap().clone();
    let mut more = rec.clone();
    more.sources.push(more.sources[0].clone());
    more.sources.push(ReliefSource {
        shape: ObjectId::from_wire(9_999),
        ..more.sources[1].clone()
    });
    let fp = inputs(&d.loops, &more);
    assert_ne!(fp, inputs(&d.loops, &rec));
    let mut loops = d.loops.clone();
    loops.reverse();
    for k in 0..50 {
        let mut l = shapes::new_circle([k as f64, 0.0], 2.0, None);
        l.id = ObjectId::from_wire(1_000 + k);
        loops.insert(1, l);
    }
    assert_eq!(inputs(&loops, &more), fp);
    assert_eq!(inputs(&loops, &rec), rec.inputs);
}
