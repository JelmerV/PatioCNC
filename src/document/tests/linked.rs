//! The refresh of linked features (`shapes::linked`) as part of the journal: whatever the results do to follow an edit is
//! recorded in that edit's step, for typed batches and gestures; an undo or redo that would leave a result behind is refused.

use super::super::*;
use crate::commands;
use crate::history::Kind;
use crate::ids::LayerId;
use crate::shapes::linked::{self, Feature};
use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use crate::shapes::{new_poly, new_rect, LinkedOffset, OffsetSide};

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
        .map(|l| l.pts.to_vec())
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
            offset_mm: [0.0; 2],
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

    // the fill is anchored to its boundary: every frame its tiles move along (as many as before, somewhere else)
    let mut counts = vec![outlines(&before, 1).len()];
    for _ in 0..4 {
        let frame = commands::drag_selection(&mut doc, &source, 1.7, 0.9).unwrap();
        assert!(frame.changed.drawing);
        let mut fresh = doc.data().clone();
        linked::refresh(&mut fresh);
        assert_eq!(fresh, *doc.data(), "each frame leaves the fill up to date");
        counts.push(outlines(doc.data(), 1).len());
    }
    assert!(counts.iter().all(|n| *n == counts[0]), "{counts:?}");
    assert_ne!(outlines(doc.data(), 1), outlines(&before, 1));
    assert_eq!(
        doc.history().undo_len(),
        1,
        "no step while the drag is open"
    );
    doc.end_continuous();
    assert_eq!(doc.history().undo_len(), 2);
    assert_eq!(
        doc.history().undo_label(1),
        "Move rectangle",
        "named after the drag, not after what the fill did"
    );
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

/// `d` with the id counters and the view choices of `like`: history never lowers the former and never restores the
/// latter, so states that undo and redo reach are compared without them.
fn like(d: &ProjectData, like: &ProjectData) -> ProjectData {
    let mut d = with_counter(d, like);
    d.oid = like.oid;
    d.act = like.act;
    d.hidden_ops.clone_from(&like.hidden_ops);
    d
}

/// A project with an "Islands" layer and one rectangle made a linked inlay: the document, the plug's group, the
/// pocket operation and the layer.
fn inlay_doc() -> (Document, i64, crate::ids::OperationId, LayerId) {
    let mut file = shapes::blank_project();
    let islands = file.data.add_layer("Islands");
    let mut outline = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
    outline.id = crate::ids::fresh(&mut file.data);
    let outline_id = outline.id;
    file.data.loops.push(outline);
    let mut doc = Document::new(file, String::new());
    let plug = commands::linked::add_inlay(&mut doc, &[outline_id].into(), None)
        .unwrap()
        .value
        .unwrap();
    let (group, _) = linked::selected(doc.data(), &plug).unwrap();
    let pocket = doc.data().ops[0].id;
    (doc, group, pocket, islands)
}

fn island(islands: LayerId) -> LoopData {
    let mut island = new_rect([15.0, 15.0], [20.0, 20.0], 0.0, None);
    island.lay = Some(islands);
    island
}

fn cut_layers(doc: &mut Document, pocket: crate::ids::OperationId, layers: Vec<LayerId>) {
    commands::edit_operation(doc, None, pocket, false, |o| o.p.layers.clone_from(&layers)).unwrap();
}

/// Every linked result follows its sources: refreshing changes nothing.
fn settled(d: &ProjectData) -> bool {
    fixed(d) && linked::check_cutting(d).is_ok()
}

/// Refreshing changes nothing (an invalid feature keeps its last outlines, and that is stable too).
fn fixed(d: &ProjectData) -> bool {
    let mut fresh = d.clone();
    linked::refresh(&mut fresh);
    fresh == *d
}

/// Undoes (or redoes) everything through the Edit menu and returns how many steps that took.
fn all_steps(doc: &mut Document, undo: bool) -> usize {
    let mut n = 0;
    while (if undo {
        doc.undo(Scope::All)
    } else {
        doc.redo(Scope::All)
    })
    .is_some()
    {
        assert!(settled(doc.data()), "after step {n}");
        n += 1;
    }
    n
}

#[test]
fn a_scoped_undo_that_would_strand_a_linked_result_is_refused() {
    let (mut doc, group, pocket, islands) = inlay_doc();
    // the pocket cuts the islands layer, an island comes and goes, and the pocket lets the layer go again
    cut_layers(&mut doc, pocket, vec![islands]);
    let island_id = commands::add_shapes(&mut doc, None, vec![island(islands)])
        .unwrap()
        .value[0];
    assert_eq!(outlines(doc.data(), group).len(), 2);
    commands::delete_selection(&mut doc, &[island_id].into()).unwrap();
    assert_eq!(outlines(doc.data(), group).len(), 1);
    cut_layers(&mut doc, pocket, vec![]);
    assert_eq!(
        doc.history().undo_kinds()[1..],
        [Kind::Project, Kind::Drawing, Kind::Drawing, Kind::Project]
    );
    let done = doc.data().clone();
    let version = doc.edit_ver();

    // the toolbar would bring the island and its plug outline back under a pocket that no longer cuts the layer: the
    // plug would have to drop the outline again, and the steps below still name it
    assert!(!doc.history().blocked(Scope::Drawing, true));
    assert_eq!(
        doc.step_refusal(Scope::Drawing, true),
        Some(StepRefusal::Linked)
    );
    assert!(doc.undo(Scope::Drawing).is_none());
    assert_eq!(*doc.data(), done);
    assert_eq!(doc.edit_ver(), version);
    assert_eq!((doc.history().undo_len(), doc.history().redo_len()), (5, 0));

    // the Edit menu takes every step in order, and back
    assert_eq!(doc.step_refusal(Scope::All, true), None);
    assert_eq!(all_steps(&mut doc, true), 5);
    assert!(doc.data().groups.is_empty() && doc.data().ops.is_empty());
    assert_eq!(all_steps(&mut doc, false), 5);
    assert_eq!(*doc.data(), like(&done, doc.data()));

    // redo has the same rule: with everything undone, the toolbar may put the island back only once the pocket cuts
    // its layer again
    assert_eq!(all_steps(&mut doc, true), 5);
    assert!(doc.redo(Scope::All).is_some(), "the inlay");
    assert_eq!(
        doc.step_refusal(Scope::Drawing, false),
        Some(StepRefusal::Linked)
    );
    assert!(doc.redo(Scope::Drawing).is_none());
    assert_eq!(all_steps(&mut doc, false), 4);
    assert_eq!(*doc.data(), like(&done, doc.data()));
}

#[test]
fn a_scoped_undo_is_refused_when_the_edit_menu_could_not_take_the_skipped_steps_back_after_it() {
    let (mut doc, group, pocket, islands) = inlay_doc();
    // an island comes and goes while the pocket does not cut its layer; then the pocket takes the layer and lets it go
    let island_id = commands::add_shapes(&mut doc, None, vec![island(islands)])
        .unwrap()
        .value[0];
    commands::delete_selection(&mut doc, &[island_id].into()).unwrap();
    cut_layers(&mut doc, pocket, vec![islands]);
    cut_layers(&mut doc, pocket, vec![]);
    assert_eq!(outlines(doc.data(), group).len(), 1);
    assert_eq!(
        doc.history().undo_kinds()[1..],
        [Kind::Drawing, Kind::Drawing, Kind::Project, Kind::Project]
    );
    let done = doc.data().clone();

    // bringing the island back leaves the plug as it is (the pocket does not cut the layer now), but the next undo from
    // the Edit menu would make the pocket cut a layer with an island the plug has no outline for
    assert_eq!(
        doc.step_refusal(Scope::Drawing, true),
        Some(StepRefusal::Linked)
    );
    assert!(doc.undo(Scope::Drawing).is_none());
    assert_eq!(*doc.data(), done);
    assert_eq!(all_steps(&mut doc, true), 5);
    assert_eq!(all_steps(&mut doc, false), 5);
    assert_eq!(*doc.data(), like(&done, doc.data()));
}

#[test]
fn a_redo_onto_a_drawing_that_changed_is_refused_when_a_linked_result_would_fall_behind() {
    let (mut doc, group, pocket, islands) = inlay_doc();
    cut_layers(&mut doc, pocket, vec![islands]);
    assert!(doc.undo(Scope::All).is_some());
    // a new drawing step keeps the redo of the layer choice, which it does not touch
    commands::add_shapes(&mut doc, None, vec![island(islands)]).unwrap();
    assert_eq!((doc.history().undo_len(), doc.history().redo_len()), (2, 1));
    assert_eq!(outlines(doc.data(), group).len(), 1);
    let before = doc.data().clone();

    // redoing it now would make the pocket cut the new island, which the recorded step knows nothing of
    assert_eq!(
        doc.step_refusal(Scope::All, false),
        Some(StepRefusal::Linked)
    );
    assert!(doc.redo(Scope::All).is_none());
    assert_eq!(*doc.data(), before);
    assert_eq!((doc.history().undo_len(), doc.history().redo_len()), (2, 1));

    // the same choice made anew is an ordinary step, and the plug follows
    cut_layers(&mut doc, pocket, vec![islands]);
    assert_eq!(outlines(doc.data(), group).len(), 2);
    assert!(settled(doc.data()));
    assert_eq!(all_steps(&mut doc, true), 3);
    assert_eq!(all_steps(&mut doc, false), 3);
    assert_eq!(outlines(doc.data(), group).len(), 2);
}

#[test]
fn a_step_that_brings_a_linked_feature_back_is_checked_too() {
    let mut file = shapes::blank_project();
    let islands = file.data.add_layer("Islands");
    let mut outline = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
    outline.id = crate::ids::fresh(&mut file.data);
    let mut inner = island(islands);
    inner.id = crate::ids::fresh(&mut file.data);
    let outline_id = outline.id;
    file.data.loops.extend([outline, inner]);
    let mut doc = Document::new(file, String::new());
    let source: Selection = [outline_id].into();
    doc.set_selection(source.clone());
    let plug = commands::linked::add_inlay(&mut doc, &source, None)
        .unwrap()
        .value
        .unwrap();
    let pocket = doc.data().ops[0].id;

    // the selection is part of the step
    assert_eq!(doc.selection(), &plug);
    assert!(doc.undo(Scope::All).is_some());
    assert_eq!(doc.selection(), &source);
    assert!(doc.redo(Scope::All).is_some());
    assert_eq!(doc.selection(), &plug);

    // the plug is deleted (no linked feature is left), then the pocket takes the island's layer
    commands::delete_selection(&mut doc, &plug).unwrap();
    assert!(!linked::any(doc.data()));
    cut_layers(&mut doc, pocket, vec![islands]);
    let done = doc.data().clone();

    // the toolbar would bring back a plug that knows nothing of the island
    assert_eq!(
        doc.step_refusal(Scope::Drawing, true),
        Some(StepRefusal::Linked)
    );
    assert!(doc.undo(Scope::Drawing).is_none());
    assert_eq!(*doc.data(), done);
    assert_eq!(all_steps(&mut doc, true), 3);
    assert_eq!(all_steps(&mut doc, false), 3);
    assert_eq!(*doc.data(), like(&done, doc.data()));
}

/// Two 20 mm squares joined by a neck `neck` mm wide.
fn dumbbell(neck: f64) -> LoopData {
    let (lo, hi) = (10.0 - neck / 2.0, 10.0 + neck / 2.0);
    let corners = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, lo],
        [30.0, lo],
        [30.0, 0.0],
        [50.0, 0.0],
        [50.0, 20.0],
        [30.0, 20.0],
        [30.0, hi],
        [20.0, hi],
        [20.0, 20.0],
        [0.0, 20.0],
    ];
    new_poly(&corners, true, None).unwrap()
}

/// An unrelated edit and its undo from the Edit menu: the state the edit before it left must be one undo may return to.
fn edit_and_undo(doc: &mut Document, other: ObjectId) {
    assert!(fixed(doc.data()));
    let before = doc.data().clone();
    commands::translate_selection(doc, &[other].into(), 1.0, 0.0).unwrap();
    assert_eq!(doc.step_refusal(Scope::All, true), None);
    assert!(doc.undo(Scope::All).is_some());
    assert_eq!(*doc.data(), like(&before, doc.data()));
}

#[test]
fn an_inlay_of_a_linked_result_is_settled_by_the_edit_that_changes_that_result() {
    // the inlay of a linked offset: narrowing the neck splits the inset in two, and the inlay's sources follow at once
    // (they used to follow one refresh late, so the next edit's undo led to a state no edit had left)
    let mut file = shapes::blank_project();
    let mut bell = dumbbell(6.0);
    bell.id = crate::ids::fresh(&mut file.data);
    let mut other = new_rect([0.0, 40.0], [20.0, 60.0], 0.0, None);
    other.id = crate::ids::fresh(&mut file.data);
    let other_id = other.id;
    file.data.loops.extend([bell.clone(), other]);
    let mut doc = Document::new(file, String::new());
    let inset = Feature::Offset {
        offset: LinkedOffset {
            source: bell.id,
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    let inset = commands::linked::put(&mut doc, None, inset, None)
        .unwrap()
        .value
        .unwrap();
    let (inset_group, _) = linked::selected(doc.data(), &inset).unwrap();
    let plug = commands::linked::add_inlay(&mut doc, &inset, None)
        .unwrap()
        .value
        .unwrap();
    let (plug_group, _) = linked::selected(doc.data(), &plug).unwrap();
    let mut narrow = bell.clone();
    narrow.pts = dumbbell(2.0).pts;
    commands::drawing::replace_shape(&mut doc, narrow).unwrap();
    assert_eq!(outlines(doc.data(), inset_group).len(), 2);
    // an inlay follows single outlines only: it keeps its plug and is refused at generation, and that state is stable
    assert_eq!(outlines(doc.data(), plug_group).len(), 1);
    assert!(linked::check_cutting(doc.data()).is_err());
    edit_and_undo(&mut doc, other_id);
    while doc.undo(Scope::All).is_some() {
        assert!(fixed(doc.data()));
    }
    assert_eq!(doc.history().undo_len(), 0);

    // a tile fill on a layer the inlay pocket cuts: the tiles move with the boundary, so the pocket's plug follows them
    let (mut doc, _, pocket, islands) = inlay_doc();
    let boundary = new_rect([60.0, 10.0], [110.0, 50.0], 0.0, None);
    let boundary = commands::add_shapes(&mut doc, None, vec![boundary])
        .unwrap()
        .value[0];
    let other = doc.data().loops[0].id;
    cut_layers(&mut doc, pocket, vec![islands]);
    let tiles = commands::linked::put(&mut doc, None, tile_fill(boundary), Some(islands))
        .unwrap()
        .value
        .unwrap();
    let (tile_group, _) = linked::selected(doc.data(), &tiles).unwrap();
    let placed = outlines(doc.data(), tile_group);
    for _ in 0..8 {
        commands::translate_selection(&mut doc, &[boundary].into(), 1.7, 0.9).unwrap();
        assert_eq!(outlines(doc.data(), tile_group).len(), tiles.len());
        edit_and_undo(&mut doc, other);
    }
    assert_ne!(outlines(doc.data(), tile_group), placed);
    while doc.undo(Scope::All).is_some() {
        assert!(fixed(doc.data()));
    }
    assert_eq!(doc.history().undo_len(), 0);
}

fn free_islands(d: &ProjectData, islands: LayerId) -> Vec<ObjectId> {
    d.loops
        .iter()
        .filter(|l| l.lay == Some(islands) && l.grp.is_none())
        .map(|l| l.id)
        .collect()
}

/// One undo or redo of the walk: a step that is not taken changes nothing and is either absent or refused with a
/// reason; a step that is taken goes back and forth exactly.
fn walk_step(doc: &mut Document, scope: Scope, undo: bool, log: &[String]) {
    let step = |doc: &mut Document, undo: bool| {
        if undo {
            doc.undo(scope)
        } else {
            doc.redo(scope)
        }
    };
    let before = doc.data().clone();
    let kinds = if undo {
        doc.history().undo_kinds()
    } else {
        doc.history().redo_kinds()
    };
    let waiting = kinds
        .iter()
        .any(|k| scope == Scope::All || *k != Kind::Project);
    let refused = doc.step_refused(scope, undo);
    if step(doc, undo).is_none() {
        assert_eq!(*doc.data(), before, "{log:?}");
        assert!(
            !waiting || refused,
            "a step that silently does nothing: {log:?}"
        );
        return;
    }
    assert!(!refused, "{log:?}");
    let after = doc.data().clone();
    assert!(step(doc, !undo).is_some(), "{log:?}");
    assert_eq!(*doc.data(), like(&before, doc.data()), "{log:?}");
    assert!(step(doc, undo).is_some(), "{log:?}");
    assert_eq!(*doc.data(), like(&after, doc.data()), "{log:?}");
}

/// Moves, drags (ended and cancelled), islands that come and go, the pocket's layer choice, and undo and redo from the Edit
/// menu and the toolbar, on a project with a linked inlay, tile fill and offset.
fn walk(seed: u64, steps: usize) {
    let mut file = shapes::blank_project();
    let islands = file.data.add_layer("Islands");
    let mut ids = vec![];
    for (a, b) in [
        ([10.0, 10.0], [40.0, 30.0]),
        ([60.0, 10.0], [110.0, 50.0]),
        ([10.0, 60.0], [50.0, 90.0]),
    ] {
        let mut outline = new_rect(a, b, 0.0, None);
        outline.id = crate::ids::fresh(&mut file.data);
        ids.push(outline.id);
        file.data.loops.push(outline);
    }
    let mut doc = Document::new(file, String::new());
    let offset = Feature::Offset {
        offset: LinkedOffset {
            source: ids[2],
            distance_mm: 2.0,
            side: OffsetSide::Inside,
        },
    };
    commands::linked::add_inlay(&mut doc, &[ids[0]].into(), None).unwrap();
    commands::linked::put(&mut doc, None, tile_fill(ids[1]), None).unwrap();
    commands::linked::put(&mut doc, None, offset, None).unwrap();
    let pocket = doc.data().ops[0].id;

    let mut state = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    let mut next = |n: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % n
    };
    let mut log: Vec<String> = vec![];
    for _ in 0..steps {
        let action = next(12);
        log.push(format!("{action}"));
        match action {
            0..=2 => {
                let (dx, dy) = (next(7) as f64 - 3.0, next(5) as f64 - 2.0);
                commands::translate_selection(&mut doc, &[ids[action]].into(), dx, dy).unwrap();
            }
            3 => {
                for _ in 0..=next(4) {
                    commands::drag_selection(&mut doc, &[ids[1]].into(), 1.3, -0.7).unwrap();
                }
                if next(3) == 0 {
                    doc.cancel_continuous();
                } else {
                    doc.end_continuous();
                }
            }
            4 => {
                if let Some(op) = doc.data().ops.iter().find(|o| o.id == pocket) {
                    let layers = if op.p.layers.is_empty() {
                        vec![islands]
                    } else {
                        vec![]
                    };
                    cut_layers(&mut doc, pocket, layers);
                }
            }
            5 => {
                if free_islands(doc.data(), islands).len() < 3 {
                    let mut new = island(islands);
                    shapes::translate(&mut new, next(3) as f64 * 6.0, 0.0);
                    commands::add_shapes(&mut doc, None, vec![new]).unwrap();
                }
            }
            6 => {
                let free = free_islands(doc.data(), islands);
                if !free.is_empty() {
                    let id = free[next(free.len())];
                    commands::delete_selection(&mut doc, &[id].into()).unwrap();
                }
            }
            7 => walk_step(&mut doc, Scope::All, true, &log),
            8 => walk_step(&mut doc, Scope::All, false, &log),
            9 => walk_step(&mut doc, Scope::Drawing, true, &log),
            10 => walk_step(&mut doc, Scope::Drawing, false, &log),
            _ => {}
        }
        assert!(settled(doc.data()), "seed {seed}: {log:?}");
    }
    // whatever happened, the Edit menu takes everything back
    all_steps(&mut doc, true);
    assert_eq!(doc.history().undo_len(), 0, "seed {seed}: {log:?}");
}

#[test]
fn a_random_walk_with_scoped_steps_keeps_every_result_settled_and_the_history_whole() {
    for seed in 0..24 {
        walk(seed, 100);
    }
}

/// An outline that was broken at a corner is closed again by *Join paths*: the corner is the node the path began at, and round again.
#[test]
fn a_fillet_keeps_the_corner_where_a_path_is_closed() {
    let mut file = shapes::blank_project();
    let mut l = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
    l.lift_native().expect("a curve");
    l.id = crate::ids::fresh(&mut file.data);
    let id = l.id;
    file.data.loops.push(l);
    let mut doc = Document::new(file, String::new());
    let fillet = Feature::Fillet {
        source: id,
        radius_mm: 3.0,
        corners: Some([1, 3].into()),
    };
    let made = commands::linked::put(&mut doc, None, fillet, None).unwrap();
    assert_eq!(made.value.map(|_| ()), Ok(()));
    commands::curves::break_at_node(&mut doc, id, 0).unwrap();
    doc.take_follow_note();
    doc.set_selection([id].into_iter().collect());
    commands::join::join_paths(&mut doc).unwrap();
    assert_eq!(doc.take_follow_note(), None);
    let made = doc.data().loops.iter().find(|l| l.id != id).unwrap();
    assert!(made.closed());
    let sharp = |p: [f64; 2]| shapes::points(made).contains(&p);
    let sharp = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]].map(sharp);
    assert_eq!(sharp, [false, true, false, true]);
}

/// An outline that replaces another has the same numbers for other nodes: the picked corners of its fillet are gone, and the document
/// says so rather than round others.
#[test]
fn a_fillet_lets_go_of_the_corners_of_an_outline_that_was_replaced() {
    let mut file = shapes::blank_project();
    let mut l = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
    l.id = crate::ids::fresh(&mut file.data);
    let id = l.id;
    file.data.loops.push(l.clone());
    let mut doc = Document::new(file, String::new());
    let fillet = Feature::Fillet {
        source: id,
        radius_mm: 3.0,
        corners: Some([2].into()),
    };
    let made = commands::linked::put(&mut doc, None, fillet, None).unwrap();
    assert!(made.value.is_ok());
    doc.take_follow_note();
    let drawn = |from: usize| {
        let v = [[0.0, 0.0], [70.0, 5.0], [60.0, 50.0], [-10.0, 30.0]];
        let v: Vec<_> = (0..4).map(|k| v[(k + from) % 4]).collect();
        shapes::new_poly(&v, true, None).expect("a shape").pts
    };
    // moved nodes are the same nodes
    let mut moved = l.clone();
    moved.rc = None;
    moved.pts.edited(drawn(0).to_vec(), (0..4).map(|k| (k, k)));
    commands::drawing::replace_shape(&mut doc, moved).unwrap();
    assert_eq!(doc.data().groups.len(), 1);
    assert_eq!(doc.take_follow_note(), None);
    doc.undo(Scope::All);
    let anew = LoopData {
        rc: None,
        pts: drawn(1),
        ..l
    };
    commands::drawing::replace_shape(&mut doc, anew).unwrap();
    assert!(doc.data().groups.iter().all(|g| g.linked.is_none()));
    let note = doc.take_follow_note().expect("a note");
    assert!(note.contains("Linked Fillet"), "{note}");
}
