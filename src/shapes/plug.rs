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
/// shapes, mirrored: 10 mm to the right of them, or on the sheet at the place the pocket has on its own, moved in where the sheet is
/// smaller. On the pocket's own sheet it goes on the side of the pocket with room. A plug in a group is made again in that group. The sheet it leaves goes when nothing else is cut from it (`plugs::release`).
/// Shapes are removed and added, so indices of later shapes change; the caller fixes the selection.
///
/// Refused, with nothing changed, when there is no such sheet, no room for a new one, or no room beside the pocket on its own sheet.
pub fn put_plug_on_sheet(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    place: &PlugPlace,
) -> Result<(), SheetError> {
    let from = plugs::of_operation(d, pocket_id);
    let was = (d.ops.iter().find(|o| o.id == plug_id)).and_then(|o| o.p.sheet);
    let sheet = plugs::sheet_for(d, place)?;
    let pocket = bbox_many(pocket_shapes(d, pocket_id).iter());
    let to = sheet.and_then(|id| sheets::index_of(d, id));
    let own = to == Some(from);
    let by = match (pocket, to) {
        (Some(b), Some(to)) => Some(on_sheet(d, b, from, to)?),
        _ => None,
    };
    // a linked plug goes to the middle of a sheet, from its corner, but not over its own pocket
    let centre = to.and_then(|k| {
        let on = *sheets::all(d).get(k)?;
        Some(match (pocket, by) {
            (Some(b), Some([x, y])) if own => [
                (b[0] + b[2]) / 2.0 + x - on.x,
                (b[1] + b[3]) / 2.0 + y - on.y,
            ],
            _ => [on.stock.w / 2.0, on.stock.h / 2.0],
        })
    });
    if !super::linked::move_plug(d, pocket_id, plug_id, sheet, centre) {
        make_again(d, pocket_id, plug_id, by);
    }
    if let Some(o) = d.ops.iter_mut().find(|o| o.id == plug_id) {
        o.p.sheet = sheet;
    }
    if was != sheet {
        plugs::release(d, was, Some(plug_id));
    }
    Ok(())
}

/// How far a plug on sheet `to` lies from its pocket, with the box `b`, on sheet `from` (places in `sheets::all`).
fn on_sheet(d: &ProjectData, b: [f64; 4], from: usize, to: usize) -> Result<[f64; 2], SheetError> {
    let all = sheets::all(d);
    let sheet = |k: usize| all.get(k).ok_or(SheetError::Missing);
    let (from, to) = (sheet(from)?, sheet(to)?);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    if from.id == to.id {
        let r = to.rect();
        let sides = [
            [w + 10.0, 0.0],
            [-w - 10.0, 0.0],
            [0.0, h + 10.0],
            [0.0, -h - 10.0],
        ];
        let fits = |[x, y]: &[f64; 2]| {
            b[0] + x >= r[0] && b[1] + y >= r[1] && b[2] + x <= r[2] && b[3] + y <= r[3]
        };
        return (sides.into_iter().find(fits)).ok_or(SheetError::Pocket);
    }
    let along = |low: f64, side: f64, from: f64, to: f64, size: f64| {
        let place = (low - from).clamp(0.0, (size - side).max(0.0));
        ((to + place - low) * super::S).round() / super::S
    };
    Ok([
        along(b[0], w, from.x, to.x, to.stock.w),
        along(b[1], h, from.y, to.y, to.stock.h),
    ])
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
