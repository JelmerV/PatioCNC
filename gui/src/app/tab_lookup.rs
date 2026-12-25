//! The tabs outside an open group, looked up beside the window. When an operation goes from even tabs to tabs placed by hand in the
//! group editor, what is outside the group keeps its tabs where they were cut (`parts::even_tabs`). Finding those takes as long as the
//! toolpath of the operation: seconds in a large drawing. So before the whole project is worked out for a program, a recovery copy
//! or Done, a worker does it once on a copy; what it found is remembered by the open group, and the same is quick then. A new toolpath
//! waits for it, and so does Done, which then closes the group by itself. It has a time limit.
use super::{App, Level, Step};
use crate::jobs::{Job, Poll};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::parts::even_tabs::{self, Tabs};
use patiocnc_core::toolpath::Cancel;
use std::time::{Duration, Instant};

/// The open groups and what the tabs were looked up for.
type Key = (Vec<(ObjectId, u64)>, even_tabs::Asked);

/// A lookup may take this long. After it the tabs are spread along the outlines and Done says so: saving, quitting and the copy for
/// recovery must not wait for a toolpath that takes minutes.
const LIMIT: Duration = Duration::from_secs(10);

/// What goes on once every group is closed.
type Then = Box<dyn FnOnce(&mut App)>;

/// Done waits this long before it says why.
const QUIET: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct TabLookup {
    ready: Option<Key>,
    running: Option<Running>,
    /// Since when the whole project has to wait for the tabs.
    waits: Option<Instant>,
    closing: Option<Closing>,
    /// A test that answers the lookups itself: none starts on a worker then.
    #[cfg(test)]
    held: Option<tests::Held>,
}

impl TabLookup {
    fn start(
        &mut self,
        ctx: &eframe::egui::Context,
        work: impl FnOnce() + Send + 'static,
    ) -> Job<()> {
        #[cfg(test)]
        if let Some(held) = &mut self.held {
            return held.job(work);
        }
        Job::spawn(ctx, "group tabs", work)
    }
}

struct Running {
    key: Key,
    job: Job<()>,
    cancel: Cancel,
    since: Instant,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// A Done that waits.
pub(super) struct Closing {
    /// The version of the group it was for: a later edit takes it back, unless something waits for the whole project.
    ver: u64,
    /// How many groups stay open.
    depth: usize,
    /// The step it was closed for.
    step: Step,
    since: Instant,
    said: bool,
    /// What the whole project was needed for, in the order it was asked for. An edit does not stop it: it goes on with what the project
    /// holds then.
    then: Vec<Waits>,
}

struct Waits {
    go: Then,
    /// It leaves the project, to quit or open another: Cancel in the question about unsaved changes takes it back ([`App::stay`]).
    leaves: bool,
}

/// Said while Done waits; gone as soon as it does not.
fn waiting() -> &'static str {
    tr("Working out where the tabs outside this group are cut. The group closes by itself when that is done.")
}

impl App {
    /// Whether the whole project can be worked out now without a wait. If not, a worker is on it, for [`LIMIT`] at most, and the window is
    /// drawn again when it is done or that is over.
    pub fn tabs_looked_up(&mut self) -> bool {
        let lookup = &mut self.canvas.tab_lookup;
        let edit = self.canvas.part_edit.as_deref();
        let Some(edit) = edit.filter(|e| e.asks(&self.doc)) else {
            (lookup.running, lookup.waits) = (None, None);
            return true;
        };
        let key = (edit.opened(), even_tabs::asked(self.doc.data()));
        if lookup.ready.as_ref() == Some(&key) {
            lookup.waits = None;
            return true;
        }
        lookup.waits.get_or_insert_with(Instant::now);
        // one for what the group was before is of no use
        let running = lookup.running.take().filter(|r| r.key == key);
        let Some(running) = running else {
            let session = self.doc.session(self.doc.data().clone());
            let (edit, cancel) = (edit.copy(), Cancel::new());
            let stop = cancel.clone();
            let work = move || drop(edit.job(&session, Tabs::Find(&stop)));
            lookup.running = Some(Running {
                key,
                job: lookup.start(&self.ctx, work),
                cancel,
                since: Instant::now(),
            });
            // the worker wakes the window when it is done
            self.ctx.request_repaint_after(LIMIT);
            return false;
        };
        let left = LIMIT.saturating_sub(running.since.elapsed());
        match running.job.poll() {
            Poll::Running if !left.is_zero() => {
                self.ctx.request_repaint_after(left);
                lookup.running = Some(running);
                return false;
            }
            Poll::Ready(()) => {}
            // too long, or its worker is gone: never here, but without it, which Done tells of
            Poll::Running | Poll::Lost => drop(edit.job(&self.doc, Tabs::GiveUp)),
        }
        lookup.ready = Some(running.key.clone());
        lookup.waits = None;
        true
    }

    /// Goes on without the lookup that is on: the tabs are spread along the outlines, which Done tells of.
    fn give_up(&mut self) -> bool {
        let lookup = &mut self.canvas.tab_lookup;
        if let (Some(running), Some(edit)) = (lookup.running.take(), &self.canvas.part_edit) {
            drop(edit.job(&self.doc, Tabs::GiveUp));
            lookup.ready = Some(running.key.clone());
        }
        lookup.waits = None;
        true
    }

    /// Whether a copy for recovery has to wait for the tabs. Not longer than [`LIMIT`], however often the lookup starts anew: it then
    /// has those that are not known yet spread along the outlines.
    pub(super) fn recovery_waits(&mut self) -> bool {
        let known = self.tabs_looked_up();
        let waits = self.canvas.tab_lookup.waits;
        !known && waits.is_some_and(|t| t.elapsed() < LIMIT)
    }

    /// Closes the open group as soon as its tabs are looked up.
    pub(super) fn close_when_looked_up(&mut self) {
        let ver = self.doc.edit_ver();
        let step = std::mem::replace(&mut self.ui.step, Step::Design);
        let depth = self.open_groups().len().saturating_sub(1);
        let lookup = &mut self.canvas.tab_lookup;
        if let Some(c) = (lookup.closing.as_mut()).filter(|c| c.ver == ver || !c.then.is_empty()) {
            c.depth = c.depth.min(depth);
            if step != Step::Design {
                c.step = step;
            }
            return;
        }
        lookup.closing = Some(Closing {
            ver,
            depth,
            step,
            since: Instant::now(),
            said: false,
            then: vec![],
        });
        self.ctx.request_repaint_after(QUIET);
    }

    /// The Done that waits, if one does, is for all groups until `depth` are open.
    pub(super) fn close_down_to(&mut self, depth: usize) {
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.depth = c.depth.min(depth);
        }
    }

    /// A Done waits for the tabs.
    pub(crate) fn tabs_awaited(&self) -> bool {
        self.canvas.tab_lookup.closing.is_some()
    }

    /// Does `then` when the Done that waits for the tabs has closed every group, whatever is edited until then; nothing when none waits,
    /// as after a refused one.
    pub(crate) fn when_closed(&mut self, then: Then) {
        self.queue(then, false);
    }

    /// [`App::when_closed`] for what leaves the project.
    pub(crate) fn leave_when_closed(&mut self, then: Then) {
        self.queue(then, true);
    }

    fn queue(&mut self, go: Then, leaves: bool) {
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.depth = 0;
            c.then.push(Waits { go, leaves });
        }
    }

    /// Cancel in the question about unsaved changes: the project stays. What waits to quit or to open another one ends too; a Save that
    /// waits goes on.
    pub(crate) fn stay(&mut self) {
        (self.ui.pending, self.ui.after_save, self.ui.quit_ok) = (None, None, false);
        self.ui.file_work.stay();
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.then.retain(|then| !then.leaves);
        }
    }

    /// The Done that waits is over, and so is what it says.
    pub(super) fn stop_waiting(&mut self) -> Option<Closing> {
        let closing = self.canvas.tab_lookup.closing.take()?;
        if self.ui.error.as_deref() == Some(waiting()) {
            self.ui.error = None;
        }
        Some(closing)
    }

    /// The group was edited while Done waited: it stays open.
    fn take_back(&mut self) {
        if self.stop_waiting().is_none() {
            return;
        }
        // that of a file dialog which is still open is for its answer, and that of a file being written for its end
        if self.ui.dlg.is_none() && !self.ui.file_work.saving() {
            self.ui.after_save = None;
        }
        self.say(Level::Info, tr("The group stays open, because it was edited while the tabs outside it were worked out. Press Esc or Done to close it.").into());
    }

    /// Run every frame: a Done that waited goes on, or says why it waits.
    pub(super) fn close_if_looked_up(&mut self) {
        let ver = self.doc.edit_ver();
        let Some(c) = &self.canvas.tab_lookup.closing else {
            return;
        };
        if self.canvas.part_edit.is_none() {
            // closed another way meanwhile
            for then in self.stop_waiting().into_iter().flat_map(|c| c.then) {
                (then.go)(self);
            }
            return;
        }
        if c.ver != ver && c.then.is_empty() {
            self.take_back();
            return;
        }
        // edits can start the lookup anew: the wait as a whole has the limit
        let late = c.since.elapsed() >= LIMIT;
        if self.tabs_looked_up() || (late && self.give_up()) {
            let Some(c) = self.stop_waiting() else {
                return;
            };
            if self.close_groups_to(c.depth) {
                self.ui.step = c.step;
                for then in c.then {
                    (then.go)(self);
                }
            } else if let Some(next) = &mut self.canvas.tab_lookup.closing {
                // the group around it is asked about as well
                (next.step, next.since, next.then) = (c.step, c.since, c.then);
            }
            return;
        }
        let Some(c) = &mut self.canvas.tab_lookup.closing else {
            return;
        };
        if !c.said && c.since.elapsed() >= QUIET {
            c.said = true;
            self.say(Level::Info, waiting().into());
        }
    }
}

#[cfg(test)]
mod tests;
