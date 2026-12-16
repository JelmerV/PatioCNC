//! The loose ends of open contours, and the preview of Clean up's Simplify.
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
    let (clean_tol, _) = crate::cleanup::tolerances(f.app);
    let ends = patiocnc_core::cleanup::loose_ends(&f.app.doc.data().loops, clean_tol);
    for (_, _, p, joinable) in ends.into_iter().take(4000) {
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
    let app = f.app;
    let Some(simplify_tol) = crate::cleanup::tolerances(app).1 else {
        return;
    };
    let scope = crate::cleanup::simplify_scope(app);
    let total: usize = scope
        .iter()
        .map(|&i| app.doc.data().loops[i].pts.len() / 2)
        .sum();
    if total > 60_000 {
        return;
    }
    let mut after = app.doc.data().loops.clone();
    patiocnc_core::cleanup::simplify(&mut after, &scope, simplify_tol.max(1e-4));
    for &i in &scope {
        let kept: std::collections::HashSet<(i64, i64)> =
            after[i].pts.chunks(2).map(|c| (c[0], c[1])).collect();
        for c in app.doc.data().loops[i].pts.chunks(2) {
            let q = f.to_s([c[0] as f64 / 1000.0, c[1] as f64 / 1000.0]);
            if kept.contains(&(c[0], c[1])) {
                f.painter
                    .circle_filled(q, 3.0, Color32::from_rgb(40, 160, 90));
            } else {
                f.painter
                    .circle_filled(q, 2.0, Color32::from_rgb(220, 50, 47));
            }
        }
    }
}
