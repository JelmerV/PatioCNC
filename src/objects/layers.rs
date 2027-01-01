//! What is done with a layer as a whole: selecting what is on it, moving shapes to it, and deleting it.
use crate::i18n::n_;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use std::collections::{HashMap, HashSet};

/// Whether objects can be moved onto this layer.
pub fn layer_accepts_objects(d: &ProjectData, target: LayerId) -> bool {
    d.layers
        .iter()
        .find(|l| l.id == target)
        .map_or(target == LayerId::FIRST, |l| !l.locked && !l.hidden)
}

/// What a move of `shapes` to another layer moves: loose shapes, and shapes of groups by their own ids, which then move in every copy
/// of the group; a text or linked feature as a whole. Or why nothing moves: hidden or locked shapes stay on their layer, and a placed
/// group as a whole has none.
pub fn layer_move_sources(
    d: &ProjectData,
    shapes: &[ObjectId],
) -> Result<HashSet<ObjectId>, &'static str> {
    if shapes.is_empty() {
        return Err(n_("Select a shape first"));
    }
    let asked: Selection = shapes.iter().copied().collect();
    let mut unit = Selection::new();
    let places =
        std::iter::once((None, &d.loops)).chain(d.parts.iter().map(|p| (Some(p.id), &p.loops)));
    for (scope, loops) in places {
        if loops.iter().any(|l| asked.contains(&l.id)) {
            unit.extend(crate::why::groups::whole(d, scope, &asked));
        }
    }
    let mut placed = (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children));
    if placed.any(|i| asked.contains(&i.id)) || !asked.is_subset(&unit) {
        return Err(n_("A whole group is on no layer, its shapes are: click a layer to select its shapes, or double-click the group and select them there."));
    }
    let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
    let mut here = all.filter(|l| unit.contains(&l.id));
    if here.any(|l| d.shape_hidden(l)) {
        return Err(n_(
            "Something in the selection is hidden: show it or its layer first.",
        ));
    }
    if crate::locks::selection(d, &unit) {
        return Err(crate::why::LOCKED);
    }
    Ok(unit.into_iter().collect())
}

/// Why `shapes` do not move to layer `target`.
pub fn layer_move_why(d: &ProjectData, shapes: &[ObjectId], target: LayerId) -> crate::why::Reason {
    if !layer_accepts_objects(d, target) {
        return Some(n_(
            "This layer is hidden or locked: show and unlock it first.",
        ));
    }
    layer_move_sources(d, shapes).err()
}

/// Whether a shape among `shapes` is in a group with linked copies, which move to the other layer with it.
pub fn in_linked_copies(d: &ProjectData, shapes: &[ObjectId]) -> bool {
    let counts = crate::nesting::placed_counts(d, |_| true);
    let elsewhere = crate::nesting::elsewhere(d);
    d.parts.iter().any(|p| {
        let linked = counts.get(&p.id).is_some_and(|n| *n > 1) || elsewhere.contains(&p.id);
        linked && p.loops.iter().any(|l| shapes.contains(&l.id))
    })
}

/// The shapes `ids` stand for: a shape itself, a placed group everything in it.
pub fn shapes_in(d: &ProjectData, ids: &[ObjectId]) -> Vec<ObjectId> {
    let ids: HashSet<ObjectId> = ids.iter().copied().collect();
    let placed = (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children));
    let of = placed.filter(|i| ids.contains(&i.id)).map(|i| i.part);
    let held = crate::nesting::reachable_from(d, of);
    let loose = d.loops.iter().filter(|l| ids.contains(&l.id));
    let inside = d.parts.iter().flat_map(|p| {
        let all = held.contains(&p.id);
        let ids = &ids;
        (p.loops.iter()).filter(move |l| all || ids.contains(&l.id))
    });
    loose.chain(inside).map(|l| l.id).collect()
}

/// Everything on layer `layer`, in placed groups too.
fn on_layer(d: &ProjectData, layer: LayerId) -> Selection {
    let used = crate::nesting::used(d);
    let inside = d.parts.iter().filter(|p| used.contains(&p.id));
    (d.loops.iter().chain(inside.flat_map(|p| &p.loops)))
        .filter(|l| d.layer_of(l) == layer)
        .map(|l| l.id)
        .collect()
}

/// Why an operation of `kind` cannot be added for everything on layer `layer`.
pub fn layer_operation_why(d: &ProjectData, layer: LayerId, kind: OpKind) -> crate::why::Reason {
    let all = on_layer(d, layer);
    if all.is_empty() {
        return Some(n_("There is nothing on this layer"));
    }
    crate::why::add_operation(d, &all, kind)
}

/// Adds an operation that cuts everything on layer `layer`, also what is drawn on it later. True when it did.
pub fn add_layer_operation(d: &mut ProjectData, layer: LayerId, kind: OpKind) -> bool {
    if layer_operation_why(d, layer, kind).is_some() {
        return false;
    }
    let id = d.new_operation_id();
    let mut p = crate::shapes::new_op_params(d, &on_layer(d, layer), kind);
    crate::flute::unflipped(&mut p);
    p.layers = vec![layer];
    // tabs placed by hand on what the last operation cuts are none for this one: it starts with even ones
    p.tab_pts = None;
    d.ops.push(Operation {
        name: String::new(),
        id,
        p,
    });
    d.act = Some(id);
    true
}

/// Moves whole selection units onto an available layer. Returns whether any shape moved.
pub fn move_to_layer(d: &mut ProjectData, shapes: &[ObjectId], layer_id: LayerId) -> bool {
    if !layer_accepts_objects(d, layer_id) {
        return false;
    }
    let Ok(unit) = layer_move_sources(d, shapes) else {
        return false;
    };
    let lay = (layer_id != LayerId::FIRST).then_some(layer_id);
    let mut changed = false;
    let inside = d.parts.iter_mut().flat_map(|p| &mut p.loops);
    for l in d.loops.iter_mut().chain(inside) {
        if unit.contains(&l.id) && l.lay != lay {
            l.lay = lay;
            changed = true;
        }
    }
    changed
}

/// Operation membership changes, counted per machinable shape including expanded copies.
pub fn assignment_changes(
    before: &ProjectData,
    after: &ProjectData,
) -> Vec<(OperationId, usize, usize)> {
    if before
        .ops
        .iter()
        .chain(&after.ops)
        .all(|o| o.p.layers.is_empty())
    {
        return Vec::new();
    }
    let before = crate::expand::cutting(before);
    let after = crate::expand::cutting(after);
    let mut membership = HashSet::new();
    for l in &before.loops {
        membership.extend(
            before
                .ops
                .iter()
                .filter(|o| l.uses_operation(o.id))
                .map(|o| (o.id, l.id)),
        );
    }
    let mut added = HashMap::<_, usize>::new();
    for l in &after.loops {
        for o in after.ops.iter().filter(|o| l.uses_operation(o.id)) {
            if !membership.remove(&(o.id, l.id)) {
                *added.entry(o.id).or_default() += 1;
            }
        }
    }
    let mut removed = HashMap::<_, usize>::new();
    for (op, _) in membership {
        *removed.entry(op).or_default() += 1;
    }
    before
        .ops
        .iter()
        .filter_map(|o| {
            let added = added.remove(&o.id).unwrap_or_default();
            let removed = removed.remove(&o.id).unwrap_or_default();
            (added != 0 || removed != 0).then_some((o.id, added, removed))
        })
        .collect()
}

/// Everything visible on layer `layer_id`: the loose shapes, a text or linked feature as a whole, and the shapes of placed groups at
/// any depth, each by its own id. That id stands for the shape in every copy of the group: what is done with it, as an operation or
/// another layer, is done in all of them. A shape that no visible copy shows is left out.
pub fn select_layer(d: &ProjectData, layer_id: LayerId) -> Selection {
    if d.layer_hidden(layer_id) {
        return Selection::new();
    }
    let on_layer = |l: &&LoopData| !l.hide && d.layer_of(l) == layer_id;
    let units = crate::selection::Units::new(d);
    let mut out = Selection::new();
    for l in d.loops.iter().filter(on_layer) {
        if !out.contains(&l.id) {
            out.extend(units.resolve(&[l.id]));
        }
    }
    // a unit can have hidden members
    let hidden = d.loops.iter().filter(|l| d.shape_hidden(l));
    for l in hidden {
        out.remove(&l.id);
    }
    let shown = crate::nesting::placed_counts(d, |i| !i.hide);
    let parts = d.parts.iter().filter(|p| shown.contains_key(&p.id));
    out.extend(parts.flat_map(|p| p.loops.iter().filter(on_layer).map(|l| l.id)));
    out
}

/// Deleting a layer relocates its contents to the first layer, so their locks apply here too.
pub fn can_delete_layer(d: &ProjectData, layer_id: LayerId) -> bool {
    layer_id != LayerId::FIRST
        && d.layers.iter().any(|l| l.id == layer_id && !l.locked)
        && !d.layer_locked(LayerId::FIRST)
        && d.loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.loops))
            .filter(|l| l.lay == Some(layer_id))
            .all(|l| !crate::document::loop_locked_ref_in(d, l))
}

/// Deletes layer `layer_id` (refusing Layer 0), moving its shapes to Layer 0, cleaning layer-based operations,
/// and updating `active_layer` if needed. Returns `true` when the layer was removed.
pub fn delete_layer(d: &mut ProjectData, layer_id: LayerId) -> bool {
    can_delete_layer(d, layer_id) && d.remove_layer(layer_id)
}
