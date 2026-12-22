//! The recorder's hooks and sampler (`docs/plans/usage.md#um2--hooks-and-the-sampler`). Each test records on its own
//! thread: the recorder is a thread-local, so the tests of this process do not see each other's events.
use super::*;
use crate::app::actions::ActionId;
use crate::app::Mode;
use patiocnc_core::usage::{EditOutcome, Event, Gesture, Phase, Surface};

/// State transitions only. The duration of a frame depends on runner load.
/// Frame timing events are checked separately in usage_perf.
fn state_events() -> Vec<Event> {
    events()
        .into_iter()
        .filter(|e| {
            !matches!(
                e,
                Event::Job { .. } | Event::Generation { .. } | Event::SlowFrame { .. }
            )
        })
        .collect()
}

/// What was recorded since the last call, without frame timing: the histogram, and a slow frame, which depends on how fast the
/// machine running the tests is (a first frame on a loaded CI runner can take over 50 ms).
fn events() -> Vec<Event> {
    take()
        .into_iter()
        .map(|s| s.event)
        .filter(|e| !matches!(e, Event::Frames { .. } | Event::SlowFrame { .. }))
        .collect()
}

const W: f32 = 1500.0;
const H: f32 = 900.0;

/// One whole frame of the window with `input` events.
fn frame(ctx: &egui::Context, a: &mut App, t: &mut f64, input: Vec<egui::Event>) {
    frame_w(ctx, a, t, input, W);
}

/// One whole frame of a window `w` wide.
fn frame_w(ctx: &egui::Context, a: &mut App, t: &mut f64, input: Vec<egui::Event>, w: f32) {
    *t += 0.05;
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(w, H))),
        time: Some(*t),
        events: input,
        ..Default::default()
    };
    let _ = crate::headless::run_ui(ctx, raw, |ui| a.ui_frame(ui));
}

fn click(pos: Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn an_action_is_recorded_with_its_surface_and_whether_it_could_run() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.run_action_from(&ctx, ActionId::Fit, Surface::Shortcut);
    a.run_action(&ctx, ActionId::MirrorX); // nothing selected: refused
    let ev = events();
    assert!(ev.contains(&Event::Action {
        action: Code::new("Fit"),
        surface: Surface::Shortcut,
        refused: false
    }));
    assert!(ev.contains(&Event::Action {
        action: Code::new("MirrorX"),
        surface: Surface::Panel,
        refused: true
    }));
    assert_eq!(
        current_action(),
        Some(Code::new("Fit")),
        "a refused action is not the current one"
    );
    stop();
}

#[test]
fn every_action_has_a_name_that_is_a_code() {
    for a in ACTIONS {
        let c = action_code(a.id);
        assert!(Code::is_valid(c.as_str()), "{:?} -> {c}", a.id);
        assert_eq!(c.as_str(), format!("{:?}", a.id));
    }
}

#[test]
fn a_refused_edit_records_its_variant_and_a_message_its_action() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.run_action(&ctx, ActionId::Fit);
    let r: Result<patiocnc_core::commands::Outcome<()>, _> = Err(
        patiocnc_core::document::edit::EditError::MissingId("shapes"),
    );
    assert!(a.command(r).is_none());
    a.say(crate::app::Level::Warning, "a message with text".into());
    let ev = events();
    assert!(ev.contains(&Event::Edit {
        outcome: EditOutcome::Refused(Code::new("MissingId"))
    }));
    assert!(ev.contains(&Event::Message {
        level: patiocnc_core::usage::Level::Warning,
        action: Some(Code::new("Fit"))
    }));
    stop();
}

#[test]
fn a_job_records_its_name_and_time_once_and_a_lost_one_says_so() {
    start_for_test();
    let ctx = egui::Context::default();
    let job = crate::jobs::Job::spawn(&ctx, "usage-test", || 7);
    let mut got = None;
    for _ in 0..500 {
        if let crate::jobs::Poll::Ready(v) = job.poll() {
            got = Some(v);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(got, Some(7));
    // after its result the worker is gone: a later poll says Lost, which is not a second record
    let _ = job.poll();
    let lost = crate::jobs::Job::<u8>::lost();
    let _ = lost.poll();
    let _ = lost.poll();
    let jobs: Vec<Event> = events()
        .into_iter()
        .filter(|e| matches!(e, Event::Job { .. }))
        .collect();
    assert_eq!(jobs.len(), 2, "{jobs:?}");
    assert!(
        matches!(jobs[0], Event::Job { name, lost: false, .. } if name.as_str() == "usage-test")
    );
    assert!(matches!(jobs[1], Event::Job { name, lost: true, .. } if name.as_str() == "test"));
    stop();
}

/// The recorded duration of the one job polled, `late` after its worker ended.
fn ms_when_collected_late(f: impl FnOnce() -> u8 + Send + 'static) -> (u32, bool) {
    let late = std::time::Duration::from_millis(1500);
    let job = crate::jobs::Job::spawn(&egui::Context::default(), "usage-late", f);
    std::thread::sleep(late);
    assert!(!matches!(job.poll(), crate::jobs::Poll::Running));
    let jobs: Vec<(u32, bool)> = events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Job { ms, lost, .. } => Some((ms, lost)),
            _ => None,
        })
        .collect();
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    jobs[0]
}

#[test]
fn a_job_collected_late_records_when_its_worker_ended() {
    start_for_test();
    // far under the wait before the poll, with room for a loaded runner to start the thread
    let (ms, lost) = ms_when_collected_late(|| 7);
    assert!(
        !lost && ms < 1000,
        "{ms} ms: the wait to be collected counted"
    );
    let (ms, lost) = ms_when_collected_late(|| std::panic::resume_unwind(Box::new("dies")));
    assert!(lost && ms < 1000, "{ms} ms: a lost worker's wait counted");
    stop();
}

#[test]
fn a_theme_check_is_recorded_only_when_its_worker_is_lost() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let theme_jobs = || -> Vec<bool> {
        events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Job { name, lost, .. } if name.as_str() == "theme" => Some(lost),
                _ => None,
            })
            .collect()
    };
    a.ui.theme_job = None;
    let long_ago = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(4));
    a.ui.theme_checked = long_ago.unwrap();
    a.housekeeping(&ctx);
    assert!(a.ui.theme_job.is_some(), "the check runs");
    for _ in 0..2000 {
        if a.ui.theme_job.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.housekeeping(&ctx);
    }
    assert!(a.ui.theme_job.is_none(), "its answer was collected");
    assert!(theme_jobs().is_empty(), "a routine check leaves no trace");

    let dies = || -> crate::theme::Desktop { std::panic::resume_unwind(Box::new("dies")) };
    a.ui.theme_job = Some(crate::jobs::Job::spawn(&ctx, "theme", dies).routine());
    a.ui.theme_checked = std::time::Instant::now();
    for _ in 0..2000 {
        if a.ui.theme_job.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.housekeeping(&ctx);
    }
    assert_eq!(theme_jobs(), [true]);
    stop();
}

#[test]
fn the_sampler_records_a_step_tool_and_window_change_once_without_a_call_at_the_change() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(
        state_events(),
        vec![
            Event::Step {
                step: Code::new("design")
            },
            Event::View3d { on: false }
        ],
        "the first frame says where the session starts"
    );
    // set straight on the state, as any of the many places that change it would
    a.ui.step = patiocnc_core::workflow::Step::Operations;
    frame(&ctx, &mut a, &mut t, vec![]);
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(
        state_events(),
        vec![Event::Step {
            step: Code::new("operations")
        }]
    );

    a.ui.step = patiocnc_core::workflow::Step::Design;
    frame(&ctx, &mut a, &mut t, vec![]);
    let _ = state_events();
    a.canvas.mode = Mode::Rect;
    frame(&ctx, &mut a, &mut t, vec![]);
    frame(&ctx, &mut a, &mut t, vec![]);
    let rect = Code::new(crate::canvas::tool_name(Mode::Rect));
    assert_eq!(
        state_events(),
        vec![Event::CanvasTool {
            tool: rect,
            phase: Phase::Opened
        }]
    );
    a.canvas.mode = Mode::Select;
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(
        state_events(),
        vec![Event::CanvasTool {
            tool: rect,
            phase: Phase::Cancelled
        }],
        "left without an edit: cancelled"
    );

    a.open_tool_window(ToolWin::Array);
    frame(&ctx, &mut a, &mut t, vec![]);
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(
        state_events(),
        vec![Event::ToolWindow {
            window: Code::new("array"),
            phase: Phase::Opened
        }]
    );
    a.close_tool_windows();
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(
        state_events(),
        vec![Event::ToolWindow {
            window: Code::new("array"),
            phase: Phase::Cancelled
        }]
    );
    stop();
}

#[test]
fn a_palette_closed_without_running_anything_is_a_miss() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    a.ui.commands.toggle();
    frame(&ctx, &mut a, &mut t, vec![]);
    a.ui.commands.toggle();
    frame(&ctx, &mut a, &mut t, vec![]);
    let ev = events();
    assert!(ev.contains(&Event::PaletteMiss { escaped: true }), "{ev:?}");
    stop();
}

#[test]
fn clicks_drags_and_scrolls_are_recorded_by_part_of_the_window() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    let _ = events();
    // Aim above the empty-project action menu, at uncovered stock.
    let mid = crate::canvas::central_rect(&ctx).center() - egui::vec2(0., 130.);
    let top = Pos2::new(W / 2.0, 3.0);
    let primary = egui::PointerButton::Primary;
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![egui::Event::PointerMoved(mid), click(mid, primary, true)],
    );
    frame(&ctx, &mut a, &mut t, vec![click(mid, primary, false)]);
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![
            egui::Event::PointerMoved(top),
            click(top, egui::PointerButton::Secondary, true),
        ],
    );
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![click(top, egui::PointerButton::Secondary, false)],
    );
    let wheel = || egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    // a run of scrolling is one scroll
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![egui::Event::PointerMoved(mid), wheel()],
    );
    frame(&ctx, &mut a, &mut t, vec![wheel()]);
    frame(&ctx, &mut a, &mut t, vec![wheel()]);
    let inputs: Vec<(Gesture, &str)> = events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Input { gesture, area } => Some((gesture, area.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        inputs,
        vec![
            (Gesture::Click, "canvas"),
            (Gesture::RightClick, "header"),
            (Gesture::Scroll, "canvas")
        ]
    );
    stop();
}

#[test]
fn a_drag_records_its_start_and_end_in_the_part_it_began() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    let _ = events();
    // Start on uncovered stock, clear of the empty-project action menu.
    let p = crate::canvas::central_rect(&ctx).center() - egui::vec2(0., 130.);
    let primary = egui::PointerButton::Primary;
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![egui::Event::PointerMoved(p), click(p, primary, true)],
    );
    for k in 1..8 {
        frame(
            &ctx,
            &mut a,
            &mut t,
            vec![egui::Event::PointerMoved(
                p + egui::vec2(20.0 * k as f32, 0.0),
            )],
        );
    }
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![click(p + egui::vec2(140.0, 0.0), primary, false)],
    );
    frame(&ctx, &mut a, &mut t, vec![]);
    let drags: Vec<Event> = events()
        .into_iter()
        .filter(|e| {
            matches!(
                e,
                Event::Input {
                    gesture: Gesture::DragStart | Gesture::DragEnd,
                    ..
                }
            )
        })
        .collect();
    let canvas = Code::new("canvas");
    assert_eq!(
        drags,
        vec![
            Event::Input {
                gesture: Gesture::DragStart,
                area: canvas
            },
            Event::Input {
                gesture: Gesture::DragEnd,
                area: canvas
            }
        ]
    );
    stop();
}

#[test]
fn nothing_is_recorded_when_off() {
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    assert!(!is_on());
    a.run_action(&ctx, ActionId::Fit);
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))],
    );
    a.say(crate::app::Level::Info, "x".into());
    assert!(take().is_empty());
    assert_eq!(current_action(), None);
}

#[test]
fn a_worker_crash_waits_for_the_next_frame() {
    start_for_test_with_crashes();
    let file = Code::source_location("/home/someone/PatioCNC/gui/src/trace.rs");
    std::thread::spawn(move || crash(false, file, 12))
        .join()
        .unwrap();
    take_crashes();
    let ev = events();
    assert!(
        ev.contains(&Event::Crash {
            thread: Code::new("worker"),
            file: Code::new("src/trace.rs"),
            line: 12
        }),
        "{ev:?}"
    );
    stop();
}

/// An app with one rectangle, selected.
fn app_with_rect() -> App {
    let mut a = App::new(None);
    a.edit(None, |d| {
        d.loops.clear();
        d.loops.push(patiocnc_core::shapes::new_rect(
            [0.0, 0.0],
            [10.0, 4.0],
            0.0,
            None,
        ));
        patiocnc_core::ids::normalize(d);
    });
    a.doc
        .set_selection([a.doc.data().loops[0].id].into_iter().collect());
    a
}

fn window_events(ev: &[Event]) -> Vec<(&str, Phase)> {
    ev.iter()
        .filter_map(|e| match e {
            Event::ToolWindow { window, phase } => Some((window.as_str(), *phase)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tool_preview_is_not_an_edit_and_closing_after_it_is_a_cancel() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = app_with_rect();
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    let _ = events();
    a.tools.array.open = true;
    frame(&ctx, &mut a, &mut t, vec![]);
    a.tools.array.rows = 3.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    assert!(!a.canvas.ghost.loops.is_empty(), "the preview ran");
    a.tools.array.open = false;
    frame(&ctx, &mut a, &mut t, vec![]);
    let ev = events();
    assert!(
        !ev.iter().any(|e| matches!(e, Event::Edit { .. })),
        "{ev:?}"
    );
    assert_eq!(
        window_events(&ev),
        vec![("array", Phase::Opened), ("array", Phase::Cancelled)]
    );
    stop();
}

#[test]
fn a_tool_applied_from_its_window_is_an_edit_and_closing_after_it_is_applied() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = app_with_rect();
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    let _ = events();
    a.tools.array.open = true;
    a.tools.array.rows = 2.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    assert!(a.run_tool("array", |a| a.array_selection()));
    a.tools.array.open = false;
    frame(&ctx, &mut a, &mut t, vec![]);
    let ev = events();
    assert!(
        ev.iter().any(|e| matches!(
            e,
            Event::Edit {
                outcome: EditOutcome::Changed,
                ..
            }
        )),
        "{ev:?}"
    );
    assert_eq!(
        window_events(&ev),
        vec![("array", Phase::Opened), ("array", Phase::Applied)]
    );
    stop();
}

fn edits(ev: &[Event]) -> Vec<EditOutcome> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Edit { outcome } => Some(*outcome),
            _ => None,
        })
        .collect()
}

/// The selected shapes of `a` moved by one frame of a drag.
fn drag_frame(a: &mut App, dx: f64) {
    let sel = a.doc.selection().clone();
    let r = patiocnc_core::commands::drag_selection(&mut a.doc, &sel, dx, 0.0);
    a.command(r);
}

/// A window with one selected rectangle and the pointer pressed where nothing is, so edits made now are frames of a gesture.
fn held() -> (egui::Context, App, f64) {
    let ctx = egui::Context::default();
    let mut a = app_with_rect();
    let mut t = 0.0;
    frame(&ctx, &mut a, &mut t, vec![]);
    press(&ctx, &mut a, &mut t, true);
    let _ = events();
    (ctx, a, t)
}

/// Presses or releases the pointer on the header's empty middle: no control and no drawing under it.
fn press(ctx: &egui::Context, a: &mut App, t: &mut f64, down: bool) {
    let p = Pos2::new(W / 2.0, 3.0);
    let button = click(p, egui::PointerButton::Primary, down);
    frame(ctx, a, t, vec![egui::Event::PointerMoved(p), button]);
}

#[test]
fn a_canvas_drag_is_one_edit() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    a.edit(None, |d| {
        let r = patiocnc_core::shapes::new_rect([50.0, 50.0], [150.0, 150.0], 0.0, None);
        d.loops = vec![r];
        patiocnc_core::ids::normalize(d);
    });
    a.canvas.snap.snap_on = false;
    a.canvas.snap.osnap_on = false;
    a.canvas.fit_pending = false;
    a.canvas.view_touched = true;
    a.canvas.scale = 2.0;
    a.canvas.offset = egui::vec2(0.0, 500.0);
    let mut t = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    let steps = a.doc.history().undo_len();
    let _ = events();
    // the middle of the rectangle's left edge
    let from = crate::canvas::central_rect(&ctx).min
        + a.canvas.offset
        + egui::vec2(50.0, -100.0) * a.canvas.scale;
    let primary = egui::PointerButton::Primary;
    let moved = egui::Event::PointerMoved(from);
    frame(&ctx, &mut a, &mut t, vec![moved]);
    let down = click(from, primary, true);
    frame(&ctx, &mut a, &mut t, vec![down]);
    let mut seen = std::collections::BTreeSet::new();
    for k in 1..=30 {
        let to = egui::Event::PointerMoved(from + egui::vec2(4.0 * k as f32, 0.0));
        frame(&ctx, &mut a, &mut t, vec![to]);
        seen.insert(a.doc.edit_ver());
    }
    assert!(seen.len() > 20, "the shape followed the pointer: {seen:?}");
    let up = click(from + egui::vec2(120.0, 0.0), primary, false);
    frame(&ctx, &mut a, &mut t, vec![up]);
    frame(&ctx, &mut a, &mut t, vec![]);
    assert_eq!(a.doc.history().undo_len(), steps + 1);
    assert_eq!(edits(&events()), [EditOutcome::Changed]);
    stop();
}

#[test]
fn a_gesture_is_recorded_when_it_ends_by_what_it_came_to() {
    start_for_test();
    let (ctx, mut a, mut t) = held();
    // back where it began: no undo step, so nothing changed
    for dx in [1.0, 1.0, -2.0] {
        drag_frame(&mut a, dx);
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    assert!(edits(&events()).is_empty(), "not before it ends");
    press(&ctx, &mut a, &mut t, false);
    assert_eq!(edits(&events()), [EditOutcome::NoOp]);

    // two drags are two edits
    for _ in 0..2 {
        press(&ctx, &mut a, &mut t, true);
        for _ in 0..5 {
            drag_frame(&mut a, 1.0);
            frame(&ctx, &mut a, &mut t, vec![]);
        }
        press(&ctx, &mut a, &mut t, false);
    }
    assert_eq!(edits(&events()), [EditOutcome::Changed; 2]);

    // cancelled: taken back whole
    press(&ctx, &mut a, &mut t, true);
    drag_frame(&mut a, 1.0);
    a.doc.cancel_continuous();
    press(&ctx, &mut a, &mut t, false);
    assert_eq!(edits(&events()), [EditOutcome::NoOp]);
    stop();
}

#[test]
fn a_refusal_and_a_no_op_stay_visible_and_a_held_one_counts_once() {
    start_for_test();
    let (ctx, mut a, mut t) = held();
    let missing = EditOutcome::Refused(Code::new("MissingId"));
    let refuse = |a: &mut App| {
        let e = patiocnc_core::document::edit::EditError::MissingId("shapes");
        a.command::<()>(Err(e));
    };
    for _ in 0..4 {
        refuse(&mut a);
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    assert_eq!(edits(&events()), [missing], "at once, and once");
    press(&ctx, &mut a, &mut t, false);
    assert!(edits(&events()).is_empty());
    refuse(&mut a);
    assert_eq!(
        edits(&events()),
        [missing],
        "the next press is another edit"
    );
    frame(&ctx, &mut a, &mut t, vec![]);

    press(&ctx, &mut a, &mut t, true);
    for _ in 0..4 {
        drag_frame(&mut a, 0.0);
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    press(&ctx, &mut a, &mut t, false);
    assert_eq!(edits(&events()), [EditOutcome::NoOp]);
    stop();
}

#[test]
fn an_undo_of_a_drag_is_not_blamed_on_an_action_run_during_it() {
    use patiocnc_core::usage::{wire::Recording, Session, Summary};
    start_for_test();
    let (ctx, mut a, mut t) = held();
    drag_frame(&mut a, 1.0);
    a.run_action(&ctx, ActionId::Fit);
    // longer than an action's own edits may take (`summary::ACTION_EDIT_MS`)
    std::thread::sleep(std::time::Duration::from_millis(300));
    drag_frame(&mut a, 1.0);
    press(&ctx, &mut a, &mut t, false);
    a.do_undo();
    let events = take();
    stop();
    let i = Info::default();
    let day = journal::today();
    let session = Session::this_build(1, day, i.renderer, i.language, i.units, i.scale_pct);
    let s = Summary::of([&Recording { session, events }]);
    assert_eq!((s.undos, s.edits.changed), (1, 1));
    assert!(s.undo_after.is_empty(), "the undo took back the drag");
}

#[test]
fn a_typed_value_undone_while_its_field_has_the_keyboard_is_an_edit_before_the_undo() {
    start_for_test();
    let (_ctx, mut a, _t) = held();
    drag_frame(&mut a, 1.0);
    a.do_undo();
    let ev: Vec<Event> = events()
        .into_iter()
        .filter(|e| matches!(e, Event::Edit { .. } | Event::Undo))
        .collect();
    let changed = Event::Edit {
        outcome: EditOutcome::Changed,
    };
    assert_eq!(ev, [changed, Event::Undo]);
    stop();
}

/// `tests/data/usage/actions.txt` lists every action's name, for `patio-gcode usage --actions` (the actions nobody ran).
/// `UPDATE_SNAPSHOTS=1` writes it anew when an action is added, renamed or removed.
#[test]
fn the_list_of_action_names_for_the_reports_is_current() {
    let names: String = ACTIONS
        .iter()
        .map(|a| format!("{}\n", action_code(a.id).as_str()))
        .collect();
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/data/usage/actions.txt");
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(&path, &names).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == names,
        "tests/data/usage/actions.txt is out of date: run `UPDATE_SNAPSHOTS=1 cargo test -p patiocnc-gui the_list_of_action_names`"
    );
}

#[test]
fn the_job_card_records_one_panel_action() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    let pos = Pos2::new(80., 80.);
    let primary = egui::PointerButton::Primary;
    frame(
        &ctx,
        &mut a,
        &mut t,
        vec![egui::Event::PointerMoved(pos), click(pos, primary, true)],
    );
    frame(&ctx, &mut a, &mut t, vec![click(pos, primary, false)]);
    let actions: Vec<_> = events()
        .into_iter()
        .filter(|e| matches!(e, Event::Action { .. }))
        .collect();
    stop();
    assert_eq!(
        actions,
        vec![Event::Action {
            action: action_code(ActionId::Stock),
            surface: Surface::Panel,
            refused: false,
        }]
    );
}

#[test]
fn a_click_in_a_side_panel_over_the_canvas_is_in_that_panel() {
    // a window too narrow to dock the project panel draws it over the canvas when asked for
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.0;
    let narrow = 680.0;
    frame_w(&ctx, &mut a, &mut t, vec![], narrow);
    a.ui.reveal_panel(crate::frame::Side::Left);
    frame_w(&ctx, &mut a, &mut t, vec![], narrow);
    frame_w(&ctx, &mut a, &mut t, vec![], narrow);
    assert!(
        a.ui.overlay().is_some(),
        "the panel is drawn over the canvas"
    );
    let _ = events();
    let primary = egui::PointerButton::Primary;
    let inside = Pos2::new(40.0, H / 2.0);
    let beside = Pos2::new(narrow - 40.0, H / 2.0);
    for pos in [inside, beside] {
        frame_w(
            &ctx,
            &mut a,
            &mut t,
            vec![egui::Event::PointerMoved(pos), click(pos, primary, true)],
            narrow,
        );
        frame_w(
            &ctx,
            &mut a,
            &mut t,
            vec![click(pos, primary, false)],
            narrow,
        );
    }
    let areas: Vec<&str> = events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Input { area, .. } => Some(area.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(areas, ["left", "canvas"], "not \"window\"");
    stop();
}

#[test]
fn drawing_docks_use_the_existing_toolbar_area() {
    start_for_test();
    let ctx = egui::Context::default();
    let mut a = App::new(None);
    let mut t = 0.;
    for _ in 0..3 {
        frame(&ctx, &mut a, &mut t, vec![]);
    }
    let _ = events();
    let drawing = crate::canvas::central_rect(&ctx);
    for p in [
        drawing.left_top() + egui::vec2(-20., 20.),
        drawing.center_top() - egui::vec2(0., 20.),
    ] {
        frame(
            &ctx,
            &mut a,
            &mut t,
            vec![
                egui::Event::PointerMoved(p),
                click(p, egui::PointerButton::Primary, true),
            ],
        );
        frame(
            &ctx,
            &mut a,
            &mut t,
            vec![click(p, egui::PointerButton::Primary, false)],
        );
        assert!(events().contains(&Event::Input {
            gesture: Gesture::Click,
            area: Code::new("toolbar")
        }));
    }
    stop();
}
