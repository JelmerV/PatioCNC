//! Drawing a [`Section`](super::Section)'s rows where its [`Plan`] put them: labels, controls, units, reset buttons, notes and
//! the help on hover and keyboard focus.

use eframe::egui::{self, Response, Ui};
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::settings::{FieldKind, FieldValue};

use super::plan::{number_of, unit_of, with_number};
use super::{number, Control, Ctx, Reset, Row, RowOutput};
use crate::theme;
use crate::widgets::{self, Tip};

/// Draws one line of the section: a row, and the row that shares its line. Returns what each did.
pub(super) fn draw_line(
    ui: &mut Ui,
    cx: &Ctx,
    i: usize,
    row: Row,
    next: Option<Row>,
) -> Vec<RowOutput> {
    let (plan, section) = (cx.plan, cx.section);
    if matches!(row.control, Control::Check(_)) {
        return vec![check_row(ui, cx, row)];
    }
    let h = ui.spacing().interact_size.y;
    if plan.stacked || plan.above.get(i).copied().unwrap_or(false) {
        let label = label_galley(ui, &row.label, ui.available_width());
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), label.size().y),
            egui::Sense::hover(),
        );
        let lr = paint_label(ui, section, &row, rect, label);
        let (o, below) = ui
            .horizontal(|ui| control_cells(ui, cx, i, row, lr, false, true))
            .inner;
        notes_below(ui, 0.0, below.into_iter());
        return vec![o];
    }
    let mut outs = vec![];
    let mut below = vec![];
    ui.horizontal(|ui| {
        let cell = |ui: &mut Ui, w: f32, row: &Row| {
            let label = label_galley(ui, &row.label, w);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(w, label.size().y.max(h)), egui::Sense::hover());
            (rect, label)
        };
        let (rect, label) = cell(ui, plan.label_w, &row);
        let lr = paint_label(ui, section, &row, rect, label);
        ui.add_space(plan.gap);
        let shared = next.is_some();
        let (o, n) = control_cells(ui, cx, i, row, lr, true, !shared);
        outs.push(o);
        below.extend(n);
        if let Some(second) = next {
            ui.add_space(2.0 * plan.gap);
            let (rect, label) = cell(ui, plan.label_one[i + 1], &second);
            let lr = paint_label(ui, section, &second, rect, label);
            ui.add_space(plan.gap);
            let (o, n) = control_cells(ui, cx, i + 1, second, lr, true, false);
            outs.push(o);
            below.extend(n);
        }
    });
    notes_below(ui, plan.label_w + plan.gap, below.into_iter());
    outs
}

/// The notes that did not fit on their row's line, wrapping under the controls (`indent` from the section's left edge).
pub(super) fn notes_below(ui: &mut Ui, indent: f32, notes: impl Iterator<Item = String>) {
    for n in notes {
        ui.horizontal(|ui| {
            ui.add_space(indent);
            ui.add(egui::Label::new(egui::RichText::new(n).weak()).wrap());
        });
    }
}

pub(super) fn label_galley(ui: &Ui, text: &str, w: f32) -> std::sync::Arc<egui::Galley> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    ui.painter().layout(
        text.to_string(),
        font,
        ui.visuals().text_color(),
        w.max(1.0),
    )
}

/// Paints a label in `rect` (centred on the control's line when it fits on one) and makes it a place for the row's help: a
/// greyed-out row's label takes keyboard focus, so its reason can be read without a pointer.
pub(super) fn paint_label(
    ui: &mut Ui,
    section: egui::Id,
    row: &Row,
    rect: egui::Rect,
    g: std::sync::Arc<egui::Galley>,
) -> Response {
    let y = rect.center().y - g.size().y / 2.0;
    let col = if row.why.is_some() {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    ui.painter().galley(egui::pos2(rect.left(), y), g, col);
    let sense = if row.why.is_some() {
        egui::Sense::focusable_noninteractive()
    } else {
        egui::Sense::hover()
    };
    let r = ui.interact(rect, section.with(row.key).with("label"), sense);
    if let Some(why) = &row.why {
        let help = help_text(row.tip.as_deref(), Some(why));
        let r2 = r.clone().on_hover_text(&help);
        if r2.has_focus() {
            focus_help(ui, r2.id.with("focus"), rect, &help);
        }
    }
    r
}

/// The row's help and its reason, one under the other.
pub(super) fn help_text(tip: Option<&str>, why: Option<&str>) -> String {
    [tip, why]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Shows `text` beside `rect` for as long as this is called each frame (help for a control that has keyboard focus).
pub(crate) fn focus_help(ui: &Ui, id: egui::Id, rect: egui::Rect, text: &str) {
    egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, rect).show(|ui| {
        ui.label(text);
    });
}

/// The control, its unit, its reset slot and its note (when `inline` and it fits; otherwise it is returned, for under the line),
/// at the row's position on the line.
pub(super) fn control_cells(
    ui: &mut Ui,
    cx: &Ctx,
    i: usize,
    mut row: Row,
    label: Response,
    beside_label: bool,
    inline: bool,
) -> (RowOutput, Option<String>) {
    let (plan, spacing, section) = (cx.plan, cx.spacing, cx.section);
    let row_id = section.with(row.key);
    let w = plan.ctrl.get(i).copied().unwrap_or(0.0);
    let unit = unit_of(ui, &row);
    let mut builder = egui::UiBuilder::new()
        .scope_id(row_id)
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    if row.why.is_some() {
        builder = builder.disabled();
    }
    // a greyed-out row's label already shows the help with its reason (`paint_label`): pairing it would show the help twice
    let plain_label = row.why.is_none();
    if beside_label && plain_label {
        widgets::wait_for_field(ui.ctx(), &label, &row.label);
    }
    let control = &mut row.control;
    let inner = ui.scope_builder(builder, |ui| {
        *ui.spacing_mut() = spacing.clone();
        draw_control(ui, row_id, control, w)
    });
    let inner = widgets::why_ui(inner, row.why.as_deref());
    let (resp, mut changed) = inner.inner;
    let resp = match &row.tip {
        Some(t) => {
            if !beside_label && plain_label {
                label.clone().on_hover_text(t);
            }
            resp.tip(t)
        }
        None => resp,
    };
    if row.why.is_none() {
        super::focus::drawn(row.key, &resp);
    }
    let focused = ui.ctx().memory(|m| m.focused());
    if let Some(t) = &row.tip {
        if !resp.hovered() && (focused == Some(resp.id) || focused == Some(resp.id.with("te"))) {
            focus_help(ui, row_id.with("focus"), resp.rect, t);
        }
    }
    // the unit straight after the value, in a column as wide as the widest unit, then the reset slot: numeric rows share
    // their width, so their units and reset slots line up
    if plan.has_unit.get(i).copied().unwrap_or(false) {
        ui.add_space(plan.small_gap);
        let col = ui.visuals().weak_text_color();
        // a unit that is a phrase wraps in its column (`Plan::unit_w`)
        let g = ui.painter().layout(
            unit,
            egui::TextStyle::Body.resolve(ui.style()),
            col,
            plan.unit_w.max(1.0),
        );
        let (r, _) =
            ui.allocate_exact_size(egui::vec2(plan.unit_w, g.size().y), egui::Sense::hover());
        ui.painter().galley(r.left_top(), g, col);
    }
    #[cfg(test)]
    let mut reset_slot = None;
    let mut went_back = false;
    if row.reset.is_some() {
        ui.add_space(plan.small_gap);
        let side = plan.reset_w - plan.small_gap;
        let (slot, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
        #[cfg(test)]
        {
            reset_slot = Some(slot);
        }
        if let (Some(to), None) = (&row.reset, &row.why) {
            if row.overridden.unwrap_or_else(|| !at(&row.control, to)) {
                let text = match &row.reset_tip {
                    Some(t) => t.clone(),
                    None => reset_text(ui, &row.control, to),
                };
                if reset_button(ui, row_id.with("reset"), slot, &text) {
                    put(&mut row.control, to);
                    went_back = true;
                    changed = true;
                }
            }
        }
    }
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(super::drawn_at(row.key), (resp.rect, reset_slot)));
    let mut below = row.note.take();
    if let Some(n) = below.take_if(|n| {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let w = ui
            .painter()
            .layout_no_wrap(n.clone(), font, egui::Color32::WHITE)
            .size()
            .x;
        inline && w + plan.small_gap <= ui.available_width()
    }) {
        ui.add_space(plan.small_gap);
        ui.weak(n);
    }
    let out = RowOutput {
        key: row.key,
        changed,
        reset: went_back,
        #[cfg(test)]
        rects: (label.rect, resp.rect),
        #[cfg(test)]
        id: resp.id,
        #[cfg(test)]
        reset_slot,
    };
    (out, below)
}

/// Draws a row's control `w` wide. Returns its response and whether the value changed.
pub(super) fn draw_control(ui: &mut Ui, id: egui::Id, c: &mut Control, w: f32) -> (Response, bool) {
    match c {
        Control::Number { kind, v } => {
            let r = number::number(ui, w, *kind, v);
            let ch = r.changed();
            (r, ch)
        }
        Control::Value { kind, v, ctx } => {
            if let Some(mut x) = number_of(v).filter(|_| number::shown(ui, *kind).is_some()) {
                let before = x;
                let r = number::number(ui, w, *kind, &mut x);
                let ch = x != before;
                if ch {
                    **v = with_number(v, x);
                }
                return (r, ch);
            }
            let h = ui.spacing().interact_size.y;
            let (r, nv) = crate::fields::value(ui, id.with("value"), [w, h], *kind, v, ctx);
            match nv {
                Some(nv) => {
                    **v = nv;
                    (r, true)
                }
                None => (r, false),
            }
        }
        Control::Check(on) => {
            let r = widgets::check(ui, on, "");
            let ch = r.changed();
            (r, ch)
        }
        Control::Custom { draw, .. } => {
            // the plan's width: the row's own, or less for a row that narrows
            let draw = std::mem::replace(draw, Box::new(|ui: &mut Ui, _| ui.label("")));
            let r = draw(ui, w);
            let ch = r.changed();
            (r, ch)
        }
    }
}

/// Whether the control holds `to` already.
pub(super) fn at(c: &Control, to: &Reset) -> bool {
    match (c, to) {
        (Control::Number { v, .. }, Reset::Number(x)) => (**v - x).abs() < 1e-9,
        (Control::Value { v, .. }, Reset::Value(x)) => **v == *x,
        (Control::Value { v, .. }, Reset::Number(x)) => {
            number_of(v).is_some_and(|y| (y - x).abs() < 1e-9)
        }
        (Control::Check(on), Reset::Value(FieldValue::Bool(b))) => **on == *b,
        _ => true,
    }
}

/// Puts `to` back. True when the value changed.
pub(super) fn put(c: &mut Control, to: &Reset) -> bool {
    if at(c, to) {
        return false;
    }
    match (c, to) {
        (Control::Number { v, .. }, Reset::Number(x)) => **v = *x,
        (Control::Value { v, .. }, Reset::Value(x)) => **v = x.clone(),
        (Control::Value { v, .. }, Reset::Number(x)) => **v = with_number(v, *x),
        (Control::Check(on), Reset::Value(FieldValue::Bool(b))) => **on = *b,
        _ => return false,
    }
    true
}

/// "Back to the default, 3 mm": the help of a reset button.
pub(super) fn reset_text(ui: &Ui, c: &Control, to: &Reset) -> String {
    let value = match (c, to) {
        (Control::Number { kind, .. } | Control::Value { kind, .. }, Reset::Number(x)) => {
            format!(
                "{} {}",
                number::text(ui, *kind, *x),
                number::unit(ui, *kind)
            )
        }
        (Control::Value { kind, .. }, Reset::Value(v)) => match number_of(v) {
            Some(x) => format!("{} {}", number::text(ui, *kind, x), number::unit(ui, *kind)),
            None => match (kind, v) {
                (FieldKind::Choice(opts), FieldValue::Choice(k)) => opts
                    .iter()
                    .find(|o| o.key == *k)
                    .map_or_else(String::new, |o| tr(o.label).to_string()),
                _ => String::new(),
            },
        },
        _ => String::new(),
    };
    let value = value.trim();
    if value.is_empty() {
        tr("Back to the default").to_string()
    } else {
        tr_f("Back to the default, {value}", &[("value", &value)])
    }
}

/// The reset button in its slot: the undo mark, with its words as help. True when it was used.
pub(super) fn reset_button(ui: &mut Ui, id: egui::Id, slot: egui::Rect, help: &str) -> bool {
    let r = ui.interact(slot, id, egui::Sense::click());
    let vis = *ui.style().interact(&r);
    if r.hovered() || r.has_focus() {
        ui.painter().rect(
            slot,
            theme::radius::M,
            vis.bg_fill,
            vis.bg_stroke,
            egui::StrokeKind::Middle,
        );
    }
    crate::icons::paint_icon(
        ui.painter(),
        crate::icons::Icon::Undo,
        slot.center(),
        vis.fg_stroke.color,
        theme::icon::SMALL,
    );
    let r = r.on_hover_text(help);
    if r.has_focus() && !r.hovered() {
        focus_help(ui, id.with("focus"), slot, help);
    }
    r.clicked()
}

/// A check row: the box and its words across the row, wrapping.
pub(super) fn check_row(ui: &mut Ui, cx: &Ctx, mut row: Row) -> RowOutput {
    let (spacing, row_id) = (cx.spacing, cx.section.with(row.key));
    let mut builder = egui::UiBuilder::new()
        .scope_id(row_id)
        .layout(egui::Layout::top_down(egui::Align::Min));
    if row.why.is_some() {
        builder = builder.disabled();
    }
    let label = row.label.clone();
    let inner = ui.scope_builder(builder, |ui| {
        *ui.spacing_mut() = spacing.clone();
        match &mut row.control {
            Control::Check(on) => widgets::check(ui, on, label),
            _ => ui.label(""),
        }
    });
    let inner = widgets::why_ui(inner, row.why.as_deref());
    let resp = inner.inner;
    if row.why.is_none() {
        super::focus::drawn(row.key, &resp);
    }
    let resp = match &row.tip {
        Some(t) => resp.tip(t),
        None => resp,
    };
    if let Some(t) = &row.tip {
        if resp.has_focus() && !resp.hovered() {
            focus_help(ui, row_id.with("focus"), resp.rect, t);
        }
    }
    if let Some(why) = &row.why {
        // a greyed-out box takes no focus: the row does, to say why
        let help = help_text(row.tip.as_deref(), Some(why));
        let r = ui.interact(
            resp.rect,
            row_id.with("why"),
            egui::Sense::focusable_noninteractive(),
        );
        if r.has_focus() {
            focus_help(ui, r.id.with("focus"), resp.rect, &help);
        }
    }
    let changed = resp.changed();
    RowOutput {
        key: row.key,
        changed,
        reset: false,
        #[cfg(test)]
        rects: (resp.rect, resp.rect),
        #[cfg(test)]
        id: resp.id,
        #[cfg(test)]
        reset_slot: None,
    }
}
