//! The findings of the toolpath checks (workspace decision W8). The header's Checks button counts them ([`counts`]) and opens the
//! one list that says them in words ([`list`]), which leads to the field that resolves each ([`follow`]). Here: whether they are
//! about the program on hand, their markers in the drawing and the 3D view, and the question before an export.
use crate::app::{App, Document, Level};
use eframe::egui::{self, Color32, Pos2, Stroke};
use patiocnc_core::checks::Finding;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::ProjectData;

pub mod counts;
mod follow;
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

    /// Those that count for an operation's state (`opstate::counts_for_operation`), each with its place among all.
    pub fn iter(&self) -> impl Iterator<Item = (usize, &Finding)> {
        let all = self.findings.iter().enumerate();
        all.filter(|(_, f)| patiocnc_core::opstate::counts_for_operation(f))
    }
}

pub const RED: Color32 = Color32::from_rgb(0xe0, 0x1b, 0x24);

/// "checking…" in the toolpath state of the status bar's right zone while the warnings are being worked out.
pub fn chip(ui: &mut egui::Ui, tp: &crate::app::Toolpaths) {
    if tp.state.output.is_some() && tp.jobs.checks_job.is_some() {
        ui.weak(tr("checking…"));
    }
}

/// A warning sign in the 3D preview: a small dot on the exact spot, and a red triangle with a "!" standing over it. The picked
/// warning is larger and says what it is.
pub fn marker(painter: &egui::Painter, at: Pos2, selected: bool, what: &str) {
    marker_sized(painter, at, selected, what, 1.0);
}

/// The same sign at `scale` times its size (the 2D drawing shows it smaller).
pub fn marker_sized(painter: &egui::Painter, at: Pos2, selected: bool, what: &str, scale: f32) {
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
    painter.circle_filled(at, 2.2 * scale, RED);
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
        RED,
        Stroke::new(1.0_f32, RED),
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

/// Goes to the move of warning `i` in the 3D preview; nothing happens when the warnings are of an older program, whose moves are gone.
pub fn show_in_3d(tp: &crate::app::Toolpaths, chrome: &mut crate::app::Chrome, i: usize) {
    if !tp.checks_current() {
        return;
    }
    let Some(mv) = tp.state.checks.get(i).and_then(|f| f.mv) else {
        return;
    };
    chrome.check_sel = Some(i);
    chrome.v3.part = tp.state.checks.part(i).unwrap_or(0);
    chrome.v3.goto_mv = Some(mv);
    chrome.show_in_3d();
    chrome.v3.playing = false;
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
    if tp.jobs.checks_job.is_some() {
        return Some(tr("checking…"));
    }
    // Current output with no check running and none recorded for it: the worker died (`Poll::Lost`). Nothing
    // reruns it until the next change, so the reason must not promise a check that is on its way.
    (state.checks_ver != state.out_ver)
        .then(|| tr("The checks could not run. They run again after the next change."))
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

/// The most collisions "Before you export" says in words.
const GATE_ROWS: usize = 3;

/// What "Before you export" is about: the collisions with a clamp in words, the other findings as a number.
fn gate_findings(
    ui: &mut egui::Ui,
    tp: &crate::app::Toolpaths,
    drawn: &Drawn,
    waiting: Option<&str>,
) {
    let found = counts::Counts::of(tp, drawn).filter(|_| waiting.is_none());
    let found = found.map(counts::Counts::all);
    let Some(found) = found.filter(|c| c.total() > 0) else {
        let why = waiting.unwrap_or(tr("No unresolved toolpath warnings"));
        ui.add(egui::Label::new(why).wrap());
        return;
    };
    let row = |ui: &mut egui::Ui, level: Level, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.horizontal_top(|ui| {
            crate::msg::sign(ui, level);
            ui.vertical(add);
        });
        ui.add_space(4.0);
    };
    let errors = tp
        .state
        .checks
        .findings()
        .filter(|f| counts::level(f) == Level::Error);
    for f in errors.take(GATE_ROWS) {
        row(ui, Level::Error, &mut |ui| {
            ui.strong(f.title());
            ui.add(egui::Label::new(crate::widgets::localize(ui, &f.msg)).wrap());
        });
    }
    if found.errors > GATE_ROWS {
        ui.weak(tr_f("…and {n} more", &[("n", &(found.errors - GATE_ROWS))]));
        ui.add_space(4.0);
    }
    if found.warnings > 0 {
        row(ui, Level::Warning, &mut |ui| {
            ui.strong(tr_n(found.warnings as u64, "{n} warning", "{n} warnings"));
        });
    }
}

/// "Before you export": the findings about the toolpath, asked once (only while there are some). Review warnings, the primary
/// action, opens the list; Export anyway goes on to the export window and remembers these warnings; Cancel goes back.
pub fn export_gate(ctx: &egui::Context, app: &mut App) {
    if !app.ui.win.export_warn {
        return;
    }
    // the program can change behind the question: warnings of the one before are neither shown nor accepted for this one
    let waiting = unavailable(&app.tp);
    let drawn = app.drawing_checks();
    let (mut close, mut review, mut go) = (false, false, false);
    egui::Window::new("Before you export").frame(crate::csd::dialog_frame(ctx)).constrain_to(crate::csd::dialog_bounds(ctx)).title_bar(false).collapsible(false).movable(false).resizable(false)
        .pivot(egui::Align2::CENTER_CENTER).current_pos(crate::csd::spot(ctx, "Before you export", ctx.content_rect().center())).show(ctx, crate::csd::trapped(|ui| {
        ui.set_width(crate::csd::dialog_w(480.0));
        if crate::csd::dialog_header(ui, tr("Before you export"), true) { close = true; }
        ui.add_space(8.0);
        gate_findings(ui, &app.tp, &drawn, waiting);
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new(tr("The G-code can still be written. You will not be asked again until the warnings change.")).weak()).wrap());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // looking at the warnings is the action this window is for; writing the file without is the other way on
                if ui.add(crate::theme::components::primary(ui, tr("Review warnings"))).clicked() { review = true; }
                if ui.add_enabled(waiting.is_none(), egui::Button::new(tr("Export anyway"))).on_disabled_hover_text(waiting.unwrap_or_default()).clicked() { go = true; }
                if ui.button(tr("Cancel")).clicked() { close = true; }
            });
        });
        ui.add_space(4.0);
    }));
    if go {
        app.ui.export_ack = app.checks_key();
        app.ui.win.export_warn = false;
        app.export_gcode_dialog();
    } else if review {
        app.ui.win.export_warn = false;
        app.ui.open_checks();
    } else if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.ui.win.export_warn = false;
    }
}

#[cfg(test)]
pub mod tests;
