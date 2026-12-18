//! The main rows of an operation card on the shared form rows ([`crate::fields::row`]): the type and cut direction, the
//! tools, the pen's rows, the second tool and the plug's piece, depth and pass, the flat floor and the holding tabs. Each group
//! is a [`Section`]; the sections of a card share a label column at least `lmin` wide, so their controls line up.
//!
//! Every row still records itself (`rec`, `rec_off`) for the card-row tests, and the values keep their meaning: an override
//! that is taken off goes back to `None`, and the core's follow-ups (`opkind::on_change`) run as before.

use eframe::egui::{self, Response, Ui};
use patiocnc_core::i18n::{tr, tr_dyn, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, PlugPiece, Tool};
use patiocnc_core::opkind::{self, OpKind, PassCount, Setting};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldValue};

use crate::fields::number;
use crate::fields::row::{seg_width, Reset, Section, GAP};
use crate::panels::{clean, label_of, tool_pd_of, xy_picker, MATERIALS, PIECE_ZMODES};
use crate::toolpick::Picked;
use crate::widgets::{self, len_unit, Tip};

use super::super::{dflt, label_for, rec, rec_off, tip_of};
use super::CardCtx;

mod pen;
mod plug;
mod tabs;
pub(super) use pen::pen_rows;
pub(super) use plug::second_tool_rows;
#[cfg(test)]
pub(super) use tabs::tab_columns;
pub(super) use tabs::tab_rows;

fn scale(ui: &Ui) -> f32 {
    crate::theme::text_scale(ui.ctx())
}

/// A section of the card of operation `id`: its labels share a column with the card's other sections, at least `lmin` wide,
/// and all of them put their labels above their controls when one has to.
fn card_section<'a>(salt: &'static str, id: OperationId, lmin: f32) -> Section<'a> {
    Section::new((salt, id))
        .label_min(lmin)
        .group(egui::Id::unique(("card_rows", id)))
}

/// A response that says `changed` when `ch`.
fn changed_if(mut r: Response, ch: bool) -> Response {
    if ch {
        r.mark_changed();
    }
    r
}

/// A drop-down of `opts` (key, label to translate) `w` wide; `changed()` when another was chosen.
fn combo(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    cur: &mut String,
    opts: &[(&str, &str)],
) -> Response {
    let mut ch = false;
    let text = label_of(opts, cur);
    let r = egui::ComboBox::from_id_salt(id)
        .width(w)
        .selected_text(widgets::combo_elide(ui, &text, w))
        .show_ui(ui, |ui| {
            for (k, l) in opts {
                if ui.selectable_label(cur == k, tr_dyn(l)).clicked() && cur != k {
                    *cur = k.to_string();
                    ch = true;
                }
            }
        })
        .response;
    changed_if(r, ch)
}

/// The width of a drop-down of `opts`.
fn combo_width(ui: &Ui, opts: &[(&str, &str)]) -> f32 {
    let labels: Vec<String> = opts.iter().map(|(_, l)| tr_dyn(l)).collect();
    widgets::combo_fit(ui, &labels.iter().map(String::as_str).collect::<Vec<_>>())
}

/// How wide a tool picker is: its longest name, within limits that grow with the text; a longer name is cut short.
fn picker_width(ui: &Ui, tools: &[Tool]) -> f32 {
    let names: Vec<String> = tools.iter().map(|t| clean(&t.name)).collect();
    let s = scale(ui);
    widgets::combo_fit(ui, &names.iter().map(String::as_str).collect::<Vec<_>>())
        .clamp(140.0 * s, 220.0 * s)
        .min(ui.available_width())
}

/// The name a picker shows for tool `id`, or `none`.
fn tool_name(tools: &[Tool], id: Option<&str>, none: &str) -> String {
    id.and_then(|id| tools.iter().find(|t| t.id == id))
        .map(|t| clean(&t.name))
        .unwrap_or_else(|| none.to_string())
}

/// A tool picker of the card, `w` wide; what was picked goes to `out`.
#[allow(clippy::too_many_arguments)]
fn picker<'a>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    w: f32,
    shown: &str,
    cur: Option<&str>,
    ctx: &CardCtx<'a>,
    only: impl Fn(&Tool) -> bool,
    out: &mut Option<Picked>,
) -> Response {
    let short = widgets::combo_elide(ui, shown, w);
    let cut = short != shown;
    let (r, pk) = crate::toolpick::picker(
        ui,
        id,
        w,
        short,
        cur,
        ctx.rack_tools,
        ctx.job_tools,
        ctx.tools,
        only,
    );
    *out = pk;
    // a name cut short is readable in full on hover and while the picker has keyboard focus
    if cut {
        crate::fields::full_text(ui, r, shown)
    } else {
        r
    }
}

/// Type and cut direction. Returns whether either changed.
pub(super) fn type_rows(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let choices: Vec<(&str, &str)> = p
        .kind
        .choices()
        .iter()
        .map(|k| (k.as_str(), k.type_key()))
        .collect();
    let mut kind_s = p.kind.as_str().to_string();
    let type_w = combo_width(ui, &choices);
    let dir_kind = Setting::Dir.field_kind(p.kind).unwrap_or(FieldKind::Bool);
    let mut dir = match dir_kind {
        FieldKind::Choice(opts) => FieldValue::Choice(
            opts.iter()
                .find(|o| o.key == p.dir)
                .map_or("climb", |o| o.key),
        ),
        _ => FieldValue::Choice("climb"),
    };
    let dir_off = opkind::why_off(p.kind, Setting::Dir, p);
    rec_off(Setting::Dir, dir_off.is_none());
    let fctx = FieldContext { tools: &[] };
    let type_tip = if p.kind.is_profile() {
        tr("Profile: cut outside, inside or on the line")
    } else {
        tr("Operation type")
    };
    let out = card_section("op_type", id, lmin)
        .custom("kind", tr("Type"), type_w, |ui, w| {
            combo(ui, ("kind", id), w, &mut kind_s, &choices)
        })
        .tip(type_tip)
        .value("dir", tr("Cut"), dir_kind, &mut dir, &fctx)
        .tip(tr("Cut direction: climb or conventional"))
        .off(dir_off.map(tr))
        .show(ui);
    if out.changed("kind") {
        if let Some(k) = OpKind::parse(&kind_s) {
            p.kind = k;
        }
    }
    if out.changed("dir") {
        if let FieldValue::Choice(c) = dir {
            p.dir = c.to_string();
        }
    }
    out.changed
}

/// Tool, Ramp in, the rest-machining tool, corner relief and the finishing pass.
pub(super) fn tool_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
    open_tools: &mut bool,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let pw = picker_width(ui, tools);
    // an inlay ramps with its flat end mill, so its check box is with that tool
    let has_ramp = opkind::shows(k, Setting::Ramp, p) && !opkind::shows(k, Setting::Tool2, p);
    let ramp_off = opkind::why_off(k, Setting::Ramp, p);
    let main_dia = tools
        .iter()
        .find(|t| t.id == p.tool)
        .filter(|t| t.shape == "flat")
        .map(|t| t.dia);
    let rest_dia = main_dia.filter(|_| opkind::visible(k, Setting::Rest, p, tools));
    let has_corners = opkind::shows(k, Setting::Corners, p);
    let has_leave = opkind::visible(k, Setting::WallLeave, p, tools);
    let has_fpass = has_leave && opkind::visible(k, Setting::FinishPass, p, tools);
    rec(Setting::Tool);
    let tool_shown = tool_name(tools, Some(&p.tool), tr("none"));
    let rest_shown = tool_name(tools, p.rest.as_deref(), tr("leave as they are"));
    let (mut pk_tool, mut pk_rest) = (None, None);
    let mut corner = match p.corners.as_deref() {
        Some("dogbone") => 1,
        Some("tbone") => 2,
        _ => 0,
    };
    let corner_names = [tr("Round"), tr("Dogbone"), tr("T-bone")];
    let mut leave_on = p.w_leave.is_some();
    let mut leave = p.w_leave.unwrap_or_default();
    let fp_names = [
        tr("Automatic depth"),
        tr("Full depth at once"),
        tr("In steps of"),
    ];
    let fp_cur = match p.f_pass {
        None => 0,
        Some(v) if v <= 1e-6 => 1,
        Some(_) => 2,
    };
    let mut fp_pick = fp_cur;
    let mut fp_step = p.f_pass.unwrap_or_default();
    let (tool, rest) = (p.tool.clone(), p.rest.clone());
    let md = rest_dia.unwrap_or_default();
    let mut s = card_section("op_tools", id, lmin).custom("tool", tr("Tool"), pw, |ui, w| {
        picker(
            ui,
            ("optool", id),
            w,
            &tool_shown,
            Some(tool.as_str()),
            ctx,
            |t| k.tool_fits(t),
            &mut pk_tool,
        )
    });
    if has_ramp {
        rec_off(Setting::Ramp, ramp_off.is_none());
        s = s
            .check("ramp", tr("Ramp in"), &mut p.ramp)
            .tip(tip_of(k, Setting::Ramp))
            .off(ramp_off.map(tr));
    }
    if rest_dia.is_some() {
        // rest machining: a smaller flat cutter that clears the corners and narrow parts the main one could not reach
        rec(Setting::Rest);
        s = s
            .custom("rest", tr("Corners"), pw, |ui, w| {
                picker(ui, ("optoolrest", id), w, &rest_shown, rest.as_deref(), ctx, |t| t.shape == "flat" && t.dia < md - 1e-9, &mut pk_rest)
            })
            .tip(tr("A smaller flat end mill that clears the corners and narrow parts the tool above cannot reach, after it has cut the pocket (rest machining)"))
            .reset(Reset::Clear)
            .overridden(rest.is_some())
            .reset_tip(tr("Leave the corners as the main tool cuts them"));
    }
    if has_corners {
        // corner relief: round (default), dogbone (along the bisector), or T-bone (into the longer wall)
        rec(Setting::Corners);
        let w = seg_width(ui, &corner_names);
        s = s.custom("corners", if rest_dia.is_some() { "" } else { tr("Corners") }, w, |ui, _| {
            let (c, r) = crate::zoomcard::seg3(
                ui,
                corner_names,
                [
                    tr("Leave inside corners rounded to the cutter's radius"),
                    tr("Cut a small relief along the diagonal into each inside corner so a square part fits"),
                    tr("Cut a small relief straight into the longer wall at each inside corner, leaving the shorter wall untouched"),
                ],
                corner,
            );
            let ch = c.is_some_and(|i| i != corner);
            if let Some(i) = c {
                corner = i;
            }
            changed_if(r, ch)
        });
        if rest_dia.is_none() {
            s = s.tip(tr("Inside corners: round (default), dogbone or T-bone relief so a square part fits without changing the drawing"));
        }
    }
    if has_leave {
        // stock to leave on the walls in the depth passes, cut to size in a last pass
        rec(Setting::WallLeave);
        s = s
            .check("w_leave", tr("Finishing pass"), &mut leave_on)
            .tip(tr("Cut the walls 0.2 mm oversize in the depth passes, then to size in one last pass: cleaner walls and a more accurate size, especially in hard materials"));
        if p.w_leave.is_some() {
            s = s.setting(k, Setting::WallLeave, tr("Leave"), &mut leave);
        }
    }
    if has_fpass {
        // how deep each step of the finishing pass goes: it only takes the thin layer left on the walls, so it can go deeper
        rec(Setting::FinishPass);
        let w = widgets::combo_fit(ui, &fp_names);
        s = s
            .custom("f_pass", tr("Steps"), w, |ui, w| {
                let r = egui::ComboBox::from_id_salt(("fpass", id))
                    .width(w)
                    .selected_text(fp_names[fp_pick])
                    .show_ui(ui, |ui| {
                        for (i, n) in fp_names.iter().enumerate() {
                            ui.selectable_value(&mut fp_pick, i, *n);
                        }
                    })
                    .response;
                changed_if(r, fp_pick != fp_cur)
            })
            .tip(tr("How deep each step of the finishing pass goes. It only takes the thin layer the depth passes left on the walls, so it can go much deeper than they did and save time. Automatic: the whole depth at once when the tool's cut length is set and reaches it, otherwise at the depths of the passes before it. Never deeper than the tool's cut length when that is set"));
        if fp_cur == 2 {
            s = s
                .setting(k, Setting::FinishPass, tr("Pass depth"), &mut fp_step)
                .beside();
        }
    }
    let out = s.show(ui);
    let row = |key: &str| out.rows.iter().find(|r| r.key == egui::Id::unique(key));
    let mut changed = out.changed;
    match pk_tool {
        Some(Picked::Tool(t)) => {
            p.tool = t;
            changed = true;
        }
        Some(Picked::Manage) => *open_tools = true,
        None => {}
    }
    match pk_rest {
        Some(Picked::Tool(t)) => {
            p.rest = Some(t);
            changed = true;
        }
        Some(Picked::Manage) => *open_tools = true,
        None => {}
    }
    if row("rest").is_some_and(|r| r.reset) {
        p.rest = None;
    }
    if row("corners").is_some_and(|r| r.changed) {
        let next = match corner {
            1 => Some("dogbone".to_string()),
            2 => Some("tbone".to_string()),
            _ => None,
        };
        p.corners = next;
    }
    if row("w_leave").is_some_and(|r| r.changed) {
        p.w_leave = if leave_on {
            opkind::default(k, Setting::WallLeave)
        } else {
            None
        };
    } else if row(&Setting::WallLeave.name()).is_some_and(|r| r.changed) {
        p.w_leave = Some(leave);
    }
    if row("f_pass").is_some_and(|r| r.changed) {
        p.f_pass = match fp_pick {
            0 => None,
            1 => Some(0.0),
            _ => Some(opkind::default_finish_step(p, tool_pd_of(tools, &p.tool))),
        };
    } else if row(&Setting::FinishPass.name()).is_some_and(|r| r.changed) {
        p.f_pass = Some(fp_step);
    }
    changed
}

/// Depth, the pass depth (no override: the tool's own) and the pass count.
pub(super) fn depth_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    // an inlay clears and cuts out with its second tool, so the pass depth is that tool's
    let tool_pd = if k.pass_from_tool2() {
        p.tool2
            .as_deref()
            .and_then(|t| tool_pd_of(tools, t))
            .or_else(|| tool_pd_of(tools, &p.tool))
    } else {
        tool_pd_of(tools, &p.tool)
    };
    let back = tool_pd.unwrap_or(dflt(k, Setting::PassDepth));
    let mut pass = p.pass_depth.unwrap_or(back);
    let set = p.pass_depth.is_some();
    rec(Setting::Depth);
    rec(Setting::PassDepth);
    let pass_tip = tip_of(k, Setting::PassDepth);
    let out = card_section("op_depth", id, lmin)
        .setting(k, Setting::Depth, tr("Depth"), &mut p.depth)
        .setting(
            k,
            Setting::PassDepth,
            label_for(k, Setting::PassDepth, "Pass"),
            &mut pass,
        )
        .tip(pass_tip)
        .reset(back)
        .overridden(set)
        .reset_tip(tr("Use the tool's pass depth"))
        .beside()
        .show(ui);
    let pass_key = Setting::PassDepth.name();
    if out.reset(&pass_key) {
        p.pass_depth = None;
    } else if out.changed(&pass_key) {
        p.pass_depth = if tool_pd.is_some_and(|t| (t - pass).abs() < 1e-9) {
            None
        } else {
            Some(pass)
        };
    }
    let pd = p
        .pass_depth
        .or(tool_pd)
        .unwrap_or(dflt(k, Setting::PassDepth))
        .max(0.001);
    let n = ((p.depth / pd) - 1e-9).ceil().max(1.0) as u64;
    match k.pass_count() {
        Some(PassCount::Pecks) => {
            ui.weak(tr_n(n, "{n} peck", "{n} pecks"));
        }
        Some(PassCount::Passes) => {
            ui.weak(tr_n(n, "{n} pass", "{n} passes"));
        }
        None => {}
    }
    out.changed
}

/// A V-carve's flat floor and the depth of its clearing passes.
pub(super) fn flat_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    let has_flat = opkind::shows(k, Setting::Flat, p);
    let clearing =
        opkind::clearing_tool(p, tools).filter(|_| opkind::visible(k, Setting::FlatPass, p, tools));
    if !has_flat && clearing.is_none() {
        return false;
    }
    let mut flat = p.flat.unwrap_or(p.depth).min(p.depth);
    let flat_set = p.flat.is_some();
    let mut pass = clearing.map_or(0.0, |t| p.vcarve_clear_pass(t));
    let pass_set = p.flat_pass.is_some();
    let pass_back = clearing.map_or(0.0, |t| {
        OpParams {
            flat_pass: None,
            ..p.clone()
        }
        .vcarve_clear_pass(t)
    });
    let pass_tip = tr("Maximum depth per pass for the flat end mill. By default it uses the tool’s limit and any lower V-bit pass override.");
    let mut s = card_section("op_flat", id, lmin);
    if has_flat {
        // the flat floor: the V-bit carves the sloped edges down to this depth, the flat end mill clears the floor inside
        rec(Setting::Flat);
        s = s
            .setting(k, Setting::Flat, tr("Flat depth"), &mut flat)
            .tip(tr("How deep the flat floor is. Below it nothing is cut; the V-bit's edges slope down to it"))
            .reset(p.depth)
            .overridden(flat_set)
            .reset_tip(tr("Back to the full depth"));
    }
    if let Some(tool) = clearing {
        rec(Setting::FlatPass);
        let (lo, hi) = opkind::range(k, Setting::FlatPass);
        let kind = FieldKind::Length {
            min: tool.pd.min(lo),
            max: hi.min(tool.pd),
            speed: 0.25,
            decimals: 2,
        };
        s = s
            .number("flat_pass", tr("Clearing pass"), kind, &mut pass)
            .tip(pass_tip)
            .reset(pass_back)
            .overridden(pass_set)
            .reset_tip(tr("Use the default clearing pass depth"));
    }
    let out = s.show(ui);
    let mut rows = out.rows.iter();
    if has_flat {
        if let Some(r) = rows.next() {
            if r.reset {
                p.flat = None;
            } else if r.changed {
                p.flat = Some(flat);
            }
        }
        // on a line of its own, so it wraps instead of running out of the card
        if p.tool2.is_none() && p.flat.is_some() {
            ui.weak(tr(
                "No flat end mill is chosen under \"Clear with\": the V-bit cuts the floor too.",
            ));
        } else if p.tool2.is_some() && p.flat.is_none() {
            ui.weak(tr("Set a flat depth to use the clearing tool."));
        }
    }
    if let Some(r) = rows.next() {
        if r.reset {
            p.flat_pass = None;
        } else if r.changed {
            p.flat_pass = Some(pass);
        }
    }
    out.changed
}
