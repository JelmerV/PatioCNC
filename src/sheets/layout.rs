//! Where the sheets lie: room for a new one, and keeping them apart when one grows or goes. Sheets are never dragged by hand.
//!
//! What moves with a sheet are [`Parcels`]: the drawn things that lie on it, each with what must stay with it (the originals of one live
//! array, the letters of a text, a linked offset and its source). Everything moves by whole millimetres, so what is cut does not change.
//! The copies of a live array follow their originals. When something cannot go with its sheet, the change is refused ([`Cuts`]).
use std::collections::{HashMap, HashSet};

use super::divided::{self, Home, Homes};
use super::effects::{taken_in, Cuts, Effects, Standings};
use super::{all, check, keep_size, plugs, sized, um, Places, SheetError, MAX_MM, MAX_SHEETS};
use crate::document::Remade;
use crate::generators::relief;
use crate::ids::{self, ObjectId, OperationId};
use crate::model::{
    Around, Clamp, Generated, GridArray, Linked, LoopData, Operation, PartInstance, ProjectData,
    Sheet, Stock,
};
use crate::nesting::Defs;
use crate::parts::{self, lift};
use crate::selection::Selection;
use crate::shapes::linked::Feature;
use crate::shapes::{self, tile_fill::Pattern};

/// Adds a sheet of `stock` with its corner at `at`. Nothing is changed when it is refused.
pub(crate) fn add(
    d: &mut ProjectData,
    stock: Stock,
    at: [f64; 2],
    clamps: Option<Vec<Clamp>>,
) -> Result<ObjectId, SheetError> {
    let mut sheet = Sheet {
        id: ObjectId::NONE,
        x: at[0],
        y: at[1],
        stock,
        clamps,
    };
    d.sheets.push(sheet.clone());
    let checked = check(&d.stock, &d.sheets);
    d.sheets.pop();
    checked?;
    sheet.id = ids::fresh(d);
    let id = sheet.id;
    d.sheets.push(sheet);
    Ok(id)
}

/// Free room kept between sheets, and round a new sheet to every drawn shape, mm.
pub const GAP_MM: f64 = 50.0;
/// Sheets in a row.
const ROW: usize = 5;

pub(super) type Box4 = [f64; 4];

pub(super) fn join(a: Box4, b: Box4) -> Box4 {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// The sheet an inlay's plug was put on, which its shapes go along with.
fn plug_box(d: &ProjectData, o: &Operation) -> Option<Box4> {
    plugs::of_plug(d, o).map(|s| s.rect())
}

/// The box round placed group `i`. A plug in it that was put on another sheet is left out: it stays there wherever the group goes.
fn group_box(d: &ProjectData, i: &PartInstance, away: &[OperationId]) -> Option<Box4> {
    if away.is_empty() {
        return parts::part_bbox(d, i);
    }
    let mut own = d.clone();
    for p in &mut own.parts {
        p.loops.retain(|l| !l.ops.iter().any(|o| away.contains(o)));
    }
    parts::part_bbox(&own, i).or_else(|| parts::part_bbox(d, i))
}

pub(crate) fn relief_box(d: &ProjectData) -> Option<Box4> {
    d.relief.as_ref().map(|r| {
        let (w, h) = r.size();
        [r.x, r.y, r.x + w, r.y + h]
    })
}

/// The boxes of everything drawn, skipped groups and the copies of arrays included; in the drawing of an opened group also of what the
/// project has round it.
fn drawn(d: &ProjectData) -> Vec<Box4> {
    let mut out = drawn_beside(d, ObjectId::NONE);
    out.extend(drawn_around(d));
    out
}

/// The linked copies that the project has round an opened group, with the definitions as they are now.
fn linked_around(d: &ProjectData) -> Option<ProjectData> {
    let o = &d.opened.as_ref()?.around.linked;
    if o.instances.is_empty() {
        return None;
    }
    let known: HashSet<ObjectId> = d.parts.iter().map(|p| p.id).collect();
    let others = o.parts.iter().filter(|p| !known.contains(&p.id));
    Some(ProjectData {
        parts: d.parts.iter().chain(others).cloned().collect(),
        instances: o.instances.clone(),
        arrays: o.arrays.clone(),
        loops: o.loops.clone(),
        relief: None,
        opened: None,
        ..d.clone()
    })
}

/// The boxes of what the project has round an opened group: as it was opened, and its linked copies there as they are now.
fn drawn_around(d: &ProjectData) -> Vec<Box4> {
    let Some(o) = &d.opened else { return vec![] };
    let mut out = o.around.drawn.clone();
    if let Some(linked) = linked_around(d) {
        out.extend(drawn_beside(&linked, ObjectId::NONE));
    }
    out
}

/// The boxes of what is cut outside an opened group, each with its operations: as [`drawn_around`].
pub(crate) fn cut_around(d: &ProjectData) -> Vec<(Vec<OperationId>, Box4)> {
    let Some(o) = &d.opened else { return vec![] };
    let mut out = o.around.cut.clone();
    if let Some(linked) = linked_around(d) {
        let x = crate::expand::for_cutting(&linked);
        out.extend(x.data.loops.iter().filter_map(cut_box));
    }
    out
}

/// The operations of a shape that is cut, and its box.
fn cut_box(l: &LoopData) -> Option<(Vec<OperationId>, Box4)> {
    (!l.ops.is_empty()).then(|| Some((l.ops.clone(), shapes::bbox(l)?)))?
}

/// [`drawn`] without placed group `group`, and without what is round an opened one.
fn drawn_beside(d: &ProjectData, group: ObjectId) -> Vec<Box4> {
    let copies = crate::expand::shape_copies(d);
    let groups = crate::expand::placements(d);
    (d.loops.iter().filter_map(shapes::bbox))
        .chain(copies.iter().filter_map(|c| shapes::bbox(&c.shape)))
        .chain(
            (groups.iter())
                .filter(|(i, cell)| i.id != group || cell.is_some())
                .filter_map(|(i, _)| parts::part_bbox(d, i)),
        )
        .chain(relief_box(d))
        .collect()
}

/// What `d` has outside placed group `group`, for the drawing of that group once it is opened. `held`: the definitions in it.
pub(crate) fn around(d: &ProjectData, group: ObjectId, held: &HashSet<ObjectId>) -> Around {
    let above = d.opened.as_ref().map(|o| &o.around);
    let mut out = Around {
        sheets: above.map_or_else(Vec::new, |a| a.sheets.clone()),
        drawn: drawn_around(d),
        cut: cut_around(d),
        linked: Linked::default(),
    };
    for s in &d.sheets {
        if !out.sheets.contains(&s.id) {
            out.sheets.push(s.id);
        }
    }
    out.drawn.extend(all(d).iter().map(|s| s.rect()));
    out.drawn.extend(drawn_beside(d, group));
    let x = crate::expand::for_cutting(d);
    let outside = (x.data.loops.iter().zip(&x.provenance))
        .filter(|(_, from)| from.instance != Some(group) || from.cell.is_some());
    out.cut.extend(outside.filter_map(|(l, _)| cut_box(l)));
    if !held.is_empty() {
        add_linked(&mut out.linked, d, group, held);
        if let Some(above) = linked_around(d) {
            add_linked(&mut out.linked, &above, ObjectId::NONE, held);
        }
    }
    out
}

/// Adds what `d` places of the definitions `held` outside placed group `group`: whole live arrays, as what they lay out about changes
/// too, and else the copies.
fn add_linked(out: &mut Linked, d: &ProjectData, group: ObjectId, held: &HashSet<ObjectId>) {
    let defs = Defs::new(d);
    let holds = |i: &PartInstance| (defs.levels(i).iter()).any(|l| held.contains(&l.part.id));
    let of = |a: i64| d.instances.iter().filter(move |i| i.arr == Some(a));
    let mut whole: HashMap<i64, i64> = HashMap::new();
    for g in &d.arrays {
        if of(g.id).any(|i| i.id == group) || !of(g.id).any(holds) {
            continue;
        }
        // numbers of their own: an opened group counts its arrays from one again
        let id = out.arrays.len() as i64 + 1;
        whole.insert(g.id, id);
        out.arrays.push(GridArray { id, ..g.clone() });
    }
    let now = |arr: Option<i64>| arr.and_then(|a| whole.get(&a)).copied();
    for l in &d.loops {
        if let Some(a) = now(l.arr) {
            let arr = Some(a);
            out.loops.push(LoopData { arr, ..l.clone() });
        }
    }
    let mut used = vec![];
    for i in &d.instances {
        if let Some(a) = now(i.arr) {
            let arr = Some(a);
            used.push(i.part);
            out.instances.push(PartInstance { arr, ..i.clone() });
        }
    }
    let used = crate::nesting::reachable_from(d, used);
    out.parts
        .extend(d.parts.iter().filter(|p| used.contains(&p.id)).cloned());
    for (top, cell) in crate::expand::placements(d) {
        let array = cell.map_or(top.arr, |(a, ..)| Some(a));
        if (top.id == group && cell.is_none()) || now(array).is_some() {
            continue;
        }
        // the outermost ones: what is in them goes along
        let mut inside: Vec<bool> = vec![];
        for l in defs.levels(&top) {
            let within = (l.parent).is_some_and(|k| inside.get(k).copied().unwrap_or(false));
            let held = held.contains(&l.part.id);
            if held && !within {
                out.instances.push(PartInstance {
                    arr: None,
                    ..l.place.into_owned()
                });
            }
            inside.push(held || within);
        }
    }
}

/// The corner of a new `w` × `h` mm sheet: right of the last one in rows of five, each row above the one before, at least [`GAP_MM`]
/// from every sheet and everything drawn, so it never takes a shape that is there.
pub(crate) fn room_for(d: &ProjectData, w: f64, h: f64) -> Result<[f64; 2], SheetError> {
    room_with(d, [w, h], [0.0; 4])
}

/// [`room_for`] a sheet with things on it that stick out by `over` (mm: left, bottom, right, top).
pub(crate) fn room_with(
    d: &ProjectData,
    [w, h]: [f64; 2],
    over: Box4,
) -> Result<[f64; 2], SheetError> {
    let sheets = all(d);
    // those of the project that the drawing of an opened group has no more
    let hidden = (d.opened.iter().flat_map(|o| &o.around.sheets))
        .filter(|id| super::index_of(d, **id).is_none())
        .count();
    if sheets.len() + hidden >= MAX_SHEETS {
        return Err(SheetError::TooMany);
    }
    let rects: Vec<Box4> = sheets.iter().map(|s| s.rect()).collect();
    let new_row = sheets.len().is_multiple_of(ROW);
    let [mut x, y] = match (rects.last(), rects.get(sheets.len().saturating_sub(ROW))) {
        (Some(_), Some(row)) if new_row => {
            let top = rects.iter().map(|r| r[3]).fold(f64::MIN, f64::max);
            [row[0], (top + GAP_MM).ceil()]
        }
        (Some(last), _) => [(last[2] + GAP_MM).ceil(), last[1]],
        _ => return Err(SheetError::Missing),
    };
    // whatever is in this row's way, from left to right: past each one that is too near, and never back
    let mut near: Vec<Box4> = (rects.into_iter().chain(drawn(d)))
        .filter(|b| b[1] - GAP_MM < y + h + over[3] && b[3] + GAP_MM > y - over[1])
        .collect();
    near.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for b in near {
        if b[0] - GAP_MM < x + w + over[2] && b[2] + GAP_MM > x - over[0] {
            x = (b[2] + GAP_MM + over[0]).ceil();
        }
    }
    if x.abs().max(y.abs()) > MAX_MM {
        return Err(SheetError::Place);
    }
    Ok([x, y])
}

/// Where a second sheet like the first would lie under everything with an operation that is wholly beside the first, in the middle of it
/// when there is room. It is clear of what lies over the edge of the first, which would else be cut from the new one. `None` with several
/// sheets, when nothing lies beside the first, or when no such place holds it all.
pub fn room_here(d: &ProjectData) -> Option<[f64; 2]> {
    if super::several(d) {
        return None;
    }
    let first = [0.0, 0.0, d.stock.w, d.stock.h];
    let meets = |a: &Box4, b: &Box4| a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1];
    let cut = crate::expand::for_cutting(d);
    let relief = d.relief.as_ref().map(|r| {
        let (w, h) = r.size();
        [r.x, r.y, r.x + w, r.y + h]
    });
    let shapes = (cut.as_ref().loops.iter().filter(|l| !l.ops.is_empty())).filter_map(shapes::bbox);
    // as they are told apart once there are two sheets: a line along an edge is on that sheet
    let holds = Places::one([0.0; 2], &d.stock);
    let (on, beside): (Vec<Box4>, Vec<Box4>) =
        (shapes.chain(relief)).partition(|b| holds.touched(*b) > 0);
    let b = beside.into_iter().reduce(join)?;
    let places = |axis: usize, size: f64| {
        let (lo, hi) = (b[axis], b[axis + 2]);
        let (least, most) = ((hi - size).ceil(), lo.floor());
        let middle = ((lo + hi - size) / 2.0).round();
        (least <= most).then(|| [middle.clamp(least, most), most, least])
    };
    let (xs, ys) = (places(0, d.stock.w)?, places(1, d.stock.h)?);
    let at = (ys.iter()).flat_map(|y| xs.iter().map(move |x| [*x, *y]));
    at.into_iter().find(|[x, y]| {
        let new = [*x, *y, x + d.stock.w, y + d.stock.h];
        let holds = Places::one([*x, *y], &d.stock);
        !meets(&new, &first)
            && !on.iter().any(|b| holds.touched(*b) > 0)
            && x.abs().max(y.abs()) <= MAX_MM
    })
}

/// Whether one of `shapes`, meant for sheet `id`, touches another sheet of the project.
pub(crate) fn meets_another<'a>(
    d: &ProjectData,
    id: ObjectId,
    shapes: impl Iterator<Item = &'a LoopData>,
) -> bool {
    let others: Vec<Places> = (all(d).iter())
        .filter(|s| s.id != id)
        .map(|s| Places::one([s.x, s.y], s.stock))
        .collect();
    !others.is_empty()
        && (shapes.filter_map(shapes::bbox)).any(|b| others.iter().any(|s| s.touched(b) > 0))
}

/// The lower-left corner of free room beside all sheets and everything drawn, level with the first sheet: right of the lot.
pub(crate) fn beside_all(d: &ProjectData) -> [f64; 2] {
    let rects = all(d).iter().map(|s| s.rect()).collect::<Vec<_>>();
    let right = (rects.into_iter().chain(drawn(d))).fold(0.0_f64, |x, b| x.max(b[2]));
    [(right + GAP_MM).ceil(), 0.0]
}

/// Whether a sheet of `stock` at `at` would touch no other sheet and no shape but those operation `op` cuts.
pub(crate) fn free(d: &ProjectData, op: OperationId, at: [f64; 2], stock: &Stock) -> bool {
    let r = [at[0], at[1], at[0] + stock.w, at[1] + stock.h];
    let meets = |b: Box4| b[0] < r[2] && b[2] > r[0] && b[1] < r[3] && b[3] > r[1];
    let cut = crate::expand::for_cutting(d);
    let own = d.ops.iter().find(|o| o.id == op);
    let drawn = (d.loops.iter()).filter(|l| !own.is_some_and(|o| d.op_cuts(o, l)));
    let mut things = (cut.as_ref().loops.iter().filter(|l| !l.uses_operation(op)))
        .chain(drawn)
        .filter_map(shapes::bbox)
        .chain(relief_box(d));
    let holds = Places::one(at, stock);
    !all(d).iter().map(|s| s.rect()).any(meets) && !things.any(|b| holds.touched(b) > 0)
}

/// The things of the drawing, in groups that move together.
struct Parcels {
    /// For each thing, in the order of [`Parcels::boxes`], the parcel it is in.
    of: Vec<usize>,
    /// The box round each parcel; `None` for one without points.
    boxes: Vec<Option<Box4>>,
    /// What the shapes of each parcel go with.
    homes: Vec<Vec<Home>>,
}

/// The places of a project's things in one list: shapes, placed groups, operations (the sheets of their plugs), the relief, the backdrop.
struct Index {
    instances: usize,
    plugs: usize,
    relief: usize,
    backdrop: usize,
}

impl Index {
    fn of(d: &ProjectData) -> Self {
        let instances = d.loops.len();
        let plugs = instances + d.instances.len();
        let relief = plugs + d.ops.len();
        Self {
            instances,
            plugs,
            relief,
            backdrop: relief + 1,
        }
    }
}

fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

/// Puts everything `with` names in one parcel.
fn tie(root: &mut [usize], with: impl IntoIterator<Item = usize>) {
    let mut first = None;
    for i in with {
        let i = find(root, i);
        let f = *first.get_or_insert(i);
        let f = find(root, f);
        root[f.max(i)] = f.min(i);
    }
}

impl Parcels {
    fn of(d: &ProjectData, homes: &Homes) -> Self {
        let at = Index::of(d);
        let mut root: Vec<usize> = (0..=at.backdrop).collect();
        for a in &d.arrays {
            let shapes = (d.loops.iter().enumerate())
                .filter(|(_, l)| l.arr == Some(a.id))
                .map(|(i, _)| i);
            let placed = (d.instances.iter().enumerate())
                .filter(|(_, i)| i.arr == Some(a.id))
                .map(|(i, _)| at.instances + i);
            tie(&mut root, shapes.chain(placed));
        }
        let by_id: HashMap<ObjectId, usize> =
            d.loops.iter().enumerate().map(|(i, l)| (l.id, i)).collect();
        for g in (d.groups.iter()).filter(|g| g.linked.is_some() || g.text.is_some()) {
            let sources: Vec<ObjectId> = match &g.linked {
                // the letters of a text; a plug beside its pocket keeps its distance as a setting, which `shift` corrects, and one
                // that was put on a sheet its place there
                None | Some(Feature::InlayPlug { .. }) => vec![],
                // a motif may be drawn anywhere: only its own outlines stay together
                Some(Feature::Tile { fill }) => {
                    if let Pattern::Custom { shapes, .. } = &fill.pattern {
                        tie(
                            &mut root,
                            shapes.iter().filter_map(|s| by_id.get(s).copied()),
                        );
                    }
                    std::iter::once(fill.boundary)
                        .chain(fill.keep_outs.iter().copied())
                        .collect()
                }
                Some(f @ (Feature::Offset { .. } | Feature::Fillet { .. })) => {
                    f.sources().collect()
                }
            };
            let made = (d.loops.iter().enumerate())
                .filter(|(_, l)| l.grp == Some(g.id))
                .map(|(i, _)| i);
            let sources = sources.iter().filter_map(|s| by_id.get(s).copied());
            tie(&mut root, made.chain(sources));
        }
        let away: Vec<OperationId> = (d.ops.iter())
            .filter(|o| plugs::of_plug(d, o).is_some())
            .filter(|o| !plugs::groups_with(d, o.id).is_empty())
            .map(|o| o.id)
            .collect();
        let mut boxes: Vec<Option<Box4>> = (d.loops.iter().map(shapes::bbox))
            .chain(d.instances.iter().map(|i| group_box(d, i, &away)))
            .chain(d.ops.iter().map(|o| plug_box(d, o)))
            .chain([relief_box(d)])
            .chain([(d.backdrop.as_ref()).map(|b| [b.x, b.y, b.x + b.w, b.y + b.w * b.aspect])])
            .collect();
        let of: Vec<usize> = (0..root.len()).map(|i| find(&mut root, i)).collect();
        let mut with = vec![vec![]; of.len()];
        for (l, r) in d.loops.iter().zip(&of) {
            with[*r].extend(homes.of_shape(l.id, None));
        }
        for (i, r) in d.instances.iter().zip(&of[at.instances..]) {
            with[*r].extend(homes.of_group(i.id));
        }
        for (i, &r) in of.iter().enumerate() {
            if i != r {
                boxes[r] = match (boxes[r], boxes[i]) {
                    (Some(a), Some(b)) => Some(join(a, b)),
                    (a, b) => a.or(b),
                };
            }
        }
        Self {
            of,
            boxes,
            homes: with,
        }
    }

    /// Each thing's move, from what `by` says of its parcel's box and what its shapes go with.
    fn moves(&self, by: impl Fn(Box4, &[Home]) -> [f64; 2]) -> Vec<[f64; 2]> {
        let parcels: Vec<[f64; 2]> = (self.boxes.iter().zip(&self.homes))
            .map(|(b, homes)| b.map_or([0.0; 2], |b| by(b, homes)))
            .collect();
        self.of.iter().map(|&r| parcels[r]).collect()
    }
}

/// Moves each thing of the drawing by its own entry of `moves` (whole mm), and what the project records about places with them: the
/// outline a text runs along, a tile pattern's origin, a plug's distance from its pocket, and whether the relief is up to date.
fn shift(d: &mut ProjectData, moves: &[[f64; 2]]) {
    let at = Index::of(d);
    let zero = [0.0; 2];
    let of = |i: usize| moves.get(i).copied().unwrap_or(zero);
    let by_id: HashMap<ObjectId, [f64; 2]> = (d.loops.iter().enumerate())
        .map(|(i, l)| (l.id, of(i)))
        .collect();
    let mut group: HashMap<i64, Option<[f64; 2]>> = HashMap::new();
    for (i, l) in d.loops.iter().enumerate() {
        if let Some(g) = l.grp {
            // `None` once its shapes go different ways
            let v = group.entry(g).or_insert(Some(of(i)));
            *v = v.filter(|v| *v == of(i));
        }
    }
    // read before anything moves: a relief that was up to date still is when it goes along with its sources
    let relief_by = of(at.relief);
    let current: Vec<i64> = (d.groups.iter())
        .filter(|g| match &g.generated {
            Some(Generated::ReliefShapes(r)) => {
                r.sources
                    .iter()
                    .all(|s| by_id.get(&s.shape) == Some(&relief_by))
                    && relief::inputs(&d.loops, r) == r.inputs
            }
            _ => false,
        })
        .map(|g| g.id)
        .collect();
    // a plug in a group goes with its sheet, not with the group
    let in_groups: Vec<(OperationId, HashMap<usize, [f64; 2]>)> = (d.ops.iter().enumerate())
        .filter(|(_, o)| plugs::of_plug(d, o).is_some())
        .map(|(k, o)| {
            let sheet = of(at.plugs + k);
            let by = |(part, place): (usize, PartInstance)| {
                let group = of(at.instances + holding(d, place.part)?);
                Some((part, [sheet[0] - group[0], sheet[1] - group[1]]))
            };
            let held = plugs::groups_with(d, o.id).into_iter();
            (o.id, held.filter_map(by).collect())
        })
        .collect();
    for (i, l) in d.loops.iter_mut().enumerate() {
        let [x, y] = of(i);
        if [x, y] != zero {
            shapes::translate(l, x, y);
        }
    }
    for (k, i) in d.instances.iter_mut().enumerate() {
        let [x, y] = of(at.instances + k);
        i.x += x;
        i.y += y;
    }
    for (op, by) in in_groups {
        plugs::move_in_groups(d, op, |k| by.get(&k).copied().unwrap_or(zero));
    }
    if let Some(r) = &mut d.relief {
        r.x += relief_by[0];
        r.y += relief_by[1];
    }
    if let Some(b) = &mut d.backdrop {
        let [x, y] = of(at.backdrop);
        b.x += x;
        b.y += y;
    }
    for g in &mut d.groups {
        let [x, y] = group.get(&g.id).copied().flatten().unwrap_or(zero);
        for p in g.text.iter_mut().flat_map(|t| &mut t.path) {
            *p = [p[0] + x, p[1] + y];
        }
        match &mut g.linked {
            Some(Feature::Tile { fill }) => {
                if let Pattern::Custom {
                    shapes, origin_mm, ..
                } = &mut fill.pattern
                {
                    let [x, y] = (shapes.first())
                        .and_then(|s| by_id.get(s).copied())
                        .unwrap_or(zero);
                    *origin_mm = [origin_mm[0] + x, origin_mm[1] + y];
                }
            }
            Some(Feature::InlayPlug {
                plug,
                sources,
                center_mm,
                ..
            }) if !(d.ops.iter()).any(|o| o.id == *plug && o.p.sheet.is_some()) => {
                let [px, py] = (sources.first())
                    .and_then(|s| by_id.get(s).copied())
                    .unwrap_or(zero);
                *center_mm = [center_mm[0] + x - px, center_mm[1] + y - py];
            }
            _ => {}
        }
    }
    let loops = &d.loops;
    for g in d.groups.iter_mut().filter(|g| current.contains(&g.id)) {
        if let Some(Generated::ReliefShapes(r)) = &mut g.generated {
            r.inputs = relief::inputs(loops, r);
        }
    }
}

/// The place in the list of the one placed group that holds definition `part`, itself or in a group inside it.
fn holding(d: &ProjectData, part: ObjectId) -> Option<usize> {
    let defs = Defs::new(d);
    (d.instances.iter()).position(|top| defs.levels(top).iter().any(|l| l.part.id == part))
}

/// Moves the whole drawing, sheets 2 and up included.
fn shift_all(d: &mut ProjectData, by: [f64; 2]) {
    let n = Index::of(d).backdrop + 1;
    shift(d, &vec![by; n]);
    for s in &mut d.sheets {
        s.x += by[0];
        s.y += by[1];
    }
}

/// Gives sheet `k` (its place in `sheets::all`) the stock `stock`. A sheet that would come nearer than [`GAP_MM`] to the grown edge moves
/// away with everything on it, and so does all that lies beyond the old edge, so nothing changes its place on a sheet. What lies loose
/// beyond it moves too. Sheet 1 stays at (0, 0): when it is on the far side, the rest moves the other way. Sheets with their Z0 where
/// sheet 1 has it follow a new one there ([`super::follow_z_zero`]).
///
/// Nothing is changed when the result is refused, as it is when another sheet would be cut differently: by a group that cannot be moved
/// part by part, or because a sheet that moves would come to lie under something ([`Cuts`]).
pub(crate) fn set_stock(d: &mut ProjectData, k: usize, stock: Stock) -> Result<(), SheetError> {
    let old = *all(d).get(k).ok_or(SheetError::Missing)?;
    if !d.sheets.is_empty() && !sized(&stock) {
        return Err(SheetError::Size);
    }
    let mut grown = old.rect();
    let mut w = d.clone();
    for (axis, size) in [(0, stock.w), (1, stock.h)] {
        let was = grown[axis + 2];
        grown[axis + 2] = grown[axis] + size;
        if grown[axis + 2] > was {
            make_room(&mut w, k, axis, was, &mut grown);
        }
    }
    let boards = match k {
        0 => (&stock, None),
        _ => (&w.stock, Some(k - 1)),
    };
    let mut sheets = w.sheets.clone();
    if let Some(s) = boards.1.and_then(|i| sheets.get_mut(i)) {
        s.stock = stock.clone();
    }
    check(boards.0, &sheets)?;
    match boards.1 {
        None => {
            let was = std::mem::replace(&mut w.stock, stock);
            super::follow_z_zero(&mut w, &was);
        }
        Some(_) => w.sheets = sheets,
    }
    undisturbed(d, &w, k)?;
    *d = w;
    Ok(())
}

/// Refuses `after`, in which sheet `k` of `d` has another size, when anything else changed: what another sheet cuts, or the place of
/// something on this one, whatever a side that gets shorter leaves off it.
fn undisturbed(d: &ProjectData, after: &ProjectData, k: usize) -> Result<(), SheetError> {
    let of = |d: &ProjectData| all(d).get(k).map(|s| (s.id, [s.stock.w, s.stock.h]));
    let (Some((id, old)), Some((_, now))) = (of(d), of(after)) else {
        return Err(SheetError::Missing);
    };
    if d.sheets.is_empty() || old == now {
        return Ok(());
    }
    let before = Cuts::of(d);
    let most = [old[0].max(now[0]), old[1].max(now[1])];
    let shorter = most != now && !before.kept(&Cuts::of(after), Some(id));
    let longer = most != old && {
        let mut grown = after.clone();
        let own = match k {
            0 => Some(&mut grown.stock),
            _ => grown.sheets.get_mut(k - 1).map(|s| &mut s.stock),
        };
        if let Some(s) = own {
            [s.w, s.h] = most;
        }
        let grown = Cuts::of(&grown);
        !before.kept(&grown, Some(id)) || !before.still_on(id, &grown)
    };
    match shorter || longer {
        true => Err(SheetError::Disturbs),
        false => Ok(()),
    }
}

/// What [`restock`] did.
#[derive(Default)]
pub(crate) struct Restocked {
    pub effects: Effects,
    pub note: Option<String>,
    /// What was made again, for `Document::remaking`.
    pub remade: Remade,
}

/// [`set_stock`], and what is generated for the thickness of what it lies on follows on this sheet, and on no other: the note says what
/// does not fit. The project is left alone when it is refused.
pub(crate) fn restock(
    d: &mut ProjectData,
    k: usize,
    stock: Stock,
) -> Result<Restocked, SheetError> {
    let was = all(d).get(k).ok_or(SheetError::Missing)?.stock;
    let (t, size) = (was.t, [was.w, was.h]);
    if size != [stock.w, stock.h] && keep_size(d) {
        return Err(SheetError::Opened);
    }
    let mut w = d.clone();
    if d.sheets.is_empty() {
        let (note, remade) = stock_following(&mut w, stock);
        *d = w;
        return Ok(Restocked {
            note,
            remade,
            ..Restocked::default()
        });
    }
    set_stock(&mut w, k, stock.clone())?;
    let (mut note, mut remade) = (None, Remade::default());
    if (stock.t - t).abs() > 1e-12 {
        match crate::generators::follow_sheet(crate::generators::REGISTRY, &mut w, k) {
            Ok(done) => (note, remade) = (done.note(), done.remade),
            Err(e) => {
                return Ok(Restocked {
                    note: Some(e.to_string()),
                    ..Restocked::default()
                })
            }
        }
    }
    let effects = match size == [stock.w, stock.h] {
        true => Effects::default(),
        false => Standings::of(d).effects(&Standings::of(&w), Some),
    };
    *d = w;
    Ok(Restocked {
        effects,
        note,
        remade,
    })
}

/// What a new board of `d` has to say: what the sheet takes in, and what does not fit it.
fn said(d: &ProjectData, e: &Effects, note: Option<String>) -> Option<String> {
    let all: Vec<String> = (taken_in(d, e.started.len(), e.relief_started).into_iter())
        .chain(note)
        .collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// Makes sheet `id` `w` × `h` mm: other sheets make room ([`set_stock`]). Returns what that changes in what is cut.
pub(crate) fn set_size(
    d: &mut ProjectData,
    id: ObjectId,
    w: f64,
    h: f64,
) -> Result<Effects, SheetError> {
    let k = super::index_of(d, id).ok_or(SheetError::Missing)?;
    let now = all(d).get(k).ok_or(SheetError::Missing)?.stock.clone();
    Ok(restock(d, k, Stock { w, h, ..now })?.effects)
}

/// The first sheet becomes `stock`: with others beside it as [`restock`], so that they make room. Returns what the person should know, and
/// [`Restocked::remade`].
pub(crate) fn set_first_stock(d: &mut ProjectData, stock: Stock) -> (Option<String>, Remade) {
    match restock(d, 0, stock) {
        Ok(done) => (said(d, &done.effects, done.note), done.remade),
        Err(e) => (Some(e.to_string()), Remade::default()),
    }
}

/// The stock becomes `stock` on `d`, and the generated shapes that read it follow (`crate::generators`: finger joints cut
/// again for a new thickness), in the same working copy, so one undo puts the stock and the shapes back together. Returns a
/// note when a set does not fit the new stock (it keeps its shapes). When the generators refuse the change as a whole, the
/// stock stays as it was and the note says why: nothing changes. Only the thickness is followed: no registered generator
/// reads the stock's size, and the stock card sets a new size directly (`panel::Intent::changes`); a generator that reads
/// it needs both to follow it. With the note comes what was made again, for `Document::remaking`.
pub(crate) fn stock_following(d: &mut ProjectData, stock: Stock) -> (Option<String>, Remade) {
    use crate::generators::{follow, Dependency, Limits, Touched, REGISTRY};
    let old = std::mem::replace(&mut d.stock, stock);
    let mut touched = Vec::new();
    if (d.stock.t - old.t).abs() > 1e-12 {
        touched.push(Dependency::StockThickness);
    }
    let never = std::sync::atomic::AtomicBool::new(false);
    match follow(
        REGISTRY,
        d,
        &Touched::of(touched),
        &[],
        &never,
        Limits::default(),
    ) {
        Ok(done) => (done.note(), done.remade),
        Err(e) => {
            d.stock = old;
            (Some(e.to_string()), Remade::default())
        }
    }
}

/// Moves what lies beyond `was`, the old right (axis 0) or top (axis 1) edge of sheet `k`, away from its new place `grown`; what sticks
/// out over that edge from the sheet stays, with what is in it. `grown` follows
/// when the whole drawing moves to keep sheet 1 in place.
fn make_room(d: &mut ProjectData, k: usize, axis: usize, was: f64, grown: &mut Box4) {
    let other = 1 - axis;
    let rects: Vec<Box4> = all(d).iter().map(|s| s.rect()).collect();
    let beyond: Vec<bool> = (rects.iter().enumerate())
        .map(|(i, r)| i != k && r[axis] >= was)
        .collect();
    let short = (rects.iter().zip(&beyond))
        .filter(|(r, b)| **b && r[other] < grown[other + 2] && r[other + 2] > grown[other])
        .map(|(r, _)| grown[axis + 2] + GAP_MM - r[axis])
        .fold(0.0, f64::max);
    if short <= 0.0 {
        return;
    }
    let mut by = [0.0; 2];
    by[axis] = short.ceil();
    let goes = |h: &Home| match h {
        Home::On(i) => beyond.get(*i).copied().unwrap_or(false),
        Home::Beside(b) => um(b[axis]) >= um(was),
    };
    let away = |d: &mut ProjectData| {
        let places = Places::new(d);
        let moves = Parcels::of(d, &Homes::of(d)).moves(|b, homes| {
            let of_box = || goes(&places.of(b).map_or(Home::Beside(b), Home::On));
            let go = match homes.first().map(goes) {
                Some(first) if homes.iter().all(|h| goes(h) == first) => first,
                _ => of_box(),
            };
            if go {
                by
            } else {
                [0.0; 2]
            }
        });
        shift(d, &moves);
    };
    // each part of a group over several sheets goes with the sheet it lies on
    let apart = divided::torn(d, &Homes::of(d), goes);
    let each = |d: &mut ProjectData, sel: &Selection| {
        away(d);
        Ok((sel.clone(), lift::Made::new()))
    };
    if apart.is_empty() || lift::through(d, &apart, each, &apart).is_err() {
        away(d);
    }
    for (s, _) in (d.sheets.iter_mut().zip(beyond.iter().skip(1))).filter(|(_, b)| **b) {
        s.x += by[0];
        s.y += by[1];
    }
    if beyond.first() == Some(&true) {
        let back = by.map(|v| -v);
        shift_all(d, back);
        for (i, v) in grown.iter_mut().enumerate() {
            *v += back[i % 2];
        }
    }
}

/// Takes sheet `k` out; what lies on it stays in the drawing. When it is sheet 1, the next one takes its place at (0, 0), and the whole
/// drawing moves with it. Each other sheet keeps the clamps it had.
pub(crate) fn remove(d: &mut ProjectData, k: usize) -> Result<(), SheetError> {
    if d.sheets.is_empty() {
        return Err(SheetError::Last);
    }
    if k > d.sheets.len() {
        return Err(SheetError::Missing);
    }
    let gone = all(d).get(k).map_or(ObjectId::NONE, |s| s.id);
    for op in (d.ops.iter().filter(|o| o.p.sheet == Some(gone)))
        .map(|o| o.id)
        .collect::<Vec<_>>()
    {
        shapes::linked::leave_sheet(d, op);
    }
    if k > 0 {
        d.sheets.remove(k - 1);
        return Ok(());
    }
    let Sheet {
        id,
        x,
        y,
        stock,
        clamps,
        ..
    } = d.sheets.remove(0);
    d.stock = stock;
    // the one that takes the first place has no id of its own any more
    for o in d.ops.iter_mut().filter(|o| o.p.sheet == Some(id)) {
        o.p.sheet = Some(ObjectId::NONE);
    }
    if let Some(own) = clamps {
        let shared = std::mem::replace(&mut d.clamps, own);
        for s in &mut d.sheets {
            s.clamps.get_or_insert_with(|| shared.clone());
        }
    }
    shift_all(d, [-x, -y]);
    Ok(())
}
