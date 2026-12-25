//! Committing a registered shape tool's plan (`crate::tools`): the exact edits the preview showed, as one undo step labelled with
//! the tool's title. A plan made before the document or the selection last changed is refused as stale, never applied.

use super::{run_selecting_through, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::selection::Selection;
use crate::sheets::Effects;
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
        out.extend(of.map(|(id, name, _)| (id, name, false)));
    }
    out
}

/// Nests over sheets as one step, as `plan` says (`crate::tools::nest::over::plan`). `made_for`: the edit the plan was made at
/// ([`Document::edit_ver`]). Its notes are the caller's to show.
pub fn nest_over(
    doc: &mut Document,
    plan: &crate::tools::nest::over::Nested,
    made_for: u64,
) -> Result<Outcome<Effects>, CommitError> {
    if doc.edit_ver() != made_for {
        return Err(CommitError::Stale);
    }
    let write = |d: &mut crate::model::ProjectData| {
        let mut after = d.clone();
        // that it works was seen when the plan was made
        if plan.apply(&mut after).is_ok() {
            *d = after;
        }
        plan.effects.clone()
    };
    let label = Some(tr("Nest shapes"));
    Ok(run_selecting_through(
        doc,
        label,
        plan.takes_apart(),
        write,
        |_| None,
    )?)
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
    let consumed = consumed(doc, plan);
    let o = run_selecting_through(
        doc,
        Some(tr(plan.label)),
        plan.lifted.is_some(),
        |d| plan.apply_to(d),
        |sel| Some(sel.clone()),
    )?;
    // the curved shapes the plan removed to make polyline results from are named, as a shape replaced by one is
    doc.note_consumed_curves(consumed);
    Ok(o)
}
