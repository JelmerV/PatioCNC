//! Join paths: the selected open paths whose ends meet become one path, so an operation cuts them in one go. It is Clean up
//! drawing's Join on its own (`tools::clean`, `cleanup::join`): curves joined to curves stay curves, exactly, and
//! duplicates and tiny shapes are left alone. When it can run, and why not, is `why::join`.
use super::tools::{commit, CommitError};
use super::Outcome;
use crate::document::Document;
use crate::i18n::n_;
use crate::settings::{FieldContext, FieldValue, Values};
use crate::tools::{clean, PlanEdit, ShapeTool, ToolContext};
use crate::why;

/// Ends closer than this (mm) are one point: Clean up's default gap tolerance. A larger gap is Clean up's to bridge, where
/// the tolerance is on screen.
pub const TOLERANCE: f64 = 0.05;

/// Why Join paths did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum JoinError {
    /// `why::join` gives this reason (a translation key).
    Refused(&'static str),
    Commit(CommitError),
}

/// Joins the selected open paths whose ends meet, as one undo step; the joined path keeps the first one's place and stays
/// selected. The outcome's value is what it did, in words ("Joined 1 piece.").
pub fn join_paths(doc: &mut Document) -> Result<Outcome<Option<String>>, JoinError> {
    if let Some(why) = why::join(doc.data(), doc.selection(), TOLERANCE) {
        return Err(JoinError::Refused(why));
    }
    let mut v = Values::defaults(clean::DESCRIPTOR.fields);
    let fields = FieldContext::default();
    for (key, value) in [
        (clean::TOLERANCE, FieldValue::Length(TOLERANCE)),
        (clean::JOIN, FieldValue::Bool(true)),
        (clean::DUPLICATES, FieldValue::Bool(false)),
        (clean::TINY, FieldValue::Bool(false)),
        (clean::SIMPLIFY, FieldValue::Bool(false)),
    ] {
        let set = v.set(key, value, &fields);
        debug_assert!(set.is_ok(), "{key}");
    }
    let mut plan = clean::CLEAN
        .plan(&ToolContext::of(doc), &v)
        .map_err(|_| JoinError::Refused(n_("Select open paths whose ends meet")))?;
    plan.label = n_("Join paths");
    // only what was joined: the open contours left in the whole drawing are Clean up's to count
    let joined = (plan.edits.iter())
        .filter(|e| matches!(e, PlanEdit::Remove { .. }))
        .count();
    let closed = (plan.edits.iter())
        .filter(|e| matches!(e, PlanEdit::Replace { shape, .. } if shape.closed()))
        .count();
    let said = (joined + closed > 0).then(|| clean::cleaned_message(joined, closed, 0, 0, 0, 0));
    let o = commit(doc, &plan).map_err(JoinError::Commit)?;
    Ok(Outcome {
        value: said,
        changed: o.changed,
        revision: o.revision,
    })
}
