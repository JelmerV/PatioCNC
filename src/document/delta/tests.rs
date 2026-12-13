use super::*;
use crate::backdrop::Backdrop;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{Clamp, Machine, Relief};
use crate::shapes;

fn project() -> ProjectData {
    shapes::blank_project().data
}

fn shape(id: u64) -> LoopData {
    let mut shape = shapes::new_circle([id as f64, 0.0], 1.0, None);
    shape.id = ObjectId::from_wire(id);
    shape
}

fn op(id: i64, data: &ProjectData) -> Operation {
    Operation {
        id: OperationId::from_wire(id).unwrap(),
        name: format!("Op {id}"),
        p: shapes::default_op_params(&data.tools[0].id),
    }
}

fn group(id: i64) -> ShapeGroup {
    ShapeGroup {
        id,
        name: format!("Group {id}"),
        locked: false,
        text: None,
    }
}

fn layer(id: i64) -> Layer {
    Layer {
        id: LayerId::from_wire(id),
        name: format!("Layer {id}"),
        color: String::new(),
        hidden: false,
        locked: false,
    }
}

fn array(id: i64) -> GridArray {
    GridArray {
        id,
        ..GridArray::default()
    }
}

fn part(id: u64, local_shape: u64) -> PartDef {
    PartDef {
        id: ObjectId::from_wire(id),
        name: format!("Part {id}"),
        loops: vec![shape(local_shape)],
        ..PartDef::default()
    }
}

fn instance(id: u64, part: u64) -> PartInstance {
    PartInstance {
        id: ObjectId::from_wire(id),
        part: ObjectId::from_wire(part),
        ..PartInstance::default()
    }
}

fn assert_round_trip(before: &ProjectData, after: &ProjectData) -> Vec<Change> {
    let changes = derive(before, after);
    let mut actual = before.clone();
    super::super::edit::apply(&mut actual, changes.clone()).unwrap();
    assert_eq!(actual, *after);
    changes
}

#[test]
fn no_op_derivation_is_empty() {
    let data = project();
    assert!(derive(&data, &data).is_empty());
}

#[test]
fn scalar_changes_are_derived() {
    let before = project();
    let mut after = before.clone();
    after.active_layer = LayerId::from_wire(1);
    after.layers.push(layer(1));
    after.backdrop = Some(Backdrop {
        name: "Reference".into(),
        x: 1.0,
        y: 2.0,
        w: 30.0,
        aspect: 0.5,
        opacity: 0.4,
        visible: true,
        locked: false,
        img: "image".into(),
    });
    after.relief = Some(Relief {
        name: "Height map".into(),
        nx: 1,
        ny: 1,
        res: 1.0,
        zmax: 2.0,
        hm: "AAA=".into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    after.stock.w += 10.0;
    after.job.safe += 1.0;
    after.machine = Some(Machine::default());
    after.tools[0].name = "Replacement cutter".into();
    after.clamps.push(Clamp {
        x: 1.0,
        y: 2.0,
        w: 3.0,
        h: 4.0,
        height: 5.0,
    });
    after.notes = "hello".into();
    let changes = assert_round_trip(&before, &after);
    assert_eq!(changes.len(), 10);
    assert!(changes.iter().all(|change| !matches!(
        change,
        Change::Shape(_)
            | Change::Group(_)
            | Change::Array(_)
            | Change::Part(_)
            | Change::Instance(_)
            | Change::Operation(_)
            | Change::SetActiveOperation(_)
            | Change::SetHiddenOperations(_)
            | Change::SetShapeCounter(_)
            | Change::SetOpCounter(_)
    )));
}

#[test]
fn shape_add_remove_replace_reorder_round_trip() {
    let mut before = project();
    before.loops = vec![shape(1), shape(2), shape(3)];
    before.sid = 3;
    let mut after = before.clone();
    after.loops = vec![shape(3), shape(4), shape(1)];
    after.loops[2].name = "renamed".into();
    after.sid = 4;
    assert_round_trip(&before, &after);
}

#[test]
fn operation_add_remove_replace_reorder_round_trip() {
    let mut before = project();
    before.ops = vec![op(1, &before), op(2, &before), op(3, &before)];
    before.oid = 3;
    let mut after = before.clone();
    after.ops = vec![op(3, &after), op(4, &after), op(1, &after)];
    after.ops[2].name = "renamed".into();
    after.oid = 4;
    assert_round_trip(&before, &after);
}

#[test]
fn group_layer_array_part_and_instance_changes_round_trip() {
    let mut before = project();
    before.groups = vec![group(1), group(2)];
    before.layers = vec![layer(1), layer(2)];
    before.arrays = vec![array(1), array(2)];
    before.parts = vec![part(10, 11), part(20, 21)];
    before.instances = vec![instance(12, 10), instance(22, 20)];
    before.loops = vec![shape(1), shape(2)];
    before.loops[0].arr = Some(1);
    before.loops[1].arr = Some(2);
    before.sid = 22;
    let mut after = before.clone();
    after.groups = vec![group(3), group(2)];
    after.layers = vec![layer(2), layer(3)];
    after.arrays = vec![array(3), array(2)];
    after.parts = vec![part(30, 31), part(20, 21)];
    after.parts[1].name = "Updated Part".into();
    after.instances = vec![instance(32, 30), instance(22, 20)];
    after.instances[1].skip = true;
    after.loops = vec![shape(1), shape(2), shape(3)];
    after.loops[0].arr = Some(3);
    after.loops[1].arr = None;
    after.loops[2].arr = Some(2);
    after.sid = 32;
    let changes = assert_round_trip(&before, &after);
    for (name, present) in [
        (
            "group",
            changes
                .iter()
                .any(|change| matches!(change, Change::Group(_))),
        ),
        (
            "layer",
            changes
                .iter()
                .any(|change| matches!(change, Change::Layer(_))),
        ),
        (
            "array",
            changes
                .iter()
                .any(|change| matches!(change, Change::Array(_))),
        ),
        (
            "Part",
            changes
                .iter()
                .any(|change| matches!(change, Change::Part(_))),
        ),
        (
            "instance",
            changes
                .iter()
                .any(|change| matches!(change, Change::Instance(_))),
        ),
    ] {
        assert!(present, "missing {name} change");
    }
}

#[test]
fn view_and_counter_changes_are_derived() {
    let mut before = project();
    before.ops = vec![op(1, &before), op(2, &before)];
    before.act = OperationId::from_wire(1);
    before.hidden_ops = vec![before.ops[0].id];
    before.sid = 4;
    before.oid = 2;
    let mut after = before.clone();
    after.act = OperationId::from_wire(2);
    after.hidden_ops = vec![after.ops[1].id];
    after.sid = 8;
    after.oid = 7;
    let changes = assert_round_trip(&before, &after);
    assert!(matches!(
        changes.as_slice(),
        [
            Change::SetActiveOperation(Some(id)),
            Change::SetHiddenOperations(hidden),
            Change::SetShapeCounter(8),
            Change::SetOpCounter(7)
        ] if *id == after.ops[1].id && *hidden == after.hidden_ops
    ));
}

#[test]
fn mixed_delta_round_trip_preserves_every_field_including_counters() {
    let mut before = project();
    before.groups = vec![group(1)];
    before.layers = vec![layer(1)];
    before.loops = vec![shape(1), shape(2), shape(3)];
    before.loops[0].grp = Some(1);
    before.loops[0].lay = Some(before.layers[0].id);
    before.loops[0].arr = Some(1);
    before.arrays = vec![array(1)];
    before.parts = vec![part(10, 11)];
    before.instances = vec![instance(12, 10)];
    before.ops = vec![op(1, &before), op(2, &before)];
    before.act = OperationId::from_wire(1);
    before.hidden_ops = vec![before.ops[0].id];
    before.notes = "old".into();
    before.sid = 12;
    before.oid = 2;

    let mut after = before.clone();
    after.groups = vec![group(2), group(1)];
    after.layers = vec![layer(2), layer(1)];
    after.active_layer = after.layers[0].id;
    after.loops = vec![shape(3), shape(4), shape(1)];
    after.loops[2].name = "kept and renamed".into();
    after.loops[2].grp = Some(2);
    after.loops[2].lay = Some(after.layers[0].id);
    after.loops[2].arr = None;
    after.arrays.clear();
    after.parts = vec![part(20, 21)];
    after.instances = vec![instance(22, 20)];
    after.ops = vec![op(3, &after), op(2, &after)];
    after.ops[1].name = "renamed".into();
    after.act = OperationId::from_wire(3);
    after.hidden_ops = vec![after.ops[0].id];
    after.backdrop = None;
    after.relief = Some(Relief {
        name: "Relief".into(),
        nx: 1,
        ny: 1,
        res: 1.0,
        zmax: 1.0,
        hm: "AAA=".into(),
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        edge: false,
    });
    after.stock.w = 999.0;
    after.job.air = true;
    after.machine = Some(Machine::default());
    after.tools.reverse();
    after.clamps.push(Clamp {
        x: 5.0,
        y: 6.0,
        w: 7.0,
        h: 8.0,
        height: 9.0,
    });
    after.notes = "new".into();
    after.sid = 22;
    after.oid = 3;
    assert_round_trip(&before, &after);
}
