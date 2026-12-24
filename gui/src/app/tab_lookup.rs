//! The tabs outside an open group, looked up beside the window. When an operation goes from even tabs to tabs placed by hand in the
//! group editor, what is outside the group keeps its tabs where they were cut (`parts::even_tabs`). Finding those takes as long as the
//! toolpath of the operation: seconds in a large drawing. So before the whole project is worked out for a program, a recovery copy
//! or Done, a worker does it once on a copy; what it found is remembered by the open group, and the same is quick then. A new toolpath
//! waits for it, and so does Done, which then closes the group by itself.
use super::{App, Level, Step};
use crate::jobs::{Job, Poll};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::Tool;
use patiocnc_core::parts::even_tabs;
use std::time::{Duration, Instant};

/// The version of the open group and the cutters that the tabs were looked up for.
type Key = (u64, Vec<Tool>);

/// What goes on once every group is closed.
type Then = Box<dyn FnOnce(&mut App)>;

/// Done waits this long before it says why.
const QUIET: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct TabLookup {
    ready: Option<Key>,
    job: Option<(Key, Job<()>)>,
    closing: Option<Closing>,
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
    /// Whether the whole project can be worked out now without a wait. If not, a worker is on it, and the window is drawn again when it
    /// is done.
    pub fn tabs_looked_up(&mut self) -> bool {
        let Some(edit) = self.canvas.part_edit.as_deref() else {
            self.canvas.tab_lookup.job = None;
            return true;
        };
        if !even_tabs::asks(edit.project().data(), self.doc.data()) {
            return true;
        }
        let now =
            |(ver, tools): &Key| *ver == self.doc.edit_ver() && *tools == self.doc.data().tools;
        let lookup = &mut self.canvas.tab_lookup;
        if lookup.ready.as_ref().is_some_and(now) {
            return true;
        }
        if let Some((key, job)) = lookup.job.take() {
            match job.poll() {
                Poll::Running => {
                    lookup.job = Some((key, job));
                    return false;
                }
                // without its worker the window does it
                Poll::Ready(()) | Poll::Lost => {
                    let current = now(&key);
                    lookup.ready = Some(key);
                    if current {
                        return true;
                    }
                }
            }
        }
        let key = (self.doc.edit_ver(), self.doc.data().tools.clone());
        let session = self.doc.session(self.doc.data().clone());
        let edit = edit.copy();
        let work = move || drop(edit.whole_job(&session));
        lookup.job = Some((key, Job::spawn(&self.ctx, "group tabs", work)));
        false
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
