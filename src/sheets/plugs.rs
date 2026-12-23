//! The sheet an inlay's plug is put on. The pocket is cut from one sheet and the plug often from another: another wood, another
//! thickness. That sheet is an ordinary one. `OpParams::sheet` only says where the inlay commands put the plug, and a linked plug is
//! placed from that sheet's corner; what is cut from where is decided by where it lies, as for everything else.
use super::{all, index_of, layout, Places, SheetError, SheetView};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartInstance, ProjectData, Stock};
use crate::nesting::Defs;
use crate::opkind::OpKind;
use crate::{i18n::tr, parts, shapes};

/// Where an inlay command puts the plug.
#[derive(Clone, Debug, PartialEq)]
pub enum PlugPlace {
    /// 10 mm to the right of its pocket, and with it from then on.
    BesidePocket,
    /// A sheet of the project (`ObjectId::NONE`: the first).
    Sheet(ObjectId),
    /// A new sheet of its own, usually made from [`plug_stock`].
    New(Stock),
}

/// The sheet the plug of `o` was put on, if `o` is a plug that was put on one that is still there.
pub fn of_plug<'a>(d: &'a ProjectData, o: &Operation) -> Option<SheetView<'a>> {
    let id = o.p.sheet.filter(|_| o.p.kind == OpKind::Plug)?;
    all(d).get(index_of(d, id)?).copied()
}

/// The thickness `o` cuts: that of the sheet a plug was put on, else the first sheet's.
pub fn cut_thickness(d: &ProjectData, o: &Operation) -> f64 {
    of_plug(d, o).map_or(d.stock.t, |s| s.stock.t)
}

/// The board for a plug whose pocket is cut from `pocket`: as large and thick, with the same zero, in a contrasting wood.
pub fn plug_stock(pocket: &Stock) -> Stock {
    let mat = match pocket.mat.as_str() {
        "wood" => "darkwood",
        "darkwood" => "wood",
        other => other,
    };
    Stock {
        mat: mat.into(),
        cut: String::new(),
        name: tr("Plug").into(),
        ..pocket.clone()
    }
}

/// The first sheet with a shape that operation `op` cuts; the first of all when there is none.
pub fn of_operation(d: &ProjectData, op: OperationId) -> usize {
    if !super::several(d) {
        return 0;
    }
    let places = Places::new(d);
    let cut = crate::expand::for_cutting(d);
    (cut.as_ref().loops.iter())
        .filter(|l| l.uses_operation(op))
        .filter_map(|l| places.of(shapes::bbox(l)?))
        .min()
        .unwrap_or(0)
}

/// The sheet for `place`, added when it is a new one. `None`: beside the pocket.
pub(crate) fn sheet_for(
    d: &mut ProjectData,
    place: &PlugPlace,
) -> Result<Option<ObjectId>, SheetError> {
    match place {
        PlugPlace::BesidePocket => Ok(None),
        PlugPlace::Sheet(id) => {
            index_of(d, *id).ok_or(SheetError::Missing)?;
            Ok(Some(*id))
        }
        PlugPlace::New(stock) => {
            let at = layout::room_for(d, stock.w, stock.h)?;
            layout::add(d, stock.clone(), at, None).map(Some)
        }
    }
}

/// Brings the sheets that the Part editor made for linked plugs into the project (`parts::commit_session`), whose operations and shapes are
/// in it by now. The editor does not see the rest of the drawing, so a sheet that would touch something there gets another place; the plug
/// is made on it wherever it is.
pub(crate) fn from_session(d: &mut ProjectData, sub: &ProjectData) {
    for s in &sub.sheets {
        let put = |o: &&Operation| o.p.sheet == Some(s.id);
        let Some(op) = d.ops.iter().find(put).map(|o| o.id) else {
            continue;
        };
        if index_of(d, s.id).is_some() {
            continue;
        }
        let mut sheet = s.clone();
        if !layout::free(d, op, [s.x, s.y], &s.stock) {
            match layout::room_for(d, s.stock.w, s.stock.h) {
                Ok([x, y]) => (sheet.x, sheet.y) = (x, y),
                Err(_) => {
                    shapes::linked::leave_sheet(d, op);
                    continue;
                }
            }
        }
        d.sheets.push(sheet);
    }
}

/// Takes away sheet `id`, which plug operation `plug` was put on and has left, once nothing is cut from it: no other plug is put there and
/// no shape with another operation lies on it. What else lies there stays in the drawing. The first sheet always stays.
pub(crate) fn release(d: &mut ProjectData, id: Option<ObjectId>, plug: OperationId) {
    let Some(k) = id
        .filter(|id| !id.is_none() && !d.ops.iter().any(|o| o.p.sheet == Some(*id)))
        .and_then(|id| index_of(d, id))
    else {
        return;
    };
    let places = Places::new(d);
    let cut = crate::expand::for_cutting(d);
    let on = |b: [f64; 4]| places.of(b) == Some(k);
    // a linked plug is drawn where it goes only after this, so its own shapes say nothing
    let used = (cut.as_ref().loops.iter())
        .filter(|l| (d.ops.iter()).any(|o| o.id != plug && l.uses_operation(o.id)))
        .any(|l| shapes::bbox(l).is_some_and(on))
        || layout::relief_box(d).is_some_and(on);
    if !used {
        d.sheets.remove(k - 1);
    }
}

/// The one group that holds every shape of plug operation `plug`, as an index in the definitions with the instance that places it;
/// none when one is on the drawing, or they are in several groups.
pub(crate) fn group_with(d: &ProjectData, plug: OperationId) -> Option<(usize, PartInstance)> {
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

/// Moves the shapes of plug operation `plug` that a group holds by `by` mm on the drawing, and leaves the rest of the group.
pub(crate) fn move_in_group(d: &mut ProjectData, plug: OperationId, by: [f64; 2]) {
    if by == [0.0; 2] {
        return;
    }
    let Some((k, place)) = group_with(d, plug) else {
        return;
    };
    for l in (d.parts[k].loops.iter_mut()).filter(|l| l.uses_operation(plug)) {
        let mut on = parts::shape_world(&place, l);
        shapes::translate(&mut on, by[0], by[1]);
        *l = parts::shape_local(&place, &on);
    }
}
