//! The one renderer for typed settings forms (`patiocnc_core::settings`): a two-column grid of labelled controls, then the
//! on/off fields as check boxes under it. Lengths use the length field (mm or inches as the display units say), angles and
//! counts the number field, a choice of two or three options the segmented switch and a longer one a drop-down, a tool the
//! project's cutters. A field whose condition (`settings::When`) does not hold is left out, and so is one the tool sets with
//! its own controls (`When::Own`). Every change goes through
//! `Values::set`, so a form never holds a value its field refuses.
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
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

/// One control: `Some(new value)` when the user changed it.
fn control(
    ui: &mut Ui,
    form_id: &str,
    f: &'static FieldSpec,
    v: &FieldValue,
    ctx: &FieldContext,
) -> Option<FieldValue> {
    let size = [FIELD_W, 24.0];
    match (f.kind, v) {
        (
            FieldKind::Length {
                min,
                max,
                speed,
                decimals,
            },
            FieldValue::Length(x),
        ) => {
            let mut x2 = *x;
            crate::widgets::len(ui, size, &mut x2, min, max, speed, decimals, "");
            ui.weak(crate::widgets::len_unit(ui));
            (x2 != *x).then_some(FieldValue::Length(x2))
        }
        (FieldKind::Angle { min, max }, FieldValue::Angle(x)) => {
            let mut x2 = *x;
            crate::widgets::num(ui, size, &mut x2, min, max, 1.0, 1, "");
            ui.weak("°");
            (x2 != *x).then_some(FieldValue::Angle(x2))
        }
        (FieldKind::Count { min, max }, FieldValue::Count(n)) => {
            let mut x = *n as f64;
            crate::widgets::num(ui, size, &mut x, min as f64, max as f64, 1.0, 0, "");
            let n2 = (x.round() as i64).clamp(min, max);
            (n2 != *n).then_some(FieldValue::Count(n2))
        }
        (FieldKind::Choice(opts), FieldValue::Choice(k)) => {
            let sel = opts.iter().position(|o| o.key == *k).unwrap_or(0);
            if let [a, b] = opts {
                let (c, _) = crate::zoomcard::seg2(
                    ui,
                    [tr(a.label), tr(b.label)],
                    [a.tip.map_or("", tr), b.tip.map_or("", tr)],
                    sel,
                );
                c.filter(|i| *i != sel)
                    .map(|i| FieldValue::Choice(opts[i].key))
            } else if let [a, b, c3] = opts {
                let (c, _) = crate::zoomcard::seg3(
                    ui,
                    [tr(a.label), tr(b.label), tr(c3.label)],
                    [
                        a.tip.map_or("", tr),
                        b.tip.map_or("", tr),
                        c3.tip.map_or("", tr),
                    ],
                    sel,
                );
                c.filter(|i| *i != sel)
                    .map(|i| FieldValue::Choice(opts[i].key))
            } else {
                let mut pick = sel;
                egui::ComboBox::from_id_salt((form_id, f.key))
                    .selected_text(opts.get(sel).map_or("", |o| tr(o.label)))
                    .show_ui(ui, |ui| {
                        for (i, o) in opts.iter().enumerate() {
                            let r = ui.selectable_value(&mut pick, i, tr(o.label));
                            if let Some(t) = o.tip {
                                r.on_hover_text(tr(t));
                            }
                        }
                    });
                (pick != sel).then(|| FieldValue::Choice(opts[pick].key))
            }
        }
        (FieldKind::Tool, FieldValue::Tool(id)) => {
            let mut pick = id.clone();
            let name = |id: &Option<String>| match id {
                Some(id) => ctx
                    .tools
                    .iter()
                    .find(|t| &t.id == id)
                    .map_or_else(|| id.clone(), |t| t.name.clone()),
                None => tr("None").to_string(),
            };
            egui::ComboBox::from_id_salt((form_id, f.key))
                .selected_text(name(&pick))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, tr("None"));
                    // cutters only: a pen has no diameter to cut with
                    for t in ctx.tools.iter().filter(|t| t.shape != "pen" && t.dia > 0.0) {
                        ui.selectable_value(&mut pick, Some(t.id.clone()), t.name.as_str());
                    }
                });
            (pick != *id).then_some(FieldValue::Tool(pick))
        }
        (FieldKind::Text { max_chars }, FieldValue::Text(s)) => {
            let mut s2 = s.clone();
            crate::theme::components::field(
                ui,
                egui::TextEdit::singleline(&mut s2)
                    .char_limit(max_chars)
                    .desired_width(FIELD_W * 2.0),
            );
            (s2 != *s).then_some(FieldValue::Text(s2))
        }
        // the values are built from the form, so a kind always meets its own value
        _ => None,
    }
}

#[cfg(test)]
mod tests;
