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
    // (counted before any is collected: the setup backup refuses a pipe at once)
    assert_eq!(a.ui.file_work.running.len(), 7);
    a.poll_file_work();
    assert!(a.doc.path().is_empty());
    assert!(!a.hold_close(), "a read does not keep the window open");
    // somebody writes to the pipe, and closes it: every reader gets an answer
    // (on a thread of its own: it waits for a reader, and at the end there is none)
    // (a write fails when its reader has gone: the next reader still waits)
    std::thread::spawn(move || loop {
        let _ = std::fs::write(&pipe, "not a file any of them knows");
    });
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

/// The window's close button too; Cancel in the question about unsaved changes takes that back, and the window stays open.
#[test]
fn cancel_takes_back_a_window_close_that_waits_for_the_file() {
    for cancel in [false, true] {
        let mut a = app();
        let disk = hang(&mut a, &temp("close").join("job.nc"));
        assert!(a.hold_close());
        if cancel {
            a.stay();
        }
        drop(disk);
        settle(&mut a);
        assert_eq!(a.ui.want_quit, !cancel);
        assert!(!a.hold_close(), "nothing is left to wait for");
    }
}

/// The group editor can be opened while a save runs; what is changed in it is not in the file.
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
    assert!(a.finish_part_edit());
    assert!(a.doc.dirty(), "the part's change is not in the file");
    assert_eq!(a.doc.path(), path.to_str().unwrap());
    // and a session without a change
    a.save();
    settle(&mut a);
    assert!(!a.doc.dirty());
}

/// Opened and closed without a change during a save, the group editor leaves the project saved, under its new name.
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
    assert!(a.finish_part_edit());
    assert!(!a.doc.dirty());
    assert_eq!(a.doc.path(), path.to_str().unwrap());
}

/// Runs until nothing is read any more; writes may still hang.
fn settle_reads(a: &mut App) {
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
}

/// The question for a file name on screen: what is sent answers it, dropping the sender cancels it.
fn ask_name(a: &mut App) -> Sender<PathBuf> {
    let (tx, rx) = channel::<PathBuf>();
    assert!(a.ui.dlg.is_none());
    // (`spawn_dialog` opens nothing in a test)
    a.ui.dlg = Some(super::super::Dlg {
        kind: DlgKind::SaveAs,
        job: crate::jobs::Job::spawn(&a.ctx, "file-dialog", move || Ok(rx.recv().ok())),
        project: a.ui.file_work.project(),
        spare: false,
    });
    tx
}

fn answer(a: &mut App, os: Sender<PathBuf>, path: &Path) {
    os.send(path.to_path_buf()).unwrap();
    let t = Instant::now();
    while a.ui.dlg.is_some() {
        assert!(t.elapsed() < Duration::from_secs(60));
        a.poll_dialog();
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A project that opens while a name is asked for the one on screen waits: the answer names the project the question was about.
#[test]
fn a_file_name_goes_to_the_project_it_was_asked_for() {
    let mut a = app();
    let dir = temp("name");
    let (next, mine) = (dir.join("next.patio"), dir.join("mine.patio"));
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(next.to_str().unwrap());
    settle(&mut a);
    a.new_project();
    a.edit(None, |d| d.stock.w = 222.0);
    a.perform(Action::Open(next.display().to_string()));
    let os = ask_name(&mut a);
    settle_reads(&mut a);
    assert_eq!(a.doc.data().stock.w, 222.0, "it has no file yet");
    answer(&mut a, os, &mine);
    settle(&mut a);
    assert_eq!((width(&next), width(&mine)), (111.0, 222.0));
    assert_eq!(a.doc.path(), next.to_str().unwrap());
}

/// New waits for a save; a Save as asked for meanwhile is about the old project too.
#[test]
fn what_waits_for_a_save_waits_for_a_file_name_too() {
    let mut a = app();
    let dir = temp("name-new");
    let (path, copy) = (dir.join("job.patio"), dir.join("copy.patio"));
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    a.request(Action::New);
    let os = ask_name(&mut a);
    drop(disk);
    settle(&mut a);
    assert_eq!(a.doc.data().stock.w, 111.0);
    answer(&mut a, os, &copy);
    settle(&mut a);
    assert_eq!((width(&path), width(&copy)), (111.0, 111.0));
    assert!(a.doc.path().is_empty(), "then the new project");
    // New waits for the answer; asked again, it does not, and the answer is not about the next project
    let os = ask_name(&mut a);
    a.request(Action::New);
    assert!(matches!(a.ui.after_save, Some(Action::New)));
    a.request(Action::New);
    let left = dir.join("left.patio");
    answer(&mut a, os, &left);
    settle(&mut a);
    assert!(!left.exists() && a.ui.error.as_ref().unwrap().contains("not saved"));
}

/// A name asked for before the changes were given up for a slow project still names the project on screen.
#[test]
fn a_file_name_given_after_discard_still_saves() {
    let mut a = app();
    let dir = temp("name-discard");
    let (next, mine) = (dir.join("next.patio"), dir.join("mine.patio"));
    a.write_project(next.to_str().unwrap());
    settle(&mut a);
    a.new_project();
    a.edit(None, |d| d.stock.w = 222.0);
    let os = ask_name(&mut a);
    a.perform(Action::Open(next.display().to_string()));
    settle_reads(&mut a);
    assert_eq!(a.doc.data().stock.w, 222.0);
    answer(&mut a, os, &mine);
    settle(&mut a);
    assert_eq!(width(&mine), 222.0);
    assert_eq!(a.doc.path(), next.to_str().unwrap());
}

/// What was asked for last wins, and is not left behind for a project that opened since.
#[test]
fn new_asked_while_a_project_opens_wins() {
    let mut a = app();
    let dir = temp("new-wins");
    let (next, slow) = (dir.join("next.patio"), dir.join("slow.patio"));
    a.write_project(next.to_str().unwrap());
    settle(&mut a);
    let disk = hang(&mut a, &slow);
    a.write_project(slow.to_str().unwrap());
    a.perform(Action::Open(next.display().to_string()));
    a.request(Action::New);
    settle_reads(&mut a);
    drop(disk);
    settle(&mut a);
    assert!(a.doc.path().is_empty() && a.ui.after_save.is_none());
}

/// A second save starts after the first, also while the same file is being read by something that hangs.
#[test]
fn a_read_that_hangs_does_not_hold_the_next_save() {
    let mut a = app();
    let path = temp("read-hangs").join("job.patio");
    let (_reader, rx) = channel::<()>();
    a.file_work(&path, Access::Read, move || {
        let _ = rx.recv();
        Box::new(|_| {})
    });
    for w in [111.0, 222.0] {
        a.edit(None, |d| d.stock.w = w);
        a.write_project(path.to_str().unwrap());
    }
    let t = Instant::now();
    while a.ui.file_work.saving() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "it waits for the read"
        );
        a.poll_file_work();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(width(&path), 222.0);
}

/// An export that fails while the project is saved: the save neither wipes the message nor closes the window over it.
#[test]
fn a_save_does_not_wipe_the_error_of_another_file() {
    let mut a = app();
    let path = temp("two-files").join("job.patio");
    let disk = hang(&mut a, &path);
    a.write_project(path.to_str().unwrap());
    a.ui.after_save = Some(Action::Quit);
    a.say(Level::Error, "Export failed".into());
    drop(disk);
    settle(&mut a);
    assert!(path.exists() && !a.ui.want_quit);
    assert_eq!(a.ui.error.as_deref(), Some("Export failed"));
    a.save();
    settle(&mut a);
    assert!(a.ui.error.is_none(), "an older message goes, as before");
}

#[test]
fn the_ticket_check_and_replacement_are_one_step_per_file() {
    let landed = Landed::default();
    let dir = temp("overtaken");
    let path = dir.join("job.patio");
    let mut old = patiocnc_core::shapes::blank_project();
    old.data.stock.w = 111.0;
    let mut new = old.clone();
    new.data.stock.w = 222.0;
    let alias = dir.join(".").join("job.patio");
    let other = dir.join("other.patio");
    std::thread::scope(|scope| {
        landed
            .save_with(1, &path, &old, || {
                // At the last possible moment before replacement, only this file is locked.
                assert!(landed.destination(&alias).try_lock().is_err());
                landed.save(2, &other, &old).unwrap();
                scope.spawn(|| landed.save(3, &alias, &new).unwrap());
            })
            .unwrap();
    });
    assert_eq!(width(&path), 222.0);
    // A worker still preparing its temporary file when the newer save landed.
    landed.save(2, &path, &old).unwrap();
    assert_eq!(width(&path), 222.0);
    assert_eq!(width(&other), 111.0);
}

/// The group editor opened while a name is asked for: the file still holds the whole project.
#[test]
fn a_file_name_answered_in_the_part_editor_saves_the_whole_project() {
    let mut a = app();
    let path = temp("name-part").join("job.patio");
    let text = include_str!("../../../../tests/data/parts.project.json");
    a.doc
        .replace(patiocnc_core::load_project(text).unwrap(), String::new());
    let (inst, n) = (a.doc.data().instances[0].id, a.doc.data().instances.len());
    let os = ask_name(&mut a);
    a.enter_part_edit(inst);
    answer(&mut a, os, &path);
    settle(&mut a);
    let saved = patiocnc_core::load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.data.instances.len(), n);
    // and Discard with the editor open leaves for good
    a.enter_part_edit(inst);
    a.perform(Action::New);
    assert!(!a.part_editing() && a.doc.data().instances.is_empty());
}

/// Two names of one file that only the disk knows: the older save, held up by one of them, does not undo the newer one.
#[cfg(unix)]
#[test]
fn an_older_save_by_another_name_never_lands_last() {
    let mut a = app();
    let dir = temp("link");
    let (real, link) = (dir.join("real"), dir.join("link"));
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let (slow, fast) = (link.join("job.patio"), real.join("job.patio"));
    let disk = hang(&mut a, &slow);
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(slow.to_str().unwrap());
    a.edit(None, |d| d.stock.w = 222.0);
    a.write_project(fast.to_str().unwrap());
    let t = Instant::now();
    while a.ui.file_work.saving() {
        assert!(t.elapsed() < Duration::from_secs(60));
        a.poll_file_work();
    }
    assert!(!a.doc.dirty());
    drop(disk);
    settle(&mut a);
    assert_eq!(width(&fast), 222.0);
}

/// Closed during a write that then fails, the window stays: the message would be gone with it.
#[test]
fn a_failed_write_keeps_the_window_open() {
    let mut a = app();
    let dir = temp("fail-close");
    a.write_project(dir.join("job.patio").to_str().unwrap());
    settle(&mut a);
    assert!(!a.doc.dirty());
    let gone = dir.join("gone").join("copy.patio");
    let disk = hang(&mut a, &gone);
    a.write_project(gone.to_str().unwrap());
    assert!(a.hold_close());
    drop(disk);
    settle(&mut a);
    assert!(a.ui.error.is_some() && !a.ui.want_quit);
    assert!(!a.hold_close(), "closed again, it closes");
}

/// Open asked twice does not wait for a slow Save as. Until the other project is there, Save still belongs to the new file.
#[test]
fn a_project_that_does_not_open_leaves_the_save_alone() {
    let mut a = app();
    let dir = temp("open-fails");
    let (first, copy) = (dir.join("first.patio"), dir.join("copy.patio"));
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(first.to_str().unwrap());
    settle(&mut a);
    a.edit(None, |d| d.stock.w = 222.0);
    let disk = hang(&mut a, &copy);
    a.write_project(copy.to_str().unwrap());
    a.perform(Action::Open(
        dir.join("missing.patio").display().to_string(),
    ));
    settle_reads(&mut a);
    a.save();
    drop(disk);
    settle(&mut a);
    assert_eq!((width(&first), width(&copy)), (111.0, 222.0));
    assert_eq!(a.doc.path(), copy.to_str().unwrap());
    // one that does open takes its place without waiting
    let disk = hang(&mut a, &copy);
    a.write_project(copy.to_str().unwrap());
    a.perform(Action::Open(first.display().to_string()));
    settle_reads(&mut a);
    assert_eq!(a.doc.path(), first.to_str().unwrap());
    drop(disk);
    settle(&mut a);
    assert_eq!(a.doc.path(), first.to_str().unwrap());
}

/// A file is read after the save to it that is under way.
#[test]
fn a_file_being_written_is_read_afterwards() {
    let mut a = app();
    let path = temp("read-after").join("job.patio");
    a.edit(None, |d| d.stock.w = 111.0);
    a.write_project(path.to_str().unwrap());
    settle(&mut a);
    let disk = hang(&mut a, &path);
    a.edit(None, |d| d.stock.w = 222.0);
    a.write_project(path.to_str().unwrap());
    a.perform(Action::New);
    a.open(path.to_str().unwrap());
    assert!(a
        .ui
        .file_work
        .running
        .iter()
        .all(|t| t.access == Access::Write));
    drop(disk);
    settle(&mut a);
    assert_eq!(a.doc.data().stock.w, 222.0);
}

/// A drawing is placed in the project it was imported into, or not at all; a Part opened since does not get it.
#[test]
fn a_slow_import_stays_with_its_project() {
    let dir = temp("import");
    let svg = dir.join("square.svg");
    std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#).unwrap();
    let mut a = app();
    let disk = hang(&mut a, &svg);
    a.import_file(svg.to_str().unwrap());
    a.perform(Action::New);
    drop(disk);
    settle(&mut a);
    assert!(a.doc.data().loops.is_empty() && !a.doc.dirty());
    assert!(a.ui.error.as_ref().unwrap().contains("not imported"));
    let text = include_str!("../../../../tests/data/parts.project.json");
    a.doc
        .replace(patiocnc_core::load_project(text).unwrap(), String::new());
    let (inst, n) = (a.doc.data().instances[0].id, a.doc.data().loops.len());
    let disk = hang(&mut a, &svg);
    a.import_file(svg.to_str().unwrap());
    a.enter_part_edit(inst);
    drop(disk);
    settle(&mut a);
    assert!(!a.part_editing());
    assert_eq!(a.doc.data().loops.len(), n + 1);
}

/// A project named at the start does not wipe what the start had to say.
#[test]
fn the_messages_of_the_start_stay_when_a_file_opens() {
    let mut a = app();
    let path = temp("start").join("job.patio");
    a.write_project(path.to_str().unwrap());
    settle(&mut a);
    a.say(Level::Warning, "set aside".into());
    a.open_argument(path.to_str().unwrap());
    settle(&mut a);
    assert_eq!(a.doc.path(), path.to_str().unwrap());
    assert_eq!(a.ui.error.as_deref(), Some("set aside"));
}

/// A project with a group in a group, both selected by their ids: the outer and the inner.
fn nested() -> (
    App,
    patiocnc_core::ids::ObjectId,
    patiocnc_core::ids::ObjectId,
) {
    let mut a = app();
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        d.loops = (0..3)
            .map(|k| {
                let x = 20.0 + 30.0 * f64::from(k);
                patiocnc_core::shapes::new_rect([x, 20.0], [x + 20.0, 40.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
    });
    let ids: Vec<_> = a.doc.data().loops.iter().map(|l| l.id).collect();
    let mut group = |of: &[_]| {
        a.doc.set_selection(of.iter().copied().collect());
        a.group_selection();
        a.selected_instance().unwrap()
    };
    let inner = group(&ids[..2]);
    let outer = group(&[inner, ids[2]]);
    (a, outer, inner)
}

/// A save that ends with a group in a group open: the file name reaches every level, and an edit in any of them stays unsaved.
#[test]
fn a_save_that_ends_in_a_group_in_a_group_reaches_every_level() {
    for edited in [None, Some(1), Some(2)] {
        let (mut a, outer, inner) = nested();
        let path = temp(&format!("nested-{edited:?}")).join("job.patio");
        let disk = hang(&mut a, &path);
        a.write_project(path.to_str().unwrap());
        for (level, id) in [(1, outer), (2, inner)] {
            a.enter_part_edit(id);
            if edited == Some(level) {
                a.edit(None, |d| {
                    patiocnc_core::shapes::translate(&mut d.loops[0], 1.0, 0.0)
                });
            }
        }
        assert_eq!(a.open_groups().len(), 2);
        drop(disk);
        settle(&mut a);
        for open in (0..=2).rev() {
            assert_eq!(a.open_groups().len(), open);
            assert_eq!(a.doc.path(), path.to_str().unwrap(), "{edited:?} {open}");
            if edited.is_none() {
                assert!(!a.doc.dirty(), "{open}");
            }
            assert!(a.finish_part_edit());
        }
        assert_eq!(a.doc.dirty(), edited.is_some(), "{edited:?}");
        a.save();
        settle(&mut a);
        assert!(!a.doc.dirty());
        let text = std::fs::read_to_string(&path).unwrap();
        let file = patiocnc_core::load_project(&text).unwrap();
        assert!(file.data.parts == a.doc.data().parts);
    }
}

/// A drawing asked for in a group goes there, also when a group in it was opened since.
#[test]
fn a_slow_import_goes_to_the_group_it_was_asked_for() {
    let svg = temp("import-nested").join("square.svg");
    std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#).unwrap();
    let (mut a, outer, inner) = nested();
    a.enter_part_edit(outer);
    let n = a.doc.data().loops.len();
    let disk = hang(&mut a, &svg);
    a.import_file(svg.to_str().unwrap());
    a.enter_part_edit(inner);
    drop(disk);
    settle(&mut a);
    assert_eq!(a.open_groups().len(), 1);
    assert_eq!(a.doc.data().loops.len(), n + 1);
}

/// Save in the question before leaving, with another file dialog open: no save begins, and a later one does not leave.
#[test]
fn a_save_that_does_not_begin_leaves_nothing_waiting() {
    let mut a = app();
    let path = temp("no-save").join("job.patio");
    a.edit(None, |d| d.stock.w = 111.0);
    let (_os, rx) = channel::<PathBuf>();
    a.ui.dlg = Some(super::super::Dlg {
        kind: DlgKind::ExportGcode,
        job: crate::jobs::Job::spawn(&a.ctx, "file-dialog", move || Ok(rx.recv().ok())),
        project: a.ui.file_work.project(),
        spare: false,
    });
    a.save_then(Action::Quit);
    assert!(!a.ui.file_work.saving() && a.ui.after_save.is_none());
    a.write_project(path.to_str().unwrap());
    settle(&mut a);
    assert!(path.exists() && !a.ui.want_quit);
}

/// Save in the question of a project that has a file, while a *Save as* dialog is open: it goes on after that save, however slow, and
/// whether the dialog is closed meanwhile or not. A dialog opened during the save is waited for, and Cancel ends all of it.
#[test]
fn a_slow_save_goes_on_without_a_dialog_it_does_not_need() {
    for then in [Action::Quit, Action::New] {
        for (k, (before, closed, cancelled)) in [
            (true, false, false),
            (true, true, false),
            (false, false, false),
            (true, false, true),
        ]
        .into_iter()
        .enumerate()
        {
            let quit = matches!(then, Action::Quit);
            let mut a = app();
            let path = temp(&format!("spare-{quit}-{k}")).join("job.patio");
            a.write_project(path.to_str().unwrap());
            settle(&mut a);
            a.edit(None, |d| d.stock.w = 111.0);
            let disk = hang(&mut a, &path);
            let first = before.then(|| ask_name(&mut a));
            a.save_then(then.clone());
            let os = first.unwrap_or_else(|| ask_name(&mut a));
            if cancelled {
                a.stay();
            }
            let os = if closed {
                drop(os);
                let t = Instant::now();
                while a.ui.dlg.is_some() {
                    assert!(t.elapsed() < Duration::from_secs(60));
                    a.poll_dialog();
                }
                None
            } else {
                Some(os)
            };
            assert!(a.ui.file_work.saving() && !a.ui.want_quit);
            drop(disk);
            settle(&mut a);
            assert_eq!(width(&path), 111.0);
            let left = a.ui.want_quit || a.doc.path().is_empty();
            assert_eq!(left, before && !cancelled, "quit {quit}, case {k}");
            assert_eq!(a.ui.after_save.is_some(), !before);
            drop(os);
        }
    }
}

#[test]
fn a_late_failure_names_the_destination_and_keeps_the_newer_save() {
    let mut a = app();
    let dir = temp("late-failure");
    let missing = dir.join("gone").join("earlier.patio");
    let here = dir.join("current.patio");
    let disk = hang(&mut a, &missing);
    a.write_project(missing.to_str().unwrap());
    a.edit(None, |d| d.stock.w = 222.0);
    a.write_project(here.to_str().unwrap());
    let start = Instant::now();
    while a.ui.file_work.saving() {
        assert!(start.elapsed() < Duration::from_secs(60));
        a.poll_file_work();
        std::thread::yield_now();
    }
    assert!(a.hold_close());
    drop(disk);
    settle(&mut a);
    assert!(a.ui.error.as_deref().unwrap().contains("earlier.patio"));
    assert!(!a.ui.want_quit && !a.doc.dirty());
    assert_eq!(a.doc.path(), here.to_str().unwrap());
    assert_eq!(width(&here), 222.0);
}

/// Saved twice in a row on a share that comes back in between: the project is in the file, so nothing is reported and quitting goes on.
#[test]
fn a_failure_that_the_next_save_of_the_file_makes_good_is_not_reported() {
    let mut a = app();
    let folder = temp("made-good").join("share");
    let path = folder.join("job.patio");
    a.write_project(path.to_str().unwrap());
    // it has failed by now, and the app has not heard yet
    let mut first = a.ui.file_work.running.remove(0);
    first.job = first.job.finished();
    a.ui.file_work.running.push(first);
    std::fs::create_dir_all(&folder).unwrap();
    a.edit(None, |d| d.stock.w = 222.0);
    a.write_project(path.to_str().unwrap());
    a.ui.after_save = Some(Action::Quit);
    settle(&mut a);
    assert_eq!(width(&path), 222.0);
    assert_eq!(a.ui.error, None);
    assert!(a.ui.want_quit && !a.doc.dirty());
}

#[test]
fn closing_waits_for_drawing_and_sheet_writes_and_shows_failures() {
    for kind in [DlgKind::ExportDrawing, DlgKind::SetupSheet] {
        for failed in [false, true] {
            let mut a = app();
            let (tx, job) = crate::jobs::Job::pending();
            a.ui.dlg = Some(Dlg {
                kind,
                job,
                project: a.ui.file_work.project(),
                spare: false,
            });
            assert!(a.hold_close());
            a.poll_file_work();
            assert!(!a.ui.want_quit);
            let result = if failed {
                Err("disk full".into())
            } else {
                Ok(Some(PathBuf::from("output")))
            };
            tx.send(result).unwrap();
            a.poll_dialog();
            a.poll_file_work();
            assert_eq!(a.ui.want_quit, !failed);
            if failed {
                assert!(a.ui.error.as_deref().unwrap().contains("disk full"));
            }
        }
    }
}

#[test]
fn a_second_export_cannot_replace_the_pending_dialog_snapshot() {
    let mut a = App::new(None);
    a.open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/data/two_ops_toolchange.project.json"
    ));
    a.start_generation();
    a.finish_generation();
    a.ui.export_split = patiocnc_core::split::Split::One;
    let ending = |a: &mut App, to: &str| {
        let first = a.tp.state.first.as_mut().unwrap();
        Arc::make_mut(&mut first.output).extension = to.into();
    };
    ending(&mut a, "frozen");
    a.choose_export_file();
    // Hold the first picker open while the current output and split mode change.
    let (tx, job) = crate::jobs::Job::pending();
    a.ui.dlg.as_mut().unwrap().job = job;
    ending(&mut a, "later");
    a.ui.export_split = patiocnc_core::split::Split::PerOperation;
    a.choose_export_file();
    let path = temp("frozen").join("first");
    tx.send(Ok(Some(path.clone()))).unwrap();
    a.poll_dialog();
    let start = Instant::now();
    while a.poll_export() {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(path.with_extension("frozen").is_file(), "{:?}", a.ui.error);
}
