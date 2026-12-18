//! Panic hook and startup crash banner.
//!
//! Any panic writes `crash-<time>.txt` to the config folder (version, OS, thread, message,
//! location, and backtrace), then delegates to the previous panic hook. When the panic happened
//! on the main (UI) thread, a marker records the report name so the next start shows a banner
//! with an *Open folder* button.
use crate::app::Level;
use eframe::egui;
use patiocnc_core::i18n::{tr, tr_f};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MARKER: &str = "last-crash.txt";
static REPORT_SEQ: AtomicU64 = AtomicU64::new(0);

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Formats a plain-text crash report with all fields needed for a bug report.
pub fn format_report(thread: &str, main: bool, msg: &str, place: &str, backtrace: &str) -> String {
    let role = if main {
        " (main/UI thread)"
    } else {
        " (worker thread)"
    };
    format!(
        "PatioCNC crash report\n\
         Version: {}\n\
         OS: {} ({})\n\
         Timestamp (UTC unix): {}\n\
         Thread: {}{}\n\
         Location: {}\n\
         Message: {}\n\n\
         Backtrace:\n{}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        unix_secs(),
        thread,
        role,
        place,
        msg,
        backtrace,
    )
}

/// Writes `crash-<time>.txt` into `dir` and, for a main-thread panic, marks it for the next start.
pub fn record_panic(
    dir: &Path,
    thread: &str,
    main: bool,
    msg: &str,
    place: &str,
    backtrace: &str,
) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(dir);
    let seq = REPORT_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = if seq == 0 {
        format!("crash-{}-{}.txt", unix_secs(), std::process::id())
    } else {
        format!("crash-{}-{}-{seq}.txt", unix_secs(), std::process::id())
    };
    let path = dir.join(&name);
    let body = format_report(thread, main, msg, place, backtrace);
    patiocnc_core::persist::write_atomic(&path, body.as_bytes()).ok()?;
    if main {
        let _ = patiocnc_core::persist::write_atomic(&dir.join(MARKER), name.as_bytes());
    }
    Some(path)
}

/// Where panic reports are written, captured by [`install_hook`] so that failures outside a panic (a worker
/// thread the OS refused to start) land in the same folder.
static REPORT_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Records that a background worker thread could not be started. The job then reports [`crate::jobs::Poll::Lost`],
/// which the UI shows as an internal error; without this the reason would be lost, indistinguishable from a panic.
pub fn record_worker_start_failure(name: &str, err: &std::io::Error) {
    if let Some(dir) = REPORT_DIR.get() {
        let _ = record_worker_start_failure_in(dir, name, err);
    }
    eprintln!("PatioCNC: could not start the \"{name}\" worker thread: {err}");
}

/// The testable half of [`record_worker_start_failure`]: writes the report into `dir` and leaves no startup marker
/// behind, so a refused worker never shows the "crashed on the previous run" banner.
pub(crate) fn record_worker_start_failure_in(
    dir: &Path,
    name: &str,
    err: &std::io::Error,
) -> Option<PathBuf> {
    record_panic(
        dir,
        name,
        false,
        &format!("could not start the \"{name}\" worker thread: {err}"),
        "jobs::Job::spawn",
        "",
    )
}

/// Installs the panic hook once at startup. Always invokes the previous hook afterwards.
pub fn install_hook(config_dir: Option<PathBuf>) {
    if let Some(dir) = &config_dir {
        let _ = REPORT_DIR.set(dir.clone());
    }
    let main_thread = std::thread::current().id();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(dir) = &config_dir {
            let cur = std::thread::current();
            let thread = cur.name().unwrap_or("unnamed");
            let main = cur.id() == main_thread;
            let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "panic".to_string()
            };
            let place = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".into());
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let _ = record_panic(dir, thread, main, &msg, &place, &bt);
        }
        // after the crash report, so a fault in the journal's write cannot cost it: the usage journal keeps that it
        // crashed and where in the code (`src/…` only), never the message
        if let Some(l) = info.location() {
            crate::usage::crash(
                std::thread::current().id() == main_thread,
                patiocnc_core::usage::Code::source_location(l.file()),
                l.line(),
            );
        }
        prev(info);
    }));
}

/// Returns the unread main-thread crash report in `dir`, if any.
pub fn pending_report(dir: &Path) -> Option<PathBuf> {
    let name = std::fs::read_to_string(dir.join(MARKER)).ok()?;
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return None;
    }
    let report = dir.join(name);
    report.is_file().then_some(report)
}

/// Clears the startup crash banner marker (keeping the `crash-*.txt` file in the folder).
pub fn dismiss(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(MARKER));
}

/// Dismissible banner shown after a main-thread panic on the previous run.
pub fn bar(ui: &mut egui::Ui, crash_report: &mut Option<PathBuf>, dark: bool) {
    let Some(report) = crash_report.clone() else {
        return;
    };
    let file = report
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "crash.txt".into());
    let col = crate::msg::colour(Level::Warning, dark);
    let mut open_folder = false;
    let mut close = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if crate::icons::small_icon_button(ui, crate::icons::Icon::Close, true, tr("Dismiss")).clicked() {
            close = true;
        }
        if ui
            .button(tr("Open folder"))
            .on_hover_text(tr("Open the folder containing the crash report"))
            .clicked()
        {
            open_folder = true;
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(2.0);
            crate::msg::sign(ui, Level::Warning);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(tr_f(
                        "PatioCNC closed unexpectedly last time. A crash report ({file}) was saved.",
                        &[("file", &file)],
                    ))
                    .color(col),
                )
                .wrap(),
            );
        });
    });
    if open_folder {
        if let Some(dir) = report.parent() {
            let _ = std::fs::create_dir_all(dir);
            let _ = open::that_detached(dir);
        }
    }
    if close {
        if let Some(dir) = report.parent() {
            dismiss(dir);
        }
        *crash_report = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("patio-crash-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn main_thread_panic_creates_report_and_banner_marker_while_worker_does_not() {
        let dir = temp_dir("hook");
        assert!(pending_report(&dir).is_none());

        // Worker thread panic writes crash-*.txt but does not arm the startup banner.
        let worker_report =
            record_panic(&dir, "worker-1", false, "boom", "src/x.rs:10:5", "frame0").unwrap();
        assert!(worker_report.is_file());
        let text = std::fs::read_to_string(&worker_report).unwrap();
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
        assert!(text.contains(std::env::consts::OS));
        assert!(text.contains("worker-1"));
        assert!(text.contains("boom"));
        assert!(text.contains("src/x.rs:10:5"));
        assert!(text.contains("frame0"));
        assert!(pending_report(&dir).is_none());

        // Main thread panic arms the startup banner; dismissing clears the marker but keeps the file.
        let main_report =
            record_panic(&dir, "main", true, "ui crash", "gui/src/main.rs:42:1", "bt").unwrap();
        assert_eq!(pending_report(&dir), Some(main_report.clone()));
        dismiss(&dir);
        assert!(pending_report(&dir).is_none());
        assert!(
            main_report.is_file(),
            "crash report stays in the folder after dismiss"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crash_banner_draws_with_open_folder_button() {
        let mut app = crate::app::App::new(None);
        app.ui.crash_report = Some(PathBuf::from("/tmp/crash-12345.txt"));
        let ctx = egui::Context::default();
        let out = crate::headless::run_ui(
            &ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| app.ui_frame(ui),
        );
        let mut texts = Vec::new();
        fn walk(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for x in v {
                        walk(x, out);
                    }
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|t| t.contains("crash-12345.txt")),
            "{texts:?}"
        );
        assert!(texts.iter().any(|t| t == "Open folder"), "{texts:?}");
    }
}
