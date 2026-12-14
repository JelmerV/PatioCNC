//! The refresh of linked features (`shapes::linked`) as part of the journal: whatever the results do to follow an edit is
//! recorded in that edit's step, for typed batches, gestures and scoped undo alike.

use super::super::*;
use crate::commands;
use crate::history::Kind;
use crate::ids::LayerId;
use crate::shapes::linked::{self, Feature};
use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use crate::shapes::{new_rect, LinkedOffset, OffsetSide};

fn doc_with(rects: &[([f64; 2], [f64; 2], Option<LayerId>)]) -> (Document, Vec<ObjectId>) {
    let mut file = shapes::blank_project();
    let mut ids = vec![];
    for &(a, b, lay) in rects {
        let mut outline = new_rect(a, b, 0.0, None);
        outline.id = crate::ids::fresh(&mut file.data);
        outline.lay = lay;
        ids.push(outline.id);
        file.data.loops.push(outline);
    }
    (Document::new(file, String::new()), ids)
}

fn outlines(d: &ProjectData, group: i64) -> Vec<Vec<i64>> {
    d.loops
        .iter()
        .filter(|l| l.grp == Some(group))
        .map(|l| l.pts.clone())
        .collect()
}

/// `d` with the id counter of `like`: undo never lowers it, so states are compared without it.
fn with_counter(d: &ProjectData, like: &ProjectData) -> ProjectData {
    let mut d = d.clone();
    d.sid = like.sid;
    d
}

fn tile_fill(boundary: ObjectId) -> Feature {
    Feature::Tile {
        fill: TileFill {
            boundary,
            keep_outs: vec![],
            pattern: Pattern::Preset {
                shape: Preset::Diamond,
                size_mm: 6.0,
                coverage: 0.8,
            },
            repeat_origin_mm: [0.0; 2],
            rotation_deg: 0.0,
            edges: EdgeTreatment::Trim { min_area_mm2: 0.0 },
        },
    }
}

#[test]
fn a_typed_move_of_a_source_takes_its_linked_result_along_in_one_step() {
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [60.0, 40.0], None)]);
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source: ids[0],
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    let placed = commands::linked::put(&mut doc, None, offset, None).unwrap();
    assert_eq!(placed.value.as_ref().map(|s| s.len()), Ok(1));
    assert_eq!(doc.selection(), placed.value.as_ref().unwrap());
    assert_eq!(doc.history().undo_len(), 1);
    assert_eq!(doc.history().undo_label(0), "Linked Offset");
    let before = doc.data().clone();

    // a batch built straight from the selection, with no working copy and no refresh of its own
    let source: Selection = [ids[0]].into();
    let moved = commands::translate_selection(&mut doc, &source, 5.0, 0.0).unwrap();
    assert!(moved.changed.drawing && !moved.changed.rest);
    assert_eq!(
        doc.history().undo_len(),
        2,
        "the refresh is no step of its own"
    );
    assert_eq!(doc.history().undo_kinds().last(), Some(&Kind::Drawing));
    let after = doc.data().clone();
    assert_ne!(outlines(&after, 1), outlines(&before, 1));
    assert!(linked::check_cutting(&after).is_ok());
    let mut fresh = after.clone();
    linked::refresh(&mut fresh);
    assert_eq!(fresh, after, "nothing is left to refresh");

    assert!(doc.undo(Scope::Drawing).is_some());
    assert_eq!(*doc.data(), before);
    assert!(doc.redo(Scope::All).is_some());
    assert_eq!(*doc.data(), after);

    // a refused feature is no step and leaves the selection alone
    doc.set_selection(source.clone());
    let refused = commands::linked::put(
        &mut doc,
        None,
        Feature::Offset {
            offset: LinkedOffset {
                source: ids[0],
                distance_mm: 500.0,
                side: OffsetSide::Inside,
            },
        },
        None,
    )
    .unwrap();
    assert!(refused.value.is_err() && !refused.changed.any());
    assert_eq!(*doc.data(), after);
    assert_eq!(doc.selection(), &source);
    assert_eq!(doc.history().undo_len(), 2);
}

#[test]
fn a_drag_of_a_source_refreshes_every_frame_and_is_one_step_or_none() {
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [60.0, 40.0], None)]);
    let placed = commands::linked::put(&mut doc, None, tile_fill(ids[0]), None).unwrap();
    assert!(placed.value.is_ok());
    let before = doc.data().clone();
    let source: Selection = [ids[0]].into();
    doc.set_selection(source.clone());

    // the fill is anchored to its repeat origin, so its outlines (and how many there are) change as the boundary moves
    let mut counts = vec![outlines(&before, 1).len()];
    for _ in 0..4 {
        let frame = commands::drag_selection(&mut doc, &source, 1.7, 0.9).unwrap();
        assert!(frame.changed.drawing);
        let mut fresh = doc.data().clone();
        linked::refresh(&mut fresh);
        assert_eq!(fresh, *doc.data(), "each frame leaves the fill up to date");
        counts.push(outlines(doc.data(), 1).len());
    }
    assert!(counts.iter().any(|n| *n != counts[0]), "{counts:?}");
    assert_eq!(
        doc.history().undo_len(),
        1,
        "no step while the drag is open"
    );
    doc.end_continuous();
    assert_eq!(doc.history().undo_len(), 2);
    let after = doc.data().clone();
    assert_ne!(outlines(&after, 1), outlines(&before, 1));

    assert!(doc.undo(Scope::All).is_some());
    assert_eq!(*doc.data(), with_counter(&before, doc.data()));
    assert!(doc.redo(Scope::All).is_some());
    assert_eq!(*doc.data(), after);
    assert!(doc.undo(Scope::All).is_some());

    // Esc during a drag: the boundary and the fill are back, and nothing is recorded
    let ver = doc.edit_ver();
    for _ in 0..3 {
        commands::drag_selection(&mut doc, &source, -2.3, 4.1).unwrap();
    }
    assert_ne!(doc.edit_ver(), ver);
    assert!(doc.cancel_continuous().drawing);
    assert_eq!(*doc.data(), with_counter(&before, doc.data()));
    assert_eq!(doc.selection(), &source);
    assert_eq!(
        (doc.history().undo_len(), doc.history().redo_len()),
        (1, 1),
        "the cancelled drag is no step and keeps the redo"
    );
}

/// The toolbar's undo skips a step of the rest. When a linked result also reads what that step wrote, the state the undo
/// reaches was never refreshed: the refresh runs then and belongs to the undone step, so redo is exact.
#[test]
fn a_scoped_undo_refreshes_the_results_and_redo_takes_that_back() {
    let mut file = shapes::blank_project();
    let islands = file.data.add_layer("Islands");
    let mut pocket_outline = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
    let mut island = new_rect([15.0, 15.0], [20.0, 20.0], 0.0, None);
    pocket_outline.id = crate::ids::fresh(&mut file.data);
    island.id = crate::ids::fresh(&mut file.data);
    island.lay = Some(islands);
    let (outline_id, island_id) = (pocket_outline.id, island.id);
    file.data.loops.extend([pocket_outline, island]);
    let mut doc = Document::new(file, String::new());

    let plug = commands::linked::add_inlay(&mut doc, &[outline_id].into(), None)
        .unwrap()
        .value
        .unwrap();
    let (group, _) = linked::selected(doc.data(), &plug).unwrap();
    let pocket = doc.data().ops[0].id;
    assert_eq!(outlines(doc.data(), group).len(), 1);

    // a drawing step: the island goes; then a step of the rest: the pocket cuts the island's (now empty) layer
    commands::delete_selection(&mut doc, &[island_id].into()).unwrap();
    commands::edit_operation(&mut doc, None, pocket, false, |o| {
        o.p.layers = vec![islands]
    })
    .unwrap();
    assert_eq!(
        doc.history().undo_kinds()[1..],
        [Kind::Drawing, Kind::Project]
    );
    assert_eq!(outlines(doc.data(), group).len(), 1);
    let done = doc.data().clone();

    // the toolbar brings the island back under a pocket that now cuts its layer: the plug takes it for an island
    assert!(doc.undo(Scope::Drawing).is_some());
    assert!(doc.data().loops.iter().any(|l| l.id == island_id));
    assert_eq!(outlines(doc.data(), group).len(), 2);
    assert!(linked::check_cutting(doc.data()).is_ok());
    assert_eq!((doc.history().undo_len(), doc.history().redo_len()), (2, 1));
    let undone = doc.data().clone();

    assert!(doc.redo(Scope::Drawing).is_some());
    assert_eq!(*doc.data(), with_counter(&done, doc.data()));
    assert!(doc.undo(Scope::Drawing).is_some());
    assert_eq!(*doc.data(), undone);
    // in order through the Edit menu: the layer choice goes first, and the plug lets the island go again
    assert!(doc.undo(Scope::All).is_some());
    assert_eq!(outlines(doc.data(), group).len(), 1);
    assert!(linked::check_cutting(doc.data()).is_ok());
    assert!(doc.redo(Scope::All).is_some());
    assert_eq!(*doc.data(), undone);
}
