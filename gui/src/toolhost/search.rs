//! The search of a tool that finds a better plan the longer it looks (`patiocnc_core::tools::PlanSearch`; Nest). It runs round by
//! round on a worker thread while the tool's window is open: each better plan becomes the plan the window shows and Apply
//! commits. Another value or another selection starts it again; Stop holds it between two rounds and Continue goes on. It ends by
//! itself when it finds little more; Continue then goes on until Stop. After Apply it rests until something changes, as the parts
//! lie where it put them.
use super::ToolHost;
use crate::app::App;
use crate::jobs::{Job, Poll};
use eframe::egui;
use patiocnc_core::i18n::tr;
use patiocnc_core::tools::{PlanKey, PlanSearch, ShapeTool, StopFlag, ToolPlan};
use std::sync::atomic::Ordering;

/// What one round gives back.
pub(super) type Round = (PlanSearch, Option<ToolPlan>);

/// The search for the inputs in the window.
pub(super) struct Running {
    key: PlanKey,
    step: Step,
    /// Stop was pressed: the running round still ends, and what it finds waits for Continue.
    held: bool,
    /// It was done and told to go on: until Stop.
    endless: bool,
    /// How good the shown plan is.
    status: Option<String>,
    /// Ends the running round soon once this is dropped.
    _stop: StopOnDrop,
}

enum Step {
    /// Waits for the round of an earlier search to end: one works at a time.
    Next(PlanSearch),
    Round(Job<Round>),
    /// Between two rounds, while it is held.
    Rest(PlanSearch),
    /// Little more is to be found.
    Done(PlanSearch),
    /// The plan was applied.
    Applied,
    /// The worker was lost.
    Failed,
}

struct StopOnDrop(StopFlag);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn round(ctx: &egui::Context, mut search: PlanSearch) -> Step {
    let job = Job::spawn(ctx, "tool-search", move || {
        let better = search.round();
        (search, better)
    });
    // a round is half a second: only a lost one is worth a line in the usage journal
    Step::Round(job.routine())
}

impl Running {
    fn new(key: PlanKey, step: Step, stop: StopFlag) -> Running {
        Running {
            key,
            step,
            held: false,
            endless: false,
            status: None,
            _stop: StopOnDrop(stop),
        }
    }

    pub(super) fn applied(key: PlanKey) -> Running {
        Running::new(key, Step::Applied, StopFlag::default())
    }

    pub(super) fn is_applied(&self) -> bool {
        matches!(self.step, Step::Applied)
    }

    /// It is held, and the round that was on has ended.
    #[cfg(test)]
    pub(super) fn rests(&self) -> bool {
        matches!(self.step, Step::Rest(_))
    }

    #[cfg(test)]
    pub(super) fn is_done(&self) -> bool {
        matches!(self.step, Step::Done(_))
    }

    /// What the window says about it.
    fn line(&self, found: bool) -> String {
        let state = match &self.step {
            Step::Applied => tr("Applied. Change a value or the selection to go again."),
            Step::Failed => tr("The search stopped unexpectedly."),
            Step::Done(_) => tr("The search is done."),
            _ if self.held => tr("The search is stopped."),
            _ if found => tr("Looking for a better result…"),
            _ => tr("Looking for a first result…"),
        };
        match &self.status {
            Some(s) => format!("{s} {state}"),
            None => state.to_string(),
        }
    }
}

impl ToolHost {
    /// The plan is one for the document as it is now, whatever the values were.
    fn plan_is_for(&self, key: &PlanKey) -> bool {
        self.plan.as_ref().is_some_and(|p| p.key.doc == key.doc)
    }

    /// Ends the search; the round that still runs is waited for before another one starts.
    pub(super) fn end_search(&mut self) {
        if let Some(mut run) = self.search.take() {
            if let Step::Round(job) = std::mem::replace(&mut run.step, Step::Applied) {
                self.leaving = Some(job);
            }
        }
    }

    /// Stop (or Continue): no other round starts until it is let go on.
    pub(super) fn hold_search(&mut self, hold: bool) {
        if let Some(run) = &mut self.search {
            run.held = hold;
            run.endless |= !hold && matches!(run.step, Step::Done(_));
        }
    }

    /// Why Apply has nothing to write now, while a search is on.
    pub(super) fn search_why(&self) -> Option<&'static str> {
        match &self.search {
            Some(s) if s.is_applied() => {
                Some(tr("It was applied: change a value or the selection first"))
            }
            Some(s) if self.found(s).is_none() => Some(tr("The first result is not there yet")),
            _ => None,
        }
    }

    /// The plan search `s` found, if it has one.
    fn found(&self, s: &Running) -> Option<&ToolPlan> {
        self.plan.as_ref().filter(|p| p.key == s.key)
    }

    /// The search of the open tool, if it has one.
    pub(super) fn searching(&self) -> Option<&Running> {
        self.search.as_ref()
    }
}

impl App {
    /// Keeps the search of tool `t` going for the values and the selection in the window: starts it, takes what a round found
    /// and starts the next one. Never waits. Without a search (a tool with one answer) it does nothing.
    pub(super) fn follow_search(&mut self, t: &'static dyn ShapeTool, ready: bool) {
        if !ready {
            self.tools.host.end_search();
            return;
        }
        let values = self.tool_values(t);
        let ctx = self.tool_ctx(t.descriptor());
        let key = ctx.key(t.descriptor().id, &values);
        if self.tools.host.search.as_ref().is_none_or(|s| s.key != key) {
            let stop = StopFlag::default();
            let next = t.search(&ctx, &values, &stop);
            self.tools.host.end_search();
            self.tools.host.search = next.map(|search| Running::new(key, Step::Next(search), stop));
        }
        let host = &mut self.tools.host;
        if let Some(job) = &host.leaving {
            if !matches!(job.poll(), Poll::Running) {
                host.leaving = None;
            }
        }
        let waits = host.leaving.is_some();
        let Some(run) = &mut host.search else {
            return;
        };
        let mut found = None;
        run.step = match std::mem::replace(&mut run.step, Step::Failed) {
            Step::Next(search) if !waits => round(&self.ctx, search),
            Step::Round(job) => match job.poll() {
                Poll::Running => Step::Round(job),
                Poll::Lost => Step::Failed,
                Poll::Ready((search, _)) if run.held => Step::Rest(search),
                Poll::Ready((search, better)) => {
                    found = better;
                    run.status = search.status();
                    if search.only_one() || (search.done() && !run.endless) {
                        Step::Done(search)
                    } else {
                        round(&self.ctx, search)
                    }
                }
            },
            Step::Done(search) if run.endless => round(&self.ctx, search),
            Step::Rest(search) if !run.held => {
                found = Some(search.plan());
                run.status = search.status();
                round(&self.ctx, search)
            }
            step => step,
        };
        if let Some(plan) = found {
            host.plan = Some(plan);
            // drawn again from the new plan
            self.canvas.ghost.clear_if(t.descriptor().id.0);
        }
    }

    /// The plan the window of tool `t` shows and its Apply commits: with a search the best one it found for the values in the
    /// window, else the tool's one answer.
    pub(super) fn shown_plan(&mut self, t: &'static dyn ShapeTool) -> Option<ToolPlan> {
        match &self.tools.host.search {
            Some(s) if s.is_applied() => None,
            Some(s) => self.tools.host.found(s).cloned(),
            None => self.shape_tool_plan(t),
        }
    }

    /// Whether the ghost of an earlier value stays until the search has a first result, so it does not flicker while a value
    /// is dragged. One of another drawing or selection goes.
    pub(super) fn ghost_waits(&self) -> bool {
        let host = &self.tools.host;
        host.search.as_ref().is_some_and(|s| {
            !s.is_applied()
                && !matches!(s.step, Step::Failed)
                && host.plan.as_ref().is_some_and(|p| p.key != s.key)
                && host.plan_is_for(&s.key)
        })
    }
}

/// The search's line in the window, with Stop or Continue.
pub(super) fn line(ui: &mut egui::Ui, host: &mut ToolHost) {
    let Some(run) = &host.search else {
        return;
    };
    let found = host.found(run).is_some();
    let on = match &run.step {
        Step::Next(_) | Step::Round(_) | Step::Rest(_) => true,
        Step::Done(search) => !search.only_one(),
        Step::Applied | Step::Failed => false,
    };
    let held = run.held || matches!(run.step, Step::Done(_));
    ui.add_space(6.0);
    ui.label(run.line(found));
    // the button keeps its place while a first result is looked for
    if on {
        let label = if held { tr("Continue") } else { tr("Stop") };
        if ui
            .add_enabled(found, egui::Button::new(label))
            .on_disabled_hover_text(tr("The first result is not there yet"))
            .clicked()
        {
            host.hold_search(!held);
        }
    }
}
