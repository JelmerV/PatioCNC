//! What a lock holds in place: the one rule for loose shapes, placed groups and the shapes in them, asked by every command that
//! moves, turns, mirrors, resizes or deletes the selection.
//!
//! A loose shape is locked by its own lock, its layer's or its imported drawing's. A placed group moves as one object, so it is locked
//! by its own lock (its row in the object list) or as soon as one of its shapes, at any depth, is on a locked layer. A lock left on a
//! shape or a group inside it does not count: only the group's row and the layers have a lock to take off again.
use crate::ids::ObjectId;
use crate::model::{LoopData, PartDef, PartInstance, ProjectData};
use crate::nesting;
use crate::selection::Selection;
use std::collections::HashMap;

/// A loose shape is locked: itself, its layer or its imported drawing.
pub fn shape(d: &ProjectData, l: &LoopData) -> bool {
    d.shape_locked(l)
        || l.grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.locked))
}

fn any_locked_layer(d: &ProjectData) -> bool {
    d.layers.iter().any(|l| l.locked)
}

/// How much of each Part, the groups in it included, is on locked layers: (something, everything). Empty when no layer is locked.
fn on_locked_layers(d: &ProjectData) -> HashMap<ObjectId, (bool, bool)> {
    if !any_locked_layer(d) {
        return HashMap::new();
    }
    let own = |p: &PartDef| {
        let mut locked = p.loops.iter().map(|l| d.layer_locked(d.layer_of(l)));
        (locked.clone().any(|x| x), locked.all(|x| x))
    };
    nesting::gathered(d, own, |all, inner| {
        *all = (all.0 || inner.0, all.1 && inner.1)
    })
}

/// Tells of a placed group whether a shape in it is on a locked layer.
pub fn by_layer(d: &ProjectData) -> impl Fn(&PartInstance) -> bool {
    let on = on_locked_layers(d);
    move |i| on.get(&i.part).is_some_and(|(any, _)| *any)
}

/// Tells of a placed group whether a selection box leaves it out, as it leaves out locked shapes: locked itself, or on locked layers
/// entirely.
pub fn left_by_box(d: &ProjectData) -> impl Fn(&PartInstance) -> bool {
    let on = on_locked_layers(d);
    move |i| i.lock || on.get(&i.part).is_some_and(|(any, all)| *any && *all)
}

/// The selected placed groups that are locked: themselves, or by the layer of a shape in them.
pub fn instances(d: &ProjectData, sel: &Selection) -> Selection {
    let by_layer = by_layer(d);
    let chosen = d.instances.iter().filter(|i| sel.contains(&i.id));
    chosen
        .filter(|i| i.lock || by_layer(i))
        .map(|i| i.id)
        .collect()
}

/// A shape of a group is locked: its layer, or every placement of the group (one that is free can still be worked on).
fn feature(d: &ProjectData, part: ObjectId, l: &LoopData) -> bool {
    if any_locked_layer(d) && d.layer_locked(d.layer_of(l)) {
        return true;
    }
    if !d.instances.iter().any(|i| i.lock) {
        return false;
    }
    let mut placed = (d.instances.iter())
        .filter(|i| nesting::reachable_from(d, [i.part]).contains(&part))
        .peekable();
    placed.peek().is_some() && placed.all(|i| i.lock)
}

/// The shape `id` is locked, loose or in a group.
pub fn by_id(d: &ProjectData, id: ObjectId) -> bool {
    if let Some(l) = d.loops.iter().find(|l| l.id == id) {
        return shape(d, l);
    }
    d.parts.iter().any(|p| {
        let l = p.loops.iter().find(|l| l.id == id);
        l.is_some_and(|l| feature(d, p.id, l))
    })
}

/// Something in the selection is locked: a loose shape, a placed group or a shape of one.
pub fn selection(d: &ProjectData, sel: &Selection) -> bool {
    if sel.is_empty() {
        return false;
    }
    let loose = d.loops.iter().filter(|l| sel.contains(&l.id));
    loose.into_iter().any(|l| shape(d, l))
        || !instances(d, sel).is_empty()
        || d.parts.iter().any(|p| {
            let picked = p.loops.iter().filter(|l| sel.contains(&l.id));
            picked.into_iter().any(|l| feature(d, p.id, l))
        })
}

/// What Delete leaves of the selection because it is locked, and how many shapes that is (those of a group counted at each place).
pub fn kept_from_delete(d: &ProjectData, sel: &Selection) -> (Selection, usize) {
    let mut kept = instances(d, sel);
    let defs = nesting::Defs::new(d);
    let placed = d.instances.iter().filter(|i| kept.contains(&i.id));
    let mut count: usize = placed
        .flat_map(|i| defs.levels(i))
        .map(|level| level.part.loops.len())
        .sum();
    for l in &d.loops {
        if sel.contains(&l.id) && d.shape_locked(l) {
            kept.insert(l.id);
            count += 1;
        }
    }
    (kept, count)
}
