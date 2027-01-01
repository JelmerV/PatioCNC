//! The main rows of an operation card on the shared form rows ([`crate::fields::row`]): the type and cut direction, the
//! tools, the pen's rows, the second tool and the plug's sheet, depth and pass, the flat floor and the holding tabs. Each group
//! is a [`Section`]; the sections of a card share a label column at least `lmin` wide, so their controls line up.
//!
//! Every row still records itself (`rec`, `rec_off`) for the card-row tests, and the values keep their meaning: an override
//! that is taken off goes back to `None`, and the core's follow-ups (`opkind::on_change`) run as before.

use eframe::egui::{self, Response, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Stock, Tool};
use patiocnc_core::opkind::{self, OpKind, PassCount, Setting};
use patiocnc_core::settings::{FieldContext, FieldKind, FieldValue};
use patiocnc_core::sheets::PlugPlace;

use crate::fields::number;
use crate::fields::row::{Reset, Section, GAP};
use crate::fields::{combo, combo_width};
use crate::panels::{clean, tool_pd_of, xy_picker, MATERIALS, SHEET_ZMODES};
use crate::toolpick::Picked;
use crate::widgets::{self, len_unit, Tip};

use super::super::{dflt, label_for, rec, rec_off, tip_of};
use super::CardCtx;

mod pen;
mod plug;
mod tabs;
pub(super) use pen::{pen_depth_rows, pen_rows};
pub(in crate::panels::project) use plug::SheetOut;
pub(super) use plug::{fit_row, second_tool_rows, sheet_rows, vbit_pass_row};
pub(super) use tabs::tab_rows;

fn scale(ui: &Ui) -> f32 {
    crate::theme::text_scale(ui.ctx())
}

/// A section of the card of operation `id`: its labels share a column with the card's other sections, at least `lmin` wide,
/// and all of them put their labels above their controls when one has to.
pub(super) fn card_section<'a>(salt: &'static str, id: OperationId, lmin: f32) -> Section<'a> {
    Section::new((salt, id))
        .label_min(lmin)
        .group(egui::Id::unique(("card_rows", id)))
}

/// A response that says `changed` when `ch`.
pub(super) fn changed_if(mut r: Response, ch: bool) -> Response {
    if ch {
        r.mark_changed();
    }
    r
}

/// How wide a tool picker is: its longest name, within limits that grow with the text; a longer name is cut short.
pub(super) fn picker_width(ui: &Ui, tools: &[Tool]) -> f32 {
    let names: Vec<String> = tools.iter().map(|t| clean(&t.name)).collect();
    let s = scale(ui);
    widgets::combo_fit(ui, &names.iter().map(String::as_str).collect::<Vec<_>>())
        .clamp(140.0 * s, 220.0 * s)
        .min(ui.available_width())
}

/// The name a picker shows for tool `id`, or `none`.
pub(super) fn tool_name(tools: &[Tool], id: Option<&str>, none: &str) -> String {
    id.and_then(|id| tools.iter().find(|t| t.id == id))
        .map(|t| clean(&t.name))
        .unwrap_or_else(|| none.to_string())
}

/// A tool picker of the card, `w` wide; what was picked goes to `out`.
#[allow(clippy::too_many_arguments)]
pub(super) fn picker<'a>(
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

/// The operation's type (Shapes: the side or the kind of cut). Returns whether it changed.
pub(super) fn type_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let choices: Vec<(&str, &str)> = p
        .kind
        .choices()
        .iter()
        .map(|k| (k.as_str(), k.type_key()))
        .collect();
    let mut kind_s = p.kind.as_str().to_string();
    let type_w = combo_width(ui, &choices);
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
        .show(ui);
    if out.changed("kind") {
        if let Some(k) = OpKind::parse(&kind_s) {
            p.kind = k;
        }
    }
    out.changed
}

/// The cut direction (Path). Returns whether it changed.
pub(super) fn dir_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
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
    let out = card_section("op_dir", id, lmin)
        .value("dir", tr("Cut"), dir_kind, &mut dir, &fctx)
        .tip(tr("Cut direction: climb or conventional"))
        .off(dir_off.map(tr))
        .show(ui);
    if out.changed("dir") {
        if let FieldValue::Choice(c) = dir {
            p.dir = c.to_string();
        }
    }
    out.changed
}

/// Ramp in (Entry and holding). An inlay ramps with its flat end mill; its box is never greyed out.
pub(super) fn ramp_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    let off = if opkind::shows(k, Setting::Tool2, p) {
        None
    } else {
        opkind::why_off(k, Setting::Ramp, p)
    };
    rec_off(Setting::Ramp, off.is_none());
    card_section("op_ramp", id, lmin)
        .check("ramp", tr("Ramp in"), &mut p.ramp)
        .tip(tip_of(k, Setting::Ramp))
        .off(off.map(tr))
        .show(ui)
        .changed
}

/// The tool and the rest-machining tool (Tool). Returns whether either changed.
pub(super) fn tool_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    lmin: f32,
    open_tools: &mut Option<Setting>,
) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let pw = picker_width(ui, tools);
    let main_dia = tools
        .iter()
        .find(|t| t.id == p.tool)
        .filter(|t| t.shape == "flat")
        .map(|t| t.dia);
    let rest_dia = main_dia.filter(|_| opkind::visible(k, Setting::Rest, p, tools));
    rec(Setting::Tool);
    let tool_shown = tool_name(tools, Some(&p.tool), tr("none"));
    let rest_shown = tool_name(tools, p.rest.as_deref(), tr("leave as they are"));
    let (mut pk_tool, mut pk_rest) = (None, None);
    let (tool, rest) = (p.tool.clone(), p.rest.clone());
    let now = p.clone();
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
    if rest_dia.is_some() {
        // rest machining: a smaller flat cutter that clears the corners and narrow parts the main one could not reach
        rec(Setting::Rest);
        s = s
            .custom("rest", tr("Corners"), pw, |ui, w| {
                picker(ui, ("optoolrest", id), w, &rest_shown, rest.as_deref(), ctx, |t| opkind::edit::tool_fits(&now, Setting::Rest, t, tools), &mut pk_rest)
            })
            .tip(tr("A smaller flat end mill that clears the corners and narrow parts the tool above cannot reach, after it has cut the pocket (rest machining)"))
            .reset(Reset::Clear)
            .overridden(rest.is_some())
            .reset_tip(tr("Leave the corners as the main tool cuts them"));
    }
    let out = s.show(ui);
    let mut changed = out.changed;
    match pk_tool {
        Some(Picked::Tool(t)) => {
            opkind::edit::pick_tool(p, Setting::Tool, Some(t), tools);
            changed = true;
        }
        Some(Picked::Manage) => *open_tools = Some(Setting::Tool),
        None => {}
    }
    match pk_rest {
        Some(Picked::Tool(t)) => {
            p.rest = Some(t);
            changed = true;
        }
        Some(Picked::Manage) => *open_tools = Some(Setting::Rest),
        None => {}
    }
    if out.reset("rest") {
        p.rest = None;
    }
    changed
}

/// Corner relief and the finishing pass on the walls (Path). Returns whether either changed.
pub(super) fn wall_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    let has_corners = opkind::shows(k, Setting::Corners, p);
    let has_leave = opkind::visible(k, Setting::WallLeave, p, tools);
    if !has_corners && !has_leave {
        return false;
    }
    // the rest-machining tool is labelled "Corners" in the Tool section: this row then says what it does
    let rest_shown = tools.iter().any(|t| t.id == p.tool && t.shape == "flat")
        && opkind::visible(k, Setting::Rest, p, tools);
    let mut corner = match p.corners.as_deref() {
        Some("dogbone") => 1,
        Some("tbone") => 2,
        Some("tbone-short") => 3,
        _ => 0,
    };
    let corner_names = [
        tr("Round"),
        tr("Dogbone"),
        tr("T-bone"),
        tr("T-bone, short wall"),
    ];
    let mut leave_on = p.w_leave.is_some();
    let mut leave = p.w_leave.unwrap_or_default();
    let mut s = card_section("op_walls", id, lmin);
    if has_corners {
        // corner relief: round (default), dogbone (along the bisector), or T-bone (into the longer or the shorter wall)
        rec(Setting::Corners);
        let w = widgets::combo_fit(ui, &corner_names);
        s = s
            .custom("corners", if rest_shown { tr("Corner relief") } else { tr("Corners") }, w, |ui, w| {
                let (c, r) = crate::fields::choice(
                    ui,
                    ("corners", id),
                    w,
                    &corner_names,
                    &[
                        tr("Leave inside corners rounded to the cutter's radius"),
                        tr("Cut a small relief along the diagonal into each inside corner so a square part fits"),
                        tr("Cut a small relief straight into the longer wall at each inside corner, leaving the shorter wall untouched"),
                        tr("The same into the shorter wall. Beside a tenon that is the tenon itself: the part it goes into hides the relief, but the tenon loses some wood for the glue"),
                    ],
                    corner,
                );
                let ch = c.is_some_and(|i| i != corner);
                if let Some(i) = c {
                    corner = i;
                }
                changed_if(r, ch)
            })
            .narrows()
            .tip(tr("Inside corners: round (default), dogbone or T-bone relief so a square part fits without changing the drawing"));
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
    let out = s.show(ui);
    if out.changed("corners") {
        p.corners = match corner {
            1 => Some("dogbone".to_string()),
            2 => Some("tbone".to_string()),
            3 => Some("tbone-short".to_string()),
            _ => None,
        };
    }
    if out.changed("w_leave") {
        p.w_leave = if leave_on {
            opkind::default(k, Setting::WallLeave)
        } else {
            None
        };
    } else if out.changed(Setting::WallLeave.name()) {
        p.w_leave = Some(leave);
    }
    out.changed
}

/// How deep each step of the finishing pass goes (Depth), while the finishing pass is on. Returns whether it changed.
pub(super) fn finish_steps(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    lmin: f32,
) -> bool {
    let k = p.kind;
    if !(opkind::visible(k, Setting::WallLeave, p, tools)
        && opkind::visible(k, Setting::FinishPass, p, tools))
    {
        return false;
    }
    rec(Setting::FinishPass);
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
    let w = widgets::combo_fit(ui, &fp_names);
    // it only takes the thin layer left on the walls, so it can go deeper
    let mut s = card_section("op_fpass", id, lmin)
        .custom("f_pass", tr("Finishing steps"), w, |ui, w| {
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
    let out = s.show(ui);
    if out.changed("f_pass") {
        p.f_pass = match fp_pick {
            0 => None,
            1 => Some(0.0),
            _ => Some(opkind::default_finish_step(p, tool_pd_of(tools, &p.tool))),
        };
    } else if out.changed(Setting::FinishPass.name()) {
        p.f_pass = Some(fp_step);
    }
    out.changed
}

/// Depth (or Cut through + optional offset), the pass depth (no override: the tool's own) and the pass count.
/// When Cut through is checked, depth follows the thickness of each sheet it cuts from (`boards`) plus the optional offset instead of
/// being measured from stock top.
pub(super) fn depth_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    boards: &[f64],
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
    let can_through = opkind::shows(k, Setting::CutThrough, p);
    let mut through = p.through;
    let mut offset = p.through_offset.unwrap_or(0.0);
    let off_set = p.through_offset.is_some();
    let thick = boards.iter().copied().fold(f64::MIN, f64::max);
    let eff_now = boards
        .iter()
        .map(|t| p.effective_depth(*t))
        .fold(f64::INFINITY, f64::min);
    let now = super::depths(ui, p, boards);
    let show_depth = opkind::shows(k, Setting::Depth, p);
    let pass_tip = tip_of(k, Setting::PassDepth);

    let mut s = card_section("op_depth", id, lmin);
    if can_through {
        rec(Setting::CutThrough);
        s = s
            .check("cut_through", tr("Cut through"), &mut through)
            .tip(tip_of(k, Setting::CutThrough));
    }
    if show_depth {
        rec(Setting::Depth);
        let from = if p.depth >= thick - 1e-9 {
            tr("from stock top, cuts through")
        } else {
            tr("from stock top")
        };
        s = s
            .setting(k, Setting::Depth, tr("Depth"), &mut p.depth)
            .note(from);
    } else {
        let note = if eff_now > 0.0 {
            tr_f("= {d}", &[("d", &now)])
        } else {
            tr("depth must be above 0").to_string()
        };
        s = s
            .setting(k, Setting::ThroughOffset, tr("Offset"), &mut offset)
            .tip(tip_of(k, Setting::ThroughOffset))
            .reset(0.0)
            .overridden(off_set)
            .reset_tip(tr("Cut to exact stock thickness"))
            .note(note);
    }
    rec(Setting::PassDepth);
    let out = s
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
    if out.changed("cut_through") {
        p.through = through;
    }
    let off_key = Setting::ThroughOffset.name();
    if out.reset(&off_key) {
        p.through_offset = None;
    } else if out.changed(&off_key) {
        p.through_offset = if offset.abs() < 1e-9 {
            None
        } else {
            Some(offset)
        };
    }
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
    let eff = p.effective_depth(thick);
    let pd = p
        .pass_depth
        .or(tool_pd)
        .unwrap_or(dflt(k, Setting::PassDepth))
        .max(0.001);
    let n = ((eff.max(0.0) / pd) - 1e-9).ceil().max(1.0) as u64;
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
