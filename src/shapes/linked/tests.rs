use super::*;
use crate::document::Document;
use crate::history::Scope;
use crate::shapes::{self, blank_project, new_rect, OffsetSide};

/// One scripted step on a working copy (`commands::scripted::run`), as a test builds a project: the value `f` returns.
fn edit<R>(doc: &mut Document, f: impl FnOnce(&mut ProjectData) -> R) -> R {
    crate::commands::scripted::run(doc, None, f)
        .expect("a valid batch")
        .value
}

#[test]
fn saved_feature_chain_updates_in_one_undo_step_and_refuses_a_lost_source() {
    let mut file = blank_project();
    let source_id = crate::ids::fresh(&mut file.data);
    let mut source = new_rect([0.0, 0.0], [60.0, 40.0], 0.0, None);
    source.id = source_id;
    file.data.loops.push(source);
    let mut doc = Document::new(file, String::new());
    let fillet = edit(&mut doc, |d| {
        put(
            d,
            None,
            Feature::Fillet {
                source: source_id,
                radius_mm: 6.0,
                corners: None,
            },
            None,
        )
    })
    .unwrap();
    let fillet_id = *fillet.first().unwrap();
    let offset = edit(&mut doc, |d| {
        put(
            d,
            None,
            Feature::Offset {
                offset: LinkedOffset {
                    source: fillet_id,
                    distance_mm: 2.0,
                    side: OffsetSide::Inside,
                },
            },
            None,
        )
    })
    .unwrap();
    let id = *offset.first().unwrap();
    edit(&mut doc, |d| {
        shapes::add_operation(d, &offset, crate::opkind::OpKind::Pocket)
    });
    let result = |d: &ProjectData| d.loops.iter().find(|l| l.id == id).unwrap().clone();
    let before = result(doc.data());
    edit(&mut doc, |d| shapes::translate(&mut d.loops[0], 5.0, 0.0));
    let after = result(doc.data());
    assert_ne!(before.pts, after.pts);
    assert_eq!(before.ops, after.ops);
    assert!(check_cutting(doc.data()).is_ok());
    let saved = serde_json::to_string(doc.file()).unwrap();
    assert_eq!(crate::load_project(&saved).unwrap().data, *doc.data());
    doc.undo(Scope::All).unwrap();
    assert_eq!(result(doc.data()), before);

    edit(&mut doc, |d| {
        shapes::delete_shapes(d, &[source_id].into_iter().collect());
    });
    assert_eq!(result(doc.data()), before);
    assert!(check_cutting(doc.data())
        .unwrap_err()
        .contains("Linked Offset"));
    assert!(crate::sheets::generate(doc.data(), crate::Units::Metric).is_err());
}

#[test]
fn inlay_keeps_the_plug_center_on_its_sheet_and_applies_gap_in_cam_only() {
    let mut file = blank_project();
    let data = &mut file.data;
    let mut boundary = new_rect([10.0, 10.0], [40.0, 30.0], 0.0, None);
    let mut island = new_rect([15.0, 16.0], [20.0, 22.0], 0.0, None);
    boundary.id = crate::ids::fresh(data);
    island.id = crate::ids::fresh(data);
    let sources = [boundary.id, island.id].into_iter().collect();
    data.loops.extend([boundary, island]);
    let mut doc = Document::new(file, String::new());
    let output = edit(&mut doc, |d| add_inlay(d, &sources, None)).unwrap();
    let (group, _) = selected(doc.data(), &output).unwrap();
    let before: Vec<_> = members(doc.data(), group).map(LoopData::path).collect();
    assert_eq!(before.len(), 2);
    assert!(before.iter().any(|ring| crate::clip::area(ring) < 0.0));
    edit(&mut doc, |d| {
        d.ops[1].p.fit = Some(0.2);
        let one = &mut d.loops[1];
        super::super::translate(one, 3.0, 0.0);
    });
    let after: Vec<_> = members(doc.data(), group).map(LoopData::path).collect();
    assert_ne!(before, after);
    assert_eq!(before[0], after[0]);
    edit(&mut doc, |d| d.ops[1].p.fit = Some(0.25));
    assert_eq!(
        after,
        members(doc.data(), group)
            .map(LoopData::path)
            .collect::<Vec<_>>()
    );

    let jobs = crate::sheets::prepare(doc.data()).unwrap();
    assert_eq!(jobs.len(), 2);
    assert_eq!(jobs[0].data.loops.len(), 2);
    assert_eq!(jobs[1].data.loops.len(), 2);
    let [x0, y0, x1, y1] = super::super::bbox_many(jobs[1].data.loops.iter()).unwrap();
    assert_eq!([(x0 + x1) / 2.0, (y0 + y1) / 2.0], [100.0, 75.0]);
}

#[test]
fn importing_does_not_assign_a_missing_source_id_to_legacy_geometry() {
    let mut file = blank_project();
    let data = &mut file.data;
    let mut source = new_rect([0.0, 0.0], [30.0, 30.0], 0.0, None);
    source.id = ObjectId::from_wire(2);
    data.loops.push(source);
    let result = put(
        data,
        None,
        Feature::Offset {
            offset: LinkedOffset {
                source: ObjectId::from_wire(2),
                distance_mm: 2.0,
                side: OffsetSide::Inside,
            },
        },
        None,
    )
    .unwrap();
    shapes::add_operation(data, &result, crate::opkind::OpKind::Pocket);
    // Keep a saved output with ID 2 and point its link at the missing ID 3.
    // On import, a shape without an ID used to receive 3 and become the new source.
    let Feature::Offset { offset } = data.groups[0].linked.as_mut().unwrap() else {
        panic!()
    };
    offset.source = ObjectId::from_wire(3);
    data.loops.remove(0);
    data.loops[0].id = ObjectId::from_wire(2);
    data.loops
        .push(new_rect([10.0, 10.0], [50.0, 50.0], 0.0, None));
    data.sid = 0;
    let json = serde_json::to_string(&file).unwrap();
    let loaded = crate::load_project(&json).unwrap();
    assert_ne!(loaded.data.loops[1].id, ObjectId::from_wire(3));
    assert!(check_cutting(&loaded.data).is_err());
}

fn doc_with(rects: &[([f64; 2], [f64; 2])]) -> (Document, Vec<ObjectId>) {
    let mut file = blank_project();
    let mut ids = vec![];
    for &(a, b) in rects {
        let mut outline = new_rect(a, b, 0.0, None);
        outline.id = crate::ids::fresh(&mut file.data);
        ids.push(outline.id);
        file.data.loops.push(outline);
    }
    (Document::new(file, String::new()), ids)
}

fn wire(ids: &[ObjectId]) -> Selection {
    ids.iter().copied().collect()
}

fn bounds(d: &ProjectData, group: i64) -> [f64; 4] {
    super::super::bbox_many(members(d, group)).unwrap()
}

#[test]
fn a_linked_plug_off_its_sheet_goes_beside_the_pocket_and_back_on_is_centred() {
    let (mut doc, ids) = doc_with(&[([10.0, 10.0], [40.0, 30.0])]);
    let output = edit(&mut doc, |d| add_inlay(d, &wire(&ids), None)).unwrap();
    let (group, _) = selected(doc.data(), &output).unwrap();
    let (pocket, plug) = (doc.data().ops[0].id, doc.data().ops[1].id);
    edit(&mut doc, |d| {
        shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::BesidePocket).unwrap()
    });
    // as an unlinked plug: mirrored 10 mm to the right of the pocket, on the pocket's sheet; the plug's went with it
    assert_eq!(bounds(doc.data(), group), [50.0, 10.0, 80.0, 30.0]);
    assert!(doc.data().ops[1].p.sheet.is_none());
    assert!(doc.data().sheets.is_empty());
    let generated = crate::sheets::generate(doc.data(), crate::Units::Metric).unwrap();
    assert!(generated[0]
        .out
        .notes
        .iter()
        .all(|n| n.code != crate::toolpath::NoteCode::OutsideStock));

    let mut board = crate::sheets::plug_stock(&doc.data().stock);
    (board.w, board.h) = (90.0, 70.0);
    edit(&mut doc, |d| {
        shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::New(board)).unwrap()
    });
    let [x0, y0, x1, y1] = bounds(doc.data(), group);
    let on = &doc.data().sheets[0];
    assert_eq!(
        [(x0 + x1) / 2.0, (y0 + y1) / 2.0],
        [on.x + 45.0, on.y + 35.0]
    );
    assert!(check_cutting(doc.data()).is_ok());
}

#[test]
fn a_linked_plug_follows_islands_added_to_and_removed_from_its_pocket() {
    let (mut doc, ids) = doc_with(&[([10.0, 10.0], [40.0, 30.0])]);
    let output = edit(&mut doc, |d| add_inlay(d, &wire(&ids), None)).unwrap();
    let (group, _) = selected(doc.data(), &output).unwrap();
    let pocket = doc.data().ops[0].id;
    let island = edit(&mut doc, |d| {
        let mut island = new_rect([15.0, 15.0], [20.0, 20.0], 0.0, Some(pocket));
        island.id = crate::ids::fresh(d);
        let id = island.id;
        d.loops.push(island);
        id
    });
    assert_eq!(members(doc.data(), group).count(), 2);
    let Some(Feature::InlayPlug { sources, .. }) = &doc.data().groups[0].linked else {
        panic!("the inlay is kept");
    };
    assert_eq!(sources, &vec![ids[0], island]);
    assert!(check_cutting(doc.data()).is_ok());

    // a pocket that cuts a whole layer does not take its own plug (on the same layer) for an island
    edit(&mut doc, |d| {
        d.ops[0].p.layers = vec![crate::ids::LayerId::FIRST];
    });
    assert_eq!(members(doc.data(), group).count(), 2);
    assert!(check_cutting(doc.data()).is_ok());
    // and the job does not pocket the plug's outlines either: as it is cut, the plug belongs to the plug operation only
    let pocket = doc.data().ops[0].id;
    let cut = crate::expand::cutting(doc.data());
    let plug: Vec<_> = cut.loops.iter().filter(|l| l.grp == Some(group)).collect();
    assert_eq!(plug.len(), 2);
    assert!(plug.iter().all(|l| !l.uses_operation(pocket)), "{plug:?}");
    assert!(cut
        .loops
        .iter()
        .filter(|l| l.grp != Some(group))
        .all(|l| l.uses_operation(pocket)));
    edit(&mut doc, |d| {
        d.ops[0].p.layers.clear();
        shapes::delete_shapes(d, &wire(&[island]));
    });
    assert_eq!(members(doc.data(), group).count(), 1);
    assert!(check_cutting(doc.data()).is_ok());
}

#[test]
fn a_linked_result_changes_only_with_its_sources() {
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [60.0, 40.0])]);
    let output = edit(&mut doc, |d| {
        put(
            d,
            None,
            Feature::Offset {
                offset: LinkedOffset {
                    source: ids[0],
                    distance_mm: 2.0,
                    side: OffsetSide::Inside,
                },
            },
            None,
        )
    })
    .unwrap();
    let d = doc.data();
    let result = d.loops.iter().find(|l| output.contains(&l.id)).unwrap();
    assert!(crate::why::editable(d, &output).is_some());
    assert!(crate::why::reshape(d, result).is_some());
    assert!(crate::why::reshape(d, &d.loops[0]).is_none());
    doc.set_selection(output.clone());
    assert!(doc.sel_locked());

    let mut both = output.clone();
    both.insert(ids[0]);
    assert!(crate::why::editable(doc.data(), &both).is_none());
    doc.set_selection(both.clone());
    assert!(!doc.sel_locked());
    let before = bounds(doc.data(), 1);
    edit(&mut doc, |d| {
        crate::parts::translate_selection(d, &both, 5.0, 0.0)
    });
    let after = bounds(doc.data(), 1);
    assert_eq!(
        after,
        [before[0] + 5.0, before[1], before[2] + 5.0, before[3]]
    );
}

#[test]
fn refresh_skips_an_unchanged_fill_but_never_keeps_a_stale_one() {
    use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [60.0, 40.0]), ([80.0, 0.0], [90.0, 10.0])]);
    let fill = TileFill {
        boundary: ids[0],
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Diamond,
            size_mm: 6.0,
            coverage: 0.8,
        },
        offset_mm: [0.0; 2],
        rotation_deg: 0.0,
        edges: EdgeTreatment::Trim { min_area_mm2: 0.0 },
    };
    edit(&mut doc, |d| {
        put(d, None, Feature::Tile { fill: fill.clone() }, None)
    })
    .unwrap();
    let outlines = |d: &ProjectData| members(d, 1).map(LoopData::path).collect::<Vec<_>>();
    let expected = fill.resolve(doc.data()).unwrap();
    assert_eq!(outlines(doc.data()), expected);
    // an unrelated edit leaves the fill as it is
    edit(&mut doc, |d| shapes::translate(&mut d.loops[1], 1.0, 0.0));
    assert_eq!(outlines(doc.data()), expected);
    // a result changed behind the feature's back is put back, although its inputs did not change
    edit(&mut doc, |d| {
        let l = d.loops.iter_mut().find(|l| l.grp == Some(1)).unwrap();
        shapes::translate(l, 1.0, 0.0);
    });
    assert_eq!(outlines(doc.data()), expected);
    // the boundary changes: so does the fill; undo brings both back
    edit(&mut doc, |d| shapes::translate(&mut d.loops[0], 3.0, 0.0));
    assert_eq!(outlines(doc.data()), fill.resolve(doc.data()).unwrap());
    assert_ne!(outlines(doc.data()), expected);
    doc.undo(Scope::All).unwrap();
    assert_eq!(outlines(doc.data()), expected);
}

#[test]
fn a_plug_beside_its_pocket_moves_with_it() {
    let (mut doc, ids) = doc_with(&[([10.0, 10.0], [40.0, 30.0])]);
    let output = edit(&mut doc, |d| add_inlay(d, &wire(&ids), None)).unwrap();
    let (group, _) = selected(doc.data(), &output).unwrap();
    let (pocket, plug) = (doc.data().ops[0].id, doc.data().ops[1].id);
    edit(&mut doc, |d| {
        shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::BesidePocket).unwrap()
    });
    let mut both = output.clone();
    both.insert(ids[0]);
    assert!(crate::why::editable(doc.data(), &both).is_none());
    edit(&mut doc, |d| {
        crate::parts::translate_selection(d, &both, 5.0, 2.0)
    });
    // the plug keeps its place beside the pocket: 10 mm to its right
    assert_eq!(bounds(doc.data(), group), [55.0, 12.0, 85.0, 32.0]);
    // on a sheet it stays in its place there wherever the pocket goes
    let board = crate::sheets::plug_stock(&doc.data().stock);
    edit(&mut doc, |d| {
        shapes::put_plug_on_sheet(d, pocket, plug, &crate::sheets::PlugPlace::New(board)).unwrap()
    });
    let on_sheet = bounds(doc.data(), group);
    edit(&mut doc, |d| {
        crate::parts::translate_selection(d, &both, 5.0, 0.0)
    });
    assert_eq!(bounds(doc.data(), group), on_sheet);
}

#[test]
fn a_linked_result_is_one_unit_and_moves_with_its_selected_sources() {
    use crate::selection::{join_linked, unit_of};
    use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [40.0, 40.0]), ([60.0, 0.0], [70.0, 10.0])]);
    let fill = TileFill {
        boundary: ids[0],
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Square,
            size_mm: 10.0,
            coverage: 0.5,
        },
        offset_mm: [0.0; 2],
        rotation_deg: 0.0,
        edges: EdgeTreatment::WholeShapes,
    };
    let tiles = edit(&mut doc, |d| put(d, None, Feature::Tile { fill }, None)).unwrap();
    assert!(tiles.len() > 1);
    let first = *tiles.first().unwrap();
    // a click on one tile takes the whole fill
    assert_eq!(
        unit_of(doc.data(), &[first]),
        tiles.iter().copied().collect::<Vec<_>>()
    );
    let tiles: Vec<ObjectId> = tiles.into_iter().collect();
    let units = vec![vec![ids[0]], tiles.clone(), vec![ids[1]]];
    let joined = join_linked(doc.data(), units);
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0].len(), tiles.len() + 1);
    assert_eq!(joined[1], vec![ids[1]]);
    // without its source in the selection, the fill stays a unit of its own
    assert_eq!(
        join_linked(doc.data(), vec![tiles.clone(), vec![ids[1]]]).len(),
        2
    );
}

/// The points of the one result of group `group`, sorted, so two outlines compare whatever their start or direction.
fn result_points(d: &ProjectData, group: i64) -> Vec<[i64; 2]> {
    let mut v: Vec<[i64; 2]> = members(d, group)
        .flat_map(|l| l.pts.chunks_exact(2).map(|c| [c[0], c[1]]))
        .collect();
    v.sort_unstable();
    v
}

#[test]
fn a_fillet_on_picked_corners_keeps_those_corners_when_its_source_is_mirrored() {
    // regression: the corners were kept by their place in the list of points, and a mirror lists a closed outline's points the
    // other way round without changing their count, so the fillet moved to other corners with no message
    for left_right in [true, false] {
        let (mut doc, ids) = doc_with(&[([0.0, 0.0], [60.0, 40.0])]);
        let output = edit(&mut doc, |d| {
            put(
                d,
                None,
                Feature::Fillet {
                    source: ids[0],
                    radius_mm: 6.0,
                    corners: Some(BTreeSet::from([1])),
                },
                None,
            )
        })
        .unwrap();
        let group = doc
            .data()
            .loops
            .iter()
            .find(|l| output.contains(&l.id))
            .and_then(|l| l.grp)
            .unwrap();
        // what the rounded outline looks like mirrored about the source's centre
        let mut want = result_points(doc.data(), group);
        for p in &mut want {
            if left_right {
                p[0] = 60_000 - p[0];
            } else {
                p[1] = 40_000 - p[1];
            }
        }
        want.sort_unstable();
        let mut both = output.clone();
        both.insert(ids[0]);
        crate::commands::modify::mirror(&mut doc, &both, left_right).unwrap();
        assert_eq!(
            result_points(doc.data(), group),
            want,
            "left_right {left_right}"
        );
        assert!(check_cutting(doc.data()).is_ok());
        // one step: undo puts the source, the corners and the result back
        assert!(doc.undo(Scope::All).is_some());
        assert!(matches!(
            &doc.data().groups.iter().find(|g| g.id == group).unwrap().linked,
            Some(Feature::Fillet { corners: Some(c), .. }) if *c == BTreeSet::from([1])
        ));
    }
}

#[test]
fn a_place_on_a_fillet_that_is_dragged_along_with_its_source_stays_on_its_side() {
    // (a frame counts from the start of the drag, and the corner has other points at every size)
    let mut file = blank_project();
    let source = crate::ids::fresh(&mut file.data);
    let mut triangle = shapes::new_poly(&[[0.0, 0.0], [60.0, 0.0], [10.0, 30.0]], true, None);
    let l = triangle.as_mut().expect("a triangle");
    l.id = source;
    file.data.loops.extend(triangle);
    let mut doc = Document::new(file, String::new());
    let fillet = Feature::Fillet {
        source,
        radius_mm: 3.0,
        corners: Some(BTreeSet::from([2, 3])),
    };
    let made = edit(&mut doc, |d| put(d, None, fillet, None)).unwrap();
    let id = *made.first().unwrap();
    let shape = |doc: &Document, id| doc.data().loops.iter().find(|l| l.id == id).cloned();
    // 30% from the left corner on the side to the upper one, which runs to it
    let at = |doc: &Document| {
        let p = shapes::points(&shape(doc, source).expect("the triangle"));
        [0, 1].map(|k| p[0][k] + 0.3 * (p[2][k] - p[0][k]))
    };
    let on = at(&doc);
    edit(&mut doc, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        l.start = shapes::places::nearest(l, on);
    });
    let both = Selection::from([source, id]);
    let orig: Vec<_> = [source, id].map(|id| (id, shape(&doc, id).unwrap())).into();
    let (from, mut counts) = ([0.0, 0.0, 60.0, 30.0], BTreeSet::new());
    for to in [[90.0, 24.0], [75.0, 26.0], [140.0, 20.0], [60.0, 45.0]] {
        let to = [0.0, 0.0, to[0], to[1]];
        crate::commands::modify::resize_drag(&mut doc, &both, &orig, from, to).unwrap();
        let now = shape(&doc, id).unwrap();
        counts.insert(now.pts.len());
        let start = now.start.expect("a start");
        let (p, want) = (shapes::places::point_at(&now, &start).unwrap().0, at(&doc));
        let off = (p[0] - want[0]).hypot(p[1] - want[1]);
        // (the share is that of the side up to the round corner)
        assert!(off < 1.5, "{to:?}: {p:?} for {want:?}");
    }
    assert!(counts.len() > 1, "{counts:?}");
}

#[test]
fn nest_does_not_turn_a_tile_fill_or_a_linked_inlay() {
    use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [40.0, 40.0]), ([60.0, 0.0], [70.0, 10.0])]);
    let fill = TileFill {
        boundary: ids[0],
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Square,
            size_mm: 10.0,
            coverage: 0.5,
        },
        offset_mm: [0.0; 2],
        rotation_deg: 0.0,
        edges: EdgeTreatment::WholeShapes,
    };
    let tiles = edit(&mut doc, |d| put(d, None, Feature::Tile { fill }, None)).unwrap();
    let mut unit = tiles.clone();
    unit.insert(ids[0]);
    assert!(crate::why::nest_turning(doc.data(), &unit).is_some());
    // a plain shape, or the fill's boundary alone, turns as before
    assert!(crate::why::nest_turning(doc.data(), &wire(&[ids[1]])).is_none());
    assert!(crate::why::nest_turning(doc.data(), &wire(&[ids[0]])).is_none());
    // the Nest tool refuses the turn, and still nests the unit without turning
    use crate::tools::{nest, ToolContext, TypedTool};
    let ctx = ToolContext {
        selection: &unit,
        ..ToolContext::of(&doc)
    };
    let params = |angles: Vec<f64>| nest::Params {
        gap: 2.0,
        margin: 2.0,
        outlines: false,
        holes: false,
        angles,
        clear: true,
        fill: nest::on_sheets::Fill::This,
        keep_groups: false,
    };
    let turned = nest::Nest::edits(&ctx, &params(vec![0.0, 90.0]));
    assert!(turned.edits.is_empty());
    assert_eq!(turned.notes[0].id, nest::NO_TURNING);
    let straight = nest::Nest::edits(&ctx, &params(vec![0.0]));
    assert!(straight.notes.iter().all(|n| n.id != nest::NO_TURNING));
}

#[test]
fn a_tile_fill_is_anchored_to_its_boundary_and_moves_with_it() {
    use crate::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
    let (mut doc, ids) = doc_with(&[([0.0, 0.0], [43.0, 37.0])]);
    let fill = TileFill {
        boundary: ids[0],
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Diamond,
            size_mm: 6.0,
            coverage: 0.8,
        },
        offset_mm: [1.0, 0.5],
        rotation_deg: 15.0,
        edges: EdgeTreatment::Trim { min_area_mm2: 0.0 },
    };
    edit(&mut doc, |d| put(d, None, Feature::Tile { fill }, None)).unwrap();
    let tiles =
        |d: &ProjectData| -> Vec<Vec<i64>> { members(d, 1).map(|l| l.pts.to_vec()).collect() };
    let before = tiles(doc.data());
    // the boundary alone moves by an amount that is no multiple of the lattice: the same tiles, moved as far
    crate::commands::translate_selection(&mut doc, &wire(&[ids[0]]), 3.3, -1.7).unwrap();
    let after = tiles(doc.data());
    assert_eq!(after.len(), before.len());
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(a.len(), b.len());
        for (p, q) in a.chunks_exact(2).zip(b.chunks_exact(2)) {
            assert!(
                (p[0] - q[0] - 3300).abs() <= 2 && (p[1] - q[1] + 1700).abs() <= 2,
                "{p:?} {q:?}"
            );
        }
    }
    assert!(check_cutting(doc.data()).is_ok());
}

#[test]
fn a_feature_reads_the_outline_of_a_curve_and_not_the_types_of_its_nodes() {
    use crate::curve::{Contour, NodeType};
    let c = Contour::new([0.0, 0.0])
        .cubic([10.0, 0.0], [20.0, 10.0], [30.0, 10.0])
        .cubic([40.0, 10.0], [50.0, 0.0], [60.0, 0.0]);
    let shape = |c: Contour| {
        let mut l = LoopData::default();
        l.set_native(c, None).unwrap();
        l
    };
    let typed = c.with_node_type(1, NodeType::Symmetric).unwrap();
    let plain = shape(c);
    let typed = shape(typed);
    assert_ne!(typed, plain);
    assert_eq!(geometry(&typed), geometry(&plain));
}
