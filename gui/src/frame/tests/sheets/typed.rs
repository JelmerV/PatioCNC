//! A number that is typed and not entered, and then a click, at any frame rate: with slow frames what is typed and the press come
//! together, and more is typed while a press still waits.
use super::*;
use egui::{Event, PointerButton, Pos2};

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}
fn text(t: &str) -> Event {
    Event::Text(t.into())
}
fn key(key: egui::Key) -> Event {
    press(key, egui::Modifiers::NONE)
}
fn raw(by: egui::Vec2) -> Event {
    Event::MouseMoved(by)
}

/// The width and height of each sheet.
fn sizes(rig: &Rig) -> Vec<(f64, f64)> {
    let all = sheets::all(rig.app.doc.data());
    all.iter().map(|s| (s.stock.w, s.stock.h)).collect()
}

/// Two sheets of 200 × 100 mm, of which the first is active, and `typed` in its width.
fn typing(typed: &str) -> Rig {
    let mut rig = rig(2, 1.);
    rig.app.pick_sheet(Default::default());
    rig.settle();
    rig.type_over("w", typed);
    rig
}

fn field(rig: &Rig, key: &str) -> Pos2 {
    let id = crate::fields::row::drawn_at(egui::Id::unique(key));
    let at = rig.ctx.data(|d| d.get_temp::<(Rect, Option<Rect>)>(id));
    at.expect("the row").0.center()
}

/// Draws frames `step` ms apart, each with what came since the one before it (at so many ms), and some more.
fn play(rig: &mut Rig, step: f64, events: &[(f64, Event)]) {
    let (mut t, mut left) = (0., events);
    while !left.is_empty() {
        t += step;
        let n = left.iter().take_while(|e| e.0 <= t).count();
        // (`frame` counts 0.1 s)
        rig.time += step / 1000. - 0.1;
        rig.frame(left[..n].iter().map(|e| e.1.clone()).collect());
        left = &left[n..];
    }
    rig.settle();
    rig.settle();
}

/// What came in the frame of the press, before it, is for the field: a digit, a deleted one, and the key that ends the typing.
#[test]
fn what_comes_with_the_press_is_typed_first() {
    use egui::Key::{Backspace, Enter, Escape, Tab};
    for (last, width) in [
        (vec![text("0")], 220.),
        (vec![text("0"), text(".5")], 220.5),
        (vec![text("0"), text("1"), key(Backspace)], 220.),
        (vec![text("0"), key(Enter)], 220.),
        (vec![text("0"), key(Tab)], 220.),
        (vec![text("0"), key(Escape)], 200.),
    ] {
        for together in [true, false] {
            let mut rig = typing("22");
            let to = rig.in_navigator("Sheet 2").unwrap();
            let mut events = last.clone();
            events.extend([Event::PointerMoved(to), button(to, true)]);
            if together {
                events.push(button(to, false));
                rig.frame(events);
            } else {
                rig.frame(events);
                rig.frame(vec![button(to, false)]);
            }
            rig.settle();
            rig.settle();
            assert_eq!(sizes(&rig), [(width, 100.), (200., 100.)], "{last:?}");
            assert!(!rig.app.active_sheet().is_none(), "the click counts");
        }
    }
}

/// A number, a second one in the next field and a click on another sheet, from 60 frames per second down to 5: the first press can
/// still wait when the second comes.
#[test]
fn two_numbers_and_a_click_at_any_frame_rate() {
    for fps in [60., 30., 25., 20., 15., 12., 10., 8., 5.] {
        for gap in [60., 130.] {
            let mut rig = typing("220");
            let (h, to) = (field(&rig, "h"), rig.in_navigator("Sheet 2").unwrap());
            let step = 1000. / fps;
            let mut events = vec![
                (1., Event::PointerMoved(h)),
                (20., button(h, true)),
                (80., button(h, false)),
            ];
            // a clicked field takes text from the second frame on, also without anything that waits
            let mut t = 80. + f64::max(120., 2.2 * step);
            for c in ["2", "3", "0"] {
                events.push((t, text(c)));
                t += gap;
            }
            // the mouse goes there while the last digits still come
            t -= gap;
            for i in 1..=20 {
                t += 4.;
                let at = h + (to - h) * (i as f32 / 20.);
                events.push((t, Event::PointerMoved(at)));
                events.push((t, raw((to - h) / 20.)));
            }
            events.push((t + 5., button(to, true)));
            events.push((t + 70., button(to, false)));
            play(&mut rig, step, &events);
            let want = [(220., 230.), (200., 100.)];
            assert_eq!(sizes(&rig), want, "{fps} per second, {gap} ms");
            assert!(!rig.app.active_sheet().is_none());
        }
    }
}

/// With one sheet too: the last digit comes shortly before the press on the next field, and that field takes what is typed soon after.
#[test]
fn no_digit_is_lost_between_two_fields() {
    for fps in [60., 30., 15., 10., 5.] {
        for after in [5., 20., 60.] {
            for phase in [0., 0.4, 0.8] {
                let mut rig = rig(1, 1.);
                rig.type_over("w", "2");
                let h = field(&rig, "h");
                let step = 1000. / fps;
                let t = step * (1. + phase);
                let up = t + after + 50.;
                let next = up + 2.2 * step;
                let events = [
                    (t, text("2")),
                    (t, text("0")),
                    (t + after, Event::PointerMoved(h)),
                    (t + after, button(h, true)),
                    (up, button(h, false)),
                    (next, text("2")),
                    (next + 40., text("3")),
                    (next + 80., text("0")),
                    (next + 90., key(egui::Key::Enter)),
                ];
                play(&mut rig, step, &events);
                let at = format!("{fps} per second, {after} ms, {phase}");
                assert_eq!(sizes(&rig), [(220., 230.)], "{at}");
            }
        }
    }
}

/// A drag that ends the typing follows the mouse, also when the mouse says how far it moved as well, and when frames are drawn twice.
#[test]
fn a_drag_from_a_number_does_not_lag() {
    for twice in [false, true] {
        let mut rig = typing("220");
        let place = |rig: &Rig| patiocnc_core::shapes::bbox(&rig.app.doc.data().loops[0]).unwrap();
        let b = place(&rig);
        let canvas = &rig.app.canvas;
        let at = egui::vec2(b[0] as f32, -((b[1] + b[3]) / 2.) as f32);
        let from = crate::canvas::central_rect(&rig.ctx).min + canvas.offset + at * canvas.scale;
        let by = egui::vec2(3., 0.);
        let mut p = from;
        for i in 0..40 {
            let events = match i {
                0 => vec![Event::PointerMoved(from), button(from, true)],
                _ => {
                    p += by;
                    vec![Event::PointerMoved(p), raw(by)]
                }
            };
            rig.time += 0.016;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(rig.width, rig.height),
                )),
                time: Some(rig.time),
                events,
                ..Default::default()
            };
            let (app, mut again) = (&mut rig.app, twice);
            let _ = crate::headless::run_ui(&rig.ctx, input, |ui| {
                app.ui_frame(ui);
                if std::mem::take(&mut again) {
                    ui.ctx().request_discard("a second time");
                }
            });
            let seen = rig.ctx.input(|i| i.pointer.latest_pos()).unwrap();
            let behind = (p.x - seen.x) / by.x;
            assert!(behind <= if i < 8 { 7. } else { 0. }, "{i}: {behind}");
        }
        rig.frame(vec![button(p, false)]);
        rig.settle();
        assert!(!rig.app.canvas.dragging());
        assert_eq!(sizes(&rig)[0].0, 220.);
        assert!(place(&rig)[0] > b[0], "the part is moved");
    }
}

/// Two clicks in a row are a double click, also in one frame; a finger works as the mouse; and when the button's release is never told
/// the next click works.
#[test]
fn other_presses_wait_as_well() {
    let row = |rig: &Rig| rig.in_navigator("Sheet 2").unwrap();
    for one in [false, true] {
        let mut rig = typing("220");
        let (to, scale) = (row(&rig), rig.app.canvas.scale);
        let clicks = [true, false, true, false].map(|p| button(to, p));
        rig.frame(vec![Event::PointerMoved(to)]);
        match one {
            true => rig.frame(clicks.to_vec()),
            false => clicks.into_iter().for_each(|e| rig.frame(vec![e])),
        }
        rig.settle();
        rig.settle();
        assert_eq!(sizes(&rig)[0].0, 220.);
        assert_ne!(rig.app.canvas.scale, scale, "it zooms to the sheet");
    }
    let mut rig = typing("220");
    let to = row(&rig);
    let touch = |phase| Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos: to,
        force: None,
    };
    let start = touch(egui::TouchPhase::Start);
    rig.frame(vec![start, Event::PointerMoved(to), button(to, true)]);
    let end = touch(egui::TouchPhase::End);
    rig.frame(vec![end, button(to, false), Event::PointerGone]);
    rig.settle();
    rig.settle();
    assert_eq!(sizes(&rig), [(220., 100.), (200., 100.)]);
    assert!(!rig.app.active_sheet().is_none());

    let mut rig = typing("220");
    rig.frame(vec![button(to, true)]);
    rig.frame(vec![Event::PointerGone, Event::WindowFocused(false)]);
    rig.settle();
    assert_eq!(sizes(&rig)[0].0, 220.);
    rig.click(to);
    assert!(!rig.app.active_sheet().is_none());
}

/// *Undo* is off until there is a number to take back: the click on it comes when it is drawn on.
#[test]
fn a_first_number_can_be_undone_at_once() {
    let mut rig = Rig::new(1354., 1.);
    rig.app.ui.step = Step::Design;
    rig.settle();
    let before = sizes(&rig);
    assert_eq!(rig.app.doc.history().undo_len(), 0);
    rig.type_over("w", "222");
    let r = rig.header().undo.unwrap();
    let to = r.center() - egui::vec2(r.width() / 4., 0.);
    rig.frame(vec![Event::PointerMoved(to), button(to, true)]);
    rig.frame(vec![button(to, false)]);
    rig.settle();
    rig.settle();
    assert_eq!(rig.app.doc.history().redo_len(), 1);
    assert_eq!(sizes(&rig), before);
}

/// Tab soon after the click that ends a number goes on from the clicked field, also while that click still waits.
#[test]
fn tab_after_the_click_goes_on_from_the_clicked_field() {
    for fps in [60., 30., 20., 10.] {
        for after in [60., 100., 150., 200., 400.] {
            let mut rig = rig(1, 1.);
            rig.type_over("w", "170");
            let h = field(&rig, "h");
            let step = 1000. / fps;
            // (a clicked field takes what comes from the second frame on, also without anything that waits)
            let tab = 80. + f64::max(after, 2.2 * step);
            let events = [
                (1., Event::PointerMoved(h)),
                (20., button(h, true)),
                (80., button(h, false)),
                (tab, key(egui::Key::Tab)),
                (tab + 2.2 * step + 60., text("23")),
                (tab + 2.2 * step + 120., key(egui::Key::Enter)),
            ];
            play(&mut rig, step, &events);
            let t = rig.app.doc.data().stock.t;
            let got = (sizes(&rig), t);
            assert_eq!(
                got,
                (vec![(170., 100.)], 23.),
                "{fps} per second, {after} ms"
            );
        }
    }
}
