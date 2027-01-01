//! Design's drawing warnings, marked where they are: a sign at the first shape concerned (`patiocnc_core::checks`, worked
//! out once per document version before painting).
use super::OverlayFrame;
use crate::app::Level;
use eframe::egui::{Pos2, Vec2};
use patiocnc_core::checks::{Finding, Kind};

pub(super) fn paint(f: &OverlayFrame) {
    let found: &[Finding] = f
        .prep
        .drawing_findings
        .as_deref()
        .map_or(&[], Vec::as_slice);
    let dark = f.app.ui.theme.dark;
    let mut placed: Vec<Pos2> = Vec::new();
    for k in found.iter().filter(|k| {
        !matches!(
            k.kind,
            // `BesideSheets` has its own overlay (`sheet::waiting`)
            Kind::EmptyOperation
                | Kind::StockExceedsMachine
                | Kind::AllSkipped
                | Kind::BesideSheets
        )
    }) {
        let level = if k.kind == Kind::NoOperation {
            Level::Info
        } else {
            Level::Warning
        };
        // two findings about the same shape stand side by side
        let mut c = f.to_s([k.at[0], k.at[1]]) + Vec2::new(0.0, -14.0);
        while placed.iter().any(|p| p.distance(c) < 16.0) {
            c.x += 18.0;
        }
        placed.push(c);
        if f.frame.rect.contains(c) {
            crate::msg::paint_sign(f.painter, c, level, crate::msg::colour(level, dark));
        }
    }
}
