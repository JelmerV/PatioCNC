//! Operations toolbar buttons, operation list/header orchestration, and deferred operation actions.

use patiocnc_core::commands::panel::Intent;
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;
use std::collections::BTreeSet;

use crate::icons::{icon_text_button, paint_icon, small_icon_button, small_toggle_button, Icon};
use crate::panels::{clean, operation_name, tw};
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::{Operation, PlugPiece, ProjectData};
use patiocnc_core::op_presets::Preset;
use patiocnc_core::opkind::{self, OpKind, Setting};
use patiocnc_core::shapes;

use super::cards::{show_card_body, CardCtx};

pub(super) fn add_op_buttons(
    ui: &mut Ui,
    d: &ProjectData,
    sel: &Selection,
    collapsed: &mut BTreeSet<OperationId>,
) -> Option<OpKind> {
    let mut add_kind: Option<OpKind> = None;
    // two rows: the plain operations with the collapse button at the right edge, then Inlay (it adds two operations)
    // an operation is made for the shapes that are selected, so the buttons wait for a selection
    let has_sel = d.loops.iter().any(|l| sel.contains(&l.id));
    let all_folded = d.ops.iter().all(|o| collapsed.contains(&o.id));
    let has_model = d.relief.is_some();
    // the eleven buttons: Profile, Pocket, V-carve, Drill, Bore, Chamfer, then Inlay, Draw, 3D relief, Photo, Flute
    let labels = [
        tr("Profile"),
        tr("Pocket"),
        tr("V-carve"),
        tr("Drill"),
        tr("Bore"),
        tr("Chamfer"),
        tr("Inlay"),
        tr("Draw"),
        tr("3D relief"),
        tr("Photo"),
        tr("Flute"),
    ];
    let mut button = |ui: &mut Ui, i: usize| {
        let (icon, kind, _) = [
            (Icon::Profile, OpKind::Outside, has_sel),
            (Icon::Pocket, OpKind::Pocket, has_sel),
            (Icon::VCarve, OpKind::VCarve, has_sel),
            (Icon::Drill, OpKind::Drill, has_sel),
            (Icon::Bore, OpKind::Bore, has_sel),
            (Icon::Chamfer, OpKind::Chamfer, has_sel),
            (Icon::Inlay, OpKind::Inlay, has_sel),
            (Icon::Pen, OpKind::Draw, has_sel),
            (Icon::Relief, OpKind::Relief, has_model),
            (Icon::VCarve, OpKind::Photo, has_model),
            (Icon::Flute, OpKind::Flute, has_sel),
        ][i];
        let tip = match i {
                4 => tr("Add a Bore operation: the cutter spirals down inside each selected circle and cuts the hole to size (for holes wider than the tool)").to_string(),
                5 => tr("Add a Chamfer operation: a V-bit breaks the edge of the selected shapes, outside or inside. Run it after the cut that clears that edge, before the part comes loose").to_string(),
                6 => tr("Add an inlay: a pocket operation and a matching plug operation (a mirrored copy of the selection beside it)").to_string(),
                7 => tr("Add a Draw operation: a pen follows the outlines of the selected shapes (for a plotter: choose a pen tool)").to_string(),
                8 => tr("Carve the imported 3D model: roughing, then a finishing pass that follows the surface").to_string(),
                9 => tr("Photo V-carve: etch the imported picture with a V-bit, deeper where it is darker").to_string(),
                10 => tr("Add a Flute operation: the tool follows the selected paths with a depth that changes along them (tapered flutes, ramps), optionally weaving a pattern").to_string(),
                _ => tr_f("Add a {label} operation for the selected shapes", &[("label", &labels[i])]),
            };
        // greyed out with the reason: nothing selected, no model or picture, or no cutter that can do it
        let why = patiocnc_core::why::add_operation(d, sel, kind).map(tr);
        let r = crate::widgets::why_ui(
            ui.add_enabled_ui(why.is_none(), |ui| {
                icon_text_button(ui, icon, labels[i], &tip, None)
            }),
            why,
        )
        .inner;
        if r.clicked() {
            add_kind = Some(kind);
        }
    };
    let mut fold = |ui: &mut Ui| {
        let (icon, tip) = if all_folded {
            (Icon::Unfold, tr("Expand all operations"))
        } else {
            (Icon::Fold, tr("Collapse all operations"))
        };
        if small_icon_button(ui, icon, true, tip).clicked() {
            if all_folded {
                collapsed.clear();
            } else {
                *collapsed = d.ops.iter().map(|o| o.id).collect();
            }
        }
    };
    // two groups, each on its own line (the plain operations with the collapse button at the right edge; then Inlay, Draw, 3D relief, Photo), but a group
    // whose buttons are wider than the panel (a language with longer words) is split over as many lines as it needs: a button that does not fit
    // would push the whole panel wider
    let (pad, sp) = (ui.spacing().button_padding.x, ui.spacing().item_spacing.x);
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| 2.0 * pad + 26.0 + tw(ui, l))
        .collect();
    let avail = ui.available_width();
    let fold_w = if d.ops.is_empty() { 0.0 } else { 22.0 };
    let group_fits = |r: std::ops::Range<usize>, reserve: f32| {
        widths[r].iter().map(|w| w + sp).sum::<f32>() + reserve <= avail + 6.0
    };
    // the usual two lines; when either does not fit, all the buttons are packed line by line instead (full lines first, the last one partly filled)
    let groups: Vec<(std::ops::Range<usize>, bool)> =
        if group_fits(0..6, fold_w) && group_fits(6..11, 0.0) {
            vec![(0..6, true), (6..11, false)]
        } else {
            vec![(0..11, true)]
        };
    for (group, with_fold) in groups {
        let reserve = if with_fold { fold_w } else { 0.0 };
        let mut lines: Vec<Vec<usize>> = vec![vec![]];
        let mut used = reserve;
        for i in group {
            let w = widths[i] + sp;
            let last = lines.len() - 1;
            if used + w > avail + 6.0 && !lines[last].is_empty() {
                lines.push(vec![]);
                used = 0.0;
            }
            used += w;
            let last = lines.len() - 1;
            lines[last].push(i);
        }
        for (n, line) in lines.iter().enumerate() {
            ui.horizontal(|ui| {
                for &i in line {
                    button(ui, i);
                }
                if n == 0 && with_fold && !d.ops.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        fold(ui)
                    });
                }
            });
        }
    }
    ui.separator();
    add_kind
}

pub(super) struct OpListCtx<'a> {
    pub edit_ver: u64,
    pub dark: bool,
    pub in3d: bool,
    pub timings_ready: bool,
    pub op_times: &'a [f64],
    /// The state of each operation, in order (`App::op_states`).
    pub op_states: &'a [patiocnc_core::opstate::OpState],
    /// Making the whole job's toolpath failed (`App::job_failed`): the operations' errors are that failure.
    pub job_failed: bool,
    pub op_notes: &'a [(usize, String)],
    pub presets: &'a [Preset],
    pub spd: (&'a str, f64),
    pub add_kind: Option<OpKind>,
}

pub(super) struct OpListState<'a> {
    pub sel: &'a mut Selection,
    pub collapsed: &'a mut BTreeSet<OperationId>,
    pub op_sel: &'a mut BTreeSet<OperationId>,
    pub tab_edit: &'a mut Option<OperationId>,
    pub solo_op: &'a mut Option<OperationId>,
}

#[derive(Default)]
pub(super) struct OpListOut {
    pub open_tools: bool,
    pub eye_out: Option<(OperationId, bool)>,
    pub saved_preset: Option<(OperationId, Preset)>,
    pub preset_update: Option<Operation>,
    pub piece_act: Option<(OperationId, OperationId, Option<PlugPiece>)>,
}

/// The operation list with its cards. What changes the project is asked for in `out`, in the order it happened; the cards
/// draw from `d` as it is.
pub(super) fn operations_section(
    ui: &mut Ui,
    d: &ProjectData,
    state: OpListState<'_>,
    ctx: OpListCtx<'_>,
    out: &mut Vec<Intent>,
) -> OpListOut {
    let OpListState {
        sel,
        collapsed,
        op_sel,
        tab_edit,
        solo_op,
    } = state;
    let edit_ver = ctx.edit_ver;
    let dark = ctx.dark;
    let in3d = ctx.in3d;
    let timings_ready = ctx.timings_ready;
    let op_times = ctx.op_times;
    let op_states = ctx.op_states;
    let job_failed = ctx.job_failed;
    let op_notes = ctx.op_notes;
    let presets = ctx.presets;
    let spd = ctx.spd;
    let mut add_kind = ctx.add_kind;

    let mut open_tools = false;
    let mut saved_preset: Option<(OperationId, Preset)> = None;
    let mut preset_update: Option<Operation> = None;
    let mut piece_act: Option<(OperationId, OperationId, Option<PlugPiece>)> = None;

    // ---- operations --------------------------------------------------------------
    // the operation list, its buttons row and the editor frame all share this width
    let lw = ui.available_width();
    if let Some(why) = add_kind.and_then(|k| shapes::tool_missing(d, k)) {
        // nothing to make the operation with: say so, rather than make one that cannot work
        let now = ui.input(|i| i.time);
        ui.ctx()
            .data_mut(|x| x.insert_temp(egui::Id::unique("status_note"), (why.to_string(), now)));
        add_kind = None;
    }
    if let Some(kind) = add_kind {
        out.push(Intent::AddOperation(sel.clone(), kind));
    }
    let tools = d.tools.clone();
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
    let machine_now = d.machine.clone();
    let cut_mat = d.stock.cut.clone();
    let mut act_remove: Option<usize> = None;
    let mut act_move: Option<(usize, i32)> = None;
    let mut act_use: Option<(OperationId, shapes::Membership)> = None;
    // the manual tabs the Parts hold for an operation: cleared (None) or seeded with n evenly spaced tabs per shape
    let mut part_tabs_act: Option<(OperationId, Option<usize>)> = None;
    // the eye: Some((id, only)) toggles that operation in the 3D preview; with Alt it is shown alone
    let mut act_eye: Option<(OperationId, bool)> = None;
    let hidden_now = d.hidden_ops.clone();
    // operations that own a selected shape get an outline; the list scrolls to the first one when the selection changes
    let sel_ops: std::collections::HashSet<OperationId> = if sel.is_empty() {
        std::collections::HashSet::new()
    } else {
        d.loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
            .filter(|l| sel.contains(&l.id))
            .flat_map(|l| l.ops.iter().copied())
            .collect()
    };
    let hi_ids: Vec<OperationId> = d
        .ops
        .iter()
        .filter(|o| sel_ops.contains(&o.id))
        .map(|o| o.id)
        .collect();
    let hi_key = egui::Id::unique("op_highlight_prev");
    let hi_prev: Vec<OperationId> = ui.data(|x| x.get_temp(hi_key)).unwrap_or_default();
    let scroll_key = egui::Id::unique("op_scroll_target");
    let scroll_target: Option<OperationId> = ui.data_mut(|x| {
        let target = x.get_temp(scroll_key);
        x.remove::<OperationId>(scroll_key);
        target
    });
    let mut hi_scroll = scroll_target.is_none() && hi_ids != hi_prev && !hi_ids.is_empty();
    ui.data_mut(|x| x.insert_temp(hi_key, hi_ids.clone()));
    let mut drag_rows = Vec::new();
    let mut preset_act: Option<(OperationId, crate::presetui::Act)> = None;
    // several operations selected: their shared settings, edited together
    let asked = out.len();
    crate::multiopui::card(ui, d, op_sel, out);
    // a value just set for several operations: their own cards below show it already
    let shared_edit = match out.get(asked) {
        Some(Intent::Operations(ids, edit)) => Some((ids.clone(), edit.clone())),
        _ => None,
    };
    let multi = op_sel.len() >= 2;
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
    for i in 0..d.ops.len() {
        let o = &d.ops[i];
        let (n, nh) = op_counts[i];
        let tool = d
            .tools
            .iter()
            .find(|t| t.id == o.p.tool)
            .map(|t| clean(&t.name))
            .unwrap_or_else(|| tr("no tool").into());
        let text = format!("{}. {}", i + 1, operation_name(o));
        // shapes on a hidden layer are still cut: the subtitle says how many of them are hidden
        let hid = if nh == 0 {
            String::new()
        } else if nh == n {
            tr(", hidden").to_string()
        } else {
            tr_f(", {n} hidden", &[("n", &nh)])
        };
        let sub = if !opkind::shows(o.p.kind, Setting::Shapes, &o.p) {
            tool.clone()
        } else {
            tr_f(
                "{tool} · {shapes}{hidden}",
                &[
                    ("tool", &tool),
                    ("shapes", &tr_n(n as u64, "{n} shape", "{n} shapes")),
                    ("hidden", &hid),
                ],
            )
        };
        let timing = if timings_ready {
            op_times.get(i).copied().map(crate::app::fmt_time)
        } else {
            None
        }
        .unwrap_or_else(|| "…".into());
        let depth_eff =
            o.p.effective_depth(patiocnc_core::pieces::cut_thickness(o, &d.stock));
        let details = format!(
            "{text}\n{sub} · {} · {timing}",
            crate::widgets::fmt_len(ui, depth_eff)
        );
        let diameter = d
            .tools
            .iter()
            .find(|t| t.id == o.p.tool)
            .map(|t| format!("Ø{}", patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true)))
            .unwrap_or_else(|| tr("no tool").into());
        let sub = format!(
            "{diameter} · {} · {timing}",
            crate::widgets::fmt_len(ui, depth_eff)
        );
        let id = o.id;
        let o_kind = o.p.kind;
        let n_ops = d.ops.len();
        let sy = ui.spacing().item_spacing.y;
        // Tab goes round inside the card it is in (a folded card has little to visit, so it takes no part)
        let trap = (!collapsed.contains(&id)).then(|| crate::csd::card_begin(ui, id));
        let card_hdr: (egui::Rect, bool, Color32);
        {
            let kind_icon = crate::icons::kind_icon(o_kind);
            // two lines (the name and its summary) with room around them: 40 px at the default font size, taller with larger text
            let head_h = (crate::theme::font_size(ui.ctx(), crate::theme::type_scale::BODY)
                + crate::theme::font_size(ui.ctx(), crate::theme::type_scale::SMALL))
            .mul_add(1.25, 6.0)
            .max(40.0);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(lw, head_h), egui::Sense::click());
            let selected = hi_ids.contains(&id) || crate::hoverlink::active(ui.ctx(), id);
            if resp.hovered() {
                crate::hoverlink::operation(ui.ctx(), Some(id));
            }
            let resp = resp.on_hover_text(format!("{}\n{details}",tr("Click to open or close this operation and select its shapes in the drawing. Ctrl+click or Shift+click more operations to edit their shared settings together.")));
            crate::widgets::context_menu(&resp, |ui| {
                if let Some(p) = crate::presetui::save_menu(ui, o, d) {
                    saved_preset = Some((id, p));
                }
            });
            let folded = collapsed.contains(&id);
            // A neutral card: the operation's colour (the same as in the drawing and the 3D preview) is a narrow stripe at
            // its left edge, the title and summary are in the text colours, and the operation that owns the shapes selected in
            // the drawing is tinted and outlined in the accent.
            let base = crate::theme::op_color(i, dark);
            let k = crate::theme::tokens(ui.ctx());
            let fill = if selected {
                crate::theme::components::tint(k.surface_raised, k.selection_bg, 0.12)
            } else if resp.hovered() {
                k.control_rest
            } else {
                k.surface_raised
            };
            let rm = crate::theme::radius::M;
            let rnd = if folded {
                egui::CornerRadius::same(rm as u8)
            } else {
                egui::CornerRadius {
                    nw: rm as u8,
                    ne: rm as u8,
                    sw: 0,
                    se: 0,
                }
            };
            ui.painter().rect_filled(rect, rnd, fill);
            card_hdr = (rect, selected, base);
            if scroll_target == Some(id) {
                ui.scroll_to_rect(rect.expand(4.0), Some(egui::Align::Min));
            }
            // the operations that own the shapes selected in the drawing are brighter and outlined
            if selected {
                if folded {
                    ui.painter().rect_stroke(
                        rect.shrink(0.75),
                        rm,
                        egui::Stroke::new(crate::theme::stroke::FOCUS, k.focus),
                        egui::StrokeKind::Middle,
                    );
                }
                if hi_scroll {
                    ui.scroll_to_rect(rect.expand(8.0), Some(egui::Align::Center));
                    hi_scroll = false;
                }
            }
            // the text colours of the theme; an operation hidden in the 3D preview is drawn faded
            let shown = !(in3d && hidden_now.contains(&id));
            let ink = if shown {
                ui.visuals().text_color()
            } else {
                ui.visuals().weak_text_color()
            };
            let col = ink;
            let sub_col = ui.visuals().weak_text_color();
            if folded {
                paint_stripe(ui.painter(), rect, base, shown);
            }
            let body = egui::TextStyle::Body.resolve(ui.style());
            let small = egui::TextStyle::Small.resolve(ui.style());
            let chev_rect = egui::Rect::from_min_size(rect.min, egui::vec2(30.0, rect.height()));
            let chev = ui
                .interact(
                    chev_rect,
                    ui.scope_id().with(("op_fold", id)),
                    egui::Sense::click(),
                )
                .tip(if folded {
                    tr("Show the settings")
                } else {
                    tr("Hide the settings")
                });
            if chev.hovered() {
                ui.painter().rect_filled(
                    chev_rect.shrink2(egui::vec2(3.0, 8.0)),
                    crate::theme::radius::M,
                    k.control_hover,
                );
            }
            paint_icon(
                ui.painter(),
                if folded { Icon::ChevR } else { Icon::ChevD },
                egui::pos2(rect.min.x + 15.0, rect.center().y),
                ink,
                crate::theme::icon::SMALL,
            );
            crate::opdrag::handle(
                ui,
                egui::Rect::from_min_size(
                    rect.min + egui::vec2(30.0, 0.0),
                    egui::vec2(25.0, head_h),
                ),
                id,
            );
            paint_icon(
                ui.painter(),
                kind_icon,
                egui::pos2(rect.min.x + 42.0, rect.center().y),
                ink,
                crate::theme::icon::SMALL,
            );
            let btn_w = if in3d {
                5.0 * 26.0 + 4.0 * 2.0
            } else {
                4.0 * 26.0 + 3.0 * 2.0
            };
            // what room the two lines have between the icon and the buttons; a longer one ends in an ellipsis
            let room = (rect.width() - 60.0 - btn_w - 12.0).max(20.0);
            let fit = |s: String, font: &egui::FontId, c: Color32, room: f32| {
                let mut chars: Vec<char> = s.chars().collect();
                let mut g = ui.painter().layout_no_wrap(s, font.clone(), c);
                while g.size().x > room && !chars.is_empty() {
                    chars.pop();
                    let t: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
                    g = ui.painter().layout_no_wrap(t, font.clone(), c);
                }
                g
            };
            // the second line: the state, then the modes that are on (each a sign and a word), then the summary
            use crate::panels::opstate as badge;
            let badges: Vec<badge::Badge> = op_states
                .get(i)
                .map(|&st| badge::of_state(st, job_failed))
                .into_iter()
                .chain(badge::modes(&o.p))
                .collect();
            let g1 = fit(text, &body, col, room);
            let h2 = ui
                .painter()
                .layout_no_wrap("Ag".into(), small.clone(), sub_col)
                .size()
                .y;
            let top = rect.center().y - (g1.size().y + h2) / 2.0;
            let clip = ui.painter().with_clip_rect(egui::Rect::from_min_max(
                rect.min,
                egui::pos2(rect.max.x - btn_w - 8.0, rect.max.y),
            ));
            let h1 = g1.size().y;
            clip.galley(egui::pos2(rect.min.x + 60.0, top), g1, col);
            let gap = ui.spacing().item_spacing.x;
            let (spots, mut bw) = badge::paint(
                ui,
                &clip,
                egui::pos2(rect.min.x + 60.0, top + h1 + h2 / 2.0),
                room,
                &badges,
                &small,
            );
            bw += if bw > 0.0 { gap } else { 0.0 };
            for (n, (r, b)) in spots.iter().zip(&badges).enumerate() {
                let words = if b.word.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", b.word)
                };
                let _ = ui
                    .interact(
                        *r,
                        ui.scope_id().with(("op_badge", id, n)),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(format!("{words}{}", b.tip));
            }
            if room - bw > h2 * 2.0 {
                let g2 = fit(sub, &small, sub_col, room - bw);
                clip.galley(egui::pos2(rect.min.x + 60.0 + bw, top + h1), g2, sub_col);
            }
            if chev.clicked() {
                if folded {
                    collapsed.remove(&id);
                } else {
                    collapsed.insert(id);
                }
            } else if resp.clicked() {
                // Ctrl or Shift: this operation joins (or leaves) the ones edited together, and its shapes join the selection
                let adds = |m: &egui::Modifiers| m.ctrl || m.command || m.shift;
                let add = ui.input(|x| adds(&x.modifiers) || x.events.iter().any(|e| matches!(e, egui::Event::PointerButton { modifiers, .. } if adds(modifiers))));
                // a plain click also opens or closes the card (Ctrl/Shift only picks it for editing together)
                if !add {
                    if folded {
                        collapsed.remove(&id);
                    } else {
                        collapsed.insert(id);
                    }
                }
                *op_sel = crate::multiopui::click(op_sel, id, add);
                let mine = d
                    .loops
                    .iter()
                    .filter(|l| l.uses_operation(id))
                    .map(|l| l.id);
                if add {
                    *sel = d
                        .loops
                        .iter()
                        .filter(|l| op_sel.iter().any(|o| l.uses_operation(*o)))
                        .map(|l| l.id)
                        .collect();
                } else {
                    *sel = mine.collect();
                }
            }
            // one of the operations edited together: a check mark at the left of its title
            if multi && op_sel.contains(&id) {
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    rm,
                    egui::Stroke::new(crate::theme::stroke::FOCUS, k.focus),
                    egui::StrokeKind::Middle,
                );
                ui.painter().text(
                    egui::pos2(rect.max.x - btn_w - 14.0, rect.min.y + 9.0),
                    egui::Align2::CENTER_CENTER,
                    "✔",
                    crate::theme::font(ui.ctx(), crate::theme::type_scale::SMALL),
                    ink,
                );
            }
            // up / down / delete sit inside the row, on its right
            let brect = egui::Rect::from_min_size(
                egui::pos2(rect.max.x - btn_w - 6.0, rect.center().y - 13.0),
                egui::vec2(btn_w, 26.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(brect), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.horizontal(|ui| {
                        let off = hidden_now.contains(&id);
                        if small_toggle_button(ui,Icon::Solo,*solo_op==Some(id),tr("Solo this operation in 2D and 3D; click again to show all")).clicked() { *solo_op=if *solo_op==Some(id) {None} else {Some(id)}; }
                        if in3d {
                        let tip = if off { tr("Hidden in the 3D preview only: it is still exported. Click to show it (Alt-click: show only this one)") } else { tr("Shown in the 3D preview. Click to hide it (Alt-click: show only this one)") };
                        if small_icon_button(ui, if off { Icon::EyeOff } else { Icon::Eye }, true, tip).clicked() { act_eye = Some((id, ui.input(|x| x.modifiers.alt))); }
                        }
                        if crate::icons::small_icon_button_why(ui, Icon::Up, patiocnc_core::why::move_op(i, n_ops, true).map(tr), tr("Move up (runs earlier)")).clicked() { act_move = Some((i, -1)); }
                        if crate::icons::small_icon_button_why(ui, Icon::Down, patiocnc_core::why::move_op(i, n_ops, false).map(tr), tr("Move down (runs later)")).clicked() { act_move = Some((i, 1)); }
                        if small_icon_button(ui, Icon::Trash, true, tr("Delete operation")).clicked() { act_remove = Some(i); }
                    });
                });
        }
        if collapsed.contains(&id) {
            ui.add_space(2.0);
        } else {
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        if !collapsed.contains(&id) {
            let loops = &d.loops;
            // the shapes of Parts: features that operations attach to like shapes
            let features: Vec<&patiocnc_core::model::LoopData> =
                d.parts.iter().flat_map(|p| p.loops.iter()).collect();
            let held_tabs = patiocnc_core::parts::part_tab_count(d, id);
            let stock_t = d.stock.t;
            // the card edits a copy of the operation; what it leaves different is asked for below
            let mut edited = d.ops[i].clone();
            if let Some((_, edit)) = shared_edit.as_ref().filter(|(ids, _)| ids.contains(&id)) {
                let ctx = patiocnc_core::settings::FieldContext { tools: &d.tools };
                let _ = edit.apply(&mut edited.p, &ctx);
            }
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
            let main_stock = d.stock.clone();
            let pstatus = patiocnc_core::op_presets::status(&edited, presets, d);
            // the length a flute's previews show: its longest path
            let flute_len = patiocnc_core::flute::longest_path(d, id);
            // the layers, for cutting a whole layer (phase 11): id and name
            let layer_names: Vec<(patiocnc_core::ids::LayerId, String)> =
                d.all_layers().into_iter().map(|l| (l.id, l.name)).collect();
            // the top-level shapes it cuts by layer only (not linked): Select operation shapes takes them too
            let by_layer: Vec<patiocnc_core::ids::ObjectId> = if edited.p.layers.is_empty() {
                vec![]
            } else {
                d.loops
                    .iter()
                    .filter(|l| !l.uses_operation(id) && d.op_cuts(&edited, l))
                    .map(|l| l.id)
                    .collect()
            };
            let o = &mut edited;
            // one card with the header: the raised surface under both, a hairline between them
            let k = crate::theme::tokens(ui.ctx());
            let mut set_active_op = None;
            let body_card = egui::Frame::NONE
                .fill(k.surface_raised)
                .corner_radius(egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: crate::theme::radius::M as u8,
                    se: crate::theme::radius::M as u8,
                })
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = sy;
                    ui.set_width(lw - 15.0);
                    let card_ctx = CardCtx {
                        op_index: i,
                        op_count_total: op_counts[i].0,
                        prev_id,
                        loops,
                        features: &features,
                        by_layer: &by_layer,
                        layer_names: &layer_names,
                        tools: &tools,
                        rack_tools: &rack_tools,
                        job_tools: &job_tools,
                        machine_now: machine_now.as_ref(),
                        cut_mat: &cut_mat,
                        main_stock: &main_stock,
                        stock_t,
                        model_h,
                        held_tabs,
                        flute_len,
                        pstatus: &pstatus,
                        spd,
                        op_notes,
                    };
                    let res = show_card_body(ui, o, sel, tab_edit, &card_ctx);
                    open_tools |= res.open_tools;
                    if let Some(a) = res.act_use {
                        act_use = Some(a);
                    }
                    if let Some(a) = res.part_tabs_act {
                        part_tabs_act = Some(a);
                    }
                    if let Some(a) = res.piece_act {
                        piece_act = Some(a);
                    }
                    if let Some(a) = res.preset_act {
                        preset_act = Some(a);
                    }
                    if let Some(a) = res.set_active_op {
                        set_active_op = Some(a);
                    }
                });
            if edited != before {
                out.push(Intent::Operation(Box::new(edited)));
            }
            if let Some(act_id) = set_active_op {
                out.push(Intent::ActivateOperation(act_id));
            }

            // painted on the header's own width, so the two always match: the hairline under the header, the colour stripe
            // down the whole card, and the accent outline of the operation that owns the selected shapes
            {
                let card = egui::Rect::from_min_max(
                    card_hdr.0.min,
                    egui::pos2(card_hdr.0.max.x, body_card.response.rect.max.y),
                );
                ui.painter().hline(
                    card_hdr.0.x_range(),
                    card_hdr.0.max.y,
                    egui::Stroke::new(crate::theme::stroke::HAIRLINE, k.line_subtle),
                );
                let shown = !(in3d && hidden_now.contains(&id));
                paint_stripe(ui.painter(), card, card_hdr.2, shown);
                if card_hdr.1 {
                    ui.painter().rect_stroke(
                        card.shrink(0.75),
                        crate::theme::radius::M,
                        egui::Stroke::new(crate::theme::stroke::FOCUS, k.focus),
                        egui::StrokeKind::Middle,
                    );
                }
            }
            drag_rows.push((
                id,
                egui::Rect::from_min_max(
                    card_hdr.0.min,
                    egui::pos2(card_hdr.0.right(), ui.cursor().top()),
                ),
            ));
            if let Some(t) = trap {
                crate::csd::card_end(ui, t);
            }
            ui.spacing_mut().item_spacing.y = sy;
        }
        ui.add_space(6.0);
    }
    if let Some((id, slot)) = crate::opdrag::finish(ui, &drag_rows) {
        if shapes::reorder_target(d, id, slot).is_some() {
            out.push(Intent::ReorderOperation(id, slot));
            ui.data_mut(|x| x.insert_temp(egui::Id::unique("op_scroll_target"), id));
            ui.ctx().request_repaint();
        }
    }
    if let Some((i, dir)) = act_move {
        let j = i as i32 + dir;
        if j >= 0 && (j as usize) < d.ops.len() {
            let id = d.ops[i].id;
            out.push(Intent::ShiftOperation(id, dir));
            ui.data_mut(|x| x.insert_temp(egui::Id::unique("op_scroll_target"), id));
            ui.ctx().request_repaint();
        }
    }
    let eye_out = act_eye;
    if let Some((id, action)) = act_use {
        out.push(Intent::UseShapes(sel.clone(), id, action));
    }
    if let Some((id, seed)) = part_tabs_act {
        out.push(Intent::PartTabs(id, seed));
    }
    if let Some((id, a)) = preset_act {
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
                preset_update = edited.or_else(|| d.ops.iter().find(|o| o.id == id).cloned());
            }
        }
    }
    if let Some(i) = act_remove {
        let id = d.ops[i].id;
        if *solo_op == Some(id) {
            *solo_op = None;
        }
        out.push(Intent::RemoveOperation(id));
    }
    if d.ops.is_empty() && crate::widgets::card_notes(ui) {
        ui.weak(tr("Select the shapes, then add an operation for them."));
    }

    OpListOut {
        open_tools,
        eye_out,
        saved_preset,
        preset_update,
        piece_act,
    }
}

/// The operation's colour as a narrow stripe down the left edge of its card (`rect`), with the card's own rounded corners; faded
/// for an operation hidden in the 3D preview.
fn paint_stripe(painter: &egui::Painter, rect: egui::Rect, colour: Color32, shown: bool) {
    let r = crate::theme::radius::M;
    let stripe = egui::Rect::from_min_size(rect.min, egui::vec2(r - 1.0, rect.height()));
    painter.rect_filled(
        stripe,
        egui::CornerRadius {
            nw: r as u8,
            sw: r as u8,
            ne: 0,
            se: 0,
        },
        if shown {
            colour
        } else {
            colour.gamma_multiply(0.4)
        },
    );
}
