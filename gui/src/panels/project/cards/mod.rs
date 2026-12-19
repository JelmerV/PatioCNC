//! Operation card body rendering: delegates picture/relief and advanced sections to child modules.

use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;

use crate::panels::tool_pd_of;
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::{LoopData, Machine, Operation, PlugPiece, Stock, Tool};
use patiocnc_core::op_presets;
use patiocnc_core::opkind::{self, Card, Section, Setting};
use patiocnc_core::shapes;

use super::{dflt, rec};

mod advanced;
mod bore;
mod chamfer;
mod feeds;
mod picture_relief;
mod rows;
mod sections;
pub(super) use sections::{all_folded, fold_all};
#[cfg(test)]
mod tests;

// The section headings a card drew in this frame (tests only).
#[cfg(test)]
thread_local! { static HEADINGS: std::cell::RefCell<Vec<(opkind::Section, usize)>> = Default::default(); }

pub(super) struct CardCtx<'a> {
    pub op_index: usize,
    pub op_count_total: usize,
    pub prev_id: Option<OperationId>,
    pub loops: &'a [LoopData],
    pub features: &'a [&'a LoopData],
    pub by_layer: &'a [patiocnc_core::ids::ObjectId],
    pub layer_names: &'a [(patiocnc_core::ids::LayerId, String)],
    pub tools: &'a [Tool],
    pub rack_tools: &'a [(String, u16)],
    pub job_tools: &'a [String],
    pub machine_now: Option<&'a Machine>,
    pub cut_mat: &'a str,
    pub main_stock: &'a Stock,
    pub stock_t: f64,
    pub model_h: Option<f64>,
    pub held_tabs: usize,
    pub flute_len: f64,
    pub pstatus: &'a op_presets::Status,
    pub spd: (&'a str, f64),
    pub op_notes: &'a [(usize, String)],
}

#[derive(Default)]
pub(super) struct CardOut {
    pub changed: bool,
    pub open_tools: bool,
    pub act_use: Option<(OperationId, shapes::Membership)>,
    pub part_tabs_act: Option<(OperationId, Option<usize>)>,
    pub piece_act: Option<(OperationId, OperationId, Option<PlugPiece>)>,
    pub preset_act: Option<(OperationId, crate::presetui::Act)>,
    pub set_active_op: Option<OperationId>,
}

/// Hands what the card found so far to a part that reports in `out`.
fn sync(out: &mut CardOut, changed: bool, open_tools: bool) {
    out.changed = changed;
    out.open_tools = open_tools;
}

pub(super) fn show_card_body(
    ui: &mut Ui,
    o: &mut Operation,
    sel: &mut Selection,
    tab_edit: &mut Option<OperationId>,
    ctx: &CardCtx<'_>,
) -> CardOut {
    let mut out = CardOut::default();
    let id = o.id;
    let i = ctx.op_index;
    let loops = ctx.loops;
    let features = ctx.features;
    let by_layer = ctx.by_layer;
    let layer_names = ctx.layer_names;
    let tools = ctx.tools;
    let machine_now = ctx.machine_now;
    // a plug cut from its own piece goes through that piece, not the main stock
    let stock_t = patiocnc_core::pieces::cut_thickness(o, ctx.main_stock);
    let flute_len = ctx.flute_len;
    let pstatus = ctx.pstatus;
    let op_notes = ctx.op_notes;
    let op_count_total = ctx.op_count_total;

    let mut changed = false;
    let mut open_tools = false;
    let mut act_use = None;
    let mut part_tabs_act = None;
    let mut piece_act = None;
    let mut preset_act = None;

    ui.horizontal(|ui| {
        ui.label(tr("Name"));
        changed |= crate::theme::components::field(
            ui,
            egui::TextEdit::singleline(&mut o.name)
                .hint_text(tr("Operation name"))
                .desired_width(ui.available_width() - 4.0),
        )
        .changed();
    });
    // made from a preset: whether it still matches, and the ways back
    if !matches!(pstatus, patiocnc_core::op_presets::Status::None) {
        rec(Setting::Preset);
    }
    if let Some(a) = crate::presetui::status_line(ui, pstatus) {
        preset_act = Some((id, a));
    }
    let p = &mut o.p;
    let adv = crate::widgets::op_advanced(ui.ctx());
    // the body in the order of the core's sections, each with its heading when it has rows (`sections`)
    // (the name and the preset above are the header: Shapes keeps its space from them too)
    let heading = |ui: &mut Ui, p: &patiocnc_core::model::OpParams, section| {
        sections::heading(ui, id, p, ctx, adv, section, stock_t)
    };
    let shapes_open = heading(ui, p, Section::Shapes);
    if shapes_open {
        if opkind::shows(p.kind, Setting::Shapes, p) {
            rec(Setting::Shapes);
            let all = || loops.iter().chain(features.iter().copied());
            let mine = all().filter(|l| l.uses_operation(id)).count() + by_layer.len();
            let shared = all()
                .filter(|l| l.uses_operation(id) && l.ops.len() > 1)
                .count();
            let to_add = all().any(|l| sel.contains(&l.id) && !l.uses_operation(id));
            let to_remove = all().any(|l| sel.contains(&l.id) && l.uses_operation(id));
            if mine == 0 {
                ui.label(tr("This operation has no shapes yet"));
                ui.weak(format!(
                    "{} → {} → {}",
                    tr("Select shapes first"),
                    tr("Edit shapes…"),
                    tr("Add selected shapes")
                ));
            }
            if shared > 0 {
                ui.weak(tr_n(
                    shared as u64,
                    "{n} shared shape: edits update every linked operation",
                    "{n} shared shapes: edits update every linked operation",
                ));
            }
            ui.push_id(("membership", id), |ui| { ui.horizontal(|ui| {
                        // as they are cut: every placement of a Part and every live-array copy counts
                        ui.weak(tr_n(op_count_total as u64, "{n} shape", "{n} shapes"));
                        crate::widgets::menu_button(ui, tr("Edit shapes…"), |ui| {
                            ui.set_width(270.0);
                            if ui.add_enabled(mine > 0, egui::Button::new(tr("Select operation shapes"))).on_disabled_hover_text(tr("This operation has no shapes yet")).clicked() {
                                *sel = all().filter(|l| l.uses_operation(id)).map(|l| l.id).chain(by_layer.iter().copied()).collect(); ui.close();
                            }
                            ui.separator();
                            for (label, enabled, action) in [
                                (tr("Add selected shapes"), to_add, shapes::Membership::Add),
                                (tr("Remove selected shapes"), to_remove, shapes::Membership::Remove),
                                (tr("Replace with selection"), !sel.is_empty(), shapes::Membership::Replace),
                            ] {
                                if ui.add_enabled(enabled, egui::Button::new(label)).on_disabled_hover_text(if matches!(action, shapes::Membership::Replace) { tr("Select shapes first") } else if matches!(action, shapes::Membership::Add) { tr("Select shapes that this operation does not cut yet") } else { tr("Select shapes that this operation cuts") }).clicked() { act_use = Some((id, action)); ui.close(); }
                            }
                            ui.weak(tr("Adding shapes keeps their links to other operations. Removing or replacing affects only this operation."));
                            ui.weak(tr("Shift-click shapes in the drawing to adjust the selection."));
                            ui.separator();
                            // operations by layer: everything on a ticked layer is cut too, also what is drawn on it later
                            crate::widgets::menu_button(ui, tr("Cut whole layers"), |ui| {
                                for (lid, name) in layer_names {
                                    let mut on = p.layers.contains(lid);
                                    if crate::theme::components::field(ui, egui::Checkbox::new(&mut on, name.as_str())).on_hover_text(tr("Cut every shape on this layer, also the ones drawn on it later")).changed() {
                                        if on { p.layers.push(*lid); p.layers.sort_unstable(); } else { p.layers.retain(|x| x != lid); }
                                        changed = true;
                                    }
                                }
                            });
                        });
                    }); });
        }
        if opkind::shows(p.kind, Setting::Layers, p) {
            rec(Setting::Layers);
            ui.push_id(("by_layer", id), |ui| { ui.horizontal_wrapped(|ui| {
                        ui.weak(tr("Also cuts layers:")).on_hover_text(tr("Every shape on these layers is cut by this operation, once, whether it is linked or not"));
                        let mut gone = None;
                        for lid in p.layers.iter() {
                            let name = layer_names.iter().find(|(x, _)| x == lid).map(|(_, n)| n.clone()).unwrap_or_else(|| tr("(deleted layer)").to_string());
                            if ui.small_button(format!("{name} ×")).on_hover_text(tr("Stop cutting this layer (shapes linked by hand stay)")).clicked() { gone = Some(*lid); }
                        }
                        if let Some(g) = gone { p.layers.retain(|x| *x != g); changed = true; }
                    }); });
        }
    }
    let bf = egui::TextStyle::Body.resolve(ui.style());
    let tw_of = |ui: &Ui, s: &str| {
        ui.fonts_mut(|f| {
            f.layout_no_wrap(s.to_string(), bf.clone(), Color32::WHITE)
                .size()
                .x
        })
    };
    // 2 x 2 grid: Type | Cut  /  Tool | Depth
    let l1 = tw_of(ui, tr("Type"))
        .max(tw_of(ui, tr("Tool")))
        .max(tw_of(ui, tr("Depth")))
        .max(tw_of(ui, tr("Rough")))
        .max(tw_of(ui, tr("Finish")))
        .max(tw_of(ui, tr("Spindle")))
        .max(tw_of(ui, tr("Stepover")))
        .max(tw_of(ui, tr("Pen down")))
        .max(tw_of(ui, tr("Corners")))
        .max(if opkind::shows(p.kind, Setting::Flat, p) {
            tw_of(ui, tr("Flat depth")).max(tw_of(ui, tr("Clear with")))
        } else if opkind::shows(p.kind, Setting::BoreAngle, p) {
            tw_of(ui, tr("Helix angle"))
        } else if opkind::shows(p.kind, Setting::Overrun, p) {
            tw_of(ui, tr("Deeper by"))
        } else {
            0.0
        });
    if shapes_open {
        changed |= rows::type_row(ui, id, p, l1);
        let pieces = rows::piece_rows(ui, id, p, ctx, l1);
        changed |= pieces.changed;
        piece_act = pieces.piece_act.or(piece_act);
    }
    // the kind as the Type box left it this frame
    let k = p.kind;
    let card = k.card();
    // Tool
    if heading(ui, p, Section::Tool) {
        if card == Card::Picture {
            sync(&mut out, changed, open_tools);
            picture_relief::picture_tool(ui, id, p, l1, ctx, &mut out);
            (changed, open_tools) = (out.changed, out.open_tools);
        } else if card != Card::Relief {
            changed |= rows::tool_rows(ui, id, p, ctx, l1, &mut open_tools);
        }
        if card != Card::Relief && opkind::shows(k, Setting::Tool2, p) {
            let s = rows::second_tool_rows(ui, id, p, ctx, l1);
            changed |= s.changed;
            open_tools |= s.open_tools;
        }
        changed |= advanced::custom_feeds(ui, id, p, ctx, adv, l1);
    }
    // Depth
    if heading(ui, p, Section::Depth) {
        if card == Card::Picture {
            changed |= picture_relief::picture_depth(ui, id, p, l1);
        } else if card == Card::Relief {
            sync(&mut out, changed, open_tools);
            picture_relief::relief_depth(ui, id, p, l1, ctx, &mut out);
            (changed, open_tools) = (out.changed, out.open_tools);
        } else if opkind::shows(k, Setting::Lift, p) {
            changed |= rows::pen_depth_rows(ui, id, p, l1);
        } else if opkind::shows(k, Setting::Overrun, p) {
            changed |= chamfer::depth_rows(ui, id, p, tools, stock_t, adv, l1);
        } else if opkind::shows(k, Setting::PassDepth, p) {
            changed |= rows::depth_rows(ui, id, p, tools, stock_t, l1);
        }
        changed |= rows::flat_rows(ui, id, p, tools, l1);
        changed |= rows::finish_steps(ui, id, p, tools, l1);
    }
    // Keep the spoilboard warning visible even when the depth section is closed.
    if p.depth > stock_t + 1e-6 && !k.is_pen() && !opkind::shows(k, Setting::Overrun, p) {
        let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
        crate::checkui::warn_line(ui, col, &tr_f("Depth is more than the stock thickness ({t} mm): the cutter would go through into the spoilboard.", &[("t", &stock_t)]));
    }
    // Path
    if heading(ui, p, Section::Path) {
        changed |= rows::dir_row(ui, id, p, l1);
        if card == Card::Picture {
            changed |= picture_relief::picture_lines(ui, id, p, l1);
        } else if card == Card::Relief {
            sync(&mut out, changed, open_tools);
            picture_relief::relief_steps(ui, id, p, ctx, &mut out);
            (changed, open_tools) = (out.changed, out.open_tools);
        }
        changed |= rows::wall_rows(ui, id, p, tools, l1);
        if opkind::shows(k, Setting::Lift, p) {
            changed |= rows::pen_rows(ui, id, p, tools, l1);
        }
        changed |= rows::fit_row(ui, id, p, l1);
        if opkind::shows(k, Setting::BoreAngle, p) {
            changed |= bore::angle_row(ui, id, p, l1);
        }
        if opkind::shows(k, Setting::ChamferSide, p) {
            changed |= chamfer::side_row(ui, id, p, l1);
        }
        if opkind::shows(k, Setting::FluteProfile, p) {
            rec(Setting::FluteProfile);
            let pass = p
                .pass_depth
                .or_else(|| tool_pd_of(tools, &p.tool))
                .unwrap_or(dflt(k, Setting::PassDepth));
            changed |= crate::panels::flutecard::profile(ui, id, p, flute_len, pass, l1);
        }
        changed |= advanced::flute_pattern(ui, id, p, ctx, adv, l1);
        changed |= advanced::vcarve_rows(ui, id, p, ctx, adv, l1);
        changed |= advanced::clearing_rows(ui, id, p, ctx, adv, l1);
    }
    // Entry and holding
    if heading(ui, p, Section::Entry) {
        if opkind::shows(k, Setting::Ramp, p) {
            changed |= rows::ramp_row(ui, id, p, l1);
        }
        if opkind::shows(k, Setting::Tabs, p) {
            let t = rows::tab_rows(ui, id, p, ctx, tab_edit, l1);
            changed |= t.changed;
            part_tabs_act = t.part_tabs_act.or(part_tabs_act);
            out.set_active_op = t.set_active_op.or(out.set_active_op);
        }
        changed |= advanced::entry_rows(ui, id, p, ctx, adv, l1);
    }
    // At the machine
    if heading(ui, p, Section::Machine) {
        changed |= advanced::machine_rows(ui, id, p, ctx, adv, l1);
    }
    crate::fields::row::section_gap(ui);
    advanced::toggle(ui, p, ctx);
    ui.add_space(4.0);
    if let Some(t0) = tools.iter().find(|t| t.id == p.tool) {
        let details = sections::details(ui, id);
        if k.is_pen() {
            if details {
                ui.weak(tr_f(
                    "Pen · line {line} · draws at {feed} · pen down at {plunge}",
                    &[
                        (
                            "line",
                            &patiocnc_core::toollib::fmt_dia(t0.dia, &t0.sys, true),
                        ),
                        ("feed", &crate::widgets::fmt_speed(ui, t0.feed)),
                        ("plunge", &crate::widgets::fmt_speed(ui, t0.plunge)),
                    ],
                ));
            }
        } else {
            // what the machine will really run (its limits applied, after this operation's own values), with a warning when that differs
            let asked = match &p.custom {
                Some(cf) if opkind::shows(k, Setting::Custom, p) => cf.apply(t0),
                _ => t0.clone(),
            };
            let (t, warn) = match &machine_now {
                Some(m) => (m.hold(&asked), m.hold_text(&asked)),
                None => (asked.clone(), String::new()),
            };
            if details {
                let ang = if patiocnc_core::toollib::has_angle(&t.shape) {
                    format!(" {}°", t.angle)
                } else {
                    String::new()
                };
                ui.weak(tr_f("{shape}{angle} · Ø{dia} · {flutes} · {rpm} rpm · feed {feed} · plunge {plunge} · step {step}% · {pass}/pass",
                        &[("shape", &patiocnc_core::toollib::shape_label(&t.shape)), ("angle", &ang), ("dia", &patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true)), ("flutes", &tr_n(t.flutes as u64, "{n} flute", "{n} flutes")), ("rpm", &t.rpm), ("feed", &crate::widgets::fmt_speed(ui, t.feed)), ("plunge", &crate::widgets::fmt_speed(ui, t.plunge)), ("step", &t.so), ("pass", &crate::widgets::fmt_len(ui, t.pd))]));
                // the flat end mill that clears the floor of a V-carve has its own values
                if let Some(f0) = p
                    .roles()
                    .flat_mill()
                    .and_then(|id| tools.iter().find(|t| t.id == id))
                {
                    let asked = match &p.custom2 {
                        Some(cf) => cf.apply(f0),
                        None => f0.clone(),
                    };
                    let f = match &machine_now {
                        Some(m) => m.hold(&asked),
                        None => asked,
                    };
                    ui.weak(tr_f("Floor: {shape} · Ø{dia} · {flutes} · {rpm} rpm · feed {feed} · plunge {plunge} · step {step}% · {pass}/pass",
                            &[("shape", &patiocnc_core::toollib::shape_label(&f.shape)), ("dia", &patiocnc_core::toollib::fmt_dia(f.dia, &f.sys, true)), ("flutes", &tr_n(f.flutes as u64, "{n} flute", "{n} flutes")), ("rpm", &f.rpm), ("feed", &crate::widgets::fmt_speed(ui, f.feed)), ("plunge", &crate::widgets::fmt_speed(ui, f.plunge)), ("step", &f.so), ("pass", &crate::widgets::fmt_len(ui, p.vcarve_clear_pass(&f)))]));
                }
            }
            if !warn.is_empty() {
                let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
                crate::checkui::warn_line(ui, col, &tr_f("Held to the machine's limits: {warn}.", &[("warn", &warn)]))
                            .tip(tr("The G-code uses the limited values. Change the limits in File → Machines, or the tool's values in the tool library."));
            }
        }
    }
    // the generator's notes on this operation come last: they arrive with the toolpath, and nothing above moves then
    for (_, note) in op_notes.iter().filter(|(index, _)| *index == i) {
        ui.add(egui::Label::new(egui::RichText::new(note).weak()).wrap());
    }
    out.changed = changed;
    out.open_tools = open_tools;
    out.act_use = act_use;
    out.part_tabs_act = part_tabs_act;
    out.piece_act = piece_act;
    out.preset_act = preset_act;
    out
}
