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
        if ui.pending.is_some()
            || ui.after_save.is_some()
            || ui.dlg.is_some()
            || ui.want_quit
            || ui.quit_ok
        {
            return None;
        }
        if std::mem::take(&mut self.quit) {
            self.paths.clear();
            return Some(Action::Quit);
        }
        if ui.setup.open || ui.recovery.prompt() || !ui.file_work.idle() {
            return None;
        }
        self.paths.pop_front().map(Action::Open)
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use std::ffi::{c_char, CStr};
    use std::sync::{Mutex, OnceLock};

    static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
        paths: VecDeque::new(),
        quit: false,
    });
    static WINDOW: OnceLock<egui::Context> = OnceLock::new();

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

    #[no_mangle]
    extern "C" fn patio_quit() {
        INBOX.lock().unwrap_or_else(|e| e.into_inner()).quit = true;
        wake();
    }

    pub fn attach(ctx: &egui::Context, argument: Option<String>) {
        let _ = WINDOW.set(ctx.clone());
        if let Some(path) = argument {
            INBOX.lock().unwrap_or_else(|e| e.into_inner()).open(path);
        }
    }

    pub fn dispatch(app: &mut App, dropped: Option<String>) {
        let action = {
            let mut queue = INBOX.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(path) = dropped {
                queue.open(path);
            }
            queue.next(app)
        };
        if let Some(action) = action {
            if let Action::Open(path) = &action {
                if app.dispatch_import(path) {
                    return;
                }
            }
            app.request(action);
            app.ctx.request_repaint();
        }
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
}
