//! Dialog buttons and the unsaved-changes prompt.
use super::*;
use patiocnc_core::i18n::{tr, tr_f};

/// Dialog button with an icon: `fill` None = the normal button look; otherwise a tinted / solid button.
pub fn dlg_button(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    fill: Option<Color32>,
    fg: Option<Color32>,
    solid: bool,
) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let (icon_w, gap, padx) = (16.0, 7.0, 14.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, Color32::PLACEHOLDER);
    let size = egui::vec2(padx * 2.0 + icon_w + gap + galley.size().x, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let v = *ui.style().interact(&resp);
    let (bg, stroke, col) = match (fill, fg) {
        (Some(f), Some(c)) => {
            let hot = resp.hovered() || resp.is_pointer_button_down_on();
            if solid {
                (
                    if hot { f.gamma_multiply(0.88) } else { f },
                    egui::Stroke::NONE,
                    c,
                )
            } else {
                (
                    f.gamma_multiply(if hot { 0.28 } else { 0.14 }),
                    egui::Stroke::new(1.0_f32, c.gamma_multiply(0.55)),
                    c,
                )
            }
        }
        _ => (v.bg_fill, v.bg_stroke, v.fg_stroke.color),
    };
    ui.painter().rect(
        rect,
        crate::theme::radius::M,
        bg,
        stroke,
        egui::StrokeKind::Middle,
    );
    let x0 = rect.center().x - (icon_w + gap + galley.size().x) / 2.0;
    paint_icon(
        ui.painter(),
        icon,
        egui::pos2(x0 + icon_w / 2.0, rect.center().y),
        col,
        crate::theme::icon::SMALL,
    );
    ui.painter().galley(
        egui::pos2(x0 + icon_w + gap, rect.center().y - galley.size().y / 2.0),
        galley,
        col,
    );
    resp
}

pub fn confirm_dialog(ctx: &egui::Context, app: &mut App) {
    let Some(action) = app.ui.pending.clone() else {
        return;
    };
    let mut choice = 0; // 1 save, 2 discard, 3 cancel
    let dark = app.ui.theme.dark;
    let accent = app.ui.theme.accent();
    let red = crate::msg::colour(crate::app::Level::Error, dark);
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
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if dlg_button(ui, Icon::Save, tr("Save"), Some(accent), Some(ui.visuals().selection.stroke.color), true).clicked() { choice = 1; }
                if dlg_button(ui, Icon::Trash, tr("Discard"), Some(red), Some(red), false).clicked() { choice = 2; }
                if dlg_button(ui, Icon::Close, tr("Cancel"), None, None, false).clicked() { choice = 3; }
            });
            ui.add_space(8.0);
        }));
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        choice = 3;
    }
    match choice {
        1 => {
            if app.doc.path().trim().is_empty() {
                app.ui.after_save = Some(action);
                app.ui.pending = None;
                app.save_as_dialog();
            } else {
                app.save();
                if app.tabs_awaited() {
                    app.ui.pending = None;
                    // after the save, which waits as well
                    app.when_closed(Box::new(move |x| {
                        if !x.doc.dirty() {
                            x.perform(action);
                        }
                    }));
                    return;
                }
                // a Part editor that stayed open holds edits that are in no file
                if !app.part_editing() && !app.doc.dirty() {
                    app.perform(action);
                }
            }
        }
        2 => app.perform(action),
        3 => {
            app.ui.pending = None;
            app.ui.quit_ok = false;
        }
        _ => {}
    }
}
