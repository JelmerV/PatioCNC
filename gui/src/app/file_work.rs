//! Reading and writing the files a person chooses, on worker threads.
//!
//! A file on a network share or drive that does not answer takes many seconds to read or write, or to fail. Everything that opens or
//! saves such a file goes through [`App::file_work`]: the work runs on a worker, and what it returns is applied on the UI thread when
//! it is done. The files of the config folder are the app's own and are not covered.
use super::*;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What to do on the UI thread with the result of the work.
pub type Done = Box<dyn FnOnce(&mut App) + Send>;
type Work = Box<dyn FnOnce() -> Done + Send>;

/// How long a file may take before the card says what the app is waiting for.
const PATIENCE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Read,
    Write,
}

struct Task {
    path: PathBuf,
    access: Access,
    started: Instant,
    job: crate::jobs::Job<Done>,
}

/// The file work under way.
pub struct FileWork {
    /// Do the work at once in the calling thread. The real window turns it off; tests and screenshot scenes read the result on the
    /// next line.
    pub inline: bool,
    running: Vec<Task>,
    /// Work on a path a write is still busy with: it runs in order, or the older text could land last or be read back.
    waiting: Vec<(PathBuf, Access, Work)>,
    /// Counts the saves and opens of the project: only the result of the last one of each counts.
    saves: u64,
    opens: u64,
    /// The save of the open project that is not finished yet, and the file it goes to.
    saving: Option<(u64, String)>,
    /// Counts the projects that were open: what was asked for in one is not done in the next.
    projects: u64,
    landed: Landed,
    /// Counts the errors shown, and how many there were when the last save began: that save does not wipe a later one.
    errors: (u64, u64),
    /// The window was closed while a file was being written: quit when it is done.
    quitting: bool,
}

impl FileWork {
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn idle(&self) -> bool {
        self.running.is_empty() && self.waiting.is_empty()
    }

    pub fn new() -> Self {
        FileWork {
            inline: true,
            running: Vec::new(),
            waiting: Vec::new(),
            saves: 0,
            opens: 0,
            saving: None,
            projects: 0,
            landed: Landed::default(),
            errors: (0, 0),
            quitting: false,
        }
    }

    /// The project is being saved.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// The save that is not finished yet, to tell it from a later one.
    pub(super) fn save_ticket(&self) -> Option<u64> {
        self.saving.as_ref().map(|s| s.0)
    }

    pub(super) fn landed(&self) -> Landed {
        self.landed.clone()
    }

    pub(super) fn project(&self) -> u64 {
        self.projects
    }

    /// An error was shown since the last save began.
    pub(super) fn error_since_save(&self) -> bool {
        self.errors.0 != self.errors.1
    }

    /// Something could not be written, or went wrong otherwise: the window stays open, so that it can be read.
    pub fn stay_open(&mut self) {
        self.errors.0 += 1;
        self.quitting = false;
    }

    /// The window does not close after what is being written.
    pub(super) fn stay(&mut self) {
        self.quitting = false;
    }

    /// The file the project is being saved to.
    pub(super) fn saving_to(&self) -> Option<&str> {
        self.saving.as_ref().map(|(_, path)| path.as_str())
    }

    /// The project is on its way to `path` once more.
    pub(super) fn saves_again(&self, path: &str) -> bool {
        self.saving_to()
            .is_some_and(|to| same_file(Path::new(to), Path::new(path)))
    }

    fn writing(&self) -> bool {
        self.waiting.iter().any(|w| w.1 == Access::Write)
            || self.running.iter().any(|t| t.access == Access::Write)
    }

    pub(super) fn begin_save(&mut self, path: &str) -> u64 {
        self.saves += 1;
        self.errors.1 = self.errors.0;
        self.saving = Some((self.saves, path.to_string()));
        self.saves
    }

    /// Whether `ticket` is still the last save of the open project; its end no longer holds anything up.
    pub(super) fn end_save(&mut self, ticket: u64) -> bool {
        let last = self.saving.as_ref().is_some_and(|s| s.0 == ticket);
        if last {
            self.saving = None;
        }
        last
    }

    pub(super) fn begin_open(&mut self) -> u64 {
        self.opens += 1;
        self.opens
    }

    pub(super) fn is_last_open(&self, ticket: u64) -> bool {
        self.opens == ticket
    }

    /// The open project makes room for another one: the saves and opens still under way are not about that one.
    pub(super) fn forget_project(&mut self) {
        self.opens += 1;
        self.projects += 1;
        self.saving = None;
    }
}

/// The saves that reached the disk: which one was the last at each file, by its real path. Two names of one file that the paths do not
/// show (a drive letter and the server's own name, a link) are found here, on the worker, where the disk may be asked.
#[derive(Clone, Default)]
pub(super) struct Landed(Arc<Mutex<HashMap<PathBuf, Destination>>>);

type Destination = Arc<Mutex<u64>>;

impl Landed {
    fn destination(&self, path: &Path) -> Destination {
        let real = real_path(path);
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(real)
            .or_default()
            .clone()
    }

    pub(super) fn save(
        &self,
        ticket: u64,
        path: &Path,
        file: &patiocnc_core::ProjectFile,
    ) -> Result<(), String> {
        self.save_with(ticket, path, file, || {})
    }

    /// Prepare the temporary file independently. Hold only this destination's lock from the
    /// ticket check through replacement, so another spelling of the path cannot overtake us.
    fn save_with(
        &self,
        ticket: u64,
        path: &Path,
        file: &patiocnc_core::ProjectFile,
        replacing: impl FnOnce(),
    ) -> Result<(), String> {
        let destination = self.destination(path);
        let mut committing = None;
        patiocnc_core::persistence::save_to_checked(path, file, || {
            let last = destination.lock().unwrap_or_else(|e| e.into_inner());
            if *last > ticket {
                return false;
            }
            committing = Some(last);
            replacing();
            true
        })?;
        // A failed replacement leaves the previous successful ticket in force.
        if let Some(mut last) = committing {
            *last = ticket;
        }
        Ok(())
    }
}

/// The path as the disk has it, also for a file that is not there yet. What the disk cannot tell stays as it is written.
fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        let folder = path.parent().and_then(|d| std::fs::canonicalize(d).ok());
        match (folder, path.file_name()) {
            (Some(folder), Some(name)) => folder.join(name),
            _ => path.to_path_buf(),
        }
    })
}

/// Whether two paths name the same file, as far as that can be told without asking the disk.
fn same_file(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let (a, b) = (full(a), full(b));
    a == b || (cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(&b))
}

impl App {
    /// Reads or writes `path` with `work` on a worker thread, then runs what it returns with the app. `work` may block.
    pub fn file_work(
        &mut self,
        path: &Path,
        access: Access,
        work: impl FnOnce() -> Done + Send + 'static,
    ) {
        if self.ui.file_work.inline {
            work()(self);
            return;
        }
        let files = &mut self.ui.file_work;
        let busy = |t: &Task| t.access == Access::Write && same_file(&t.path, path);
        if files.running.iter().any(busy) || files.waiting.iter().any(|w| same_file(&w.0, path)) {
            // a newer text for the same file replaces one that has not been started; what is read is what was written before it
            files.waiting.retain(|w| {
                access == Access::Read || w.1 == Access::Read || !same_file(&w.0, path)
            });
            files
                .waiting
                .push((path.to_path_buf(), access, Box::new(work)));
            return;
        }
        self.start_file_work(path.to_path_buf(), access, Box::new(work));
    }

    fn start_file_work(&mut self, path: PathBuf, access: Access, work: Work) {
        self.ui.file_work.running.push(Task {
            path,
            access,
            started: Instant::now(),
            job: crate::jobs::Job::spawn(&self.ctx, "file-work", work),
        });
    }

    /// Called every frame: applies what has been read or written, and starts the writes that waited for it.
    pub fn poll_file_work(&mut self) {
        let mut i = 0;
        while i < self.ui.file_work.running.len() {
            let done: Done = match self.ui.file_work.running[i].job.poll() {
                crate::jobs::Poll::Running => {
                    i += 1;
                    continue;
                }
                crate::jobs::Poll::Ready(done) => done,
                crate::jobs::Poll::Lost => {
                    let task = &self.ui.file_work.running[i];
                    let path = task.path.display().to_string();
                    let to = self.ui.file_work.saving_to();
                    let save = task.access == Access::Write
                        && to.is_some_and(|to| same_file(Path::new(to), &task.path));
                    Box::new(move |a: &mut App| {
                        if save {
                            a.ui.file_work.saving = None;
                            a.ui.after_save = None;
                        }
                        a.say(
                            Level::Error,
                            tr_f(
                                "Reading or writing {path} stopped without an answer.",
                                &[("path", &path)],
                            ),
                        );
                    })
                }
            };
            let task = self.ui.file_work.running.remove(i);
            done(self);
            let files = &mut self.ui.file_work;
            let next = |w: &(PathBuf, Access, Work)| same_file(&w.0, &task.path);
            let busy = |t: &Task| t.access == Access::Write && same_file(&t.path, &task.path);
            let busy = files.running.iter().any(busy);
            if let Some(n) = files.waiting.iter().position(next).filter(|_| !busy) {
                let (path, access, work) = files.waiting.remove(n);
                self.start_file_work(path, access, work);
            }
        }
        if self.ui.file_work.quitting && !self.writing_files() {
            self.ui.file_work.quitting = false;
            self.request(Action::Quit);
        }
    }

    pub(super) fn writing_files(&self) -> bool {
        // The drawing and sheet workers write before returning their dialog result.
        // Keep the window alive until that result (including any error) is applied.
        self.ui.file_work.writing()
            || self.tp.export.export_job.is_some()
            || self
                .ui
                .dlg
                .as_ref()
                .is_some_and(|d| matches!(d.kind, DlgKind::ExportDrawing | DlgKind::SetupSheet))
    }

    /// Quitting is asked for: whether it waits for a file that is being written. Asked a second time, it does not.
    pub(super) fn quit_waits(&mut self) -> bool {
        let waits = self.writing_files() && !self.ui.file_work.quitting;
        self.ui.file_work.quitting = waits;
        waits
    }

    /// Quitting now loses nothing: no unsaved changes, no line being drawn, no file being written and no question open.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn nothing_to_lose(&self) -> bool {
        !self.doc.dirty()
            && self.canvas.pen.is_empty()
            && self.canvas.poly.is_empty()
            && self.canvas.part_edit.is_none()
            && self.ui.pending.is_none()
            && self.ui.after_save.is_none()
            && !self.writing_files()
            && self.ui.file_work.idle()
    }

    /// The window is asked to close: whether it has to stay open for now, because a file is still being written (it closes by itself
    /// after that) or the project has unsaved changes (it asks). Closing it a second time does not wait for the file.
    pub fn hold_close(&mut self) -> bool {
        if self.ui.quit_ok {
            return false;
        }
        crate::canvas::finish_line(self);
        if self.writing_files() && !self.ui.file_work.quitting {
            self.ui.file_work.quitting = true;
            return true;
        }
        if self.doc.dirty() {
            self.ui.file_work.quitting = false;
            self.ui.pending = Some(Action::Quit);
            return true;
        }
        false
    }

    /// Says which file the app is waiting for, once it takes longer than a disk should.
    pub fn file_work_card(&self, ctx: &egui::Context) {
        let work = &self.ui.file_work;
        let Some(task) = work.running.iter().min_by_key(|t| t.started) else {
            return;
        };
        if let Some(rest) = PATIENCE.checked_sub(task.started.elapsed()) {
            ctx.request_repaint_after(rest);
            return;
        }
        let file = task.path.file_name().unwrap_or(task.path.as_os_str());
        let file = [("file", &file.to_string_lossy() as &dyn std::fmt::Display)];
        egui::Window::new("File work")
            .frame(crate::csd::dialog_frame(ctx))
            .title_bar(false)
            .collapsible(false)
            .movable(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0))
            .show(ctx, |ui| {
                ui.set_width(crate::csd::dialog_w(340.0));
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.strong(match task.access {
                        Access::Read => tr_f("Opening {file}…", &file),
                        Access::Write => tr_f("Saving {file}…", &file),
                    });
                });
                ui.add_space(4.0);
                ui.label(if work.quitting {
                    tr("PatioCNC closes when the file is written. Close it again to not wait for it.")
                } else {
                    tr("The disk or network folder is slow to answer. You can keep working.")
                });
            });
    }
}

#[cfg(test)]
mod tests;
