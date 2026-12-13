//! Derive the typed forward delta between two project states.
//! Used by `Document::edit`/`edit_continuous` as the private snapshot adapter.
//! The snapshot is transient: only the derived inverse is retained.

use std::collections::{HashMap, HashSet};

use crate::model::{
    GridArray, Layer, LoopData, Operation, PartDef, PartInstance, ProjectData, ShapeGroup,
};

use super::edit::{Change, ListEdit};

pub(crate) fn derive(before: &ProjectData, after: &ProjectData) -> Vec<Change> {
    let mut out = Vec::new();

    derive_shapes(before, after, &mut out);
    derive_groups(before, after, &mut out);
    derive_layers(before, after, &mut out);
    derive_arrays(before, after, &mut out);
    derive_parts(before, after, &mut out);
    derive_instances(before, after, &mut out);
    derive_operations(before, after, &mut out);

    if before.active_layer != after.active_layer {
        out.push(Change::SetActiveLayer(after.active_layer));
    }
    if before.backdrop != after.backdrop {
        out.push(Change::SetBackdrop(after.backdrop.clone()));
    }
    if before.relief != after.relief {
        out.push(Change::SetRelief(after.relief.clone()));
    }
    if before.stock != after.stock {
        out.push(Change::SetStock(after.stock.clone()));
    }
    if before.job != after.job {
        out.push(Change::SetJob(after.job.clone()));
    }
    if before.machine != after.machine {
        out.push(Change::SetMachine(Box::new(after.machine.clone())));
    }
    if before.tools != after.tools {
        out.push(Change::SetTools(after.tools.clone()));
    }
    if before.clamps != after.clamps {
        out.push(Change::SetClamps(after.clamps.clone()));
    }
    if before.notes != after.notes {
        out.push(Change::SetNotes(after.notes.clone()));
    }
    if before.act != after.act {
        out.push(Change::SetActiveOperation(after.act));
    }
    if before.hidden_ops != after.hidden_ops {
        out.push(Change::SetHiddenOperations(after.hidden_ops.clone()));
    }
    if before.sid != after.sid {
        out.push(Change::SetShapeCounter(after.sid));
    }
    if before.oid != after.oid {
        out.push(Change::SetOpCounter(after.oid));
    }

    out
}

fn derive_list<Id: Copy + Eq + std::hash::Hash, T: Clone + PartialEq>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> Id,
    wrap: impl Fn(ListEdit<Id, T>) -> Change,
    out: &mut Vec<Change>,
) {
    let before_by_id: HashMap<Id, &T> = before.iter().map(|value| (key(value), value)).collect();
    let after_ids: HashSet<Id> = after.iter().map(&key).collect();
    let mut staged_ids = Vec::with_capacity(after.len());

    for value in before {
        let id = key(value);
        if after_ids.contains(&id) {
            staged_ids.push(id);
        } else {
            out.push(wrap(ListEdit::Remove { id }));
        }
    }

    for (at, value) in after.iter().enumerate() {
        let id = key(value);
        if !before_by_id.contains_key(&id) {
            out.push(wrap(ListEdit::Insert {
                at,
                value: value.clone(),
            }));
            staged_ids.insert(at, id);
        } else if staged_ids.get(at) != Some(&id) {
            out.push(wrap(ListEdit::Move { id, to: at }));
            let from = staged_ids.iter().position(|staged| *staged == id);
            if let Some(from) = from {
                staged_ids.remove(from);
                staged_ids.insert(at, id);
            }
        }
    }

    for value in after {
        let id = key(value);
        if before_by_id.get(&id).is_some_and(|old| *old != value) {
            out.push(wrap(ListEdit::Replace {
                id,
                value: value.clone(),
            }));
        }
    }
}

fn derive_shapes(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.loops,
        &after.loops,
        |l: &LoopData| l.id,
        Change::Shape,
        out,
    );
}

fn derive_groups(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.groups,
        &after.groups,
        |g: &ShapeGroup| g.id,
        Change::Group,
        out,
    );
}

fn derive_layers(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.layers,
        &after.layers,
        |l: &Layer| l.id,
        Change::Layer,
        out,
    );
}

fn derive_arrays(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.arrays,
        &after.arrays,
        |a: &GridArray| a.id,
        Change::Array,
        out,
    );
}

fn derive_parts(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.parts,
        &after.parts,
        |p: &PartDef| p.id,
        Change::Part,
        out,
    );
}

fn derive_instances(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.instances,
        &after.instances,
        |i: &PartInstance| i.id,
        Change::Instance,
        out,
    );
}

fn derive_operations(before: &ProjectData, after: &ProjectData, out: &mut Vec<Change>) {
    derive_list(
        &before.ops,
        &after.ops,
        |o: &Operation| o.id,
        |edit| Change::Operation(Box::new(edit)),
        out,
    );
}

#[cfg(test)]
mod tests;
