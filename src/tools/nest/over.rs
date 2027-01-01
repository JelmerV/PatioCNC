//! Nesting over several sheets ([plan](../../../docs/plans/sheets.md#6-nesting-over-sheets)). A part goes only on sheets as thick as the
//! one it lies on and of the same material, and copies of such a sheet are added when they are asked for. The largest parts go first,
//! each sheet is filled before the next, and what fits on one sheet goes on one ([`nest::spread`]).
//!
//! What moves: the parts of the selection ([`whole`]). A group with several outlines, such as an imported drawing, is taken apart for it
//! and stays one group. One that has linked copies, or that a live array repeats, moves whole, and so does every group with
//! [`Over::keep_groups`].
use super::whole;
use super::{
    aside, boxes, centred, clamps, inside_margin, nothing, others, unit_shapes, Guests, Params, Put,
};
use super::{
    border_note, copies_follow, COPIES, HOLES_NOT_USED, LEFT_OUT, NONE_FITS, PUT_ASIDE, SHARED,
};
use crate::commands::modify::{place, Placement};
use crate::i18n::{tr, tr_n};
use crate::ids::ObjectId;
use crate::model::{Clamp, LoopData, ProjectData, Stock};
use crate::parts::lift;
use crate::selection::Selection;
use crate::shapes::linked::Feature;
use crate::sheets::effects::Standings;
use crate::sheets::{self, layout, plugs, Effects, Places, SheetView, MAX_SHEETS};
use crate::tools::{StopFlag, ToolNote};
use crate::{nest, parts, shapes};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

/// Some groups moved whole though they hold several parts.
pub const GROUPS_WHOLE: &str = "nest.groups_whole";
/// Some groups moved whole, as something in them would not turn with its part.
pub const BEARINGS_WHOLE: &str = "nest.bearings_whole";
/// Some of the selection stays where it is, on a locked sheet or because an inlay's plug has its place on a sheet.
pub const STAYS: &str = "nest.stays";
/// Nothing of the selection can be nested.
pub const REFUSED: &str = "nest.refused";

/// Something with an operation is no longer cut, because from the second sheet on that takes lying on one.
pub const BESIDE: &str = "nest.beside";

/// Which sheets to use.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Over {
    /// The sheets to fill, by id (`ObjectId::NONE`: the first), in this order. One that is not in the project is passed over.
    pub sheets: Vec<ObjectId>,
    /// Add sheets when these are full.
    pub add: bool,
    /// The sheet that the board of a part is taken from that lies on none. An added sheet is a copy of this one, or, for parts of
    /// another board, of the first sheet of that board.
    pub active: ObjectId,
    /// Nothing is put on these, and what lies on them stays.
    pub locked: Vec<ObjectId>,
    /// Move every group whole.
    pub keep_groups: bool,
}

/// A sheet the plan adds: a copy of sheet `like` with its lower left corner at `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Added {
    like: ObjectId,
    at: [f64; 2],
}

/// What nesting over sheets would do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nested {
    added: Vec<Added>,
    moves: Vec<Placement>,
    /// The groups that are taken apart.
    apart: Selection,
    /// How many sheets the parts go on, and which share of these sheets is part (0 to 1).
    pub sheets: usize,
    pub used: f64,
    /// How many parts are nested, and how many found no place.
    pub parts: usize,
    pub left_out: usize,
    /// What it does to what is cut.
    pub effects: Effects,
    pub notes: Vec<ToolNote>,
}

impl Nested {
    /// How many sheets are added.
    pub fn added(&self) -> usize {
        self.added.len()
    }

    /// Whether it changes nothing.
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
    }

    /// With what it does to what is cut in `d`, which it was made for. `None` when it cannot be done.
    fn with_effects(mut self, d: &ProjectData) -> Option<Nested> {
        if self.is_empty() {
            return Some(self);
        }
        let mut after = d.clone();
        self.apply(&mut after).ok()?;
        self.effects = Standings::of(d).effects(&Standings::of(&after), Some);
        let stopped = self.effects.stopped.len() + usize::from(self.effects.relief_stopped);
        if stopped > 0 {
            // with what lay there before
            let all = sheets::jobs(&after).first().and_then(|j| j.beside.text());
            let text = all.unwrap_or_else(|| sheets::beside_text(stopped));
            self.notes.push(ToolNote::warning(BESIDE, text));
        }
        Some(self)
    }

    fn saying(note: ToolNote) -> Nested {
        Nested {
            notes: vec![note],
            ..Nested::default()
        }
    }

    /// Writes the plan into the project it was made for. An error is why a group cannot be put together again; `d` is not to be used
    /// then.
    pub(crate) fn apply(&self, d: &mut ProjectData) -> Result<(), &'static str> {
        self.add_sheets(d)?;
        let write = |d: &mut ProjectData, sel: &Selection| {
            place(d, &self.moves);
            Ok((sel.clone(), lift::Made::new()))
        };
        lift::through(d, &self.apart, write, &self.apart).map(|_| ())
    }

    fn add_sheets(&self, d: &mut ProjectData) -> Result<(), &'static str> {
        for a in &self.added {
            let (stock, clamps) = board(d, a.like);
            layout::add(d, stock, a.at, clamps).map_err(|e| e.text())?;
        }
        Ok(())
    }
}

/// The board of sheet `id` for a copy of it, with its clamps when it has its own.
fn board(d: &ProjectData, id: ObjectId) -> (Stock, Option<Vec<Clamp>>) {
    let own = d.sheets.iter().find(|s| s.id == id);
    let stock = sheets::unnamed(sheets::or_first(d, id).stock);
    (stock, own.and_then(|s| s.clamps.clone()))
}

/// Whether parts of one of these boards may go on the other.
fn alike(a: &Stock, b: &Stock) -> bool {
    (a.t - b.t).abs() <= 1e-9 && a.mat == b.mat && a.cut == b.cut
}

/// Nests `sel` over sheets. The same project and settings give the same plan. `None` once `stop` is set.
pub fn plan(
    d: &ProjectData,
    sel: &Selection,
    p: &Params,
    over: &Over,
    stop: &StopFlag,
) -> Option<Nested> {
    if let Some(why) = why_not(d, sel, p) {
        return Some(Nested::saying(why));
    }
    if let Some(nested) = planned(d, sel, p, over, stop)?.with_effects(d) {
        return Some(nested);
    }
    // the parts of a group have no way back into it
    let whole = Over {
        keep_groups: true,
        ..over.clone()
    };
    let mut nested = planned(d, sel, p, &whole, stop)?;
    nested.notes.push(groups_whole());
    Some(nested.with_effects(d).unwrap_or_default())
}

/// Why nothing of the selection is nested.
fn why_not(d: &ProjectData, sel: &Selection, p: &Params) -> Option<ToolNote> {
    let turning = || crate::why::nest_turning(d, sel).filter(|_| p.angles.len() > 1);
    let why = crate::why::movable(d, sel).or_else(turning)?;
    Some(ToolNote::warning(REFUSED, tr(why)))
}

fn groups_whole() -> ToolNote {
    ToolNote::info(
        GROUPS_WHOLE,
        tr("Groups with linked copies, or that a live array repeats, are moved whole: use Unlink on them first to nest their parts one by one."),
    )
}

fn bearings_whole() -> ToolNote {
    ToolNote::info(
        BEARINGS_WHOLE,
        tr("Groups with a tile fill or a linked inlay are moved whole while parts may turn: set the turning to none to nest their parts one by one."),
    )
}

/// `sel` without the plugs that have their place on a sheet and the groups that hold one; and these.
pub(super) fn without_plugs(d: &ProjectData, sel: &Selection) -> (Selection, Selection) {
    let mut fixed = Selection::new();
    for o in (d.ops.iter()).filter(|o| plugs::of_plug(d, o).is_some()) {
        let of_plug = |g: &&crate::model::ShapeGroup| matches!(&g.linked, Some(Feature::InlayPlug { plug, .. }) if *plug == o.id);
        let linked: Vec<i64> = d.groups.iter().filter(of_plug).map(|g| g.id).collect();
        let shapes = d.loops.iter().filter(|l| {
            l.grp.is_some_and(|g| linked.contains(&g))
                || l.ops.iter().all(|x| *x == o.id) && l.uses_operation(o.id)
        });
        fixed.extend(shapes.map(|l| l.id));
        let defs = crate::nesting::Defs::new(d);
        let held: Vec<ObjectId> = (plugs::groups_with(d, o.id).iter())
            .filter_map(|(k, _)| d.parts.get(*k).map(|p| p.id))
            .collect();
        fixed.extend(
            (d.instances.iter())
                .filter(|i| defs.levels(i).iter().any(|l| held.contains(&l.part.id)))
                .map(|i| i.id),
        );
    }
    sel.iter().partition(|id| !fixed.contains(id))
}

/// The shapes of each of `groups`.
fn held_by(d: &ProjectData, groups: &Selection) -> Vec<(ObjectId, Selection)> {
    let shapes = |id: &ObjectId| unit_shapes(d, &[*id]).iter().map(|l| l.id).collect();
    groups.iter().map(|id| (*id, shapes(id))).collect()
}

/// The groups of `sel` that hold several parts and can be taken apart, and why there are some that cannot. `turning`: the parts may turn.
fn to_take_apart(
    d: &ProjectData,
    sel: &Selection,
    turning: bool,
    thickness: impl Fn([f64; 4]) -> f64,
    stop: &StopFlag,
) -> Option<(Selection, Vec<ToolNote>)> {
    let mut refused = vec![];
    let mut out = Selection::new();
    for i in d.instances.iter().filter(|i| sel.contains(&i.id)) {
        let shapes = unit_shapes(d, &[i.id]);
        let t = shapes::bbox_many(shapes.iter()).map_or(0.0, &thickness);
        if !whole::several(d, &shapes, t, stop)? {
            continue;
        }
        let note = match lift::lift(d, &Selection::from([i.id])) {
            Err(_) => groups_whole(),
            // turned as a whole all of it turns, but by itself such a result does not turn with what it is made from
            Ok(l) if turning && shapes::linked::keeps_bearings(&l.data, &l.selection) => {
                bearings_whole()
            }
            Ok(_) => {
                out.insert(i.id);
                continue;
            }
        };
        if !refused.contains(&note) {
            refused.push(note);
        }
    }
    Some((out, refused))
}

/// The sheet that something with this box lies on, or the one whose board it takes when it lies on none.
fn board_of<'a>(d: &'a ProjectData, over: &Over) -> impl Fn([f64; 4]) -> SheetView<'a> {
    let places = Places::new(d);
    let all = sheets::all(d);
    let several = sheets::several(d);
    let first = sheets::or_first(d, over.active);
    move |b| {
        let k = places.of(b).filter(|_| several);
        k.and_then(|k| all.get(k)).copied().unwrap_or(first)
    }
}

/// The parts of one kind of board.
struct Kind<'a> {
    board: &'a Stock,
    units: Vec<usize>,
}

fn planned(
    d: &ProjectData,
    sel: &Selection,
    p: &Params,
    over: &Over,
    stop: &StopFlag,
) -> Option<Nested> {
    let mut out = Nested::default();
    let (mut sel, plugs) = without_plugs(d, sel);
    let mut held = vec![];
    let mut on: Cow<ProjectData> = Cow::Borrowed(d);
    if !over.keep_groups {
        let on_board = board_of(d, over);
        let (apart, refused) =
            to_take_apart(d, &sel, p.angles.len() > 1, |b| on_board(b).stock.t, stop)?;
        // that they can be is known by now
        if let Some(lifted) = (!apart.is_empty())
            .then(|| lift::lift(d, &apart).ok())
            .flatten()
        {
            sel.retain(|id| !apart.contains(id));
            sel.extend(lifted.selection.iter());
            on = Cow::Owned(lifted.data);
            held = held_by(d, &apart);
            out.apart = apart;
        }
        out.notes.extend(refused);
    }
    let d = on.as_ref();
    let all = sheets::all(d);
    let first = sheets::or_first(d, over.active);
    let lies_on = board_of(d, over);
    let whole::Parts {
        mut units,
        shared,
        mut stays,
    } = whole::parts(d, &sel, &plugs, |b| lies_on(b).stock.t, stop)?;
    stays.extend(super::on_sheets::leave_locked(d, &mut units, &over.locked));
    let Some(boxes) = boxes(d, &units) else {
        out.notes.push(nothing(!stays.is_empty()));
        return Some(out);
    };
    if !stays.is_empty() {
        out.notes.push(super::on_sheets::stays_note());
    }
    let drawn: Vec<Vec<LoopData>> = units.iter().map(|u| unit_shapes(d, u)).collect();
    let mut kinds: Vec<Kind> = vec![];
    for (k, b) in boxes.iter().enumerate() {
        let stock = lies_on(*b).stock;
        match kinds.iter_mut().find(|q| alike(q.board, stock)) {
            Some(q) => q.units.push(k),
            None => kinds.push(Kind {
                board: stock,
                units: vec![k],
            }),
        }
    }
    let shop = Shop {
        d,
        p,
        units: &units,
        drawn: &drawn,
        boxes: &boxes,
        stays: &stays,
        stop,
    };
    // the sheets that get parts, with the parts on them; `new` of them are added
    let mut filled: Vec<Filled> = vec![];
    let mut new = 0;
    let mut left_out: Vec<usize> = vec![];
    let (mut refused, mut part_area, mut sheet_area) = (false, 0.0, 0.0);
    for kind in &kinds {
        let mut fill: Vec<SheetView> = vec![];
        for id in &over.sheets {
            let sheet = all
                .iter()
                .find(|s| s.id == *id && alike(s.stock, kind.board));
            let free =
                |s: &&SheetView| !over.locked.contains(id) && fill.iter().all(|f| f.id != s.id);
            if let Some(s) = sheet.filter(free).copied() {
                fill.push(s);
            }
        }
        let like = std::iter::once(&first)
            .chain(&all)
            .find(|s| alike(s.stock, kind.board))
            .copied();
        let more = match over.add {
            true => MAX_SHEETS.saturating_sub(all.len() + new),
            false => 0,
        };
        let laid = shop.spread(kind, &fill, like.as_ref(), more)?;
        refused |= laid.refused;
        left_out.extend(laid.spread.left_out);
        for (k, puts) in laid.spread.filled {
            let there = fill.get(k).copied();
            let Some(like) = there.or(like) else { continue };
            new += usize::from(there.is_none());
            let area = |(k, ..): &Put| laid.areas.get(k).copied().unwrap_or(0.0);
            filled.push(Filled {
                new: there.is_none(),
                like,
                area: puts.iter().map(area).sum(),
                puts,
            });
        }
    }
    let mut after = d.clone();
    let mut room = without_moved(d, &units, &filled);
    for Filled {
        new,
        like,
        area,
        puts,
    } in filled
    {
        // an added sheet was packed with its corner at the origin
        let mut corner = [0.0; 2];
        if new {
            let (w, h) = (like.stock.w, like.stock.h);
            let (stock, clamps) = board(d, like.id);
            let added = layout::room_for(&room, w, h).and_then(|at| {
                layout::add(&mut room, stock.clone(), at, clamps.clone())?;
                layout::add(&mut after, stock, at, clamps).map(|_| at)
            });
            let Ok(at) = added else {
                left_out.extend(puts.iter().map(|(k, ..)| *k));
                continue;
            };
            out.added.push(Added { like: like.id, at });
            corner = at;
        }
        out.sheets += 1;
        part_area += area;
        sheet_area += like.stock.w * like.stock.h;
        for (k, angle, [x, y]) in puts {
            out.parts += 1;
            out.moves.push(Placement {
                unit: units[k].iter().copied().collect(),
                bbox: boxes[k],
                angle,
                at: [x + corner[0], y + corner[1]],
            });
        }
    }
    out.left_out = left_out.len();
    out.used = if sheet_area > 0.0 {
        part_area / sheet_area
    } else {
        0.0
    };
    out.notes
        .extend(border_note(d, left_out.iter().map(|k| &drawn[*k])));
    let too_large =
        |left_out: &[usize]| super::too_large_note(d, p, left_out.iter().map(|k| &drawn[*k]));
    if refused {
        out.notes
            .push(ToolNote::warning(HOLES_NOT_USED, super::holes_not_used()));
    }
    if out.moves.is_empty() {
        out.apart = Selection::new();
        out.notes.push(ToolNote::warning(
            NONE_FITS,
            tr("None of the parts fits on a sheet of its thickness and material. Try a smaller gap or margin, or allow turning."),
        ));
        out.notes.extend(too_large(&left_out));
        return Some(out);
    }
    let shared = shared
        .iter()
        .filter(|id| units.iter().any(|u| u.contains(id)));
    match shared.count() as u64 {
        0 => {}
        n => out.notes.push(ToolNote::warning(SHARED, tr_n(
            n,
            "{n} shape is worked into several parts, such as a groove across two or a pocket around them. It goes with one of them at most: to keep those parts together, group them and use “Keep groups together”.",
            "{n} shapes are worked into several parts, such as a groove across two or a pocket around them. Each goes with one of them at most: to keep those parts together, group them and use “Keep groups together”.",
        ))),
    }
    if copies_follow(d, &units, &drawn) {
        out.notes
            .push(ToolNote::warning(COPIES, super::copies_note()));
    }
    left_out.sort_unstable();
    put_aside(
        &mut out,
        after,
        all.len(),
        &units,
        &boxes,
        &left_out,
        p.gap.max(0.0),
    );
    out.notes.extend(too_large(&left_out));
    // a group that nothing moves in is left as it is
    let moved: Selection = (out.moves.iter().flat_map(|m| &m.unit)).copied().collect();
    for (group, _) in held.iter().filter(|(_, own)| own.is_disjoint(&moved)) {
        out.apart.remove(group);
    }
    Some(out)
}

/// A sheet that gets parts: one of the project, or a new one like it.
struct Filled<'a> {
    new: bool,
    like: SheetView<'a>,
    puts: Vec<Put>,
    /// The area of its parts, mm².
    area: f64,
}

/// The project without what the parts of `filled` leave free, for the room of new sheets. The shape of an array stays: its copies are not
/// nested and lie round it.
fn without_moved(d: &ProjectData, units: &[Vec<ObjectId>], filled: &[Filled]) -> ProjectData {
    let puts = filled.iter().flat_map(|f| &f.puts);
    let moved: Selection = puts.flat_map(|(k, ..)| units[*k].iter().copied()).collect();
    let mut room = d.clone();
    room.loops
        .retain(|l| l.arr.is_some() || !moved.contains(&l.id));
    room.instances
        .retain(|i| i.arr.is_some() || !moved.contains(&i.id));
    room
}

/// Moves the parts `left_out` beside the sheets that the nested ones would lie on, and says how many there are. `after`: the project
/// with the added sheets, which has `before` sheets of its own.
fn put_aside(
    out: &mut Nested,
    mut after: ProjectData,
    before: usize,
    units: &[Vec<ObjectId>],
    boxes: &[[f64; 4]],
    left_out: &[usize],
    gap: f64,
) {
    if left_out.is_empty() {
        return;
    }
    place(&mut after, &out.moves);
    let taken: Vec<[f64; 4]> = (out.moves.iter())
        .filter_map(|m| parts::selection_bbox(&after, &m.unit))
        // one that a sheet found no room for may lie where another came
        .chain(sheets::all(&after).iter().skip(before).map(|s| s.rect()))
        .collect();
    let aside = aside(&after, boxes, left_out, &taken, gap);
    let (put, stay) = (aside.len() as u64, (left_out.len() - aside.len()) as u64);
    out.moves.extend(aside.into_iter().map(|(k, at)| Placement {
        unit: units[k].iter().copied().collect(),
        bbox: boxes[k],
        angle: 0.0,
        at,
    }));
    if stay > 0 {
        out.notes
            .push(ToolNote::warning(LEFT_OUT, super::left_note(stay)));
    }
    if put > 0 {
        out.notes.push(ToolNote::warning(
            PUT_ASIDE,
            tr_n(
                put,
                "{n} part did not fit and goes beside the sheets, as a nested part takes its place.",
                "{n} parts did not fit and go beside the sheets, as nested parts take their places.",
            ),
        ));
    }
}

/// What the packing of a sheet needs.
struct Shop<'a> {
    d: &'a ProjectData,
    p: &'a Params,
    units: &'a [Vec<ObjectId>],
    drawn: &'a [Vec<LoopData>],
    boxes: &'a [[f64; 4]],
    /// What of the selection stays. It is never nested over.
    stays: &'a Selection,
    stop: &'a StopFlag,
}

/// A sheet to pack: what is inside its margin, and what is there already.
struct Bed {
    area: [f64; 4],
    blocked: Vec<nest::Part>,
}

/// Where the parts of one kind go.
struct Laid {
    spread: nest::Spread<Put>,
    /// The area of each part, mm².
    areas: HashMap<usize, f64>,
    /// Whether a hole is cut out but not used ([`HOLES_NOT_USED`]).
    refused: bool,
}

impl Shop<'_> {
    /// Where the parts of `kind` go on the sheets `fill` and on at most `more` copies of `like`. `None` when it was stopped.
    fn spread(
        &self,
        kind: &Kind,
        fill: &[SheetView],
        like: Option<&SheetView>,
        more: usize,
    ) -> Option<Laid> {
        let (d, p, t) = (self.d, self.p, kind.board.t);
        let of = |k: &usize| (self.drawn[*k].clone(), self.boxes[*k]);
        let (drawn, boxes): (Vec<_>, Vec<_>) = kind.units.iter().map(of).unzip();
        let guests = p.holes.then(|| Guests::new(d, &drawn, &boxes));
        let mut refused = false;
        let mut parts: HashMap<usize, nest::Part> = HashMap::new();
        for (n, &k) in kind.units.iter().enumerate() {
            if self.stop.load(Ordering::Relaxed) {
                return None;
            }
            let (part, no) = super::part_of_unit(d, t, &drawn[n], guests.as_ref(), Some(n));
            refused |= no;
            parts.insert(k, centred(part, boxes[n]));
        }
        let only = (!p.clear).then_some(self.stays);
        let others = others(d, t, self.units, only, guests.as_ref(), self.stop);
        if self.stop.load(Ordering::Relaxed) {
            return None;
        }
        let bed = |sheet: &SheetView| {
            let area = inside_margin(sheet, p)?;
            let near = |b: [f64; 4]| {
                b[0] < area[2] + p.gap
                    && b[2] > area[0] - p.gap
                    && b[1] < area[3] + p.gap
                    && b[3] > area[1] - p.gap
            };
            let there = others
                .iter()
                .filter(|(part, _)| part.bbox().is_some_and(near));
            let mut blocked = clamps(sheet);
            blocked.extend(there.map(|(part, _)| part.clone()));
            Some(Bed { area, blocked })
        };
        let beds: Vec<Option<Bed>> = fill.iter().map(bed).collect();
        let new: Option<Bed> = like.and_then(|like| {
            let sheet = SheetView {
                x: 0.0,
                y: 0.0,
                ..*like
            };
            Some(Bed {
                area: inside_margin(&sheet, p)?,
                blocked: clamps(&sheet),
            })
        });
        let bed = |k: Option<usize>| match k {
            Some(k) => beds[k].as_ref(),
            None => new.as_ref(),
        };
        let areas: HashMap<usize, f64> = parts.iter().map(|(k, q)| (*k, q.area())).collect();
        let may = |k: Option<usize>, left: &[usize]| {
            let room = bed(k).map_or(0.0, |b| (b.area[2] - b.area[0]) * (b.area[3] - b.area[1]));
            left.iter().filter_map(|k| areas.get(k)).sum::<f64>() <= room
        };
        let pack = |k: Option<usize>, left: &[usize]| {
            let puts = bed(k).map_or(vec![], |b| self.pack(b, left, &parts));
            (!self.stop.load(Ordering::Relaxed)).then_some(puts)
        };
        let spread = nest::spread(kind.units.clone(), fill.len(), more, may, pack)?;
        Some(Laid {
            spread,
            areas,
            refused,
        })
    }

    /// What of the parts `left` goes on `bed`, by the parts' outlines or in rows of their boxes.
    fn pack(
        &self,
        bed: &Bed,
        left: &[usize],
        parts: &HashMap<usize, nest::Part>,
    ) -> Vec<(usize, Put)> {
        let (p, boxes) = (self.p, self.boxes);
        let put = |item: usize, angle: f64, at: [f64; 2]| (left[item], (left[item], angle, at));
        if p.outlines {
            let these: Vec<nest::Part> =
                left.iter().filter_map(|k| parts.get(k).cloned()).collect();
            let problem = nest::Problem {
                parts: &these,
                sheet: bed.area,
                gap: p.gap,
                angles: &p.angles,
                blocked: &bed.blocked,
            };
            let mut search = nest::Search::filling(&problem, self.stop.clone());
            search.round();
            let found = search.best().placed;
            return (found.iter().map(|q| put(q.item, q.angle, [q.x, q.y]))).collect();
        }
        let size = |k: &usize| (boxes[*k][2] - boxes[*k][0], boxes[*k][3] - boxes[*k][1]);
        let dims: Vec<(f64, f64)> = left.iter().map(size).collect();
        let blocked: Vec<[f64; 4]> = bed.blocked.iter().filter_map(nest::Part::bbox).collect();
        let found = nest::nest(&dims, bed.area, p.gap, p.angles.len() > 1, &blocked).placed;
        let turn = |turned: bool| if turned { 90.0 } else { 0.0 };
        (found
            .iter()
            .map(|q| put(q.item, turn(q.turned), [q.x, q.y])))
        .collect()
    }
}
