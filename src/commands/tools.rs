//! Committing a registered shape tool's plan (`crate::tools`): the exact edits the preview showed, as one undo step labelled with
//! the tool's title. A plan made before the document or the selection last changed is refused as stale, never applied.

use super::{run, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::selection::Selection;
use crate::tools::{ToolContext, ToolPlan};

/// Why a plan was not committed.
#[derive(Clone, Debug, PartialEq)]
pub enum CommitError {
    /// The document, its selection or the selected shapes changed since the plan was made: plan again.
    Stale,
    Edit(EditError),
}

impl From<EditError> for CommitError {
    fn from(e: EditError) -> Self {
        CommitError::Edit(e)
    }
}

/// True when `plan` was made from the document's current state.
pub fn is_current(doc: &Document, plan: &ToolPlan) -> bool {
    ToolContext::of(doc).state() == plan.key.doc
}

/// Writes `plan` as one step and selects what it replaced and added. Its notes are the caller's to show.
pub fn commit(doc: &mut Document, plan: &ToolPlan) -> Result<Outcome<Selection>, CommitError> {
    if !is_current(doc, plan) {
        return Err(CommitError::Stale);
    }
    let o = run(doc, Some(tr(plan.label)), |d| plan.apply_to(d))?;
    doc.set_selection(o.value.clone());
    Ok(o)
}
