//! The commands on the project's sheets ([`crate::sheets`]): add, duplicate, rename, change, remove, and move things to a sheet. A sheet
//! is named by its id; `ObjectId::NONE` is the first, which has none. Each command makes one step, or none when it is refused, and
//! says what it changed for the things that are cut ([`Effects`]).
use std::collections::HashSet;

use super::modify::copy_things;
use super::{on_working_copy, run, run_selecting, translate_changes, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::generators::Remade;
use crate::i18n::tr;
use crate::ids::ObjectId;
use crate::model::{Clamp, ProjectData, Sheet, Stock};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::linked::Feature;
use crate::sheets::divided::{self, Home, Homes};
use crate::sheets::effects::Cuts;
use crate::sheets::effects::Standings;
use crate::sheets::{all, index_of, layout, of_plug, Effects, SheetError};
use crate::{expand, parts, shapes};

/// A sheet a command made.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSheet {
    pub id: ObjectId,
    pub effects: Effects,
    /// The copies that lie on it ([`duplicate`]).
    pub copies: Selection,
    /// Copies of a live array on the duplicated sheet that the new one is without, because the array also reaches beyond that sheet.
    pub left_out: usize,
    /// The shapes and groups of an inlay on the duplicated sheet, which have no copy: its plug follows one pocket, or has its
    /// place on one sheet.
    pub inlays: Selection,
}

impl NewSheet {
    fn empty(id: ObjectId, effects: Effects) -> Self {
        Self {
            id,
            effects,
            copies: Selection::new(),
            left_out: 0,
            inlays: Selection::new(),
        }
    }
}

/// Turns a command that can be refused inside its step into one that is refused without a step: `f` leaves the project alone when it
/// refuses.
fn stepped<T>(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut ProjectData) -> Result<T, SheetError>,
) -> Result<Outcome<T>, EditError> {
    done(run(doc, Some(label), f)?)
}

fn done<T>(o: Outcome<Result<T, SheetError>>) -> Result<Outcome<T>, EditError> {
    Ok(Outcome {
        value: o.value.map_err(EditError::Sheets)?,
        changed: o.changed,
        revision: o.revision,
    })
}

fn index(d: &ProjectData, id: ObjectId) -> Result<usize, SheetError> {
    index_of(d, id).ok_or(SheetError::Missing)
}

/// Puts a new sheet at `at` with the board of sheet `like`, without its name.
fn push(
    d: &mut ProjectData,
    like: usize,
    at: [f64; 2],
    clamps: Option<Vec<Clamp>>,
) -> Result<ObjectId, SheetError> {
    let stock = all(d).get(like).map(|s| crate::sheets::unnamed(s.stock));
    layout::add(d, stock.ok_or(SheetError::Missing)?, at, clamps)
}

fn room(d: &ProjectData, like: usize) -> Result<[f64; 2], SheetError> {
    let s = *all(d).get(like).ok_or(SheetError::Missing)?;
    layout::room_for(d, s.stock.w, s.stock.h)
}

/// [`room`] for a copy of sheet `like`, with what sticks out over its edges.
fn room_for_copy(d: &ProjectData, like: usize) -> Result<[f64; 2], SheetError> {
    let s = *all(d).get(like).ok_or(SheetError::Missing)?;
    let r = s.rect();
    let b = Homes::of(d).reach(like).unwrap_or(r);
    let over = [r[0] - b[0], r[1] - b[1], b[2] - r[2], b[3] - r[3]].map(|v| v.max(0.0));
    layout::room_with(d, [s.stock.w, s.stock.h], over)
}

/// Adds a sheet with the size, material and zero of sheet `like`, clear of everything drawn, so nothing lies on it. With the second
/// sheet, what lies beside the first is no longer cut ([`Effects::stopped`]).
pub fn add(doc: &mut Document, like: ObjectId) -> Result<Outcome<NewSheet>, EditError> {
    stepped(doc, tr("Add sheet"), |d| {
        let was = Standings::of(d);
        let k = index(d, like)?;
        let at = room(d, k)?;
        let id = push(d, k, at, None)?;
        Ok(NewSheet::empty(id, was.effects(&Standings::of(d), Some)))
    })
}

/// Adds a second sheet like the first under what lies wholly beside it ([`crate::sheets::room_here`]), so that it is cut from there.
pub fn add_here(doc: &mut Document) -> Result<Outcome<NewSheet>, EditError> {
    stepped(doc, tr("Add sheet"), |d| {
        let was = Standings::of(d);
        let at = crate::sheets::room_here(d).ok_or(SheetError::NoPlace)?;
        let id = push(d, 0, at, None)?;
        Ok(NewSheet::empty(id, was.effects(&Standings::of(d), Some)))
    })
}

/// The shapes and placed groups live array `a` copies.
fn originals(d: &ProjectData, a: i64) -> impl Iterator<Item = ObjectId> + '_ {
    let shapes = d.loops.iter().filter(move |l| l.arr == Some(a));
    let groups = d.instances.iter().filter(move |i| i.arr == Some(a));
    shapes.map(|l| l.id).chain(groups.map(|i| i.id))
}

/// The shapes and placed groups that cannot be copied with their operations: those of a linked inlay, of a plug that was put on a sheet, and groups
/// with an inlay inside (`parts::inlay_conflicts`).
fn one_of_a_kind(d: &ProjectData) -> Selection {
    let mut out = Selection::new();
    for g in &d.groups {
        if let Some(Feature::InlayPlug { sources, .. }) = &g.linked {
            out.extend(sources);
            out.extend(
                (d.loops.iter())
                    .filter(|l| l.grp == Some(g.id))
                    .map(|l| l.id),
            );
        }
    }
    for o in d.ops.iter().filter(|o| of_plug(d, o).is_some()) {
        out.extend((d.loops.iter()).filter(|l| d.op_cuts(o, l)).map(|l| l.id));
    }
    let inlays: Vec<_> = (d.ops.iter())
        .filter(|o| matches!(o.p.kind, OpKind::Inlay | OpKind::Plug))
        .collect();
    let holding = parts::holding(d, |l| inlays.iter().any(|o| d.op_cuts(o, l)));
    out.extend(
        (d.instances.iter())
            .filter(|i| holding.contains(&i.part))
            .map(|i| i.id),
    );
    out
}

/// What is copied of sheet `k`.
struct Content {
    /// Its shapes and placed groups.
    things: Selection,
    /// Placed groups with parts on it and elsewhere too.
    divided: Vec<ObjectId>,
    /// The live arrays that lie on it whole.
    arrays: Vec<i64>,
    /// How many copies of other arrays lie on it.
    left_out: usize,
    /// What lies on it and is [`one_of_a_kind`].
    inlays: Selection,
}

fn content(d: &ProjectData, k: usize) -> Content {
    let homes = Homes::of(d);
    let here = |h: Option<Home>| h == Some(Home::On(k));
    let mut things: Selection = (d.loops.iter())
        .filter(|l| here(homes.of_shape(l.id, None)))
        .map(|l| l.id)
        .collect();
    // the array, whether something of the copy lies on the sheet and whether all of it does
    let mut copies: Vec<(i64, bool, bool)> = (expand::shape_copies(d).iter())
        .map(|c| (c, Some((c.array, c.cell.col, c.cell.row))))
        .map(|(c, cell)| (c.array, here(homes.of_shape(c.src, cell))))
        .map(|(array, on)| (array, on, on))
        .collect();
    let mut parted = vec![];
    for (i, cell) in expand::placements(d) {
        let of = homes.groups.get(&(i.id, cell)).map_or(&[][..], |v| v);
        let some = of.iter().any(|h| here(Some(*h)));
        let whole = some && of.iter().all(|h| here(Some(*h)));
        match cell {
            Some((array, ..)) => copies.push((array, some, whole)),
            None if whole => {
                things.insert(i.id);
            }
            None if some => parted.push(i.id),
            None => {}
        }
    }
    let single = one_of_a_kind(d);
    let inlays: Selection = (things.iter().chain(&parted))
        .filter(|id| single.contains(id))
        .copied()
        .collect();
    things.retain(|id| !inlays.contains(id));
    parted.retain(|id| !inlays.contains(id));
    let beyond: HashSet<i64> = copies.iter().filter(|c| !c.2).map(|c| c.0).collect();
    let arrays: Vec<i64> = (d.arrays.iter().map(|a| a.id))
        .filter(|a| !beyond.contains(a) && originals(d, *a).all(|id| things.contains(&id)))
        .collect();
    let left_out = (copies.iter())
        .filter(|(a, on, _)| *on && !arrays.contains(a))
        .count();
    Content {
        things,
        divided: parted,
        arrays,
        left_out,
        inlays,
    }
}

/// Adds a copy of sheet `id` with copies of everything on it. The copy of a group is linked to the same definition, so a change to one
/// is a change to both; of a group with parts elsewhere too only what lies on the sheet is copied, as a group of its own. A live array that
/// lies on the sheet whole is copied as one. The copies become the selection. The relief stays
/// where it is: a project has one. So does an inlay ([`NewSheet::inlays`]).
pub fn duplicate(doc: &mut Document, id: ObjectId) -> Result<Outcome<NewSheet>, EditError> {
    // refused before the step: this one also sets the selection
    index(doc.data(), id)
        .and_then(|k| room_for_copy(doc.data(), k))
        .map_err(EditError::Sheets)?;
    let o = run_selecting(
        doc,
        Some(tr("Duplicate sheet")),
        |d| {
            // left alone when it is refused
            let mut w = d.clone();
            let made = copy_sheet(&mut w, id)?;
            *d = w;
            Ok(made)
        },
        |made| made.as_ref().ok().map(|m| m.copies.clone()),
    )?;
    Ok(Outcome {
        value: o.value.map_err(EditError::Sheets)?,
        changed: o.changed,
        revision: o.revision,
    })
}

fn copy_sheet(d: &mut ProjectData, id: ObjectId) -> Result<NewSheet, SheetError> {
    let (was, cuts) = (Standings::of(d), Cuts::of(d));
    let k = index(d, id)?;
    let at = room_for_copy(d, k)?;
    let own = match k {
        0 => None,
        _ => d.sheets.get(k - 1).and_then(|s| s.clamps.clone()),
    };
    let from = (all(d).get(k))
        .map(|s| [s.x, s.y])
        .ok_or(SheetError::Missing)?;
    let Content {
        things,
        divided,
        arrays,
        left_out,
        inlays,
    } = content(d, k);
    let id = push(d, k, at, own)?;
    let made = copy_things(d, &things);
    for a in arrays {
        let Some(mut g) = d.arrays.iter().find(|g| g.id == a).cloned() else {
            continue;
        };
        g.id = d.arrays.iter().map(|g| g.id).max().unwrap_or(0) + 1;
        let from: HashSet<ObjectId> = originals(d, a).collect();
        let mine: Selection = (made.pairs.iter())
            .filter(|p| from.contains(&p.0))
            .map(|p| p.1)
            .collect();
        for l in d.loops.iter_mut().filter(|l| mine.contains(&l.id)) {
            l.arr = Some(g.id);
        }
        for i in d.instances.iter_mut().filter(|i| mine.contains(&i.id)) {
            i.arr = Some(g.id);
        }
        d.arrays.push(g);
    }
    let mut copies: Selection = made.pairs.into_iter().map(|p| p.1).collect();
    for id in divided {
        copies.extend(divided::copy_on(d, id, k));
    }
    let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
    parts::translate_selection(d, &copies, dx, dy);
    for t in (d.groups.iter_mut())
        .filter(|g| made.texts.contains(&g.id))
        .filter_map(|g| g.text.as_mut())
    {
        for p in &mut t.path {
            *p = [p[0] + dx, p[1] + dy];
        }
    }
    // with the second sheet, what lies beside the first is no longer cut, which the effects say
    let now = Cuts::of(d);
    let kept = match d.sheets.len() {
        1 => now.still_on(ObjectId::NONE, &cuts),
        _ => cuts.kept(&now, None),
    };
    if !kept {
        return Err(SheetError::Disturbs);
    }
    Ok(NewSheet {
        id,
        effects: was.effects(&Standings::of(d), Some),
        copies,
        left_out,
        inlays,
    })
}

/// Names sheet `id`; an empty name takes the name away.
pub fn rename(doc: &mut Document, id: ObjectId, name: &str) -> Result<Outcome<()>, EditError> {
    stepped(doc, tr("Rename sheet"), |d| {
        let k = index(d, id)?;
        let stock = match k {
            0 => Some(&mut d.stock),
            _ => d.sheets.get_mut(k - 1).map(|s| &mut s.stock),
        };
        stock.ok_or(SheetError::Missing)?.name = name.trim().to_string();
        Ok(())
    })
}

/// Whether Nest leaves sheet `id` alone.
pub fn set_nest_lock(
    doc: &mut Document,
    id: ObjectId,
    lock: bool,
) -> Result<Outcome<()>, EditError> {
    let label = match lock {
        true => tr("Lock sheet for nesting"),
        false => tr("Unlock sheet for nesting"),
    };
    stepped(doc, label, |d| {
        let stock = match index(d, id)? {
            0 => Some(&mut d.stock),
            k => d.sheets.get_mut(k - 1).map(|s| &mut s.stock),
        };
        stock.ok_or(SheetError::Missing)?.nest_lock = lock;
        Ok(())
    })
}

/// What [`set_stock`] did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reboard {
    /// Not worked out for a sheet that keeps its size.
    pub effects: Effects,
    /// A generated set that does not fit the new thickness and keeps its shapes, or why nothing was changed.
    pub note: Option<String>,
}

/// Sheet `id` gets the size, thickness, material and zero of `stock` (and its name). Sheets that a larger one would reach move away with
/// everything on them, each part of a group on its own. It is refused when that cannot be done without cutting another sheet differently
/// (`SheetError::Disturbs`). The finger joints and boxes on it that follow the
/// thickness do so in the same step (`commands::project::set_stock`).
pub fn set_stock(
    doc: &mut Document,
    id: ObjectId,
    stock: Stock,
) -> Result<Outcome<Reboard>, EditError> {
    let f = |d: &mut ProjectData| match restock(d, id, stock) {
        Ok((done, remade)) => (Ok(done), remade),
        Err(e) => (Err(e), Remade::default()),
    };
    done(on_working_copy(doc, Some(tr("Change sheet")), false, f)?)
}

/// [`set_stock`] on a project, with what was made again, for `Document::remaking`. It leaves the project alone when it
/// refuses.
pub(super) fn restock(
    d: &mut ProjectData,
    id: ObjectId,
    stock: Stock,
) -> Result<(Reboard, Remade), SheetError> {
    let k = index(d, id)?;
    let layout::Restocked {
        effects,
        note,
        remade,
    } = layout::restock(d, k, stock)?;
    Ok((Reboard { effects, note }, remade))
}

/// The batch that makes `clamps` the clamps sheet `id` is cut with: its own, or those it shares with the other sheets. Empty when they are
/// so already, or the sheet is gone.
pub(super) fn clamp_changes(d: &ProjectData, id: ObjectId, clamps: Vec<Clamp>) -> Vec<Change> {
    let sheet = (d.sheets.iter()).find(|s| id.is_real() && s.id == id);
    match sheet {
        Some(s) if s.clamps.is_some() => {
            let value = Sheet {
                clamps: Some(clamps),
                ..s.clone()
            };
            match value == *s {
                true => vec![],
                false => vec![Change::Sheet(ListEdit::Replace { id, value })],
            }
        }
        None if id.is_real() => vec![],
        _ if clamps == d.clamps => vec![],
        _ => vec![Change::SetClamps(clamps)],
    }
}

/// Sets the clamps of sheet `id`, from its corner. `None`: the same as on the first sheet, for which it changes nothing.
pub fn set_clamps(
    doc: &mut Document,
    id: ObjectId,
    clamps: Option<Vec<Clamp>>,
) -> Result<Outcome<()>, EditError> {
    stepped(doc, tr("Change clamps"), |d| {
        match (index(d, id)?, clamps) {
            (0, Some(c)) => d.clamps = c,
            (0, None) => {}
            (k, c) => d.sheets.get_mut(k - 1).ok_or(SheetError::Missing)?.clamps = c,
        }
        Ok(())
    })
}

/// Removes sheet `id`. What lies on it stays in the drawing and is no longer cut ([`Effects::stopped`]), unless one sheet is left: then
/// everything is cut from that one, also what lay on this one or beside them ([`Effects::shifted`], [`Effects::started`]). When the first is removed the next takes its place, and the drawing moves with it.
pub fn remove(doc: &mut Document, id: ObjectId) -> Result<Outcome<Effects>, EditError> {
    stepped(doc, tr("Remove sheet"), |d| {
        let was = Standings::of(d);
        let k = index(d, id)?;
        let next = d.sheets.first().map(|s| s.id);
        layout::remove(d, k)?;
        crate::sheets::unlock_alone(d);
        Ok(was.effects(&Standings::of(d), |s| match k {
            0 if s.is_none() => None,
            0 if Some(s) == next => Some(ObjectId::NONE),
            _ if s == id => None,
            _ => Some(s),
        }))
    })
}

/// Moves the selection onto sheet `id`, as a drag would: to the place it has on its own sheet, or to the corner when it is on none, and
/// inside the sheet when it fits. When something selected has to stay where it is, nothing moves and the document's follow note says why.
pub fn move_to_sheet(
    doc: &mut Document,
    sel: &Selection,
    id: ObjectId,
) -> Result<Outcome<Effects>, EditError> {
    doc.end_continuous();
    let d = doc.data();
    let was = Standings::of(d);
    let k = index(d, id).map_err(EditError::Sheets)?;
    if let Some(why) = crate::why::movable(d, sel) {
        return Ok(super::did_nothing(doc, tr("Move to sheet"), why));
    }
    let sheets = all(d);
    let changes = match (parts::selection_bbox(d, sel), sheets.get(k)) {
        (Some(b), Some(to)) => {
            // of a group with parts on several, the one with the most of it
            let most = crate::sheets::holding(d, sel).first().copied();
            let from = match sheets.len() {
                1 => sheets.first(),
                _ => most.and_then(|id| sheets.iter().find(|s| s.id == id)),
            };
            let by = |axis: usize, corner: f64, size: f64, from: Option<f64>| {
                let side = b[axis + 2] - b[axis];
                // with one sheet or on its own already: where it is
                let place = from.map_or(0.0, |f| b[axis] - f);
                let place = if side <= size {
                    place.clamp(0.0, size - side)
                } else {
                    place
                };
                // on the 1/1000 mm grid, so a shape keeps its form
                ((corner + place - b[axis]) * shapes::S).round() / shapes::S
            };
            let dx = by(0, to.x, to.stock.w, from.map(|f| f.x));
            let dy = by(1, to.y, to.stock.h, from.map(|f| f.y));
            translate_changes(d, sel, dx, dy)
        }
        _ => vec![],
    };
    let o = super::commit(doc, Some(tr("Move to sheet")), changes, false)?;
    let effects = was.effects(&Standings::of(doc.data()), Some);
    Ok(Outcome {
        value: effects,
        changed: o.changed,
        revision: o.revision,
    })
}
