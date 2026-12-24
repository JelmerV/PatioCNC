//! Nest's search in the host: planned in the background, better plans shown as they come, Stop and Continue, and rest after Apply.
use super::super::search::Running;
use super::*;
use patiocnc_core::tools::nest;

/// Six different plates in a heap on stock 200 × 120, all selected, and the Nest window open.
fn app() -> App {
    let mut a = App::new(None);
    a.set_up(|d| {
        (d.stock.w, d.stock.h) = (200.0, 120.0);
        d.loops = (0..6)
            .map(|i| {
                let i = i as f64;
                shapes::new_rect([0.0, 0.0], [31.0 + 7.0 * i, 47.0 - 5.0 * i], 0.0, None)
            })
            .collect();
    });
    a.doc
        .set_selection(a.doc.data().loops.iter().map(|l| l.id).collect());
    a.open_tool_window(ToolWin::Shape(nest::ID));
    a
}

/// Draws frames until `there`, as the app does when a round wakes it.
fn until(a: &mut App, there: impl Fn(&App) -> bool) {
    let start = std::time::Instant::now();
    while !there(a) {
        assert!(start.elapsed().as_secs() < 60, "it never comes");
        std::thread::sleep(std::time::Duration::from_millis(2));
        frame(a);
    }
}

fn gap(a: &mut App, mm: f64) {
    let v = FieldValue::Length(mm);
    assert!(a
        .tools
        .host
        .set(nest::ID, nest::GAP, v, &FieldContext::default()));
}

/// Apply has something to write.
fn found(a: &App) -> bool {
    a.tools.host.searching().is_some() && a.tools.host.search_why().is_none()
}

#[test]
fn the_window_shows_what_the_search_finds_and_apply_writes_that() {
    let mut a = app();
    frame(&mut a);
    assert!(a.tools.host.searching().is_some());
    until(&mut a, found);
    let shown = a.tools.host.plan.clone().expect("a plan");
    assert_eq!(a.canvas.ghost.owner, "nest");
    let (after, _) = shown.preview(a.doc.data());
    assert!(a.apply_shape_tool(nest::ID));
    assert_eq!(a.doc.data().loops, after.loops);
    // it rests: the parts lie where it put them, and nothing is looked for or shown until something changes
    for _ in 0..5 {
        frame(&mut a);
    }
    assert!(a.tools.host.searching().is_some_and(Running::is_applied));
    assert!(a.tools.host.search_why().is_some());
    assert!(a.canvas.ghost.loops.is_empty());
    gap(&mut a, 4.0);
    until(&mut a, found);
    // another selection too
    let first = a.doc.data().loops[0].id;
    a.doc.set_selection([first].into_iter().collect());
    frame(&mut a);
    until(&mut a, found);
    assert_eq!(a.tools.host.plan.as_ref().map(|p| p.edits.len()), Some(1));
}

#[test]
fn stop_holds_the_search_and_continue_goes_on() {
    let mut a = app();
    until(&mut a, found);
    a.tools.host.hold_search(true);
    until(&mut a, |a| {
        a.tools.host.searching().is_some_and(Running::rests)
    });
    let held = a.tools.host.plan.clone();
    for _ in 0..5 {
        frame(&mut a);
    }
    assert!(a.tools.host.searching().is_some_and(Running::rests));
    assert_eq!(a.tools.host.plan, held, "nothing changes while it is held");
    a.tools.host.hold_search(false);
    frame(&mut a);
    assert!(!a.tools.host.searching().is_some_and(Running::rests));
    // it ends by itself, and still goes on when it is told to, until Stop
    until(&mut a, |a| {
        a.tools.host.searching().is_some_and(Running::is_done)
    });
    a.tools.host.hold_search(false);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        frame(&mut a);
        assert!(!a.tools.host.searching().is_some_and(Running::is_done));
    }
    a.tools.host.hold_search(true);
    until(&mut a, |a| {
        a.tools.host.searching().is_some_and(Running::rests)
    });
}

#[test]
fn another_value_starts_again_and_the_old_result_is_never_applied_for_it() {
    let mut a = app();
    until(&mut a, found);
    frame(&mut a);
    let old = a.tools.host.plan.clone().expect("a plan");
    let ghost = a.canvas.ghost.loops.clone();
    assert!(!ghost.is_empty());
    gap(&mut a, 9.0);
    let ctx = egui::Context::default();
    let _ = crate::headless::run_pass(&ctx, egui::RawInput::default(), |ctx| dialog(ctx, &mut a));
    if !found(&a) {
        assert_eq!(a.canvas.ghost.loops, ghost, "no flicker while it looks");
    }
    until(&mut a, found);
    assert_ne!(a.tools.host.plan.as_ref().map(|p| &p.key), Some(&old.key));
    // rows of boxes have one answer: no search
    let boxes = FieldValue::Bool(false);
    a.tools
        .host
        .set(nest::ID, nest::OUTLINES, boxes, &FieldContext::default());
    frame(&mut a);
    assert!(a.tools.host.searching().is_none() && a.tools.host.search_why().is_none());
    assert!(!a.canvas.ghost.loops.is_empty());
    a.tools.host.close();
    assert!(a.tools.host.searching().is_none() && a.tools.host.plan.is_none());
}
