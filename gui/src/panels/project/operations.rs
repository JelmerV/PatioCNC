//! The Operations inspector. Navigation and ordering live in the navigator.
//! Draw one subject and collect its edits as panel intents for Document.

use std::collections::BTreeSet;

use eframe::egui::{self, Ui};
use patiocnc_core::commands::panel::Intent;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{Operation, ProjectData};
use patiocnc_core::op_presets::Preset;
use patiocnc_core::opkind::{self, Setting};
use patiocnc_core::opstate::OpState;
use patiocnc_core::selection::Selection;

use super::cards::{self, show_card_body, CardCtx, CardSheet};
use crate::app::{actions::ActionId, App};
use crate::panels::{clean, elide, operation_name, opstate as badge};

#[cfg(test)]
mod tests;

pub(super) struct OpListCtx<'a> {
    pub edit_ver: u64,
    /// The state of each operation, in order (`App::op_states`).
    pub op_states: &'a [patiocnc_core::opstate::OpState],
    /// The sheets each operation cuts from (`App::cuts`), and the active one.
    pub cuts: &'a patiocnc_core::sheets::Cuts,
    pub sheet: patiocnc_core::ids::ObjectId,
    pub op_notes: &'a [(usize, String)],
    pub presets: &'a [Preset],
    pub spd: (&'a str, f64),
}

pub(super) struct OpListState<'a> {
    pub sel: &'a mut Selection,
    pub op_sel: &'a mut BTreeSet<OperationId>,
    pub tab_edit: &'a mut Option<OperationId>,
}

#[derive(Default)]
pub(super) struct OpListOut {
    /// The tool setting whose list asked for the tool library.
    pub open_tools: Option<Setting>,
    pub saved_preset: Option<(OperationId, Preset)>,
    pub preset_update: Option<Operation>,
    /// The pocket, the plug, and where the plug goes.
    pub plug_act: Option<(OperationId, OperationId, patiocnc_core::sheets::PlugPlace)>,
}

fn active(d: &ProjectData) -> Option<usize> {
    let id = d.act?;
    d.ops.iter().position(|o| o.id == id)
}

fn state_badge(state: OpState) -> badge::Badge {
    let mut b = badge::of_state(state);
    if b.word.is_empty() {
        b.word = state.label().to_owned();
    }
    b
}

impl App {
    /// How long operation `i` takes. With several sheets also on the active one, when it is not cut from that one alone.
    fn operation_time(&mut self, i: usize) -> Option<String> {
        let of = |t: Option<patiocnc_core::toolpath::Timing>| Some(t?.ops.get(i)?.total());
        let all = of(crate::timeui::total_timing(&mut self.tp, &self.doc))?;
        let all_text = crate::app::fmt_time(all);
        if !patiocnc_core::sheets::several(self.doc.data()) {
            return Some(all_text);
        }
        let (n, sheet) = (self.doc.data().ops.len(), self.active_sheet());
        let here = of(self.tp.sheet_timing(n, sheet)).unwrap_or(0.0);
        if here == all {
            return Some(all_text);
        }
        let here = crate::app::fmt_time(here);
        Some(tr_f(
            "this sheet {here}, all sheets {all}",
            &[("here", &here), ("all", &all_text)],
        ))
    }

    /// Reserve one line outside the scrollable form. The estimate belongs to the
    /// generated toolpath, never to an edit still waiting to be generated.
    pub(super) fn pinned_result(&mut self, ui: &mut Ui) {
        if self.ui.op_sel.len() >= 2 {
            return;
        }
        let Some(i) = active(self.doc.data()) else {
            return;
        };
        let Some(&state) = self.op_states().get(i) else {
            return;
        };
        let b = state_badge(state);
        let known =
            !self.gen_stale() && !matches!(state, OpState::Updating | OpState::NothingToCut { .. });
        let time = known.then(|| self.operation_time(i)).flatten();
        let h = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2. * ui.spacing().button_padding.y,
        );
        let _footer = egui::Panel::bottom("operation_result")
            .resizable(false)
            .exact_size(h + ui.spacing().item_spacing.y)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.action_button(ui, ActionId::Checks, egui::Button::new(tr("Checks")));
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            let full = match time {
                                Some(t) => format!("{} · {t}", b.word),
                                None => b.word.clone(),
                            };
                            let label = elide(ui, &full, ui.available_width() - 2.);
                            ui.colored_label(badge::colour(b.sign, ui), label)
                                .on_hover_text(format!("{full}\n{}", b.tip));
                        });
                    });
                });
            });
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("operation_result_rect"),
                _footer.response.rect,
            )
        });
    }
}

/// Number and name, sign and state, plus active modes even when their sections are folded.
fn header(ui: &mut Ui, index: usize, op: &Operation, state: OpState, detail: &str) {
    let full = format!("{}. {}", index + 1, operation_name(op));
    ui.strong(elide(ui, &full, ui.available_width() - 6.))
        .on_hover_text(full);
    let status = state_badge(state);
    let badges: Vec<_> = std::iter::once(status).chain(badge::modes(&op.p)).collect();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = ui.available_width();
    if badge::width(ui, &badges, &font, badges.len()) <= width {
        let h = ui.text_style_height(&egui::TextStyle::Body);
        let (r, _) = ui.allocate_exact_size(egui::vec2(width, h), egui::Sense::hover());
        let (spots, _) = badge::paint(ui, ui.painter(), r.left_center(), width, &badges, &font);
        for (i, (spot, b)) in spots.into_iter().zip(&badges).enumerate() {
            ui.interact(
                spot,
                ui.scope_id().with(("op_badge", op.id, i)),
                egui::Sense::hover(),
            )
            .on_hover_text(&b.tip);
        }
    } else {
        // Keep status and mode words readable even for long translated reasons.
        for b in badges {
            ui.horizontal_top(|ui| {
                let colour = badge::colour(b.sign, ui);
                let h = ui.text_style_height(&egui::TextStyle::Body);
                let (r, response) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
                badge::paint_sign(ui.painter(), r.center(), b.sign, h, colour);
                response.on_hover_text(&b.tip);
                ui.add(egui::Label::new(egui::RichText::new(b.word).color(colour)).wrap())
                    .on_hover_text(b.tip);
            });
        }
    }
    let text = format!("{} · {detail}", op.p.kind.label());
    ui.weak(elide(ui, &text, ui.available_width() - 2.))
        .on_hover_text(text);
}

/// Counts include live-array copies and every placement of a Part.
fn shape_counts(ui: &Ui, d: &ProjectData, edit_ver: u64, i: usize) -> (usize, usize) {
    let op_counts: std::sync::Arc<Vec<(usize, usize)>> = {
        let cid = egui::Id::unique("op_shape_counts_memo");
        match ui.data(|x| x.get_temp::<(u64, std::sync::Arc<Vec<(usize, usize)>>)>(cid)) {
            Some((v, c)) if v == edit_ver && c.len() == d.ops.len() => c,
            _ => {
                // the shapes as they are cut: live-array copies and every placement of a Part count
                let cut = patiocnc_core::expand::cutting(d);
                let counts: Vec<(usize, usize)> = d
                    .ops
                    .iter()
                    .map(|o| {
                        let n =
                            cut.unit_count_of(cut.loops.iter().filter(|l| l.uses_operation(o.id)));
                        let nh = cut.unit_count_of(
                            cut.loops
                                .iter()
                                .filter(|l| l.uses_operation(o.id) && d.shape_hidden(l)),
                        );
                        (n, nh)
                    })
                    .collect();
                let arc = std::sync::Arc::new(counts);
                ui.data_mut(|x| x.insert_temp(cid, (edit_ver, std::sync::Arc::clone(&arc))));
                arc
            }
        }
    };

    op_counts[i]
}

fn detail(o: &Operation, d: &ProjectData, n: usize, nh: usize) -> String {
    let tool = d
        .tools
        .iter()
        .find(|t| t.id == o.p.tool)
        .map(|t| clean(&t.name))
        .unwrap_or_else(|| tr("no tool").into());
    // shapes on a hidden layer are still cut: the subtitle says how many of them are hidden
    let hid = if nh == 0 {
        String::new()
    } else if nh == n {
        tr(", hidden").to_string()
    } else {
        tr_f(", {n} hidden", &[("n", &nh)])
    };
    if !opkind::shows(o.p.kind, Setting::Shapes, &o.p) {
        tool
    } else {
        tr_f(
            "{tool} · {shapes}{hidden}",
            &[
                ("tool", &tool),
                ("shapes", &tr_n(n as u64, "{n} shape", "{n} shapes")),
                ("hidden", &hid),
            ],
        )
    }
}

pub(super) fn operations_section(
    ui: &mut Ui,
    d: &ProjectData,
    state: OpListState<'_>,
    ctx: OpListCtx<'_>,
    out: &mut Vec<Intent>,
) -> OpListOut {
    let OpListState {
        sel,
        op_sel,
        tab_edit,
    } = state;
    let mut result = OpListOut::default();
    if op_sel.len() >= 2 {
        crate::multiopui::card(ui, d, op_sel, out);
        return result;
    }
    let Some(i) = active(d) else {
        return result;
    };
    let o = &d.ops[i];
    let id = o.id;
    let (n, nh) = shape_counts(ui, d, ctx.edit_ver, i);
    let trap = crate::csd::card_begin(ui, id);
    let status = ctx.op_states.get(i).copied().unwrap_or(OpState::Updating);
    header(ui, i, o, status, &detail(o, d, n, nh));
    ui.horizontal_wrapped(|ui| {
        result.saved_preset = crate::presetui::save_menu(ui, o, d).map(|p| (id, p));
        let folded = cards::all_folded(ui.ctx(), d.ops.iter().map(|op| op.id));
        let label = if folded {
            tr("Expand all operations")
        } else {
            tr("Collapse all operations")
        };
        let icon = if folded {
            crate::icons::Icon::Unfold
        } else {
            crate::icons::Icon::Fold
        };
        if crate::icons::small_icon_button(ui, icon, true, label).clicked() {
            cards::fold_all(ui.ctx(), d.ops.iter().map(|op| op.id), !folded);
        }
    });
    let presets = ctx.presets;
    // the tools the operations use, in order of first use: the tool pickers offer them first
    let mut job_tools: Vec<String> = Vec::new();
    for o in &d.ops {
        for t in std::iter::once(&o.p.tool)
            .chain(o.p.tool2.iter())
            .chain(o.p.rest.iter())
        {
            if !t.is_empty() && !job_tools.contains(t) {
                job_tools.push(t.clone());
            }
        }
    }
    // the tools in the machine's tool rack (with their slot): the tool pickers offer them first, they are loaded already
    let rack_tools: Vec<(String, u16)> = d
        .machine
        .as_ref()
        .map(|m| {
            m.tool_table
                .iter()
                .map(|s| (s.tool_id.clone(), s.number))
                .collect()
        })
        .unwrap_or_default();
    let loops = &d.loops;
    // the shapes of Parts: features that operations attach to like shapes
    let features: Vec<&patiocnc_core::model::LoopData> =
        d.parts.iter().flat_map(|p| p.loops.iter()).collect();
    let mut picked = patiocnc_core::parts::feature_ids(d, sel);
    picked.extend(sel.iter().copied());
    let held_tabs = patiocnc_core::parts::part_tab_count(d, id);
    let boards = ctx.cuts.thicknesses(d, i);
    // the feeds are for the active sheet's material, when it is cut from that one
    let mut cut_mats = ctx.cuts.materials(d, i);
    let active_mat = patiocnc_core::sheets::or_first(d, ctx.sheet)
        .stock
        .cut
        .as_str();
    if let Some(at) = cut_mats.iter().position(|m| *m == active_mat) {
        cut_mats[..=at].rotate_right(1);
    }
    let sheets: Vec<CardSheet> = (patiocnc_core::sheets::all(d).iter().enumerate())
        .map(|(k, s)| CardSheet {
            id: s.id,
            name: patiocnc_core::sheets::label(d, k),
            stock: s.stock,
        })
        .collect();
    // The form edits a copy. Only a difference requests a Document command.
    let mut edited = o.clone();
    // a relief follows the model's height until a depth is typed in: the card shows that depth without asking for an
    // edit (generation works it out itself), so drawing the card never makes an undo step
    if opkind::depth_follows_model(&edited.p) {
        let eff = patiocnc_core::toolpath::relief_depth(d, &edited.p);
        if (edited.p.depth - eff).abs() > 1e-9 {
            edited.p.depth = eff;
        }
    }
    let before = edited.clone();
    let model_h = d.relief.as_ref().map(|r| r.zmax * r.scale);
    let prev_id = i.checked_sub(1).map(|j| d.ops[j].id);
    let pstatus = patiocnc_core::op_presets::status(&edited, presets, d);
    // the length a flute's previews show: its longest path
    let flute_len = patiocnc_core::flute::longest_path(d, id);
    let flips = patiocnc_core::flute::flips(d, id, sel);
    // the layers, for cutting a whole layer (phase 11): id and name
    let layer_names: Vec<(patiocnc_core::ids::LayerId, String)> =
        d.all_layers().into_iter().map(|l| (l.id, l.name)).collect();
    // the shapes and Part features it cuts by layer only (not linked): Select operation shapes takes them too
    let by_layer: Vec<patiocnc_core::ids::ObjectId> = if edited.p.layers.is_empty() {
        vec![]
    } else {
        d.loops
            .iter()
            .chain(features.iter().copied())
            .filter(|l| !l.uses_operation(id) && d.op_cuts(&edited, l))
            .map(|l| l.id)
            .collect()
    };
    let card_ctx = CardCtx {
        op_index: i,
        op_count_total: n,
        prev_id,
        loops,
        features: &features,
        picked: &picked,
        by_layer: &by_layer,
        layer_names: &layer_names,
        tools: &d.tools,
        rack_tools: &rack_tools,
        job_tools: &job_tools,
        machine_now: d.machine.as_ref(),
        cut_mats: &cut_mats,
        sheets: &sheets,
        size_why: crate::panels::stock::size_why(d),
        boards: &boards,
        model_h,
        held_tabs,
        flute_len,
        flips: &flips,
        pstatus: &pstatus,
        spd: ctx.spd,
        op_notes: ctx.op_notes,
    };

    crate::fields::row::focus::begin(ui.ctx(), egui::Id::unique(id));
    let res = ui
        .push_id(id, |ui| {
            show_card_body(ui, &mut edited, sel, tab_edit, &card_ctx)
        })
        .inner;
    crate::fields::row::focus::finish(ui);
    crate::csd::card_end(ui, trap);
    result.open_tools = res.open_tools;
    result.plug_act = res.sheet.act;
    if let Some((sheet, stock)) = res.sheet.stock {
        out.push(Intent::Sheet(sheet, stock));
    }
    if edited != before {
        out.push(Intent::Operation(Box::new(edited)));
    }
    if let Some(act_id) = res.set_active_op {
        out.push(Intent::ActivateOperation(act_id));
    }
    if let Some((id, action)) = res.act_use {
        out.push(Intent::UseShapes(sel.clone(), id, action));
    }
    if let Some((id, seed)) = res.part_tabs_act {
        out.push(Intent::PartTabs(id, seed));
    }
    if let Some((id, a)) = res.preset_act {
        let name = d
            .ops
            .iter()
            .find(|o| o.id == id)
            .and_then(|o| o.p.preset.clone());
        match a {
            crate::presetui::Act::Reapply => {
                if let Some(pr) = presets.iter().find(|p| Some(&p.name) == name.as_ref()) {
                    out.push(Intent::ReapplyPreset(id, Box::new(pr.clone())));
                }
            }
            crate::presetui::Act::Unlink => out.push(Intent::UnlinkPreset(id)),
            crate::presetui::Act::Update => {
                // the operation as its card leaves it this frame
                let edited = out.iter().rev().find_map(|i| match i {
                    Intent::Operation(o) if o.id == id => Some((**o).clone()),
                    _ => None,
                });
                result.preset_update =
                    edited.or_else(|| d.ops.iter().find(|o| o.id == id).cloned());
            }
        }
    }

    result
}
