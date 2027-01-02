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
/// shapes, mirrored: 10 mm to the right of them, or on the sheet where [`spot`] says. A plug in a group is made again in that group. The sheet it leaves goes when nothing else is cut from it (`plugs::release`).
/// Shapes are removed and added, so indices of later shapes change; the caller fixes the selection.
///
/// Refused, with nothing changed, when there is no such sheet, no room for a new one, or no room on it.
pub fn put_plug_on_sheet(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    place: &PlugPlace,
) -> Result<(), SheetError> {
    let from = plugs::of_operation(d, pocket_id);
    let was = (d.ops.iter().find(|o| o.id == plug_id)).and_then(|o| o.p.sheet);
    let place = match place {
        PlugPlace::OwnBoard => {
            let all = sheets::all(d);
            let board = all.get(from).ok_or(SheetError::Missing)?.stock;
            PlugPlace::New(plugs::plug_stock(board))
        }
        other => other.clone(),
    };
    let linked = super::linked::is_plug(d, pocket_id, plug_id);
    let pocket = bbox_many(pocket_shapes(d, pocket_id).iter());
    // before a new sheet is added: a place that is refused leaves nothing behind
    let mut at = match (&place, pocket) {
        (PlugPlace::Sheet(id), Some(b)) => {
            let to = sheets::index_of(d, *id).ok_or(SheetError::Missing)?;
            Some(spot(d, plug_id, linked, b, from, to, false)?)
        }
        _ => None,
    };
    let sheet = plugs::sheet_for(d, &place)?;
    let to = sheet.and_then(|id| sheets::index_of(d, id));
    if let (PlugPlace::New(_), Some(b), Some(to)) = (&place, pocket, to) {
        at = Some(spot(d, plug_id, linked, b, from, to, true)?);
    }
    if linked {
        let centre = to.and_then(|k| {
            let on = *sheets::all(d).get(k)?;
            Some(match (at, pocket) {
                (Some([x, y]), Some(b)) => {
                    let (w, h) = (b[2] - b[0], b[3] - b[1]);
                    [x + w / 2.0 - on.x, y + h / 2.0 - on.y]
                }
                _ => [on.stock.w / 2.0, on.stock.h / 2.0],
            })
        });
        super::linked::move_plug(d, pocket_id, plug_id, sheet, centre);
    } else {
        let by = at.zip(pocket).map(|([x, y], b)| [x - b[0], y - b[1]]);
        make_again(d, pocket_id, plug_id, by);
    }
    if let Some(o) = d.ops.iter_mut().find(|o| o.id == plug_id) {
        o.p.sheet = sheet;
    }
    if was != sheet {
        plugs::release(d, was, Some(plug_id));
        // the sheet it left may have had the name
        if let (PlugPlace::New(stock), Some(id)) = (&place, sheet) {
            plugs::name_again(d, id, stock);
        }
    }
    Ok(())
}

/// Room kept to what else is cut on the plug's sheet, mm: the plug's cutter goes round it on the outside.
const APART_MM: f64 = 10.0;

/// How far (1/1000 mm) the points of an outline may be from where they were on it when it was made somewhere else.
const MOVED: i64 = 5;

/// A rounding error, mm.
const HAIR_MM: f64 = 1e-6;

/// The lower-left corner of plug `plug` on sheet `to`, for a pocket with the box `b` on sheet `from` (places in `sheets::all`): in the
/// middle for a linked plug, else at the place the pocket has on its own sheet, moved in from the edge. On the pocket's own sheet it is
/// beside the pocket. When that is less than [`APART_MM`] from something else that is cut there, the nearest place on the sheet that is
/// not; when there is none, it is refused. A `new` sheet has nothing on it.
fn spot(
    d: &ProjectData,
    plug: OperationId,
    linked: bool,
    b: [f64; 4],
    from: usize,
    to: usize,
    new: bool,
) -> Result<[f64; 2], SheetError> {
    let all = sheets::all(d);
    let sheet = |k: usize| all.get(k).ok_or(SheetError::Missing);
    let (pocket, on) = (sheet(from)?, sheet(to)?);
    let (r, size) = (on.rect(), [b[2] - b[0], b[3] - b[1]]);
    let first: [f64; 2] = if from == to {
        [b[2] + APART_MM, b[1]]
    } else if linked {
        [0, 1].map(|i| (r[i] + r[i + 2] - size[i]) / 2.0)
    } else {
        let corner = [pocket.x, pocket.y];
        [0, 1].map(|i| {
            let place = (b[i] - corner[i]).clamp(0.0, (r[i + 2] - r[i] - size[i]).max(0.0));
            ((r[i] + place) * super::S).round() / super::S
        })
    };
    if new {
        return Ok(first);
    }
    nearest(first, size, r, &taken(d, plug, r)).ok_or(SheetError::NoRoom)
}

/// The corner nearest to `first` where a box of `size` lies on `sheet` and over none of `taken`.
fn nearest(
    first: [f64; 2],
    size: [f64; 2],
    sheet: [f64; 4],
    taken: &[[f64; 4]],
) -> Option<[f64; 2]> {
    let (low, high) = ([sheet[0], sheet[1]], [0, 1].map(|i| sheet[i + 2] - size[i]));
    let on = |i: usize, v: f64| v >= low[i] - HAIR_MM && v <= high[i] + HAIR_MM;
    // a box in the nearest place is where it is wanted, or against the edge of the sheet or of something, in x and in y
    let mut xs = vec![first[0], low[0], high[0]];
    xs.extend(taken.iter().flat_map(|t| [t[2], t[0] - size[0]]));
    xs.retain(|x| on(0, *x));
    let off = |x: f64| (x - first[0]).abs();
    xs.sort_by(|a, b| off(*a).total_cmp(&off(*b)));
    xs.dedup();
    let mut best: Option<([f64; 2], f64)> = None;
    for x in xs {
        if best.is_some_and(|(_, far)| off(x) >= far) {
            break;
        }
        // the places in y that what is there leaves none for, from below
        let mut full: Vec<[f64; 2]> = (taken.iter())
            .filter(|t| x < t[2] - HAIR_MM && x + size[0] > t[0] + HAIR_MM)
            .map(|t| [t[1] - size[1], t[3]])
            .collect();
        full.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut see = |y: f64| {
            let far = off(x).hypot(y - first[1]);
            if on(1, y) && !best.is_some_and(|(_, b)| b <= far) {
                best = Some(([x, y], far));
            }
        };
        // each gap between them: its place nearest to the wanted one
        let mut from = low[1];
        for [start, end] in full.into_iter().chain([[high[1], f64::INFINITY]]) {
            if start >= from - HAIR_MM {
                see(first[1].clamp(from, start.max(from)));
            }
            from = from.max(end);
        }
    }
    best.map(|(at, _)| at)
}

/// The boxes of what other operations than `plug` cut on the sheet at `rect`, [`APART_MM`] larger on each side. Surfacing takes no
/// place, and neither does what covers the whole sheet.
fn taken(d: &ProjectData, plug: OperationId, rect: [f64; 4]) -> Vec<[f64; 4]> {
    let cut = crate::expand::for_cutting(d);
    let others: Vec<OperationId> = (d.ops.iter())
        .filter(|o| o.id != plug && !o.p.surf)
        .map(|o| o.id)
        .collect();
    let on = |b: &[f64; 4]| b[0] < rect[2] && rect[0] < b[2] && b[1] < rect[3] && rect[1] < b[3];
    let covers =
        |b: &[f64; 4]| b[0] <= rect[0] && b[1] <= rect[1] && b[2] >= rect[2] && b[3] >= rect[3];
    (cut.as_ref().loops.iter())
        .filter(|l| others.iter().any(|id| l.uses_operation(*id)))
        .filter_map(super::bbox)
        .chain(crate::sheets::layout::relief_box(d))
        .chain(
            // what an opened group does not show
            (crate::sheets::layout::cut_around(d).into_iter())
                .filter(|(ops, _)| ops.iter().any(|id| others.contains(id)))
                .map(|(_, b)| b),
        )
        .filter(|b| on(b) && !covers(b))
        .map(|[x0, y0, x1, y1]| [x0 - APART_MM, y0 - APART_MM, x1 + APART_MM, y1 + APART_MM])
        .collect()
}

/// Makes an unlinked plug again from its pocket, moved `by`, or beside the pocket. Each of its shapes goes on as the one that is made for
/// it now, with its tabs and its start.
fn make_again(
    d: &mut ProjectData,
    pocket_id: OperationId,
    plug_id: OperationId,
    by: Option<[f64; 2]>,
) {
    let home = plugs::group_with(d, plug_id);
    let loose = remove_plugs(&mut d.loops, plug_id);
    let mut in_groups = vec![];
    let mut emptied = vec![];
    for p in &mut d.parts {
        let own = remove_plugs(&mut p.loops, plug_id);
        if !own.is_empty() && p.loops.is_empty() && p.children.is_empty() {
            emptied.push(p.id);
        }
        in_groups.push(own);
    }
    // the pocket as it is cut: its top-level shapes, or those of the one Part instance that is cut
    let pocket = pocket_shapes(d, pocket_id);
    let mut copies: Vec<LoopData> = vec![];
    if let Some(b) = bbox_many(pocket.iter()) {
        let (cx, w) = ((b[0] + b[2]) / 2.0, b[2] - b[0]);
        let [dx, dy] = by.unwrap_or([w + 10.0, 0.0]);
        let closed = pocket.into_iter().filter(|l| l.closed());
        copies.extend(closed.map(|mut l| {
            mirror_x(&mut l, cx);
            translate(&mut l, dx, dy);
            l.set_operation(Some(plug_id));
            l
        }));
    }
    if let Some((_, inst)) = &home {
        for l in &mut copies {
            *l = crate::parts::shape_local(inst, l);
        }
    }
    let was = home
        .as_ref()
        .map_or(&loose, |(k, _)| &in_groups[*k])
        .clone();
    let pairs = pairs(&was, &copies);
    for (l, &old) in copies.iter_mut().zip(&pairs) {
        l.id = old.map_or(ObjectId::NONE, |k| was[k].id);
        if let Some(k) = old {
            l.start = was[k].start;
        }
    }
    let gone = |id: ObjectId| {
        let all = loose.iter().chain(in_groups.iter().flatten());
        all.into_iter().any(|l| l.id == id) && !copies.iter().any(|l| l.id == id)
    };
    for p in &mut d.parts {
        p.tabs.retain(|t| !gone(t.s));
    }
    for v in d.ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut()) {
        v.retain(|t| !gone(t.s));
    }
    with_fresh_ids(d, |d| match home {
        Some((k, _)) => d.parts[k].loops.extend(copies),
        None => d.loops.extend(copies),
    });
    // a group that held nothing but the plug
    emptied.retain(|id| d.parts.iter().any(|p| p.id == *id && p.loops.is_empty()));
    for id in emptied {
        crate::nesting::remove_definition(d, id);
        crate::arrays::prune(d);
    }
}

/// Which of the shapes `old` of a plug each of those made for it now goes on as: the one with the same outline in the same place of the
/// plug, and else, when there are as many, the one in the same place in the list.
fn pairs(old: &[LoopData], new: &[LoopData]) -> Vec<Option<usize>> {
    let nodes = |v: &[LoopData]| v.iter().map(LoopData::nodes).collect::<Vec<_>>();
    let (was, now) = (nodes(old), nodes(new));
    // those that are where they were when the whole was moved by this much
    let moved = |by: [f64; 2]| {
        let by = by.map(super::to_i);
        let near =
            |(p, q): (&[i64; 2], &[i64; 2])| (0..2).all(|k| (p[k] + by[k] - q[k]).abs() <= MOVED);
        let same = |a: &[[i64; 2]], b: &[[i64; 2]]| a.len() == b.len() && a.iter().zip(b).all(near);
        let mut out: Vec<Option<usize>> = vec![None; now.len()];
        let mut left: Vec<usize> = (0..was.len()).collect();
        for (o, l) in out.iter_mut().zip(&now) {
            if let Some(k) = left.iter().position(|i| same(&was[*i], l)) {
                *o = Some(left.remove(k));
            }
        }
        (out, left)
    };
    // (a shape that is not there any more can have been at the edge of it)
    let ways = match (bbox_many(old.iter()), bbox_many(new.iter())) {
        (Some(a), Some(b)) => vec![[0, 1], [2, 1], [0, 3], [2, 3]]
            .into_iter()
            .map(|at: [usize; 2]| at.map(|k| b[k] - a[k]))
            .collect(),
        _ => vec![],
    };
    let best = ways.into_iter().map(moved).min_by_key(|x| x.1.len());
    let (mut out, left) = best.unwrap_or((vec![None; new.len()], vec![]));
    if old.len() == new.len() {
        for (o, i) in out.iter_mut().filter(|o| o.is_none()).zip(left) {
            *o = Some(i);
        }
    }
    out
}

/// Takes the shapes only operation `plug` cuts out of `loops`, and the operation off the others. Returns those that went.
fn remove_plugs(loops: &mut Vec<LoopData>, plug: OperationId) -> Vec<LoopData> {
    let mut gone = vec![];
    // by what they are: shapes made in code can still share id 0, and an unrelated shape must not go with them
    loops.retain_mut(|l| {
        let own = l.uses_operation(plug) && l.ops.len() == 1;
        if own {
            gone.push(l.clone());
        }
        l.remove_operation(plug);
        !own
    });
    gone
}
