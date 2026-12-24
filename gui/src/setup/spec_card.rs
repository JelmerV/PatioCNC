//! The card of the chosen machine in the setup assistant.

use super::*;

/// The chosen machine: its work area drawn to scale, a name to change, and the figures that matter.
pub(super) fn spec_card(ui: &mut egui::Ui, w: &mut Wizard) {
    let acc = accent(ui);
    egui::Frame::NONE
        .fill(ui.visuals().widgets.inactive.weak_bg_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(crate::theme::radius::L)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // the work area, to scale in a 110 x 76 box
                let (box_rect, _) =
                    ui.allocate_exact_size(egui::vec2(124.0, 84.0), egui::Sense::hover());
                let (mx, my) = (w.machine.x.max(1.0), w.machine.y.max(1.0));
                let k = ((box_rect.width() - 8.0) / mx as f32)
                    .min((box_rect.height() - 8.0) / my as f32);
                let r = egui::Rect::from_center_size(
                    box_rect.center(),
                    egui::vec2(mx as f32 * k, my as f32 * k),
                );
                ui.painter().rect(
                    r,
                    3.0,
                    WOOD,
                    egui::Stroke::new(1.5_f32, WOOD_EDGE),
                    egui::StrokeKind::Middle,
                );
                ui.painter().circle_filled(r.left_bottom(), 3.5, acc);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr("Name"));
                        crate::theme::components::field(
                            ui,
                            egui::TextEdit::singleline(&mut w.machine.name)
                                .desired_width(ui.available_width().min(300.0)),
                        );
                    });
                    let m = &w.machine;
                    let area = if w.inches {
                        format!(
                            "{:.1} \u{d7} {:.1} \u{d7} {:.1} in",
                            m.x / 25.4,
                            m.y / 25.4,
                            m.z / 25.4
                        )
                    } else {
                        format!("{:.0} \u{d7} {:.0} \u{d7} {:.0} mm", m.x, m.y, m.z)
                    };
                    let spindle = m.rpm_max.map_or(tr("not set").to_string(), |r| {
                        tr_f("up to {rpm} rpm", &[("rpm", &format!("{:.0}", r))])
                    });
                    ui.add_space(2.0);
                    egui::Grid::new("setup_facts")
                        .num_columns(2)
                        .spacing([14.0, 3.0])
                        .show(ui, |ui| {
                            ui.weak(tr("Work area"));
                            ui.label(area);
                            ui.end_row();
                            ui.weak(tr("Spindle"));
                            ui.label(spindle);
                            ui.end_row();
                            ui.weak(tr("G-code for"));
                            ui.label(post_name(m));
                            ui.end_row();
                        });
                });
            });
            if let Some(c) = w.pick.and_then(|i| setup::catalog().get(i)) {
                ui.add_space(6.0);
                if c.published() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr(
                                "Published figures; check them against your machine's manual.",
                            ))
                            .weak(),
                        )
                        .wrap(),
                    );
                    ui.hyperlink_to(tr("Source of the figures"), &c.source);
                } else {
                    ui.hyperlink_to(tr("About this machine"), &c.source);
                }
                if !c.note.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(&c.note).weak().small()).wrap());
                }
            }
        });
}
