//! The current-format stage (slice 8.3 of the [persistence plan](../../docs/plans/persistence.md)): `validate_and_normalize` is
//! the one normalizer (`ids::normalize`, then `shapes::repair_refs`), run by the loader and again by `Document::new`, where it
//! changes nothing on a loaded project (G12 in `gaps`).
use super::{diff, project_files};
use patiocnc_core::document::Document;
use patiocnc_core::ids::{ObjectId, OperationId, EXPANDED_ID};
use patiocnc_core::persistence::validate_and_normalize;
use patiocnc_core::{load_project, shapes};

#[test]
fn a_loaded_project_is_a_fixed_point_of_the_stage() {
    for p in project_files() {
        let f = load_project(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let mut again = f.clone();
        validate_and_normalize(&mut again.data);
        assert!(
            again.data == f.data,
            "{}: {:?}",
            p.display(),
            diff(&again, &f)
        );
    }
}

#[test]
fn document_new_runs_the_stage_on_a_project_that_was_not_loaded() {
    // a project made in memory, as the app makes new projects and samples: duplicate, missing and reserved shape ids, a link to an
    // operation that is not there and a manual tab on a shape that is not there
    let mut f = shapes::blank_project();
    shapes::add_operation(
        &mut f.data,
        &Default::default(),
        patiocnc_core::opkind::OpKind::Outside,
    );
    let op = f.data.ops.last().unwrap().id;
    let first = f.data.ops.len() - 1;
    let gone = OperationId::from_wire(999).unwrap();
    for (i, id) in [5, 5, 0, EXPANDED_ID + 3].into_iter().enumerate() {
        let x = 20.0 * i as f64;
        let mut l = shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, Some(op));
        l.id = ObjectId::from_wire(id);
        l.ops.push(gone);
        f.data.loops.push(l);
    }
    f.data.ops[first].p.tab_pts = Some(vec![patiocnc_core::model::TabPt {
        s: ObjectId::from_wire(77),
        place: patiocnc_core::model::Place::new(1, 0.5),
    }]);
    let mut expected = f.data.clone();
    validate_and_normalize(&mut expected);
    // (`Document::new` also refreshes linked features; these plain rectangles have none)
    let doc = Document::new(f, String::new());
    assert_eq!(doc.data(), &expected);
    // what the stage did: four distinct valid ids, the missing operation and the dangling tab gone
    let ids: std::collections::BTreeSet<u64> = expected.loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(ids.len(), 4);
    assert!(ids.iter().all(|&id| id > 0 && id < EXPANDED_ID));
    assert!(expected.loops.iter().all(|l| l.ops == [op]));
    assert_eq!(expected.ops[first].p.tab_pts, Some(vec![]));
}
