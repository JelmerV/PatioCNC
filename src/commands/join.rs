//! Join paths: the selected open paths whose ends meet become one path, so an operation cuts them in one go. It is Clean up
//! drawing's Join on its own (`tools::clean`, `cleanup::join`): curves joined to curves stay curves, exactly, and
//! duplicates and tiny shapes are left alone. Paths in groups join there, as with Clean up (`parts::lift`). When it can run, and why
//! not, is `why::join_in`.
use super::tools::{commit, CommitError};
use super::Outcome;
use crate::document::Document;
use crate::i18n::n_;
use crate::settings::{FieldContext, FieldValue, Values};
use crate::tools::{clean, PlanEdit, ShapeTool, ToolContext, ToolNote, EMPTY_GROUP, NO_PLACE};
use crate::why;

/// Ends closer than this (mm) are one point: Clean up's default gap tolerance. A larger gap is Clean up's to bridge, where
/// the tolerance is on screen.
pub const TOLERANCE: f64 = 0.05;

/// Why Join paths did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum JoinError {
    /// `why::join_in` gives this reason (a translation key).
    Refused(&'static str),
    Commit(CommitError),
}

/// Joins the selected open paths whose ends meet, as one undo step; the joined path keeps the first one's place and stays
/// selected. The outcome's value is what it did, in words ("Joined 1 piece."), or why the result has no place, when nothing changed.
pub fn join_paths(doc: &mut Document) -> Result<Outcome<Option<String>>, JoinError> {
    if let Some(why) = why::join_in(&ToolContext::of(doc), TOLERANCE) {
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
    let mut said: Vec<String> = vec![];
    if joined + closed > 0 {
        said.push(clean::cleaned_message(joined, closed, 0, 0, 0, 0));
    }
    let of_groups = |n: &&ToolNote| [EMPTY_GROUP, NO_PLACE].contains(&n.id);
    said.extend(plan.notes.iter().filter(of_groups).map(|n| n.text.clone()));
    let o = commit(doc, &plan).map_err(JoinError::Commit)?;
    Ok(Outcome {
        value: (!said.is_empty()).then(|| said.join(" ")),
        changed: o.changed,
        revision: o.revision,
    })
}
