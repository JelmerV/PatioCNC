//! Where the plug of a linked inlay is cut: on a sheet, or beside its pocket.
use super::{members, pocket_outlines, scope, Feature};
use crate::ids::{ObjectId, OperationId};
use crate::model::{ProjectData, ShapeGroup};

/// Whether `plug_id` is the linked plug of `pocket_id`, on the drawing or in a group.
pub(crate) fn is_plug(d: &ProjectData, pocket_id: OperationId, plug_id: OperationId) -> bool {
    let this = |g: &ShapeGroup| matches!(&g.linked, Some(Feature::InlayPlug { pocket, plug, .. }) if *pocket == pocket_id && *plug == plug_id);
    d.groups.iter().any(this) || d.parts.iter().any(|p| p.groups.iter().any(this))
}

/// Puts a linked plug on `sheet` or beside its pocket, as `put_plug_on_sheet` does for an unlinked
/// plug: beside the pocket it sits 10 mm to the right of it (and moves with it from then on); on a sheet its
/// centre is `centre` from the sheet's corner. In a group this is so in the group's own directions. Returns false, changing nothing, when no
/// linked feature, on the drawing or in a group, holds this pocket and plug.
pub(crate) fn move_plug(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    sheet: Option<ObjectId>,
    centre: Option<[f64; 2]>,
) -> bool {
    let this = |f: &Feature| matches!(f, Feature::InlayPlug { pocket, plug, .. } if *pocket == pocket_id && *plug == plug_id);
    let op = d.ops.iter().position(|o| o.id == plug_id);
    let was = op.and_then(|op| d.ops[op].p.sheet);
    if was == sheet {
        return d.groups.iter().any(|g| g.linked.as_ref().is_some_and(this))
            || (d.parts.iter())
                .any(|p| p.groups.iter().any(|g| g.linked.as_ref().is_some_and(this)));
    }
    let mut found = false;
    scope::each_with(d, this, |d| {
        found = true;
        let to = match centre {
            // the offset from the pocket's centre to the plug's, as the unlinked plug is mirrored and moved by its width + 10 mm
            None => pocket_outlines(d, pocket_id)
                .ok()
                .and_then(crate::shapes::bbox_many)
                .map_or([0.0, 0.0], |[x0, _, x1, _]| [(x1 - x0) + 10.0, 0.0]),
            Some(centre) => centre,
        };
        if op.is_none() {
            return;
        }
        let mut features = d.groups.iter_mut().filter_map(|g| g.linked.as_mut());
        if let Some(Feature::InlayPlug {
            center_mm,
            turn_deg,
            ..
        }) = features.find(|f| this(f))
        {
            (*center_mm, *turn_deg) = (to, None);
        }
    });
    if let (true, Some(op)) = (found, op) {
        d.ops[op].p.sheet = sheet;
    }
    found
}

/// The sheet plug operation `plug` was put on goes: the plug stays where it is drawn, from now on at its distance from the pocket.
pub(crate) fn leave_sheet(d: &mut ProjectData, plug: OperationId) {
    let this = |f: &Feature| matches!(f, Feature::InlayPlug { plug: p, .. } if *p == plug);
    scope::each_with(d, this, |d| {
        let centre = |b: [f64; 4]| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let found = d.groups.iter().find_map(|g| match &g.linked {
            Some(f @ Feature::InlayPlug { pocket, .. }) if this(f) => Some((g.id, *pocket)),
            _ => None,
        });
        let Some((group, pocket)) = found else { return };
        let from = (pocket_outlines(d, pocket).ok()).and_then(crate::shapes::bbox_many);
        let now = crate::shapes::bbox_many(members(d, group));
        let (Some(from), Some(now)) = (from.map(centre), now.map(centre)) else {
            return;
        };
        for g in d.groups.iter_mut().filter(|g| g.id == group) {
            if let Some(Feature::InlayPlug { center_mm, .. }) = &mut g.linked {
                *center_mm = [now[0] - from[0], now[1] - from[1]];
            }
        }
    });
    for o in d.ops.iter_mut().filter(|o| o.id == plug) {
        o.p.sheet = None;
    }
}
