//! Finder, the Dock and startup arguments feed the same single-document queue.
//! Keep events received before the first window. Never hold a lock across UI work.
use crate::app::{Action, App};
use std::collections::VecDeque;

#[derive(Default)]
struct Inbox {
    paths: VecDeque<String>,
    quit: bool,
}

impl Inbox {
    fn open(&mut self, path: String) {
        if !path.is_empty() && !self.paths.contains(&path) {
            self.paths.push_back(path);
        }
    }

    fn next(&mut self, app: &App) -> Option<Action> {
        let ui = &app.ui;
        if ui.pending.is_some() || ui.want_quit || ui.quit_ok {
            // already asking: a second Quit must not come back after Cancel
            self.quit = false;
            return None;
        }
        if ui.after_save.is_some() || ui.dlg.is_some() {
            return None;
        }
        if std::mem::take(&mut self.quit) {
            self.paths.clear();
            return Some(Action::Quit);
        }
        if ui.setup.busy() || ui.recovery.prompt() || !ui.file_work.idle() {
            return None;
        }
        self.paths.pop_front().map(Action::Open)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use std::ffi::{c_char, CStr};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
        paths: VecDeque::new(),
        quit: false,
    });
    static WINDOW: OnceLock<egui::Context> = OnceLock::new();
    /// Nothing would be lost by quitting now, as of the last frame.
    static CLEAN: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" {
        fn patio_observe_launch();
    }

    pub fn install() {
        // Called once from main, before AppKit starts dispatching launch events.
        unsafe { patio_observe_launch() }
    }

    fn wake() {
        if let Some(ctx) = WINDOW.get() {
            ctx.request_repaint();
        }
    }

    #[no_mangle]
    unsafe extern "C" fn patio_open(path: *const c_char) {
        // finder.m supplies a non-null NSString UTF8String valid for this call.
        let path = unsafe { CStr::from_ptr(path) }
            .to_string_lossy()
            .into_owned();
        INBOX.lock().unwrap_or_else(|e| e.into_inner()).open(path);
        wake();
    }

    /// Whether the app may quit at once. If not, the next frame asks.
    #[no_mangle]
    extern "C" fn patio_quit() -> bool {
        if CLEAN.load(Ordering::Relaxed) {
            return true;
        }
        INBOX.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
        wake();
        false
    }

    pub fn attach(ctx: &egui::Context) {
        let _ = WINDOW.set(ctx.clone());
    }

    /// The file the app is started with: named on the command line, or opened in Finder.
    pub fn launch_file(argument: Option<String>) -> Option<String> {
        argument.or_else(|| {
            let mut queue = INBOX.lock().unwrap_or_else(|e| e.into_inner());
            queue.paths.pop_front()
        })
    }

    /// At the end of a frame, with its edits in the project: a Quit may come before the next one.
    pub fn end_frame(app: &App) {
        CLEAN.store(app.nothing_to_lose(), Ordering::Relaxed);
    }

    pub fn next_action(app: &App, dropped: Option<String>) -> Option<Action> {
        let mut queue = INBOX.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = dropped {
            queue.open(path);
        }
        queue.next(app)
    }
}

#[cfg(target_os = "macos")]
pub use native::*;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_setup_and_unsaved_prompt_and_coalesces_only_pending_paths() {
        let mut app = App::new(None);
        let mut q = Inbox::default();
        let path = "A shelf ü.patio";
        app.ui.setup.open = true;
        q.open(path.into());
        q.open(path.into());
        assert!(q.next(&app).is_none());
        app.ui.setup.open = false;
        app.ui.pending = Some(Action::New);
        assert!(q.next(&app).is_none());
        app.ui.pending = None;
        assert!(matches!(q.next(&app), Some(Action::Open(p)) if p == path));
        assert!(q.next(&app).is_none());
        q.open(path.into());
        assert!(matches!(q.next(&app), Some(Action::Open(p)) if p == path));
        q.quit = true;
        assert!(matches!(q.next(&app), Some(Action::Quit)));
        assert!(q.next(&app).is_none());
    }

    #[test]
    fn a_second_quit_does_not_return_after_cancel() {
        let mut app = App::new(None);
        let mut q = Inbox {
            quit: true,
            ..Default::default()
        };
        app.ui.pending = Some(Action::Quit);
        assert!(q.next(&app).is_none());
        app.ui.pending = None;
        assert!(q.next(&app).is_none());
    }

    #[test]
    fn a_file_from_finder_opens_over_the_welcome_but_not_over_the_assistant() {
        let mut app = App::new(None);
        let mut q = Inbox::default();
        q.open("a.patio".into());
        app.ui.setup.start(true);
        assert!(q.next(&app).is_none());
        app.ui.setup.welcome(true);
        assert!(matches!(q.next(&app), Some(Action::Open(_))));
    }

    #[test]
    fn only_a_saved_project_may_quit_without_a_frame() {
        let mut app = App::new(None);
        assert!(app.nothing_to_lose());
        app.doc.mark_dirty();
        assert!(!app.nothing_to_lose());
        app.doc.clear_dirty();
        app.ui.pending = Some(Action::New);
        assert!(!app.nothing_to_lose());
    }
}
