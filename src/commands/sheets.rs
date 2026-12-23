//! The commands on the project's sheets ([`crate::sheets`]): add, duplicate, rename, change, remove, and move things to a sheet. A sheet
//! is named by its id; `ObjectId::NONE` is the first, which has none. Each command makes one step, or none when it is refused, and
//! says what it changed for the things that are cut ([`Effects`]).
use std::collections::HashSet;

use super::modify::copy_things;
use super::{run, run_selecting, translate_changes, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::{self, ObjectId};
use crate::model::{Clamp, ProjectData, Sheet, Stock};
use crate::opkind::OpKind;
use crate::pieces::is_piece_op;
use crate::selection::Selection;
use crate::shapes::linked::Feature;
use crate::sheets::effects::Standings;
use crate::sheets::{all, check, index_of, layout, Effects, Places, SheetError};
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
    /// The shapes and groups of an inlay on the duplicated sheet, which have no copy: its plug follows one pocket, or lies on the one
    /// blank it has.
    pub inlays: Selection,
}

/// Turns a command that can be refused inside its step into one that is refused without a step: `f` leaves the project alone when it
/// refuses.
fn stepped<T>(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut ProjectData) -> Result<T, SheetError>,
) -> Result<Outcome<T>, EditError> {
    let o = run(doc, Some(label), f)?;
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
    let mut sheet = Sheet {
        id: ObjectId::NONE,
        x: at[0],
        y: at[1],
        stock: stock.ok_or(SheetError::Missing)?,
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

fn room(d: &ProjectData, like: usize) -> Result<[f64; 2], SheetError> {
    let s = *all(d).get(like).ok_or(SheetError::Missing)?;
    layout::room_for(d, s.stock.w, s.stock.h)
}

/// Adds a sheet with the size, material and zero of sheet `like`, clear of everything drawn, so nothing lies on it. With the second
/// sheet, what lies beside the first is no longer cut ([`Effects::stopped`]).
pub fn add(doc: &mut Document, like: ObjectId) -> Result<Outcome<NewSheet>, EditError> {
    stepped(doc, tr("Add sheet"), |d| {
        let was = Standings::of(d);
        let k = index(d, like)?;
        let at = room(d, k)?;
        let id = push(d, k, at, None)?;
        Ok(NewSheet {
            id,
            effects: was.effects(&Standings::of(d), Some),
            copies: Selection::new(),
            left_out: 0,
            inlays: Selection::new(),
        })
    })
}

/// The shapes and placed groups live array `a` copies.
fn originals(d: &ProjectData, a: i64) -> impl Iterator<Item = ObjectId> + '_ {
    let shapes = d.loops.iter().filter(move |l| l.arr == Some(a));
    let groups = d.instances.iter().filter(move |i| i.arr == Some(a));
    shapes.map(|l| l.id).chain(groups.map(|i| i.id))
}

/// The shapes and placed groups that cannot be copied with their operations: those of a linked inlay, of a plug on a blank, and groups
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
    for o in d.ops.iter().filter(|o| is_piece_op(o)) {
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
    /// The live arrays that lie on it whole.
    arrays: Vec<i64>,
    /// How many copies of other arrays lie on it.
    left_out: usize,
    /// What lies on it and is [`one_of_a_kind`].
    inlays: Selection,
}

fn content(d: &ProjectData, k: usize) -> Content {
    let places = Places::new(d);
    let here = |b: Option<[f64; 4]>| b.and_then(|b| places.of(b)) == Some(k);
    let mut things: Selection = (d.loops.iter())
        .filter(|l| here(shapes::bbox(l)))
        .map(|l| l.id)
        .collect();
    let mut copies: Vec<(i64, bool)> = (expand::shape_copies(d).iter())
        .map(|c| (c.array, here(shapes::bbox(&c.shape))))
        .collect();
    for (i, cell) in expand::placements(d) {
        let on = here(parts::part_bbox(d, &i));
        match cell {
            Some((array, ..)) => copies.push((array, on)),
            None if on => {
                things.insert(i.id);
            }
            None => {}
        }
    }
    let single = one_of_a_kind(d);
    let inlays: Selection = things.intersection(&single).copied().collect();
    things.retain(|id| !inlays.contains(id));
    let beyond: HashSet<i64> = copies.iter().filter(|c| !c.1).map(|c| c.0).collect();
    let arrays: Vec<i64> = (d.arrays.iter().map(|a| a.id))
        .filter(|a| !beyond.contains(a) && originals(d, *a).all(|id| things.contains(&id)))
        .collect();
    let left_out = (copies.iter())
        .filter(|(a, on)| *on && !arrays.contains(a))
        .count();
    Content {
        things,
        arrays,
        left_out,
        inlays,
    }
}

/// Adds a copy of sheet `id` with copies of everything on it. The copy of a group is linked to the same definition, so a change to one
/// is a change to both; a live array that lies on the sheet whole is copied as one. The copies become the selection. The relief stays
/// where it is: a project has one. So does an inlay ([`NewSheet::inlays`]).
pub fn duplicate(doc: &mut Document, id: ObjectId) -> Result<Outcome<NewSheet>, EditError> {
    // refused before the step: this one also sets the selection
    index(doc.data(), id)
        .and_then(|k| room(doc.data(), k))
        .map_err(EditError::Sheets)?;
    let o = run_selecting(
        doc,
        Some(tr("Duplicate sheet")),
        |d| copy_sheet(d, id),
        |made| made.as_ref().ok().map(|m| m.copies.clone()),
    )?;
    Ok(Outcome {
        value: o.value.map_err(EditError::Sheets)?,
        changed: o.changed,
        revision: o.revision,
    })
}

fn copy_sheet(d: &mut ProjectData, id: ObjectId) -> Result<NewSheet, SheetError> {
    let was = Standings::of(d);
    let k = index(d, id)?;
    let at = room(d, k)?;
    let own = match k {
        0 => None,
        _ => d.sheets.get(k - 1).and_then(|s| s.clamps.clone()),
    };
    let from = (all(d).get(k))
        .map(|s| [s.x, s.y])
        .ok_or(SheetError::Missing)?;
    let Content {
        things,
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
    let copies: Selection = made.pairs.into_iter().map(|p| p.1).collect();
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

/// What [`set_stock`] did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reboard {
    pub effects: Effects,
    /// A generated set that does not fit the new thickness and keeps its shapes, or why nothing was changed.
    pub note: Option<String>,
}

/// Sheet `id` gets the size, thickness, material and zero of `stock` (and its name). Sheets that a larger one would reach move away with
/// everything on them, so nothing on another sheet is cut differently. The finger joints and boxes that follow the first sheet's
/// thickness do so in the same step (`commands::project::set_stock`).
pub fn set_stock(
    doc: &mut Document,
    id: ObjectId,
    stock: Stock,
) -> Result<Outcome<Reboard>, EditError> {
    stepped(doc, tr("Change sheet"), |d| {
        let was = Standings::of(d);
        let k = index(d, id)?;
        let mut w = d.clone();
        layout::set_stock(&mut w, k, stock.clone())?;
        let mut note = None;
        if k == 0 {
            // the generators see the old thickness become the new one
            let new = std::mem::replace(&mut w.stock, d.stock.clone());
            note = super::project::stock_following(&mut w, new);
            if w.stock != stock {
                return Ok(Reboard {
                    note,
                    ..Reboard::default()
                });
            }
        }
        *d = w;
        Ok(Reboard {
            effects: was.effects(&Standings::of(d), Some),
            note,
        })
    })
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
/// everything is on that one. When the first is removed the next takes its place, and the drawing moves with it.
pub fn remove(doc: &mut Document, id: ObjectId) -> Result<Outcome<Effects>, EditError> {
    stepped(doc, tr("Remove sheet"), |d| {
        let was = Standings::of(d);
        let k = index(d, id)?;
        let next = d.sheets.first().map(|s| s.id);
        layout::remove(d, k)?;
        Ok(was.effects(&Standings::of(d), |s| match k {
            0 if s.is_none() => None,
            0 if Some(s) == next => Some(ObjectId::NONE),
            _ if s == id => None,
            _ => Some(s),
        }))
    })
}

/// Moves the selection onto sheet `id`, as a drag would: to the place it has on its own sheet, or to the corner when it is on none, and
/// inside the sheet when it fits. Locked groups stay, as in a drag.
pub fn move_to_sheet(
    doc: &mut Document,
    sel: &Selection,
    id: ObjectId,
) -> Result<Outcome<Effects>, EditError> {
    doc.end_continuous();
    let d = doc.data();
    let was = Standings::of(d);
    let k = index(d, id).map_err(EditError::Sheets)?;
    let sheets = all(d);
    let changes = match (parts::selection_bbox(d, sel), sheets.get(k)) {
        (Some(b), Some(to)) => {
            let from = Places::new(d).of(b).and_then(|i| sheets.get(i));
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
