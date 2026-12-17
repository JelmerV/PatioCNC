//! The card at the top of the Operations list while several operations are selected (Ctrl+click or Shift+click their headers): the
//! settings they share, each showing the common value or "Mixed" when their values differ. Changing a value sets it on every selected
//! operation (one undo step, "Change depth of 3 operations"). A Mixed number shows as a button; clicking it starts from the first
//! operation's value. What is shared and how is decided in `patiocnc_core::multiop`; the card asks for a value as an intent
//! (`commands::panel::Intent::Operations`).
use eframe::egui::{self, Ui};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::multiop::{self, Edit, Field, Shared};
use patiocnc_core::objects;
use patiocnc_core::settings::{FieldContext, FieldValue};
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

/// The "Mixed" placeholder of a number: a button that starts editing. True when it was clicked.
fn mixed_button(ui: &mut Ui, width: f32, tip: &str) -> bool {
    ui.add_sized([width, 22.0], egui::Button::new(egui::RichText::new(tr("Mixed")).italics().weak()))
        .on_hover_text(format!("{}\n\n{tip}", tr("The selected operations have different values. Click to type one value for all of them.")))
        .clicked()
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
    let ids: Vec<OperationId> = op_sel.iter().copied().collect();
    let editing_key = egui::Id::unique("multiop_editing");
    let mut editing: Vec<Field> = ui
        .data(|x| x.get_temp::<Vec<Field>>(editing_key))
        .unwrap_or_default();
    egui::Frame::group(ui.style()).fill(ui.visuals().faint_bg_color).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.strong(tr_f("{n} operations selected", &[("n", &ids.len())]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(tr("Done")).on_hover_text(tr("Stop editing these operations together")).clicked() { op_sel.clear(); }
            });
        });
        let names: Vec<String> = d.ops.iter().filter(|o| ids.contains(&o.id)).map(objects::operation_name).collect();
        ui.add(egui::Label::new(egui::RichText::new(names.join(" · ")).weak().small()).wrap());
        let fields = multiop::fields(d, &ids);
        if fields.is_empty() { ui.weak(tr("These operations have no settings in common.")); return; }
        ui.add_space(4.0);
        let len_txt = |ui: &Ui, v: &f64| crate::widgets::fmt_len(ui, *v);
        egui::Grid::new("multiop_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            for f in fields {
                match f {
                    Field::Tool => {
                        ui.label(tr("Tool"));
                        let tools: Vec<(String, String)> = multiop::tools_for(d, &ids).into_iter().map(|t| (t.id.clone(), t.name.replace('″', "\""))).collect();
                        let Some(s) = multiop::shared(d, &ids, |_, p| p.tool.clone()) else { continue };
                        let name_of = |id: &String| tools.iter().find(|(t, _)| t == id).map_or_else(|| tr("no tool").to_string(), |(_, n)| n.clone());
                        let shown = if s.is_mixed() { tr("Mixed").to_string() } else { name_of(s.first()) };
                        let tip = mixed_tip(d, &s, name_of);
                        let mut pick = None;
                        crate::widgets::why_ui(ui.add_enabled_ui(!tools.is_empty(), |ui| {
                            egui::ComboBox::from_id_salt("multiop_tool").width(200.0).selected_text(shown).show_ui(ui, |ui| {
                                for (id, name) in &tools { if ui.selectable_label(!s.is_mixed() && s.first() == id, name).clicked() { pick = Some(id.clone()); } }
                            }).response.on_hover_text(tip)
                        }), tools.is_empty().then(|| multiop::tools_note(d, &ids).map(tr).unwrap_or(tr("No cutter in the tool list can do all of these operations"))));
                        if let Some(id) = pick { out.push(Intent::Operations(ids.clone(), Edit::Tool(id))); }
                    }
                    Field::Depth | Field::PassDepth => {
                        ui.label(if f == Field::Depth { tr("Depth") } else { tr("Pass") });
                        let s = if f == Field::Depth { multiop::shared(d, &ids, |_, p| p.depth) } else { multiop::shared(d, &ids, multiop::pass_depth) };
                        let Some(s) = s else { continue };
                        let tip = mixed_tip(d, &s, |v| len_txt(ui, v));
                        ui.horizontal(|ui| {
                            if s.is_mixed() && !editing.contains(&f) {
                                if mixed_button(ui, 90.0, &tip) { editing.push(f); }
                            } else {
                                // the limits every selected kind allows, from the setting's field (`multiop::limits`)
                                let Some(kind) = multiop::limits(d, &ids, f) else { return };
                                let ctx = FieldContext { tools: &d.tools };
                                let (r, nv) = crate::fields::value(ui, ("multiop_len", f == Field::Depth), [72.0, 22.0], kind, &FieldValue::Length(*s.first()), &ctx);
                                r.on_hover_text(&tip);
                                if let Some(FieldValue::Length(v)) = nv {
                                    out.push(Intent::Operations(ids.clone(), if f == Field::Depth { Edit::Depth(v) } else { Edit::PassDepth(v) }));
                                }
                            }
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                    }
                    Field::Direction => {
                        ui.label(tr("Cut"));
                        let Some(s) = multiop::shared(d, &ids, |_, p| p.cut_dir() == patiocnc_core::modes::CutDir::Conventional) else { continue };
                        let label = |conv: &bool| if *conv { tr("Conventional").to_string() } else { tr("Climb").to_string() };
                        let shown = if s.is_mixed() { tr("Mixed").to_string() } else { label(s.first()) };
                        let tip = mixed_tip(d, &s, label);
                        let mut pick = None;
                        egui::ComboBox::from_id_salt("multiop_dir").width(140.0).selected_text(shown).show_ui(ui, |ui| {
                            for conv in [false, true] { if ui.selectable_label(!s.is_mixed() && *s.first() == conv, label(&conv)).clicked() { pick = Some(conv); } }
                        }).response.on_hover_text(tip);
                        if let Some(conv) = pick { out.push(Intent::Operations(ids.clone(), Edit::Conventional(conv))); }
                    }
                    Field::Ramp | Field::Tabs | Field::Helix | Field::Air => {
                        ui.label("");
                        let (label, get): (&str, fn(&ProjectData, &patiocnc_core::model::OpParams) -> bool) = match f {
                            Field::Ramp => (tr("Ramp in"), |_, p| p.ramp),
                            Field::Tabs => (tr("Holding tabs"), |_, p| p.tabs),
                            Field::Helix => (tr("Helical entry"), |_, p| p.helix),
                            _ => (tr("Air cut (run without cutting)"), |_, p| p.air),
                        };
                        let Some(s) = multiop::shared(d, &ids, get) else { continue };
                        let tip = mixed_tip(d, &s, |b| if *b { tr("on").to_string() } else { tr("off").to_string() });
                        let mut on = !s.is_mixed() && *s.first();
                        let r = crate::theme::components::field(ui, egui::Checkbox::new(&mut on, label).indeterminate(s.is_mixed()))
                            .on_hover_text(if s.is_mixed() { format!("{}\n\n{tip}", tr("Mixed: on for some of the selected operations. Click to turn it on for all.")) } else { tip });
                        if r.clicked() {
                            let v = if s.is_mixed() { true } else { on };
                            out.push(Intent::Operations(ids.clone(), Edit::Flag(f, v)));
                        }
                    }
                }
                ui.end_row();
            }
        });
    });
    // a field typed into stays a field until the selection changes
    let offered = multiop::fields(d, &ids);
    editing.retain(|f| offered.contains(f));
    ui.data_mut(|x| x.insert_temp(editing_key, editing));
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
