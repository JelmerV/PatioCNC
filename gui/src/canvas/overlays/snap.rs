//! The snap marker: the object snap point the active gesture or the placing tool actually used in this frame, nothing
//! else, with the kind of point it is.
use super::OverlayFrame;
use eframe::egui::{self, Rect, Stroke, Vec2};

pub(super) fn paint(f: &OverlayFrame) {
    let Some(m) = f.app.canvas.snap_hit.get() else {
        return;
    };
    let (painter, th) = (f.painter, f.app.ui.theme);
    let c = f.to_s(m.p);
    let st = Stroke::new(2.0_f32, th.shape_selected());
    match m.kind {
        crate::osnap::Kind::Corner | crate::osnap::Kind::Stock | crate::osnap::Kind::Node => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(11.0)),
                0.0,
                st,
                egui::StrokeKind::Middle,
            );
        }
        crate::osnap::Kind::Midpoint | crate::osnap::Kind::Quadrant => {
            painter.add(egui::Shape::closed_line(
                vec![
                    c + Vec2::new(0.0, -6.0),
                    c + Vec2::new(6.0, 5.0),
                    c + Vec2::new(-6.0, 5.0),
                ],
                st,
            ));
        }
        crate::osnap::Kind::Edge => {
            let (x, y) = (Vec2::new(6.0, 0.0), Vec2::new(0.0, 6.0));
            painter.add(egui::Shape::closed_line(
                vec![c - y, c + x, c + y, c - x],
                st,
            ));
        }
        crate::osnap::Kind::Centre => {
            painter.circle_stroke(c, 6.0, st);
            painter.circle_filled(c, 1.5, th.shape_selected());
        }
        crate::osnap::Kind::Crossing => {
            painter.line_segment([c + Vec2::new(-6.0, -6.0), c + Vec2::new(6.0, 6.0)], st);
            painter.line_segment([c + Vec2::new(-6.0, 6.0), c + Vec2::new(6.0, -6.0)], st);
        }
    }
    painter.text(
        c + Vec2::new(10.0, 10.0),
        egui::Align2::LEFT_TOP,
        m.kind.label(),
        egui::FontId::proportional(11.0),
        th.shape_selected(),
    );
}
