//! A typed number is stored before the click that ends it does anything.
//!
//! egui takes the keyboard from a field when the click elsewhere ends, and tells the field when it is drawn next. What is drawn before it
//! can have changed by then what the field is about: another sheet is active, another shape is selected, the step before is undone, or the
//! field is not drawn at all. So a press beside a field with a number being typed waits three frames. The first has what came before the
//! press, such as the last digit, and the field lets go of the keyboard at its end. In the second the field stores its number, in the third
//! the window is drawn with it, and then the press is for what is under the pointer.
//!
//! What follows the press keeps its order behind it, in a queue of frames that all input goes through. So a number that is typed while
//! there is something in the queue is stored before the click that ends it as well.
use eframe::egui::{self, Event, Id, LayerId, Rect, TouchPhase};
use std::collections::VecDeque;

/// The number field that has the keyboard.
#[derive(Clone, Copy)]
struct Typing {
    frame: u64,
    /// The text in it.
    id: Id,
    layer: LayerId,
    /// The field with its arrows, as far as it is seen.
    rect: Rect,
}

/// Whether the pointer at most moved in this frame.
fn quiet(events: &[Event]) -> bool {
    let moved = |e: &Event| {
        matches!(
            e,
            Event::PointerMoved(_)
                | Event::MouseMoved(_)
                | Event::Touch {
                    phase: TouchPhase::Move,
                    ..
                }
        )
    };
    events.iter().all(moved)
}

#[derive(Default)]
struct TypedFirst {
    typing: Option<Typing>,
    /// What came and is not given to the window yet, by the frames it came in.
    queue: VecDeque<Vec<Event>>,
    /// The first of the queue begins with a press that has waited.
    waited: bool,
    /// The window is given nothing up to this frame.
    until: u64,
    lets_go: Option<Id>,
}

/// Whether something is in the queue, so that what comes now is given to the window later.
pub(crate) fn waiting(ctx: &egui::Context) -> bool {
    ctx.with_plugin(|p: &mut TypedFirst| !p.queue.is_empty()) == Some(true)
}

/// The number in the field `rect` is being typed in this frame.
pub(super) fn typing(ui: &egui::Ui, id: Id, rect: Rect) {
    let ctx = ui.ctx();
    ctx.add_plugin(TypedFirst::default());
    let typing = Typing {
        frame: ctx.cumulative_frame_nr(),
        id,
        layer: ui.layer_id(),
        rect: rect.intersect(ui.clip_rect()),
    };
    ctx.with_plugin(|p: &mut TypedFirst| p.typing = Some(typing));
}

impl Typing {
    /// Whether `event` is a press on another thing than the field.
    fn ended_by(&self, ctx: &egui::Context, event: &Event) -> bool {
        match event {
            Event::PointerButton {
                pos, pressed: true, ..
            } => !self.rect.contains(*pos) || ctx.layer_id_at(*pos) != Some(self.layer),
            _ => false,
        }
    }
}

impl TypedFirst {
    /// The next frame of the queue. Quiet ones are taken together, so that nothing stays behind for long. One of them stays between two
    /// others: a drag begins in the frame after its press, and a clicked field does not take what comes in the one after its click.
    fn next(&mut self) -> Vec<Event> {
        let mut events = self.queue.pop_front().unwrap_or_default();
        while quiet(&events) && self.queue.front().is_some_and(|f| quiet(f)) {
            events.extend(self.queue.pop_front().unwrap_or_default());
        }
        events
    }

    /// The number field that is being typed in when frame `now` begins.
    fn typing_in(&self, ctx: &egui::Context, now: u64) -> Option<Typing> {
        let has_keys = |t: &Typing| ctx.memory(|m| m.has_focus(t.id));
        (self.typing).filter(|t| now.saturating_sub(t.frame) <= 1 && has_keys(t))
    }
}

impl egui::Plugin for TypedFirst {
    fn debug_name(&self) -> &'static str {
        "typed_first"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let now = ctx.cumulative_frame_nr();
        let late = !self.queue.is_empty();
        self.queue.push_back(std::mem::take(&mut input.events));
        if now > self.until {
            input.events = self.next();
            // it waits once. That is only a safeguard, for a field that would take the keyboard again by itself
            let waited = usize::from(std::mem::take(&mut self.waited));
            if let Some(typing) = self.typing_in(ctx, now) {
                let ends = |e: &Event| typing.ended_by(ctx, e);
                if let Some(k) = input.events.iter().skip(waited).position(ends) {
                    let rest = input.events.split_off(waited + k);
                    self.queue.push_front(rest);
                    self.waited = true;
                    self.until = now + 2;
                    self.lets_go = Some(typing.id);
                }
            }
            if late {
                crate::csd::tab_keys(ctx, input);
            }
        }
        if !self.queue.is_empty() {
            ctx.request_repaint();
        }
    }

    fn on_end_pass(&mut self, ui: &mut egui::Ui) {
        if let Some(id) = self.lets_go.take() {
            ui.ctx().memory_mut(|m| m.surrender_focus(id));
        }
    }
}
