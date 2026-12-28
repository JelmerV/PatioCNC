//! A typed number is stored before the click that ends it does anything.
//!
//! egui takes the keyboard from a field when the click elsewhere ends, and tells the field when it is drawn next. What is drawn before it
//! can have changed by then what the field is about: another sheet is active, another shape is selected, the step before is undone, or the
//! field is not drawn at all. So a press beside a field with a number being typed waits two frames. In the first the field lets go of the
//! keyboard and stores its number, in the second the window is drawn with it, and the press is for what is under the pointer then.
//! What follows the press keeps its order behind it.
use eframe::egui::{self, Event, Id, LayerId, Rect};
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

#[derive(Default)]
struct TypedFirst {
    typing: Option<Typing>,
    /// A press and all that came after it, by the frames it came in: a drag stays one.
    held: VecDeque<Vec<Event>>,
    /// The first of them is for a frame after this one.
    until: u64,
    lets_go: Option<Id>,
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
    /// What came in the first of the held frames. Frames in which the pointer only moved become one, so that nothing stays behind for long.
    fn next(&mut self) -> Vec<Event> {
        let moves = |f: &Vec<Event>| f.iter().all(|e| matches!(e, Event::PointerMoved(_)));
        let mut events = self.held.pop_front().unwrap_or_default();
        if moves(&events) {
            while self.held.front().is_some_and(moves) {
                events.extend(self.held.pop_front().unwrap_or_default());
            }
        }
        if self.held.iter().all(Vec::is_empty) {
            self.held.clear();
        }
        events
    }
}

impl egui::Plugin for TypedFirst {
    fn debug_name(&self) -> &'static str {
        "typed_first"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        let now = ctx.cumulative_frame_nr();
        if !self.held.is_empty() {
            // empty frames too: a drag begins in the one after its press
            self.held.push_back(std::mem::take(&mut input.events));
            if now > self.until {
                input.events = self.next();
                // a frame can be drawn twice
                self.until = now;
            }
            ctx.request_repaint();
            return;
        }
        let has_keys = |t: &Typing| ctx.memory(|m| m.has_focus(t.id));
        let there = (self.typing).filter(|t| now.saturating_sub(t.frame) <= 1 && has_keys(t));
        let Some(typing) = there else { return };
        if let Some(k) = (input.events.iter()).position(|e| typing.ended_by(ctx, e)) {
            self.held = [input.events.split_off(k)].into();
            self.until = now + 1;
            self.lets_go = Some(typing.id);
        }
    }

    fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
        if let Some(id) = self.lets_go.take() {
            ui.ctx().memory_mut(|m| m.surrender_focus(id));
            ui.ctx().request_repaint();
        }
    }
}
