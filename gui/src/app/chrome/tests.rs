use crate::app::App;
use eframe::egui::{self, Event, Key, Modifiers};

struct Screen {
    app: App,
    ctx: egui::Context,
    time: f64,
    size: egui::Vec2,
}

impl Screen {
    fn new() -> Self {
        Self {
            app: App::new(None),
            ctx: crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE),
            time: 0.0,
            size: egui::vec2(1354.0, 640.0),
        }
    }
    fn frames(&mut self, n: usize, events: Vec<Event>) {
        for i in 0..n {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                time: Some(self.time),
                events: if i == 0 { events.clone() } else { vec![] },
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        }
    }
    fn esc(&mut self) {
        self.press(Key::Escape);
    }
    fn press(&mut self, key: Key) {
        let key = Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frames(3, vec![key]);
    }
}

type Flag = fn(&mut App) -> &mut bool;
type Open<'a> = &'a dyn Fn(&mut App);

#[test]
fn escape_closes_every_window_that_has_nothing_to_cancel() {
    let windows: [(&str, Flag); 8] = [
        ("tool library", |a| &mut a.ui.win.tools),
        ("machines", |a| &mut a.ui.win.machines),
        ("preferences", |a| &mut a.ui.win.prefs),
        ("history", |a| &mut a.ui.win.history),
        ("updates", |a| &mut a.ui.updater.open),
        ("shortcuts", |a| &mut a.ui.win.shortcuts),
        ("about", |a| &mut a.ui.win.about),
        ("usage", |a| &mut a.ui.usage.open),
    ];
    for (name, open) in windows {
        let mut s = Screen::new();
        *open(&mut s.app) = true;
        s.frames(4, vec![]);
        assert!(*open(&mut s.app), "{name} stays open by itself");
        s.esc();
        assert!(!*open(&mut s.app), "{name}");
    }
}

#[test]
fn escape_closes_one_window_at_a_time() {
    let mut s = Screen::new();
    s.app.ui.win.tools = true;
    s.frames(4, vec![]);
    s.app.libs.ready_open = true;
    s.frames(4, vec![]);
    s.esc();
    assert!(!s.app.libs.ready_open && s.app.ui.win.tools);
    s.esc();
    assert!(!s.app.ui.win.tools);
}

#[test]
fn every_window_stays_whole_below_the_header() {
    let windows: [(&str, Flag); 9] = [
        ("Tool library", |a| &mut a.ui.win.tools),
        ("Machines", |a| &mut a.ui.win.machines),
        ("Preferences", |a| &mut a.ui.win.prefs),
        ("History", |a| &mut a.ui.win.history),
        ("Keyboard shortcuts", |a| &mut a.ui.win.shortcuts),
        ("About PatioCNC", |a| &mut a.ui.win.about),
        ("Estimated time", |a| &mut a.ui.win.time),
        ("Export G-code", |a| &mut a.ui.win.export),
        ("Before you export", |a| &mut a.ui.win.export_warn),
    ];
    let job = include_str!("../../../../tests/data/hardware_m0_aircut.project.json");
    let mut bad = vec![];
    for (title, open) in windows {
        for width in [1354.0, 960.0, 680.0] {
            // the two columns of its form need more
            if title == "Machines" && width < 900.0 {
                continue;
            }
            let mut s = Screen::new();
            s.size.x = width;
            let job = patiocnc_core::load_project(job).unwrap();
            s.app.doc.replace(job, String::new());
            s.app.regenerate();
            s.app.finish_checks();
            *open(&mut s.app) = true;
            s.frames(6, vec![]);
            let id = crate::csd::window_layer(title).id;
            let Some(at) = s.ctx.memory(|m| m.area_rect(id)) else {
                bad.push(format!("{title} is not shown"));
                continue;
            };
            let room = crate::csd::dialog_bounds(&s.ctx).expand(0.5);
            if !room.contains_rect(at) {
                bad.push(format!("{title} at {width}: {at:?} outside {room:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The windows that bring something in keep Cancel and the button beside it on screen: only what is above them scrolls.
#[test]
fn the_buttons_of_an_import_stay_on_screen() {
    use crate::imagechoice::Pick;
    let picture = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/data/sketch.png");
    let windows: [(&str, Open<'_>); 3] = [
        ("Import", &|a| a.import_picture_as(picture, Pick::Trace)),
        ("Import", &|a| a.import_picture_as(picture, Pick::Photo)),
        ("Place", &|a| {
            a.tools.text.open = true;
            a.canvas.mode = crate::app::Mode::Text;
            for s in ["spacing", "layout", "position", "shadow"] {
                a.tools.text.sections.insert(s.into());
            }
        }),
    ];
    for (i, (go, open)) in windows.iter().enumerate() {
        let mut s = Screen::new();
        open(&mut s.app);
        s.frames(8, vec![]);
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, s.size)),
            time: Some(s.time + 0.1),
            ..Default::default()
        };
        let out = crate::headless::run_ui(&s.ctx, input, |ui| s.app.ui_frame(ui));
        for name in ["Cancel", go] {
            let whole = out.shapes.iter().any(|c| match &c.shape {
                egui::Shape::Text(t) => {
                    t.galley.text() == name && c.clip_rect.contains_rect(t.visual_bounding_rect())
                }
                _ => false,
            });
            assert!(whole, "window {i}: {name} is cut off");
        }
    }
}

/// Enter does what the window is for, once it is there; while one of its controls has the keyboard it is for that control.
#[test]
fn enter_confirms_a_window_unless_a_control_has_the_keyboard() {
    let run = |focus: Option<&str>, frames: usize| {
        let ctx = crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE);
        let mut seen = crate::csd::Footer::default();
        let mut text = String::new();
        for i in 0..=frames {
            let key = Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            let input = egui::RawInput {
                time: Some(i as f64 * 0.1),
                events: if i == frames { vec![key] } else { vec![] },
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                egui::Window::new("d").show(ui.ctx(), |ui| {
                    let field = ui.text_edit_singleline(&mut text);
                    if focus == Some("field") && i < frames {
                        field.request_focus();
                    }
                    let go = egui::Button::new("Go");
                    let now = crate::csd::footer(ui, go, None, "Cancel");
                    seen.go |= now.go;
                    seen.leave |= now.leave;
                });
            });
        }
        seen.go
    };
    assert!(run(None, 3));
    assert!(!run(None, 0), "the Enter that opened it");
    assert!(!run(Some("field"), 3), "it ends the typing");
}
