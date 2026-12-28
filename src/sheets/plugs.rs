//! The sheet an inlay's plug is put on. The pocket is cut from one sheet and the plug often from another: another wood, another
//! thickness. That sheet is an ordinary one. `OpParams::sheet` only says where the inlay commands put the plug, and a linked plug is
//! placed from that sheet's corner; what is cut from where is decided by where it lies, as for everything else.
use super::{all, index_of, layout, Places, SheetError, SheetView};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartDef, PartInstance, ProjectData, Sheet, Stock};
use crate::nesting::Defs;
use crate::opkind::OpKind;
use crate::{i18n::tr, parts, shapes};
use std::collections::HashSet;

/// Where an inlay command puts the plug.
#[derive(Clone, Debug, PartialEq)]
pub enum PlugPlace {
    /// 10 mm to the right of its pocket, and with it from then on.
    BesidePocket,
    /// A sheet of the project (`ObjectId::NONE`: the first).
    Sheet(ObjectId),
    /// A new sheet of its own, as large and thick as the pocket's, in a contrasting wood ([`plug_stock`]).
    OwnBoard,
    /// A new sheet with this board.
    New(Stock),
}

/// The sheet the plug of `o` was put on, if `o` is a plug that was put on one that is still there.
pub fn of_plug<'a>(d: &'a ProjectData, o: &Operation) -> Option<SheetView<'a>> {
    let id = o.p.sheet.filter(|_| o.p.kind == OpKind::Plug)?;
    all(d).get(index_of(d, id)?).copied()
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
        nest_lock: false,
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
        PlugPlace::OwnBoard => sheet_for(d, &PlugPlace::New(plug_stock(&d.stock))),
        PlugPlace::New(stock) => {
            let at = layout::room_for(d, stock.w, stock.h)?;
            layout::add(d, named(d, stock.clone()), at, None).map(Some)
        }
    }
}

/// Gives the project's sheets the boards and the clamps of their own that the Part editor left them with (`parts::commit_session`),
/// before the shapes are written back: what lies on or beyond a sheet that grew moves here as it did there, and what is made for a
/// sheet's thickness follows. Returns what the person should know: a set that does not fit it, or why a sheet stays as it was.
pub(crate) fn boards_from_session(d: &mut ProjectData, sub: &ProjectData) -> Vec<String> {
    let mut notes = vec![];
    // a set made again here takes new ids, and the session gave out some already
    d.sid = d.sid.max(sub.sid);
    for s in all(sub) {
        let Some(k) = index_of(d, s.id) else { continue };
        let Some(now) = all(d).get(k).map(|now| now.stock.clone()) else {
            continue;
        };
        // the lock is not the editor's to change: it can have fewer sheets there, and then has none
        let stock = Stock {
            nest_lock: now.nest_lock,
            ..s.stock.clone()
        };
        if now != stock {
            let done = layout::restock(d, k, stock);
            notes.extend(done.unwrap_or_else(|e| Some(e.to_string())));
        }
    }
    for s in &sub.sheets {
        if let Some(now) = d.sheets.iter_mut().find(|now| now.id == s.id) {
            now.clamps.clone_from(&s.clamps);
        }
    }
    notes
}

/// Brings the sheets that the Part editor made for plugs into the project, whose operations and shapes are in it by now, with the shapes
/// of the Part, `held` at `at`, that lie on them. The editor does not see the rest of the drawing, so a sheet that would touch something
/// there gets another place. A sheet that a plug left in the editor goes here too when nothing else is cut from it.
pub(crate) fn from_session(
    d: &mut ProjectData,
    sub: &ProjectData,
    held: ObjectId,
    at: &PartInstance,
) {
    let places = Places::new(sub);
    for (k, s) in all(sub).iter().enumerate() {
        let on: HashSet<ObjectId> = (sub.loops.iter())
            .filter(|l| shapes::bbox(l).and_then(|b| places.of(b)) == Some(k))
            .map(|l| l.id)
            .collect();
        let to = match index_of(d, s.id).and_then(|k| all(d).get(k).map(|s| [s.x, s.y])) {
            Some(corner) => corner,
            None => {
                let put = |o: &&Operation| o.p.sheet == Some(s.id);
                let Some(op) = d.ops.iter().find(put).map(|o| o.id) else {
                    continue;
                };
                let mut others = d.clone();
                for p in others.parts.iter_mut().filter(|p| p.id == held) {
                    p.loops.retain(|l| !on.contains(&l.id));
                }
                let corner = if layout::free(&others, op, [s.x, s.y], s.stock) {
                    [s.x, s.y]
                } else if let Ok(room) = layout::room_for(d, s.stock.w, s.stock.h) {
                    room
                } else {
                    shapes::linked::leave_sheet(d, op);
                    continue;
                };
                d.sheets.push(Sheet {
                    id: s.id,
                    x: corner[0],
                    y: corner[1],
                    stock: s.stock.clone(),
                    clamps: (sub.sheets.iter().find(|x| x.id == s.id))
                        .and_then(|x| x.clamps.clone()),
                });
                corner
            }
        };
        let by = [to[0] - s.x, to[1] - s.y];
        for p in d.parts.iter_mut().filter(|p| p.id == held) {
            move_placed(p, at, by, |l| on.contains(&l.id));
        }
    }
    let gone: Vec<ObjectId> = (d.sheets.iter().map(|s| s.id))
        .filter(|id| index_of(sub, *id).is_none())
        .collect();
    for id in gone {
        release(d, Some(id), None);
    }
}

/// Takes away sheet `id`, which plug operation `plug` was put on and has left, once nothing is cut from it: no other plug is put there and
/// no shape with another operation lies on it. What else lies there stays in the drawing. The first sheet always stays, and so does one
/// with a name of its own.
pub(crate) fn release(d: &mut ProjectData, id: Option<ObjectId>, plug: Option<OperationId>) {
    let Some(k) = id
        .filter(|id| !id.is_none() && !d.ops.iter().any(|o| o.p.sheet == Some(*id)))
        .and_then(|id| index_of(d, id))
    else {
        return;
    };
    if !(all(d).get(k)).is_some_and(|s| made_for_plug(&s.stock.name)) {
        return;
    }
    let places = Places::new(d);
    let cut = crate::expand::for_cutting(d);
    let on = |b: [f64; 4]| places.of(b) == Some(k);
    // a linked plug is drawn where it goes only after this, so its own shapes say nothing
    let used = (cut.as_ref().loops.iter())
        .filter(|l| (d.ops.iter()).any(|o| Some(o.id) != plug && l.uses_operation(o.id)))
        .any(|l| shapes::bbox(l).is_some_and(on))
        || layout::relief_box(d).is_some_and(on);
    if !used {
        d.sheets.remove(k - 1);
        super::unlock_alone(d);
    }
}

/// `stock` with a number after its name when a sheet has that name: "Plug", then "Plug 2".
pub(crate) fn named(d: &ProjectData, mut stock: Stock) -> Stock {
    let has = |name: &str| all(d).iter().any(|s| s.stock.name.trim() == name);
    let name = stock.name.trim().to_string();
    if !name.is_empty() && has(&name) {
        let free = (2..=super::MAX_SHEETS + 1).map(|n| format!("{name} {n}"));
        stock.name = free.into_iter().find(|n| !has(n)).unwrap_or(name);
    }
    stock
}

/// Gives sheet `id`, made as `stock`, the name it gets among the sheets there are now.
pub(crate) fn name_again(d: &mut ProjectData, id: ObjectId, stock: &Stock) {
    let Some(k) = d.sheets.iter().position(|s| s.id == id) else {
        return;
    };
    d.sheets[k].stock.name.clear();
    d.sheets[k].stock.name = named(d, stock.clone()).name;
}

/// Whether a sheet with this name was made for a plug: it has the name such a sheet gets ([`named`]), and not one a person gave it.
fn made_for_plug(name: &str) -> bool {
    let number = |s: &str| s.is_empty() || (s.starts_with(' ') && s[1..].parse::<u32>().is_ok());
    ([tr("Plug"), "Plug"].iter()).any(|p| name.trim().strip_prefix(p).is_some_and(number))
}

/// The groups that hold shapes of plug operation `plug`: each as an index in the definitions, with the instance that places it.
pub(crate) fn groups_with(d: &ProjectData, plug: OperationId) -> Vec<(usize, PartInstance)> {
    let has = |loops: &[LoopData]| loops.iter().any(|l| l.uses_operation(plug));
    let held: Vec<usize> = (0..d.parts.len())
        .filter(|&k| has(&d.parts[k].loops))
        .collect();
    if held.is_empty() {
        return vec![];
    }
    let defs = Defs::new(d);
    let levels: Vec<_> = (d.instances.iter())
        .flat_map(|top| defs.levels(top))
        .collect();
    (held.into_iter())
        .filter_map(|k| {
            let mut places = levels.iter().filter(|l| l.part.id == d.parts[k].id);
            let first = places.clone().next()?;
            let at = places.find(|l| !l.place.skip).unwrap_or(first);
            Some((k, at.place.clone().into_owned()))
        })
        .collect()
}

/// The one group that holds every shape of plug operation `plug`; none when one is on the drawing, or they are in several groups.
pub(crate) fn group_with(d: &ProjectData, plug: OperationId) -> Option<(usize, PartInstance)> {
    if d.loops.iter().any(|l| l.uses_operation(plug)) {
        return None;
    }
    let mut held = groups_with(d, plug).into_iter();
    held.next().filter(|_| held.next().is_none())
}

/// Moves the shapes of plug operation `plug` that groups hold on the drawing, by what `by` says for each definition (its place in the
/// list), and leaves the rest of the groups.
pub(crate) fn move_in_groups(
    d: &mut ProjectData,
    plug: OperationId,
    by: impl Fn(usize) -> [f64; 2],
) {
    for (k, place) in groups_with(d, plug) {
        move_placed(&mut d.parts[k], &place, by(k), |l| l.uses_operation(plug));
    }
}

/// Moves the shapes of `part` that `which` names by `by` mm on the drawing, where `at` places the group.
fn move_placed(
    part: &mut PartDef,
    at: &PartInstance,
    by: [f64; 2],
    which: impl Fn(&LoopData) -> bool,
) {
    if by == [0.0; 2] {
        return;
    }
    for l in part.loops.iter_mut().filter(|l| which(l)) {
        let mut on = parts::shape_world(at, l);
        shapes::translate(&mut on, by[0], by[1]);
        *l = parts::shape_local(at, &on);
    }
}
