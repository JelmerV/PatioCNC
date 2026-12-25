use super::*;
use crate::app::{Action, DlgKind};
use patiocnc_core::commands::panel::{apply, Intent};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use std::sync::mpsc::Sender;

/// The lookups of a test: none runs on a worker, so what a test sees does not depend on how fast one is. The last one asked for waits
/// here until the test answers it.
#[derive(Default)]
pub(super) struct Held(Option<Asked>);

/// What tells that it is answered, and the lookup.
type Asked = (Sender<()>, Box<dyn FnOnce()>);

impl Held {
    pub(super) fn job(&mut self, work: impl FnOnce() + 'static) -> Job<()> {
        let (tx, job) = Job::pending();
        self.0 = Some((tx, Box::new(work)));
        job
    }
}

/// Does the lookup that was asked for, if one was, as its worker would.
fn look_up(a: &mut App) {
    if let Some((tx, work)) = a.canvas.tab_lookup.held.as_mut().unwrap().0.take() {
        work();
        let _ = tx.send(());
    }
}

/// The worker of the lookup that was asked for is gone.
fn lose(a: &mut App) {
    let held = a.canvas.tab_lookup.held.as_mut().unwrap().0.take();
    assert!(held.is_some());
}

/// Six rectangles with even tabs: two in a group, that in another with a third, and three loose. Returns the outer group and the inner.
fn app() -> (App, ObjectId, ObjectId) {
    let mut a = App::new(None);
    a.canvas.tab_lookup.held = Some(Held::default());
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

/// Asks for the tabs, with a lookup that began `ago` and does not end by itself.
fn stuck(a: &mut App, ago: Duration) -> Cancel {
    assert!(!a.tabs_looked_up());
    let running = a.canvas.tab_lookup.running.as_mut().unwrap();
    running.since = Instant::now().checked_sub(ago).unwrap();
    running.cancel.clone()
}

const NOTE: &str = "could not be worked out";

/// Frames until nothing waits: at most one lookup for each open group, and one more frame for what follows.
fn frames(a: &mut App) {
    for _ in 0..4 {
        look_up(a);
        a.part_edit_guard();
    }
    assert!(!a.tabs_awaited());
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

/// On a worker too, whose answer the open group knows as well.
#[test]
fn the_worker_leaves_its_answer_with_the_open_group() {
    let (mut a, outer, _) = app();
    a.canvas.tab_lookup.held = None;
    a.enter_part_edit(outer);
    by_hand(&mut a);
    assert!(!a.tabs_looked_up());
    let running = a.canvas.tab_lookup.running.take().unwrap();
    let want = program(&wanted(&a));
    let ended = running.job.wait_up_to(Duration::from_secs(600));
    assert!(matches!(ended, Poll::Ready(())));
    let edit = a.canvas.part_edit.as_deref().unwrap();
    assert_eq!(program(&edit.whole_job(&a.doc)), want);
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
    for _ in 0..2 {
        a.start_generation();
        assert!(a.tp.state.gen_pending && a.tp.jobs.gen_job.is_none());
    }
    look_up(&mut a);
    a.start_generation();
    assert!(a.tp.jobs.gen_job.is_some());
    let from = a.tp.state.gen_from.clone().unwrap();
    assert!(a.finish_part_edit(), "known already");
    assert_eq!(program(&from), program(a.doc.data()));
    assert_eq!(loose_tabs(&a), 12);
}

/// A lookup that does not finish: Save waits for it no longer than the limit, stops it, and goes on with the tabs spread along the
/// outlines, which it says.
#[test]
fn a_save_goes_on_without_a_lookup_that_does_not_finish() {
    let dir = temp("lost");
    let path = dir.join("a.patio");
    let (mut a, outer, inner) = app();
    a.doc.set_path(path.display().to_string());
    a.enter_part_edit(outer);
    a.enter_part_edit(inner);
    by_hand(&mut a);
    let cancel = stuck(&mut a, LIMIT / 2);
    a.save();
    a.part_edit_guard();
    assert!(a.tabs_awaited() && !path.exists() && !cancel.is_cancelled());
    a.canvas.tab_lookup.running.as_mut().unwrap().since -= LIMIT;
    a.part_edit_guard();
    assert!(cancel.is_cancelled());
    // the group around it needs no lookup of its own: that was given up on too
    frames(&mut a);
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
    assert!(!a.tabs_looked_up());
    lose(&mut a);
    let whole = {
        assert!(a.tabs_looked_up());
        a.whole_job().into_owned()
    };
    assert!(a.finish_part_edit());
    a.report_refusal();
    assert!(a.ui.error.iter().any(|e| e.contains(NOTE)));
    assert_eq!(program(&whole), program(a.doc.data()));
}

/// Edits that make the lookup start anew do not hold up the copy for recovery for longer.
#[test]
fn recovery_waits_no_longer_than_the_limit() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let first = stuck(&mut a, Duration::ZERO);
    assert!(a.recovery_waits());
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    assert!(a.recovery_waits() && !first.is_cancelled(), "the same tabs");
    a.edit(None, |d| d.ops[0].p.tab_w = Some(4.0));
    let second = stuck(&mut a, Duration::ZERO);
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
    // one that failed earlier can have left files, and process numbers come round again
    let _ = std::fs::remove_dir_all(&dir);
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

/// The confirm dialog with a click on its button `text`.
fn answer(a: &mut App, text: &str) {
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
            Shape::Text(t) if t.galley.text() == text => Some(t.pos + vec2(4.0, 6.0)),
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
            answer(a, "Save");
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
            leave(&mut a);
            assert!(a.tabs_awaited() && a.part_editing() && !path.exists());
            a.canvas.tab_lookup.closing.as_mut().unwrap().since -= QUIET;
            if edited {
                a.edit(None, |d| shapes::translate(&mut d.loops[0], 0.0, 9.0));
            }
            a.part_edit_guard();
            assert_eq!(a.ui.error.as_deref(), Some(waiting()), "{name}");
            frames(&mut a);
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
    answer(&mut a, "Save");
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
    a.save();
    let first = stuck(&mut a, Duration::ZERO);
    a.edit(None, |d| d.ops[0].p.tab_w = Some(4.0));
    let second = stuck(&mut a, Duration::ZERO);
    assert!(first.is_cancelled() && !second.is_cancelled());
    a.part_edit_guard();
    assert!(a.tabs_awaited() && !path.exists());
    a.canvas.tab_lookup.closing.as_mut().unwrap().since -= LIMIT;
    a.part_edit_guard();
    assert!(!a.tabs_awaited() && !a.part_editing() && second.is_cancelled());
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
            look_up(&mut a);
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
    a.ui.theme_checked = Instant::now();
    a.ui.recovery.due();
    a.housekeeping(&ctx);
    assert!(!a.ui.recovery.writes());
    look_up(&mut a);
    a.housekeeping(&ctx);
    assert!(a.ui.recovery.writes() && a.part_editing());
    drop(a);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A project at `path` with a group open whose tabs outside are looked up, once Save was answered in the question before `then`.
fn saving_first(path: &std::path::Path, then: Action) -> App {
    let (mut a, outer, _) = app();
    a.doc.set_path(path.display().to_string());
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.ui.pending = Some(then);
    answer(&mut a, "Save");
    assert!(a.tabs_awaited() && a.ui.pending.is_none());
    a
}

/// Cancel in the question asked again while the Save waits: it is saved, and the project stays.
#[test]
fn cancel_takes_back_a_quit_that_waits_and_not_the_save() {
    let dir = temp("cancel");
    for cancel in [false, true] {
        let mut a = saving_first(&dir.join(format!("{cancel}.patio")), Action::Quit);
        if cancel {
            a.ui.pending = Some(Action::Quit);
            answer(&mut a, "Cancel");
            assert!(a.ui.pending.is_none() && a.tabs_awaited());
        }
        frames(&mut a);
        saved(&a);
        assert_eq!(a.ui.want_quit, !cancel);
    }
    // the same for an untitled project, with the file dialog that Save waits for
    for cancel in [false, true] {
        let mut a = saving_first(std::path::Path::new(""), Action::Quit);
        if cancel {
            a.ui.pending = Some(Action::Quit);
            answer(&mut a, "Cancel");
        }
        frames(&mut a);
        assert!(a.ui.dlg.take().is_some_and(|d| d.kind == DlgKind::SaveAs));
        a.finish_dialog(DlgKind::SaveAs, dir.join(format!("named-{cancel}.patio")));
        saved(&a);
        assert_eq!(a.ui.want_quit, !cancel);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Save in the question while another file dialog is open: it says that nothing was saved, and a later Save as does not quit.
#[test]
fn a_save_dialog_that_cannot_open_says_so_and_leaves_no_quit_behind() {
    let dir = temp("second");
    for kind in [DlgKind::Import, DlgKind::SaveAs] {
        let (mut a, _, _) = app();
        let (_hold, job) = Job::pending();
        a.ui.dlg = Some(crate::app::Dlg {
            kind,
            job,
            project: a.ui.file_work.project(),
            spare: false,
        });
        a.ui.pending = Some(Action::Quit);
        answer(&mut a, "Save");
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("another file dialog is open"), "{said}");
        assert!(a.ui.pending.is_none() && a.doc.dirty() && !a.ui.want_quit);
        // the answer of a Save dialog that was open already is the save it is to quit after
        assert_eq!(a.ui.after_save.is_some(), kind == DlgKind::SaveAs);
        a.ui.dlg = None;
        if kind == DlgKind::Import {
            a.save_as_dialog();
            assert!(a.ui.dlg.take().is_some());
        }
        a.finish_dialog(DlgKind::SaveAs, dir.join("a.patio"));
        saved(&a);
        assert_eq!(a.ui.want_quit, kind == DlgKind::SaveAs);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A project that has a file does not wait for a Save as dialog that happens to be open.
#[test]
fn quitting_does_not_wait_for_a_dialog_the_save_does_not_need() {
    let dir = temp("inplace");
    let (mut a, _, _) = app();
    a.doc.set_path(dir.join("a.patio").display().to_string());
    let (_hold, job) = Job::pending();
    a.ui.dlg = Some(crate::app::Dlg {
        kind: DlgKind::SaveAs,
        job,
        project: a.ui.file_work.project(),
        spare: false,
    });
    a.ui.pending = Some(Action::Quit);
    answer(&mut a, "Save");
    saved(&a);
    assert!(a.ui.want_quit);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A PutiaCNC project is saved under a new name; quitting goes on after that, with and without an open group.
#[test]
fn a_putiacnc_project_quits_after_its_save_too() {
    let dir = temp("putia");
    let old = dir.join("a.putia");
    for open in [false, true] {
        let mut a = if open {
            saving_first(&old, Action::Quit)
        } else {
            let (mut a, _, _) = app();
            a.doc.set_path(old.display().to_string());
            a.ui.pending = Some(Action::Quit);
            answer(&mut a, "Save");
            a
        };
        frames(&mut a);
        assert!(a.ui.pending.is_none() && !a.ui.want_quit);
        assert!(a.ui.dlg.take().is_some_and(|d| d.kind == DlgKind::SaveAs));
        a.finish_dialog(DlgKind::SaveAs, dir.join(format!("{open}.patio")));
        saved(&a);
        assert!(a.ui.want_quit && !old.exists());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_waiting_save_that_fails_does_not_quit() {
    let dir = temp("fails");
    // a folder has the name of the file
    let mut a = saving_first(&dir, Action::Quit);
    frames(&mut a);
    assert!(!a.part_editing() && a.doc.dirty());
    assert!(!a.ui.want_quit && !a.ui.quit_ok);
    assert!(a.ui.error.is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// New, Open and quitting from the menu wait for the tabs, and ask then.
#[test]
fn a_request_goes_on_after_the_wait() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.request(Action::Quit);
    assert!(a.tabs_awaited() && a.ui.pending.is_none());
    frames(&mut a);
    assert!(!a.part_editing() && !a.ui.want_quit);
    assert!(matches!(a.ui.pending, Some(Action::Quit)));
}

/// Quitting from the menu while a Save waits, and then Cancel: it does not quit once the project is saved.
#[test]
fn cancel_takes_back_a_request_that_waits() {
    let dir = temp("request");
    for cancel in [false, true] {
        let (mut a, outer, _) = app();
        a.doc
            .set_path(dir.join(format!("{cancel}.patio")).display().to_string());
        a.enter_part_edit(outer);
        by_hand(&mut a);
        a.save();
        a.request(Action::Quit);
        if cancel {
            a.ui.pending = Some(Action::Quit);
            answer(&mut a, "Cancel");
        }
        frames(&mut a);
        saved(&a);
        assert_eq!(a.ui.want_quit, !cancel);
    }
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
    let (disk, wait) = std::sync::mpsc::channel::<()>();
    a.file_work(&path, Access::Write, move || {
        let _ = wait.recv();
        Box::new(|_| {})
    });
    a.ui.pending = Some(Action::Quit);
    answer(&mut a, "Save");
    assert!(a.tabs_awaited() && !a.ui.file_work.saving());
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
