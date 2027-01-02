//! The unsaved-changes prompt.
use super::*;
use crate::theme::components;
use patiocnc_core::i18n::{tr, tr_f};

/// Asks what to do with unsaved changes before `app.ui.pending` goes on.
pub fn confirm_dialog(ctx: &egui::Context, app: &mut App) {
    let Some(action) = app.ui.pending.clone() else {
        return;
    };
    let mut choice = 0; // 1 save, 2 discard, 3 cancel
    let dark = app.ui.theme.dark;
    let amber = crate::msg::colour(crate::app::Level::Warning, dark);
    let name = app.file_name();
    egui::Window::new("Unsaved changes").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, crate::csd::trapped(|ui| {
            ui.set_width(crate::csd::dialog_w(420.0));
            #[cfg(test)]
            crate::audit::note(ui.ctx(), crate::audit::HeaderNote { title: "Save changes?".into(), layer: ui.layer_id().id, header: egui::Rect::NOTHING, close: egui::Rect::NOTHING, has_header: false });
            ui.add_space(10.0);
            ui.horizontal_top(|ui| {
                ui.add_space(6.0);
                // warning badge
                let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 22.0, amber.gamma_multiply(0.22));
                ui.painter().circle_filled(r.center(), 15.0, amber);
                let dark_ink = crate::theme::ink_on(amber);
                ui.painter().line_segment([r.center() + egui::vec2(0.0, -7.0), r.center() + egui::vec2(0.0, 2.5)], egui::Stroke::new(2.6_f32, dark_ink));
                ui.painter().circle_filled(r.center() + egui::vec2(0.0, 7.0), 1.8, dark_ink);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.set_width(crate::csd::dialog_w(340.0));
                    ui.label(egui::RichText::new(tr("Save changes?")).size(crate::theme::font_size(ui.ctx(), crate::theme::type_scale::TITLE)).strong());
                    ui.label(egui::RichText::new(tr_f("\"{name}\" has unsaved changes. If you don't save them, they will be lost.", &[("name", &name)])).color(ui.visuals().weak_text_color()));
                });
            });
            ui.add_space(18.0);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), ui.spacing().interact_size.y), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui.add(components::primary(ui, tr("Save"))).clicked() || crate::csd::enter(ui) { choice = 1; }
                if ui.add(components::danger(ui, tr("Discard"))).clicked() { choice = 2; }
                if ui.button(tr("Cancel")).clicked() { choice = 3; }
            });
            ui.add_space(8.0);
        }));
    if crate::csd::escape(ctx) {
        choice = 3;
    }
    match choice {
        1 => {
            app.ui.pending = None;
            app.save_then(action);
        }
        2 => app.perform(action),
        3 => {
            app.stay();
        }
        _ => {}
    }
}
