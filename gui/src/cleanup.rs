//! Clean up drawing's own lines in the tool window (`patiocnc_core::tools::clean` is the tool; `toolhost` draws its form): the
//! open contours and loose ends of the shapes in reach, how many points Simplify would keep, and the switch for the loose-end
//! rings on the drawing. The canvas draws those rings and Simplify's dots while the window is open (`canvas::overlays`).
use crate::app::App;
use crate::widgets::Tip;
use eframe::egui;
use patiocnc_core::cleanup;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::tools::{clean, ToolContext};

/// The gap and simplify tolerances of the Clean up form (mm), the simplify one only while Simplify is on.
pub fn tolerances(app: &App) -> (f64, Option<f64>) {
    let v = app.tools.host.values_of(clean::ID);
    let tol = v
        .as_ref()
        .and_then(|v| v.length(clean::TOLERANCE))
        .unwrap_or(0.05);
    let simp = v.as_ref().and_then(|v| {
        v.flag(clean::SIMPLIFY)
            .filter(|on| *on)
            .and(v.length(clean::SIMPLIFY_TOLERANCE))
    });
    (tol, simp)
}

/// Runs `f` on what the tool works on in `ctx`: the shapes of groups loose, with nothing selected those of the whole drawing.
pub fn reach<R>(ctx: &ToolContext, f: impl FnOnce(&ToolContext) -> R) -> R {
    match ctx.reach(clean::DESCRIPTOR.scope).0 {
        Some(l) => f(&ctx.within(&l)),
        None => f(ctx),
    }
}

/// The lines under the Clean up form.
pub fn extras(ui: &mut egui::Ui, app: &mut App) {
    let (tol, simp) = tolerances(app);
    let (owned, stay) = reach(&ToolContext::of(&app.doc), |ctx| {
        let scope = clean::scope(ctx);
        let owned: Vec<patiocnc_core::model::LoopData> = scope
            .iter()
            .filter_map(|&i| ctx.data.loops.get(i).cloned())
            .collect();
        let stay = simp.map(|t| {
            let mut copy = ctx.data.loops.clone();
            let scope = clean::simplify_scope(ctx.data, &scope);
            let total: usize = scope.iter().map(|&i| copy[i].pts.len() / 2).sum();
            let gone = cleanup::simplify(&mut copy, &scope, t.max(1e-4));
            (total - gone, total)
        });
        (owned, stay)
    });
    let open = cleanup::open_count(&owned);
    let ends = cleanup::loose_ends(&owned, tol);
    let joinable = ends.iter().filter(|e| e.3).count();
    ui.add_space(4.0);
    if open == 0 {
        ui.label(tr("No open contours."));
    } else {
        crate::msg::line(
            ui,
            crate::app::Level::Warning,
            &tr_f(
                "{contours}, {ends} ({joinable} can be joined at this tolerance).",
                &[
                    (
                        "contours",
                        &tr_n(open as u64, "{n} open contour", "{n} open contours"),
                    ),
                    (
                        "ends",
                        &tr_n(ends.len() as u64, "{n} loose end", "{n} loose ends"),
                    ),
                    ("joinable", &joinable),
                ],
            ),
        );
    }
    if let Some((stay, total)) = stay {
        ui.weak(tr_f(
            "{stay} of {total} points would stay (green on the drawing; red ones go).",
            &[("stay", &stay), ("total", &total)],
        ));
    }
    crate::widgets::check(
        ui,
        &mut app.canvas.overlays.open_ends,
        tr("Show loose ends on the drawing"),
    )
    .tip(tr(
        "Red rings: nothing meets this end. Amber rings: another end is within the tolerance",
    ));
}
