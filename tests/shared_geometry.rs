//! One stored outline can drive several operations, including independent tabs and split exports.
use patiocnc_core::ids::OperationId;
use patiocnc_core::{
    generate, load_project,
    model::{ProjectFile, TabPt},
    save_project,
    shapes::{self, Membership},
    split::{self, Split},
    Units,
};
fn selection(
    d: &patiocnc_core::model::ProjectData,
    idx: &[usize],
) -> patiocnc_core::selection::Selection {
    idx.iter().map(|&i| d.loops[i].id).collect()
}
fn project() -> ProjectFile {
    let mut p = load_project(include_str!("data/two_ops_toolchange.project.json")).unwrap();
    p.data.loops.truncate(1);
    p.data.loops[0].add_operation(p.data.ops[1].id);
    patiocnc_core::ids::normalize(&mut p.data);
    p.data.ops[0].p.depth = 1.0;
    p.data.ops[1].p.depth = 3.0;
    p
}
fn independent_geometry(p: &ProjectFile) -> ProjectFile {
    let mut p = p.clone();
    let mut loops = Vec::new();
    let mut indices = std::collections::BTreeMap::new();
    for (i, l) in p.data.loops.iter().enumerate() {
        for &id in &l.ops {
            let mut copy = l.clone();
            copy.id = patiocnc_core::ids::ObjectId::NONE;
            copy.set_operation(Some(id));
            indices.insert((i, id), loops.len());
            loops.push(copy);
        }
    }
    let old_loops = std::mem::replace(&mut p.data.loops, loops);
    patiocnc_core::ids::normalize(&mut p.data);
    for op in &mut p.data.ops {
        if let Some(tabs) = &mut op.p.tab_pts {
            for t in tabs {
                t.s = p.data.loops
                    [indices[&(old_loops.iter().position(|l| l.id == t.s).unwrap(), op.id)]]
                    .id;
            }
        }
    }
    p
}
#[test]
fn sharing_generates_both_operations_and_edits_update_both() {
    let mut p = project();
    for reordered in [false, true] {
        if reordered {
            p.data.ops.swap(0, 1);
        }
        for translated in [false, true] {
            if translated {
                shapes::translate(&mut p.data.loops[0], 7.0, 4.0);
            }
            let shared = generate(&p.data, Units::Metric).unwrap();
            let separate = generate(&independent_geometry(&p).data, Units::Metric).unwrap();
            assert_eq!(shared.lines, separate.lines);
            assert_eq!(p.data.loops.len(), 1);
            for (i, op) in p.data.ops.iter().enumerate() {
                let z = shared
                    .moves
                    .iter()
                    .filter(|m| m.op == i && m.cut)
                    .map(|m| m.to[2].min(m.from[2]))
                    .fold(0.0, f64::min);
                assert!(
                    (z + op.p.depth).abs() < 0.001,
                    "each reference keeps its own cutting settings"
                );
            }
            assert!(!shared.notes.iter().any(|n| n.contains("no operation")));
        }
    }
}
#[test]
fn legacy_single_ids_and_shared_arrays_round_trip_without_duplicate_geometry() {
    let legacy = load_project(include_str!("data/two_ops_toolchange.project.json")).unwrap();
    let old: serde_json::Value = serde_json::from_str(&save_project(&legacy).unwrap()).unwrap();
    assert!(old["data"]["loops"][0]["op"].is_number());
    let p = project();
    let text = save_project(&p).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["data"]["loops"][0]["op"], serde_json::json!([1, 2]));
    let restored = load_project(&text).unwrap();
    assert_eq!(restored.data.loops, p.data.loops);
    assert_eq!(
        generate(&restored.data, Units::Metric).unwrap().lines,
        generate(&p.data, Units::Metric).unwrap().lines
    );
    let mut malformed = json;
    malformed["data"]["loops"][0]["op"] = serde_json::json!([2, 0, 1, 2]);
    assert_eq!(
        load_project(&malformed.to_string()).unwrap().data.loops[0].ops,
        [1, 2].map(|n| OperationId::from_wire(n).unwrap())
    );
}
#[test]
fn operation_id_wire_forms_save_with_the_canonical_field_and_cardinality() {
    use patiocnc_core::model::LoopData;
    use serde_json::json;

    for field in ["op", "ops"] {
        for (input, canonical) in [
            (json!(0), json!(0)),
            (json!([]), json!(0)),
            (json!(7), json!(7)),
            (json!([0, 7, 7]), json!(7)),
            (json!([1, 2]), json!([1, 2])),
            (json!([2, 0, 1, 2]), json!([1, 2])),
        ] {
            let shape: LoopData =
                serde_json::from_value(json!({(field): input, "pts": []})).unwrap();
            let saved = serde_json::to_value(shape).unwrap();
            assert_eq!(saved["op"], canonical);
            assert!(saved.get("ops").is_none());
        }
    }
}

#[test]
fn active_operation_and_first_layer_keep_their_distinct_wire_defaults() {
    use serde_json::json;

    let mut wire = serde_json::to_value(project()).unwrap();
    for (act, layer) in [(0, 0), (1, 3)] {
        wire["data"]["act"] = json!(act);
        wire["data"]["active_layer"] = json!(layer);
        wire["data"]["hidden_ops"] = json!([2]);
        let file: ProjectFile = serde_json::from_value(wire.clone()).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&save_project(&file).unwrap()).unwrap();
        assert_eq!(saved["data"]["act"], json!(act));
        assert_eq!(
            saved["data"].get("active_layer"),
            (layer != 0).then_some(&json!(layer))
        );
        assert_eq!(saved["data"]["hidden_ops"], json!([2]));
    }
}
#[test]
fn membership_edits_and_deletion_change_only_the_chosen_operation() {
    let mut p = project();
    let d = &mut p.data;
    let (a, b) = (d.ops[0].id, d.ops[1].id);
    d.loops
        .push(shapes::new_circle([100.0, 80.0], 5.0, Some(b)));
    let sid = d.loops[0].id;
    for o in &mut d.ops {
        o.p.tab_pts = Some(vec![TabPt {
            s: sid,
            place: patiocnc_core::model::Place::new(1, 0.2),
        }]);
    }
    assert!(shapes::edit_operation_shapes(
        d,
        &selection(d, &[0]),
        b,
        Membership::Remove
    ));
    assert_eq!(d.loops[0].ops, vec![a]);
    assert_eq!(d.ops[0].p.tab_pts.as_ref().unwrap().len(), 1);
    assert!(d.ops[1].p.tab_pts.as_ref().unwrap().is_empty());
    assert!(shapes::edit_operation_shapes(
        d,
        &selection(d, &[0]),
        b,
        Membership::Add
    ));
    assert!(shapes::edit_operation_shapes(
        d,
        &selection(d, &[1]),
        a,
        Membership::Replace
    ));
    assert_eq!(d.loops[0].ops, vec![b]);
    assert_eq!(d.loops[1].ops, vec![a, b]);
    assert!(shapes::remove_operation(d, a));
    assert_eq!(d.loops.len(), 2);
    assert!(d.loops.iter().all(|l| l.ops == vec![b]));
    assert!(!shapes::remove_operation(d, a));
}
#[test]
fn split_exports_do_not_accidentally_include_the_other_shared_operation() {
    let p = project();
    let reference = independent_geometry(&p);
    for mode in [Split::PerOperation, Split::PerTool] {
        let files = split::generate_files(&p.data, Units::Metric, mode).unwrap();
        let expected = split::generate_files(&reference.data, Units::Metric, mode).unwrap();
        assert_eq!(files.len(), 2);
        for (a, b) in files.iter().zip(expected.iter()) {
            assert_eq!(a.ops, b.ops);
            assert_eq!(a.out.lines, b.out.lines);
            assert!(a
                .out
                .moves
                .iter()
                .filter(|m| m.cut)
                .all(|m| a.ops.contains(&m.op)));
        }
    }
}
#[test]
fn tabs_stay_independent_when_the_underlying_outline_is_shared() {
    let mut p = project();
    let sid = p.data.loops[0].id;
    for (i, o) in p.data.ops.iter_mut().enumerate() {
        o.p.kind = patiocnc_core::opkind::OpKind::Outside;
        o.p.tabs = true;
        o.p.tab_h = Some(0.3);
        o.p.tab_pts = Some(vec![TabPt {
            s: sid,
            place: patiocnc_core::model::Place::new(1, 0.2 + i as f64 * 0.6),
        }]);
    }
    let out = generate(&p.data, Units::Metric).unwrap();
    assert_eq!(
        out.lines,
        generate(&independent_geometry(&p).data, Units::Metric)
            .unwrap()
            .lines
    );
    for (i, op) in p.data.ops.iter().enumerate() {
        let z = -(op.p.depth - 0.3);
        let t = op.p.tab_pts.as_ref().unwrap()[0];
        let centre = shapes::tab_resolve(&p.data.loops, op.id, &t).unwrap().0;
        let tabs: Vec<_> = out
            .moves
            .iter()
            .filter(|m| {
                m.op == i
                    && m.cut
                    && (m.from[2] - z).abs() < 1e-6
                    && (m.to[2] - z).abs() < 1e-6
                    && m.from[..2] != m.to[..2]
            })
            .collect();
        assert!(
            !tabs.is_empty(),
            "operation {i} must cut its own holding tab"
        );
        let dia = p
            .data
            .tools
            .iter()
            .find(|tool| tool.id == op.p.tool)
            .unwrap()
            .dia;
        assert!(tabs
            .iter()
            .all(|m| (m.to[0] - centre[0]).hypot(m.to[1] - centre[1])
                < op.p.tab_w.unwrap_or(5.0) / 2.0 + dia + 1.0));
    }
    let before: Vec<_> = p
        .data
        .ops
        .iter()
        .map(|op| {
            shapes::tab_resolve(&p.data.loops, op.id, &op.p.tab_pts.as_ref().unwrap()[0])
                .unwrap()
                .0
        })
        .collect();
    shapes::translate(&mut p.data.loops[0], 9.0, 0.0);
    for (op, old) in p.data.ops.iter().zip(before) {
        let new = shapes::tab_resolve(&p.data.loops, op.id, &op.p.tab_pts.as_ref().unwrap()[0])
            .unwrap()
            .0;
        assert!((new[0] - old[0] - 9.0).abs() < 0.01);
    }
    assert_eq!(
        generate(&p.data, Units::Metric).unwrap().lines,
        generate(&independent_geometry(&p).data, Units::Metric)
            .unwrap()
            .lines
    );
}
#[test]
fn offsets_start_unassigned_combinations_keep_references_and_repair_drops_missing_ids() {
    let mut p = project();
    let source = p.data.loops[0].clone();
    assert!(shapes::offset_loop(&source, 1.0)
        .iter()
        .all(|l| l.ops.is_empty()));
    let other = shapes::new_rect([30.0, 30.0], [90.0, 80.0], 0.0, None);
    assert!(
        shapes::combine(&[&source, &other], shapes::BoolOp::Union, false)
            .iter()
            .all(|l| l.ops == source.ops)
    );
    p.data.loops[0].add_operation(OperationId::from_wire(999).unwrap());
    shapes::repair_refs(&mut p.data);
    assert_eq!(p.data.loops[0].ops, source.ops);
}

#[test]
fn separate_stock_and_plug_regeneration_preserve_main_operation_references() {
    let mut p = project();
    p.data.ops[1].p.kind = patiocnc_core::opkind::OpKind::Plug;
    p.data.ops[1].p.piece = Some(patiocnc_core::model::PlugPiece {
        x: 0.0,
        y: 0.0,
        ..patiocnc_core::pieces::default_piece(&p.data.stock)
    });
    let (main, pieces) = patiocnc_core::pieces::split(&p.data);
    assert_eq!(main.loops.len(), 1);
    assert_eq!(
        main.loops[0].ops,
        [1].map(|n| OperationId::from_wire(n).unwrap())
    );
    assert_eq!(pieces.len(), 1);
    assert_eq!(
        pieces[0].data.loops[0].ops,
        [2].map(|n| OperationId::from_wire(n).unwrap())
    );
    assert!(pieces[0].data.ops.iter().all(|o| o.p.tab_pts.is_none()));
    shapes::put_plug_on_piece(
        &mut p.data,
        OperationId::from_wire(1).unwrap(),
        OperationId::from_wire(2).unwrap(),
        None,
    );
    assert_eq!(p.data.loops.len(), 2);
    assert_eq!(
        p.data.loops[0].ops,
        [1].map(|n| OperationId::from_wire(n).unwrap())
    );
    assert_eq!(
        p.data.loops[1].ops,
        [2].map(|n| OperationId::from_wire(n).unwrap())
    );
}
#[test]
fn cleanup_does_not_erase_another_operations_geometry() {
    let p = project();
    let mut a = p.data.loops[0].clone();
    a.set_operation(OperationId::from_wire(1));
    let mut b = a.clone();
    b.set_operation(OperationId::from_wire(2));
    let (cleaned, _, _) = patiocnc_core::cleanup::clean(
        &[a, b],
        None,
        patiocnc_core::cleanup::Options {
            duplicates: true,
            join: false,
            tiny: false,
            tol: 0.1,
        },
    );
    assert_eq!(
        cleaned.len(),
        2,
        "different operation references cannot be thrown away as duplicates"
    );
    assert!(cleaned[0].uses_operation(OperationId::from_wire(1).unwrap()));
    assert!(cleaned[1].uses_operation(OperationId::from_wire(2).unwrap()));
}
