//! Dragging changes the operation order only on drop, so one drop is one undo step.
use eframe::egui::{self, Rect, Ui};
use patiocnc_core::ids::OperationId;
fn key() -> egui::Id {
    egui::Id::unique("operation_drag")
}
pub(crate) fn active(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<OperationId>(key()).is_some())
}

pub(crate) fn cancel(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<OperationId>(key()));
}

pub fn handle(ui: &Ui, rect: Rect, id: OperationId) {
    let r = ui
        .interact(
            rect,
            ui.scope_id().with(("operation_grip", id)),
            // The row owns Alt+arrows. A pointer-only grip is a dead Tab stop.
            egui::Sense::drag() - egui::Sense::focusable_noninteractive(),
        )
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text(patiocnc_core::i18n::tr("Drag to reorder operation"));
    if r.drag_started() {
        ui.data_mut(|d| d.insert_temp(key(), id));
    }
    if r.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
pub fn finish(ui: &mut Ui, rows: &[(OperationId, Rect)]) -> Option<(OperationId, usize)> {
    let id = ui.data(|d| d.get_temp::<OperationId>(key()))?;
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<OperationId>(key()));
        return None;
    }
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let mut destination = None;
    if let Some(p) = pointer {
        let clip = ui.clip_rect();
        if p.x >= clip.left() - 10.0 && p.x <= clip.right() + 10.0 {
            let slot = rows
                .iter()
                .position(|(_, r)| p.y < r.center().y)
                .unwrap_or(rows.len());
            let y = rows
                .get(slot)
                .map(|(_, r)| r.top())
                .or_else(|| rows.last().map(|(_, r)| r.bottom()));
            if let Some(y) = y {
                ui.painter().line_segment(
                    [egui::pos2(clip.left(), y), egui::pos2(clip.right(), y)],
                    egui::Stroke::new(3.0_f32, ui.visuals().selection.bg_fill),
                );
            }
            destination = Some(slot);
            let speed = if p.y < clip.top() + 35.0 {
                6.0
            } else if p.y > clip.bottom() - 35.0 {
                -6.0
            } else {
                0.0
            };
            if speed != 0.0 {
                ui.scroll_with_delta(egui::vec2(0.0, speed));
                ui.ctx().request_repaint();
            }
        }
    }
    if ui.input(|i| i.pointer.any_released()) {
        ui.data_mut(|d| d.remove::<OperationId>(key()));
        return destination.map(|slot| (id, slot));
    }
    if !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.remove::<OperationId>(key()));
    }
    None
}
