use super::*;
use crate::ids::EXPANDED_ID;
use crate::model::{PartTabPt, TabPt};
use crate::shapes::{blank_project, default_op_params, new_rect};

mod net_zero;

fn id(raw: u64) -> ObjectId {
    ObjectId::from_wire(raw)
}

fn op_id(raw: i64) -> OperationId {
    OperationId::from_wire(raw).unwrap()
}

fn shape(raw: u64) -> LoopData {
    let mut shape = new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
    shape.id = id(raw);
    shape
}

fn assert_inverts(data: &mut ProjectData, changes: Vec<Change>, expected: Changed) {
    let before = data.clone();
    let applied = apply(data, changes).unwrap();
    assert_eq!(applied.changed, expected);
    assert!(!applied.inverse.is_empty());
    assert_ne!(*data, before);
    let after = data.clone();
    let redo = apply(data, applied.inverse).unwrap();
    assert_eq!(*data, before);
    apply(data, redo.inverse).unwrap();
    assert_eq!(*data, after);
}

#[test]
fn all_persisted_data_fields_can_be_changed_and_inverted() {
    let mut d = blank_project().data;
    let before = d.clone();
    let layer = LayerId::from_wire(2);
    let op = Operation {
        id: op_id(1),
        name: "Profile".into(),
        p: default_op_params(&d.tools[0].id),
    };
    let mut shape = shape(1);
    shape.ops = vec![op.id];
    shape.arr = Some(3);
    shape.grp = Some(4);
    shape.lay = Some(layer);
    let mut stock = d.stock.clone();
    stock.w += 12.0;
    let mut job = d.job.clone();
    job.safe += 1.0;
    let mut tools = d.tools.clone();
    tools[0].name.push_str(" copy");
    assert_inverts(
        &mut d,
        vec![
            Change::Shape(ListEdit::Insert {
                at: 0,
                value: shape,
            }),
            Change::Group(ListEdit::Insert {
                at: 0,
                value: ShapeGroup {
                    id: 4,
                    name: "Import".into(),
                    locked: false,
                    linked: None,
                    generated: None,
                    text: None,
                },
            }),
            Change::Layer(ListEdit::Insert {
                at: 0,
                value: Layer {
                    id: layer,
                    name: "Engraving".into(),
                    color: String::new(),
                    hidden: false,
                    locked: false,
                },
            }),
            Change::Array(ListEdit::Insert {
                at: 0,
                value: GridArray {
                    id: 3,
                    cols: 2,
                    ..GridArray::default()
                },
            }),
            Change::Part(ListEdit::Insert {
                at: 0,
                value: PartDef {
                    id: id(2),
                    loops: vec![self::shape(3)],
                    ..PartDef::default()
                },
            }),
            Change::Instance(ListEdit::Insert {
                at: 0,
                value: PartInstance {
                    id: id(4),
                    part: id(2),
                    ..PartInstance::default()
                },
            }),
            Change::SetActiveLayer(layer),
            Change::SetBackdrop(Some(Backdrop {
                name: "Reference".into(),
                x: 0.0,
                y: 0.0,
                w: 10.0,
                aspect: 1.0,
                opacity: 0.5,
                visible: true,
                locked: false,
                img: "".into(),
            })),
            Change::SetRelief(Some(Relief {
                name: "Height map".into(),
                nx: 1,
                ny: 1,
                res: 1.0,
                zmax: 1.0,
                hm: "AAA=".into(),
                x: 0.0,
                y: 0.0,
                scale: 1.0,
                edge: false,
            })),
            Change::SetStock(stock),
            Change::SetJob(job),
            Change::SetMachine(Box::new(Some(Machine::default()))),
            Change::SetActiveOperation(Some(op.id)),
            Change::SetHiddenOperations(vec![op.id]),
            Change::Operation(Box::new(ListEdit::Insert { at: 0, value: op })),
            Change::SetTools(tools),
            Change::SetClamps(vec![Clamp {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
                height: 3.0,
            }]),
            Change::SetNotes("Setup notes".into()),
            Change::SetShapeCounter(4),
            Change::SetOpCounter(1),
        ],
        Changed {
            drawing: true,
            rest: true,
        },
    );
    // No field was dropped or routed to the wrong slot by the transaction.
    assert_ne!(d.loops, before.loops);
    assert_ne!(d.groups, before.groups);
    assert_ne!(d.layers, before.layers);
    assert_ne!(d.active_layer, before.active_layer);
    assert_ne!(d.arrays, before.arrays);
    assert_ne!(d.parts, before.parts);
    assert_ne!(d.instances, before.instances);
    assert_ne!(d.backdrop, before.backdrop);
    assert_ne!(d.relief, before.relief);
    assert_ne!(d.stock, before.stock);
    assert_ne!(d.job, before.job);
    assert_ne!(d.machine, before.machine);
    assert_ne!(d.ops, before.ops);
    assert_ne!(d.tools, before.tools);
    assert_ne!(d.clamps, before.clamps);
    assert_ne!(d.notes, before.notes);
    assert_ne!(d.act, before.act);
    assert_ne!(d.hidden_ops, before.hidden_ops);
    assert_ne!(d.sid, before.sid);
    assert_ne!(d.oid, before.oid);
}

#[test]
fn positional_edits_follow_stable_ids_and_replay_in_reverse_order() {
    let mut d = blank_project().data;
    d.loops = vec![shape(1), shape(2), shape(3)];
    d.sid = 3;
    let mut replacement = shape(3);
    replacement.hide = true;
    assert_inverts(
        &mut d,
        vec![
            Change::Shape(ListEdit::Move { id: id(3), to: 0 }),
            Change::Shape(ListEdit::Remove { id: id(2) }),
            Change::Shape(ListEdit::Replace {
                id: id(3),
                value: replacement,
            }),
            Change::Shape(ListEdit::Insert {
                at: 1,
                value: shape(4),
            }),
            Change::SetShapeCounter(4),
        ],
        Changed {
            drawing: true,
            rest: false,
        },
    );
    assert_eq!(
        d.loops.iter().map(|shape| shape.id).collect::<Vec<_>>(),
        [id(3), id(4), id(1)]
    );
    assert!(d.loops[0].hide);
}

#[test]
fn a_compound_delete_restores_explicit_reference_repairs() {
    let mut d = blank_project().data;
    let op_id = op_id(1);
    let mut top = shape(1);
    top.arr = Some(1);
    top.ops.push(op_id);
    let mut local = shape(3);
    local.ops.push(op_id);
    let mut params = default_op_params(&d.tools[0].id);
    params.tab_pts = Some(vec![TabPt {
        s: top.id,
        place: crate::model::Place::new(1, 0.25),
    }]);
    let op = Operation {
        id: op_id,
        name: String::new(),
        p: params,
    };
    d.ops.push(op.clone());
    d.loops.push(top);
    d.arrays.push(GridArray {
        id: 1,
        ..GridArray::default()
    });
    d.parts.push(PartDef {
        id: id(2),
        tabs: vec![PartTabPt {
            op: op_id,
            s: local.id,
            place: crate::model::Place::new(1, 0.0),
        }],
        loops: vec![local],
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: id(4),
        part: id(2),
        ..PartInstance::default()
    });
    d.sid = 4;
    d.oid = 1;

    let empty_op = Operation {
        p: crate::model::OpParams {
            tab_pts: Some(vec![]),
            ..op.p
        },
        ..op
    };
    assert_inverts(
        &mut d,
        vec![
            Change::Shape(ListEdit::Remove { id: id(1) }),
            Change::Array(ListEdit::Remove { id: 1 }),
            Change::Part(ListEdit::Remove { id: id(2) }),
            Change::Instance(ListEdit::Remove { id: id(4) }),
            Change::Operation(Box::new(ListEdit::Replace {
                id: op_id,
                value: empty_op,
            })),
        ],
        Changed {
            drawing: true,
            rest: true,
        },
    );
}

#[test]
fn invalid_local_preconditions_leave_earlier_staged_edits_uncommitted() {
    let mut d = blank_project().data;
    d.loops.push(shape(1));
    d.sid = 1;
    let before = d.clone();
    let original_points = d.loops[0].pts.as_ptr();
    for (edit, expected) in [
        (
            ListEdit::Insert {
                at: 0,
                value: shape(0),
            },
            EditError::InvalidId("loops"),
        ),
        (
            ListEdit::Insert {
                at: 0,
                value: shape(EXPANDED_ID),
            },
            EditError::InvalidId("loops"),
        ),
        (
            ListEdit::Insert {
                at: 0,
                value: shape(1),
            },
            EditError::DuplicateId("loops"),
        ),
        (
            ListEdit::Insert {
                at: 2,
                value: shape(2),
            },
            EditError::InvalidPosition {
                collection: "loops",
                at: 2,
            },
        ),
        (
            ListEdit::Remove { id: id(2) },
            EditError::MissingId("loops"),
        ),
        (
            ListEdit::Replace {
                id: id(1),
                value: shape(2),
            },
            EditError::IdMismatch("loops"),
        ),
        (
            ListEdit::Move { id: id(1), to: 1 },
            EditError::InvalidPosition {
                collection: "loops",
                at: 1,
            },
        ),
    ] {
        let err = apply(
            &mut d,
            [Change::SetNotes("staged".into()), Change::Shape(edit)],
        );
        assert_eq!(err.unwrap_err(), expected);
        assert_eq!(d, before);
        assert_eq!(d.loops[0].pts.as_ptr(), original_points);
    }
}

#[test]
fn invalid_final_references_and_cross_collection_ids_are_atomic() {
    let mut d = blank_project().data;
    d.loops.push(shape(1));
    d.sid = 1;
    let before = d.clone();
    let mut linked = shape(1);
    linked.ops.push(op_id(5));
    for (change, expected) in [
        (
            Change::Part(ListEdit::Insert {
                at: 0,
                value: PartDef {
                    id: id(1),
                    ..PartDef::default()
                },
            }),
            EditError::DuplicateId("objects"),
        ),
        (
            Change::Instance(ListEdit::Insert {
                at: 0,
                value: PartInstance {
                    id: id(2),
                    part: id(3),
                    ..PartInstance::default()
                },
            }),
            EditError::InvalidReference("Part instance"),
        ),
        (
            Change::Shape(ListEdit::Replace {
                id: id(1),
                value: linked,
            }),
            EditError::InvalidReference("shape operation"),
        ),
        (
            Change::Array(ListEdit::Insert {
                at: 0,
                value: GridArray {
                    id: 1,
                    ..GridArray::default()
                },
            }),
            EditError::InvalidReference("array original"),
        ),
        (
            Change::SetActiveLayer(LayerId::from_wire(2)),
            EditError::InvalidReference("active layer"),
        ),
    ] {
        let err = apply(&mut d, [Change::SetShapeCounter(2), change]);
        assert_eq!(err.unwrap_err(), expected);
        assert_eq!(d, before);
    }
    let err = apply(&mut d, [Change::SetShapeCounter(0)]);
    assert_eq!(err.unwrap_err(), EditError::InvalidShapeCounter);
    assert_eq!(d, before);
}

#[test]
fn net_zero_batches_keep_the_original_storage_and_have_no_inverse() {
    let mut d = blank_project().data;
    d.loops.push(shape(1));
    d.sid = 1;
    let points = d.loops[0].pts.as_ptr();
    let outcome = apply(
        &mut d,
        [
            Change::Shape(ListEdit::Move { id: id(1), to: 0 }),
            Change::Shape(ListEdit::Insert {
                at: 1,
                value: shape(2),
            }),
            Change::Shape(ListEdit::Remove { id: id(2) }),
            Change::SetNotes("Temporary".into()),
            Change::SetNotes(String::new()),
        ],
    )
    .unwrap();
    assert_eq!(outcome.changed, Changed::default());
    assert!(outcome.inverse.is_empty());
    assert_eq!(d.loops[0].pts.as_ptr(), points);
    assert!(apply(&mut d, []).unwrap().inverse.is_empty());
}

#[test]
fn counters_are_reversible_without_creating_a_history_scope() {
    let mut d = blank_project().data;
    assert_inverts(
        &mut d,
        vec![
            Change::SetShapeCounter(EXPANDED_ID - 1),
            Change::SetOpCounter(8),
        ],
        Changed::default(),
    );
}

#[test]
fn existing_project_references_allow_unrelated_changes() {
    for json in [
        include_str!("../../../tests/data/parts.project.json"),
        include_str!("../../../tests/data/two_ops_toolchange.project.json"),
        include_str!("../../../tests/data/outside_holes.project.json"),
    ] {
        let mut d = crate::load_project(json).unwrap().data;
        assert_inverts(
            &mut d,
            vec![Change::SetNotes("Checked".into())],
            Changed {
                drawing: false,
                rest: true,
            },
        );
    }
}

#[test]
fn shape_only_batches_check_what_they_touch_and_put_the_list_back_on_failure() {
    let mut d = blank_project().data;
    d.loops.extend([shape(1), shape(2), shape(3)]);
    d.sid = 3;
    let before = d.clone();
    let mut bad_group = shape(2);
    bad_group.grp = Some(9);
    let mut bad_op = shape(1);
    bad_op.ops = vec![op_id(5)];
    for (changes, expected) in [
        (
            vec![
                Change::Shape(ListEdit::Move { id: id(3), to: 0 }),
                Change::Shape(ListEdit::Replace {
                    id: id(2),
                    value: bad_group,
                }),
            ],
            EditError::InvalidReference("shape group"),
        ),
        (
            vec![
                Change::Shape(ListEdit::Remove { id: id(2) }),
                Change::Shape(ListEdit::Replace {
                    id: id(1),
                    value: bad_op,
                }),
            ],
            EditError::InvalidReference("shape operation"),
        ),
        (
            vec![Change::Shape(ListEdit::Insert {
                at: 3,
                value: shape(4),
            })],
            EditError::InvalidShapeCounter,
        ),
        (
            // a lowered counter is checked against every shape, not only the touched ones
            vec![
                Change::Shape(ListEdit::Remove { id: id(1) }),
                Change::SetShapeCounter(2),
            ],
            EditError::InvalidShapeCounter,
        ),
    ] {
        assert_eq!(apply(&mut d, changes).unwrap_err(), expected);
        assert_eq!(d, before);
    }
    // a mid-batch error puts back the edits staged before it
    let err = apply(
        &mut d,
        [
            Change::Shape(ListEdit::Remove { id: id(1) }),
            Change::Shape(ListEdit::Move { id: id(3), to: 0 }),
            Change::Shape(ListEdit::Remove { id: id(7) }),
        ],
    );
    assert_eq!(err.unwrap_err(), EditError::MissingId("loops"));
    assert_eq!(d, before);
    // inspecting a batch leaves the list as it was, and still reports the change
    let inspected = inspect_inverse(&mut d, [Change::Shape(ListEdit::Move { id: id(1), to: 2 })]);
    assert!(inspected.unwrap().changed.drawing);
    assert_eq!(d, before);
}

#[test]
fn a_batch_that_moves_shapes_away_and_back_but_changes_notes_keeps_only_the_notes() {
    let mut d = blank_project().data;
    d.loops.extend([shape(1), shape(2)]);
    d.sid = 2;
    let outcome = apply(
        &mut d,
        [
            Change::Shape(ListEdit::Move { id: id(1), to: 1 }),
            Change::SetNotes("kept".into()),
            Change::Shape(ListEdit::Move { id: id(1), to: 0 }),
        ],
    )
    .unwrap();
    assert!(!outcome.changed.drawing);
    assert!(outcome.changed.rest);
    assert!(outcome
        .inverse
        .iter()
        .all(|c| matches!(c, Change::SetNotes(_))));
    assert_eq!(d.loops[0].id, id(1));
}
