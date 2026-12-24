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
struct Closing {
    /// The version of the group it was for: a later edit takes it back.
    ver: u64,
    /// How many groups stay open.
    depth: usize,
    /// The step it was closed for.
    step: Step,
    since: Instant,
    said: bool,
    /// What the whole project was needed for.
    then: Option<Then>,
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
        let running = running.unwrap_or_else(|| {
            let session = self.doc.session(self.doc.data().clone());
            let (edit, cancel) = (edit.copy(), Cancel::new());
            let stop = cancel.clone();
            let work = move || drop(edit.job(&session, Tabs::Find(&stop)));
            Running {
                key,
                job: Job::spawn(&self.ctx, "group tabs", work),
                cancel,
                since: Instant::now(),
            }
        });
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
        if let Some(c) = lookup.closing.as_mut().filter(|c| c.ver == ver) {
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
            then: None,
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

    /// Does `then` when the Done that waits for the tabs has closed every group; nothing when none waits, as after a refused one.
    pub(crate) fn when_closed(&mut self, then: Then) {
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.depth = 0;
            c.then = Some(then);
        }
    }

    /// Run every frame: a Done that waited goes on, or says why it waits.
    pub(super) fn close_if_looked_up(&mut self) {
        let ver = self.doc.edit_ver();
        let lookup = &mut self.canvas.tab_lookup;
        if lookup.closing.as_ref().is_some_and(|c| c.ver != ver) || self.canvas.part_edit.is_none()
        {
            // nothing goes on by itself once the project is saved another time
            (lookup.closing, self.ui.after_save) = (None, None);
        }
        if lookup.closing.is_none() {
            return;
        }
        if self.tabs_looked_up() {
            let Some(c) = self.canvas.tab_lookup.closing.take() else {
                return;
            };
            if self.close_groups_to(c.depth) {
                self.ui.step = c.step;
                if let Some(then) = c.then {
                    then(self);
                }
            } else if let Some(next) = &mut self.canvas.tab_lookup.closing {
                // the group around it is asked about as well
                (next.step, next.said, next.then) = (c.step, c.said, c.then);
            }
            return;
        }
        let Some(c) = &mut self.canvas.tab_lookup.closing else {
            return;
        };
        if !c.said && c.since.elapsed() >= QUIET {
            c.said = true;
            self.say(Level::Info, tr("Working out where the tabs outside this group are cut. The group closes by itself when that is done.").into());
        }
    }
}

#[cfg(test)]
mod tests;
