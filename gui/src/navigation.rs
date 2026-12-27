//! Shared drawing and preview navigation. A press owns the whole Space drag,
//! including the release frame, so tools never receive half a gesture.
use egui::{Context, Id, Key, MouseWheelSource as Source, PointerButton, Response, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Automatic,
    Mouse,
    Trackpad,
}

impl Mode {
    pub fn hint(self) -> &'static str {
        use patiocnc_core::i18n::tr;
        if self == Self::Trackpad || (self == Self::Automatic && cfg!(target_os = "macos")) {
            tr("Pan with two fingers or Space + drag. Pinch to zoom.")
        } else {
            tr("Pan with Space + drag. Zoom with the wheel or pinch.")
        }
    }

    fn label(self) -> &'static str {
        use patiocnc_core::i18n::tr;
        match self {
            Self::Automatic => tr("Automatic"),
            Self::Mouse => tr("Mouse"),
            Self::Trackpad => tr("Trackpad"),
        }
    }

    pub fn choose(&mut self, ui: &mut egui::Ui, width: f32) {
        egui::ComboBox::from_id_salt("navigation")
            .width(width)
            .selected_text(self.label())
            .show_ui(ui, |ui| {
                for mode in [Self::Automatic, Self::Mouse, Self::Trackpad] {
                    ui.selectable_value(self, mode, mode.label());
                }
            });
    }
}

pub struct Motion {
    pub pan: Vec2,
    pub zoom: f32,
    pub captured: bool,
}

fn scroll(mode: Mode, source: Option<Source>, delta: Vec2, pinch: f32) -> (Vec2, f32) {
    if (pinch - 1.).abs() > 1e-4 {
        return (Vec2::ZERO, pinch);
    }
    let pan = match source {
        Some(Source::Wheel) => false,
        Some(Source::Trackpad | Source::Momentum) => mode != Mode::Mouse,
        _ => mode == Mode::Trackpad,
    };
    if pan {
        (delta, 1.)
    } else {
        (Vec2::ZERO, (delta.y * 0.0015).exp())
    }
}

/// The view under the pointer, noted by [`read`]. A pan by a button that runs in it is noted under [`button_pan`].
fn view(ctx: &Context) -> Option<Id> {
    ctx.data(|d| d.get_temp(Id::unique("pan view")))
}

fn space_pan(view: Id) -> Id {
    view.with("space pan")
}

fn button_pan(view: Id) -> Id {
    view.with("button pan")
}

/// Whether the widget is in a panel or in a window one works beside. In a dialog Space stays the key that ticks and presses.
fn beside(ctx: &Context, widget: Id) -> bool {
    let Some(layer) = ctx.read_response(widget).map(|r| r.layer_id) else {
        return false;
    };
    let windows = [
        crate::frame::overlay_id(),
        crate::checkui::list::id(),
        crate::editcurve::id(),
    ];
    layer.order == egui::Order::Background || windows.contains(&layer.id)
}

/// Before anything of the frame is drawn or reads the keys: Space over a view is for its pan, and Esc during a pan ends that only.
fn own_keys(ctx: &Context) {
    let Some(view) = view(ctx) else { return };
    // egui clicks the button that has the focus on Space, and again on each repeat
    let over = ctx.read_response(view).is_some_and(|r| r.hovered());
    if over && ctx.input(|i| i.key_pressed(Key::Space)) && !ctx.text_edit_focused() {
        if let Some(id) = ctx.memory(|m| m.focused()).filter(|id| beside(ctx, *id)) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    if !ctx.input(|i| i.key_pressed(Key::Escape)) {
        return;
    }
    let last = ctx.cumulative_frame_nr().saturating_sub(1);
    // the view may be gone before it saw the button come up
    let down = ctx.input(|i| i.pointer.primary_down());
    let panning = ctx.data_mut(|d| {
        let by_space = d.get_temp::<(bool, bool)>(space_pan(view));
        if down && by_space.is_some_and(|(held, _)| held) {
            // the rest of the press does nothing, and goes to no tool
            d.insert_temp(space_pan(view), (true, true));
            return true;
        }
        d.get_temp::<u64>(button_pan(view))
            .is_some_and(|f| f >= last)
    });
    if panning {
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    }
}

pub fn begin_frame(ctx: &Context) {
    own_keys(ctx);
    // Forget the previous owner when another panel receives a fresh finger scroll.
    if ctx.input(|i| i.scroll_source() == Some(Source::Trackpad)) {
        ctx.data_mut(|d| d.remove::<Id>(Id::unique("scroll owner")));
    }
}

pub fn read(resp: &Response, mode: Mode, can_start: bool) -> Motion {
    let ctx = &resp.ctx;
    let key = space_pan(resp.id);
    if resp.hovered() {
        ctx.data_mut(|d| d.insert_temp(Id::unique("pan view"), resp.id));
    }
    if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) {
        let now = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(button_pan(resp.id), now));
    }
    let (pressed, down, space, focused) = ctx.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.key_down(Key::Space),
            i.focused,
        )
    });
    let start = can_start
        && space
        && resp.is_pointer_button_down_on()
        && !ctx.egui_wants_keyboard_input()
        && !crate::widgets::any_popup_open(ctx)
        && crate::csd::top_dialog(ctx).is_none();
    let (captured, stopped) = ctx.data_mut(|d| {
        let (held, stopped) = if pressed {
            (start, false)
        } else {
            d.get_temp::<(bool, bool)>(key).unwrap_or_default()
        };
        d.insert_temp(key, (held && down && focused, stopped));
        (held, stopped || !focused)
    });
    let mut pan = Vec2::ZERO;
    let mut zoom = 1.;
    // the system sends the wheel to the window under the pointer, also when another one has the focus
    if resp.hovered() {
        let (source, delta, pinch) =
            ctx.input(|i| (i.scroll_source(), i.smooth_scroll_delta, i.zoom_delta()));
        let owner = Id::unique("scroll owner");
        if source == Some(Source::Trackpad) {
            ctx.data_mut(|d| d.insert_temp(owner, resp.id));
        }
        if source != Some(Source::Momentum)
            || ctx.data(|d| d.get_temp::<Id>(owner)) == Some(resp.id)
        {
            (pan, zoom) = scroll(mode, source, delta, pinch);
        }
    }
    if captured && !stopped {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        pan += resp.drag_delta();
    }
    Motion {
        pan,
        zoom,
        captured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_switch_and_modifier_zoom() {
        let d = Vec2::new(14., -32.);
        for source in [Source::Trackpad, Source::Momentum] {
            assert_eq!(scroll(Mode::Automatic, Some(source), d, 1.), (d, 1.));
            assert!(scroll(Mode::Mouse, Some(source), d, 1.).1 < 1.);
        }
        for mode in [Mode::Automatic, Mode::Mouse, Mode::Trackpad] {
            assert!(scroll(mode, Some(Source::Wheel), d, 1.).1 < 1.);
            assert_eq!(
                scroll(mode, Some(Source::Trackpad), d, 1.2),
                (Vec2::ZERO, 1.2)
            );
        }
        assert_eq!(scroll(Mode::Trackpad, None, d, 1.), (d, 1.));
        assert!(scroll(Mode::Automatic, None, d, 1.).1 < 1.);
    }

    #[test]
    fn a_window_without_the_focus_zooms_and_keeps_its_momentum() {
        use egui::{Event, Modifiers, MouseWheelUnit, RawInput, Sense, TouchPhase};
        let ctx = Context::default();
        let mut moved = vec![];
        for source in [
            Source::Wheel,
            Source::Wheel,
            Source::Trackpad,
            Source::Momentum,
        ] {
            let events = vec![
                Event::PointerMoved(egui::pos2(40., 40.)),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: Vec2::new(0., 1.),
                    phase: TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                    source,
                },
            ];
            let input = RawInput {
                focused: false,
                events,
                ..Default::default()
            };
            let _ = crate::headless::run_ui(&ctx, input, |ui| {
                begin_frame(ui.ctx());
                let resp = ui.allocate_response(Vec2::splat(200.), Sense::click_and_drag());
                let m = read(&resp, Mode::Automatic, true);
                moved.push((m.zoom > 1., m.pan.y > 0.));
            });
        }
        assert_eq!(moved[1..], [(true, false), (false, true), (false, true)]);
    }

    #[test]
    fn space_must_precede_the_press_and_release_is_swallowed() {
        use egui::{Event, Modifiers, PointerButton, RawInput, Sense};
        let ctx = Context::default();
        let pos = egui::pos2(40., 40.);
        let frame = |events: Vec<Event>| {
            let mut captured = false;
            let _ = crate::headless::run_ui(
                &ctx,
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    let resp = ui.allocate_response(Vec2::splat(200.), Sense::click_and_drag());
                    captured = read(&resp, Mode::Automatic, true).captured;
                },
            );
            captured
        };
        let space = |pressed| Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mouse = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos)]);
        assert!(!frame(vec![mouse(true)]));
        assert!(!frame(vec![space(true)]));
        assert!(!frame(vec![mouse(false)]));
        assert!(frame(vec![mouse(true)]));
        assert!(frame(vec![space(false)]));
        assert!(frame(vec![mouse(false)]));
        assert!(!frame(vec![]));
    }

    /// Esc ends a pan and goes no further, but only while the button is down: the view may be gone before it saw it come up.
    #[test]
    fn a_pan_has_esc_until_the_button_is_up() {
        use egui::{Event, Modifiers, PointerButton, RawInput, Sense};
        let pos = egui::pos2(40., 40.);
        let key = |key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mouse = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for up in [false, true] {
            let ctx = Context::default();
            // whether something else in the window gets Esc
            let frame = |events: Vec<Event>, shown: bool| {
                let input = RawInput {
                    events,
                    ..Default::default()
                };
                let mut esc = false;
                let _ = crate::headless::run_ui(&ctx, input, |ui| {
                    begin_frame(ui.ctx());
                    esc = ui.input(|i| i.key_pressed(Key::Escape));
                    if shown {
                        let sense = Sense::click_and_drag();
                        let resp = ui.allocate_response(Vec2::splat(200.), sense);
                        read(&resp, Mode::Automatic, true);
                    }
                });
                esc
            };
            frame(vec![Event::PointerMoved(pos)], true);
            frame(vec![key(Key::Space)], true);
            frame(vec![mouse(true)], true);
            frame(vec![Event::PointerMoved(pos + Vec2::splat(20.))], true);
            if up {
                frame(vec![mouse(false)], false);
            }
            assert_eq!(frame(vec![key(Key::Escape)], !up), up);
        }
    }
}
