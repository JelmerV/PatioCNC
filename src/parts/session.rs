//! What the Part editor's drawing holds beside the shapes of its Part, and where that goes when the Part is written back
//! ([`super::commit_session`]).
use super::to_local;
use crate::cut_order::{self, COPIES};
use crate::ids::ObjectId;
use crate::model::{PartInstance, ProjectData};
use crate::parts::canonical_rot;
use std::collections::HashSet;

/// `sub` with its live arrays as shapes and groups of their own: a group can be the original of a live array, but not hold one.
pub(super) fn without_arrays(sub: &mut ProjectData) {
    let live: Vec<i64> = sub.arrays.iter().map(|g| g.id).collect();
    for id in live {
        crate::arrays::flatten(sub, id);
    }
}

/// `placed`, an instance on the stock, in the coordinates `inst` places: what [`crate::nesting::compose`] places there again.
pub(super) fn inside(inst: &PartInstance, placed: &PartInstance) -> PartInstance {
    let [x, y] = to_local(inst, [placed.x, placed.y]);
    PartInstance {
        x,
        y,
        rot_deg: canonical_rot(match inst.mirror {
            true => inst.rot_deg - placed.rot_deg,
            false => placed.rot_deg - inst.rot_deg,
        }),
        mirror: inst.mirror != placed.mirror,
        arr: None,
        ..placed.clone()
    }
}

/// The project's cutting order with the shapes of the Part that instance `inst` places in the order of the editor, for the shapes
/// that went into a group there: those the project's order names keep their place. None when no group was made.
pub(super) fn order(
    d: &ProjectData,
    inst: &PartInstance,
    sub: &ProjectData,
) -> Option<Vec<ObjectId>> {
    if sub.instances.is_empty() || cut_order::oldest_placement(d, inst.part) != Some(inst.id) {
        return None;
    }
    let mut order = cut_order::explicit(d);
    let at = order.iter().position(|id| *id == inst.id)?;
    let named: HashSet<ObjectId> = order.iter().copied().collect();
    let own = cut_order::explicit(sub);
    let own = own
        .into_iter()
        .filter(|id| *id != COPIES && !named.contains(id));
    order.splice(at..at, own);
    Some(order)
}

/// Gives the project what the editor changed (`opened`: as it was opened) of what is not the Part's, the stock and what belongs to the
/// operations and layers left out: the caller sees to those.
pub(super) fn carry_over(d: &mut ProjectData, opened: &ProjectData, sub: &ProjectData) {
    // every field is named, so a new one has to be decided on here
    let ProjectData {
        // `commands::parts::commit_session`: generated shapes follow the thickness
        stock: _,
        job,
        machine,
        tools,
        clamps,
        backdrop,
        relief,
        notes,
        act,
        hidden_ops,
        // written back with the Part
        ops: _,
        oid: _,
        loops: _,
        groups: _,
        layers: _,
        active_layer: _,
        arrays: _,
        parts: _,
        instances: _,
        cut_order: _,
        sid: _,
    } = sub;
    fn set<T: PartialEq + Clone>(to: &mut T, was: &T, now: &T) {
        if was != now {
            to.clone_from(now);
        }
    }
    set(&mut d.job, &opened.job, job);
    set(&mut d.machine, &opened.machine, machine);
    set(&mut d.tools, &opened.tools, tools);
    set(&mut d.clamps, &opened.clamps, clamps);
    set(&mut d.backdrop, &opened.backdrop, backdrop);
    set(&mut d.relief, &opened.relief, relief);
    set(&mut d.notes, &opened.notes, notes);
    set(&mut d.act, &opened.act, act);
    set(&mut d.hidden_ops, &opened.hidden_ops, hidden_ops);
}
