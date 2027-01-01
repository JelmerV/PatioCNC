//! The findings of the toolpath checks. The header's Checks button counts them ([`counts`]) and opens the
//! one list that says them in words ([`list`]), which leads to the field that resolves each ([`follow`]); an export asks about them
//! first ([`gate`]). Here: whether they are about the program on hand, and their markers in the drawing and the 3D view.
use crate::app::Document;
use eframe::egui::{self, Color32, Pos2, Stroke};
use patiocnc_core::checks::Finding;
use patiocnc_core::i18n::tr;
use patiocnc_core::model::ProjectData;

pub mod counts;
mod follow;
pub mod gate;
pub mod list;

/// What is wrong with the drawing of the whole job as it is now, for the Checks ([`App::drawing_checks`]). The toolpath and what
/// is found in it are always of the whole job, also while a group is open for editing.
#[derive(Clone)]
pub struct Drawn {
    pub findings: std::sync::Arc<Vec<Finding>>,
    /// The whole job, with a group open: the document is then that group alone ([`App::open_job`]).
    pub job: Option<std::sync::Arc<ProjectData>>,
}

impl Drawn {
    /// The project they are of: `doc` unless a group is open.
    pub fn job<'a>(&'a self, doc: &'a Document) -> &'a ProjectData {
        self.job.as_deref().unwrap_or_else(|| doc.data())
    }

    /// Those that are counted, listed and asked about ([`Finding::counts`]), each with its place among all.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &Finding)> {
        let all = self.findings.iter().enumerate();
        all.filter(|(_, f)| f.counts())
    }
}

/// The two signs in the drawing and the 3D view, where the ground is wood in both themes: an error and a warning.
pub const RED: Color32 = Color32::from_rgb(0xe0, 0x1b, 0x24);
pub const ORANGE: Color32 = Color32::from_rgb(0xd3, 0x54, 0x00);

/// "checking…" in the toolpath state of the status bar's right zone while the warnings are being worked out.
pub fn chip(ui: &mut egui::Ui, tp: &crate::app::Toolpaths) {
    if tp.state.output.is_some() && tp.jobs.checks_job.is_some() {
        ui.weak(tr("checking…"));
    }
}

/// The sign of a finding in the 3D preview: a small dot on the exact spot, and a triangle with a "!" standing over it, red for an
/// error and orange for a warning. The picked one is larger and says what it is.
pub fn marker(painter: &egui::Painter, f: &Finding, at: Pos2, selected: bool) {
    let col = match counts::level(f) {
        crate::app::Level::Error => RED,
        _ => ORANGE,
    };
    marker_sized(painter, at, selected, f.kind.title(), 1.0, col);
}

/// The same sign at `scale` times its size (the 2D drawing shows it smaller).
pub fn marker_sized(
    painter: &egui::Painter,
    at: Pos2,
    selected: bool,
    what: &str,
    scale: f32,
    col: Color32,
) {
    let (w, h) = if selected {
        (30.0_f32 * scale, 26.0_f32 * scale)
    } else {
        (21.0_f32 * scale, 18.0_f32 * scale)
    };
    let base = at + egui::vec2(0.0, -4.0 * scale);
    let top = base + egui::vec2(0.0, -h);
    let (l, r) = (
        base + egui::vec2(-w / 2.0, 0.0),
        base + egui::vec2(w / 2.0, 0.0),
    );
    painter.line_segment([at, base], Stroke::new(2.0_f32 * scale, Color32::WHITE));
    painter.circle_filled(at, 3.5 * scale, Color32::WHITE);
    painter.circle_filled(at, 2.2 * scale, col);
    // a white rim first, so the sign reads on wood, shadow and the dark background alike
    let grow = |p: Pos2, dir: egui::Vec2| p + dir * 2.2 * scale;
    painter.add(egui::Shape::convex_polygon(
        vec![
            grow(top, egui::vec2(0.0, -1.0)),
            grow(r, egui::vec2(1.0, 0.6)),
            grow(l, egui::vec2(-1.0, 0.6)),
        ],
        Color32::WHITE,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![top, r, l],
        col,
        Stroke::new(1.0_f32, col),
    ));
    let c = base + egui::vec2(0.0, -h * 0.38);
    let k = h / 18.0;
    painter.line_segment(
        [c + egui::vec2(0.0, -4.5 * k), c + egui::vec2(0.0, 1.2 * k)],
        Stroke::new(1.8_f32 * k.max(1.0 * scale), Color32::WHITE),
    );
    painter.circle_filled(
        c + egui::vec2(0.0, 4.2 * k),
        1.1 * k.max(1.0),
        Color32::WHITE,
    );
    if selected && !what.is_empty() {
        let g = painter.layout_no_wrap(
            what.to_string(),
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
        let rect = egui::Rect::from_min_size(
            Pos2::new(r.x + 8.0, base.y - h * 0.5 - g.size().y / 2.0 - 3.0),
            g.size() + egui::vec2(12.0, 6.0),
        );
        painter.rect_filled(rect, 5.0, Color32::from_black_alpha(190));
        painter.galley(rect.min + egui::vec2(6.0, 3.0), g, Color32::WHITE);
    }
}

impl crate::app::App {
    /// The sheet whose program warning `i` is about.
    pub fn sheet_of_finding(&self, i: usize) -> Option<patiocnc_core::ids::ObjectId> {
        let st = &self.tp.state;
        Some(st.part(st.checks.part(i)?)?.id)
    }

    /// Goes to the move of warning `i` in the 3D preview, on its sheet; nothing happens when the warnings are of an older program, whose
    /// moves are gone.
    pub fn show_finding(&mut self, i: usize) {
        if !self.tp.checks_current() {
            return;
        }
        let mv = self.tp.state.checks.get(i).and_then(|f| f.mv);
        let (Some(mv), Some(sheet)) = (mv, self.sheet_of_finding(i)) else {
            return;
        };
        self.set_active_sheet(sheet);
        self.ui.check_sel = Some(i);
        self.ui.v3.goto_mv = Some(mv);
        self.ui.show_in_3d();
        self.ui.v3.playing = false;
    }
}

/// Why the findings on hand (or that there are none) say nothing about the program on hand: every place that shows or counts them
/// asks here, so an unchecked result is never a clean one. `None` when they do.
pub fn unavailable(tp: &crate::app::Toolpaths) -> Option<&'static str> {
    let state = &tp.state;
    if let Some(reason) = patiocnc_core::why::toolpath(
        state.output.is_some(),
        tp.gen_stale(),
        state.gen_error.as_deref(),
    ) {
        return Some(tr(reason));
    }
    // checks that stopped with an error are not on their way: that is a finding (`checks::Kind::Unchecked`)
    (state.checks_ver != state.out_ver).then(|| tr("checking…"))
}

/// A warning line: the painted triangle, then the text wrapped beside it, both in `col`.
pub fn warn_line(ui: &mut egui::Ui, col: Color32, text: &str) -> egui::Response {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        crate::msg::sign(ui, crate::app::Level::Warning);
        ui.add(
            egui::Label::new(egui::RichText::new(crate::widgets::localize(ui, text)).color(col))
                .wrap(),
        )
    })
    .inner
}

#[cfg(test)]
pub mod tests;
