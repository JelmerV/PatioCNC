//! Identity and reference checks for a finished typed batch. Import repairs remain
//! permissive. A typed writer must include any resulting reference edits explicitly.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::ids::{LayerId, ObjectId, OperationId, EXPANDED_ID};
use crate::model::{LoopData, ShapeGroup};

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
    let ids =
        unique(
            shapes
                .iter()
                .map(|s| s.id)
                .chain(parts.iter().flat_map(|part| {
                    std::iter::once(part.id).chain(part.loops.iter().map(|s| s.id))
                }))
                .chain(instances.iter().map(|i| i.id)),
            ObjectId::is_real,
            "objects",
        )?;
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
                        .is_some_and(|s| s.uses_operation(op.id))
                }),
                "operation tab",
            )?;
        }
    }

    let used_parts: HashSet<_> = instances.iter().map(|i| i.part).collect();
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
                    .is_some_and(|shape| shape.uses_operation(t.op))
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
