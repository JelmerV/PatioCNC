//! Photo V-carve (`Card::Picture`) and 3D relief (`Card::Relief`) operation card sections, on the shared form rows
//! ([`crate::fields::row`]). A relief's roughing and finishing steps are framed; their rows share one label column.

use crate::fields::row::{Reset, Section};
use crate::panels::{clean, tool_pd_of};
use crate::toolpick::Picked;
use crate::widgets::Tip;
use eframe::egui::{self, Response, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{CustomFeeds, OpParams, Tool};
use patiocnc_core::opkind::{self, Setting};

use super::super::{dflt, rec};
use super::feeds::{custom_accent, custom_rows};
use super::rows::{card_section, changed_if, picker, picker_width, tool_name};
use super::{CardCtx, CardOut};

/// "Custom feeds and speeds" for one step of a 3D relief (roughing or finishing): the checkbox and, when on, the indented block with
/// Spindle, Feed and Plunge (the stepover has its own field in the step). `key`: the checkbox's row key. Returns true when something changed.
fn relief_custom(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    key: &str,
    cf: &mut Option<CustomFeeds>,
    t0: Option<&Tool>,
    spd: (&str, f64),
) -> bool {
    let mut changed = false;
    let mut on = cf.is_some();
    let check = crate::widgets::check(ui, &mut on, tr("Custom feeds and speeds"));
    crate::fields::row::focus::drawn(egui::Id::unique(key), &check);
    if check.tip(tr("Use other spindle speed and feeds than the tool's for this step only. Values you leave alone keep following the tool.")).changed() {
        *cf = if on { Some(CustomFeeds::default()) } else { None };
        changed = true;
    }
    if let (Some(c), Some(t0)) = (cf.as_mut(), t0) {
        let accent = custom_accent(ui);
        ui.indent((id, "cfs_opts"), |ui| {
            changed |= custom_rows(ui, (id, "cfs"), c, t0, accent, spd, false);
        });
    }
    changed
}

/// The name of a direction of the lines.
pub(super) fn line_name(d: &str) -> &'static str {
    match d {
        "y" => tr("Along Y"),
        "xy" => tr("Along X, then Y"),
        _ => tr("Along X"),
    }
}

/// The width of the drop-down of line directions.
fn lines_width(ui: &Ui) -> f32 {
    crate::widgets::combo_fit(ui, &["x", "y", "xy"].map(line_name))
}

/// The drop-down of line directions `w` wide; the one picked goes to `pick` (`changed()` then).
fn lines_combo(
    ui: &mut Ui,
    salt: (&str, OperationId),
    w: f32,
    cur: &str,
    pick: &mut Option<&'static str>,
) -> Response {
    let r = egui::ComboBox::from_id_salt(salt)
        .width(w)
        .selected_text(line_name(cur))
        .show_ui(ui, |ui| {
            for d in ["x", "y", "xy"] {
                if ui.selectable_label(cur == d, line_name(d)).clicked() && cur != d {
                    *pick = Some(d);
                }
            }
        })
        .response;
    changed_if(r, pick.is_some())
}

/// The new `f_dir` for the direction picked: `None` along X.
fn f_dir(d: &str) -> Option<String> {
    (d != "x").then(|| d.into())
}

/// A photo V-carve's tool (Tool): a V-bit or an engraving bit.
pub(super) fn picture_tool(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    lmin: f32,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let k = p.kind;
    let tools = ctx.tools;
    rec(Setting::Tool);
    let pw = picker_width(ui, tools);
    let tool_shown = tool_name(tools, Some(&p.tool), tr("none"));
    let tool = p.tool.clone();
    let mut pk = None;
    let o = card_section("op_picture", id, lmin)
        .custom("tool", tr("Tool"), pw, |ui, w| {
            picker(
                ui,
                ("optool", id),
                w,
                &tool_shown,
                Some(&tool),
                ctx,
                |t| k.tool_fits(t),
                &mut pk,
            )
        })
        .tip(tr(
            "A V-bit or an engraving bit: the narrower its angle, the finer the lines",
        ))
        .show(ui);
    out.changed |= o.changed;
    match pk {
        Some(Picked::Tool(t)) => {
            opkind::edit::pick_tool(p, Setting::Tool, Some(t), tools);
            out.changed = true;
        }
        Some(Picked::Manage) => out.open_tools = true,
        None => {}
    }
}

/// A photo V-carve's depth (Depth): the depth of a black line.
pub(super) fn picture_depth(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    rec(Setting::Depth);
    card_section("op_picture_depth", id, lmin)
        .setting(k, Setting::Depth, tr("Depth"), &mut p.depth)
        .note(tr("for black"))
        .show(ui)
        .changed
}

/// The picture of a photo V-carve (Path): it is etched along parallel lines, deeper where it is darker; their spacing and
/// direction.
pub(super) fn picture_lines(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    rec(Setting::FinishStepover);
    rec(Setting::FinishLines);
    let lw = lines_width(ui);
    let mut spacing = p.f_so.unwrap_or(dflt(k, Setting::FinishStepover));
    let cur_dir = p.f_dir.clone().unwrap_or_else(|| "x".into());
    let mut dir_pick = None;
    let o = card_section("op_picture_lines", id, lmin)
        .setting(k, Setting::FinishStepover, tr("Spacing"), &mut spacing)
        .note(tr("of the groove width"))
        .reset(Reset::Clear)
        .overridden(p.f_so.is_some())
        .reset_tip(tr("Lines as far apart as the grooves are wide at full depth"))
        .custom("lines", tr("Lines"), lw, |ui, w| lines_combo(ui, ("pdir", id), w, &cur_dir, &mut dir_pick))
        .tip(tr("The direction of the lines. Both directions (twice the time) give a denser, darker picture"))
        .show(ui);
    let so = Setting::FinishStepover.name();
    if o.reset(&so) {
        p.f_so = None;
    } else if o.changed(&so) {
        p.f_so = Some(spacing);
        opkind::on_change(k, Setting::FinishStepover, p);
    }
    if let Some(d) = dir_pick {
        p.f_dir = f_dir(d);
        return true;
    }
    o.changed
}

/// A drop-down of the project's cutters (no pens) by unit system, `w` wide; `flat_only` limits it to flat end mills. The cutter
/// picked goes to `got`.
fn relief_tool(
    ui: &mut Ui,
    src: (&str, OperationId),
    w: f32,
    tools: &[Tool],
    cur: &str,
    flat_only: bool,
    got: &mut Option<String>,
) -> Response {
    let full = tool_name(tools, Some(cur), tr("none"));
    let name = crate::widgets::combo_elide(ui, &full, w);
    let cut = name != full;
    let mut keep = false;
    let fits = |t: &&Tool, sys: &str| {
        t.sys == sys && t.shape != "pen" && (!flat_only || t.shape == "flat")
    };
    let combo = egui::ComboBox::from_id_salt(src)
        .width(w)
        .height(420.0)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (sys, label) in [("mm", tr("Metric")), ("in", tr("Imperial"))] {
                if !tools.iter().any(|t| fits(&t, sys)) {
                    continue;
                }
                ui.weak(label);
                for t in tools.iter().filter(|t| fits(t, sys)) {
                    let dia = patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true);
                    if ui
                        .selectable_label(cur == t.id, format!("{}  ({})", clean(&t.name), dia))
                        .clicked()
                    {
                        *got = Some(t.id.clone());
                    }
                }
            }
            if got.is_some() {
                ui.close();
            } else if crate::widgets::click_inside_popup(ui) {
                keep = true;
            } // a click on tr("Metric") / tr("Imperial") leaves it open
        });
    if keep {
        crate::widgets::reopen_combo(ui, src);
    }
    let r = changed_if(combo.response, got.is_some());
    // a name cut short is readable in full on hover and while the box has keyboard focus
    if cut {
        crate::fields::full_text(ui, r, &full)
    } else {
        r
    }
}

/// The section of a relief step: its rows share a label column with the other step's.
fn step_section<'a>(salt: &'static str, id: OperationId) -> Section<'a> {
    Section::new((salt, id)).group(egui::Id::unique(("relief_steps", id)))
}

/// A relief's total depth (Depth), shared by both steps; a depth typed in stops following the model's height (`dMan`).
pub(super) fn relief_depth(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    lmin: f32,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let k = p.kind;
    rec(Setting::Depth);
    let note = if p.d_man {
        tr("typed in").to_string()
    } else {
        match ctx.model_h {
            Some(h) if ctx.boards.iter().any(|t| h > t + 1e-6) => crate::widgets::localize(
                ui,
                &tr_f(
                    "model is {h} mm: capped by stock",
                    &[("h", &format!("{:.1}", h))],
                ),
            ),
            _ => tr("the model's height").to_string(),
        }
    };
    let o = card_section("op_relief_depth", id, lmin)
        .setting(k, Setting::Depth, tr("Depth"), &mut p.depth)
        .note(note)
        .reset(Reset::Clear)
        .overridden(p.d_man)
        .reset_tip(tr("Follow the model's height again"))
        .show(ui);
    if o.reset(Setting::Depth.name()) {
        p.d_man = false;
        out.changed = true;
    } else if o.changed {
        opkind::on_change(k, Setting::Depth, p);
        out.changed = true;
    }
}

/// A relief's two steps (Path), each in its own frame: roughing with a flat end mill and finishing with a ball nose.
pub(super) fn relief_steps(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let pw = picker_width(ui, ctx.tools);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        out.changed |= rough_step(ui, id, p, ctx, pw);
    });
    ui.add_space(4.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (c, open) = finish_step(ui, id, p, ctx, pw);
        out.changed |= c;
        out.open_tools |= open;
    });
    if p.r_off && p.f_off {
        ui.add_space(2.0);
        crate::msg::line(
            ui,
            crate::app::Level::Warning,
            tr("Both steps are off: nothing will be cut."),
        );
    }
}

/// Roughing: the flat end mill, its passes, stepover and what it leaves. Returns whether something changed.
fn rough_step(ui: &mut Ui, id: OperationId, p: &mut OpParams, ctx: &CardCtx<'_>, pw: f32) -> bool {
    let (k, tools) = (p.kind, ctx.tools);
    let mut changed = false;
    let mut on = !p.r_off;
    rec(Setting::Rough);
    let check = crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Roughing")).strong());
    crate::fields::row::focus::drawn(egui::Id::unique("rough"), &check);
    if check
        .tip(tr(
            "Removes the bulk with a flat end mill, leaving a little for the finishing step",
        ))
        .changed()
    {
        p.r_off = !on;
        changed = true;
    }
    if !opkind::shows(k, Setting::Tool2, p) {
        return changed;
    }
    for s in [
        Setting::Tool2,
        Setting::PassDepth,
        Setting::RoughStepover,
        Setting::RoughLeave,
    ] {
        rec(s);
    }
    let tool_pd = p.tool2.as_deref().and_then(|id| tool_pd_of(tools, id));
    let tool_so = p
        .tool2
        .as_deref()
        .and_then(|id| tools.iter().find(|t| t.id == id))
        .map(|t| t.so);
    let cur = p.tool2.clone().unwrap_or_default();
    let mut got = None;
    let mut pass = p
        .pass_depth
        .or(tool_pd)
        .unwrap_or(dflt(k, Setting::PassDepth));
    let n = ((p.depth / pass.max(0.001)) - 1e-9).ceil().max(1.0) as usize;
    let mut so = p
        .r_so
        .or(tool_so)
        .unwrap_or(dflt(k, Setting::RoughStepover));
    let mut leave = p.r_leave.unwrap_or(dflt(k, Setting::RoughLeave));
    let o = step_section("relief_rough", id)
        .custom("tool2", tr("Tool"), pw, |ui, w| relief_tool(ui, ("optool2", id), w, tools, &cur, true, &mut got))
        .tip(tr("Flat end mill that removes the bulk (leave empty to skip)"))
        .setting(k, Setting::PassDepth, tr("Pass"), &mut pass)
        .tip(tr("Maximum depth of a single pass of the clearing and cut-out tool: it goes down in passes of this depth until the full depth is reached"))
        .note(tr_n(n as u64, "{n} layer", "{n} layers"))
        .reset(Reset::Clear)
        .overridden(p.pass_depth.is_some())
        .reset_tip(tr("Use the tool's pass depth"))
        .setting(k, Setting::RoughStepover, tr("Stepover"), &mut so)
        .reset(Reset::Clear)
        .overridden(p.r_so.is_some())
        .reset_tip(tr("Use the tool's stepover"))
        .setting(k, Setting::RoughLeave, tr("Leave"), &mut leave)
        .note(tr("left for the finishing step"))
        .show(ui);
    changed |= o.changed;
    let row = |s: Setting| o.rows.iter().find(|r| r.key == egui::Id::unique(s.name()));
    if let Some(t) = got {
        opkind::edit::pick_tool(p, Setting::Tool2, Some(t), tools);
    }
    match row(Setting::PassDepth) {
        Some(r) if r.reset => p.pass_depth = None,
        Some(r) if r.changed => p.pass_depth = Some(pass),
        _ => {}
    }
    match row(Setting::RoughStepover) {
        Some(r) if r.reset => p.r_so = None,
        Some(r) if r.changed => p.r_so = Some(so),
        _ => {}
    }
    if row(Setting::RoughLeave).is_some_and(|r| r.changed) {
        p.r_leave = Some(leave);
    }
    let t0 = p
        .tool2
        .as_deref()
        .and_then(|tid| tools.iter().find(|t| t.id == tid));
    rec(Setting::Custom2);
    changed |= relief_custom(ui, ("rough_cf", id), "custom2", &mut p.custom2, t0, ctx.spd);
    changed
}

/// Finishing: the tool that follows the surface, its stepover and lines, a smaller detail tool and its stepover. Returns whether
/// something changed and whether the tool library was asked for.
fn finish_step(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    pw: f32,
) -> (bool, bool) {
    let (k, tools) = (p.kind, ctx.tools);
    let (mut changed, mut open_tools) = (false, false);
    let mut on = !p.f_off;
    rec(Setting::Finish);
    let check = crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Finishing")).strong());
    crate::fields::row::focus::drawn(egui::Id::unique("finish"), &check);
    if check
        .tip(tr(
            "Follows the surface line by line, usually with a ball nose",
        ))
        .changed()
    {
        p.f_off = !on;
        changed = true;
    }
    if !opkind::shows(k, Setting::Tool, p) {
        return (changed, open_tools);
    }
    rec(Setting::Tool);
    rec(Setting::FinishStepover);
    rec(Setting::FinishLines);
    let tool_so = tools.iter().find(|t| t.id == p.tool).map(|t| t.so);
    let cur = p.tool.clone();
    let mut got = None;
    let mut so = p
        .f_so
        .or(tool_so)
        .unwrap_or(dflt(k, Setting::FinishStepover));
    let cur_dir = p.f_dir.clone().unwrap_or_else(|| "x".into());
    let mut dir_pick = None;
    // rest machining: a smaller ball nose that finishes only what the one above could not reach
    let main_ball = tools
        .iter()
        .find(|t| t.id == p.tool)
        .filter(|t| t.shape == "ball")
        .map(|t| t.dia);
    let detail = main_ball.filter(|_| opkind::visible(k, Setting::Rest, p, tools));
    let detail_tool = p
        .rest
        .as_ref()
        .and_then(|id| tools.iter().find(|t| &t.id == id));
    let detail_so = detail_tool
        .filter(|_| detail.is_some() && opkind::visible(k, Setting::DetailStepover, p, tools));
    let rest_shown = tool_name(tools, p.rest.as_deref(), tr("none"));
    let rest = p.rest.clone();
    let mut pk_rest = None;
    let mut dso = detail_so.map_or(0.0, |dt| p.d_so.unwrap_or(dt.so));
    let mut s = step_section("relief_finish", id)
        .custom("tool", tr("Tool"), pw, |ui, w| relief_tool(ui, ("optool", id), w, tools, &cur, false, &mut got))
        .tip(tr("Tool that carves the final surface (a ball nose works best)"))
        .setting(k, Setting::FinishStepover, tr("Stepover"), &mut so)
        .note(tr("of the tool diameter"))
        .reset(Reset::Clear)
        .overridden(p.f_so.is_some())
        .reset_tip(tr("Use the tool's stepover"))
        .custom("lines", tr("Lines"), lines_width(ui), |ui, w| lines_combo(ui, ("fdir", id), w, &cur_dir, &mut dir_pick))
        .tip(tr("The direction of the finishing lines. Walls that run along the lines come out rougher: choose the other direction, or both (twice the time) for an even surface"));
    let md = detail.unwrap_or_default();
    if detail.is_some() {
        rec(Setting::Rest);
        s = s
            .custom("rest", tr("Detail"), pw, |ui, w| {
                picker(ui, ("optooldetail", id), w, &rest_shown, rest.as_deref(), ctx, |t| t.shape == "ball" && t.dia < md - 1e-9, &mut pk_rest)
            })
            .tip(tr("A smaller ball nose that finishes only the places the finishing tool could not reach: narrow grooves, fine points and inside corners (rest machining)"))
            .reset(Reset::Clear)
            .overridden(rest.is_some())
            .reset_tip(tr("Finish everything with the tool above"));
        if detail_so.is_some() {
            rec(Setting::DetailStepover);
            s = s
                .setting(k, Setting::DetailStepover, tr("Stepover"), &mut dso)
                .note(tr("of the detail tool"))
                .reset(Reset::Clear)
                .overridden(p.d_so.is_some())
                .reset_tip(tr("Use the tool's stepover"));
        }
    }
    let o = s.show(ui);
    changed |= o.changed;
    let row = |key: &str| o.rows.iter().find(|r| r.key == egui::Id::unique(key));
    if let Some(t) = got {
        opkind::edit::pick_tool(p, Setting::Tool, Some(t), tools);
    }
    match row(&Setting::FinishStepover.name()) {
        Some(r) if r.reset => p.f_so = None,
        Some(r) if r.changed => p.f_so = Some(so),
        _ => {}
    }
    if let Some(d) = dir_pick {
        p.f_dir = f_dir(d);
    }
    match pk_rest {
        Some(Picked::Tool(t)) => {
            p.rest = Some(t);
            changed = true;
        }
        Some(Picked::Manage) => open_tools = true,
        None => {}
    }
    if row("rest").is_some_and(|r| r.reset) {
        p.rest = None;
    }
    match row(&Setting::DetailStepover.name()) {
        Some(r) if r.reset => p.d_so = None,
        Some(r) if r.changed => p.d_so = Some(dso),
        _ => {}
    }
    let t0 = tools.iter().find(|t| t.id == p.tool);
    rec(Setting::Custom);
    changed |= relief_custom(ui, ("finish_cf", id), "custom", &mut p.custom, t0, ctx.spd);
    (changed, open_tools)
}
