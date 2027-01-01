use super::*;
use crate::app::App;
use eframe::egui::{self, Event, Key, Modifiers};

struct Screen {
    app: App,
    ctx: egui::Context,
    time: f64,
}

impl Screen {
    fn new() -> Self {
        Self {
            app: App::new(None),
            ctx: crate::fields::number::tests::styled(crate::theme::DEFAULT_FONT_SIZE),
            time: 0.0,
        }
    }
    fn frames(&mut self, n: usize, events: Vec<Event>) {
        for i in 0..n {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1354.0, 640.0),
                )),
                time: Some(self.time),
                events: if i == 0 { events.clone() } else { vec![] },
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&self.ctx, input, |ui| self.app.ui_frame(ui));
        }
    }
    fn esc(&mut self) {
        let key = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        self.frames(3, vec![key]);
    }
}

type Flag = fn(&mut App) -> &mut bool;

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
