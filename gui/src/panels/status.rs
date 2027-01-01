//! The status bar: three zones that never move. Left: what the active tool expects (the hints that were
//! drawn over the drawing). Middle: where the pointer is on the drawing (the point a click would use), from the work zero, or else
//! what the drawing holds and how much of it is selected. A note about what just happened takes the left and middle zones while it
//! lasts. Right: the toolpath's state, the estimated time (a click opens the
//! breakdown; the generator's figures are in its tooltip) and the save state.
//!
//! The layout ([`plan`]) comes from the bar's width, the text size, the language, the units and the project's machine and stock
//! extents (which size the readout), never from what is shown, so the zones start at the same x in every step and nothing moves when "Updating…" appears or another tool is picked. The middle and
//! right zones get what their widest content needs; the hints have the rest, and the bar takes a second line when the longest hint
//! ([`crate::canvas::HINTS`]) would not fit one (it is cut short only when not even two lines hold it). [`status_bar`] draws the bar
//! and the right zone; the left and middle zones are filled by [`fill`] once the views have taken this frame's input, so a hint
//! never lags behind the tool.
use crate::app::{fmt_time, App};
use eframe::egui::{self, Align, Layout, Rect, TextStyle, Ui, UiBuilder};
use patiocnc_core::i18n::{tr, tr_f};

/// The most of the bar the middle zone may take, and the least the left zone (the hints) keeps: in a bar too narrow for all of it
/// the right zone gives way first.
const MIDDLE_SHARE: f32 = 0.4;
const LEFT_SHARE: f32 = 0.2;

/// Where the three zones are drawn this frame (screen points), and in how many lines (1 or 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zones {
    pub left: Rect,
    pub middle: Rect,
    pub right: Rect,
    pub lines: usize,
}

/// The widths the middle and right zones need in a bar of `lines` lines (see [`needs`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Needs {
    pub middle: f32,
    pub right: f32,
}

fn text_w(ui: &Ui, text: String, style: TextStyle) -> f32 {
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
        .map(|t| text_w(ui, t.to_string(), TextStyle::Body))
        .fold(0.0, f32::max)
}

/// The width of the state's slot: "Updating…" with its spinner, or "checking…".
fn state_w(ui: &Ui) -> f32 {
    (12.0 + ui.spacing().item_spacing.x + text_w(ui, tr("Updating…").to_string(), TextStyle::Body))
        .max(text_w(ui, tr("checking…").to_string(), TextStyle::Body))
}

/// The widest pointer position the readout is sized for, in millimetres: as many figures before the point as twice the largest of the
/// machine's work area and the stock has in the shown unit, with a minus sign (the pointer can be beside the stock, and the view
/// shows round it), so a small machine does not reserve room for a large one.
fn widest_point(ui: &Ui, app: &App) -> f64 {
    let d = app.doc.data();
    // the pointer reads from the active sheet to the far end of the others
    let mut extent = (app.sheet_rects().iter().flatten()).fold(0.0_f64, |m, v| m.max(v.abs()));
    if let Some(m) = &d.machine {
        extent = extent.max(m.x).max(m.y);
    }
    let k = crate::widgets::len_k(ui);
    let figures = (2.0 * extent / k).max(1.0).log10().floor() + 1.0;
    let dec = if crate::widgets::inches(ui) { 4 } else { 2 };
    -(10f64.powf(figures) - 10f64.powi(-dec)) * k
}

/// "Sheet 2 " before the position with several sheets: X and Y count from the active one.
fn sheet_of(app: &App) -> String {
    let d = app.doc.data();
    let k = patiocnc_core::sheets::index_of(d, app.active_sheet()).unwrap_or(0);
    match patiocnc_core::sheets::several(d) {
        true => format!("{}  ", tr_f("Sheet {n}", &[("n", &(k + 1))])),
        false => String::new(),
    }
}

/// The widest [`sheet_of`] in this project.
fn widest_sheet(app: &App) -> String {
    let n = patiocnc_core::sheets::all(app.doc.data()).len();
    match n {
        0 | 1 => String::new(),
        n => format!("{}  ", tr_f("Sheet {n}", &[("n", &n)])),
    }
}

/// What the middle and right zones need in `ui`'s style, language and units, in a bar of `lines` lines. On one line: the readout, and
/// the state, the time and the save state side by side. On two: X over Y, and the time over the state and the save state.
pub fn needs(ui: &Ui, app: &App, lines: usize) -> Needs {
    let gap = ui.spacing().item_spacing.x;
    let v = widest_point(ui, app);
    let [x, y] = readout(ui, [v, v]);
    let mono = |t: String| text_w(ui, t, TextStyle::Monospace) + 2.0;
    // a long job's time: "99 h 59 min 59 s"
    let time = text_w(
        ui,
        tr_f("Estimated time {t}", &[("t", &fmt_time(5999.99))]),
        TextStyle::Body,
    );
    // a separator takes its own 6 points and the spacing on both sides
    let sep = 6.0 + 2.0 * gap;
    let (state, save) = (state_w(ui), save_w(ui));
    if lines == 1 {
        Needs {
            middle: mono(format!("{}{x}  {y}", widest_sheet(app))),
            right: state + gap + sep + time + sep + save + 2.0,
        }
    } else {
        Needs {
            middle: mono(format!("{}{x}", widest_sheet(app)))
                .max(mono(format!("{}{y}", widest_sheet(app)))),
            right: time.max(state + gap + sep + save) + 2.0,
        }
    }
}

/// The zones of a bar whose rows span `row`: a pure function of the row, the [`Needs`] and the number of lines.
pub fn zones(row: Rect, needs: Needs, lines: usize) -> Zones {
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
        lines,
    }
}

/// The height of a bar of `lines` lines.
fn bar_height(ui: &Ui, lines: usize) -> f32 {
    let row = ui.text_style_height(&TextStyle::Body);
    ui.spacing().interact_size.y.max(lines as f32 * row + 4.0)
}

/// How many lines the longest hint takes in a left zone `w` wide.
fn hint_lines(ui: &Ui, w: f32) -> usize {
    let font = TextStyle::Body.resolve(ui.style());
    crate::canvas::HINTS
        .iter()
        .map(|h| {
            ui.painter()
                .layout(
                    crate::shortcuts::platform(tr(h)),
                    font.clone(),
                    egui::Color32::PLACEHOLDER,
                    w.max(1.0),
                )
                .rows
                .len()
        })
        .max()
        .unwrap_or(1)
}

/// The bar's layout at `top`, across `x`: one line when the longest hint fits it, else two.
pub fn plan(ui: &Ui, app: &App, x: egui::Rangef, top: f32) -> Zones {
    let at = |lines: usize| {
        let row = Rect::from_x_y_ranges(x, top..=top + bar_height(ui, lines));
        zones(row, needs(ui, app, lines), lines)
    };
    let one = at(1);
    if hint_lines(ui, one.left.width()) <= 1 {
        one
    } else {
        at(2)
    }
}

/// The pointer readout, X and Y: the point in the shown unit from the work zero, in fixed decimals (2 in mm, 4 in inches) whatever
/// the Fractions and inch-decimals preferences say: a fraction or a changing number of decimals would make the figures jump.
fn readout(ui: &Ui, [x, y]: [f64; 2]) -> [String; 2] {
    let (k, d) = (
        crate::widgets::len_k(ui),
        if crate::widgets::inches(ui) { 4 } else { 2 },
    );
    let num = |v: f64| unsigned_zero(&format!("{:.*}", d, v / k));
    let unit = crate::widgets::len_unit(ui);
    [
        tr_f("X {x} {unit}", &[("x", &num(x)), ("unit", &unit)]),
        tr_f("Y {y} {unit}", &[("y", &num(y)), ("unit", &unit)]),
    ]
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

/// The hint of the view the pointer is in: the 3D view's in `Export` and over the 3D half of the split, else the 2D tool's. A 2D tool
/// that is running keeps its instructions while the pointer crosses into the 3D half.
pub fn hint(ctx: &egui::Context, app: &App) -> Option<&'static str> {
    let running = !app.ui.only_3d() && crate::canvas::tool_running(app);
    if app.ui.only_3d() || (app.pointer_in_3d(ctx) && !running) {
        crate::canvas::view3d_hint(app)
    } else {
        crate::canvas::tool_hint(app)
    }
}

/// The status bar: lays out the three zones and draws the right one.
pub fn status_bar(ui: &mut Ui, app: &mut App) {
    let free = ui.available_rect_before_wrap();
    let z = plan(ui, app, free.x_range(), free.min.y);
    let (row, _) = ui.allocate_exact_size(
        egui::vec2(free.width(), z.left.height()),
        egui::Sense::hover(),
    );
    let z = Zones {
        left: z.left.translate(row.min - free.min),
        middle: z.middle.translate(row.min - free.min),
        right: z.right.translate(row.min - free.min),
        ..z
    };
    let pass = ui.ctx().cumulative_pass_nr();
    ui.ctx().data_mut(|d| d.insert_temp(zones_id(), (pass, z)));
    // a message about what just happened (copied, nothing to paste) stays in the left and middle zones for six seconds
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
    // one line: state | time | save state, from the right; two: the time over the state and the save state
    let (top, bottom) = if z.lines == 1 {
        (None, z.right)
    } else {
        let mid = z.right.center().y;
        (Some(z.right.with_max_y(mid)), z.right.with_min_y(mid))
    };
    let rtl = |ui: &mut Ui, rect: Rect, add: &mut dyn FnMut(&mut Ui)| {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                add(ui)
            },
        );
    };
    let mut toggle_time = false;
    if let Some(top) = top {
        rtl(ui, top, &mut |ui| toggle_time = time_label(ui, app, slow));
    }
    rtl(ui, bottom, &mut |ui| {
        save_label(ui, app);
        ui.separator();
        if top.is_none() && time_label(ui, app, slow) {
            toggle_time = true;
        }
        if top.is_none() && app.tp.state.output.is_some() {
            ui.separator();
        }
        state_label(ui, app, slow);
    });
    if toggle_time {
        app.ui.win.time = !app.ui.win.time;
    }
}

/// The save state, in a slot as wide as its longest text so what is beside it stays where it is when the project is changed or saved.
fn save_label(ui: &mut Ui, app: &mut App) {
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
    let (w, h) = (save_w(ui).min(ui.available_width()), ui.available_height());
    ui.allocate_ui_with_layout(
        egui::vec2(w, h),
        Layout::left_to_right(Align::Center),
        |ui| crate::compareui::status_label(ui, &app.doc, &mut app.ui.win.compare, short, &status),
    );
}

/// The estimated time, when there is a toolpath; true when it was clicked (it opens the breakdown by operation).
fn time_label(ui: &mut Ui, app: &App, slow: bool) -> bool {
    let Some(o) = &app.tp.state.output else {
        return false;
    };
    // the other sheets are cut too: they count towards the totals
    let (mut tm, mut ct, mut cl, mut ln) =
        (o.time_min, o.cut_time_min, o.cut_len_mm, o.lines.len());
    for pp in &app.tp.state.others {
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
    let duration = fmt_time(tm);
    let full = tr_f("Estimated time {t}", &[("t", &duration)]);
    let tip = format!("{full}\n{tip}");
    let mut text = egui::RichText::new(
        if text_w(ui, full.clone(), TextStyle::Body) <= ui.available_width() {
            full
        } else {
            duration
        },
    );
    if slow || app.gen_deferred() {
        text = text.color(ui.visuals().weak_text_color());
    }
    ui.add(
        egui::Label::new(text)
            .truncate()
            .sense(egui::Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tip)
    .clicked()
}

/// The toolpath's state, in what is left of its line: what it is doing, or why there is none.
fn state_label(ui: &mut Ui, app: &App, slow: bool) {
    let h = ui.available_height();
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), h), Layout::left_to_right(Align::Center), |ui| {
        if slow {
            ui.add(egui::Spinner::new().size(12.0));
            ui.add(egui::Label::new(tr("Updating…")).truncate()).on_hover_text(tr(
                "The figures after this are from the toolpath before your last change; they are replaced when the new one is ready",
            ));
            return;
        }
        // the toolpath checks are worked out after the toolpath ("checking…"); their list opens from the header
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
    });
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
    // a text in as many lines as the bar has, cut short only where they do not hold it (the whole of it on hover)
    let lines = |ui: &mut Ui, text: String, color: egui::Color32| {
        let font = TextStyle::Body.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple(text, font, color, ui.available_width());
        job.wrap.max_rows = z.lines;
        ui.add(egui::Label::new(job).wrap())
    };
    // a Part's feature is picked on every instance at once: the bar says on how many (in the left zone after the hint while the
    // middle one reads the pointer, since the feature is picked by clicking in the drawing)
    let feature = patiocnc_core::parts::feature_label(app.doc.data(), app.doc.selection());
    let hint_text = match (
        hint(ctx, app).map(crate::shortcuts::platform),
        feature.as_ref().filter(|_| pointer.is_some()),
    ) {
        (Some(h), Some(f)) => Some(format!("{f}  \u{b7}  {h}")),
        (Some(h), None) => Some(h),
        (None, Some(f)) => Some(f.to_string()),
        (None, None) => None,
    };
    // a message about what just happened takes the left and middle zones while it lasts, in as many lines as the bar has (the
    // hint and the readout come back when it goes): a note is a sentence or two, wider than the readout's zone
    let note: Option<(String, f64)> = ctx.data(|x| x.get_temp(note_id()));
    let now = ctx.input(|i| i.time);
    if let Some((msg, _)) = note.filter(|(_, t0)| now - t0 < 6.0) {
        let mut ui = zone(z.left.union(z.middle), "note");
        let ink = ui.visuals().strong_text_color();
        let font = TextStyle::Body.resolve(ui.style());
        let mut job = egui::text::LayoutJob::simple(msg.clone(), font, ink, ui.available_width());
        job.wrap.max_rows = z.lines;
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let cut = galley.elided;
        let r = ui.add(egui::Label::new(galley));
        // cut short only where the bar's lines do not hold it: the whole of it on hover
        if cut {
            r.on_hover_text(msg);
        }
        // On-screen status note expiry timer (clears after 6 s).
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        return;
    }
    if let Some(h) = hint_text {
        let mut ui = zone(z.left, "left");
        let weak = ui.visuals().weak_text_color();
        lines(&mut ui, h, weak);
    }
    let mut ui = zone(z.middle, "middle");
    if let Some([x, y]) = pointer {
        // the point a click would use (snapped), in fixed decimals and figures of one width so the text keeps still as it changes
        // (the middle zone is as wide as the widest readout within twice this machine's and stock's extent; a point farther out, or
        // a bar too narrow for it, is cut short with the whole of it on hover)
        let [tx, ty] = readout(&ui, [x, y]);
        let on = sheet_of(app);
        // over two lines Y stands under X
        let ty = match z.lines != 1 {
            true => format!("{}{ty}", " ".repeat(on.chars().count())),
            false => ty,
        };
        let tx = on + tx.as_str();
        let label = if z.lines == 1 {
            egui::Label::new(egui::RichText::new(format!("{tx}  {ty}")).monospace()).truncate()
        } else {
            egui::Label::new(egui::RichText::new(format!("{tx}\n{ty}")).monospace()).wrap()
        };
        ui.add(label)
            .on_hover_text(tr("Where the pointer is, measured from the work zero"));
    } else {
        let n = app.total_object_count();
        let sel_n = app.sel_info().obj_count;
        let count = patiocnc_core::i18n::tr_nf(
            n as u64,
            "{n} object, {sel} selected",
            "{n} objects, {sel} selected",
            &[("sel", &sel_n)],
        );
        // a Part's feature is picked on every instance at once: the bar says on how many
        // (on hover when the zone does not hold it whole)
        let whole = feature.map(|f| format!("{count}  \u{b7}  {f}"));
        let fits = whole.as_ref().is_none_or(|text| {
            let font = TextStyle::Body.resolve(ui.style());
            let mut job = egui::text::LayoutJob::simple(
                text.clone(),
                font,
                egui::Color32::PLACEHOLDER,
                ui.available_width(),
            );
            job.wrap.max_rows = z.lines;
            !ui.fonts_mut(|f| f.layout_job(job)).elided
        });
        let ink = ui.visuals().text_color();
        match whole {
            Some(text) if fits => lines(&mut ui, text, ink),
            Some(text) => lines(&mut ui, count, ink).on_hover_text(text),
            None => lines(&mut ui, count, ink),
        };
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
