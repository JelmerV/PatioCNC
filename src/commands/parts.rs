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

/// Make Part: the selection becomes a Part with one instance in its place, which is returned.
pub fn make_part(
    doc: &mut Document,
    sel: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    run(doc, Some(tr("Make Part")), |d| parts::make_part(d, sel, ""))
}

/// Make unique: the instances `ids` get a copy of their Part of their own.
pub fn make_unique(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Option<ObjectId>>, EditError> {
    run(doc, Some(tr("Make unique")), |d| parts::make_unique(d, ids))
}

/// Break into shapes: each instance in `ids` becomes shapes of its own, which are returned. The linked features that could not stay
/// linked are named in the document's follow note.
pub fn break_into_shapes(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Selection>, EditError> {
    let mut lost = Vec::new();
    let out = run(doc, Some(tr("Break into shapes")), |d| {
        let mut made = Selection::new();
        for &i in ids {
            let (shapes, names) = parts::break_apart(d, i);
            made.extend(shapes);
            lost.extend(names);
        }
        made
    })?;
    if !lost.is_empty() {
        let note = tr_nf(
            lost.len() as u64,
            "{names} no longer follows its source: a turned or mirrored group was broken into shapes. Undo links it again.",
            "{names} no longer follow their sources: a turned or mirrored group was broken into shapes. Undo links them again.",
            &[("names", &lost.join(", "))],
        );
        doc.add_note(note);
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
/// the Part.
pub fn commit_session(
    doc: &mut Document,
    instance: ObjectId,
    name: &str,
    sub: &ProjectData,
) -> Result<Outcome<bool>, EditError> {
    let label = tr_f("Edit part {name}", &[("name", &name)]);
    run(doc, Some(&label), |d| {
        parts::commit_session(d, instance, sub)
    })
}
