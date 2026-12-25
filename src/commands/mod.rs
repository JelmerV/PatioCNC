//! Typed application commands (R3.2, K13): free functions over [`Document`] that build a batch of typed
//! [`Change`]s from the current project and apply it through the journal, returning an [`Outcome`]. Each has a pure builder
//! beside it (`&ProjectData` in, `Vec<Change>` out) so the GUI, the CLI and headless tests run the same decision.
//!
//! Commands never take a closure over the project. The project panel, whose cards are drawn every frame, asks for its
//! edits as [`panel::Intent`]s. A batch includes its own reference repairs (manual tabs on a deleted
//! shape, an array or Part left without users), so its inverse puts them back. It also holds what the generated sets that
//! read the edited shapes make of the edit (a text along a shape that moved, Ext 5i), so one undo takes both back.

use crate::selection::Selection;
use std::collections::{HashMap, HashSet};

use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::{Changed, Document};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::sheets::{several, Boards};
use crate::{shapes, why};

/// What a command did: its value, which part of the project changed and the document's edit version afterwards (the
/// revision a generation or export request carries).
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome<T> {
    pub value: T,
    pub changed: Changed,
    pub revision: u64,
}

/// What the generators make of an edit (Ext 5i): the sets that read what `w` changed against `before` (a text along a shape
/// that moved) are made again on `w`, in the same step; the stock's thickness is the stock commands' to follow. An ordinary edit is never refused by a generator: when the
/// coordinator refuses, `w` keeps the edit alone and every set its shapes. Projects whose sets read nothing an edit can
/// change pay one index build. Returns whether a set changed, and what the sets had to say (`Regenerated::note`: a text that
/// follows no longer, a font that is missing) or why the coordinator made none again; the commands keep that on the
/// document (`Document::take_follow_note`), one note per step. A frame of a gesture (`continuous`) leaves the sets that move over the
/// sheets as they are: they are made for the sheet they end on ([`moved`]), not for each one they pass.
fn follow(before: &ProjectData, w: &mut ProjectData, continuous: bool) -> (bool, Option<String>) {
    let never = std::sync::atomic::AtomicBool::new(false);
    match crate::generators::follow_ordinary_edit(
        crate::generators::REGISTRY,
        before,
        w,
        !continuous,
        &never,
        crate::generators::Limits::default(),
    ) {
        Ok(r) => (!r.changed.is_empty(), r.note()),
        Err(e) => (false, Some(e.to_string())),
    }
}

/// The reference repairs of an edit that made `w` from `before`: ids, what names something that is gone, and the flips of the flute
/// paths it removed; and what is left keeps its cutting order (`cut_order::keep_rest`). False
/// when that was not possible.
#[must_use]
fn settle(before: &ProjectData, w: &mut ProjectData) -> bool {
    repair(before, w);
    crate::cut_order::keep_rest(before, w)
}

fn repair(before: &ProjectData, w: &mut ProjectData) {
    crate::flute::normalize_ids(w);
    shapes::repair_refs(w);
    crate::flute::forget_removed(before, w);
}

/// `note` with what to say when [`settle`] did not keep the cutting order.
fn with_order(note: Option<String>, kept: bool) -> Option<String> {
    let order = (!kept).then(crate::cut_order::changed);
    match (note, order) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    }
}

/// `changes` with what the generators make of them ([`follow`]), for the commands that build their batch from the project
/// rather than on a working copy. Only a project with a set that reads shapes, groups or operations is staged on a copy.
/// With them comes the sets' note ([`follow`]).
fn followed(
    d: &ProjectData,
    changes: Vec<Change>,
    continuous: bool,
) -> (Vec<Change>, Option<String>) {
    let reads = |d| crate::generators::reads_edits(crate::generators::REGISTRY, d, !continuous);
    if changes.is_empty() || !reads(d) {
        return (changes, None);
    }
    let mut w = d.clone();
    if crate::document::edit::apply(&mut w, changes.clone()).is_err() {
        return (changes, None);
    }
    let (changed, note) = follow(d, &mut w, continuous);
    if !changed {
        return (changes, note);
    }
    let kept = settle(d, &mut w);
    (
        crate::document::derive_changes(d, &w),
        with_order(note, kept),
    )
}

/// What a drag that is over makes of the sets it moved over the sheets (`Document::follow_moves_at_end`): `was` is where every shape lay
/// before it.
fn moved(was: &Boards, d: &ProjectData) -> (Vec<Change>, Option<String>) {
    remade(was, d, vec![])
}

/// `changes` with the sets made again whose shapes they leave elsewhere on the sheets than they `was`, and nothing else followed.
fn remade(was: &Boards, d: &ProjectData, changes: Vec<Change>) -> (Vec<Change>, Option<String>) {
    let mut w = d.clone();
    if crate::document::edit::apply(&mut w, changes.clone()).is_err() {
        return (changes, None);
    }
    match crate::generators::follow_moves(crate::generators::REGISTRY, was, &mut w) {
        Ok(r) if r.changed.is_empty() => (changes, r.note()),
        Ok(r) => {
            let kept = settle(d, &mut w);
            let note = with_order(r.note(), kept);
            (crate::document::derive_changes(d, &w), note)
        }
        Err(e) => (changes, Some(e.to_string())),
    }
}

fn outcome<T>(doc: &Document, value: T, changed: Changed) -> Outcome<T> {
    Outcome {
        value,
        changed,
        revision: doc.edit_ver(),
    }
}

/// The answer of command `label` when `why` (a message key) is in its way: nothing changes, and the document's follow note says what did
/// nothing, why, and what to do instead (G17).
fn did_nothing<R: Default>(doc: &mut Document, label: &str, why: &'static str) -> Outcome<R> {
    use crate::i18n::{tr, tr_f};
    doc.end_continuous();
    doc.add_note(tr_f(
        "{command} did nothing. {why}",
        &[("command", &label), ("why", &tr(why))],
    ));
    outcome(doc, R::default(), Changed::default())
}

/// [`run`] for copies `f` makes of shapes: refused with the reason when the plug of a linked inlay, which follows the copies of its
/// pocket, could not be made for them. The project could not be cut then.
fn run_copies<R: Default>(
    doc: &mut Document,
    label: &str,
    f: impl Fn(&mut ProjectData) -> R,
) -> Result<Outcome<R>, EditError> {
    match plug_lost(doc.data(), &f) {
        Some(why) => Ok(did_nothing(doc, label, why)),
        None => run(doc, Some(label), f),
    }
}

/// Why `f` may not make its copies in `d`: the plug of a linked inlay that is right now would not be afterwards.
fn plug_lost<R>(d: &ProjectData, f: impl Fn(&mut ProjectData) -> R) -> Option<&'static str> {
    use shapes::linked::{self, Feature, Frame};
    let inlays = |d: &ProjectData| -> HashSet<i64> {
        (d.groups.iter())
            .filter(|g| matches!(g.linked, Some(Feature::InlayPlug { .. })))
            .map(|g| g.id)
            .collect()
    };
    let there = inlays(d);
    if there.is_empty() {
        return None;
    }
    let wrong = linked::invalid_in(d, &Frame::Drawing);
    let mut w = d.clone();
    f(&mut w);
    follow(d, &mut w, false);
    repair(d, &mut w);
    linked::refresh(&mut w);
    let now = linked::invalid_in(&w, &Frame::Drawing);
    let lost = |g: &i64| now.contains(g) && !wrong.contains(g);
    (there.iter().any(lost)).then_some(why::groups::PLUG_LOST)
}

/// Replacements for the top-level shapes whose id is in `ids`, each changed by `f`; shapes `f` leaves equal are left out.
pub fn update_shapes(
    d: &ProjectData,
    ids: &Selection,
    mut f: impl FnMut(&mut LoopData),
) -> Vec<Change> {
    if ids.is_empty() {
        return Vec::new();
    }
    d.loops
        .iter()
        .filter(|l| ids.contains(&l.id))
        .filter_map(|l| {
            let mut v = l.clone();
            f(&mut v);
            (v != *l).then_some(Change::Shape(ListEdit::Replace { id: v.id, value: v }))
        })
        .collect()
}

/// Replacements for the operations `f` changes.
pub fn update_operations(d: &ProjectData, mut f: impl FnMut(&mut Operation)) -> Vec<Change> {
    d.ops
        .iter()
        .filter_map(|o| {
            let mut v = o.clone();
            f(&mut v);
            (v != *o).then_some(Change::Operation(Box::new(ListEdit::Replace {
                id: v.id,
                value: v,
            })))
        })
        .collect()
}

/// The typed changes a project helper makes that still changes a whole project (most structural commands: arrays, Parts,
/// generators, imports): `f` runs on a private working copy of `d`, the document's reference repairs follow
/// (`ids::normalize`, `shapes::repair_refs`), and the difference from `d` comes back as typed changes, matched by stable id.
/// The working copy is local to the command and never reaches the journal: history stays typed inverses. Commands on a
/// handful of entities (the hot paths: drags, nudges, property fields) build their changes directly instead.
///
/// Crate-private: application code calls named commands; tests and benchmarks use [`scripted`].
pub(crate) fn derived<R>(
    d: &ProjectData,
    f: impl FnOnce(&mut ProjectData) -> R,
) -> (R, Vec<Change>) {
    let (r, changes, _) = derived_noting(d, false, f);
    (r, changes)
}

/// [`derived`] with the note of the sets that followed ([`follow`]). `lifted`: `f` works through `parts::lift`, which has the cutting
/// order right already.
fn derived_noting<R>(
    d: &ProjectData,
    lifted: bool,
    f: impl FnOnce(&mut ProjectData) -> R,
) -> (R, Vec<Change>, Option<String>) {
    let mut w = d.clone();
    let r = f(&mut w);
    let (_, note) = follow(d, &mut w, false);
    let kept = if lifted {
        repair(d, &mut w);
        crate::cut_order::in_order(d, &w)
    } else {
        settle(d, &mut w)
    };
    let note = with_order(note, kept);
    (r, crate::document::derive_changes(d, &w), note)
}

/// Runs `f` on the document's kept working copy (`Document::take_working_copy`) and applies what it changed, after the
/// reference repairs, as one step or (`continuous`) a frame of the open gesture. A frame that changes nothing costs one
/// comparison with the project: no clone, no repair, no step. The copy is kept for the next call when it still equals the
/// project.
fn on_working_copy<R>(
    doc: &mut Document,
    label: Option<&str>,
    continuous: bool,
    f: impl FnOnce(&mut ProjectData) -> R,
) -> Result<Outcome<R>, EditError> {
    // a step closes the open gesture, which can still change the project (a library sync that waited for it, a gesture
    // taken back): close it before reading what the step is built from
    if !continuous {
        doc.end_continuous();
    }
    let mut w = doc.take_working_copy();
    let r = f(&mut w);
    // `==` is the cheap test; data it calls different still goes through the repairs and the typed diff below
    if continuous && w == *doc.data() {
        doc.keep_equal_working_copy(w);
        return Ok(outcome(doc, r, Changed::default()));
    }
    let (_, note) = follow(doc.data(), &mut w, continuous);
    let kept = settle(doc.data(), &mut w);
    let note = with_order(note, kept);
    let changes = crate::document::derive_changes(doc.data(), &w);
    let changed = if continuous {
        doc.follow_moves_at_end(moved);
        doc.apply_continuous(label, changes)?
    } else {
        doc.apply(label, changes)?
    };
    doc.note_followed(note, continuous);
    doc.keep_working_copy(w);
    Ok(outcome(doc, r, changed))
}

/// One step built by [`derived`]: `label` names it (`None`: named from the change).
pub(crate) fn run<R>(
    doc: &mut Document,
    label: Option<&str>,
    f: impl FnOnce(&mut ProjectData) -> R,
) -> Result<Outcome<R>, EditError> {
    on_working_copy(doc, label, false, f)
}

/// [`run`] for a command whose results become the selection: `pick` reads it from what `f` returned (`None`: the
/// selection stays), and it is part of the step, so undo puts the earlier selection back with the content and redo the
/// new one. A step that changed nothing only sets the selection.
pub(crate) fn run_selecting<R>(
    doc: &mut Document,
    label: Option<&str>,
    f: impl FnOnce(&mut ProjectData) -> R,
    pick: impl FnOnce(&R) -> Option<Selection>,
) -> Result<Outcome<R>, EditError> {
    run_selecting_through(doc, label, false, f, pick)
}

/// [`run_selecting`] for a tool; `lifted` when it works on shapes of groups, through `parts::lift`.
pub(crate) fn run_selecting_through<R>(
    doc: &mut Document,
    label: Option<&str>,
    lifted: bool,
    f: impl FnOnce(&mut ProjectData) -> R,
    pick: impl FnOnce(&R) -> Option<Selection>,
) -> Result<Outcome<R>, EditError> {
    doc.end_continuous();
    let (r, changes, note) = derived_noting(doc.data(), lifted, f);
    let select = pick(&r);
    let changed = if changes.is_empty() {
        if let Some(s) = select {
            doc.set_selection(s);
        }
        Changed::default()
    } else {
        doc.apply_selecting(label, changes, select)?
    };
    doc.note_followed(note, false);
    Ok(outcome(doc, r, changed))
}

/// Positions in a shape list as a removal loop needs them: each once, in rising order, none past the end. The commands
/// that still take positions get them from a plan made a moment earlier; a stale one must not panic or take a neighbour.
pub(crate) fn removable(positions: impl IntoIterator<Item = usize>, len: usize) -> Vec<usize> {
    let mut v: Vec<usize> = positions.into_iter().filter(|&i| i < len).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// One frame of a gesture built by [`derived`]: joins the open gesture, as [`Document::apply_continuous`].
pub(crate) fn run_continuous<R>(
    doc: &mut Document,
    label: Option<&str>,
    f: impl FnOnce(&mut ProjectData) -> R,
) -> Result<Outcome<R>, EditError> {
    on_working_copy(doc, label, true, f)
}

/// Closure edits over a whole project, for tests, benchmarks, fuzz runs and the scripted screenshot scenes only.
/// Application code calls the named commands of this module; the GUI's source lint (`gui/src/lints/writers.rs`) refuses
/// this module anywhere else.
pub mod scripted {
    use super::{EditError, Outcome};
    use crate::document::edit::Change;
    use crate::document::Document;
    use crate::model::ProjectData;

    /// See [`super::derived`]: the typed changes `f` makes on a working copy of `d`, after the reference repairs.
    pub fn derived<R>(d: &ProjectData, f: impl FnOnce(&mut ProjectData) -> R) -> (R, Vec<Change>) {
        super::derived(d, f)
    }

    /// One undo step made by `f` on a working copy (`None` label: named from the change).
    pub fn run<R>(
        doc: &mut Document,
        label: Option<&str>,
        f: impl FnOnce(&mut ProjectData) -> R,
    ) -> Result<Outcome<R>, EditError> {
        super::run(doc, label, f)
    }

    /// One frame of the open gesture made by `f` on a working copy.
    pub fn run_continuous<R>(
        doc: &mut Document,
        label: Option<&str>,
        f: impl FnOnce(&mut ProjectData) -> R,
    ) -> Result<Outcome<R>, EditError> {
        super::run_continuous(doc, label, f)
    }
}

/// Applies `changes` as one step (`continuous` false) or as a frame of the open gesture (`continuous` true).
fn commit(
    doc: &mut Document,
    label: Option<&str>,
    changes: Vec<Change>,
    continuous: bool,
) -> Result<Outcome<()>, EditError> {
    let (changes, note) = followed(doc.data(), changes, continuous);
    let changed = if continuous {
        doc.follow_moves_at_end(moved);
        doc.apply_continuous(label, changes)?
    } else {
        doc.apply(label, changes)?
    };
    doc.note_followed(note, continuous);
    Ok(outcome(doc, (), changed))
}

/// Changes the top-level shapes whose id is in `ids` with `f` (a node edit, a handle drag): one step, or with `continuous` a
/// frame of the open gesture. Only the shapes `f` changes are replaced.
pub fn edit_shapes(
    doc: &mut Document,
    label: Option<&str>,
    ids: &Selection,
    continuous: bool,
    f: impl FnMut(&mut LoopData),
) -> Result<Outcome<()>, EditError> {
    let changes = update_shapes(doc.data(), ids, f);
    commit(doc, label, changes, continuous)
}

/// Changes the operation `id` with `f`; nothing when there is no such operation or `f` leaves it as it was.
pub fn edit_operation(
    doc: &mut Document,
    label: Option<&str>,
    id: OperationId,
    continuous: bool,
    mut f: impl FnMut(&mut Operation),
) -> Result<Outcome<()>, EditError> {
    let changes = update_operations(doc.data(), |o| {
        if o.id == id {
            f(o)
        }
    });
    commit(doc, label, changes, continuous)
}

/// Changes the backdrop picture with `f`; nothing when there is none.
pub fn edit_backdrop(
    doc: &mut Document,
    label: Option<&str>,
    continuous: bool,
    f: impl FnOnce(&mut crate::backdrop::Backdrop),
) -> Result<Outcome<()>, EditError> {
    let mut v = doc.data().backdrop.clone();
    let changes = match v.as_mut() {
        Some(b) => {
            f(b);
            if v != doc.data().backdrop {
                vec![Change::SetBackdrop(v)]
            } else {
                vec![]
            }
        }
        None => vec![],
    };
    commit(doc, label, changes, continuous)
}

/// Sets (or with `None` removes) the backdrop picture.
pub fn set_backdrop(
    doc: &mut Document,
    label: Option<&str>,
    v: Option<crate::backdrop::Backdrop>,
) -> Result<Outcome<()>, EditError> {
    let changes = if v != doc.data().backdrop {
        vec![Change::SetBackdrop(v)]
    } else {
        vec![]
    };
    commit(doc, label, changes, false)
}

/// Changes the relief model with `f`; nothing when there is none.
pub fn edit_relief(
    doc: &mut Document,
    label: Option<&str>,
    continuous: bool,
    f: impl FnOnce(&mut crate::model::Relief),
) -> Result<Outcome<()>, EditError> {
    let mut v = doc.data().relief.clone();
    let changes = match v.as_mut() {
        Some(r) => {
            f(r);
            if v != doc.data().relief {
                vec![Change::SetRelief(v)]
            } else {
                vec![]
            }
        }
        None => vec![],
    };
    commit(doc, label, changes, continuous)
}

/// Sets (or with `None` removes) the relief model.
pub fn set_relief(
    doc: &mut Document,
    label: Option<&str>,
    v: Option<crate::model::Relief>,
) -> Result<Outcome<()>, EditError> {
    if v == doc.data().relief {
        return commit(doc, label, vec![], false);
    }
    // another height map (a model imported, the relief removed): the recipe of a relief built from shapes goes with the old one
    let same_map = |a: &crate::model::Relief, b: &crate::model::Relief| {
        (a.nx, a.ny, a.res.to_bits(), &a.hm) == (b.nx, b.ny, b.res.to_bits(), &b.hm)
    };
    let kept = matches!((&v, &doc.data().relief), (Some(a), Some(b)) if same_map(a, b));
    run(doc, label, move |d| {
        d.relief = v;
        if !kept {
            d.groups
                .retain(|g| !matches!(g.generated, Some(crate::model::Generated::ReliefShapes(_))));
        }
    })
}

/// Changes the clamp list with `f` (move one, add one, remove one).
pub fn edit_clamps(
    doc: &mut Document,
    label: Option<&str>,
    continuous: bool,
    f: impl FnOnce(&mut Vec<crate::model::Clamp>),
) -> Result<Outcome<()>, EditError> {
    let mut v = doc.data().clamps.clone();
    f(&mut v);
    let changes = if v != doc.data().clamps {
        vec![Change::SetClamps(v)]
    } else {
        vec![]
    };
    commit(doc, label, changes, continuous)
}

/// Adds `new` shapes (drawn points, a point grid) with fresh ids; returns the ids, in order.
pub fn add_shapes(
    doc: &mut Document,
    label: Option<&str>,
    new: Vec<LoopData>,
) -> Result<Outcome<Vec<ObjectId>>, EditError> {
    run(doc, label, |d| {
        let start = d.loops.len();
        d.loops.extend(new);
        crate::ids::normalize(d);
        d.loops[start..].iter().map(|l| l.id).collect()
    })
}

// ------------------------------------------------------------------------------------------------------------------- P1

/// The batch that selects work coordinate system `wcs` (G54 = 0) for the job; empty when it is already chosen.
pub fn job_wcs_changes(d: &ProjectData, wcs: u8) -> Vec<Change> {
    if d.job.wcs == wcs {
        return Vec::new();
    }
    let mut job = d.job.clone();
    job.wcs = wcs;
    vec![Change::SetJob(job)]
}

/// P1: chooses the job's work coordinate system. The value is whether it changed.
pub fn set_job_wcs(doc: &mut Document, wcs: u8) -> Result<Outcome<bool>, EditError> {
    doc.end_continuous();
    let changes = job_wcs_changes(doc.data(), wcs);
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, changed.any(), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P2

/// The batch that moves the selection by `(dx, dy)` mm: its shapes and its unlocked Part instances (as
/// `parts::translate_selection`).
pub fn translate_changes(d: &ProjectData, sel: &Selection, dx: f64, dy: f64) -> Vec<Change> {
    let mut out = update_shapes(d, sel, |l| shapes::translate(l, dx, dy));
    let locked = crate::locks::instances(d, sel);
    out.extend(
        d.instances
            .iter()
            .filter(|i| sel.contains(&i.id) && !locked.contains(&i.id))
            .filter_map(|i| {
                let mut v = i.clone();
                v.x += dx;
                v.y += dy;
                (v != *i).then_some(Change::Instance(ListEdit::Replace { id: v.id, value: v }))
            }),
    );
    out
}

/// [`translate_changes`], or nothing when something in the selection stays where it is (`why::stays`): the rest does not move without it.
fn moved_together(d: &ProjectData, sel: &Selection, dx: f64, dy: f64) -> Vec<Change> {
    match crate::why::stays(d, sel) {
        Some(_) => vec![],
        None => translate_changes(d, sel, dx, dy),
    }
}

/// The batch that moves each group of objects by its own offset. An object in several groups moves by the sum of their
/// offsets, as when the moves are made one after another.
pub fn translate_each_changes(d: &ProjectData, moves: &[(Selection, f64, f64)]) -> Vec<Change> {
    let mut seen = HashSet::new();
    let shared = moves
        .iter()
        .flat_map(|(ids, _, _)| ids)
        .any(|id| !seen.insert(*id));
    if !shared {
        return moves
            .iter()
            .flat_map(|(ids, dx, dy)| translate_changes(d, ids, *dx, *dy))
            .collect();
    }
    // the total offset of each object, then one batch per distinct offset, so each object is replaced once
    let mut total: std::collections::BTreeMap<ObjectId, (f64, f64)> =
        std::collections::BTreeMap::new();
    for (ids, dx, dy) in moves {
        for id in ids {
            let t = total.entry(*id).or_insert((0.0, 0.0));
            t.0 += dx;
            t.1 += dy;
        }
    }
    let mut by_offset: std::collections::BTreeMap<(u64, u64), Selection> =
        std::collections::BTreeMap::new();
    for (id, (dx, dy)) in total {
        by_offset
            .entry((dx.to_bits(), dy.to_bits()))
            .or_default()
            .insert(id);
    }
    by_offset
        .into_iter()
        .flat_map(|((dx, dy), ids)| {
            translate_changes(d, &ids, f64::from_bits(dx), f64::from_bits(dy))
        })
        .collect()
}

/// Moves each group of objects by its own offset, as one step (Align, Distribute); see [`translate_each_changes`].
pub fn translate_each(
    doc: &mut Document,
    label: Option<&str>,
    moves: &[(Selection, f64, f64)],
) -> Result<Outcome<()>, EditError> {
    let changes = translate_each_changes(doc.data(), moves);
    commit(doc, label, changes, false)
}

/// P2: moves the selection by `(dx, dy)` mm as one step. The selection is kept.
pub fn translate_selection(
    doc: &mut Document,
    sel: &Selection,
    dx: f64,
    dy: f64,
) -> Result<Outcome<()>, EditError> {
    doc.end_continuous();
    let (changes, note) = followed(doc.data(), moved_together(doc.data(), sel, dx, dy), false);
    let changed = doc.apply(None, changes)?;
    doc.note_followed(note, false);
    Ok(outcome(doc, (), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P3

/// The batch that deletes the selected top-level shapes and Part instances with the repairs the deletion needs: manual tabs on
/// a deleted shape, a Part left without instances, a live array left without its original and a group left without shapes go too (as
/// `shapes::delete_shapes` with the reference repair of an edit). What is left is cut in the order it was ([`settle`]).
pub fn delete_changes(d: &ProjectData, sel: &Selection) -> Vec<Change> {
    let gone: HashSet<ObjectId> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id))
        .map(|l| l.id)
        .collect();
    let gone_inst: HashSet<ObjectId> = d
        .instances
        .iter()
        .filter(|i| sel.contains(&i.id))
        .map(|i| i.id)
        .collect();
    if gone.is_empty() && gone_inst.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Change> = gone
        .iter()
        .map(|&id| Change::Shape(ListEdit::Remove { id }))
        .collect();
    // keep the order of the list, so the batch (and its label) does not depend on hashing
    out.sort_by_key(|c| match c {
        Change::Shape(ListEdit::Remove { id }) => d.loops.iter().position(|l| l.id == *id),
        _ => None,
    });
    let staying = d.instances.iter().filter(|i| !gone_inst.contains(&i.id));
    let staying = staying.map(|i| i.part).chain(crate::nesting::outside(d));
    let used_parts = crate::nesting::reachable_from(d, staying);
    // a Part whose last instance goes takes its shapes along
    let mut with_parts = gone.clone();
    with_parts.extend(
        d.parts
            .iter()
            .filter(|p| !used_parts.contains(&p.id))
            .flat_map(|p| p.loops.iter().map(|l| l.id)),
    );
    out.extend(update_operations(d, |o| {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| !gone.contains(&t.s));
        }
        crate::flute::dropped(std::slice::from_mut(o), &with_parts);
    }));
    out.extend(
        d.instances
            .iter()
            .filter(|i| gone_inst.contains(&i.id))
            .map(|i| Change::Instance(ListEdit::Remove { id: i.id })),
    );
    out.extend(
        d.parts
            .iter()
            .filter(|p| !used_parts.contains(&p.id))
            .map(|p| Change::Part(ListEdit::Remove { id: p.id })),
    );
    let used_arrays: HashSet<i64> = d
        .loops
        .iter()
        .filter(|l| !gone.contains(&l.id))
        .filter_map(|l| l.arr)
        .chain(
            d.instances
                .iter()
                .filter(|i| !gone_inst.contains(&i.id))
                .filter_map(|i| i.arr),
        )
        .collect();
    out.extend(
        d.arrays
            .iter()
            .filter(|a| !used_arrays.contains(&a.id))
            .map(|a| Change::Array(ListEdit::Remove { id: a.id })),
    );
    // an imported drawing or a text whose last shape goes is forgotten in the same step, so undo brings both back together
    let emptied: HashSet<i64> = d
        .loops
        .iter()
        .filter(|l| gone.contains(&l.id))
        .filter_map(|l| l.grp)
        .filter(|g| {
            !d.loops
                .iter()
                .any(|l| l.grp == Some(*g) && !gone.contains(&l.id))
        })
        .collect();
    out.extend(
        d.groups
            .iter()
            .filter(|g| emptied.contains(&g.id))
            .map(|g| Change::Group(ListEdit::Remove { id: g.id })),
    );
    // a generated set that loses a shape is detached, and a text loses the shape it follows (`model::generated::repair`)
    out.extend(
        d.groups
            .iter()
            .filter(|g| !emptied.contains(&g.id))
            .filter_map(|g| {
                let mut v = g.clone();
                if v.generated
                    .as_ref()
                    .is_some_and(|r| r.shapes().iter().any(|id| with_parts.contains(id)))
                {
                    // a relief's recipe is all its group is (it has no shapes): the group goes with it
                    if matches!(v.generated, Some(crate::model::Generated::ReliefShapes(_))) {
                        return Some(Change::Group(ListEdit::Remove { id: v.id }));
                    }
                    v.generated = None;
                }
                if let Some(t) = v.text.as_mut() {
                    if t.path_src.is_some_and(|id| gone.contains(&id)) {
                        t.path_src = None;
                    }
                }
                (v != *g).then_some(Change::Group(ListEdit::Replace { id: v.id, value: v }))
            }),
    );
    if d.cut_order.is_empty() {
        return out;
    }
    // the key may name what goes: the same repair as after every other command
    let mut w = d.clone();
    if crate::document::edit::apply(&mut w, out.clone()).is_err() {
        return out;
    }
    let kept = settle(d, &mut w);
    debug_assert!(kept, "what only goes leaves an order the key can say");
    crate::document::derive_changes(d, &w)
}

/// P3: deletes the selected shapes and instances as one step, with their repairs (see [`delete_changes`]). The deleted
/// objects leave the selection; undo brings them back selected. With several sheets a set that lost its copies on one is made for the
/// sheet the others lie on. Nothing goes when a selected shape belongs to a Part that is not selected (`why::group_shape`): it would
/// stay.
pub fn delete_selection(doc: &mut Document, sel: &Selection) -> Result<Outcome<()>, EditError> {
    doc.end_continuous();
    let d = doc.data();
    let mut changes = match why::group_shape(d, sel) {
        Some(_) => vec![],
        None => delete_changes(d, sel),
    };
    let (mut note, mut label) = (None, None);
    if several(d) && !changes.is_empty() {
        // the step is named after what was deleted, not after the set that followed
        let mut w = d.clone();
        let applied = crate::document::edit::apply(&mut w, changes.clone()).ok();
        label = applied.map(|a| crate::document::label::of(&w, &a.inverse));
        (changes, note) = remade(&Boards::new(d), d, changes);
    }
    let changed = doc.apply(label.as_deref(), changes)?;
    doc.note_followed(note, false);
    Ok(outcome(doc, (), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P4

/// The batch that adds an operation of `kind` (not Inlay, which adds two) for the selection, as `shapes::add_operation`:
/// the new operation, its id counter, the selected shapes and Part features joining it, and the panels showing it. Also
/// the new id and the operations the shapes were already cut by.
pub fn add_operation_changes(
    d: &ProjectData,
    sel: &Selection,
    kind: OpKind,
) -> Option<(Vec<Change>, OperationId, Vec<OperationId>)> {
    if crate::why::drill_selection(d, sel, kind).is_some() {
        return None;
    }
    if kind == OpKind::Inlay {
        return None;
    }
    let mut p = shapes::new_op_params(d, sel, kind);
    let members = kind != OpKind::Relief && kind != OpKind::Photo;
    shapes::keep_new_tabs(d, sel, members, &mut p);
    // nor are the last operation's flipped paths flipped in the new one
    crate::flute::unflipped(&mut p);
    let highest = d.ops.iter().map(|o| o.id.get()).max().unwrap_or(0);
    let counter = d.oid.max(highest).saturating_add(1);
    let id = OperationId::allocated(counter);
    let from = shapes::link_new_operation(d, sel, id, kind);
    let mut out = vec![
        Change::Operation(Box::new(ListEdit::Insert {
            at: d.ops.len(),
            value: Operation {
                name: String::new(),
                id,
                p,
            },
        })),
        Change::SetOpCounter(counter),
    ];
    if members {
        out.extend(update_shapes(d, sel, |l| {
            l.add_operation(id);
        }));
        let features = crate::parts::feature_ids(d, sel);
        let tabs: HashMap<_, _> = (crate::parts::tabs_for_new(d, sel, id).into_iter()).collect();
        out.extend(d.parts.iter().enumerate().filter_map(|(k, p)| {
            let mut v = p.clone();
            v.tabs.extend(tabs.get(&k).into_iter().flatten().copied());
            for l in v.loops.iter_mut().filter(|l| features.contains(&l.id)) {
                l.add_operation(id);
            }
            (v != *p).then_some(Change::Part(ListEdit::Replace { id: v.id, value: v }))
        }));
    }
    out.push(Change::SetActiveOperation(Some(id)));
    Some((out, id, from))
}

/// A new operation's id and the operations the shapes were already cut by.
pub type NewOperation = (OperationId, Vec<OperationId>);

/// P4: adds an operation of `kind` for the selection as one step and shows it. `None` for Inlay, which has its own command.
pub fn add_operation(
    doc: &mut Document,
    sel: &Selection,
    kind: OpKind,
) -> Result<Outcome<Option<NewOperation>>, EditError> {
    doc.end_continuous();
    let Some((changes, id, from)) = add_operation_changes(doc.data(), sel, kind) else {
        return Ok(outcome(doc, None, Changed::default()));
    };
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, Some((id, from)), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P5

/// P5: one frame of a move drag. Joins the open gesture (or opens one); `Document::end_continuous` makes the whole drag one
/// step and `Document::cancel_continuous` puts everything back.
pub fn drag_selection(
    doc: &mut Document,
    sel: &Selection,
    dx: f64,
    dy: f64,
) -> Result<Outcome<()>, EditError> {
    let (changes, note) = followed(doc.data(), moved_together(doc.data(), sel, dx, dy), true);
    doc.follow_moves_at_end(moved);
    let changed = doc.apply_continuous(None, changes)?;
    doc.note_followed(note, true);
    Ok(outcome(doc, (), changed))
}

pub mod arrays;
pub mod curves;
pub mod drawing;
pub mod fit_joints;
pub mod generate;
pub mod groups;
pub mod join;
pub mod linked;
pub mod modify;
pub mod panel;
pub mod parts;
pub mod project;
pub mod regen;
pub mod sheets;
pub mod tabs;
pub mod tools;
pub mod trim;

#[cfg(test)]
mod tests;
