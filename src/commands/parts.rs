//! Linked-Part commands (Ext 2b-2): Make Part, Make unique, Break into shapes, Skip cutting and committing a Part editor
//! session. Each makes one step.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::{run, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::ProjectData;
use crate::parts;
use crate::parts::same::{same_cut, Differs};
use crate::shapes::linked;

/// Make Part: the selection becomes a Part with one instance in its place, which is returned. Nothing happens when a selected shape
/// belongs to a Part already. When a live array ended for it, the document's follow note says so.
pub fn make_part(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    let mut ended = false;
    let out = run(doc, Some(tr("Make Part")), |d| {
        if crate::why::in_part(d, sel).is_some() {
            return None;
        }
        let (made, flat) = parts::make_part_noting(d, sel, "")?;
        ended = flat;
        Some(made)
    })?;
    if ended {
        doc.add_note(tr("The live array is flattened: its copies are shapes of their own now and do not follow the part.").into());
    }
    Ok(out)
}

/// Make unique: the instances `ids` get a copy of their Part of their own. No outline changes ([`kept`]), and a note says so when the
/// cutting order could not stay (`cut_order`, a linked group inside).
pub fn make_unique(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    let before = doc.data().clone();
    let out = kept(
        doc,
        tr("Make unique"),
        |_| {},
        |d| (parts::make_unique(d, ids), vec![]),
    )?;
    if out.value.is_some()
        && !before.cut_order.is_empty()
        && matches!(same_cut(&before, doc.data()), Err(Differs::Order))
    {
        doc.add_note(tr("The shapes are cut in another order now: a group inside this one is still linked to the other copies.").into());
    }
    Ok(out)
}

/// Break into shapes: each instance in `ids` becomes shapes of its own, which are returned. All of them, or none when
/// `why::break_shapes` has a reason. No outline changes ([`kept`]).
pub fn break_into_shapes(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Selection>, EditError> {
    // the shapes are cut, also those of an instance that was not
    let cut = |d: &mut ProjectData| {
        for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.skip = false;
        }
    };
    let mut ended = false;
    let mut before = doc.data().clone();
    cut(&mut before);
    let out: Outcome<Selection> = kept(doc, tr("Break into shapes"), cut, |d| {
        if crate::why::break_shapes(d, ids).is_some() {
            return Default::default();
        }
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
        if *d == before {
            return made;
        }
        let mut wanted = before.clone();
        asked(&mut wanted);
        let kept = linked::keep_outlines(&wanted, d, &memo, |w| {
            super::follow(&before, w);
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
        Err(why) => doc.add_note(tr_f(
            "{command} did nothing. {why}",
            &[("command", &label), ("why", &tr(why))],
        )),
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

/// Ends a Part editor session: the Part placed as `instance` becomes the session's drawing `sub`, as one step named after
/// the Part. The linked features made or changed there that come out otherwise in the Part, as a pattern in a turned one can, are
/// named in the document's follow note. So is a live array, which a Part cannot hold: its copies become shapes and groups in the Part.
pub fn commit_session(
    doc: &mut Document,
    instance: ObjectId,
    name: &str,
    sub: &ProjectData,
) -> Result<Outcome<bool>, EditError> {
    let label = tr_f("Edit part {name}", &[("name", &name)]);
    let opened = parts::edit_session(doc.data(), instance);
    let mut stock = None;
    let out = run(doc, Some(&label), |d| {
        let done = parts::commit_session(d, instance, sub);
        if done && opened.as_ref().is_some_and(|o| o.stock != sub.stock) {
            stock = super::project::stock_following(d, sub.stock.clone());
        }
        done
    })?;
    if let Some(note) = stock {
        doc.add_note(note);
    }
    if out.value && !sub.arrays.is_empty() {
        doc.add_note(tr("A group cannot hold a live array: its copies are shapes and groups of their own now.").into());
    }
    let now = parts::edit_session(doc.data(), instance);
    let other = match (&opened, &now) {
        (Some(opened), Some(now)) => linked::drawn_otherwise(opened, sub, now),
        _ => vec![],
    };
    if !other.is_empty() {
        let note = tr_nf(
            other.len() as u64,
            "{names} is not drawn in this part as it was in the part editor: that can happen in a part that is turned, mirrored or placed more than once. Check it before cutting; Undo takes the edit back.",
            "{names} are not drawn in this part as they were in the part editor: that can happen in a part that is turned, mirrored or placed more than once. Check them before cutting; Undo takes the edit back.",
            &[("names", &other.join(", "))],
        );
        doc.add_note(note);
    }
    Ok(out)
}
