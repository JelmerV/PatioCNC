//! Side panels share their contents and widget identities across docked and on-demand placements.
use crate::app::{App, Chrome, Step};
use eframe::egui::{self, Rect};
use patiocnc_core::workflow::panels;

/// Navigator and inspector widths before text scaling (workspace decisions W1 and W10),
/// and the range the user may drag each side panel to.
pub(crate) const LEFT_W: f32 = 264.0;
pub(crate) const LEFT_MIN_W: f32 = 180.0;
pub(crate) const LEFT_MAX_W: f32 = 520.0;
pub(crate) const RIGHT_W: f32 = 360.0;
pub(crate) const RIGHT_MIN_W: f32 = 280.0;
pub(crate) const RIGHT_MAX_W: f32 = 640.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// `(min, default, max)` unscaled width for this side panel.
    pub(crate) fn bounds(self) -> (f32, f32, f32) {
        match self {
            Side::Left => (LEFT_MIN_W, LEFT_W, LEFT_MAX_W),
            Side::Right => (RIGHT_MIN_W, RIGHT_W, RIGHT_MAX_W),
        }
    }

    pub(crate) fn clamp(self, w: f32) -> f32 {
        let (min, default, max) = self.bounds();
        if w.is_finite() {
            w.clamp(min, max)
        } else {
            default
        }
    }
}

pub struct Placement {
    /// Which of this step's two toggles would open over the drawing.
    on_demand: (bool, bool),
    /// Route operation keys before canvas gestures, even when both panels are on demand.
    operation_active: bool,
    operation_key: Option<egui::Key>,
    /// Temporary and specific to the current step. This never goes to preferences.
    open: Option<(Step, Side)>,
    /// Something asked for the inspector since this was last read ([`Chrome::inspector_asked`]).
    asked: bool,
    /// Active primary-button resize drag: which side and pointer-to-edge offset at press.
    resize_grab: Option<(Side, f32)>,
}

impl Placement {
    /// Until the first layout pass, assume the preferred panels dock and none overlays the drawing.
    pub fn docked() -> Self {
        Self {
            on_demand: (false, false),
            operation_active: false,
            operation_key: None,
            open: None,
            asked: false,
            resize_grab: None,
        }
    }
}

pub(crate) fn overlay_id() -> egui::Id {
    egui::Id::unique("panel_overlay")
}

/// A bare Tab from the canvas enters the open tool, the Checks list or the first visible navigator control.
/// Leave popup, text and modal traversal to egui and the dialog trap.
pub(crate) fn enter_navigator(ctx: &egui::Context, raw: &mut egui::RawInput) -> bool {
    let Some(index) = raw.events.iter().position(|event| {
        matches!(event,
            egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. }
            if modifiers.is_none() || *modifiers == egui::Modifiers::SHIFT
        )
    }) else {
        return false;
    };
    if ctx.memory(|m| m.focused().is_some() || m.top_modal_layer().is_some())
        || crate::widgets::any_popup_open(ctx)
    {
        return false;
    }
    raw.events.remove(index);
    if crate::toolhost::panel::take_focus(ctx) {
        return true;
    }
    // the open Checks list lies over the drawing: it is nearer than the navigator, which comes after it
    if crate::checkui::list::on_screen(ctx) {
        crate::checkui::list::take_focus(ctx);
        return true;
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("enter_navigator"), true));
    true
}

/// Largest integer unscaled width in `min_u..=max_u` whose scaled width fits `max_w`.
fn fit_unscaled(
    target_scaled: f32,
    min_u: f32,
    max_u: f32,
    min_w: f32,
    max_w: f32,
    scale: f32,
) -> f32 {
    let clamped = target_scaled.clamp(min_w, max_w);
    let mut unscaled = (clamped / scale).round().clamp(min_u, max_u);
    while unscaled > min_u && (unscaled * scale).round() > max_w {
        unscaled -= 1.0;
    }
    unscaled
}

/// Maximum rendered and draggable width for a floating overlay panel, leaving a dismiss strip clear of window resize edges.
fn floating_max_width(workspace_w: f32, scale: f32, min_w: f32) -> f32 {
    (workspace_w - 40.0 * scale)
        .max(min_w)
        .min(workspace_w)
        .max(0.0)
}

impl Chrome {
    pub fn panel_visible(&self, side: Side) -> bool {
        let (l, r) = panels(self.step);
        let (available, wanted, overlay) = match side {
            Side::Left => (l, self.show_left, self.placement.on_demand.0),
            Side::Right => (r, self.show_right, self.placement.on_demand.1),
        };
        available
            && if overlay {
                self.placement.open == Some((self.step, side))
            } else {
                wanted
            }
    }

    /// An explicit navigation request (e.g. Rename) must also reveal a collapsed panel.
    pub fn reveal_panel(&mut self, side: Side) {
        match side {
            Side::Left => self.show_left = true,
            Side::Right => (self.show_right, self.placement.asked) = (true, true),
        }
        self.placement.open = Some((self.step, side));
    }

    /// Whether [`Chrome::reveal_panel`] was called for the inspector since the last time this was read.
    pub fn inspector_asked(&mut self) -> bool {
        std::mem::take(&mut self.placement.asked)
    }

    pub fn toggle_panel(&mut self, side: Side) {
        let overlay = match side {
            Side::Left => self.placement.on_demand.0,
            Side::Right => self.placement.on_demand.1,
        };
        if overlay {
            self.placement.open = (!self.panel_visible(side)).then_some((self.step, side));
            return;
        }
        self.placement.open = None;
        match side {
            Side::Left => self.show_left = !self.show_left,
            Side::Right => self.show_right = !self.show_right,
        }
    }

    pub fn panel_width_scaled(&self, side: Side, scale: f32) -> f32 {
        let raw = match side {
            Side::Left => self.left_width,
            Side::Right => self.right_width,
        };
        (side.clamp(raw) * scale).round()
    }

    pub fn panel_widths_at_default(&self) -> bool {
        (self.left_width - LEFT_W).abs() < 0.5 && (self.right_width - RIGHT_W).abs() < 0.5
    }

    pub fn reset_panel_widths(&mut self) {
        self.left_width = LEFT_W;
        self.right_width = RIGHT_W;
    }

    pub fn resize_panel_edge(
        &mut self,
        ui: &mut egui::Ui,
        side: Side,
        scale: f32,
        panel_rect: Rect,
        max_budget: f32,
    ) {
        let ctx = ui.ctx();
        let (min_u, default_u, max_u) = side.bounds();
        let (id_str, edge_x) = match side {
            Side::Left => ("left_panel_resize", panel_rect.right()),
            Side::Right => ("right_panel_resize", panel_rect.left()),
        };
        let grab = ctx.global_style().interaction.resize_grab_radius_side;
        let handle_rect =
            Rect::from_x_y_ranges((edge_x - grab)..=(edge_x + grab), panel_rect.y_range());
        // CLICK | DRAG consumes clicks over the grab strip (preventing click-through to canvas/dismissal)
        // without `Sense::FOCUSABLE`, keeping the divider out of keyboard Tab focus order.
        let response = ui.interact(
            handle_rect,
            egui::Id::unique(id_str),
            egui::Sense::CLICK | egui::Sense::DRAG,
        );
        let active = response.dragged_by(egui::PointerButton::Primary);
        let hovered = response.hovered();
        if response.drag_started_by(egui::PointerButton::Primary) {
            if let Some(origin) = ctx
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
            {
                self.placement.resize_grab = Some((side, origin.x - edge_x));
            }
        } else if !active && self.placement.resize_grab.is_some_and(|(s, _)| s == side) {
            self.placement.resize_grab = None;
        }
        if active || hovered {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let k = crate::theme::tokens(ctx);
            let stroke = if active {
                egui::Stroke::new(crate::theme::stroke::FOCUS, k.focus)
            } else {
                egui::Stroke::new(crate::theme::stroke::FOCUS, k.line_strong)
            };
            ui.painter().vline(edge_x, panel_rect.y_range(), stroke);
        }
        let min_w = (min_u * scale).round();
        let max_w = (max_u * scale).round().min(max_budget.floor()).max(min_w);
        let slot = match side {
            Side::Left => &mut self.left_width,
            Side::Right => &mut self.right_width,
        };
        let before = *slot;
        if response.double_clicked_by(egui::PointerButton::Primary) {
            *slot = if (default_u * scale).round() <= max_w {
                default_u
            } else {
                fit_unscaled(max_w, min_u, max_u, min_w, max_w, scale)
            };
        } else if active && response.drag_delta().x != 0.0 {
            if let Some(pos) = response.interact_pointer_pos() {
                let offset = self
                    .placement
                    .resize_grab
                    .filter(|(s, _)| *s == side)
                    .map_or(0.0, |(_, o)| o);
                let target_edge = pos.x - offset;
                let raw = match side {
                    Side::Left => target_edge - panel_rect.left(),
                    Side::Right => panel_rect.right() - target_edge,
                };
                *slot = fit_unscaled(raw, min_u, max_u, min_w, max_w, scale);
            }
        }
        if (*slot - before).abs() > f32::EPSILON {
            ctx.request_repaint();
        }
    }

    pub fn place_panels(&mut self, ctx: &egui::Context, scale: f32, width: f32) -> (bool, bool) {
        let (l, r) = panels(self.step);
        let (left, right) = fit_panels(
            width,
            scale,
            self.step,
            self.panel_width_scaled(Side::Left, scale),
            self.panel_width_scaled(Side::Right, scale),
            r && self.show_right,
        );
        self.placement.on_demand = (l && !left, r && !right);
        if ctx
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("enter_navigator")))
            .is_some()
            && l
        {
            self.reveal_panel(Side::Left);
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("focus_job_card"), true));
        }
        self.inspector = self.inspector.filter(|(step, _)| *step == self.step);
        // Shrinking an open floating panel until it fits docked should dock it rather than hide it
        // if the user previously turned off the docked preference.
        if let Some((s, side)) = self.placement.open {
            if s == self.step
                && self.placement.resize_grab.is_some_and(|(rs, _)| rs == side)
                && !match side {
                    Side::Left => self.placement.on_demand.0,
                    Side::Right => self.placement.on_demand.1,
                }
            {
                match side {
                    Side::Left => self.show_left = true,
                    Side::Right => self.show_right = true,
                }
            }
        }
        self.placement.open = self.placement.open.filter(|&(s, side)| {
            s == self.step
                && match side {
                    Side::Left => self.placement.on_demand.0,
                    Side::Right => self.placement.on_demand.1,
                }
        });
        (l && left && self.show_left, r && right && self.show_right)
    }

    pub fn overlay(&self) -> Option<(Step, Side)> {
        self.placement.open
    }

    pub fn dismiss_from_bars(
        &mut self,
        ctx: &egui::Context,
        workspace: Rect,
        before: Option<(Step, Side)>,
    ) {
        if before.is_some()
            && self.placement.open == before
            && !crate::widgets::any_popup_open(ctx)
            && ctx.input(|i| {
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !workspace.contains(p))
            })
        {
            self.placement.open = None;
        }
    }

    pub fn close_overlay(&mut self) {
        self.placement.open = None;
    }

    pub fn dismiss_panel(&mut self, ctx: &egui::Context) {
        // A pending drop owns Escape and blocks keyboard reordering.
        if crate::opdrag::active(ctx) {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                crate::opdrag::cancel(ctx);
            }
            return;
        }
        if crate::objlist::dragging(ctx) {
            return;
        }
        let panel = self.placement.open.is_some() || self.inspector.is_some();
        let operation = self.step == Step::Operations && self.placement.operation_active;
        if (panel || operation)
            && crate::csd::dialog_layer(ctx).is_none_or(|id| id == overlay_id())
            && !self.commands.open
            && !self.tour.open
            && !crate::widgets::any_popup_open(ctx)
            && !ctx.text_edit_focused()
            && !crate::widgets::numeric_escape(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            // Text fields are excluded above. Any other focus (a section heading, the row's menu button) keeps Alt+arrows for the
            // order: egui reports focus on any widget as wanting the keyboard, which left the keys dead after a click.
            if operation && self.op_sel.len() <= 1 {
                for key in [egui::Key::ArrowUp, egui::Key::ArrowDown] {
                    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)) {
                        self.placement.operation_key = Some(key);
                        return;
                    }
                }
            }
            if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                return;
            }
            if !panel {
                self.placement.operation_key = Some(egui::Key::Escape);
                return;
            }
            if self
                .placement
                .open
                .is_none_or(|(_, side)| side == Side::Right)
            {
                self.inspector = None;
            }
            self.placement.open = None;
        }
    }
    pub(crate) fn take_operation_key(&mut self, active: bool) -> Option<egui::Key> {
        self.placement.operation_active = active;
        self.placement.operation_key.take().filter(|_| active)
    }
}

/// Horizontal space left for docked side panels after reserving the minimum canvas and tool rail.
pub fn panel_budget(width: f32, scale: f32, step: Step) -> f32 {
    let tools = if step == Step::Export { 0.0 } else { 40.0 };
    width - (crate::MIN_CANVAS_W + tools) * scale
}

/// Widths are actual UI points including scale. Reserve room for the inspector first, even
/// when neither panel fits. A hidden inspector releases that space to the navigator.
fn fit_panels(
    width: f32,
    scale: f32,
    step: Step,
    left: f32,
    right: f32,
    want_right: bool,
) -> (bool, bool) {
    let budget = panel_budget(width, scale, step);
    (
        budget >= left + if want_right { right } else { 0.0 },
        budget >= right,
    )
}

impl App {
    pub fn panel_over_canvas(
        &mut self,
        ctx: &egui::Context,
        scale: f32,
        workspace: Rect,
        (step, side): (Step, Side),
    ) -> Option<(Side, Rect)> {
        let open = Some((step, side));
        if step != self.ui.step || self.ui.placement.open != open {
            return None;
        }
        let min_w = (side.bounds().0 * scale).round();
        let max_w = floating_max_width(workspace.width(), scale, min_w);
        let width = self.ui.panel_width_scaled(side, scale).min(max_w);
        let mut panel = workspace;
        match side {
            Side::Left => panel.set_width(width),
            Side::Right => panel.min.x = panel.max.x - width,
        }
        // The transparent remainder consumes a dismissal click before it can draw or select. `workspace` is what the docked
        // panels leave, so a docked inspector stays live beside the floating panel; the header stays live too, so a single
        // click switches directly between panels.
        let dismiss = egui::Area::new(overlay_id())
            .fixed_pos(workspace.min)
            .movable(false)
            .constrain(false)
            .default_size(workspace.size())
            .show(ctx, |ui| {
                ui.set_min_size(workspace.size());
                ui.set_max_size(workspace.size());
                let outside = ui.interact(
                    workspace,
                    ui.scope_id().with("outside"),
                    egui::Sense::click_and_drag(),
                );
                ui.interact(
                    panel,
                    ui.scope_id().with("inside"),
                    egui::Sense::click_and_drag(),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(panel),
                    crate::csd::trapped(|ui| {
                        ui.set_clip_rect(panel);
                        match side {
                            Side::Left => self.show_left_at(ui, width),
                            Side::Right => self.show_right_at(ui, width),
                        };
                    }),
                );
                self.ui.resize_panel_edge(ui, side, scale, panel, max_w);
                outside.clicked()
            })
            .inner;
        crate::tour::note(
            ctx,
            if side == Side::Left { "left" } else { "right" },
            panel,
        );
        if dismiss && self.ui.placement.open == open && !crate::widgets::any_popup_open(ctx) {
            self.ui.placement.open = None;
        }
        Some((side, panel))
    }
}

#[cfg(test)]
mod tests;
