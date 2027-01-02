//! Committing a registered shape tool's plan (`crate::tools`): the exact edits the preview showed, as one undo step labelled with
//! the tool's title. A plan made before the document or the selection last changed is refused as stale, never applied.

use super::{run_selecting, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::selection::Selection;
use crate::tools::{Points, ToolContext, ToolPlan};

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

/// True when `plan` was made from the document's current state, with the points `points` picked.
pub fn is_current(doc: &Document, plan: &ToolPlan, points: Option<Points>) -> bool {
    ToolContext::of(doc).with_points(points).state() == plan.key.doc
}

/// The curved shapes `plan` makes polylines of, to name them after its step. The document finds those it replaces on the drawing
/// itself, but not those in groups.
pub(crate) fn consumed(doc: &Document, plan: &ToolPlan) -> Vec<crate::document::curves::Lost> {
    let mut out = doc.consumed_curves(&plan.consumed());
    if plan.lifted.is_some() {
        let straight: Vec<_> = plan.straightened().collect();
        let of = doc.consumed_curves(&straight).into_iter();
        out.extend(of.map(crate::document::curves::Lost::replaced));
    }
    out
}

/// Writes `plan` as one step and selects what its [`crate::tools::AfterSelect`] says. Its notes are the caller's to show.
pub fn commit(doc: &mut Document, plan: &ToolPlan) -> Result<Outcome<Selection>, CommitError> {
    commit_at(doc, plan, None)
}

/// [`commit`] for a plan made while the points `points` of a shape were picked ([`ToolContext::points`]).
pub fn commit_at(
    doc: &mut Document,
    plan: &ToolPlan,
    points: Option<Points>,
) -> Result<Outcome<Selection>, CommitError> {
    if !is_current(doc, plan, points) {
        return Err(CommitError::Stale);
    }
    Ok(write(doc, plan)?)
}

/// Writes `plan`, which was made from the document as it is.
pub(crate) fn write(doc: &mut Document, plan: &ToolPlan) -> Result<Outcome<Selection>, EditError> {
    let consumed = consumed(doc, plan);
    let label = Some(tr(plan.label));
    // an offset in the place of a drawn rectangle is a path, as was asked
    let beside: Vec<_> = plan.beside().collect();
    let o = doc.on_purpose_for(
        |id| beside.contains(&id),
        |doc| {
            doc.taking_copies(plan.copies(), |doc| {
                run_selecting(doc, label, |d| plan.apply_to(d), |sel| Some(sel.clone()))
            })
        },
    )?;
    // the curved shapes the plan removed to make polyline results from are named, as a shape replaced by one is
    doc.note_consumed_curves(consumed);
    Ok(o)
}
