//! A disk that does not answer: a write held by a channel, and on Unix a named pipe nobody has written to.
use super::*;
use std::sync::mpsc::{channel, Sender};

fn app() -> App {
    let mut a = App::new(None);
    a.ui.file_work.inline = false;
    a
}

fn temp(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("patiocnc-file-work-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A write to `path` that lasts until the sender is dropped, so a save to the same path has to wait for it.
fn hang(a: &mut App, path: &Path) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    a.file_work(path, Access::Write, move || {
        let _ = rx.recv();
        Box::new(|_| {})
    });
    tx
}

fn settle(a: &mut App) {
    let t = Instant::now();
    while !a.ui.file_work.running.is_empty() {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "the work never ended"
        );
        a.poll_file_work();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn width(path: &Path) -> f64 {
    let text = std::fs::read_to_string(path).unwrap();
    patiocnc_core::load_project_with_report(&text)
        .unwrap()
        .0
        .data
        .stock
        .w
}

#[test]
fn editing_goes_on_while_a_save_waits_and_only_what_was_saved_counts_as_saved() {
    let mut a = app();
    let path = temp("edit").join("job.patio");
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 111.0);
    a.finish_dialog(DlgKind::SaveAs, path.clone());
    a.poll_file_work();
    assert!(a.ui.file_work.saving() && a.doc.dirty() && !path.exists());
    a.edit(None, |d| d.stock.w = 222.0);
    drop(disk);
    settle(&mut a);
    assert_eq!(width(&path), 111.0);
    assert!(a.doc.dirty(), "the later edit is not in the file");
    assert_eq!(a.doc.saved_data().unwrap().stock.w, 111.0);
    a.save();
    settle(&mut a);
    assert!(!a.doc.dirty());
    assert_eq!(width(&path), 222.0);
}

#[test]
fn saves_to_one_file_land_in_order() {
    let mut a = app();
    let path = temp("order").join("job.patio");
    let disk = hang(&mut a, &path);
    for w in [111.0, 222.0, 333.0] {
        a.edit(None, |d| d.stock.w = w);
        a.write_project(path.to_str().unwrap());
    }
    drop(disk);
    settle(&mut a);
    assert_eq!(width(&path), 333.0);
    assert!(!a.doc.dirty() && !a.ui.file_work.saving());
}

#[test]
fn saving_somewhere_else_does_not_wait_for_the_disk_that_hangs() {
    let mut a = app();
    let dir = temp("elsewhere");
    let (gone, here) = (dir.join("gone.patio"), dir.join("here.patio"));
    let disk = hang(&mut a, &gone);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(gone.to_str().unwrap());
    a.write_project(here.to_str().unwrap());
    let t = Instant::now();
    while a.ui.file_work.saving() {
        assert!(t.elapsed() < Duration::from_secs(60));
        a.poll_file_work();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!a.doc.dirty());
    drop(disk);
    settle(&mut a);
    assert_eq!(
        a.doc.path(),
        here.to_str().unwrap(),
        "the late answer of the old save changes nothing"
    );
}

#[test]
fn a_new_project_waits_for_the_save_of_this_one() {
    let mut a = app();
    let path = temp("new").join("job.patio");
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    a.request(Action::New);
    assert!(a.ui.pending.is_none() && a.doc.data().stock.w == 111.0);
    drop(disk);
    settle(&mut a);
    assert_eq!(width(&path), 111.0);
    assert!(a.doc.path().is_empty() && !a.doc.dirty());
}

#[test]
fn a_failed_save_keeps_the_changes_and_does_not_go_on() {
    let mut a = app();
    a.edit(None, |d| d.stock.w = 111.0);
    let path = temp("failed").join("missing").join("job.patio");
    a.ui.after_save = Some(Action::New);
    a.write_project(path.to_str().unwrap());
    settle(&mut a);
    assert!(a.doc.dirty() && a.doc.data().stock.w == 111.0);
    assert!(a.ui.error.is_some() && a.ui.after_save.is_none());
}

#[test]
fn closing_the_window_waits_for_the_file_once() {
    let mut a = app();
    let path = temp("close").join("job.patio");
    let disk = hang(&mut a, &path);
    assert!(a.hold_close(), "a file is being written");
    assert!(!a.hold_close(), "closed again: it does not wait");
    drop(disk);
    settle(&mut a);
    assert!(a.ui.want_quit && !a.hold_close());
}

/// Every read a person starts goes to a worker: opening any of these used to hold the window until the disk answered.
#[cfg(unix)]
#[test]
fn a_file_that_does_not_answer_never_holds_the_window() {
    let mut a = app();
    let pipe = temp("pipe").join("job.patio");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    let path = pipe.display().to_string();
    // on the UI thread each of these would wait for ever here
    a.import_file(&path);
    a.import_bitmap(&path);
    a.import_model(&path);
    a.read_mach_import(pipe.clone());
    a.read_setup_import(pipe.clone());
    a.finish_lib_import(pipe.clone());
    a.request(Action::Open(path.clone()));
    a.poll_file_work();
    assert_eq!(a.ui.file_work.running.len(), 7);
    assert!(a.doc.path().is_empty());
    assert!(!a.hold_close(), "a read does not keep the window open");
    // somebody writes to the pipe, and closes it: every reader gets an answer
    // (on a thread of its own: it waits for a reader, and at the end there is none)
    std::thread::spawn(
        move || {
            while std::fs::write(&pipe, "not a file any of them knows").is_ok() {}
        },
    );
    settle(&mut a);
    assert!(a.ui.error.is_some());
}

#[test]
fn a_project_edited_while_another_opens_asks_first() {
    let mut a = app();
    let path = temp("open").join("job.patio");
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    settle(&mut a);
    a.new_project();
    a.request(Action::Open(path.display().to_string()));
    a.edit(None, |d| d.stock.w = 222.0);
    settle(&mut a);
    assert!(matches!(a.ui.pending, Some(Action::Open(_))));
    assert_eq!(a.doc.data().stock.w, 222.0);
    // Discard
    let action = a.ui.pending.take().unwrap();
    a.perform(action);
    settle(&mut a);
    assert_eq!(a.doc.data().stock.w, 111.0);
}

#[test]
fn the_card_names_the_file_after_a_moment() {
    let mut a = app();
    let disk = hang(&mut a, Path::new("/net/share/job.patio"));
    let ctx = egui::Context::default();
    let shown = |a: &App| {
        let frame = || {
            crate::headless::run_ui(&ctx, egui::RawInput::default(), |ui| {
                a.file_work_card(ui.ctx());
            })
        };
        // a window is measured in its first frame and drawn in the next
        frame();
        !frame().shapes.is_empty()
    };
    assert!(!shown(&a), "a quick disk shows nothing");
    a.ui.file_work.running[0].started -= PATIENCE;
    assert!(shown(&a));
    drop(disk);
}
