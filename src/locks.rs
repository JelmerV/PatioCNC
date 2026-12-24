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
use std::collections::{HashMap, HashSet};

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

/// The definitions every placement of which is locked in the object list (one that is free can still be worked on), nested ones
/// included. Worked out once for all the shapes asked about: with many groups that takes long.
fn held_parts(d: &ProjectData) -> HashSet<ObjectId> {
    if !d.instances.iter().any(|i| i.lock) {
        return HashSet::new();
    }
    let placed = |lock: bool| {
        let chosen = d.instances.iter().filter(move |i| i.lock == lock);
        nesting::reachable_from(d, chosen.map(|i| i.part))
    };
    let free = placed(false);
    placed(true)
        .into_iter()
        .filter(|p| !free.contains(p))
        .collect()
}

/// A shape of a group is locked: its layer, or the group itself (`held`, from [`held_parts`]).
fn feature(d: &ProjectData, held: &HashSet<ObjectId>, part: &PartDef, l: &LoopData) -> bool {
    held.contains(&part.id) || d.layer_locked(d.layer_of(l))
}

/// The shape `id` is locked, loose or in a group.
pub fn by_id(d: &ProjectData, id: ObjectId) -> bool {
    if let Some(l) = d.loops.iter().find(|l| l.id == id) {
        return shape(d, l);
    }
    let own = |p: &PartDef| p.loops.iter().position(|l| l.id == id);
    let found = d.parts.iter().find_map(|p| Some((p, &p.loops[own(p)?])));
    found.is_some_and(|(p, l)| feature(d, &held_parts(d), p, l))
}

/// Something in the selection is locked: a loose shape, a placed group or a shape of one.
pub fn selection(d: &ProjectData, sel: &Selection) -> bool {
    if sel.is_empty() {
        return false;
    }
    let mut loose = d.loops.iter().filter(|l| sel.contains(&l.id));
    if loose.any(|l| shape(d, l)) || !instances(d, sel).is_empty() {
        return true;
    }
    let mut picked = (d.parts.iter())
        .flat_map(|p| p.loops.iter().map(move |l| (p, l)))
        .filter(|(_, l)| sel.contains(&l.id))
        .peekable();
    if picked.peek().is_none() {
        return false;
    }
    let held = held_parts(d);
    picked.any(|(p, l)| feature(d, &held, p, l))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parts, shapes};

    /// `n` groups of one shape, each placed once, the last one locked and, with `nested`, holding another; and their shapes.
    fn groups(n: usize, nested: bool) -> (ProjectData, Selection) {
        let mut d = shapes::blank_project().data;
        d.loops = (0..n)
            .map(|i| {
                let x = 20.0 * i as f64;
                shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, None)
            })
            .collect();
        crate::ids::normalize(&mut d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        for id in &all {
            parts::make_part(&mut d, &Selection::from([*id]), "").expect("a group");
        }
        if nested {
            let inner = d.instances.remove(0);
            let last = d.parts.last_mut().expect("a group");
            last.children.push(inner);
        }
        d.instances.last_mut().expect("a group").lock = true;
        (d, all)
    }

    #[test]
    fn many_groups_with_a_locked_one_are_gone_through_once() {
        for nested in [false, true] {
            let n = 300;
            let (d, all) = groups(n, nested);
            let held: Selection = (all.iter().copied().filter(|id| by_id(&d, *id))).collect();
            assert_eq!(held.len(), 1 + usize::from(nested));
            // the answer is no only after every shape was asked
            let free: Selection = all.difference(&held).copied().collect();
            nesting::REACHED.set(0);
            assert!(!selection(&d, &free));
            let work = nesting::REACHED.get();
            assert!(work <= 4 * n, "nested {nested}: {work} for {n} groups");
            assert!(selection(&d, &all));
        }
    }

    #[test]
    fn a_group_with_a_free_placement_is_not_held() {
        let (mut d, all) = groups(3, true);
        let id = *all.iter().next().expect("the nested shape");
        assert!(by_id(&d, id) && selection(&d, &Selection::from([id])));
        // the nested one placed on its own as well
        let part = parts::part_of_shape(&d, id).expect("its group").id;
        let mut free = d.instances[0].clone();
        (free.id, free.part, free.lock) = (crate::ids::fresh(&mut d), part, false);
        d.instances.push(free);
        assert!(!by_id(&d, id) && !selection(&d, &Selection::from([id])));
    }
}
