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

/// Save during a slow Save as belongs to the new file: the one the project was opened from keeps its text.
#[test]
fn save_during_a_save_as_leaves_the_first_file_alone() {
    let mut a = app();
    let dir = temp("save-as");
    let (first, copy) = (dir.join("first.patio"), dir.join("copy.patio"));
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(first.to_str().unwrap());
    settle(&mut a);
    a.edit(None, |d| d.stock.w = 222.0);
    let disk = hang(&mut a, &copy);
    a.finish_dialog(DlgKind::SaveAs, copy.clone());
    a.edit(None, |d| d.stock.w = 333.0);
    a.save();
    drop(disk);
    settle(&mut a);
    assert_eq!((width(&first), width(&copy)), (111.0, 333.0));
    assert_eq!(a.doc.path(), copy.to_str().unwrap());
    assert!(!a.doc.dirty());
}

/// A project that opens while the one before it is still being saved neither takes that one's place nor its file name.
#[test]
fn a_project_that_opens_waits_for_a_save_started_meanwhile() {
    let mut a = app();
    let dir = temp("open-save");
    let (next, old) = (dir.join("next.patio"), dir.join("old.patio"));
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(next.to_str().unwrap());
    settle(&mut a);
    a.new_project();
    a.edit(None, |d| d.stock.w = 222.0);
    // Discard, then a change of mind while the other file is read
    a.perform(Action::Open(next.display().to_string()));
    let disk = hang(&mut a, &old);
    a.write_project(old.to_str().unwrap());
    let t = Instant::now();
    while a
        .ui
        .file_work
        .running
        .iter()
        .any(|t| t.access == Access::Read)
    {
        assert!(t.elapsed() < Duration::from_secs(60));
        a.poll_file_work();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(a.doc.data().stock.w, 222.0, "it is not saved yet");
    drop(disk);
    settle(&mut a);
    assert_eq!((width(&next), width(&old)), (111.0, 222.0));
    assert_eq!(a.doc.data().stock.w, 111.0);
    assert_eq!(a.doc.path(), next.to_str().unwrap());
}

/// One file under two spellings is one file: saves to it wait for each other, and the older text never lands last.
#[test]
fn a_file_by_another_name_is_the_same_file() {
    let full = std::env::current_dir().unwrap().join("job.patio");
    assert!(same_file(Path::new("job.patio"), &full));
    assert!(!same_file(Path::new("other.patio"), &full));
    let upper = PathBuf::from(full.to_str().unwrap().to_uppercase());
    assert_eq!(same_file(&upper, &full), cfg!(windows));
}

/// File > Quit waits for the files that are being written, as the window's close button does.
#[test]
fn quitting_from_the_menu_waits_for_the_file() {
    let mut a = app();
    let disk = hang(&mut a, &temp("quit").join("job.nc"));
    a.request(Action::Quit);
    assert!(!a.ui.want_quit && !a.ui.quit_ok);
    drop(disk);
    settle(&mut a);
    assert!(a.ui.want_quit);
}

/// The Part editor can be opened while a save runs; what is changed in it is not in the file.
#[test]
fn a_part_edited_during_a_save_stays_unsaved() {
    let mut a = app();
    let path = temp("part").join("job.patio");
    let text = include_str!("../../../../tests/data/parts.project.json");
    a.doc
        .replace(patiocnc_core::load_project(text).unwrap(), String::new());
    let inst = a.doc.data().instances[0].id;
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    a.enter_part_edit(inst);
    assert!(a.part_editing());
    a.edit(None, |d| {
        let l = d.loops[0].id;
        d.loops.retain(|x| x.id != l);
    });
    drop(disk);
    settle(&mut a);
    a.finish_part_edit();
    assert!(a.doc.dirty(), "the part's change is not in the file");
    assert_eq!(a.doc.path(), path.to_str().unwrap());
    // and a session without a change
    a.save();
    settle(&mut a);
    assert!(!a.doc.dirty());
}

/// Opened and closed without a change during a save, the Part editor leaves the project saved, under its new name.
#[test]
fn a_part_only_looked_at_during_a_save_is_saved() {
    let mut a = app();
    let path = temp("part-look").join("job.patio");
    let text = include_str!("../../../../tests/data/parts.project.json");
    a.doc
        .replace(patiocnc_core::load_project(text).unwrap(), String::new());
    let inst = a.doc.data().instances[0].id;
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    a.enter_part_edit(inst);
    drop(disk);
    settle(&mut a);
    assert!(!a.doc.dirty());
    a.finish_part_edit();
    assert!(!a.doc.dirty());
    assert_eq!(a.doc.path(), path.to_str().unwrap());
}
