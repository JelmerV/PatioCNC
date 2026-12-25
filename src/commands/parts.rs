//! Linked-Part commands (Ext 2b-2): `make_part`, `make_unique`, `break_into_shapes`, Skip cutting and committing a group editor
//! session. Each makes one step.

use crate::ids::{ObjectId, OperationId};
use crate::selection::Selection;
use std::collections::HashSet;

use super::{did_nothing, run, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::ProjectData;
use crate::parts;
use crate::parts::even_tabs::Tabs;
use crate::parts::same::{same_cut, Differs};
use crate::shapes::linked;
use crate::toolpath::Cancel;

/// The selection becomes a Part with one instance in its place, which is returned. Nothing happens, and the follow note
/// says why, when `why::make_part` has a reason. When a live array ended for it, the follow note says so.
pub fn make_part(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    let label = tr("Make Part");
    if let Some(why) = crate::why::make_part(doc.data(), sel) {
        return Ok(did_nothing(doc, label, why));
    }
    let mut ended = false;
    let out = run(doc, Some(label), |d| {
        let (made, flat) = parts::make_part_noting(d, sel, "")?;
        ended = flat;
        Some(made)
    })?;
    if ended {
        doc.add_note(tr("The live array is flattened: its copies are shapes of their own now and do not follow the part.").into());
    }
    Ok(out)
}

/// The instances `ids` get a copy of their Part of their own. No outline changes ([`kept`]), and a note says so when the
/// cutting order could not stay (`cut_order`, a linked group inside).
pub fn make_unique(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    let label = tr("Make unique");
    if let Some(why) = crate::why::instances(doc.data(), ids) {
        return Ok(did_nothing(doc, label, why));
    }
    let before = doc.data().clone();
    let out = kept(doc, label, |_| {}, |d| (parts::make_unique(d, ids), vec![]))?;
    if out.value.is_some()
        && !before.cut_order.is_empty()
        && matches!(same_cut(&before, doc.data()), Err(Differs::Order))
    {
        doc.add_note(tr("The shapes are cut in another order now: a group inside this one is still linked to the other copies.").into());
    }
    Ok(out)
}

/// Each instance in `ids` becomes shapes of its own, which are returned. All of them, or none when
/// `why::break_shapes` has a reason. No outline changes ([`kept`]).
pub fn break_into_shapes(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Selection>, EditError> {
    let label = tr("Break into shapes");
    if let Some(why) = crate::why::break_shapes(doc.data(), ids) {
        return Ok(did_nothing(doc, label, why));
    }
    // the shapes are cut, also those of an instance that was not
    let cut = |d: &mut ProjectData| {
        for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.skip = false;
        }
    };
    let mut ended = false;
    let mut before = doc.data().clone();
    cut(&mut before);
    let out: Outcome<Selection> = kept(doc, label, cut, |d| {
        let ids: Vec<ObjectId> = ids.iter().copied().collect();
        let broken = parts::break_all(d, &ids);
        ended = broken.ended;
        (broken.shapes.into_iter().collect(), broken.lost)
    })?;
    if ended && !out.value.is_empty() {
        doc.add_note(tr("The live array is flattened: as copies of the loose shapes, its copies would be cut a little differently. They are shapes of their own now.").into());
    }
    if !out.value.is_empty() && matches!(same_cut(&before, doc.data()), Err(Differs::Order)) {
        doc.add_note(tr("The shapes are cut in another order now: those of a broken up group are ordinary shapes, which are cut before groups and live-array copies. Undo takes the step back.").into());
    }
    Ok(out)
}

/// One step by `f`, which also returns the names of the linked features it unlinked, that changes no outline: neither itself nor
/// through the refresh after it ([`linked::keep_outlines`]). `asked` does to a copy of the project what the command says it changes.
/// The features that lost their link for it are named in the document's follow note. When that is not enough nothing happens, and
/// the note gives the reason.
fn kept<R: Default>(
    doc: &mut Document,
    label: &str,
    asked: impl FnOnce(&mut ProjectData),
    f: impl FnOnce(&mut ProjectData) -> (R, Vec<String>),
) -> Result<Outcome<R>, EditError> {
    doc.end_continuous();
    let memo = doc.linked_memo().clone();
    let mut said = Ok(vec![]);
    let out = run(doc, Some(label), |d| {
        let before = d.clone();
        let (made, mut lost) = f(d);
        // without linked features the refresh draws nothing again
        if *d == before || !linked::any(&before) {
            said = Ok(lost);
            return made;
        }
        let mut wanted = before.clone();
        asked(&mut wanted);
        let kept = linked::keep_outlines(&wanted, d, &memo, |w| {
            super::follow(&before, w, false);
            crate::ids::normalize(w);
            crate::shapes::repair_refs(w);
        });
        match kept {
            Ok(more) => {
                lost.extend(more);
                said = Ok(lost);
                made
            }
            Err(why) => {
                *d = before;
                said = Err(why);
                R::default()
            }
        }
    })?;
    match said {
        Ok(lost) if lost.is_empty() => {}
        Ok(lost) => {
            let names: Vec<&str> = lost.iter().map(String::as_str).collect();
            doc.add_note(linked::unlinked_text(&names));
        }
        Err(why) => return Ok(did_nothing(doc, label, why)),
    }
    Ok(out)
}

/// Skip cutting: the instances `ids` are drawn but not cut (`skip`), or cut again.
pub fn set_skip(
    doc: &mut Document,
    ids: &Selection,
    skip: bool,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| parts::set_skip(d, ids, skip))
}

/// Ends a group editor session: the Part placed as `instance` becomes the session's drawing `sub`, as one step named after
/// the Part. The linked features made or changed there that come out otherwise in the Part, as a pattern in a turned one can, are
/// named in the document's follow note. So is a live array, which a Part cannot hold: its copies become shapes and groups in the Part.
pub fn commit_session(
    doc: &mut Document,
    instance: ObjectId,
    name: &str,
    sub: &ProjectData,
) -> Result<Outcome<bool>, EditError> {
    commit_session_with(doc, instance, name, sub, Tabs::Find(&Cancel::never()))
}

/// [`commit_session`] with a choice about the tabs outside the group; [`parts::even_tabs::asks`] says when it makes a difference.
pub fn commit_session_with(
    doc: &mut Document,
    instance: ObjectId,
    name: &str,
    sub: &ProjectData,
    tabs: Tabs,
) -> Result<Outcome<bool>, EditError> {
    let label = tr_f("Edit group {name}", &[("name", &name)]);
    let opened = parts::edit_session(doc.data(), instance);
    let before: Vec<ObjectId> = doc.data().parts.iter().map(|p| p.id).collect();
    let outside = TabsOutside::of(doc.data(), instance, sub, tabs);
    let (mut boards, mut kept) = (vec![], true);
    let out = run(doc, Some(&label), |d| {
        if parts::instance(d, instance).is_none() {
            return false;
        }
        // before the shapes: what lies on or beyond a sheet that grew moves here as it did there
        boards = crate::sheets::plugs::boards_from_session(d, sub);
        let written = parts::write_back(d, instance, sub, tabs);
        kept = written.unwrap_or(true);
        written.is_some()
    })?;
    for note in boards {
        doc.add_note(note);
    }
    if !kept {
        doc.add_note(crate::cut_order::changed());
    }
    if out.value && !sub.arrays.is_empty() {
        doc.add_note(tr("A group cannot hold a live array: its copies are shapes and groups of their own now.").into());
    }
    if out.value {
        for note in outside.notes(doc.data()) {
            doc.add_note(note);
        }
    }
    let known = |id| (opened.iter().chain([sub])).any(|d| d.parts.iter().any(|p| p.id == id));
    let was: HashSet<ObjectId> = before.into_iter().collect();
    let own: Vec<&str> = (doc.data().parts.iter())
        .filter(|p| !was.contains(&p.id) && !known(p.id))
        .map(|p| p.name.as_str())
        .collect();
    if !own.is_empty() {
        let note = tr_f("{names}: this copy is a group of its own now, no longer linked to the other copies. As a linked copy its shapes would be cut in another order.", &[("names", &own.join(", "))]);
        doc.add_note(note);
    }
    let now = parts::edit_session(doc.data(), instance);
    let other = match (&opened, &now) {
        (Some(opened), Some(now)) => linked::drawn_otherwise(opened, sub, now),
        _ => vec![],
    };
    if !other.is_empty() {
        let note = tr_nf(
            other.len() as u64,
            "{names} is not drawn in this group as it was while the group was open: that can happen in a group that is turned, mirrored or placed more than once. Check it before cutting; Undo takes the edit back.",
            "{names} are not drawn in this group as they were while the group was open: that can happen in a group that is turned, mirrored or placed more than once. Check them before cutting; Undo takes the edit back.",
            &[("names", &other.join(", "))],
        );
        doc.add_note(note);
    }
    Ok(out)
}

/// The even tabs outside an opened group that are not where they were, once `sub` is written back.
pub struct TabsOutside {
    moved: HashSet<ObjectId>,
    spread: Vec<OperationId>,
}

impl TabsOutside {
    /// Of writing `sub` back to `instance` of `d` with `tabs`.
    pub fn of(d: &ProjectData, instance: ObjectId, sub: &ProjectData, tabs: Tabs) -> Self {
        let at = parts::instance(d, instance);
        let switched: Vec<_> = (at.into_iter())
            .flat_map(|i| parts::even_tabs::switched(d, i, sub, tabs))
            .collect();
        TabsOutside {
            moved: (switched.iter())
                .flat_map(|(_, tabs)| tabs.moved.clone())
                .collect(),
            spread: (switched.iter())
                .filter(|(_, tabs)| tabs.spread)
                .map(|(op, _)| *op)
                .collect(),
        }
    }

    /// What to say about them, with the names in `done`, the project it was written back to.
    pub fn notes(&self, done: &ProjectData) -> Vec<String> {
        let mut out = vec![];
        let moved: Vec<&str> = (done.parts.iter())
            .filter(|p| self.moved.contains(&p.id))
            .map(|p| p.name.as_str())
            .collect();
        if !moved.is_empty() {
            out.push(tr_f("{names}: the tabs are placed by hand now and are the same on every linked copy, so on a copy that is turned or mirrored they can be in other places than before.", &[("names", &moved.join(", "))]));
        }
        let ops: Vec<String> = (done.ops.iter().enumerate())
            .filter(|(_, o)| self.spread.contains(&o.id))
            .map(|(k, _)| crate::checks::op_name(done, k))
            .collect();
        if !ops.is_empty() {
            out.push(tr_f("{names}: where the even tabs outside the group were cut could not be worked out, so they are spread along the outlines now and can be in other places than before. Check them before cutting; Undo takes the edit back.", &[("names", &ops.join(", "))]));
        }
        out
    }
}
