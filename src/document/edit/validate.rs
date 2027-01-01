//! Identity and reference checks for a finished typed batch. Import repairs remain
//! permissive. A typed writer must include any resulting reference edits explicitly.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use crate::ids::{LayerId, ObjectId, OperationId, EXPANDED_ID};
use crate::model::{LoopData, ShapeGroup};
use crate::shapes::places::has;

use super::{EditError, Staged};

fn unique<Id: Copy + Eq + Hash>(
    ids: impl IntoIterator<Item = Id>,
    valid: impl Fn(Id) -> bool,
    collection: &'static str,
) -> Result<HashSet<Id>, EditError> {
    let mut seen = HashSet::new();
    for id in ids {
        if !valid(id) {
            return Err(EditError::InvalidId(collection));
        }
        if !seen.insert(id) {
            return Err(EditError::DuplicateId(collection));
        }
    }
    Ok(seen)
}

fn reference(valid: bool, field: &'static str) -> Result<(), EditError> {
    if valid {
        Ok(())
    } else {
        Err(EditError::InvalidReference(field))
    }
}

fn shape_index<'a>(
    shapes: &'a [LoopData],
    groups: &[ShapeGroup],
    ops: &HashSet<OperationId>,
    layers: &HashSet<LayerId>,
) -> Result<HashMap<ObjectId, &'a LoopData>, EditError> {
    let groups = unique(groups.iter().map(|g| g.id), |_| true, "groups")?;
    let mut index = HashMap::new();
    for shape in shapes {
        reference(
            shape.ops.iter().all(|op| ops.contains(op)),
            "shape operation",
        )?;
        reference(
            shape.lay.is_none_or(|layer| layers.contains(&layer)),
            "shape layer",
        )?;
        reference(
            shape.grp.is_none_or(|group| groups.contains(&group)),
            "shape group",
        )?;
        reference(shape.start.is_none_or(|s| has(shape, &s)), "start point")?;
        index.insert(shape.id, shape);
    }
    Ok(index)
}

/// `view` also checks the view fields (`act`, `hidden_ops`). History replay does not: they are never restored, so a stale
/// view choice made outside history must not block an undo.
pub(super) fn project(d: &Staged<'_>, view: bool) -> Result<(), EditError> {
    let shapes = d.loops.get();
    let parts = d.parts.get();
    let instances = d.instances.get();
    let ids = unique(
        shapes
            .iter()
            .map(|s| s.id)
            .chain(parts.iter().flat_map(|part| {
                std::iter::once(part.id)
                    .chain(part.loops.iter().map(|s| s.id))
                    .chain(part.children.iter().map(|c| c.id))
            }))
            .chain(instances.iter().map(|i| i.id))
            .chain(d.sheets.get().iter().map(|s| s.id)),
        ObjectId::is_real,
        "objects",
    )?;
    crate::sheets::check(d.stock.get(), d.sheets.get()).map_err(EditError::Sheets)?;
    let sid = *d.sid.get();
    if sid >= EXPANDED_ID || ids.iter().any(|id| id.get() > sid) {
        return Err(EditError::InvalidShapeCounter);
    }

    let ops = unique(d.ops.get().iter().map(|o| o.id), |id| id.get() != 0, "ops")?;
    let mut layers = unique(d.layers.get().iter().map(|l| l.id), |_| true, "layers")?;
    layers.insert(LayerId::FIRST);

    if view {
        reference(
            d.act.get().is_none_or(|id| ops.contains(&id)),
            "active operation",
        )?;
        reference(
            d.hidden_ops.get().iter().all(|id| ops.contains(id)),
            "hidden operation",
        )?;
    }
    reference(layers.contains(d.active_layer.get()), "active layer")?;

    let shapes_by_id = shape_index(shapes, d.groups.get(), &ops, &layers)?;
    for op in d.ops.get() {
        reference(
            op.p.layers.iter().all(|layer| layers.contains(layer)),
            "operation layer",
        )?;
        if let Some(tabs) = &op.p.tab_pts {
            reference(
                tabs.iter().all(|t| {
                    shapes_by_id
                        .get(&t.s)
                        .is_some_and(|s| s.uses_operation(op.id) && has(s, &t.place))
                }),
                "operation tab",
            )?;
        }
    }

    crate::nesting::check_parts(parts, instances, d.arrays.get()).map_err(EditError::Nesting)?;
    // those of the group editor also when their last copy there goes: the project has others
    let placed = instances.iter().map(|i| i.part);
    let used_parts = crate::nesting::reachable(parts, placed.chain(d.outside.iter().copied()));
    reference(
        parts.len() == used_parts.len() && parts.iter().all(|p| used_parts.contains(&p.id)),
        "Part instance",
    )?;
    for part in parts {
        let local = shape_index(&part.loops, &part.groups, &ops, &layers)?;
        reference(
            part.tabs.iter().all(|t| {
                local
                    .get(&t.s)
                    .is_some_and(|shape| shape.uses_operation(t.op) && has(shape, &t.place))
            }),
            "Part tab",
        )?;
    }

    let arrays = unique(d.arrays.get().iter().map(|a| a.id), |_| true, "arrays")?;
    let used_arrays: HashSet<_> = shapes
        .iter()
        .filter_map(|s| s.arr)
        .chain(instances.iter().filter_map(|i| i.arr))
        .collect();
    reference(arrays == used_arrays, "array original")?;
    Ok(())
}

/// The checks of [`project`] for a batch that changed only shapes (and the id counters): the shapes it inserted or replaced,
/// and the references to the shapes it removed or changed, are checked against the rest of the project, which the batch
/// left as it was and so is still valid. `inverse` is the batch's inverse: it names every shape the batch touched, with its
/// value before. Costs what the batch touched plus one pass over the shapes when an array original goes.
pub(super) fn shapes(d: &Staged<'_>, inverse: &[super::Change]) -> Result<(), EditError> {
    use super::{Change, ListEdit};
    let shapes = d.loops.get();
    let sid = *d.sid.get();
    if sid < *d.sid.original {
        // a lowered counter could fall below a shape the batch did not touch
        return project(d, false);
    }
    if sid >= EXPANDED_ID {
        return Err(EditError::InvalidShapeCounter);
    }
    // what the batch touched: ids, and the array, groups and operations each shape had before
    // ordered: probed once per shape of the project, and small
    let mut touched: BTreeSet<ObjectId> = BTreeSet::new();
    let mut before: Vec<&LoopData> = Vec::new();
    for change in inverse {
        if let Change::Shape(edit) = change {
            match edit {
                ListEdit::Remove { id } => {
                    touched.insert(*id);
                }
                ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. } => {
                    touched.insert(value.id);
                    before.push(value);
                }
                ListEdit::Move { .. } => {}
            }
        }
    }
    if touched.is_empty() {
        return Ok(());
    }
    let now: BTreeMap<ObjectId, &LoopData> = shapes
        .iter()
        .filter(|s| touched.contains(&s.id))
        .map(|s| (s.id, s))
        .collect();
    let ops: HashSet<OperationId> = d.ops.get().iter().map(|o| o.id).collect();
    let mut layers: HashSet<LayerId> = d.layers.get().iter().map(|l| l.id).collect();
    layers.insert(LayerId::FIRST);
    let groups: HashSet<i64> = d.groups.get().iter().map(|g| g.id).collect();
    let arrays: HashSet<i64> = d.arrays.get().iter().map(|a| a.id).collect();
    // ids of Parts, their shapes, instances, nested instances and sheets: a new shape id must not collide with them
    let others: HashSet<ObjectId> = d
        .parts
        .get()
        .iter()
        .flat_map(|p| {
            std::iter::once(p.id)
                .chain(p.loops.iter().map(|s| s.id))
                .chain(p.children.iter().map(|c| c.id))
        })
        .chain(d.instances.get().iter().map(|i| i.id))
        .chain(d.sheets.get().iter().map(|s| s.id))
        .collect();
    for shape in now.values() {
        if !shape.id.is_real() {
            return Err(EditError::InvalidId("objects"));
        }
        if others.contains(&shape.id) {
            return Err(EditError::DuplicateId("objects"));
        }
        if shape.id.get() > sid {
            return Err(EditError::InvalidShapeCounter);
        }
        reference(
            shape.ops.iter().all(|op| ops.contains(op)),
            "shape operation",
        )?;
        reference(shape.lay.is_none_or(|l| layers.contains(&l)), "shape layer")?;
        reference(shape.start.is_none_or(|s| has(shape, &s)), "start point")?;
        reference(shape.grp.is_none_or(|g| groups.contains(&g)), "shape group")?;
        reference(
            shape.arr.is_none_or(|a| arrays.contains(&a)),
            "array original",
        )?;
    }
    // manual tabs on a touched shape: the shape is still there and still uses the operation
    for op in d.ops.get() {
        if let Some(tabs) = &op.p.tab_pts {
            for t in tabs.iter().filter(|t| touched.contains(&t.s)) {
                reference(
                    (now.get(&t.s)).is_some_and(|s| s.uses_operation(op.id) && has(s, &t.place)),
                    "operation tab",
                )?;
            }
        }
    }
    // an array whose original went or left it keeps at least one original
    let left: HashSet<i64> = before
        .iter()
        .filter_map(|s| s.arr)
        .filter(|a| !now.values().any(|s| s.arr == Some(*a)))
        .collect();
    if !left.is_empty() {
        let used: HashSet<i64> = shapes
            .iter()
            .filter_map(|s| s.arr)
            .chain(d.instances.get().iter().filter_map(|i| i.arr))
            .filter(|a| left.contains(a))
            .collect();
        reference(used == left, "array original")?;
    }
    Ok(())
}
