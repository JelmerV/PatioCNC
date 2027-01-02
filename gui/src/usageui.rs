//! Help → Usage data: what the usage recorder has written on this computer, line for line, newest first, and the two
//! things a person can do with it: save it as a bundle to send by hand, or delete it. Nothing here sends anything
//! ([plan](../../docs/plans/usage.md#it-stays-on-the-computer)).
use crate::app::App;
use crate::jobs::{Job, Poll};
use crate::usage::journal::{self, Listing};
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};

/// The window's state: open or not, the journal as last read (on a job) and a bundle being written.
#[derive(Default)]
pub struct State {
    pub open: bool,
    listing: Option<Listing>,
    reading: Option<Job<Listing>>,
    saving: Option<Job<Result<std::path::PathBuf, String>>>,
    confirm_delete: bool,
}

impl State {
    /// Opens the window and reads the journal on a job.
    pub fn open(&mut self, ctx: &egui::Context) {
        self.open = true;
        self.confirm_delete = false;
        self.refresh(ctx);
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let Some(dir) = crate::toolmgr::config_dir().map(|c| journal::folder(&c)) else {
            self.listing = Some(Listing::default());
            return;
        };
        self.reading = Some(Job::spawn(ctx, "usage-read", move || {
            journal::listing(&dir)
        }));
    }

    /// Writes the bundle to `dest` on a job; the window says how it went.
    pub fn save_bundle(&mut self, ctx: &egui::Context, mut dest: std::path::PathBuf) {
        if dest.extension().is_none() {
            dest.set_extension(patiocnc_core::usage::bundle::EXTENSION);
        }
        let Some(config) = crate::toolmgr::config_dir() else {
            return;
        };
        self.saving = Some(Job::spawn(ctx, "usage-bundle", move || {
            journal::save_bundle(&config, &dest)
                .map(|()| dest)
                .map_err(|e| e.to_string())
        }));
    }
}

impl App {
    /// The file dialog for *Save bundle…*.
    fn usage_bundle_dialog(&mut self) {
        let dir = self.setup_dir();
        let name = format!("patiocnc-usage-{}.zip", journal::today());
        self.spawn_dialog(crate::app::DlgKind::UsageBundle, move || {
            let mut d = rfd::FileDialog::new()
                .add_filter(
                    tr("Usage bundle"),
                    &[patiocnc_core::usage::bundle::EXTENSION],
                )
                .set_file_name(name);
            if let Some(dir) = dir.find() {
                d = d.set_directory(dir);
            }
            d.save_file()
        });
    }
}

/// A size in bytes as a person reads it.
fn size_text(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
    } else if bytes >= 1 << 10 {
        format!("{:.0} kB", bytes as f64 / (1u64 << 10) as f64)
    } else {
        format!("{bytes} B")
    }
}

/// Draws the window (and picks up its jobs while it is closed).
pub fn window(ctx: &egui::Context, app: &mut App) {
    let st = &mut app.ui.usage;
    if let Some(job) = &st.reading {
        match job.poll() {
            Poll::Ready(l) => {
                st.listing = Some(l);
                st.reading = None;
            }
            Poll::Lost => st.reading = None,
            Poll::Running => {}
        }
    }
    let saved = match &st.saving {
        Some(job) => match job.poll() {
            Poll::Ready(r) => Some(r),
            Poll::Lost => Some(Err(tr("the worker stopped").to_string())),
            Poll::Running => None,
        },
        None => None,
    };
    if let Some(r) = saved {
        st.saving = None;
        match r {
            Ok(p) => app.say(
                crate::app::Level::Info,
                tr_f(
                    "The usage bundle was saved as {path}. Send it to the maintainer to help fix a problem.",
                    &[("path", &p.display())],
                ),
            ),
            Err(e) => app.say(
                crate::app::Level::Error,
                tr_f("The usage bundle could not be saved ({e}).", &[("e", &e)]),
            ),
        }
    }
    if !app.ui.usage.open {
        return;
    }
    let mut close = false;
    let mut save = false;
    let mut delete = false;
    let mut refresh = false;
    let recording = crate::usage::is_on();
    egui::Window::new("Usage data").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Usage data", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        let w = crate::csd::dialog_w(640.0);
        ui.set_width(w);
        if crate::csd::dialog_header(ui, tr("Usage data"), true) { close = true; }
        ui.add(egui::Label::new(tr("PatioCNC records what you do in it and how long that takes, to help fix bugs and make it easier to use. It stays on this computer: PatioCNC never sends it. To help, save a bundle and send that file to the maintainer yourself.")).wrap());
        ui.add_space(4.0);
        ui.add(egui::Label::new(egui::RichText::new(tr("It holds no file names, folders, drawings, text or G-code: only the names of actions, tools and windows, which part of the window was clicked, and times and counts.")).weak()).wrap());
        ui.add_space(6.0);
        let st = &app.ui.usage;
        let status = if cfg!(debug_assertions) {
            tr("This is a development build: it records nothing.").to_string()
        } else if recording {
            tr("Recording is on. You can turn it off in Preferences.").to_string()
        } else {
            tr("Recording is off. You can turn it on in Preferences.").to_string()
        };
        ui.label(status);
        match &st.listing {
            Some(l) => {
                ui.weak(tr_f(
                    "Days: {days} · size: {size} · lines: {lines}",
                    &[("days", &l.days), ("size", &size_text(l.bytes)), ("lines", &l.total_lines)],
                ));
                ui.add_space(4.0);
                let row_h = ui.text_style_height(&egui::TextStyle::Monospace);
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(w - 16.0);
                    if l.lines.is_empty() {
                        ui.weak(tr("Nothing is recorded yet."));
                    } else {
                        egui::ScrollArea::both().max_height(300.0).auto_shrink([false, true]).show_rows(ui, row_h, l.lines.len(), |ui, rows| {
                            for line in &l.lines[rows] {
                                ui.add(egui::Label::new(egui::RichText::new(line).monospace()).extend());
                            }
                        });
                    }
                });
                if l.total_lines > l.lines.len() {
                    ui.weak(tr_f("The newest {n} lines are shown; the bundle holds them all.", &[("n", &l.lines.len())]));
                }
            }
            None => {
                ui.weak(tr("Reading…"));
            }
        }
        ui.add_space(8.0);
        let empty = st.listing.as_ref().is_some_and(|l| l.days == 0);
        let busy = st.saving.is_some();
        ui.horizontal(|ui| {
            let why_save = if busy { Some(tr("A bundle is being saved")) } else if empty { Some(tr("Nothing is recorded yet")) } else { None };
            if ui.add_enabled(why_save.is_none(), egui::Button::new(tr("Save bundle…"))).on_disabled_hover_text(why_save.unwrap_or_default())
                .on_hover_text(tr("Writes the recorded data, the version of PatioCNC and its crash reports (as they are in the config folder: each holds the error message) into one zip file, for you to send")).clicked() {
                save = true;
            }
            let why_delete = if empty { Some(tr("Nothing is recorded yet")) } else { None };
            if ui.add_enabled(why_delete.is_none(), egui::Button::new(tr("Delete…"))).on_disabled_hover_text(why_delete.unwrap_or_default()).clicked() {
                app.ui.usage.confirm_delete = true;
            }
            if ui.button(tr("Refresh")).clicked() {
                refresh = true;
            }
        });
        if app.ui.usage.confirm_delete {
            ui.add_space(6.0);
            ui.add(egui::Label::new(tr("Delete everything recorded on this computer? This cannot be undone. What is recorded from now on gets a new install id, so it cannot be joined to what was deleted.")).wrap());
            ui.horizontal(|ui| {
                if ui.button(tr("Delete")).clicked() {
                    delete = true;
                }
                if ui.button(tr("Cancel")).clicked() {
                    app.ui.usage.confirm_delete = false;
                }
            });
        }
    }));
    if close || crate::csd::escape(ctx) {
        app.ui.usage.open = false;
    }
    if save {
        app.usage_bundle_dialog();
    }
    if delete {
        app.ui.usage.confirm_delete = false;
        // while recording, the recorder deletes (after a write under way, before the next); otherwise nothing writes
        if !crate::usage::delete_journal() {
            if let Some(dir) = crate::toolmgr::config_dir().map(|c| journal::folder(&c)) {
                let _ = journal::delete_all(&dir);
            }
        }
        app.ui.usage.reading = None;
        app.ui.usage.listing = Some(Listing::default());
    }
    if refresh {
        app.ui.usage.refresh(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full journal (50 MB) is read on a job: no frame waits for it, and the window then shows its newest lines.
    #[test]
    fn a_50_mb_journal_opens_without_a_slow_frame() {
        let config = crate::toolmgr::config_dir().unwrap();
        let dir = journal::folder(&config);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let line = "{\"t\":1,\"e\":\"message\",\"level\":\"info\"}\n";
        let day = line.repeat(25_000_000 / line.len());
        for d in [17, 18] {
            let name = patiocnc_core::usage::Day::from_ymd(2026, 12, d)
                .unwrap()
                .file_name()
                .to_string();
            std::fs::write(dir.join(name), &day).unwrap();
        }
        let ctx = egui::Context::default();
        let mut a = App::new(None);
        // the first frame of the app saves its settings, and that waits until the disk has the 50 MB written above
        let _ = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| a.ui_frame(ui));
        let mut slowest = std::time::Duration::ZERO;
        let mut t = 0.0;
        a.ui.usage.open(&ctx);
        assert!(
            a.ui.usage.listing.is_none(),
            "opening the window does not read the journal on this thread"
        );
        let started = std::time::Instant::now();
        while a.ui.usage.listing.is_none() {
            assert!(
                started.elapsed().as_secs() < 60,
                "the journal was never read"
            );
            t += 0.05;
            let raw = egui::RawInput {
                time: Some(t),
                ..Default::default()
            };
            let f = std::time::Instant::now();
            let _ = crate::headless::run_ui(&ctx, raw, |ui| a.ui_frame(ui));
            slowest = slowest.max(f.elapsed());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let l = a.ui.usage.listing.clone().unwrap();
        assert_eq!(l.lines.len(), journal::SHOWN_LINES);
        assert_eq!(l.days, 2);
        // the window with its 2000 lines drawn
        let f = std::time::Instant::now();
        let _ = crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| a.ui_frame(ui));
        slowest = slowest.max(f.elapsed());
        // a generous bound for an unoptimised test build on a busy machine; reading 50 MB in a frame takes far longer
        assert!(slowest.as_millis() < 400, "a frame took {slowest:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes_read_as_a_person_would_say_them() {
        assert_eq!(super::size_text(512), "512 B");
        assert_eq!(super::size_text(4_096), "4 kB");
        assert_eq!(super::size_text(50 << 20), "50.0 MB");
    }
}
