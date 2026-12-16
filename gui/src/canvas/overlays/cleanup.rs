//! The loose ends of open contours, and the preview of Clean up's Simplify. Both are worked out once per document version
//! (and selection and tolerance) before painting (`App::loose_end_marks`, `App::simplify_marks`).
use super::OverlayFrame;
use crate::app::App;
use eframe::egui::{Color32, Stroke};

/// Whether the Clean up window is open.
pub(super) fn cleaning(app: &App) -> bool {
    app.tools.host.is_open(patiocnc_core::tools::clean::ID)
}

/// Whether Clean up is open with Simplify on.
pub(super) fn simplifying(app: &App) -> bool {
    cleaning(app) && crate::cleanup::tolerances(app).1.is_some()
}

/// Red where nothing meets an end, amber where another end is within the cleanup tolerance.
pub(super) fn loose_ends(f: &OverlayFrame) {
    for &(p, joinable) in f.prep.loose_ends.iter().flat_map(|m| m.iter()) {
        let col = if joinable {
            Color32::from_rgb(235, 150, 20)
        } else {
            Color32::from_rgb(220, 50, 47)
        };
        f.painter
            .circle_stroke(f.to_s(p), 7.0, Stroke::new(2.0_f32, col));
    }
}

/// Red dots on the points that would go, green on the ones that stay.
pub(super) fn simplify_dots(f: &OverlayFrame) {
    for &(p, kept) in f.prep.simplify_dots.iter().flat_map(|m| m.iter()) {
        if kept {
            f.painter
                .circle_filled(f.to_s(p), 3.0, Color32::from_rgb(40, 160, 90));
        } else {
            f.painter
                .circle_filled(f.to_s(p), 2.0, Color32::from_rgb(220, 50, 47));
        }
    }
}
