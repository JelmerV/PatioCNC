use super::*;
use crate::app::{Action, DlgKind};
use patiocnc_core::commands::panel::{apply, Intent};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;

/// Six rectangles with even tabs: two in a group, that in another with a third, and three loose. Returns the outer group and the inner.
fn app() -> (App, ObjectId, ObjectId) {
    let mut a = App::new(None);
    a.ui.step = Step::Design;
    a.edit(None, |d| {
        (d.stock.w, d.stock.h) = (600.0, 500.0);
        d.ops.clear();
        d.loops = (0..6)
            .map(|k| {
                let x = 60.0 + 60.0 * k as f64;
                shapes::new_rect([x, 60.0], [x + 40.0, 100.0], 0.0, None)
            })
            .collect();
        patiocnc_core::ids::normalize(d);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(d, &all, OpKind::Outside);
        d.ops[0].p.tabs = true;
    });
    let ids: Vec<ObjectId> = a.doc.data().loops.iter().map(|l| l.id).collect();
    let mut group = |of: &[ObjectId]| {
        a.doc.set_selection(of.iter().copied().collect());
        a.group_selection();
        a.selected_instance().unwrap()
    };
    let inner = group(&ids[..2]);
    let outer = group(&[inner, ids[2]]);
    (a, outer, inner)
}

/// What the placement switch of the operation does.
fn by_hand(a: &mut App) {
    let id = a.doc.data().ops[0].id;
    let spread = shapes::auto_tabs(&a.doc.data().loops, id, 4);
    apply(&mut a.doc, &Intent::PartTabs(id, Some(4))).unwrap();
    a.edit(None, |d| d.ops[0].p.tab_pts = Some(spread.clone()));
}

/// What Done has to leave of the open group: the same commands without a limit, on a project that knows no tabs yet.
fn wanted(a: &App) -> ProjectData {
    let edit = a.canvas.part_edit.as_deref().unwrap();
    let mut done = edit.project().session(edit.project().data().clone());
    let mut sub = a.doc.data().clone();
    sub.opened.as_mut().unwrap().tabs = Default::default();
    patiocnc_core::commands::parts::commit_session(&mut done, edit.instance, "G", &sub).unwrap();
    done.data().clone()
}

/// Has the lookup run on a worker that never ends (while what it returns lives), as if it began `ago`.
fn stuck(a: &mut App, ago: Duration) -> (std::sync::mpsc::Sender<()>, Cancel) {
    a.canvas.tab_lookup.held = true;
    assert!(!a.tabs_looked_up());
    a.canvas.tab_lookup.held = false;
    let (hold, job) = Job::pending();
    let running = a.canvas.tab_lookup.running.as_mut().unwrap();
    let began = Instant::now().checked_sub(ago).unwrap();
    (running.job, running.since) = (job, began);
    running.cancel = Cancel::new();
    (hold, running.cancel.clone())
}

const NOTE: &str = "could not be worked out";

/// Frames until nothing waits.
fn frames(a: &mut App) {
    let since = Instant::now();
    while a.tabs_awaited() {
        a.part_edit_guard();
        assert!(since.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn program(d: &ProjectData) -> Vec<String> {
    let made = patiocnc_core::generate(d, patiocnc_core::model::Units::Metric);
    made.unwrap().lines
}

fn loose_tabs(a: &App) -> usize {
    a.doc.data().ops[0].p.tab_pts.as_ref().map_or(0, Vec::len)
}

#[test]
fn done_waits_for_the_tabs_outside_and_closes_the_group() {
    let (mut a, outer, _) = app();
    let steps = a.doc.history().undo_len();
    a.enter_part_edit(outer);
    // an edit that moves no tab waits for nothing
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    assert!(a.tabs_looked_up());
    by_hand(&mut a);
    assert!(!a.finish_part_edit());
    assert!(a.part_editing() && a.tabs_awaited());
    let want = wanted(&a);
    frames(&mut a);
    a.report_refusal();
    assert!(!a.ui.error.iter().any(|e| e.contains(NOTE)));
    assert!(!a.part_editing());
    assert_eq!(program(a.doc.data()), program(&want));
    assert_eq!(loose_tabs(&a), 12, "three loose shapes");
    assert_eq!(a.doc.history().undo_len(), steps + 1);
}

/// Saving, exporting and another step close every group, and go on when it is done.
#[test]
fn what_needs_the_whole_project_goes_on_after_it() {
    let (mut a, outer, inner) = app();
    a.enter_part_edit(outer);
    a.enter_part_edit(inner);
    by_hand(&mut a);
    a.ui.step = Step::Operations;
    a.part_edit_guard();
    assert_eq!((a.ui.step, a.open_groups().len()), (Step::Design, 2));
    a.when_closed(Box::new(|a| a.say(Level::Error, "went on".into())));
    frames(&mut a);
    assert_eq!(a.open_groups().len(), 0);
    assert_eq!(a.ui.step, Step::Operations);
    assert_eq!(a.ui.error.as_deref(), Some("went on"));
    assert_eq!(loose_tabs(&a), 12);
}

#[test]
fn an_edit_takes_a_waiting_done_back() {
    let (mut a, outer, inner) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.enter_part_edit(inner);
    assert!(
        !a.finish_part_edit(),
        "the switch in the group around it counts"
    );
    a.ui.after_save = Some(Action::Quit);
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    a.part_edit_guard();
    assert!(!a.tabs_awaited() && a.part_editing());
    assert!(a.ui.after_save.is_none());
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.contains("stays open, because it was edited"), "{said}");
}

/// The toolpath waits for them and is that of the project Done leaves; a look at the project meanwhile does not.
#[test]
fn a_new_toolpath_waits_for_the_tabs() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.start_generation();
    assert!(a.tp.state.gen_pending && a.tp.jobs.gen_job.is_none());
    let since = Instant::now();
    while a.tp.jobs.gen_job.is_none() {
        a.start_generation();
        assert!(since.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(2));
    }
    let from = a.tp.state.gen_from.clone().unwrap();
    assert!(a.finish_part_edit(), "known already");
    assert_eq!(program(&from), program(a.doc.data()));
    assert_eq!(loose_tabs(&a), 12);
}

/// A lookup that does not finish: Save waits for it no longer than the limit, stops it, and goes on with the tabs spread along the
/// outlines, which it says.
#[test]
fn a_save_goes_on_without_a_lookup_that_does_not_finish() {
    let dir = std::env::temp_dir().join(format!("patiocnc-tab-lookup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.patio");
    let (mut a, outer, inner) = app();
    a.doc.set_path(path.display().to_string());
    a.enter_part_edit(outer);
    a.enter_part_edit(inner);
    by_hand(&mut a);
    let (_hold, cancel) = stuck(&mut a, LIMIT / 2);
    a.save();
    a.part_edit_guard();
    assert!(a.tabs_awaited() && !path.exists() && !cancel.is_cancelled());
    let (_hold, cancel) = stuck(&mut a, LIMIT);
    a.part_edit_guard();
    assert!(cancel.is_cancelled());
    // the group around it needs no lookup of its own: that was given up on too
    let since = Instant::now();
    frames(&mut a);
    assert!(since.elapsed() < LIMIT);
    assert!(!a.part_editing() && !a.doc.dirty() && path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
    a.report_refusal();
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.contains(NOTE), "{said}");
    assert_eq!(loose_tabs(&a), 12);
}

/// A worker that is gone ends the same way, at once.
#[test]
fn a_lost_lookup_ends_in_tabs_along_the_outlines() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let _ = stuck(&mut a, Duration::ZERO);
    a.canvas.tab_lookup.running.as_mut().unwrap().job = Job::lost();
    let whole = {
        assert!(a.tabs_looked_up());
        a.whole_job().into_owned()
    };
    assert!(a.finish_part_edit());
    a.report_refusal();
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.contains(NOTE), "{said}");
    assert_eq!(program(&whole), program(a.doc.data()));
}

/// Edits that make the lookup start anew do not hold up the copy for recovery for longer.
#[test]
fn recovery_waits_no_longer_than_the_limit() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let (_hold, first) = stuck(&mut a, Duration::ZERO);
    assert!(a.recovery_waits());
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    assert!(a.recovery_waits() && !first.is_cancelled(), "the same tabs");
    a.edit(None, |d| d.ops[0].p.tab_w = Some(4.0));
    let (_hold, second) = stuck(&mut a, Duration::ZERO);
    assert!(first.is_cancelled() && a.recovery_waits());
    a.canvas.tab_lookup.waits = Instant::now().checked_sub(LIMIT);
    assert!(!a.recovery_waits());
    assert!(!second.is_cancelled(), "Done still gets them");
}

/// Even again in the opened group and by hand in one inside it: that one has to look too.
#[test]
fn a_switch_in_an_inner_group_only_is_looked_up() {
    let (mut a, outer, inner) = app();
    by_hand(&mut a);
    a.enter_part_edit(outer);
    let id = a.doc.data().ops[0].id;
    apply(&mut a.doc, &Intent::PartTabs(id, None)).unwrap();
    a.edit(None, |d| d.ops[0].p.tab_pts = None);
    a.enter_part_edit(inner);
    assert!(a.tabs_looked_up());
    by_hand(&mut a);
    assert!(!a.tabs_looked_up());
}

fn temp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("patio-lookup-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What one of the ways out of an open group has to have done.
type Way = (&'static str, fn(&mut App), fn(&App));

fn saved(a: &App) {
    assert!(!a.doc.dirty());
    let read = std::fs::read_to_string(a.doc.path()).unwrap();
    let file = patiocnc_core::load_project(&read).unwrap();
    assert_eq!(program(&file.data), program(a.doc.data()));
}

/// The confirm dialog with a click on its Save.
fn answer_save(a: &mut App) {
    use eframe::egui::{self, vec2, Event, PointerButton, Pos2, Rect, Shape};
    let ctx = egui::Context::default();
    let frame = |a: &mut App, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            events,
            ..Default::default()
        };
        let out = crate::headless::run_ui(&ctx, input, |ui| {
            crate::panels::confirm_dialog(ui.ctx(), a);
        });
        let mut texts = out.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) if t.galley.text() == "Save" => Some(t.pos + vec2(4.0, 6.0)),
            _ => None,
        });
        texts.next_back()
    };
    for _ in 0..3 {
        frame(a, vec![]);
    }
    let pos = frame(a, vec![]).expect("the button");
    frame(a, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        let button = Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(a, vec![button]);
    }
}

const WAYS: [Way; 8] = [
    ("Save", App::save, saved),
    ("Save as", App::save_as_dialog, |a| {
        assert!(a.ui.dlg.as_ref().is_some_and(|d| d.kind == DlgKind::SaveAs));
    }),
    (
        "a Save dialog answered late, to quit after it",
        |a| {
            a.ui.after_save = Some(Action::Quit);
            let path = a.doc.path().to_string();
            a.finish_dialog(DlgKind::SaveAs, path.into());
        },
        |a| {
            saved(a);
            assert!(a.ui.want_quit);
        },
    ),
    ("Export G-code", App::export_gcode_dialog, |a| {
        assert!(a.ui.win.export);
    }),
    ("the setup sheet", App::setup_sheet_dialog, |a| {
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("still being worked out"), "{said}");
    }),
    (
        "Export drawing",
        |a| a.export_drawing_dialog(patiocnc_core::drawing_export::Format::Dxf, false),
        |a| {
            let kind = a.ui.dlg.as_ref().map(|d| d.kind);
            assert!(kind == Some(DlgKind::ExportDrawing));
        },
    ),
    (
        "Save in the question before quitting",
        |a| {
            a.ui.pending = Some(Action::Quit);
            answer_save(a);
            assert!(a.ui.pending.is_none() && !a.ui.want_quit && a.doc.dirty());
        },
        |a| {
            saved(a);
            assert!(a.ui.want_quit);
        },
    ),
    (
        "Save, and then Export",
        |a| {
            a.save();
            a.export_gcode_dialog();
        },
        |a| {
            saved(a);
            assert!(a.ui.win.export);
        },
    ),
];

/// What needs the whole project and waits for the tabs goes on, also when the group is edited meanwhile: with what it holds then.
#[test]
fn an_edit_does_not_stop_what_waits_for_the_whole_project() {
    let dir = temp("ways");
    for edited in [false, true] {
        for (k, (name, leave, done)) in WAYS.into_iter().enumerate() {
            println!("{name}, edited {edited}");
            let (mut a, outer, inner) = app();
            let path = dir.join(format!("{k}-{edited}.patio"));
            a.doc.set_path(path.display().to_string());
            a.enter_part_edit(outer);
            a.enter_part_edit(inner);
            by_hand(&mut a);
            let (hold, _) = stuck(&mut a, Duration::ZERO);
            leave(&mut a);
            assert!(a.tabs_awaited() && a.part_editing() && !path.exists());
            a.canvas.tab_lookup.closing.as_mut().unwrap().since -= QUIET;
            if edited {
                a.edit(None, |d| shapes::translate(&mut d.loops[0], 0.0, 9.0));
            }
            a.part_edit_guard();
            assert_eq!(a.ui.error.as_deref(), Some(waiting()), "{name}");
            drop(hold);
            frames(&mut a);
            a.part_edit_guard();
            assert!(!a.part_editing(), "{name}");
            assert_ne!(a.ui.error.as_deref(), Some(waiting()), "{name}");
            let part = a.doc.data().parts.iter().find(|p| p.loops.len() == 2);
            let low = shapes::bbox(&part.unwrap().loops[0]).unwrap()[1];
            let high = shapes::bbox(&part.unwrap().loops[1]).unwrap()[1];
            assert_eq!(low - high, if edited { 9.0 } else { 0.0 }, "{name}");
            done(&a);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Closing the window on an untitled drawing with Save: frames pass while the file dialog is open.
#[test]
fn quitting_goes_on_after_the_file_dialog_without_an_open_group() {
    let dir = temp("quit");
    let (mut a, _, _) = app();
    assert!(a.doc.path().is_empty() && a.doc.dirty());
    a.ui.pending = Some(Action::Quit);
    answer_save(&mut a);
    assert!(a.ui.dlg.is_some() && a.ui.pending.is_none());
    for _ in 0..3 {
        a.part_edit_guard();
    }
    a.ui.dlg = None;
    a.finish_dialog(DlgKind::SaveAs, dir.join("a.patio"));
    assert!(!a.doc.dirty() && a.ui.want_quit);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Edits that start the lookup anew do not make a Save wait longer than the limit as a whole.
#[test]
fn a_save_waits_no_longer_than_the_limit_whatever_is_edited() {
    let dir = temp("limit");
    let (mut a, outer, _) = app();
    let path = dir.join("a.patio");
    a.doc.set_path(path.display().to_string());
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.canvas.tab_lookup.held = true;
    a.save();
    a.canvas.tab_lookup.closing.as_mut().unwrap().since -= LIMIT;
    // one that has just begun
    let (_hold, cancel) = stuck(&mut a, Duration::ZERO);
    a.part_edit_guard();
    assert!(!a.tabs_awaited() && !a.part_editing() && cancel.is_cancelled());
    saved(&a);
    a.report_refusal();
    let said = a.ui.error.clone().unwrap_or_default();
    assert!(said.contains(NOTE), "{said}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Save that waits still happens when the group is closed by hand first, and not in another project that is opened instead.
#[test]
fn a_waiting_save_outlives_the_group_but_not_the_project() {
    let dir = temp("closed");
    for by_done in [true, false] {
        let (mut a, outer, _) = app();
        let path = dir.join(format!("{by_done}.patio"));
        a.doc.set_path(path.display().to_string());
        a.enter_part_edit(outer);
        by_hand(&mut a);
        a.save();
        if by_done {
            while !a.tabs_looked_up() {
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(a.finish_part_edit() && !path.exists());
        } else {
            a.perform(Action::New);
        }
        a.part_edit_guard();
        assert!(!a.tabs_awaited());
        assert_eq!(path.exists(), by_done);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The copy for recovery waits for the tabs too, and is written when they are known.
#[test]
fn a_copy_for_recovery_is_not_written_before_the_tabs_are_known() {
    let dir = temp("recovery");
    let (mut a, outer, _) = app();
    let ctx = a.ctx.clone();
    a.ui.recovery = crate::recovery::State::start(Some(dir.clone()), &ctx);
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let (hold, _) = stuck(&mut a, Duration::ZERO);
    a.ui.theme_checked = Instant::now();
    a.ui.recovery.due();
    a.housekeeping(&ctx);
    assert!(!a.ui.recovery.writes());
    drop(hold);
    a.housekeeping(&ctx);
    assert!(a.ui.recovery.writes() && a.part_editing());
    drop(a);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Save in the question before quitting, with the file written beside the window: it waits for the tabs, then for the disk, and quits
/// with everything in the file.
#[test]
fn quitting_waits_for_the_tabs_and_then_for_the_file() {
    use crate::app::file_work::Access;
    let dir = temp("worker");
    let path = dir.join("a.patio");
    let (mut a, outer, inner) = app();
    a.ui.file_work.inline = false;
    a.doc.set_path(path.display().to_string());
    a.enter_part_edit(outer);
    a.enter_part_edit(inner);
    by_hand(&mut a);
    let (hold, _) = stuck(&mut a, Duration::ZERO);
    let (disk, wait) = std::sync::mpsc::channel::<()>();
    a.file_work(&path, Access::Write, move || {
        let _ = wait.recv();
        Box::new(|_| {})
    });
    a.ui.pending = Some(Action::Quit);
    answer_save(&mut a);
    assert!(a.tabs_awaited() && !a.ui.file_work.saving());
    drop(hold);
    frames(&mut a);
    assert!(!a.part_editing() && a.ui.file_work.saving());
    a.poll_file_work();
    assert!(!path.exists() && !a.ui.want_quit);
    drop(disk);
    let since = Instant::now();
    while !a.ui.want_quit {
        a.poll_file_work();
        assert!(
            since.elapsed() < Duration::from_secs(60),
            "{:?}",
            a.ui.error
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    saved(&a);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Done taken back by an edit leaves what waits for a save that is under way: that save is not about the group.
#[test]
fn an_edit_that_takes_done_back_leaves_what_waits_for_a_save() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let _ = a.ui.file_work.begin_save("a.patio");
    a.ui.after_save = Some(Action::New);
    assert!(!a.finish_part_edit());
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    a.part_edit_guard();
    assert!(!a.tabs_awaited() && a.ui.after_save.is_some());
}
