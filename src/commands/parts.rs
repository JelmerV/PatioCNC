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
use crate::shapes::linked;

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

/// Break into shapes: each instance in `ids` becomes shapes of its own, which are returned. All of them, or none when
/// `why::break_shapes` has a reason. The linked features that could not stay
/// linked are named in the document's follow note.
pub fn break_into_shapes(
    doc: &mut Document,
    ids: &Selection,
) -> Result<Outcome<Selection>, EditError> {
    let mut lost = Vec::new();
    let out = run(doc, Some(tr("Break into shapes")), |d| {
        let mut made = Selection::new();
        if crate::why::break_shapes(d, ids).is_some() {
            return made;
        }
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
            "{names} no longer follows its source: drawn again outside its group, it would not come out exactly as it was. Undo links it again.",
            "{names} no longer follow their sources: drawn again outside their group, they would not come out exactly as they were. Undo links them again.",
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
/// the Part. The linked features made or changed there that come out otherwise in the Part, as a pattern in a turned one can, are
/// named in the document's follow note.
pub fn commit_session(
    doc: &mut Document,
    instance: ObjectId,
    name: &str,
    sub: &ProjectData,
) -> Result<Outcome<bool>, EditError> {
    let label = tr_f("Edit part {name}", &[("name", &name)]);
    let opened = parts::edit_session(doc.data(), instance);
    let out = run(doc, Some(&label), |d| {
        parts::commit_session(d, instance, sub)
    })?;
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
