//! Side panels share their contents and widget identities across docked and on-demand placements.
use crate::app::{App, Chrome, Step};
use eframe::egui::{self, Rect};
use patiocnc_core::workflow::panels;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Side {
    Left,
    Right,
}

pub struct Placement {
    /// Which of this step's two toggles would open over the drawing.
    on_demand: (bool, bool),
    /// Route operation keys before canvas gestures, even when both panels are on demand.
    operation_active: bool,
    operation_key: Option<egui::Key>,
    /// Temporary and specific to the current step. This never goes to preferences.
    open: Option<(Step, Side)>,
}

impl Placement {
    /// Until the first layout pass, assume the preferred panels dock and none overlays the drawing.
    pub fn docked() -> Self {
        Self {
            on_demand: (false, false),
            operation_active: false,
            operation_key: None,
            open: None,
        }
    }
}

pub(crate) fn overlay_id() -> egui::Id {
    egui::Id::unique("panel_overlay")
}

/// A bare Tab from the canvas enters the first visible navigator control.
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
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("enter_navigator"), true));
    true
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
            Side::Right => self.show_right = true,
        }
        self.placement.open = Some((self.step, side));
    }

    pub fn toggle_panel(&mut self, side: Side) {
        let (l, r) = panels(self.step);
        match side {
            Side::Left if !l => self.step = Step::Design,
            Side::Right if !r => self.step = Step::Operations,
            _ => {
                let overlay = match side {
                    Side::Left => self.placement.on_demand.0,
                    Side::Right => self.placement.on_demand.1,
                };
                if overlay {
                    self.placement.open = (!self.panel_visible(side)).then_some((self.step, side));
                } else {
                    self.placement.open = None;
                    match side {
                        Side::Left => self.show_left = !self.show_left,
                        Side::Right => self.show_right = !self.show_right,
                    }
                }
                return;
            }
        }
        self.reveal_panel(side);
    }

    pub fn left_width_scaled(&self, ctx: &egui::Context) -> f32 {
        (crate::clamp_left_width(self.left_width) * crate::theme::text_scale(ctx)).round()
    }

    pub fn right_width_scaled(&self, ctx: &egui::Context) -> f32 {
        (crate::clamp_right_width(self.right_width) * crate::theme::text_scale(ctx)).round()
    }

    pub fn resize_panel_edge(
        &mut self,
        ui: &mut egui::Ui,
        side: Side,
        panel_rect: Rect,
        max_budget: f32,
    ) {
        let ctx = ui.ctx();
        let scale = crate::theme::text_scale(ctx);
        let (id_str, edge_x, min_u, max_u, default_u, slot) = match side {
            Side::Left => (
                "left_panel_resize",
                panel_rect.right(),
                crate::LEFT_MIN_W,
                crate::LEFT_MAX_W,
                crate::LEFT_W,
                &mut self.left_width,
            ),
            Side::Right => (
                "right_panel_resize",
                panel_rect.left(),
                crate::RIGHT_MIN_W,
                crate::RIGHT_MAX_W,
                crate::RIGHT_W,
                &mut self.right_width,
            ),
        };
        let grab = ctx.global_style().interaction.resize_grab_radius_side;
        let handle_rect =
            Rect::from_x_y_ranges((edge_x - grab)..=(edge_x + grab), panel_rect.y_range());
        let response = ui.interact(handle_rect, egui::Id::unique(id_str), egui::Sense::drag());
        let active = response.dragged();
        let hovered = response.hovered();
        if active || hovered {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            let stroke = if active {
                ui.style().visuals.widgets.active.bg_stroke
            } else {
                ui.style().visuals.widgets.hovered.bg_stroke
            };
            ui.painter().vline(edge_x, panel_rect.y_range(), stroke);
        }
        let min_w = (min_u * scale).round();
        let max_w = (max_u * scale).round().min(max_budget).max(min_w);
        if hovered
            && ctx.input(|i| {
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
            })
        {
            *slot = default_u;
        } else if active {
            if let Some(pos) = response.interact_pointer_pos() {
                let raw = match side {
                    Side::Left => pos.x - panel_rect.left(),
                    Side::Right => panel_rect.right() - pos.x,
                };
                let clamped = raw.clamp(min_w, max_w);
                *slot = (clamped / scale).clamp(min_u, max_u);
            }
        }
    }

    pub fn place_panels(&mut self, ctx: &egui::Context, width: f32) -> (bool, bool) {
        let (l, r) = panels(self.step);
        let (left, right) = fit_panels(
            width,
            crate::theme::text_scale(ctx),
            self.step,
            self.left_width_scaled(ctx),
            self.right_width_scaled(ctx),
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
        workspace: Rect,
        (step, side): (Step, Side),
    ) -> Option<(Side, Rect)> {
        let open = Some((step, side));
        if step != self.ui.step || self.ui.placement.open != open {
            return None;
        }
        let width = match side {
            Side::Left => self.ui.left_width_scaled(ctx),
            Side::Right => self.ui.right_width_scaled(ctx),
        }
        .min(workspace.width());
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
                let max_w = (workspace.width() - 40.0 * crate::theme::text_scale(ctx)).max(0.0);
                self.ui.resize_panel_edge(ui, side, panel, max_w);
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
