//! A press on the drawing, from the button going down to the end of its drag, for every tool and session: the drawing takes the
//! keyboard, and no drag outlives the button.
//!
//! - **The keyboard.** A field keeps the keyboard until a click elsewhere, and a drag is no click: Esc would go to the field, and what
//!   is dragged would join the field's undo step. So the press takes the keyboard ([`App::drawing_pressed`], before anything of the
//!   frame is drawn). The field commits what was typed in that frame, and its gesture ends before the drag begins, which egui never
//!   reports in the frame of the press. A tap can come down and up in that one frame, and a window over the drawing is drawn after
//!   the drawing answered it: so the events of that frame wait for the next ([`Held`]). While a drag runs no field gets the
//!   keyboard, also not with Tab.
//! - **The end.** A drag ends with the button. Esc, or a right-click, puts back what it changed ([`App::put_drag_back`]); that click
//!   does nothing else. When the button came up where nobody saw it, or the window lost the focus, what the drag made stays
//!   ([`App::end_drag`]). egui stops reporting a drag on Esc, whoever gets that key, and also when another button comes up, as after
//!   panning during the drag: then the drag goes on.
use super::interact::CanvasFrame;
use super::tools::CanvasEvent;
use crate::app::{App, CanvasState, Drag, NodeDrag};
use eframe::egui::{self, FocusDirection, Id, Response};

/// The events of the frame in which a press took the keyboard from a field, and what the tools read of that frame.
pub(crate) struct Held {
    /// egui's number of that frame: they are for the next one only.
    at: u64,
    pub(super) frame: CanvasFrame,
    pub(super) events: Vec<CanvasEvent>,
}

fn canvas_id() -> Id {
    Id::unique("drawing_widget")
}

/// Called where the drawing's widget is made: the next frame reads the press on it by this id.
pub(super) fn note_widget(ctx: &egui::Context, resp: &Response) {
    ctx.data_mut(|d| d.insert_temp(canvas_id(), resp.id));
}

/// Whether the primary button went down on the drawing in this frame, read before the drawing is made again.
fn pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.primary_pressed())
        && (ctx.data(|d| d.get_temp::<Id>(canvas_id())))
            .and_then(|id| ctx.read_response(id))
            .is_some_and(|r| r.is_pointer_button_down_on() || r.clicked())
}

impl CanvasState {
    /// Whether a drag of the primary button runs that changes or selects something (setting a node of the Path tool is not one: the
    /// path has its own Esc).
    pub fn dragging(&self) -> bool {
        !matches!(self.drag, Drag::None)
            || !matches!(self.node_drag, NodeDrag::None)
            || self.tab_drag.is_some()
    }

    fn drop_drag(&mut self) {
        self.drag = Drag::None;
        self.node_drag = NodeDrag::None;
        self.tab_drag = None;
        if self.pen.drag.is_some() {
            self.pen.drop_drag();
        }
    }
}

impl App {
    /// At the start of a frame, before any field is drawn.
    pub(crate) fn drawing_pressed(&mut self, ctx: &egui::Context) {
        // the field that lost the keyboard to a press has committed: what comes is another step
        if std::mem::take(&mut self.canvas.took_keyboard) {
            self.end_gesture();
        }
        let press = pressed(ctx);
        if press {
            self.end_gesture();
        }
        let running = self.canvas.dragging() || self.canvas.pen.drag.is_some();
        if press || running {
            let field = ctx.memory(|m| m.focused());
            if let Some(field) = field {
                ctx.memory_mut(|m| m.surrender_focus(field));
                self.canvas.took_keyboard = press;
            }
        }
        if running {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            let over = ctx.input(|i| {
                let up = !i.pointer.primary_down() && !i.pointer.primary_released();
                // the drawing answers a press and a release itself
                up || i.events.contains(&egui::Event::WindowFocused(false))
            });
            if over && !press {
                self.end_drag();
            }
        }
    }

    /// The events of this frame for the tools: none when they wait for the next frame.
    pub(super) fn hold_events(
        &mut self,
        ctx: &egui::Context,
        frame: &CanvasFrame,
        events: Vec<CanvasEvent>,
    ) -> Vec<CanvasEvent> {
        if !self.canvas.took_keyboard || events.is_empty() {
            return events;
        }
        self.canvas.held = Some(Held {
            at: ctx.cumulative_frame_nr(),
            frame: frame.clone(),
            events,
        });
        ctx.request_repaint();
        vec![]
    }

    /// The events that waited for this frame.
    pub(super) fn held_events(&mut self, ctx: &egui::Context) -> Option<Held> {
        let held = self.canvas.held.take();
        held.filter(|h| h.at + 1 == ctx.cumulative_frame_nr())
    }

    /// After the tools had the frame's events: a drag that egui no longer reports is over, unless only another button came up.
    pub(super) fn end_lost_drag(&mut self, ctx: &egui::Context, resp: &Response) {
        let running = self.canvas.dragging() || self.canvas.pen.drag.is_some();
        if !running || resp.dragged() {
            return;
        }
        let (down, other_up) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.any_released()));
        if !down {
            self.end_drag();
        } else if other_up && !resp.clicked_by(egui::PointerButton::Secondary) {
            ctx.set_dragged_id(resp.id);
        } else {
            self.put_drag_back();
        }
    }

    /// The drag is over and what it made stays; a shape that was being drawn is not made.
    fn end_drag(&mut self) {
        self.canvas.drop_drag();
        self.end_gesture();
    }

    /// The content and the selection are again as they were when the drag began, with no step and no reused id.
    pub(super) fn put_drag_back(&mut self) {
        self.canvas.drop_drag();
        let c = self.doc.cancel_continuous();
        if c.any() {
            self.after_edit(&c);
        }
    }
}
