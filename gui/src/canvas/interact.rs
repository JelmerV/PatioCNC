//! Active 2D canvas interaction phase: starts the sessions, takes the Array window's path pick and the selection's right-click
//! menu, then hands the frame's events to the session or the active tool (`tools`); works out what the render phase reads.

use crate::app::{App, Drag, Mode, View};
use eframe::egui::{self, PointerButton, Rect, Response};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;

use super::draw::{draw_kind, evaluate, hover_target, DrawEval};
use super::palette::selection_menu;
use super::snap::{resolve_point, FrameInput, Resolved, Sample};

/// Read-only outputs of the interaction phase consumed by the render phase in the same frame.
#[derive(Default)]
pub(crate) struct InteractOut {
    pub editing_tabs: Option<OperationId>,
    pub editing_nodes: Option<ObjectId>,
    /// The clamp the pointer is on or drags, with the sheet it lies on.
    pub clamp_hot: Option<(ObjectId, usize)>,
    pub draw_eval: Option<DrawEval>,
    pub hover_target: Option<Resolved>,
    pub typed_at: Option<[f64; 2]>,
}

/// Per-frame viewport and input snapshot shared between interaction and rendering.
#[derive(Clone)]
pub(crate) struct CanvasFrame {
    pub policy: patiocnc_core::workflow::CanvasPolicy,
    pub rect: Rect,
    /// The active sheet, `[x0, y0, x1, y1]` in the drawing (mm), and its work zero there: what the coordinates count from.
    pub sheet: [f64; 4],
    pub zero: (f64, f64),
    /// The labels above the sheets, when there are several.
    pub labels: std::sync::Arc<Vec<super::sheets::Label>>,
    pub view: View,
    pub hover_w: Option<[f64; 2]>,
    pub input: FrameInput,
    pub tol: f64,
    pub hover_ops: Vec<OperationId>,
    pub hover_op: Option<OperationId>,
    /// Where a drag that egui reports as started this frame went down (`FrameInput::drag_origin`).
    pub drag_origin: Option<Sample>,
    /// Where egui saw the primary button go down, on the screen.
    pub press_at: Option<egui::Pos2>,
    /// Where the pointer pressed or released the canvas this frame, on the screen (`Response::interact_pointer_pos`).
    pub interact_at: Option<egui::Pos2>,
    /// The pointer's last position, on the screen, wherever it is.
    pub latest_at: Option<egui::Pos2>,
}

impl CanvasFrame {
    /// What the canvas tools read of this frame.
    pub fn tool_frame(&self) -> super::tools::ToolFrame<'_> {
        super::tools::ToolFrame {
            view: &self.view,
            labels: &self.labels,
            hover: self.hover_w,
            pointer: self.input.pointer,
            keys: self.input.keys,
            mods: self.input.mods,
            policy: self.policy,
            press: self.drag_origin,
            press_at: self.press_at,
            interact_at: self.interact_at,
            latest_at: self.latest_at,
            tol: self.tol,
        }
    }
}

impl App {
    pub(super) fn canvas_interact(
        &mut self,
        ctx: &egui::Context,
        resp: &Response,
        frame: &CanvasFrame,
    ) -> InteractOut {
        let app = self;
        let rect = frame.rect;
        let view = frame.view;
        let hover_w = frame.hover_w;
        let input = &frame.input;
        let pointer_w = input.pointer;
        let keys = input.keys;
        let tol = frame.tol;
        let prim = PointerButton::Primary;
        // the session that runs (placing tabs, editing points), checked for this frame
        let session = super::tools::begin_sessions(app);
        let editing_tabs = app.canvas.tab_edit;
        let editing_nodes = app.canvas.node_edit;
        // the Array tool is waiting for a click on the shape the copies should follow
        let picking_path = app.tools.array.open && app.tools.array.picking;
        if picking_path && resp.clicked_by(prim) {
            if let Some(h) = hover_w.and_then(|w| app.pick_path(w, tol)) {
                app.tools.array.path = Some(h.shape);
                app.tools.array.picking = false;
                // a panel that gave way to the drawing is back
                app.tools.host.call();
            }
        }
        let interaction_mode = if session.is_some() || picking_path {
            None
        } else {
            Some(app.canvas.mode)
        };
        // what a press did in the frame in which it took the keyboard from a field comes first, now that the field has committed
        let held = app.held_events(ctx);
        let mut events = super::tools::events(resp);
        // a right-click during a drag is Esc for that drag (`end_lost_drag`), whatever it does otherwise: what a tab's or a path's
        // right-click takes away, the drag would go on with
        let dragging = app.canvas.dragging() || app.canvas.pen.drag.is_some();
        let right_click = resp.clicked_by(PointerButton::Secondary) && !dragging;
        if dragging {
            events.retain(|e| !matches!(e, super::tools::CanvasEvent::SecondaryClick));
        }
        let events = app.hold_events(ctx, frame, events);
        if let Some(s) = session {
            if let Some(h) = &held {
                super::tools::dispatch_session(ctx, app, s, &h.frame.tool_frame(), &h.events);
            }
            super::tools::dispatch_session(ctx, app, s, &frame.tool_frame(), &events);
        }
        // a right-click (not a right-drag, which pans) is Esc; the sessions and tools whose entry says so (tab placement, Line) have
        // their own use of it, handled where they are
        // in the Select tool a right-click on a shape opens the menu of the selection (selecting the shape first if it is not selected)
        let on_shape = if right_click && app.canvas.mode == Mode::Select && session.is_none() {
            // one that is selected by its own id, as by a click on its layer, stays selected, also in a group in Design
            hover_w.and_then(|w| {
                (app.pick_selected(w, tol).map(|h| h.shape))
                    .or_else(|| (app.pick_target(w, tol)).map(|h| app.picked_id(&h)))
            })
        } else {
            None
        };
        let on_label = (right_click && on_shape.is_none() && session.is_none())
            .then(|| frame.tool_frame().label_hit())
            .flatten()
            .filter(|_| app.canvas.mode == Mode::Select);
        if let Some(id) = on_label {
            app.pick_sheet(id);
            app.canvas.sheet_menu = resp.interact_pointer_pos();
        } else if let Some(h) = on_shape {
            if !app.doc.selection().contains(&h) {
                app.doc
                    .set_selection(app.text_siblings(h).into_iter().collect());
            }
            app.canvas.ctx_menu = resp.interact_pointer_pos();
        } else if right_click
            && session.map_or(super::tools::of(app.canvas.mode).right_click_is_esc, |s| {
                s.right_click_is_esc
            })
        {
            app.canvas.ctx_menu = None;
            app.ui.esc_request = true;
        }
        if app.ui.overlay().is_some() {
            app.canvas.ctx_menu = None;
            app.canvas.sheet_menu = None;
        } else {
            selection_menu(ctx, app);
            super::sheets::menu(ctx, app);
        }
        // the tool or its options changed in the middle of a drawing drag: drop it rather than make another shape
        if let Drag::Draw { kind, .. } = app.canvas.drag {
            if interaction_mode.is_none() || draw_kind(app) != Some(kind) {
                app.canvas.drag = Drag::None;
            }
        }
        // the active tool answers the frame's typed events and sets the pointer
        if let Some(mode) = interaction_mode {
            if let Some(h) = &held {
                if mode != Mode::Select {
                    app.draw_on_sheet(&h.frame.tool_frame(), &h.events);
                }
                super::tools::dispatch(ctx, app, mode, &h.frame.tool_frame(), &h.events);
            }
            if mode != Mode::Select {
                app.draw_on_sheet(&frame.tool_frame(), &events);
            }
            super::tools::dispatch(ctx, app, mode, &frame.tool_frame(), &events);
        }
        app.end_lost_drag(ctx, resp);
        // the drawing drag, read once for the preview, the size readout, the marker and the coordinates
        let draw_eval = match (&app.canvas.drag, pointer_w) {
            (Drag::Draw { start, kind }, Some(cur)) => {
                Some(evaluate(app, *kind, *start, cur, keys))
            }
            _ => None,
        };
        // where a placing tool would put a point now (before any click or drag): marker, coordinates, typed values
        let hover_target = if matches!(app.canvas.drag, Drag::None)
            && editing_nodes.is_none()
            && editing_tabs.is_none()
            && !picking_path
        {
            hover_w.and_then(|w| hover_target(app, &view, w, keys))
        } else {
            None
        };
        if let Some(e) = &draw_eval {
            app.canvas.snap_hit.set(e.active.hit);
        }
        if let Some(t) = &hover_target {
            app.canvas.snap_hit.set(t.hit);
        }

        // typed values: a click or drag on the drawing drops them (not a pan), a number typed over it opens the panel
        if resp.clicked() || resp.drag_started_by(egui::PointerButton::Primary) {
            app.canvas.dyn_in = None;
        }
        let typed_at = hover_target
            .map(|t| t.p)
            .or_else(|| pointer_w.map(|p| resolve_point(app, p, keys.free()).p));
        // Preserve precision input without letting its foreground form paint over
        // a panel or consume the panel's Tab and Enter keys.
        if app.ui.overlay().is_none() {
            crate::dynin::drive(ctx, app, resp.hovered(), typed_at, rect);
        } else if let Some(input) = app.canvas.dyn_in.as_mut() {
            input.focus = true;
        }

        // the clamp under the pointer or dragged in Select, which the drawing highlights
        let clamp_hot = if app.canvas.mode == Mode::Select && session.is_none() {
            super::tools::clamp_hot(app, &frame.tool_frame())
        } else {
            None
        };
        InteractOut {
            editing_tabs,
            editing_nodes,
            clamp_hot,
            draw_eval,
            hover_target,
            typed_at,
        }
    }
}
