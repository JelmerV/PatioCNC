//! Operation card body rendering: delegates picture/relief and advanced sections to child modules.

use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;

use crate::icons::{icon_text_button, Icon};
use crate::panels::{
    clean, combo_w, combo_w2, dl_r, dl_w, dv_r, dv_w, elide, label_of, spin_arrows, tool_pd_of,
    xy_picker, DIRS, MATERIALS, PIECE_ZMODES,
};
use crate::toolmgr::rlabel;
use crate::widgets::Tip;
use eframe::egui::{self, Color32, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::model::{LoopData, Machine, Operation, PlugPiece, Stock, Tool};
use patiocnc_core::op_presets;
use patiocnc_core::opkind::{self, Card, OpKind, PassCount, Setting};
use patiocnc_core::shapes;

use super::{dflt, label_for, rec, rec_off, reset_button, tip_of};

mod advanced;
mod bore;
mod picture_relief;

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

#[derive(Clone, Copy)]
pub(super) struct CardLayout {
    pub l1: f32,
    pub sp: f32,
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
    let prev_id = ctx.prev_id;
    let loops = ctx.loops;
    let features = ctx.features;
    let by_layer = ctx.by_layer;
    let layer_names = ctx.layer_names;
    let tools = ctx.tools;
    let rack_tools = ctx.rack_tools;
    let job_tools = ctx.job_tools;
    let machine_now = ctx.machine_now;
    let main_stock = ctx.main_stock;
    let stock_t = ctx.stock_t;
    let held_tabs = ctx.held_tabs;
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
    if opkind::shows(p.kind, Setting::Shapes, p) {
        rec(Setting::Shapes);
        let all = || loops.iter().chain(features.iter().copied());
        let mine = all().filter(|l| l.uses_operation(id)).count() + by_layer.len();
        let shared = all()
            .filter(|l| l.uses_operation(id) && l.ops.len() > 1)
            .count();
        let to_add = all().any(|l| sel.contains(&l.id) && !l.uses_operation(id));
        let to_remove = all().any(|l| sel.contains(&l.id) && l.uses_operation(id));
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
    let sp = ui.spacing().item_spacing.x;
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
        } else {
            0.0
        });
    let l3 = tw_of(ui, tr("Cut")).max(tw_of(ui, tr("Pass")));
    // fixed widths: the right column never depends on the selected text, so nothing resizes
    let cw = tw_of(ui, tr("Conventional")) + 36.0;
    let lc = (ui.available_width() - l1 - l3 - cw - 3.0 * sp - 34.0).max(100.0);
    let grid_w = ui.available_width();
    egui::Grid::new(("op_grid", id))
        .num_columns(4)
        .spacing([sp - 2.0, 10.0])
        .show(ui, |ui| {
            rlabel(ui, l1, tr("Type"));
            // a profile chooses its side here; every other kind shows only its own name
            let choices: Vec<(&str, &str)> = p
                .kind
                .choices()
                .iter()
                .map(|k| (k.as_str(), k.type_key()))
                .collect();
            // when the name of the type does not fit beside the Cut box (a language with longer words), Cut goes on a line of its own
            let type_w = tw_of(ui, &label_of(&choices, p.kind.as_str())) + 46.0;
            let split = lc + 10.0 < type_w;
            let kind_w = if split {
                type_w.min(grid_w - l1 - 24.0)
            } else {
                lc + 10.0
            };
            let mut kind_s = p.kind.as_str().to_string();
            if combo_w(
                ui,
                kind_w,
                &format!("kind{id}"),
                &mut kind_s,
                &choices,
                "",
                if p.kind.is_profile() {
                    tr("Profile: cut outside, inside or on the line")
                } else {
                    tr("Operation type")
                },
            ) {
                if let Some(k) = OpKind::parse(&kind_s) {
                    p.kind = k;
                }
                changed = true;
            }
            if split {
                ui.end_row();
                rlabel(ui, l1, tr("Cut"));
            } else {
                rlabel(ui, l3, tr("Cut"));
            }
            let dir_off = opkind::why_off(p.kind, Setting::Dir, p);
            rec_off(Setting::Dir, dir_off.is_none());
            crate::widgets::why_ui(
                ui.add_enabled_ui(dir_off.is_none(), |ui| {
                    let (c, _) = combo_w2(
                        ui,
                        cw + 2.0,
                        &format!("dir{id}"),
                        &mut p.dir,
                        DIRS,
                        "",
                        tr("Cut direction: climb or conventional"),
                    );
                    changed |= c;
                }),
                dir_off.map(tr),
            );
            ui.end_row();
            ui.end_row();
        });
    ui.add_space(4.0);
    // the kind as the Type box left it this frame
    let k = p.kind;
    let layout = CardLayout { l1, sp };
    if k.card() == Card::Picture {
        out.changed = changed;
        out.open_tools = open_tools;
        picture_relief::show_picture(ui, id, p, layout, ctx, &mut out);
        changed = out.changed;
        open_tools = out.open_tools;
    } else if k.card() == Card::Relief {
        out.changed = changed;
        out.open_tools = open_tools;
        picture_relief::show_relief(ui, id, p, layout, &tw_of, ctx, &mut out);
        changed = out.changed;
        open_tools = out.open_tools;
    } else {
        // Tool row: the selector takes all the room left of the right-aligned "Ramp in"
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = sp;
            // an inlay ramps with its flat end mill, so its checkbox is on the Flat row
            let has_ramp =
                opkind::shows(k, Setting::Ramp, p) && !opkind::shows(k, Setting::Tool2, p);
            // the room for "Ramp in" is kept even when it is not shown, so the selector is the same width in every operation
            let ramp_w = tw_of(ui, tr("Ramp in")) + 30.0;
            let tool_w = (ui.available_width() - l1 - ramp_w - 3.0 * sp - 8.0).max(100.0);
            rlabel(ui, l1, tr("Tool"));
            rec(Setting::Tool);
            let cur = tools
                .iter()
                .find(|t| t.id == p.tool)
                .map(|t| clean(&t.name))
                .unwrap_or_else(|| tr("none").into());
            let cur = elide(ui, &cur, tool_w - 30.0);
            let (_, pk) = crate::toolpick::picker(
                ui,
                ("optool", id),
                tool_w,
                cur,
                Some(p.tool.as_str()),
                rack_tools,
                job_tools,
                tools,
                |t| k.tool_fits(t),
            );
            match pk {
                Some(crate::toolpick::Picked::Tool(t)) => {
                    p.tool = t;
                    changed = true;
                }
                Some(crate::toolpick::Picked::Manage) => open_tools = true,
                None => {}
            }
            if has_ramp {
                let rest = ui.available_width() - ramp_w;
                if rest > 0.0 {
                    ui.add_space(rest);
                }
                let off = opkind::why_off(k, Setting::Ramp, p);
                rec_off(Setting::Ramp, off.is_none());
                changed |= crate::widgets::check_if(
                    ui,
                    off.is_none(),
                    &mut p.ramp,
                    tr("Ramp in"),
                    off.map(tr).unwrap_or_default(),
                )
                .tip(tip_of(k, Setting::Ramp))
                .changed();
            }
        });
        let main_dia = tools
            .iter()
            .find(|t| t.id == p.tool)
            .filter(|t| t.shape == "flat")
            .map(|t| t.dia);
        if let (true, Some(md)) = (opkind::visible(k, Setting::Rest, p, tools), main_dia) {
            // rest machining: a smaller flat cutter that clears the corners and narrow parts the main one could not reach
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            let tool_w = (ui.available_width() - l1 - tw_of(ui, tr("Ramp in")) - 30.0 - 3.0 * sp - 8.0).max(100.0);
                            rlabel(ui, l1, tr("Corners"));
                            rec(Setting::Rest);
                            let cur = p.rest.as_ref().and_then(|id| tools.iter().find(|t| &t.id == id)).map(|t| clean(&t.name)).unwrap_or_else(|| tr("leave as they are").into());
                            let cur = elide(ui, &cur, tool_w - 30.0);
                            let (r2, pk2) = crate::toolpick::picker(ui, ("optoolrest", id), tool_w, cur, p.rest.as_deref(), rack_tools, job_tools, tools, |t| t.shape == "flat" && t.dia < md - 1e-9);
                            match pk2 { Some(crate::toolpick::Picked::Tool(t)) => { p.rest = Some(t); changed = true; } Some(crate::toolpick::Picked::Manage) => open_tools = true, None => {} }
                            r2.tip(tr("A smaller flat end mill that clears the corners and narrow parts the tool above cannot reach, after it has cut the pocket (rest machining)"));
                            if p.rest.is_some() && ui.button(tr("Remove")).on_hover_text(tr("Leave the corners as the main tool cuts them")).clicked() { p.rest = None; changed = true; }
                        });
        }
        if opkind::shows(k, Setting::Corners, p) {
            // corner relief: round (default), dogbone (along the bisector), or T-bone (into the longer wall)
            let has_rest_row = opkind::visible(k, Setting::Rest, p, tools);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            let lbl = rlabel(ui, l1, if has_rest_row { "" } else { tr("Corners") });
                            rec(Setting::Corners);
                            if !has_rest_row {
                                lbl.tip(tr("Inside corners: round (default), dogbone or T-bone relief so a square part fits without changing the drawing"));
                            }
                            let cur = match p.corners.as_deref() { Some("dogbone") => 1, Some("tbone") => 2, _ => 0 };
                            let (c, _) = crate::zoomcard::seg3(
                                ui,
                                [tr("Round"), tr("Dogbone"), tr("T-bone")],
                                [
                                    tr("Leave inside corners rounded to the cutter's radius"),
                                    tr("Cut a small relief along the diagonal into each inside corner so a square part fits"),
                                    tr("Cut a small relief straight into the longer wall at each inside corner, leaving the shorter wall untouched"),
                                ],
                                cur,
                            );
                            if let Some(i) = c {
                                let next = match i { 1 => Some("dogbone".to_string()), 2 => Some("tbone".to_string()), _ => None };
                                if p.corners != next { p.corners = next; changed = true; }
                            }
                        });
        }
        if opkind::visible(k, Setting::WallLeave, p, tools) {
            // stock to leave on the walls in the depth passes, cut to size in a last pass
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, l1, tr("Finish"));
                            rec(Setting::WallLeave);
                            let mut on = p.w_leave.is_some();
                            if crate::widgets::check(ui, &mut on, tr("Finishing pass")).tip(tr("Cut the walls 0.2 mm oversize in the depth passes, then to size in one last pass: cleaner walls and a more accurate size, especially in hard materials")).changed() { p.w_leave = if on { opkind::default(k, Setting::WallLeave) } else { None }; changed = true; }
                            if let Some(v) = p.w_leave.as_mut() {
                                ui.weak(tr("leave"));
                                let (lo, hi) = opkind::range(k, Setting::WallLeave);
                                if dl_w(ui, 48.0, v, lo, hi, "") { changed = true; }
                                ui.weak(crate::widgets::len_unit(ui));
                            }
                        });
            // how deep each step of the finishing pass goes: it only takes the thin layer left on the walls, so it can go deeper
            if opkind::visible(k, Setting::FinishPass, p, tools) {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, l1, "");
                                rec(Setting::FinishPass);
                                let names = [tr("Automatic depth"), tr("Full depth at once"), tr("In steps of")];
                                let cur = match p.f_pass { None => 0, Some(v) if v <= 1e-6 => 1, Some(_) => 2 };
                                let mut pick = cur;
                                egui::ComboBox::from_id_salt(("fpass", id)).width(crate::widgets::combo_fit(ui, &names)).selected_text(names[cur]).show_ui(ui, |ui| {
                                    for (i, n) in names.iter().enumerate() { ui.selectable_value(&mut pick, i, *n); }
                                }).response.on_hover_text(tr("How deep each step of the finishing pass goes. It only takes the thin layer the depth passes left on the walls, so it can go much deeper than they did and save time. Automatic: the whole depth at once when the tool's cut length is set and reaches it, otherwise at the depths of the passes before it. Never deeper than the tool's cut length when that is set"));
                                if pick != cur {
                                    p.f_pass = match pick { 0 => None, 1 => Some(0.0), _ => Some(opkind::default_finish_step(p, tools.iter().find(|t| t.id == p.tool).map(|t| t.pd))) };
                                    changed = true;
                                }
                                if let Some(v) = p.f_pass.as_mut().filter(|v| **v > 1e-6) {
                                    let (lo, hi) = opkind::range(k, Setting::FinishPass);
                                    if dl_w(ui, 58.0, v, lo, hi, "") { changed = true; }
                                    ui.weak(crate::widgets::len_unit(ui));
                                }
                            });
            }
        }
        if opkind::shows(k, Setting::Lift, p) {
            // a pen: down at the paper (or a little into it, for a spring-loaded holder), up a few millimetres between strokes
            let lw3 = l1;
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, lw3, tr("Pen down"));
                            rec(Setting::Depth);
                            let (lo, hi) = opkind::range(k, Setting::Depth);
                            changed |= dl_r(ui, if crate::widgets::inches(ui) { 56.0 } else { 42.0 }, &mut p.depth, lo, hi, "").tip(tr("How far below Z0 the pen goes. 0 puts the tip on the paper; a spring-loaded pen holder can go a little lower to press")).changed();
                            ui.weak(tr_f("{unit} below Z0", &[("unit", &crate::widgets::len_unit(ui))]));
                        });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, lw3, tr("Pen up"));
                            rec(Setting::Lift);
                            let mut v = p.lift.unwrap_or(dflt(k, Setting::Lift));
                            let (lo, hi) = opkind::range(k, Setting::Lift);
                            if dl_r(ui, if crate::widgets::inches(ui) { 56.0 } else { 42.0 }, &mut v, lo, hi, "").tip(tr("How high the pen lifts between strokes. A small lift saves time; it must clear the paper and anything on it")).changed() { p.lift = Some(v); changed = true; }
                            ui.weak(tr_f("{unit} above Z0", &[("unit", &crate::widgets::len_unit(ui))]));
                            if p.lift.is_some() && reset_button(ui, tr("Back to 2 mm")) { p.lift = None; changed = true; }
                        });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, lw3, tr("Repeat"));
                            rec(Setting::Repeat);
                            let mut v = p.repeat.map_or(dflt(k, Setting::Repeat), f64::from);
                            let (lo, hi) = opkind::range(k, Setting::Repeat);
                            if dv_r(ui, 48.0, &mut v, lo, hi, "").tip(tr("How many times the whole drawing is gone over: a darker, more even line from a thin or dry pen. Passes that do not line up exactly make the line a little wider")).changed() { p.repeat = Some(v.round().clamp(lo, hi) as u32); opkind::on_change(k, Setting::Repeat, p); changed = true; }
                            ui.weak(tr_n(p.repeat.unwrap_or(1) as u64, "time", "times"));
                        });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, lw3, tr("Rest"));
                            rec(Setting::Dwell);
                            let mut v = p.dwell.unwrap_or(dflt(k, Setting::Dwell));
                            let (lo, hi) = opkind::range(k, Setting::Dwell);
                            if dv_r(ui, 48.0, &mut v, lo, hi, "").tip(tr("How long the pen rests on the paper after it goes down, before the line starts: for gel pens and markers whose ink needs a moment to flow, and for a spring-loaded holder to settle. It is added to every stroke, so many strokes take longer")).changed() { p.dwell = Some(v); opkind::on_change(k, Setting::Dwell, p); changed = true; }
                            ui.weak(tr("s after pen down"));
                        });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = sp;
                            rlabel(ui, lw3, tr("Join gaps"));
                            rec(Setting::Join);
                            let mut on = p.join.is_some();
                            if crate::widgets::check(ui, &mut on, tr("under")).tip(tr("When the next stroke starts this close to where the last one ended, the pen stays down and draws a short line across instead of lifting. Saves time with single-line text and dashed lines; the marks it leaves are as long as the gap")).changed() { p.join = if on { opkind::default(k, Setting::Join) } else { None }; changed = true; }
                            if let Some(v) = p.join.as_mut() {
                                let (lo, hi) = opkind::range(k, Setting::Join);
                                changed |= dl_r(ui, 48.0, v, lo, hi, "").changed();
                                ui.weak(crate::widgets::len_unit(ui));
                            }
                        });
            ui.add_space(4.0);
            let mut fill = p.hatch.is_some();
            rec(Setting::Hatch);
            if crate::widgets::check(ui, &mut fill, tr("Fill closed shapes with lines")).tip(tr("Draws parallel lines across every closed shape, as close together as the pen's line width unless you set it. A shape inside another is left empty")).changed() {
                            p.hatch = if fill { Some(patiocnc_core::model::Hatch::default()) } else { None };
                            changed = true;
                        }
            let pen_w = tools
                .iter()
                .find(|t| t.id == p.tool)
                .map(|t| t.dia)
                .unwrap_or(0.4);
            if let (true, Some(h)) = (opkind::shows(k, Setting::HatchLines, p), p.hatch.as_mut()) {
                rec(Setting::HatchLines);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = sp;
                    rlabel(ui, lw3, tr("Angle"));
                    let (lo, hi) = opkind::range(k, Setting::HatchAngle);
                    changed |= crate::widgets::num_kind(
                        ui,
                        [48.0, ui.spacing().interact_size.y],
                        &mut h.angle,
                        lo,
                        hi,
                        1.0,
                        2,
                        "",
                        crate::widgets::NumberKind::Angle,
                    )
                    .tip(tr("Direction of the lines: 0 runs along X, 90 along Y"))
                    .changed();
                    ui.weak(tr("degrees"));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw3, tr("Spacing"));
                                let mut v = h.gap.unwrap_or(pen_w);
                                let (lo, hi) = opkind::range(k, Setting::HatchGap);
                                if dl_r(ui, 48.0, &mut v, lo, hi, "").tip(tr("Distance between the lines. The pen's own line width makes them just touch; more leaves paper showing (a lighter shade)")).changed() { h.gap = Some(v); changed = true; }
                                ui.weak(crate::widgets::len_unit(ui));
                                if h.gap.is_some() && reset_button(ui, tr("Back to the pen's line width")) { h.gap = None; changed = true; }
                            });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    changed |= crate::widgets::check(ui, &mut h.cross, tr("Cross-hatch"))
                        .tip(tr(
                            "A second set of lines at right angles: darker and more even",
                        ))
                        .changed();
                    changed |= crate::widgets::check(ui, &mut h.outline, tr("Outline"))
                        .tip(tr("Also draw the edge of each shape"))
                        .changed();
                });
            }
            if crate::widgets::card_notes(ui) {
                ui.add_space(2.0);
            }
            if crate::widgets::card_notes(ui) {
                ui.weak(if p.hatch.is_some() { tr("Open lines are drawn as they are. The lines of the fill are joined into a zigzag.") } else { tr("Draws every outline once (an edge two shapes share too). Set Z0 on the surface of the paper.") });
            }
        }
        if opkind::shows(k, Setting::Tool2, p) {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = sp;
                // the same width as the Tool selector above, so the two dropdowns line up (the room for "Ramp in" is kept in both)
                let ramp_w = tw_of(ui, tr("Ramp in")) + 30.0;
                let tool_w = (ui.available_width() - l1 - ramp_w - 3.0 * sp - 8.0).max(100.0);
                rlabel(ui, l1, label_for(k, Setting::Tool2, "Flat"));
                rec(Setting::Tool2);
                let cur = p
                    .tool2
                    .as_ref()
                    .and_then(|id| tools.iter().find(|t| &t.id == id))
                    .map(|t| clean(&t.name))
                    .unwrap_or_else(|| tr("none").into());
                let cur = elide(ui, &cur, tool_w - 30.0);
                let (r2, pk2) = crate::toolpick::picker(
                    ui,
                    ("optool2", id),
                    tool_w,
                    cur,
                    p.tool2.as_deref(),
                    rack_tools,
                    job_tools,
                    tools,
                    |t| t.shape == "flat",
                );
                // (the follow-up, such as a V-carve's flat floor, comes from the core)
                match pk2 {
                    Some(crate::toolpick::Picked::Tool(t)) => {
                        p.tool2 = Some(t);
                        opkind::on_change(k, Setting::Tool2, p);
                        changed = true;
                    }
                    Some(crate::toolpick::Picked::Manage) => open_tools = true,
                    None => {}
                }
                if opkind::can_clear(k, Setting::Tool2)
                    && p.tool2.is_some()
                    && reset_button(ui, tr("No clearing tool: the V-bit cuts the floor too"))
                {
                    p.tool2 = None;
                    opkind::on_change(k, Setting::Tool2, p);
                    changed = true;
                }
                r2.tip(tip_of(k, Setting::Tool2));
                if opkind::shows(k, Setting::Ramp, p) {
                    let rest = ui.available_width() - ramp_w;
                    if rest > 0.0 {
                        ui.add_space(rest);
                    }
                    rec(Setting::Ramp);
                    changed |= crate::widgets::check(ui, &mut p.ramp, tr("Ramp in"))
                        .tip(tip_of(k, Setting::Ramp))
                        .changed();
                }
            });
            if opkind::shows(k, Setting::Fit, p) {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, l1, tr("Gap"));
                                rec(Setting::Fit);
                                let mut g = p.fit.unwrap_or(dflt(k, Setting::Fit));
                                let (lo, hi) = opkind::range(k, Setting::Fit);
                                if dl_w(ui, 54.0, &mut g, lo, hi, "") { p.fit = Some(g); changed = true; }
                                ui.weak(crate::widgets::len_unit(ui)).tip(tr("How much smaller the plug is than the pocket, sideways. 0 is a press fit; add a little for glue."));
                                if crate::widgets::card_notes(ui) {
                                    let hint = tr("smaller than the pocket, for glue");
                                    let shown = elide(ui, hint, (ui.available_width() - 8.0).max(30.0));
                                    let r = ui.weak(&shown);
                                    if shown != hint { r.on_hover_text(hint); }
                                }
                            });
            }
            if opkind::shows(k, Setting::Piece, p) {
                // the plug can be cut from a piece of its own (a second G-code file, its own work zero)
                ui.add_space(2.0);
                rec(Setting::Piece);
                let mut on = p.piece.is_some();
                if ui.horizontal(|ui| { ui.add_space(6.0); crate::widgets::check(ui, &mut on, tr("Cut from a separate piece")).tip(tr("The plug is cut from its own piece of stock, with its own G-code file and work zero. Use it when the plug is another wood than the pocket's.")).changed() }).inner {
                                piece_act = prev_id.map(|prev_id| (prev_id, id, if on { Some(patiocnc_core::model::PlugPiece { same: true, ..patiocnc_core::pieces::default_piece(main_stock) }) } else { None }));
                            }
                if let (true, Some(pc)) =
                    (opkind::shows(k, Setting::PieceStock, p), p.piece.as_mut())
                {
                    rec(Setting::PieceStock);
                    let mut moved = false;
                    ui.add_space(2.0);
                    egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                                    // the frame adds 12 px (its margins and outline) to the width set here
                                    ui.set_width(ui.available_width() - 12.0);
                                    ui.spacing_mut().item_spacing.x = sp;
                                    // two columns of label + field + unit that share the width; the left labels line up, and so do the right ones
                                    let (la, lb, mm) = (tw_of(ui, tr("Thickness")).max(tw_of(ui, tr("Position X"))).max(tw_of(ui, tr("Material"))).max(tw_of(ui, tr("XY zero"))), tw_of(ui, tr("Position Y")).max(tw_of(ui, tr("Height"))), tw_of(ui, crate::widgets::len_unit(ui)));
                                    let fw = ((ui.available_width() - la - lb - 2.0 * mm - 6.0 * sp) / 2.0).clamp(46.0, 110.0);
                                    // a length field is INCH_EXTRA_W wider in inches than asked (`len`): asked for that much less, the row stays as wide
                                    let fw = if crate::widgets::inches(ui) { fw - crate::widgets::INCH_EXTRA_W } else { fw };
                                    changed |= crate::widgets::check(ui, &mut pc.same, tr("Replaces the main stock")).tip(tr("The main stock is taken off the machine and this piece put in its place: same size and same work zero, so only Z may need setting again. Switch it off to give the piece its own size and zero.")).changed();
                                    ui.add_space(2.0);
                                    let same = pc.same;
                                    let mut col5_x = 0.0_f32;
                                    egui::Grid::new(("plug_piece", id)).num_columns(6).spacing([sp, 6.0]).min_col_width(0.0).show(ui, |ui| {
                                        if !same {
                                            rlabel(ui, la, tr("Width")); changed |= dl_w(ui, fw, &mut pc.w, 1.0, 10000.0, ""); ui.weak(crate::widgets::len_unit(ui));
                                            rlabel(ui, lb, tr("Height")); let r = ui.scope(|ui| dl_w(ui, fw, &mut pc.h, 1.0, 10000.0, "")); col5_x = r.response.rect.min.x; changed |= r.inner; ui.weak(crate::widgets::len_unit(ui)); ui.end_row();
                                        }
                                        rlabel(ui, la, tr("Thickness")); changed |= dl_w(ui, fw, &mut pc.t, 0.1, 1000.0, ""); ui.weak(crate::widgets::len_unit(ui)); ui.end_row();
                                        rlabel(ui, la, tr("Position X"));
                                        moved |= dl_w(ui, fw, &mut pc.x, -100000.0, 100000.0, ""); ui.weak(crate::widgets::len_unit(ui));
                                        rlabel(ui, lb, tr("Position Y")); moved |= dl_w(ui, fw, &mut pc.y, -100000.0, 100000.0, ""); ui.weak(crate::widgets::len_unit(ui)); ui.end_row();
                                    });
                                    if !same {
                                    ui.add_space(4.0);
                                    // the XY picker with the Z zero beside it, as in the Stock section; the Z labels end where the right-hand labels above end,
                                    // and the Z fields start where the right-hand fields above start
                                    ui.horizontal_top(|ui| {
                                        rlabel(ui, la, tr("XY zero"));
                                        changed |= xy_picker(ui, &mut pc.zr);
                                        let gap = col5_x - sp - lb - ui.next_widget_position().x;
                                        ui.add_space(gap.max(6.0));
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 6.0;
                                            rlabel(ui, lb, tr("Z zero"));
                                            if pc.zm != "top" { rlabel(ui, lb, "Z0"); }
                                        });
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 6.0;
                                            let (c, _) = combo_w2(ui, fw + 10.0, &format!("plug_zm{id}"), &mut pc.zm, PIECE_ZMODES, "", tr("Where Z0 is measured from on this piece: its top surface, or a height above its bottom"));
                                            changed |= c;
                                            if pc.zm != "top" { ui.horizontal(|ui| { changed |= dl_w(ui, fw, &mut pc.zh, 0.0, 1000.0, ""); ui.weak(crate::widgets::len_unit(ui)); }); }
                                        });
                                    });
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        rlabel(ui, la, tr("Material"));
                                        if !MATERIALS.iter().any(|(k, _)| *k == pc.mat) { pc.mat = "wood".into(); }
                                        let mat_w = crate::widgets::combo_fit(ui, &MATERIALS.iter().map(|(_, l)| *l).collect::<Vec<_>>()) + 10.0;
                                        let (c, _) = combo_w2(ui, mat_w, &format!("plug_mat{id}"), &mut pc.mat, MATERIALS, "", tr("How the piece looks in the drawing and the 3D preview"));
                                        changed |= c;
                                    });
                                });
                    if moved {
                        piece_act = prev_id.map(|prev_id| (prev_id, id, Some(pc.clone())));
                    }
                }
            }
        }
        // depth, per-operation pass depth (no override = the tool's own value) and the resulting pass count
        if opkind::shows(k, Setting::PassDepth, p) {
            let inlay = k.pass_from_tool2();
            // an inlay clears and cuts out with its second tool, so the pass depth is that tool's
            let tool_pd = if inlay {
                p.tool2
                    .as_deref()
                    .and_then(|id| tool_pd_of(tools, id))
                    .or_else(|| tool_pd_of(tools, &p.tool))
            } else {
                tool_pd_of(tools, &p.tool)
            };
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = sp;
                // the row fills the panel: both fields share what the fixed parts leave over
                let (w_mm, w_pass, w_cnt, w_rst) = (
                    tw_of(ui, crate::widgets::len_unit(ui)),
                    tw_of(ui, tr("Pass")),
                    tw_of(ui, tr("00 passes")),
                    28.0,
                );
                // short fields; whatever width is left is shared out as gaps between the three groups
                // as wide as the fields can usefully be (in inches: a value like 12.3456 at full size)
                // (in mm room for a value like 17.55 at full size: a narrower field shrinks the text of a decimal until it is hard to read)
                let fw0: f32 = if crate::widgets::inches(ui) {
                    64.0
                } else {
                    58.0
                };
                // in a language with longer words the fields give way a little, rather than the row pushing the card wider than the panel
                let mut rest = l1 + w_pass + 2.0 * w_mm + w_cnt + w_rst + 7.0 * sp;
                let mut sp = sp;
                if rest + 2.0 * 30.0 + 8.0 > (ui.available_width() - 16.0) {
                    sp = 4.0;
                    ui.spacing_mut().item_spacing.x = sp;
                    rest = l1 + w_pass + 2.0 * w_mm + w_cnt + w_rst + 7.0 * sp;
                }
                // a length field is INCH_EXTRA_W wider in inches than asked (`len`): every width below is what is asked, and the sums
                // count the extra
                let ex = if crate::widgets::inches(ui) {
                    crate::widgets::INCH_EXTRA_W
                } else {
                    0.0
                };
                let fw = (fw0 - ex)
                    .min((((ui.available_width() - 8.0) - rest - 2.0 * ex - 8.0) / 2.0).max(26.0));
                // in inches the values are longer: where the row has the room (short words), the two fields share all of it, up to
                // what a value like 12.3456 needs
                let avail = ui.available_width();
                let room =
                    |rest: f32| (((avail - 8.0) - rest - 2.0 * ex - 8.0) / 2.0).min(64.0 - ex);
                let mut grow = room(rest);
                // not enough with the usual gaps: closer items give the fields the rest
                if ex > 0.0 && sp >= 8.0 && grow < 64.0 - ex {
                    let rest5 = l1 + w_pass + 2.0 * w_mm + w_cnt + w_rst + 7.0 * 5.0;
                    // (with a scroll bar beside the cards the row is a little shorter: closer items help even when they do not reach full size)
                    if room(rest5) > grow {
                        sp = 5.0;
                        ui.spacing_mut().item_spacing.x = sp;
                        rest = rest5;
                        grow = room(rest);
                    }
                }
                let fw = if ex > 0.0 { fw.max(grow) } else { fw };
                let fixed = rest + 2.0 * (fw + ex);
                let gap = (((ui.available_width() - 8.0) - fixed) / 2.0).max(4.0);
                rlabel(ui, l1, tr("Depth"));
                rec(Setting::Depth);
                if sp < 8.0 {
                    ui.add_space(4.0);
                }
                let (lo, hi) = opkind::range(k, Setting::Depth);
                changed |= dl_w(ui, fw, &mut p.depth, lo, hi, "");
                ui.weak(crate::widgets::len_unit(ui));
                ui.add_space(gap);
                let pass_tip = tip_of(k, Setting::PassDepth);
                ui.label(label_for(k, Setting::PassDepth, "Pass"))
                    .tip(pass_tip);
                rec(Setting::PassDepth);
                let mut v = p
                    .pass_depth
                    .or(tool_pd)
                    .unwrap_or(dflt(k, Setting::PassDepth));
                let (lo, hi) = opkind::range(k, Setting::PassDepth);
                if dl_r(ui, fw, &mut v, lo, hi, "").tip(pass_tip).changed() {
                    p.pass_depth = if tool_pd.is_some_and(|t| (t - v).abs() < 1e-9) {
                        None
                    } else {
                        Some(v)
                    };
                    changed = true;
                }
                ui.weak(crate::widgets::len_unit(ui));
                ui.add_space(gap - sp.min(gap));
                ui.allocate_ui_with_layout(
                    egui::vec2(w_rst, ui.spacing().interact_size.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if p.pass_depth.is_some()
                            && reset_button(ui, tr("Use the tool's pass depth"))
                        {
                            p.pass_depth = None;
                            changed = true;
                        }
                    },
                );
                let pd = p
                    .pass_depth
                    .or(tool_pd)
                    .unwrap_or(dflt(k, Setting::PassDepth))
                    .max(0.001);
                let n = ((p.depth / pd) - 1e-9).ceil().max(1.0) as usize;
                ui.allocate_ui_with_layout(
                    egui::vec2(w_cnt, ui.spacing().interact_size.y),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match k.pass_count() {
                        Some(PassCount::Pecks) => {
                            ui.weak(tr_n(n as u64, "{n} peck", "{n} pecks"));
                        }
                        Some(PassCount::Passes) => {
                            ui.weak(tr_n(n as u64, "{n} pass", "{n} passes"));
                        }
                        None => {}
                    },
                );
            });
        }
        if opkind::shows(k, Setting::BoreAngle, p) {
            changed |= bore::angle_row(ui, p, l1, sp);
        }
    }
    if opkind::shows(k, Setting::Flat, p) {
        // the flat floor: the V-bit carves the sloped edges down to this depth, the flat end mill clears the floor inside
        ui.add_space(4.0);
        ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = sp;
                        rlabel(ui, l1, tr("Flat depth")).tip(tr("How deep the flat floor is. Below it nothing is cut; the V-bit's edges slope down to it"));
                        rec(Setting::Flat);
                        let mut v = p.flat.unwrap_or(p.depth).min(p.depth);
                        let (lo, hi) = opkind::range(k, Setting::Flat);
                        let r = dl_w(ui, if crate::widgets::inches(ui) { 56.0 } else { 42.0 }, &mut v, lo, hi, "");
                        if r { p.flat = Some(v); changed = true; }
                        ui.weak(crate::widgets::len_unit(ui));
                        if p.flat.is_some() && reset_button(ui, tr("Back to the full depth")) { p.flat = None; changed = true; }
                    });
        // on a line of its own, so it wraps instead of running out of the card
        if p.tool2.is_none() && p.flat.is_some() {
            ui.weak(tr(
                "No flat end mill is chosen under \"Clear with\": the V-bit cuts the floor too.",
            ));
        } else if p.tool2.is_some() && p.flat.is_none() {
            ui.weak(tr("Set a flat depth to use the clearing tool."));
        }
    }
    let clearing_tool = opkind::clearing_tool(p, tools);
    if let (true, Some(tool)) = (
        opkind::visible(k, Setting::FlatPass, p, tools),
        clearing_tool,
    ) {
        let tip = tr("Maximum depth per pass for the flat end mill. By default it uses the tool’s limit and any lower V-bit pass override.");
        let mut pass = p.vcarve_clear_pass(tool);
        ui.horizontal(|ui| {
            let label = tr("Clearing pass");
            rlabel(ui, l1.max(tw_of(ui, label)), label).tip(tip);
            rec(Setting::FlatPass);
            let (lo, hi) = opkind::range(k, Setting::FlatPass);
            if dl_r(ui, 58.0, &mut pass, tool.pd.min(lo), hi.min(tool.pd), "")
                .tip(tip)
                .changed()
            {
                p.flat_pass = Some(pass);
                changed = true;
            }
            ui.weak(crate::widgets::len_unit(ui));
            if p.flat_pass.is_some() && reset_button(ui, tr("Use the default clearing pass depth"))
            {
                p.flat_pass = None;
                changed = true;
            }
        });
    }
    if p.depth > stock_t + 1e-6 && !k.is_pen() {
        ui.add_space(2.0);
        let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
        crate::checkui::warn_line(ui, col, &tr_f("Depth is more than the stock thickness ({t} mm): the cutter would go through into the spoilboard.", &[("t", &stock_t)]));
    }
    if opkind::shows(k, Setting::FluteProfile, p) {
        ui.add_space(4.0);
        rec(Setting::FluteProfile);
        let pass = p
            .pass_depth
            .or_else(|| tool_pd_of(tools, &p.tool))
            .unwrap_or(dflt(k, Setting::PassDepth));
        changed |= crate::panels::flutecard::profile(ui, id, p, flute_len, pass, l1, sp);
    }
    ui.add_space(2.0);
    if opkind::shows(k, Setting::Tabs, p) {
        rec(Setting::Tabs);
        changed |= ui
            .horizontal(|ui| {
                ui.add_space(6.0);
                crate::widgets::check(ui, &mut p.tabs, tr("Holding tabs")).changed()
            })
            .inner;
        if opkind::shows(k, Setting::TabLayout, p) {
            rec(Setting::TabLayout);
            ui.indent(("tab_opts", id), |ui| {
                        let manual = p.tab_pts.is_some();
                        ui.horizontal(|ui| {
                            ui.label(tr("Placement")).tip(tr("Automatic spaces the tabs evenly; manual lets you put each one where you want it"));
                            let (c, _) = crate::zoomcard::seg2(ui, [tr("Automatic"), tr("Manual")], ["", tr("Starts from the evenly spaced tabs, which you can then move, add or remove")], manual as usize);
                            if c == Some(0) && manual {
                                p.tab_pts = None;
                                part_tabs_act = Some((id, None));
                                if *tab_edit == Some(id) { *tab_edit = None; }
                                changed = true;
                            }
                            if c == Some(1) && !manual {
                                let n = p.tab_n.unwrap_or(dflt(k, Setting::TabCount)).round().max(1.0) as usize;
                                p.tab_pts = Some(shapes::auto_tabs(loops, id, n));
                                // the Parts' shapes start from evenly spaced tabs too, held by the Part for every instance
                                part_tabs_act = Some((id, Some(n)));
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            let (mut n, mut w, mut h) = (p.tab_n.unwrap_or(dflt(k, Setting::TabCount)), p.tab_w.unwrap_or(dflt(k, Setting::TabWidth)), p.tab_h.unwrap_or(dflt(k, Setting::TabHeight)));
                            let (n_lo, n_hi) = opkind::range(k, Setting::TabCount);
                            // short fields; the spare width is shared out as gaps between the groups
                            let sp = 5.0;
                            ui.spacing_mut().item_spacing.x = sp;
                            // what the fields are asked for; in inches a length field is INCH_EXTRA_W wider (`len`), counted in `fixed`
                            let ex = if crate::widgets::inches(ui) { crate::widgets::INCH_EXTRA_W } else { 0.0 };
                            let fw = if crate::widgets::inches(ui) { 56.0 - ex } else { 42.0 };
                            let groups = if manual { 2.0 } else { 3.0 };
                            let labels = tw_of(ui, tr("Width")) + tw_of(ui, tr("Height")) + if manual { 0.0 } else { tw_of(ui, tr("Count")) };
                            let fixed = labels + (groups - if manual { 0.0 } else { 1.0 }) * fw + 30.0 * if manual { 0.0 } else { 1.0 } + 17.0 * if manual { 0.0 } else { 1.0 } + 2.0 * tw_of(ui, crate::widgets::len_unit(ui)) + (3.0 * groups + 0.0) * sp + 2.0 * ex;
                            // with all three fields the spare width is spread between them; with two they sit together
                            // in a language with longer words the two fields give way a little, rather than the row running past the card
                            let over = fixed - ui.available_width();
                            let (fw, fixed) = if over > 0.0 { let dd = ((over + 2.0) / 2.0).min(fw - 24.0).max(0.0); (fw - dd, fixed - 2.0 * dd) } else { (fw, fixed) };
                            let gap = if manual { 24.0 } else { ((ui.available_width() - fixed) / (groups - 1.0)).max(4.0) };
                            if !manual {
                                ui.label(tr("Count")).tip(tr("Number of holding tabs, spread evenly along the outline"));
                                if dv_w(ui, 30.0, &mut n, n_lo, n_hi, "") { p.tab_n = Some(n.round()); changed = true; }
                                ui.spacing_mut().item_spacing.x = 1.0;
                                if spin_arrows(ui, &mut n, n_lo, n_hi) { p.tab_n = Some(n.round()); changed = true; }
                                ui.spacing_mut().item_spacing.x = sp;
                                ui.add_space(gap);
                            }
                            let wl = ui.label(tr("Width")).tip(tr("Length of each tab along the outline"));
                            let (lo, hi) = opkind::range(k, Setting::TabWidth);
                            let wr = dl_r(ui, fw, &mut w, lo, hi, "");
                            if wr.changed() { p.tab_w = Some(w); changed = true; }
                            ui.weak(crate::widgets::len_unit(ui));
                            ui.add_space(gap);
                            let hl = ui.label(tr("Height")).tip(tr("How tall each tab is, measured up from the bottom of the cut"));
                            let (lo, hi) = opkind::range(k, Setting::TabHeight);
                            let hr = dl_r(ui, fw, &mut h, lo, hi, "");
                            if hr.changed() { p.tab_h = Some(h); changed = true; }
                            // the helical entry's Circle and Angle sit below as a grid with Width and Height: the right edges of the labels, the left
                            // edges and the widths of the fields
                            ui.data_mut(|x| x.insert_temp(egui::Id::unique(("tab_columns", id)), [(wl.rect.max.x, wr.rect.min.x, wr.rect.width()), (hl.rect.max.x, hr.rect.min.x, hr.rect.width())]));
                            ui.weak(crate::widgets::len_unit(ui));
                        });
                        if let Some(tp) = p.tab_pts.as_mut() {
                            ui.horizontal(|ui| {
                                let editing = *tab_edit == Some(id);
                                let (label, tip) = if editing { (tr("Done"), tr("Stop placing tabs (Esc)")) } else { (tr("Place tabs"), tr("Click on the outline in the drawing to add tabs; drag to move them, right-click to remove")) };
                                if icon_text_button(ui, if editing { Icon::Check } else { Icon::Add }, label, tip, None).clicked() {
                                    *tab_edit = if editing { None } else { Some(id) };
                                    out.set_active_op = Some(id);
                                }
                                ui.weak(tr_n((tp.len() + held_tabs) as u64, "{n} tab", "{n} tabs"));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.add_space(6.0);
                                    if (!tp.is_empty() || held_tabs > 0) && ui.button(tr("Clear")).tip(tr("Remove all tabs of this operation")).clicked() { tp.clear(); part_tabs_act = Some((id, None)); changed = true; }
                                });
                            });
                        }
                      });
        }
    }
    out.changed = changed;
    out.open_tools = open_tools;
    advanced::show_advanced(ui, id, p, layout, &tw_of, ctx, &mut out);
    changed = out.changed;
    open_tools = out.open_tools;
    ui.add_space(4.0);
    if k.is_pen() {
        if let Some(t0) = tools.iter().find(|t| t.id == p.tool) {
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
    } else if let Some(t0) = tools.iter().find(|t| t.id == p.tool) {
        // what the machine will really run (its limits applied, after this operation's own values), with a warning when that differs
        let asked = match &p.custom {
            Some(cf) if opkind::shows(k, Setting::Custom, p) => cf.apply(t0),
            _ => t0.clone(),
        };
        let (t, warn) = match &machine_now {
            Some(m) => (m.hold(&asked), m.hold_text(&asked)),
            None => (asked.clone(), String::new()),
        };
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
        if !warn.is_empty() {
            let col = crate::msg::colour(crate::app::Level::Warning, ui.visuals().dark_mode);
            crate::checkui::warn_line(ui, col, &tr_f("Held to the machine's limits: {warn}.", &[("warn", &warn)]))
                            .tip(tr("The G-code uses the limited values. Change the limits in File → Machines, or the tool's values in the tool library."));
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
