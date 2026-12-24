//! The recent projects the File menu lists: the remembered paths without the files that are gone.
//!
//! Whether a file is there is looked up on a worker thread, once each time the menu opens. A project on a network share or drive
//! that does not answer takes many seconds to look up, and the menu is drawn again every frame.
use eframe::egui;
use std::path::Path;

/// The paths a worker found to be missing.
type Missing = Vec<String>;

#[derive(Default)]
pub struct RecentFiles {
    /// The files that were gone at the last look; a file not looked up yet is listed.
    missing: Missing,
    job: Option<crate::jobs::Job<Missing>>,
    /// The frame the menu was last drawn in: a gap means it was opened again.
    drawn: Option<u64>,
}

impl RecentFiles {
    /// The paths to list this frame, never waiting for the disk. `is_file` runs on the worker.
    pub fn shown(
        &mut self,
        ctx: &egui::Context,
        recent: &[String],
        is_file: fn(&Path) -> bool,
    ) -> Vec<String> {
        let frame = ctx.cumulative_frame_nr();
        let opened = self.drawn.is_none_or(|f| frame.saturating_sub(f) > 1);
        self.drawn = Some(frame);
        if let Some(job) = &self.job {
            match job.poll() {
                crate::jobs::Poll::Ready(missing) => {
                    self.missing = missing;
                    self.job = None;
                }
                crate::jobs::Poll::Lost => self.job = None,
                crate::jobs::Poll::Running => {}
            }
        }
        // a look that still waits for a drive is not joined by a second one
        if opened && self.job.is_none() && !recent.is_empty() {
            let mut paths = recent.to_vec();
            let look = move || {
                paths.retain(|p| !is_file(Path::new(p)));
                paths
            };
            self.job = Some(crate::jobs::Job::spawn(ctx, "recent-files", look).routine());
        }
        recent
            .iter()
            .filter(|p| !self.missing.contains(p))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    /// Held by the test while the "drive" does not answer.
    static DRIVE: Mutex<()> = Mutex::new(());

    fn slow_drive(p: &Path) -> bool {
        drop(DRIVE.lock());
        !p.ends_with("gone.patio")
    }

    #[test]
    fn a_drive_that_does_not_answer_never_holds_the_menu() {
        let ctx = egui::Context::default();
        let recent = ["here.patio".to_string(), "gone.patio".to_string()];
        let mut files = RecentFiles::default();
        let busy: MutexGuard<()> = DRIVE.lock().unwrap();
        // on the UI thread the look would wait for ever here: this thread holds the lock
        assert_eq!(files.shown(&ctx, &recent, slow_drive), recent);
        assert_eq!(files.shown(&ctx, &recent, slow_drive), recent);
        drop(busy);
        files.job = files.job.take().map(crate::jobs::Job::finished);
        assert_eq!(files.shown(&ctx, &recent, slow_drive), ["here.patio"]);
        assert!(files.job.is_none(), "one look each time the menu opens");
    }
}
