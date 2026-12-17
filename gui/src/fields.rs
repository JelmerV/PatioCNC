//! The one renderer for typed settings forms (`patiocnc_core::settings`): a two-column grid of labelled controls, then the
//! on/off fields as check boxes under it. Lengths use the length field (mm or inches as the display units say), angles and
//! counts the number field, a choice of two or three options the segmented switch and a longer one a drop-down, a tool the
//! project's cutters. A field whose condition (`settings::When`) does not hold is left out, and so is one the tool sets with
//! its own controls (`When::Own`). Every change goes through
//! `Values::set`, so a form never holds a value its field refuses.
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::opkind::{self, OpKind, Setting};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldSpec, FieldValue, Values, When};

use crate::widgets::FIELD_W;

/// Draws the fields of `values` and applies the user's changes. True when a value changed.
pub fn form(ui: &mut Ui, id: &str, values: &mut Values, ctx: &FieldContext) -> bool {
    let form = values.form();
    // a field whose condition does not hold is not shown (it keeps its value)
    let rows: Vec<&'static FieldSpec> = form
        .iter()
        .filter(|f| f.kind != FieldKind::Bool && f.when != When::Own && values.shown(f.key))
        .collect();
    let mut changes: Vec<(&'static str, FieldValue)> = vec![];
    if !rows.is_empty() {
        let lw = rows
            .iter()
            .map(|f| crate::panels::tw(ui, tr(f.label)))
            .fold(0.0, f32::max);
        egui::Grid::new(id)
            .num_columns(2)
            .spacing([10.0, 8.0])
            .show(ui, |ui| {
                for f in &rows {
                    let r = crate::toolmgr::rlabel(ui, lw, tr(f.label));
                    if let Some(t) = f.tip {
                        r.on_hover_text(tr(t));
                    }
                    let Some(v) = values.get(f.key) else {
                        continue;
                    };
                    if let Some(nv) = ui.horizontal(|ui| control(ui, id, f, v, ctx)).inner {
                        changes.push((f.key, nv));
                    }
                    ui.end_row();
                }
            });
    }
    let checks: Vec<&'static FieldSpec> = form
        .iter()
        .filter(|f| f.kind == FieldKind::Bool && f.when != When::Own && values.shown(f.key))
        .collect();
    if !checks.is_empty() {
        ui.add_space(4.0);
        for f in checks {
            let mut on = values.flag(f.key).unwrap_or(false);
            let r = crate::widgets::check(ui, &mut on, tr(f.label));
            if let Some(t) = f.tip {
                r.on_hover_text(tr(t));
            }
            if Some(on) != values.flag(f.key) {
                changes.push((f.key, FieldValue::Bool(on)));
            }
        }
    }
    let mut changed = false;
    for (k, v) in changes {
        // a control only offers values its field takes; a refused one (none expected) leaves the old value
        changed |= values.set(k, v, ctx).is_ok();
    }
    changed
}

/// One row's control in a settings form: the shared [`value`] control, then the unit of a length or an angle.
fn control(
    ui: &mut Ui,
    form_id: &str,
    f: &'static FieldSpec,
    v: &FieldValue,
    ctx: &FieldContext,
) -> Option<FieldValue> {
    let width = match f.kind {
        FieldKind::Text { .. } => FIELD_W * 2.0,
        _ => FIELD_W,
    };
    let (_, nv) = value(ui, (form_id, f.key), [width, 24.0], f.kind, v, ctx);
    match f.kind {
        FieldKind::Length { .. } => {
            ui.weak(crate::widgets::len_unit(ui));
        }
        FieldKind::Angle { .. } => {
            ui.weak("°");
        }
        _ => {}
    }
    nv
}

/// The control for one value of a field of kind `kind`, `size` wide and high (a choice and a tool size to their options): the
/// one every settings form, operation card and the multi-operation card draws for that kind. Lengths are in mm and show in
/// the display units; numbers stay within the kind's limits. Returns the control's response and `Some(new value)` when the user
/// changed it. A value of another kind than `kind` draws nothing.
pub fn value(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    size: [f32; 2],
    kind: FieldKind,
    v: &FieldValue,
    ctx: &FieldContext,
) -> (egui::Response, Option<FieldValue>) {
    match (kind, v) {
        (FieldKind::Length { .. }, FieldValue::Length(x)) => {
            let mut x2 = *x;
            let r = length(ui, size, kind, &mut x2);
            let nv = (x2 != *x).then_some(FieldValue::Length(x2));
            (r, nv)
        }
        (FieldKind::Angle { min, max }, FieldValue::Angle(x)) => {
            let mut x2 = *x;
            let r = crate::widgets::num(ui, size, &mut x2, min, max, 1.0, 1, "");
            (r, (x2 != *x).then_some(FieldValue::Angle(x2)))
        }
        (FieldKind::Count { min, max }, FieldValue::Count(n)) => {
            let mut x = *n as f64;
            let r = crate::widgets::num(ui, size, &mut x, min as f64, max as f64, 1.0, 0, "");
            let n2 = (x.round() as i64).clamp(min, max);
            (r, (n2 != *n).then_some(FieldValue::Count(n2)))
        }
        (FieldKind::Bool, FieldValue::Bool(b)) => {
            let mut on = *b;
            let r = crate::theme::components::field(ui, egui::Checkbox::without_text(&mut on));
            (r, (on != *b).then_some(FieldValue::Bool(on)))
        }
        (FieldKind::Choice(opts), FieldValue::Choice(k)) => {
            let sel = opts.iter().position(|o| o.key == *k).unwrap_or(0);
            if let [a, b] = opts {
                let (c, r) = crate::zoomcard::seg2(
                    ui,
                    [tr(a.label), tr(b.label)],
                    [a.tip.map_or("", tr), b.tip.map_or("", tr)],
                    sel,
                );
                (
                    r,
                    c.filter(|i| *i != sel)
                        .map(|i| FieldValue::Choice(opts[i].key)),
                )
            } else if let [a, b, c3] = opts {
                let (c, r) = crate::zoomcard::seg3(
                    ui,
                    [tr(a.label), tr(b.label), tr(c3.label)],
                    [
                        a.tip.map_or("", tr),
                        b.tip.map_or("", tr),
                        c3.tip.map_or("", tr),
                    ],
                    sel,
                );
                (
                    r,
                    c.filter(|i| *i != sel)
                        .map(|i| FieldValue::Choice(opts[i].key)),
                )
            } else {
                let mut pick = sel;
                let r = egui::ComboBox::from_id_salt(id)
                    .selected_text(opts.get(sel).map_or("", |o| tr(o.label)))
                    .show_ui(ui, |ui| {
                        for (i, o) in opts.iter().enumerate() {
                            let r = ui.selectable_value(&mut pick, i, tr(o.label));
                            if let Some(t) = o.tip {
                                r.on_hover_text(tr(t));
                            }
                        }
                    })
                    .response;
                (r, (pick != sel).then(|| FieldValue::Choice(opts[pick].key)))
            }
        }
        (FieldKind::Tool, FieldValue::Tool(cur)) => {
            let mut pick = cur.clone();
            let name = |id: &Option<String>| match id {
                Some(id) => ctx
                    .tools
                    .iter()
                    .find(|t| &t.id == id)
                    .map_or_else(|| id.clone(), |t| t.name.clone()),
                None => tr("None").to_string(),
            };
            let r = egui::ComboBox::from_id_salt(id)
                .selected_text(name(&pick))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, tr("None"));
                    // cutters only: a pen has no diameter to cut with
                    for t in ctx.tools.iter().filter(|t| t.shape != "pen" && t.dia > 0.0) {
                        ui.selectable_value(&mut pick, Some(t.id.clone()), t.name.as_str());
                    }
                })
                .response;
            (r, (pick != *cur).then_some(FieldValue::Tool(pick)))
        }
        (FieldKind::Text { max_chars }, FieldValue::Text(t)) => {
            let mut t2 = t.clone();
            let r = crate::theme::components::field(
                ui,
                egui::TextEdit::singleline(&mut t2)
                    .char_limit(max_chars)
                    .desired_width(size[0]),
            );
            (r, (t2 != *t).then_some(FieldValue::Text(t2)))
        }
        // the caller pairs a kind with its own value
        _ => (ui.label(""), None),
    }
}

/// The length control of a [`FieldKind::Length`] (any other kind: a length with no limits), editing `v` in mm.
fn length(ui: &mut Ui, size: [f32; 2], kind: FieldKind, v: &mut f64) -> egui::Response {
    let (min, max, speed, decimals) = match kind {
        FieldKind::Length {
            min,
            max,
            speed,
            decimals,
        } => (min, max, speed, decimals),
        _ => (0.0, f64::INFINITY, 0.25, 2),
    };
    crate::widgets::len(ui, size, v, min, max, speed, decimals, "")
}

/// The length field of operation setting `s` on a card of an operation of `kind`, `w` wide: the shared length control with the
/// setting's limits ([`Setting::field_kind`]), editing `v` in mm. A setting without a length kind of its own (never asked for)
/// keeps its table range.
pub fn setting_len(ui: &mut Ui, w: f32, kind: OpKind, s: Setting, v: &mut f64) -> egui::Response {
    let field = match s.field_kind(kind) {
        Ok(k @ FieldKind::Length { .. }) => k,
        _ => {
            let (min, max) = opkind::range(kind, s);
            FieldKind::Length {
                min,
                max,
                speed: 0.25,
                decimals: 2,
            }
        }
    };
    length(ui, [w, ui.spacing().interact_size.y], field, v)
}

#[cfg(test)]
mod tests;
