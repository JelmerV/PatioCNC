//! The tabs outside an open group, looked up beside the window. When an operation goes from even tabs to tabs placed by hand in the
//! group editor, what is outside the group keeps its tabs where they were cut (`parts::even_tabs`). Finding those takes as long as the
//! toolpath of the operation: seconds in a large drawing. So before the whole project is worked out for a program, a recovery copy
//! or Done, a worker does it once on a copy; what it found is remembered by the open group, and the same is quick then. A new toolpath
//! waits for it, and so does Done, which then closes the group by itself. It has a time limit.
use super::part_edit::PartEditCtx;
use super::{App, Document, Level, Step};
use crate::jobs::{Job, Poll};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::ProjectData;
use patiocnc_core::parts::even_tabs::{self, Memo, Tabs};
use patiocnc_core::toolpath::Cancel;
use std::time::{Duration, Instant};

/// What the tabs were looked up for, and where the open groups remember them.
struct Key {
    memos: Vec<Memo>,
    asked: even_tabs::Asked,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        let mut both = self.memos.iter().zip(&other.memos);
        self.asked == other.asked
            && self.memos.len() == other.memos.len()
            && both.all(|(a, b)| a.is(b))
    }
}

/// What the open groups remember of the tabs outside them. They remember one answer for each operation, so this is one state and not
/// two: `Ready` says that what they remember is for its key, and a lookup, which writes there, can only start by taking its place. One
/// that is replaced is stopped before the next starts, and writes nothing after that. So `Ready` always is true; a project worked out at any other time can have
/// tabs that are only spread along the outlines, and whoever makes a program or a file of it says so ([`App::say_tabs_outside`]).
#[derive(Default)]
enum State {
    #[default]
    Unknown,
    Running(Running),
    Ready(Key),
}

/// A lookup may take this long. After it the tabs are spread along the outlines and Done says so: saving, quitting and the copy for
/// recovery must not wait for a toolpath that takes minutes.
const LIMIT: Duration = Duration::from_secs(10);

/// What goes on once every group is closed.
type Then = Box<dyn FnOnce(&mut App)>;

/// Done waits this long before it says why.
const QUIET: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct TabLookup {
    state: State,
    /// What was asked for when the user was told last that tabs are in other places, and in which words.
    told: Option<(Key, String)>,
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
    needs: Needs,
}

enum Needs {
    /// Every group closed, for the whole project.
    Project,
    /// The same, to quit or open another: Cancel in the question about unsaved changes takes it back ([`App::stay`]).
    Leave,
    /// No more than `depth` groups open, for the drawing read from the file `path`. It comes before what needs the project, and goes on
    /// also when a group refuses to close.
    Import { depth: usize, path: String },
}

impl Waits {
    /// Goes on with `open` groups open, before the next one closes.
    fn due(&self, open: usize) -> bool {
        matches!(self.needs, Needs::Import { depth, .. } if open <= depth)
    }

    fn is_import(&self) -> bool {
        matches!(self.needs, Needs::Import { .. })
    }
}

/// Said while Done waits; gone as soon as it does not.
fn waiting() -> &'static str {
    tr("Working out where the tabs outside this group are cut. The group closes by itself when that is done.")
}

fn asked_for(edit: &PartEditCtx, session: &Document) -> Key {
    Key {
        memos: edit.tab_memos(session),
        asked: even_tabs::asked(session.data()),
    }
}

impl App {
    /// Whether the whole project can be worked out now without a wait. If not, a worker is on it, for [`LIMIT`] at most, and the window is
    /// drawn again when it is done or that is over.
    pub fn tabs_looked_up(&mut self) -> bool {
        let lookup = &mut self.canvas.tab_lookup;
        let edit = self.canvas.part_edit.as_deref();
        let state = std::mem::take(&mut lookup.state);
        let Some(edit) = edit.filter(|e| e.asks(&self.doc)) else {
            lookup.waits = None;
            return true;
        };
        let key = asked_for(edit, &self.doc);
        let running = match state {
            State::Ready(known) if known == key => {
                lookup.state = State::Ready(known);
                lookup.waits = None;
                return true;
            }
            State::Running(running) if running.key == key => running,
            replaced => {
                // one for what the group was before stops here, before the next starts: that can be done at once
                drop(replaced);
                lookup.waits.get_or_insert_with(Instant::now);
                let session = self.doc.session(self.doc.data().clone());
                let (edit, cancel) = (edit.copy(), Cancel::new());
                let stop = cancel.clone();
                let work = move || drop(edit.job(&session, Tabs::Find(&stop)));
                lookup.state = State::Running(Running {
                    key,
                    job: lookup.start(&self.ctx, work),
                    cancel,
                    since: Instant::now(),
                });
                // the worker wakes the window when it is done
                self.ctx.request_repaint_after(LIMIT);
                return false;
            }
        };
        let left = LIMIT.saturating_sub(running.since.elapsed());
        match running.job.poll() {
            Poll::Running if !left.is_zero() => {
                self.ctx.request_repaint_after(left);
                lookup.state = State::Running(running);
                return false;
            }
            Poll::Ready(()) => {}
            // too long, or its worker is gone: never here, but without it, which the toolpath and Done tell of
            Poll::Running | Poll::Lost => drop(edit.job(&self.doc, Tabs::GiveUp)),
        }
        lookup.state = State::Ready(key);
        lookup.waits = None;
        true
    }

    /// Goes on without the lookup that is on: the tabs are spread along the outlines, which Done tells of.
    fn give_up(&mut self) -> bool {
        let lookup = &mut self.canvas.tab_lookup;
        if let Some(edit) = self.canvas.part_edit.as_deref() {
            drop(edit.job(&self.doc, Tabs::GiveUp));
            lookup.state = State::Ready(asked_for(edit, &self.doc));
        }
        lookup.waits = None;
        true
    }

    /// [`App::whole_job`] for a program: says it when tabs outside an open group are not where they were.
    pub(super) fn whole_job_told(&mut self) -> ProjectData {
        let Some(edit) = self.canvas.part_edit.as_deref() else {
            return self.doc.data().clone();
        };
        let (job, notes) = edit.whole_job_told(&self.doc);
        let job = job.into_owned();
        self.say_tabs_outside(notes);
        job
    }

    /// Says `notes`, about tabs outside an open group that are not where they were in a program or a copy for recovery: once for what
    /// was asked for, and no longer when they are again.
    pub(super) fn say_tabs_outside(&mut self, notes: Vec<String>) {
        let Some(edit) = self.canvas.part_edit.as_deref() else {
            return;
        };
        let key = asked_for(edit, &self.doc);
        let told = &mut self.canvas.tab_lookup.told;
        if notes.is_empty() {
            self.tabs_outside_told();
        } else if told.as_ref().is_none_or(|(was, _)| *was != key) {
            let text = notes.join(" ");
            *told = Some((key, text.clone()));
            self.say(Level::Warning, text);
        }
    }

    /// What was said of the tabs outside the open group is over: they are where they were, or the group is closed and Done says it.
    pub(super) fn tabs_outside_told(&mut self) {
        let over = self.canvas.tab_lookup.told.take().map(|(_, text)| text);
        if over.is_some() && self.ui.error == over {
            self.ui.error = None;
        }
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
        self.queue(then, Needs::Project, 0);
    }

    /// [`App::when_closed`] for what leaves the project.
    pub(crate) fn leave_when_closed(&mut self, then: Then) {
        self.queue(then, Needs::Leave, 0);
    }

    /// Does `then` when the Done that waits has closed all groups but `depth`, or when one of them refuses to close. It places what was
    /// read from `path`.
    pub(super) fn import_when_closed(&mut self, depth: usize, path: String, then: Then) {
        self.queue(then, Needs::Import { depth, path }, depth);
    }

    fn queue(&mut self, go: Then, needs: Needs, depth: usize) {
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.depth = c.depth.min(depth);
            c.then.push(Waits { go, needs });
        }
    }

    /// Does what of `then` is `due`, in the order it was asked for, and leaves the rest.
    fn go_on(&mut self, then: &mut Vec<Waits>, due: impl Fn(&Waits) -> bool) {
        let (now, later) = std::mem::take(then).into_iter().partition(|w| due(w));
        *then = later;
        let now: Vec<Waits> = now;
        for waits in now {
            (waits.go)(self);
        }
    }

    /// The project is gone, and with it the Done that waited. A drawing that waited for it is not put into the next one, and that is said.
    pub(super) fn forget_waiting(&mut self) {
        for waits in self.stop_waiting().into_iter().flat_map(|c| c.then) {
            if let Needs::Import { path, .. } = waits.needs {
                self.say_not_imported(&path);
            }
        }
    }

    /// Cancel in the question about unsaved changes: the project stays. What waits to quit or to open another one ends too; a Save that
    /// waits goes on.
    pub(crate) fn stay(&mut self) {
        (self.ui.pending, self.ui.after_save, self.ui.quit_ok) = (None, None, false);
        self.ui.file_work.stay();
        if let Some(c) = &mut self.canvas.tab_lookup.closing {
            c.then.retain(|w| !matches!(w.needs, Needs::Leave));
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
            if let Some(mut c) = self.stop_waiting() {
                self.go_on(&mut c.then, |w| w.is_import());
                self.go_on(&mut c.then, |_| true);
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
            self.close_for(c);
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

    /// Closes the groups `c` is for, one by one, and goes on with what waited for each.
    fn close_for(&mut self, mut c: Closing) {
        loop {
            let open = self.open_groups().len();
            self.go_on(&mut c.then, |w| w.due(open));
            if open <= c.depth {
                break;
            }
            if self.finish_part_edit() {
                continue;
            }
            if let Some(next) = &mut self.canvas.tab_lookup.closing {
                // the group around it is asked about as well
                next.depth = next.depth.min(c.depth);
                (next.step, next.since, next.then) = (c.step, c.since, c.then);
            } else {
                // refused: only a drawing that was read goes on, into the group that stays open
                self.go_on(&mut c.then, |w| w.is_import());
            }
            return;
        }
        self.ui.step = c.step;
        self.go_on(&mut c.then, |_| true);
    }
}

#[cfg(test)]
mod tests;
