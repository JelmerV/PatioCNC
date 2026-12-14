//! Linked-Part commands (Ext 2b-2): Make Part, Make unique, Break into shapes, Skip cutting and committing a Part editor
//! session. Each makes one step.

use std::collections::BTreeSet;

use super::{run, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;
use crate::parts;

/// Make Part: the selection becomes a Part with one instance in its place, which is returned.
pub fn make_part(
    doc: &mut Document,
    sel: &BTreeSet<u64>,
) -> Result<Outcome<Option<u64>>, EditError> {
    run(doc, Some(tr("Make Part")), |d| parts::make_part(d, sel, ""))
}

/// Make unique: the instances `ids` get a copy of their Part of their own.
pub fn make_unique(
    doc: &mut Document,
    ids: &BTreeSet<u64>,
) -> Result<Outcome<Option<u64>>, EditError> {
    run(doc, Some(tr("Make unique")), |d| parts::make_unique(d, ids))
}

/// Break into shapes: each instance in `ids` becomes shapes of its own, which are returned.
pub fn break_into_shapes(
    doc: &mut Document,
    ids: &BTreeSet<u64>,
) -> Result<Outcome<BTreeSet<u64>>, EditError> {
    run(doc, Some(tr("Break into shapes")), |d| {
        ids.iter()
            .flat_map(|&i| parts::break_into_shapes(d, i))
            .collect()
    })
}

/// Skip cutting: the instances `ids` are drawn but not cut (`skip`), or cut again.
pub fn set_skip(
    doc: &mut Document,
    ids: &BTreeSet<u64>,
    skip: bool,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| parts::set_skip(d, ids, skip))
}

/// Ends a Part editor session: the Part placed as `instance` becomes the session's drawing `sub`, as one step named after
/// the Part.
pub fn commit_session(
    doc: &mut Document,
    instance: u64,
    name: &str,
    sub: &ProjectData,
) -> Result<Outcome<bool>, EditError> {
    let label = tr_f("Edit part {name}", &[("name", &name)]);
    run(doc, Some(&label), |d| {
        parts::commit_session(d, instance, sub)
    })
}
