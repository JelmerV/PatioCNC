//! The plug of an inlay whose plug is not linked (`super::linked` has the linked ones): made again when it changes places.
use super::{bbox_many, mirror_x, translate, with_fresh_ids};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartInstance, ProjectData};
use crate::nesting::Defs;

/// The shapes of operation `op` as they are cut (`expand::for_cutting`), in drawing order: the top-level ones and those of the Part
/// instances that are cut, but not the copies of live arrays (an inlay has one placement).
pub(super) fn pocket_shapes(d: &ProjectData, op: OperationId) -> Vec<LoopData> {
    let e = crate::expand::for_cutting(d);
    e.as_ref()
        .loops
        .iter()
        .zip(&e.provenance)
        .filter(|(l, r)| r.cell.is_none() && l.uses_operation(op))
        .map(|(l, _)| l.clone())
        .collect()
}

/// Moves an inlay's plug between "beside the pocket on the main stock" (`piece` = None) and "on a separate piece of stock".
/// The plug's shapes are made again from the pocket's closed shapes, mirrored: beside the selection (10 mm to the right) on the
/// main stock, or at the pocket's own place on the piece. The plug operation gets or loses its piece. A plug in a group is made
/// again in that group.
/// Shapes are removed and added, so indices of later shapes change; the caller fixes the selection.
pub fn put_plug_on_piece(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    piece: Option<crate::model::PlugPiece>,
) {
    if super::linked::move_plug(d, pocket_id, plug_id, &piece) {
        return;
    }
    let home = group_with(d, plug_id);
    let mut gone = remove_plugs(&mut d.loops, plug_id);
    let mut emptied = vec![];
    for p in &mut d.parts {
        let own = remove_plugs(&mut p.loops, plug_id);
        p.tabs.retain(|t| t.op != plug_id && !own.contains(&t.s));
        if !own.is_empty() && p.loops.is_empty() && p.children.is_empty() {
            emptied.push(p.id);
        }
        gone.extend(own);
    }
    for o in &mut d.ops {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| !gone.contains(&t.s));
        }
    }
    // the pocket as it is cut: its top-level shapes, or those of the one Part instance that is cut
    let pocket = pocket_shapes(d, pocket_id);
    if let Some(b) = bbox_many(pocket.iter()) {
        let (cx, w) = ((b[0] + b[2]) / 2.0, b[2] - b[0]);
        let (dx, dy) = match &piece {
            Some(pc) => (pc.x, pc.y),
            None => (w + 10.0, 0.0),
        };
        let copies: Vec<LoopData> = pocket
            .into_iter()
            .filter(|l| l.closed())
            .map(|mut l| {
                mirror_x(&mut l, cx);
                translate(&mut l, dx, dy);
                l.set_operation(Some(plug_id));
                l
            })
            .collect();
        with_fresh_ids(d, |d| match home {
            Some((k, inst)) => {
                let own = copies.iter().map(|l| crate::parts::shape_local(&inst, l));
                d.parts[k].loops.extend(own);
            }
            None => d.loops.extend(copies),
        });
    }
    // a group that held nothing but the plug
    emptied.retain(|id| d.parts.iter().any(|p| p.id == *id && p.loops.is_empty()));
    for id in emptied {
        crate::nesting::remove_definition(d, id);
        crate::arrays::prune(d);
    }
    if let Some(o) = d.ops.iter_mut().find(|o| o.id == plug_id) {
        o.p.piece = piece;
    }
}

/// Takes the shapes only operation `plug` cuts out of `loops`, and the operation off the others. Returns the ids of those that went.
fn remove_plugs(loops: &mut Vec<LoopData>, plug: OperationId) -> Vec<ObjectId> {
    let mut gone = vec![];
    // by what they are: shapes made in code can still share id 0, and an unrelated shape must not go with them
    loops.retain_mut(|l| {
        let own = l.uses_operation(plug) && l.ops.len() == 1;
        if own {
            gone.push(l.id);
        }
        l.remove_operation(plug);
        !own
    });
    gone
}

/// The one group that holds every plug shape of operation `plug`, as an index in the definitions with the instance that places it;
/// none when one is on the drawing, or they are in several groups.
fn group_with(d: &ProjectData, plug: OperationId) -> Option<(usize, PartInstance)> {
    let has = |loops: &[LoopData]| loops.iter().any(|l| l.uses_operation(plug));
    if has(&d.loops) {
        return None;
    }
    let mut held = (0..d.parts.len()).filter(|&k| has(&d.parts[k].loops));
    let k = held.next().filter(|_| held.next().is_none())?;
    let defs = Defs::new(d);
    let places: Vec<PartInstance> = (d.instances.iter())
        .flat_map(|top| defs.levels(top))
        .filter(|l| l.part.id == d.parts[k].id)
        .map(|l| l.place.into_owned())
        .collect();
    let at = places.iter().find(|i| !i.skip).or(places.first())?;
    Some((k, at.clone()))
}
