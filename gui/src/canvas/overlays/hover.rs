//! What the other windows point at on the drawing: where an undo in the History window would put shapes back, and the
//! hidden shapes whose rows the pointer is over in the object list.
use super::OverlayFrame;
use eframe::egui::{self, Pos2, Stroke};
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes;

/// The points of `l` on the screen, closed when it is.
fn screen_pts(f: &OverlayFrame, l: &patiocnc_core::model::LoopData) -> Vec<Pos2> {
    let mut pts: Vec<Pos2> = l
        .pts
        .chunks_exact(2)
        .map(|c| f.to_s([c[0] as f64 / shapes::S, c[1] as f64 / shapes::S]))
        .collect();
    if l.closed() {
        if let Some(first) = pts.first().copied() {
            pts.push(first);
        }
    }
    pts
}

/// The History window's preview: where the shapes an undo touches would go back to, dashed.
pub(super) fn history_ghosts(f: &OverlayFrame) {
    let accent = f.app.ui.theme.accent();
    for l in crate::hoverlink::hovered_ghosts(f.painter.ctx()) {
        let pts = screen_pts(f, &l);
        if pts.len() > 1 {
            f.painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5_f32, accent.gamma_multiply(0.8)),
                6.0,
                4.0,
            ));
        } else if let Some(p) = pts.first() {
            f.painter
                .circle_stroke(*p, 5.0, Stroke::new(1.5_f32, accent.gamma_multiply(0.8)));
        }
    }
}

/// A hidden object the pointer is over in the object list is suggested, dashed, so it can still be found.
pub(super) fn listed_hidden(f: &OverlayFrame) {
    if f.listed.is_empty() {
        return;
    }
    let d = f.app.doc.data();
    let listed: std::collections::HashSet<ObjectId> = f.listed.iter().copied().collect();
    for l in d
        .loops
        .iter()
        .filter(|l| listed.contains(&l.id) && d.shape_hidden(l))
    {
        let pts = screen_pts(f, l);
        if pts.len() > 1 {
            f.painter.extend(egui::Shape::dashed_line(
                &pts,
                Stroke::new(1.5_f32, f.app.ui.theme.accent()),
                5.0,
                4.0,
            ));
        }
    }
}
