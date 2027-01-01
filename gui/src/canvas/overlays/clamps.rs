//! Clamps, on every sheet that uses them: keep-out rectangles on the table, lit when the pointer is over one in Select, and marked with a warning sign
//! when the toolpath runs into one.
use super::OverlayFrame;
use eframe::egui::{self, Color32, Rect, Stroke};
use patiocnc_core::i18n::{tr_f, tr_nf};
use patiocnc_core::sheets::{self, SheetView};

pub(super) fn paint(f: &OverlayFrame) {
    for s in sheets::all(f.app.doc.data()) {
        on_sheet(f, &s);
    }
}

fn on_sheet(f: &OverlayFrame, s: &SheetView) {
    let (app, painter, ui) = (f.app, f.painter, f.ui);
    let clamp_hot = f.inter.clamp_hot;
    let job = f.prep.open_job.as_deref().unwrap_or(app.doc.data());
    for (i, c) in s.clamps.iter().enumerate() {
        let (x, y) = (s.x + c.x, s.y + c.y);
        let r = Rect::from_two_pos(f.to_s([x, y]), f.to_s([x + c.w, y + c.h]));
        // its name stands above it
        if !(f.frame.rect).intersects(r.expand(2.0 * ui.text_style_height(&egui::TextStyle::Body)))
        {
            continue;
        }
        // a clamp the toolpath runs into (from the background checks; the last result stays up while a new one is worked out)
        let hit_by = app.tp.clamp_hit_by(s.id, i, job);
        let hit = !hit_by.is_empty();
        painter.rect_filled(
            r,
            2.0,
            Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, if hit { 130 } else { 55 }),
        );
        painter.rect_stroke(
            r,
            2.0,
            Stroke::new(
                if clamp_hot == Some((s.id, i)) || hit {
                    3.0_f32
                } else {
                    1.5_f32
                },
                Color32::from_rgb(0xe0, 0x1b, 0x24),
            ),
            egui::StrokeKind::Middle,
        );
        if hit {
            let ops: Vec<usize> = hit_by.into_iter().collect();
            let tip = tr_nf(
                ops.len() as u64,
                "Operation {ops} runs into this clamp",
                "Operations {ops} run into this clamp",
                &[("ops", &patiocnc_core::checks::numbers(&ops))],
            );
            // the same sign of an error as in the 3D preview, standing in the clamp's top right corner
            let c0 = r.right_top() + egui::vec2(-11.0, 23.0);
            crate::checkui::marker_sized(painter, c0, false, "", 0.85, crate::checkui::RED);
            if f.frame.hover_w.is_some()
                && f.resp.hovered()
                && ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| {
                    (p.x - c0.x).abs() < 11.0 && p.y > c0.y - 21.0 && p.y < c0.y + 3.0
                })
                && !crate::widgets::any_popup_open(ui.ctx())
            {
                crate::widgets::show_tooltip_text(
                    ui.ctx(),
                    ui.layer_id(),
                    egui::Id::unique(("clamp_hit", s.id, i)),
                    &tip,
                );
            }
        }
        painter.line_segment(
            [r.left_top(), r.right_bottom()],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, 120),
            ),
        );
        painter.line_segment(
            [r.right_top(), r.left_bottom()],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0xe0, 0x1b, 0x24, 120),
            ),
        );
        // the same names on every sheet would only be in the way of its label
        if s.id != app.active_sheet() {
            continue;
        }
        painter.text(
            r.center_top() + egui::vec2(0.0, -3.0),
            egui::Align2::CENTER_BOTTOM,
            tr_f("Clamp {n}", &[("n", &(i + 1))]),
            egui::TextStyle::Small.resolve(ui.style()),
            Color32::from_rgb(0xe0, 0x1b, 0x24),
        );
    }
}
