//! The shared inspector when several operations are selected in the navigator with Ctrl+click or Shift+click. The
//! settings they share, each showing the common value or "Mixed" when their values differ. Changing a value sets it on every selected
//! operation (one undo step, "Change depth of 3 operations"). A Mixed number shows as a button; clicking it starts from the first
//! operation's value. What is shared and how is decided in `patiocnc_core::multiop`; the card asks for a value as an intent
//! (`commands::panel::Intent::Operations`).
use crate::fields::row::Section;
use eframe::egui::{self, Ui};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::multiop::{self, Edit, Field, Shared};
use patiocnc_core::objects;
use patiocnc_core::settings::FieldKind;
use std::collections::BTreeSet;

fn mixed_tip<T>(d: &ProjectData, s: &Shared<T>, show: impl Fn(&T) -> String) -> String {
    match s {
        Shared::Same(v) => show(v),
        Shared::Mixed(v) => v
            .iter()
            .map(|(id, x)| {
                format!(
                    "{}: {}",
                    objects::operation_name_of(d, *id).unwrap_or_default(),
                    show(x)
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// The "Mixed" placeholder of a number: a button that starts editing (`changed()` when it was clicked).
fn mixed_button(ui: &mut Ui, width: f32, tip: &str) -> egui::Response {
    let h = ui.spacing().interact_size.y;
    let mut r = ui
        .add_sized([width, h], egui::Button::new(egui::RichText::new(tr("Mixed")).italics().weak()))
        .on_hover_text(format!("{}\n\n{tip}", tr("The selected operations have different values. Click to type one value for all of them.")));
    if r.clicked() {
        r.mark_changed();
    }
    r
}

/// What one row of the card shows, read before the rows are drawn.
enum Row {
    Tool {
        tools: Vec<(String, String)>,
        shown: String,
        mixed: Option<String>,
        tip: String,
        why: Option<&'static str>,
    },
    /// A length (depth or pass depth): a number of `kind`, or the Mixed button until it is clicked.
    Length {
        f: Field,
        kind: FieldKind,
        v: f64,
        mixed: bool,
        tip: String,
    },
    Dir {
        shown: String,
        cur: Option<bool>,
        tip: String,
    },
    Flag {
        f: Field,
        label: &'static str,
        on: bool,
        mixed: bool,
        tip: String,
    },
}

/// The shared settings as one section of form rows (the same rows and number field as an operation card); what was set for all
/// selected operations is asked for in `out`, a Mixed number clicked goes to `editing`.
fn fields_section(
    ui: &mut Ui,
    d: &ProjectData,
    ids: &[OperationId],
    fields: &[Field],
    editing: &mut Vec<Field>,
    out: &mut Vec<Intent>,
) {
    let mut rows: Vec<Row> = vec![];
    for &f in fields {
        match f {
            Field::Tool => {
                let tools: Vec<(String, String)> = multiop::tools_for(d, ids)
                    .into_iter()
                    .map(|t| (t.id.clone(), t.name.replace('″', "\"")))
                    .collect();
                let Some(s) = multiop::shared(d, ids, |_, p| p.tool.clone()) else {
                    continue;
                };
                let name_of = |id: &String| {
                    tools
                        .iter()
                        .find(|(t, _)| t == id)
                        .map_or_else(|| tr("no tool").to_string(), |(_, n)| n.clone())
                };
                let shown = if s.is_mixed() {
                    tr("Mixed").to_string()
                } else {
                    name_of(s.first())
                };
                let tip = mixed_tip(d, &s, name_of);
                let why = tools.is_empty().then(|| {
                    multiop::tools_note(d, ids).map(tr).unwrap_or(tr(
                        "No cutter in the tool list can do all of these operations",
                    ))
                });
                let mixed = (!s.is_mixed()).then(|| s.first().clone());
                rows.push(Row::Tool {
                    tools,
                    shown,
                    mixed,
                    tip,
                    why,
                });
            }
            Field::Depth | Field::PassDepth => {
                let s = if f == Field::Depth {
                    multiop::shared(d, ids, |_, p| p.depth)
                } else {
                    multiop::shared(d, ids, multiop::pass_depth)
                };
                let Some(s) = s else { continue };
                // the limits every selected kind allows, from the setting's field (`multiop::limits`)
                let Some(kind) = multiop::limits(d, ids, f) else {
                    continue;
                };
                let tip = mixed_tip(d, &s, |v| crate::widgets::fmt_len(ui, *v));
                rows.push(Row::Length {
                    f,
                    kind,
                    v: *s.first(),
                    mixed: s.is_mixed() && !editing.contains(&f),
                    tip,
                });
            }
            Field::Direction => {
                let Some(s) = multiop::shared(d, ids, |_, p| {
                    p.cut_dir() == patiocnc_core::modes::CutDir::Conventional
                }) else {
                    continue;
                };
                let label = |conv: &bool| {
                    if *conv {
                        tr("Conventional").to_string()
                    } else {
                        tr("Climb").to_string()
                    }
                };
                let shown = if s.is_mixed() {
                    tr("Mixed").to_string()
                } else {
                    label(s.first())
                };
                let tip = mixed_tip(d, &s, label);
                rows.push(Row::Dir {
                    shown,
                    cur: (!s.is_mixed()).then(|| *s.first()),
                    tip,
                });
            }
            Field::Ramp | Field::Tabs | Field::Helix | Field::Air => {
                let (label, get): (
                    &'static str,
                    fn(&ProjectData, &patiocnc_core::model::OpParams) -> bool,
                ) = match f {
                    Field::Ramp => (tr("Ramp in"), |_, p| p.ramp),
                    Field::Tabs => (tr("Holding tabs"), |_, p| p.tabs),
                    Field::Helix => (tr("Helical entry"), |_, p| p.helix),
                    _ => (tr("Air cut (run without cutting)"), |_, p| p.air),
                };
                let Some(s) = multiop::shared(d, ids, get) else {
                    continue;
                };
                let tip = mixed_tip(d, &s, |b| {
                    if *b {
                        tr("on").to_string()
                    } else {
                        tr("off").to_string()
                    }
                });
                let tip = if s.is_mixed() {
                    format!("{}\n\n{tip}", tr("Mixed: on for some of the selected operations. Click to turn it on for all."))
                } else {
                    tip
                };
                rows.push(Row::Flag {
                    f,
                    label,
                    on: !s.is_mixed() && *s.first(),
                    mixed: s.is_mixed(),
                    tip,
                });
            }
        }
    }
    let body = egui::TextStyle::Body.resolve(ui.style());
    let text_w = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_string(), body.clone(), egui::Color32::WHITE)
            .size()
            .x
    };
    let s8 = crate::theme::text_scale(ui.ctx());
    let mut picks: Vec<Option<Intent>> = (0..rows.len()).map(|_| None).collect();
    let mut sec = Section::new("multiop_rows");
    for (row, pick) in rows.iter_mut().zip(picks.iter_mut()) {
        let ids = ids.to_vec();
        sec = match row {
            Row::Tool {
                tools,
                shown,
                mixed,
                tip,
                why,
            } => {
                let names: Vec<&str> = tools.iter().map(|(_, n)| n.as_str()).collect();
                let w = crate::widgets::combo_fit(ui, &names).min(200.0 * s8);
                let (tools, shown, cur) = (&*tools, &*shown, mixed.clone());
                sec.custom("tool", tr("Tool"), w, move |ui, w| {
                    let r = egui::ComboBox::from_id_salt("multiop_tool")
                        .width(w)
                        .selected_text(crate::widgets::combo_elide(ui, shown, w))
                        .show_ui(ui, |ui| {
                            for (id, name) in tools {
                                if ui
                                    .selectable_label(cur.as_ref() == Some(id), name)
                                    .clicked()
                                {
                                    *pick = Some(Intent::Operations(
                                        ids.clone(),
                                        Edit::Tool(id.clone()),
                                    ));
                                }
                            }
                        })
                        .response;
                    crate::fields::full_text(ui, r, shown)
                })
                .tip(tip.clone())
                .off(why.map(|w| w.to_string()))
            }
            Row::Length {
                f,
                kind,
                v,
                mixed,
                tip,
            } => {
                let (f, kind) = (*f, *kind);
                let (key, label) = if f == Field::Depth {
                    ("depth", tr("Depth"))
                } else {
                    ("pass", tr("Pass"))
                };
                if *mixed {
                    let w = crate::fields::number::need_width(ui, kind, *v);
                    let tip = tip.clone();
                    sec.custom(key, label, w, move |ui, w| mixed_button(ui, w, &tip))
                        .unit(crate::widgets::len_unit(ui))
                } else {
                    sec.number(key, label, kind, v).tip(tip.clone())
                }
            }
            Row::Dir { shown, cur, tip } => {
                let w = crate::widgets::combo_fit(ui, &[tr("Conventional"), tr("Climb")]);
                let (shown, cur) = (&*shown, *cur);
                sec.custom("dir", tr("Cut"), w, move |ui, w| {
                    egui::ComboBox::from_id_salt("multiop_dir")
                        .width(w)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for conv in [false, true] {
                                let label = if conv {
                                    tr("Conventional")
                                } else {
                                    tr("Climb")
                                };
                                if ui.selectable_label(cur == Some(conv), label).clicked() {
                                    *pick = Some(Intent::Operations(
                                        ids.clone(),
                                        Edit::Conventional(conv),
                                    ));
                                }
                            }
                        })
                        .response
                })
                .tip(tip.clone())
            }
            Row::Flag {
                f,
                label,
                on,
                mixed,
                tip,
            } => {
                let w = ui.spacing().icon_width + ui.spacing().icon_spacing + text_w(label).ceil();
                let (f, label, mixed) = (*f, *label, *mixed);
                sec.custom(label, "", w, move |ui, _| {
                    let r = crate::theme::components::field(
                        ui,
                        egui::Checkbox::new(on, label).indeterminate(mixed),
                    );
                    if r.clicked() {
                        *pick = Some(Intent::Operations(ids.clone(), Edit::Flag(f, mixed || *on)));
                    }
                    r
                })
                .tip(tip.clone())
            }
        };
    }
    let o = sec.show(ui);
    // every arm above adds exactly one row, so the outputs follow `rows` in order
    debug_assert_eq!(o.rows.len(), rows.len());
    for ((row, pick), r) in rows.iter().zip(picks).zip(&o.rows) {
        match row {
            Row::Length { f, mixed: true, .. } if r.changed => editing.push(*f),
            Row::Length {
                f, v, mixed: false, ..
            } if r.changed => {
                out.push(Intent::Operations(
                    ids.to_vec(),
                    if *f == Field::Depth {
                        Edit::Depth(*v)
                    } else {
                        Edit::PassDepth(*v)
                    },
                ));
            }
            _ => out.extend(pick),
        }
    }
}

/// The card. `op_sel` are the selected operations; a value the person set for all of them is asked for in `out`.
pub fn card(
    ui: &mut Ui,
    d: &ProjectData,
    op_sel: &mut BTreeSet<OperationId>,
    out: &mut Vec<Intent>,
) {
    op_sel.retain(|id| d.ops.iter().any(|o| o.id == *id));
    if op_sel.len() < 2 {
        return;
    }
    // Keep the names, tooltip and the first value of a mixed field in machine order.
    let ids: Vec<_> = d
        .ops
        .iter()
        .map(|o| o.id)
        .filter(|id| op_sel.contains(id))
        .collect();
    let editing_key = egui::Id::unique("multiop_editing");
    let mut editing: Vec<Field> = ui
        .data(|x| x.get_temp::<(Vec<OperationId>, Vec<Field>)>(editing_key))
        .filter(|(previous, _)| *previous == ids)
        .map(|(_, fields)| fields)
        .unwrap_or_default();
    egui::Frame::group(ui.style())
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr_f("{n} operations selected", &[("n", &ids.len())]));
                if ui
                    .small_button(tr("Done"))
                    .on_hover_text(tr("Stop editing these operations together"))
                    .clicked()
                {
                    op_sel.clear();
                }
            });
            let names: Vec<String> = d
                .ops
                .iter()
                .filter(|o| ids.contains(&o.id))
                .map(objects::operation_name)
                .collect();
            let names = names.join(" · ");
            let short = crate::panels::elide(ui, &names, ui.available_width() - 2.);
            ui.small(short).on_hover_text(names);
            let fields = multiop::fields(d, &ids);
            if fields.is_empty() {
                ui.weak(tr("These operations have no settings in common."));
                return;
            }
            ui.add_space(4.0);
            ui.push_id(&ids, |ui| {
                fields_section(ui, d, &ids, &fields, &mut editing, out)
            });
        });
    // a field typed into stays a field until the selection changes
    let offered = multiop::fields(d, &ids);
    editing.retain(|f| offered.contains(f));
    ui.data_mut(|x| x.insert_temp(editing_key, (ids, editing)));
    ui.add_space(6.0);
}

/// A click on an operation header with Ctrl or Shift adds it to (or takes it out of) the operations edited together; a plain click
/// makes it the only one. Returns the new operation selection.
pub fn click(op_sel: &BTreeSet<OperationId>, id: OperationId, add: bool) -> BTreeSet<OperationId> {
    let mut s = if add { op_sel.clone() } else { BTreeSet::new() };
    if add && s.contains(&id) {
        s.remove(&id);
    } else {
        s.insert(id);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &egui::Context,
        d: &mut ProjectData,
        op_sel: &mut BTreeSet<OperationId>,
        events: Vec<egui::Event>,
        t: f64,
    ) -> (bool, Vec<(String, egui::Pos2)>) {
        let mut asked = Vec::new();
        let out = crate::headless::run_ui(
            ctx,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 600.0),
                )),
                time: Some(t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| card(ui, d, op_sel, &mut asked));
            },
        );
        let mut text = Vec::new();
        for s in out.shapes {
            if let egui::Shape::Text(t) = s.shape {
                text.push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0));
            }
        }
        // what the card asked for is made here, as the panel's command makes it
        let before = d.clone();
        for intent in asked {
            intent.apply_to(d);
        }
        (*d != before, text)
    }

    #[test]
    fn mixed_values_show_as_mixed_and_a_typed_value_reaches_every_operation() {
        let mut d = patiocnc_core::load_project(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap()
        .data;
        d.ops[0].p.depth = 3.0;
        d.ops[1].p.depth = 6.0;
        d.ops[0].p.dir = "climb".into();
        d.ops[1].p.dir = "climb".into();
        // the same cutter and passes, so the depth is the only Mixed value
        d.ops[1].p.tool = d.ops[0].p.tool.clone();
        for o in &mut d.ops {
            o.p.pass_depth = Some(1.0);
        }
        let mut op_sel: BTreeSet<OperationId> = d.ops.iter().map(|o| o.id).collect();
        let ctx = egui::Context::default();
        let (_, text) = frame(&ctx, &mut d, &mut op_sel, vec![], 0.0);
        let (_, text2) = frame(&ctx, &mut d, &mut op_sel, vec![], 0.1);
        let text = if text2.is_empty() { text } else { text2 };
        assert!(
            text.iter().any(|(s, _)| s == "2 operations selected"),
            "{text:?}"
        );
        assert!(
            text.iter().any(|(s, _)| s == "Mixed"),
            "the depths differ: {text:?}"
        );
        assert!(text.iter().any(|(s, _)| s == "Climb"), "both cut climb");
        // click Mixed: the field appears with the first value; nothing changed yet
        let pos = text.iter().find(|(s, _)| s == "Mixed").unwrap().1;
        let mut t = 0.2;
        for pressed in [true, false] {
            t += 0.05;
            frame(
                &ctx,
                &mut d,
                &mut op_sel,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                t,
            );
        }
        assert_eq!((d.ops[0].p.depth, d.ops[1].p.depth), (3.0, 6.0));
        // the setting itself, as the card applies it
        assert!(multiop::set(
            &mut d,
            &op_sel.iter().copied().collect::<Vec<_>>(),
            |p| p.depth = 4.5
        ));
        assert!(d.ops.iter().all(|o| o.p.depth == 4.5));
        let (_, text) = frame(&ctx, &mut d, &mut op_sel, vec![], t + 0.1);
        assert!(!text.iter().any(|(s, _)| s == "Mixed"), "{text:?}");
    }

    #[test]
    fn ctrl_click_builds_the_operation_selection() {
        let s = click(&BTreeSet::new(), OperationId::from_wire(1).unwrap(), false);
        let s = click(&s, OperationId::from_wire(2).unwrap(), true);
        assert_eq!(s, [1, 2].map(|n| OperationId::from_wire(n).unwrap()).into());
        let s = click(&s, OperationId::from_wire(1).unwrap(), true);
        assert_eq!(s, [2].map(|n| OperationId::from_wire(n).unwrap()).into());
        assert_eq!(
            click(&s, OperationId::from_wire(5).unwrap(), false),
            [5].map(|n| OperationId::from_wire(n).unwrap()).into()
        );
    }
}
