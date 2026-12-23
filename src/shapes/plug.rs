//! The plug of an inlay whose plug is not linked (`super::linked` has the linked ones): made again when it changes places.
use super::{bbox_many, mirror_x, translate, with_fresh_ids};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::sheets::{self, plugs, PlugPlace, SheetError};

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

/// Puts an inlay's plug beside its pocket or on a sheet ([`PlugPlace`]). The plug's shapes are made again from the pocket's closed
/// shapes, mirrored: 10 mm to the right of them, or on the sheet at the place the pocket has on its own. A plug in a group is made
/// again in that group. The sheet it leaves goes when nothing else is cut from it (`plugs::release`).
/// Shapes are removed and added, so indices of later shapes change; the caller fixes the selection.
///
/// Refused, with nothing changed, when there is no such sheet or no room for a new one.
pub fn put_plug_on_sheet(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    place: &PlugPlace,
) -> Result<(), SheetError> {
    let from = plugs::of_operation(d, pocket_id);
    let was = (d.ops.iter().find(|o| o.id == plug_id)).and_then(|o| o.p.sheet);
    let sheet = plugs::sheet_for(d, place)?;
    if !super::linked::move_plug(d, pocket_id, plug_id, sheet) {
        let corner = |k: Option<usize>| {
            let all = sheets::all(d);
            k.and_then(|k| all.get(k)).map_or([0.0; 2], |s| [s.x, s.y])
        };
        let by = sheet.map(|id| {
            let (to, from) = (corner(sheets::index_of(d, id)), corner(Some(from)));
            [to[0] - from[0], to[1] - from[1]]
        });
        make_again(d, pocket_id, plug_id, by);
    }
    if let Some(o) = d.ops.iter_mut().find(|o| o.id == plug_id) {
        o.p.sheet = sheet;
    }
    if was != sheet {
        plugs::release(d, was, plug_id);
    }
    Ok(())
}

/// Makes an unlinked plug again from its pocket, moved `by`, or beside the pocket.
fn make_again(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    by: Option<[f64; 2]>,
) {
    let home = plugs::group_with(d, plug_id);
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
        let [dx, dy] = by.unwrap_or([w + 10.0, 0.0]);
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
