//! What the message bar says of tabs outside an open group that were not found, and for how long.
use super::*;

/// Tabs that are spread along the outlines are told of in the toolpath of the open group: once for a state of the operation, and no
/// longer when they are where they were.
#[test]
fn an_open_group_tells_of_tabs_that_were_not_found() {
    let (mut a, outer, _) = app();
    a.enter_part_edit(outer);
    by_hand(&mut a);
    let told = |a: &App| a.ui.error.iter().any(|e| e.contains(NOTE));
    a.start_generation();
    lose(&mut a);
    a.start_generation();
    assert!(told(&a) && a.tp.jobs.gen_job.is_some());
    a.ui.error = None;
    a.start_generation();
    assert!(!told(&a), "once");
    tab_w(&mut a, 0, 9.0);
    a.start_generation();
    running(&mut a).since -= LIMIT;
    a.start_generation();
    assert!(told(&a), "another state");
    a.do_undo();
    a.start_generation();
    look_up(&mut a);
    a.start_generation();
    assert_eq!(
        program(&a.tp.state.gen_from.clone().unwrap()),
        program(&wanted(&a))
    );
    assert!(!told(&a), "found now");
}

/// A copy for recovery that did not wait any longer tells of it too.
#[test]
fn a_copy_for_recovery_tells_of_tabs_that_were_not_found() {
    let dir = temp("told");
    let (mut a, outer, _) = app();
    let ctx = a.ctx.clone();
    a.ui.recovery = crate::recovery::State::start(Some(dir.clone()), &ctx);
    a.enter_part_edit(outer);
    by_hand(&mut a);
    a.ui.theme_checked = Instant::now();
    a.ui.recovery.due();
    a.housekeeping(&ctx);
    a.canvas.tab_lookup.waits = Instant::now().checked_sub(LIMIT);
    a.housekeeping(&ctx);
    assert!(a.ui.recovery.writes());
    assert!(a.ui.error.iter().any(|e| e.contains(NOTE)));
    drop(a);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Done closes the last group with the tabs found: what was said before is over. With tabs that were not found Done says so itself, and
/// that stays.
#[test]
fn done_takes_back_what_was_said_of_the_tabs() {
    for found in [true, false] {
        let (mut a, outer, _) = app();
        let told = |a: &App| a.ui.error.iter().any(|e| e.contains(NOTE));
        a.enter_part_edit(outer);
        by_hand(&mut a);
        look_up(&mut a);
        tab_w(&mut a, 0, 9.0);
        a.start_generation();
        running(&mut a).since -= LIMIT;
        a.start_generation();
        assert!(told(&a));
        if found {
            a.do_undo();
        }
        let want = program(&wanted(&a));
        if !a.finish_part_edit() {
            look_up(&mut a);
            a.part_edit_guard();
        }
        a.report_refusal();
        assert!(!a.part_editing());
        assert_eq!(program(a.doc.data()) == want, found);
        assert_eq!(told(&a), !found, "{:?}", a.ui.error);
    }
}

/// The copy for recovery does not push out an error, nor what it says of itself in the same frame. A later copy tells of the tabs.
#[test]
fn a_copy_for_recovery_leaves_an_error_in_the_banner() {
    let dir = temp("push");
    let error = "The project could not be written: disk full";
    for own in [false, true] {
        let (mut a, outer, _) = app();
        let ctx = a.ctx.clone();
        a.ui.recovery = crate::recovery::State::start(Some(dir.clone()), &ctx);
        a.enter_part_edit(outer);
        by_hand(&mut a);
        a.ui.theme_checked = Instant::now();
        a.housekeeping(&ctx);
        a.canvas.tab_lookup.waits = Instant::now().checked_sub(LIMIT);
        if own {
            a.ui.recovery.pending_error = Some(error.into());
        } else {
            a.say(Level::Error, error.into());
        }
        a.ui.recovery.due();
        a.housekeeping(&ctx);
        assert!(a.ui.recovery.writes());
        assert_eq!(a.ui.error.as_deref(), Some(error));
        a.ui.error = None;
        let since = Instant::now();
        while a.ui.error.is_none() {
            assert!(since.elapsed() < Duration::from_secs(60));
            a.canvas.tab_lookup.waits = Instant::now().checked_sub(LIMIT);
            a.ui.recovery.due();
            a.housekeeping(&ctx);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(a.ui.error.iter().any(|e| e.contains(NOTE)));
        // the folder is removed only when the last copy is written
        assert!(a.ui.recovery.writes());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// That a copy failed is said after an error that is in the banner, and no longer when a later copy is written.
#[test]
fn a_failed_copy_for_recovery_waits_for_the_error_in_the_banner() {
    let dir = temp("copy-failed");
    let (error, failed) = ("The project could not be written: disk full", "No copy");
    for later in [false, true] {
        let (mut a, _, _) = app();
        let ctx = a.ctx.clone();
        a.ui.recovery = crate::recovery::State::start(Some(dir.clone()), &ctx);
        a.ui.theme_checked = Instant::now();
        a.doc.mark_dirty();
        a.say(Level::Error, error.into());
        a.ui.recovery.pending_error = Some(failed.into());
        a.housekeeping(&ctx);
        assert_eq!(a.ui.error.as_deref(), Some(error));
        if later {
            a.ui.recovery.due();
            let since = Instant::now();
            while a.ui.recovery.pending_error.is_some() {
                assert!(since.elapsed() < Duration::from_secs(60));
                a.housekeeping(&ctx);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        a.ui.error = None;
        a.housekeeping(&ctx);
        assert_eq!(a.ui.error.as_deref(), (!later).then_some(failed));
        // no worker is left in the folder that is removed
        a.ui.recovery.writes();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
