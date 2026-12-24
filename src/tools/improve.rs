//! Plans that get better the longer a tool looks for them (Nest: which layout uses the least of the stock). A window that draws
//! such a tool runs its [`PlanSearch`] on a worker thread round by round, shows each better plan as it comes and can stop between
//! two rounds. [`super::ShapeTool::plan`] gives what the first round finds.
use super::{Planned, ToolDescriptor, ToolPlan};
use crate::tools::PlanKey;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Set to end a round early: the search is of no more use then.
pub type StopFlag = Arc<AtomicBool>;

/// What a tool does to look for a better plan ([`super::TypedTool::search`]). The same number of rounds gives the same plan.
pub trait Improve: Send {
    /// Looks for a moment (about half a second at most); true when [`Improve::planned`] changed. The first round gives a plan.
    fn round(&mut self) -> bool;
    /// The best plan so far.
    fn planned(&self) -> Planned;
    /// Whether looking on has little point any more.
    fn done(&self) -> bool;
    /// Whether there is no other plan to look for.
    fn only_one(&self) -> bool;
    /// How good the plan is, as a sentence.
    fn status(&self) -> Option<String>;
}

/// The search for a tool's plan, from fixed inputs.
pub struct PlanSearch {
    key: PlanKey,
    tool: &'static ToolDescriptor,
    inner: Box<dyn Improve>,
}

impl PlanSearch {
    pub(super) fn new(
        key: PlanKey,
        tool: &'static ToolDescriptor,
        inner: Box<dyn Improve>,
    ) -> Self {
        PlanSearch { key, tool, inner }
    }

    /// The inputs its plans are made from.
    pub fn key(&self) -> &PlanKey {
        &self.key
    }

    /// Looks for a moment: the better plan, when it found one. The first round always gives a plan.
    pub fn round(&mut self) -> Option<ToolPlan> {
        self.inner.round().then(|| self.plan())
    }

    /// The best plan so far.
    pub fn plan(&self) -> ToolPlan {
        ToolPlan::of(self.key.clone(), self.tool, self.inner.planned())
    }

    pub fn done(&self) -> bool {
        self.inner.done()
    }

    /// Whether there is no other plan to look for: a search that is done and not this may still go on when asked to.
    pub fn only_one(&self) -> bool {
        self.inner.only_one()
    }

    pub fn status(&self) -> Option<String> {
        self.inner.status()
    }
}
