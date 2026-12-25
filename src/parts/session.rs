//! What the group editor's drawing holds beside the shapes of its Part, and where that goes when the Part is written back
//! ([`super::commit_session`]).
use super::to_local;
use crate::ids::{ObjectId, OperationId};
use crate::model::{OpenedGroup, Operation, PartDef, PartInstance, ProjectData};
use crate::nesting::{self, compose};
use crate::parts::canonical_rot;
use std::collections::{BTreeSet, HashSet};

/// The groups in `p`, which `inst` places in `d`, as placed groups of the editor's drawing `s`, with their definitions, the order they
/// are cut in, and which of them the project also has elsewhere.
pub(super) fn place_children(
    s: &mut ProjectData,
    d: &ProjectData,
    inst: &PartInstance,
    p: &PartDef,
) {
    let held = nesting::reachable_from(d, p.children.iter().map(|c| c.part));
    s.parts.retain(|p| held.contains(&p.id));
    // hidden, locked or not cut goes for the one it was set on; the opened group is not one of them there
    let placed = |c: &PartInstance| PartInstance {
        hide: c.hide,
        skip: c.skip,
        lock: c.lock,
        ..compose(inst, c)
    };
    s.instances = p.children.iter().map(placed).collect();
    s.opened = Some(Box::new(OpenedGroup {
        at: inst.clone(),
        outside: outside(d, p.id, &held),
        ops: ops_outside(d, p.id),
        tabs: Default::default(),
    }));
    if !d.cut_order.is_empty() && !s.instances.is_empty() {
        // the list of shapes stays the Part's own
        let own = s.loops.clone();
        crate::cut_order::keep(d, s, &Default::default(), None);
        s.loops = own;
    }
}

/// The operations that cut something of `d` outside the group `part`.
fn ops_outside(d: &ProjectData, part: ObjectId) -> BTreeSet<OperationId> {
    let others = d.instances.iter().filter(|i| i.part != part);
    let placed = nesting::reachable_from(d, others.map(|i| i.part));
    let parts = (d.parts.iter()).filter(|p| p.id != part && placed.contains(&p.id));
    let shapes: Vec<_> = d.loops.iter().chain(parts.flat_map(|p| &p.loops)).collect();
    let cuts = |o: &&Operation| shapes.iter().any(|l| d.op_cuts(o, l));
    let above = d.opened.iter().flat_map(|o| o.ops.iter().copied());
    (d.ops.iter().filter(cuts).map(|o| o.id))
        .chain(above)
        .collect()
}

/// The definitions `held` in the group `part` that `d` places outside it as well, with all they hold.
fn outside(d: &ProjectData, part: ObjectId, held: &HashSet<ObjectId>) -> BTreeSet<ObjectId> {
    if held.is_empty() {
        return BTreeSet::new();
    }
    let used = nesting::used(d);
    let elsewhere = |p: &&PartDef| used.contains(&p.id) && p.id != part && !held.contains(&p.id);
    let placed = (d.instances.iter())
        .chain((d.parts.iter().filter(elsewhere)).flat_map(|p| &p.children))
        .map(|i| i.part);
    let shared = placed.chain(nesting::elsewhere(d));
    nesting::reachable_from(d, shared.filter(|id| held.contains(id)))
        .into_iter()
        .collect()
}

/// The groups of the editor's drawing `sub` as those in `d.parts[k]`, which `inst` places, with their definitions. One left as it was
/// `opened` keeps its values to the last digit. A definition the editor no longer uses goes when nothing else does either.
pub(super) fn take_children(
    d: &mut ProjectData,
    k: usize,
    inst: &PartInstance,
    opened: &ProjectData,
    sub: &ProjectData,
) {
    let own = &d.parts[k].children;
    let children = (sub.instances.iter())
        .map(|w| {
            let same = opened.instances.iter().position(|o| o == w);
            let kept = same.and_then(|n| own.get(n)).cloned();
            kept.unwrap_or_else(|| inside(inst, w))
        })
        .collect();
    d.parts[k].children = children;
    for p in &sub.parts {
        match d.parts.iter_mut().find(|own| own.id == p.id) {
            Some(own) if own != p => own.clone_from(p),
            Some(_) => {}
            None => d.parts.push(p.clone()),
        }
    }
    let gone = |p: &PartDef| sub.parts.iter().all(|now| now.id != p.id);
    let gone: HashSet<ObjectId> = (opened.parts.iter().filter(|p| gone(p)))
        .map(|p| p.id)
        .collect();
    if !gone.is_empty() {
        let used = nesting::used(d);
        d.parts
            .retain(|p| !gone.contains(&p.id) || used.contains(&p.id));
    }
}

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

/// Gives the project what the editor changed (`opened`: as it was opened) of what is not the Part's, the sheets and what belongs to the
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
        // the boards of plugs: `sheets::plugs`
        sheets: _,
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
        opened: _,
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
