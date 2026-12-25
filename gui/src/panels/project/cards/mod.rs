//! Operation card body rendering: delegates picture/relief and advanced sections to child modules.

use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;

use crate::panels::tool_pd_of;
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::{LoopData, Machine, Operation, Stock, Tool};
use patiocnc_core::op_presets;
use patiocnc_core::opkind::{self, Card, Section, Setting};
use patiocnc_core::shapes;

use super::{dflt, rec};

mod advanced;
mod bore;
mod chamfer;
mod feeds;
mod membership;
mod picture_relief;
mod rows;
mod sections;
pub(super) use sections::{all_folded, fold_all};
#[cfg(test)]
mod tests;

// The section headings a card drew in this frame (tests only).
#[cfg(test)]
thread_local! { static HEADINGS: std::cell::RefCell<Vec<(opkind::Section, usize)>> = Default::default(); }

/// A sheet of the project, for the plug's "Cut from".
pub(super) struct CardSheet<'a> {
    pub id: patiocnc_core::ids::ObjectId,
    pub name: String,
    pub stock: &'a Stock,
}

pub(super) struct CardCtx<'a> {
    pub op_index: usize,
    pub op_count_total: usize,
    pub prev_id: Option<OperationId>,
    pub loops: &'a [LoopData],
    pub features: &'a [&'a LoopData],
    /// The selected shapes, with every shape of a selected placed Part.
    pub picked: &'a Selection,
    pub by_layer: &'a [patiocnc_core::ids::ObjectId],
    pub layer_names: &'a [(patiocnc_core::ids::LayerId, String)],
    pub tools: &'a [Tool],
    pub rack_tools: &'a [(String, u16)],
    pub job_tools: &'a [String],
    pub machine_now: Option<&'a Machine>,
    /// What it cuts (`Stock::cut`): the material its feeds are for, then the others.
    pub cut_mats: &'a [&'a str],
    pub sheets: &'a [CardSheet<'a>],
    /// How thick the sheets it cuts from are, each thickness once: never empty.
    pub boards: &'a [f64],
    pub model_h: Option<f64>,
    pub held_tabs: usize,
    pub flute_len: f64,
    pub flips: &'a patiocnc_core::flute::Flips,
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
    pub sheet: rows::SheetOut,
    pub preset_act: Option<(OperationId, crate::presetui::Act)>,
    pub set_active_op: Option<OperationId>,
}

/// The depth `p` cuts to in sheets as thick as `boards`, as text: each depth once ("18 mm, 6 mm" for a through cut).
pub(super) fn depths(ui: &Ui, p: &patiocnc_core::model::OpParams, boards: &[f64]) -> String {
    let mut out: Vec<String> = Vec::new();
    for t in boards {
        let text = crate::widgets::fmt_len(ui, p.effective_depth(*t));
        if !out.contains(&text) {
            out.push(text);
        }
    }
    out.join(", ")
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
    let tools = ctx.tools;
    let machine_now = ctx.machine_now;
    let boards = ctx.boards;
    let thinnest = boards.iter().copied().fold(f64::INFINITY, f64::min);
    let flute_len = ctx.flute_len;
    let pstatus = ctx.pstatus;
    let op_notes = ctx.op_notes;

    let mut changed = false;
    let mut open_tools = false;
    let mut act_use = None;
    let mut part_tabs_act = None;
    let mut sheet = rows::SheetOut::default();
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
        sections::heading(ui, id, p, ctx, adv, section)
    };
    let shapes_open = heading(ui, p, Section::Shapes);
    if shapes_open {
        let (edited, action) = membership::show(ui, id, p, ctx, sel);
        changed |= edited;
        act_use = action;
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
        sheet = rows::sheet_rows(ui, id, p, ctx, l1);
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
            changed |= chamfer::depth_rows(ui, id, p, tools, thinnest, adv, l1);
        } else if opkind::shows(k, Setting::PassDepth, p) {
            changed |= rows::depth_rows(ui, id, p, tools, boards, l1);
        }
        changed |= rows::vbit_pass_row(ui, id, p, tools, l1);
        changed |= rows::flat_rows(ui, id, p, tools, l1);
        changed |= rows::finish_steps(ui, id, p, tools, l1);
    }
    // Keep the spoilboard warning visible even when the depth section is closed.
    if p.depth > thinnest + 1e-6 && !k.is_pen() && !opkind::shows(k, Setting::Overrun, p) {
        let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
        crate::checkui::warn_line(ui, col, &tr_f("Depth is more than the stock thickness ({t} mm): the cutter would go through into the spoilboard.", &[("t", &thinnest)]));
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
            changed |= crate::panels::flutecard::profile(ui, id, p, flute_len, pass, ctx.flips, l1);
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
    out.sheet = sheet;
    out.preset_act = preset_act;
    out
}
