//! The status bar (workspace decision W9): three zones that never move. Left: what the active tool expects (the hints that were
//! drawn over the drawing). Middle: where the pointer is on the drawing (the point a click would use), from the work zero, or else
//! what the drawing holds and how much of it is selected. Right: the toolpath's state, the estimated time (a click opens the breakdown; the generator's figures are
//! in its tooltip) and the save state.
//!
//! The zones' places come from the bar's width and the text scale alone, so they start at the same x in every step and do not shift
//! when "Updating…" or "checking…" appears. [`status_bar`] draws the bar and the right zone where the panel is laid out; the left and
//! middle zones are filled by [`fill`] once the views have taken this frame's input, so a hint never lags behind the tool.
use crate::app::{fmt_time, App};
use eframe::egui::{self, Align, Layout, Rect, Ui, UiBuilder};
use patiocnc_core::i18n::{tr, tr_f};

/// The most of the bar the middle zone may take, and the least the left zone (the hints) keeps: in a bar too narrow for all of it
/// the right zone gives way first. The hints are cut short with "…" (the whole hint on hover).
const MIDDLE_SHARE: f32 = 0.4;
const LEFT_SHARE: f32 = 0.2;

/// Where the three zones are drawn this frame (screen points; each spans the bar's row).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub left: Rect,
    pub middle: Rect,
    pub right: Rect,
}

/// The widths the middle and right zones need, measured in the bar's fonts at the current text size, language and units, never
/// from what they show now: the widest pointer readout, and the widest toolpath state, a long time and the widest save state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Needs {
    pub middle: f32,
    pub right: f32,
}

fn text_w(ui: &Ui, text: String, style: egui::TextStyle) -> f32 {
    let font = style.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(text, font, egui::Color32::PLACEHOLDER)
        .size()
        .x
}

/// The width of the save state's slot: its longest text.
fn save_w(ui: &Ui) -> f32 {
    [tr("Unsaved changes"), tr("New project"), tr("Saved")]
        .into_iter()
        .map(|t| text_w(ui, t.to_string(), egui::TextStyle::Body))
        .fold(0.0, f32::max)
}

/// What the zones need in `ui`'s style and units (see [`Needs`]).
pub fn needs(ui: &Ui) -> Needs {
    let gap = ui.spacing().item_spacing.x;
    // the widest readout: four figures before the point and a minus sign (two decimals in mm, four in inches)
    let v = if crate::widgets::inches(ui) {
        -999.9999
    } else {
        -9999.99
    } * crate::widgets::len_k(ui);
    let middle = text_w(ui, readout(ui, [v, v]), egui::TextStyle::Monospace) + 2.0;
    let state = (12.0 + gap + text_w(ui, tr("Updating…").to_string(), egui::TextStyle::Body)).max(
        text_w(ui, tr("checking…").to_string(), egui::TextStyle::Body),
    );
    let time = text_w(
        ui,
        tr_f("Estimated time {t}", &[("t", &fmt_time(599.99))]),
        egui::TextStyle::Body,
    );
    // a separator takes its own 6 points and the spacing on both sides
    let sep = 6.0 + 2.0 * gap;
    Needs {
        middle,
        right: state + gap + sep + time + sep + save_w(ui) + 2.0,
    }
}

/// The zones of a bar whose row is `row`: a pure function of the row and the measured [`Needs`], so no content can move them.
pub fn zones(row: Rect, needs: Needs) -> Zones {
    let w = row.width().max(0.0);
    let gap = crate::theme::space::L;
    let middle = needs.middle.min(w * MIDDLE_SHARE);
    let right = needs
        .right
        .min(w * (1.0 - LEFT_SHARE) - middle - 2.0 * gap)
        .max(0.0);
    let x2 = row.max.x - right;
    let x1 = x2 - gap - middle;
    let span = |a: f32, b: f32| Rect::from_x_y_ranges(a..=b.max(a), row.y_range());
    Zones {
        left: span(row.min.x, x1 - gap),
        middle: span(x1, x1 + middle),
        right: span(x2, row.max.x),
    }
}

/// The pointer readout: the point in the shown unit from the work zero, in fixed decimals.
fn readout(ui: &Ui, [x, y]: [f64; 2]) -> String {
    let (k, d) = (
        crate::widgets::len_k(ui),
        if crate::widgets::inches(ui) { 4 } else { 2 },
    );
    let num = |v: f64| unsigned_zero(&format!("{:.*}", d, v / k));
    tr_f(
        "X {x}  Y {y} {unit}",
        &[
            ("x", &num(x)),
            ("y", &num(y)),
            ("unit", &crate::widgets::len_unit(ui)),
        ],
    )
}

fn zones_id() -> egui::Id {
    egui::Id::unique("status_zones")
}

fn pointer_id() -> egui::Id {
    egui::Id::unique("status_pointer")
}

fn note_id() -> egui::Id {
    egui::Id::unique("status_note")
}

/// The zones the status bar laid out in this frame, if it was drawn.
pub fn zones_now(ctx: &egui::Context) -> Option<Zones> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Zones)>(zones_id()))
        .and_then(|(p, z)| (p == pass).then_some(z))
}

/// The zones of the last frame the status bar was drawn in (for tests, which look after the frame).
#[cfg(test)]
pub fn last_zones(ctx: &egui::Context) -> Option<Zones> {
    ctx.data(|d| d.get_temp::<(u64, Zones)>(zones_id()))
        .map(|(_, z)| z)
}

/// The drawing tells where the pointer is (millimetres from the work zero), or `None` when it is not over the drawing.
pub fn pointer_at(ctx: &egui::Context, at: Option<[f64; 2]>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(pointer_id(), (pass, at)));
}

fn pointer_now(ctx: &egui::Context) -> Option<[f64; 2]> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, Option<[f64; 2]>)>(pointer_id()))
        .and_then(|(p, at)| (p == pass).then_some(at).flatten())
}

/// The hint of the view the pointer is in: the 3D view's in `Export` and over the 3D half of the split, else the 2D tool's.
pub fn hint(ctx: &egui::Context, app: &App) -> Option<&'static str> {
    if app.ui.only_3d() || app.pointer_in_3d(ctx) {
        crate::canvas::view3d_hint(app)
    } else {
        crate::canvas::tool_hint(app)
    }
}

/// The status bar: lays out the three zones and draws the right one.
pub fn status_bar(ui: &mut Ui, app: &mut App) {
    let h = ui.spacing().interact_size.y;
    let (row, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), h), egui::Sense::hover());
    let z = zones(row, needs(ui));
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(zones_id(), (pass, z)));
    // a message about what just happened (copied, nothing to paste) stays in the middle zone for six seconds
    if let Some(msg) = app.ui.note.take() {
        let now = ui.input(|i| i.time);
        ui.ctx().data_mut(|x| x.insert_temp(note_id(), (msg, now)));
    }
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    for x in [z.middle.min.x, z.right.min.x] {
        let x = x - crate::theme::space::L / 2.0;
        ui.painter()
            .vline(x, row.shrink2(egui::vec2(0.0, 3.0)).y_range(), line);
    }
    let mut toggle_time = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(z.right)
            .layout(Layout::right_to_left(Align::Center)),
        |ui| {
            ui.set_clip_rect(z.right.intersect(ui.clip_rect()));
            toggle_time = right_zone(ui, app);
        },
    );
    if toggle_time {
        app.ui.win.time = !app.ui.win.time;
    }
}

/// The save state at the right end, the estimated time before it, the toolpath's state in what is left. True when the time was clicked.
fn right_zone(ui: &mut Ui, app: &mut App) -> bool {
    let status = app.ui.recovery.status(
        app.doc.dirty(),
        app.doc.path(),
        app.ui.prefs.autosave_enabled.unwrap_or(true),
    );
    let short = if app.doc.dirty() {
        tr("Unsaved changes")
    } else if app.doc.path().is_empty() {
        tr("New project")
    } else {
        tr("Saved")
    };
    // the save state has the width of its longest text, so the time beside it stays where it is when the project is changed or saved
    let save_w = save_w(ui);
    let h = ui.available_height();
    ui.allocate_ui_with_layout(
        egui::vec2(save_w.min(ui.available_width()), h),
        Layout::left_to_right(Align::Center),
        |ui| crate::compareui::status_label(ui, &app.doc, &mut app.ui.win.compare, short, &status),
    );
    ui.separator();
    // a generation that takes a moment shows itself; quick ones (most) do not, so the bar does not flicker
    let slow = app
        .tp
        .jobs
        .gen_started
        .is_some_and(|t| t.elapsed().as_millis() > 200);
    if slow {
        // On-screen spinner animation while generation runs past the 200 ms threshold.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    } else if let Some(started) = app.tp.jobs.gen_started {
        // Wake once at the 200 ms threshold to show the spinner if generation is still running.
        let left = std::time::Duration::from_millis(200).saturating_sub(started.elapsed());
        if !left.is_zero() {
            ui.ctx().request_repaint_after(left);
        }
    }
    let mut clicked = false;
    if let Some(o) = &app.tp.state.output {
        // the plug pieces are cut too: they count towards the totals
        let (mut tm, mut ct, mut cl, mut ln) =
            (o.time_min, o.cut_time_min, o.cut_len_mm, o.lines.len());
        for pp in &app.tp.state.pieces {
            tm += pp.output.time_min;
            ct += pp.output.cut_time_min;
            cl += pp.output.cut_len_mm;
            ln += pp.output.lines.len();
        }
        // the generator's figures are for whoever wants them: in the tooltip, under what the click does
        let tip = [
            tr("Click to see where the time goes, operation by operation").to_string(),
            tr_f("cutting {t}", &[("t", &fmt_time(ct))]),
            tr_f(
                "cut length {len}",
                &[("len", &crate::widgets::fmt_len(ui, cl))],
            ),
            tr_f(
                "{n} lines, generated in {ms} ms",
                &[("n", &ln), ("ms", &format!("{:.0}", app.tp.state.gen_ms))],
            ),
        ]
        .join("\n");
        // the figures of a toolpath that is out of date are drawn faint
        let mut text = egui::RichText::new(tr_f("Estimated time {t}", &[("t", &fmt_time(tm))]));
        if slow || app.gen_deferred() {
            text = text.color(ui.visuals().weak_text_color());
        }
        let r = ui
            .add(
                egui::Label::new(text)
                    .truncate()
                    .sense(egui::Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        clicked = r.clicked();
        ui.separator();
    }
    // the state: what the toolpath is doing, or why there is none
    let h = ui.available_height();
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), h),
        Layout::left_to_right(Align::Center),
        |ui| {
            if slow {
                ui.add(egui::Spinner::new().size(12.0));
                ui.add(egui::Label::new(tr("Updating…")).truncate())
                    .on_hover_text(tr("The figures after this are from the toolpath before your last change; they are replaced when the new one is ready"));
                return;
            }
            // the toolpath checks are worked out after the toolpath ("checking…"); their list opens from the bar under the header
            crate::checkui::chip(ui, &app.tp);
            if app.tp.state.output.is_some() {
                return;
            }
            let text = match &app.tp.state.gen_error {
                // the first toolpath of a project is still being worked out: the spinner says so once it takes a moment
                None if app.gen_stale() => return,
                None if app.doc.data().ops.is_empty() => tr("Add an operation to generate G-code").to_string(),
                None => tr("No G-code").to_string(),
                Some(e) => crate::widgets::localize(ui, e),
            };
            ui.add(egui::Label::new(text).truncate());
        },
    );
    clicked
}

/// Fills the left and middle zones, after the views have answered this frame's input. Does nothing when the bar was not drawn.
pub fn fill(ctx: &egui::Context, app: &mut App) {
    let Some(z) = zones_now(ctx) else {
        return;
    };
    let pointer = pointer_now(ctx);
    ctx.data_mut(|d| d.remove::<(u64, Option<[f64; 2]>)>(pointer_id()));
    let zone = |rect: Rect, id: &str| {
        let mut ui = Ui::new(
            ctx.clone(),
            egui::Id::unique(("status_zone", id)),
            UiBuilder::new()
                .layer_id(egui::LayerId::background())
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        ui.set_clip_rect(rect);
        ui
    };
    if let Some(h) = hint(ctx, app) {
        zone(z.left, "left").add(egui::Label::new(egui::RichText::new(h).weak()).truncate());
    }
    let mut ui = zone(z.middle, "middle");
    let note: Option<(String, f64)> = ctx.data(|x| x.get_temp(note_id()));
    let now = ctx.input(|i| i.time);
    if let Some((msg, _)) = note.filter(|(_, t0)| now - t0 < 6.0) {
        ui.add(egui::Label::new(egui::RichText::new(msg).strong()).truncate());
        // On-screen status note expiry timer (clears after 6 s).
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    } else if let Some([x, y]) = pointer {
        // the point a click would use (snapped), in fixed decimals and figures of one width so the text keeps still as it changes
        // (the middle zone is as wide as the widest readout: it is never cut)
        let text = readout(&ui, [x, y]);
        ui.add(egui::Label::new(egui::RichText::new(text).monospace()).truncate())
            .on_hover_text(tr("Where the pointer is, measured from the work zero"));
    } else {
        let n = app.total_object_count();
        let sel_n = app.sel_info().obj_count;
        let mut text = patiocnc_core::i18n::tr_nf(
            n as u64,
            "{n} shape, {sel} selected",
            "{n} shapes, {sel} selected",
            &[("sel", &sel_n)],
        );
        // a Part's feature is picked on every instance at once: the bar says on how many
        if let Some(f) = patiocnc_core::parts::feature_label(app.doc.data(), app.doc.selection()) {
            text = format!("{text}  \u{b7}  {f}");
        }
        ui.add(egui::Label::new(text).truncate());
    }
}

/// "-0.00" (a value just below zero, rounded) reads as "0.00".
fn unsigned_zero(s: &str) -> String {
    match s.strip_prefix('-') {
        Some(rest) if rest.chars().filter(char::is_ascii_digit).all(|c| c == '0') => {
            rest.to_string()
        }
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests;
