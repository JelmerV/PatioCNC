//! The one renderer for typed settings forms (`patiocnc_core::settings`): a section of labelled rows laid out together
//! ([`row::Section`]: labels beside or above their controls, units after the values), then the on/off fields as check boxes. Lengths use the length field (mm or inches as the display units say), angles and
//! counts the number field, a choice of two or three options the segmented switch and a longer one a drop-down, a tool the
//! project's cutters. A field whose condition (`settings::When`) does not hold is left out, and so is one the tool sets with
//! its own controls (`When::Own`). Every change goes through
//! `Values::set`, so a form never holds a value its field refuses.
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::tr;
use patiocnc_core::settings::{FieldContext, FieldKind, FieldSpec, FieldValue, Values, When};

pub mod number;
pub mod row;

/// Draws the fields of `values` as one [`row::Section`] (the fields with a value first, then the on/off fields as check boxes)
/// and applies the user's changes. True when a value changed.
pub fn form(ui: &mut Ui, id: &str, values: &mut Values, ctx: &FieldContext) -> bool {
    let form = values.form();
    // a field whose condition does not hold is not shown (it keeps its value)
    let shown = |f: &FieldSpec| f.when != When::Own && values.shown(f.key);
    let mut rows: Vec<(&'static FieldSpec, FieldValue)> = form
        .iter()
        .filter(|f| f.kind != FieldKind::Bool && shown(f))
        .chain(
            form.iter()
                .filter(|f| f.kind == FieldKind::Bool && shown(f)),
        )
        .filter_map(|f| values.get(f.key).map(|v| (f, v.clone())))
        .collect();
    let mut flags: Vec<bool> = rows
        .iter()
        .map(|(_, v)| matches!(v, FieldValue::Bool(true)))
        .collect();
    let mut section = row::Section::new(("form", id));
    for ((f, v), on) in rows.iter_mut().zip(flags.iter_mut()) {
        section = if f.kind == FieldKind::Bool {
            section.check(f.key, tr(f.label), on)
        } else {
            section.value(f.key, tr(f.label), f.kind, v, ctx)
        };
        if let Some(t) = f.tip {
            section = section.tip(tr(t));
        }
    }
    let out = section.show(ui);
    let mut changed = false;
    for ((f, v), on) in rows.into_iter().zip(flags) {
        let key = egui::Id::unique(f.key);
        if !out.rows.iter().any(|r| r.key == key && r.changed) {
            continue;
        }
        let v = if f.kind == FieldKind::Bool {
            FieldValue::Bool(on)
        } else {
            v
        };
        if values.get(f.key) != Some(&v) {
            // a control only offers values its field takes; a refused one (none expected) leaves the old value
            changed |= values.set(f.key, v, ctx).is_ok();
        }
    }
    changed
}

/// One of `labels` (each with its help in `tips`, empty for none), `sel` chosen, `w` wide: two or three options are a switch
/// while it fits the width (`row::seg_width`), anything else a drop-down whose choice is cut short to the width and read in
/// full on hover and keyboard focus. Returns the option chosen, if any (a switch reports a click on the current one too).
///
/// The switch and the drop-down are different widgets, so crossing the breakpoint drops keyboard focus and an open
/// drop-down. The panel's width is fixed, so in the inspector it is crossed when the language, text scale or units change,
/// or, near the breakpoint, when a number in the same section needs a wider field (known limitation).
pub fn choice(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    labels: &[&str],
    tips: &[&str],
    sel: usize,
) -> (Option<usize>, egui::Response) {
    let tip = |i: usize| tips.get(i).copied().unwrap_or("");
    if row::seg_width(ui, labels) <= w + 0.5 {
        match labels {
            [a, b] => return crate::zoomcard::seg2(ui, [*a, *b], [tip(0), tip(1)], sel),
            [a, b, c] => {
                return crate::zoomcard::seg3(ui, [*a, *b, *c], [tip(0), tip(1), tip(2)], sel)
            }
            _ => {}
        }
    }
    let mut pick = sel;
    let text = labels.get(sel).copied().unwrap_or("");
    let shown = crate::widgets::combo_elide(ui, text, w);
    let cut = shown != text;
    let r = egui::ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (i, l) in labels.iter().enumerate() {
                let r = ui.selectable_value(&mut pick, i, *l);
                if !tip(i).is_empty() {
                    r.on_hover_text(tip(i));
                }
            }
        })
        .response;
    // a choice cut short is readable in full on hover and while the box has keyboard focus
    let r = if cut { full_text(ui, r, text) } else { r };
    ((pick != sel).then_some(pick), r)
}

/// The control for one value of a field of kind `kind`, `size` wide and high (a choice of two or three options is a switch while
/// it fits that width, else a drop-down like a longer choice; a choice and a tool cut their text short to the width): the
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
            let r = crate::widgets::num(ui, size, &mut x2, min, max, 1.0, 2, "");
            (r, (x2 != *x).then_some(FieldValue::Angle(x2)))
        }
        (FieldKind::Percent { min, max }, FieldValue::Percent(x))
        | (FieldKind::Seconds { min, max }, FieldValue::Seconds(x)) => {
            let mut x2 = *x;
            let r = crate::widgets::num(ui, size, &mut x2, min, max, 1.0, 2, "");
            let nv = (x2 != *x).then_some(match kind {
                FieldKind::Percent { .. } => FieldValue::Percent(x2),
                _ => FieldValue::Seconds(x2),
            });
            (r, nv)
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
            let labels: Vec<&str> = opts.iter().map(|o| tr(o.label)).collect();
            let tips: Vec<&str> = opts.iter().map(|o| o.tip.map_or("", tr)).collect();
            let (c, r) = choice(ui, id, size[0], &labels, &tips, sel);
            (
                r,
                c.filter(|i| *i != sel)
                    .map(|i| FieldValue::Choice(opts[i].key)),
            )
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
            // a long name is cut short to the box and shown whole on hover
            let full = name(&pick);
            let r = egui::ComboBox::from_id_salt(id)
                .width(size[0])
                .selected_text(crate::widgets::combo_elide(ui, &full, size[0]))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut pick, None, tr("None"));
                    // cutters only: a pen has no diameter to cut with
                    for t in ctx.tools.iter().filter(|t| t.shape != "pen" && t.dia > 0.0) {
                        ui.selectable_value(&mut pick, Some(t.id.clone()), t.name.as_str());
                    }
                })
                .response;
            let r = full_text(ui, r, &full);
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

/// A drop-down of `opts` (key, label to translate) `w` wide; `changed()` when another was chosen.
pub fn combo(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    cur: &mut String,
    opts: &[(&str, &str)],
) -> egui::Response {
    let mut ch = false;
    let text = crate::panels::label_of(opts, cur);
    let r = egui::ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(crate::widgets::combo_elide(ui, &text, w))
        .show_ui(ui, |ui| {
            for (k, l) in opts {
                if ui
                    .selectable_label(cur == k, patiocnc_core::i18n::tr_dyn(l))
                    .clicked()
                    && cur != k
                {
                    *cur = k.to_string();
                    ch = true;
                }
            }
        })
        .response;
    let mut r = r;
    if ch {
        r.mark_changed();
    }
    r
}

/// The width of a drop-down of `opts`.
pub fn combo_width(ui: &Ui, opts: &[(&str, &str)]) -> f32 {
    let labels: Vec<String> = opts
        .iter()
        .map(|(_, l)| patiocnc_core::i18n::tr_dyn(l))
        .collect();
    crate::widgets::combo_fit(ui, &labels.iter().map(String::as_str).collect::<Vec<_>>())
}

/// `r` with `text` as help on hover and, while it has keyboard focus, beside it: the whole of a name cut short in a drop-down.
pub fn full_text(ui: &Ui, r: egui::Response, text: &str) -> egui::Response {
    if r.has_focus() && !r.hovered() {
        row::focus_help(ui, r.id.with("full"), r.rect, text);
    }
    r.on_hover_text(text)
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

#[cfg(test)]
mod tests;
