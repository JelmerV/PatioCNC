use super::*;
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
    assert!(!a.tabs_looked_up());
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
    a.ui.after_save = Some(crate::app::Action::Quit);
    a.edit(None, |d| shapes::translate(&mut d.loops[0], 1.0, 0.0));
    a.part_edit_guard();
    assert!(!a.tabs_awaited() && a.part_editing());
    assert!(a.ui.after_save.is_none());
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
    assert!(a.ui.error.iter().any(|e| e.contains(NOTE)));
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
