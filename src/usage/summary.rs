//! [`Summary`]: the counts and times of one or many sessions, the numbers the standard reports are made of.

use super::wire::Recording;
use super::{Code, EditOutcome, Event, FileKind, Gesture, Histogram, Level};
use std::collections::BTreeMap;

/// An undo this soon after an action counts against that action ("it did not do what I expected").
pub const UNDO_AFTER_MS: u64 = 5_000;

/// An action's own edits are recorded in the frame it runs: an edit later than this is something else.
pub const ACTION_EDIT_MS: u64 = 250;

/// The actions that take a step back or forward: they are never "the action before the undo".
const HISTORY_ACTIONS: [&str; 2] = ["Undo", "Redo"];

/// How often an action was run and refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActionCount {
    pub run: u32,
    pub refused: u32,
}

/// What became of edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditCount {
    pub changed: u32,
    pub no_op: u32,
    pub refused: u32,
}

/// The durations of one kind of work, in milliseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub ms: Vec<u32>,
    /// Lost workers, cancelled generations or failed files, by kind.
    pub failed: u32,
}

impl Times {
    pub fn count(&self) -> usize {
        self.ms.len() + self.failed as usize
    }
    /// The `p`th percentile of the durations ([`percentile`]).
    pub fn p(&self, p: u32) -> Option<u32> {
        percentile(&self.ms, p)
    }
}

/// The nearest-rank `p`th percentile (0–100) of `values`, which need not be sorted; `None` when empty.
pub fn percentile(values: &[u32], p: u32) -> Option<u32> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    let n = v.len() as u64;
    let rank = (n * u64::from(p.min(100))).div_ceil(100).max(1);
    v.get((rank - 1) as usize).copied()
}

/// Everything the reports need from a set of sessions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub sessions: u32,
    /// The time from the start of each session to its last event, summed.
    pub duration_ms: u64,
    pub active_ms: u64,
    /// Sessions that ended cleanly ([`Event::End`]).
    pub clean_ends: u32,
    pub actions: BTreeMap<Code, ActionCount>,
    /// Palette searches that ended with no match, and those closed with Esc.
    pub palette_no_match: u32,
    pub palette_escaped: u32,
    /// The time spent in each step, by `Step::as_str`.
    pub step_ms: BTreeMap<Code, u64>,
    /// The time from the start of a session to its first export, per session that exported.
    pub first_export_ms: Vec<u32>,
    /// Undos within [`UNDO_AFTER_MS`] of an action, by that action.
    pub undo_after: BTreeMap<Code, u32>,
    pub undos: u32,
    pub redos: u32,
    /// Edits by outcome, a gesture counting once; and for sessions of schema 1, which cannot say where a gesture ended, the
    /// frames that edited.
    pub edits: EditCount,
    pub edit_frames: EditCount,
    pub edits_refused: BTreeMap<Code, u32>,
    pub generation: Times,
    pub generation_cache_hits: u32,
    /// Background jobs by name, and by whether the time ends when the worker did: `false` for a session of schema 1, whose
    /// times include the wait to be collected and are never mixed with the others.
    pub jobs: BTreeMap<(Code, bool), Times>,
    pub frames: Histogram,
    /// Slow frames by step.
    pub slow_frames: BTreeMap<Code, Times>,
    /// Banner messages by level and the action running at the time.
    pub messages: BTreeMap<(Level, Option<Code>), u32>,
    pub refusals: BTreeMap<Code, u32>,
    pub files: BTreeMap<(FileKind, Code), Times>,
    pub posts: BTreeMap<Code, u32>,
    /// Canvas tools (`false`) and tool windows (`true`) by name: opened, applied, cancelled.
    pub tools: BTreeMap<(bool, Code), [u32; 3]>,
    pub crashes: BTreeMap<(Code, Code, u32), u32>,
    /// Clicks, drags, scrolls and zooms by part of the window.
    pub inputs: BTreeMap<(Code, Gesture), u32>,
    pub dropped: u64,
}

impl Summary {
    /// The summary of `recordings`.
    pub fn of<'a>(recordings: impl IntoIterator<Item = &'a Recording>) -> Summary {
        let mut s = Summary::default();
        for r in recordings {
            s.add(r);
        }
        s
    }

    /// Adds one session.
    pub fn add(&mut self, r: &Recording) {
        self.sessions += 1;
        // `t` counts from the start of the session, whatever was recorded first
        let end = r.events.last().map_or(0, |e| e.t);
        self.duration_ms = self.duration_ms.saturating_add(end);
        // the step and when it began, for the time per step
        let mut step: Option<(Code, u64)> = None;
        let mut last_action: Option<(Code, u64)> = None;
        let mut exported = false;
        for st in &r.events {
            let t = st.t;
            match st.event {
                Event::Action {
                    action, refused, ..
                } => {
                    let c = self.actions.entry(action).or_default();
                    if refused {
                        c.refused += 1;
                    } else {
                        c.run += 1;
                        if !HISTORY_ACTIONS.contains(&action.as_str()) {
                            last_action = Some((action, t));
                        }
                    }
                }
                Event::PaletteMiss { escaped } => {
                    if escaped {
                        self.palette_escaped += 1;
                    } else {
                        self.palette_no_match += 1;
                    }
                }
                Event::Step { step: next } => {
                    if let Some((s, since)) = step {
                        let e = self.step_ms.entry(s).or_default();
                        *e = e.saturating_add(t.saturating_sub(since));
                    }
                    step = Some((next, t));
                }
                Event::FirstExport if !exported => {
                    exported = true;
                    self.first_export_ms.push(t.min(u64::from(u32::MAX)) as u32);
                }
                Event::FirstExport => {}
                Event::CanvasTool { tool, phase } => {
                    self.tools.entry((false, tool)).or_default()[phase as usize] += 1;
                }
                Event::ToolWindow { window, phase } => {
                    self.tools.entry((true, window)).or_default()[phase as usize] += 1;
                }
                Event::View3d { .. } | Event::Tour { .. } | Event::Onboarding { .. } => {}
                Event::Preference { .. } => {}
                Event::Edit { outcome } => {
                    let count = if r.session.schema >= 2 {
                        &mut self.edits
                    } else {
                        &mut self.edit_frames
                    };
                    match outcome {
                        EditOutcome::Changed => count.changed += 1,
                        EditOutcome::NoOp => count.no_op += 1,
                        EditOutcome::Refused(c) => {
                            count.refused += 1;
                            *self.edits_refused.entry(c).or_default() += 1;
                        }
                    }
                    // a change of its own (a drag on the canvas, recorded when it ends) later than the action's own edits:
                    // the next undo takes that back, not the action (a refused or empty edit leaves no undo step)
                    if outcome == EditOutcome::Changed
                        && last_action.is_some_and(|(_, at)| t.saturating_sub(at) > ACTION_EDIT_MS)
                    {
                        last_action = None;
                    }
                }
                Event::Undo => {
                    self.undos += 1;
                    if let Some((a, at)) = last_action {
                        if t.saturating_sub(at) <= UNDO_AFTER_MS {
                            *self.undo_after.entry(a).or_default() += 1;
                        }
                    }
                    // one undo per action: a second undo takes back something older
                    last_action = None;
                }
                Event::Redo => self.redos += 1,
                Event::Generation {
                    ms,
                    cancelled,
                    cache_hit,
                    ..
                } => {
                    if cancelled {
                        self.generation.failed += 1;
                    } else {
                        self.generation.ms.push(ms);
                    }
                    if cache_hit {
                        self.generation_cache_hits += 1;
                    }
                }
                Event::Job { name, ms, lost } => {
                    let j = self.jobs.entry((name, r.session.schema >= 2)).or_default();
                    if lost {
                        j.failed += 1;
                    } else {
                        j.ms.push(ms);
                    }
                }
                Event::SlowFrame { ms, step, .. } => {
                    self.slow_frames.entry(step).or_default().ms.push(ms)
                }
                Event::Frames { hist } => self.frames.merge(&hist),
                Event::Message { level, action } => {
                    *self.messages.entry((level, action)).or_default() += 1
                }
                Event::Refusal { code } => *self.refusals.entry(code).or_default() += 1,
                Event::File {
                    kind,
                    format,
                    ms,
                    error,
                    ..
                } => {
                    let f = self.files.entry((kind, format)).or_default();
                    if error.is_some() {
                        f.failed += 1;
                    } else {
                        f.ms.push(ms);
                    }
                }
                Event::Post { post } => *self.posts.entry(post).or_default() += 1,
                Event::Crash { thread, file, line } => {
                    *self.crashes.entry((thread, file, line)).or_default() += 1
                }
                Event::Input { gesture, area } => {
                    *self.inputs.entry((area, gesture)).or_default() += 1
                }
                Event::Dropped { count } => self.dropped += u64::from(count),
                Event::End { active_ms } => {
                    self.clean_ends += 1;
                    self.active_ms = self.active_ms.saturating_add(active_ms);
                }
            }
        }
        if let Some((s, since)) = step {
            let e = self.step_ms.entry(s).or_default();
            *e = e.saturating_add(end.saturating_sub(since));
        }
    }
}
