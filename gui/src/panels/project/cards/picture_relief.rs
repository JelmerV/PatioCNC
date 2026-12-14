//! Photo V-carve (`Card::Picture`) and 3D relief (`Card::Relief`) operation card sections.

use crate::panels::{clean, dl_r, dl_w, dv_w, elide, tool_pd_of};
use crate::toolmgr::rlabel;
use crate::widgets::Tip;
use eframe::egui::{self, Ui};
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::OpParams;
use patiocnc_core::opkind::{self, Setting};

use super::super::{dflt, rec, reset_button};
use super::advanced::{custom_accent, custom_rows};
use super::{CardCtx, CardLayout, CardOut};

/// "Custom feeds and speeds" for one step of a 3D relief (roughing or finishing): the checkbox and, when on, the indented block with
/// Spindle, Feed and Plunge (the stepover has its own field in the step). Returns true when something changed.
fn relief_custom(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug + Copy,
    cf: &mut Option<patiocnc_core::model::CustomFeeds>,
    t0: Option<&patiocnc_core::model::Tool>,
    l1: f32,
    sp: f32,
    spd: (&str, f64),
) -> bool {
    let mut changed = false;
    let mut on = cf.is_some();
    if crate::widgets::check(ui, &mut on, tr("Custom feeds and speeds")).tip(tr("Use other spindle speed and feeds than the tool's for this step only. Values you leave alone keep following the tool.")).changed() {
        *cf = if on { Some(patiocnc_core::model::CustomFeeds::default()) } else { None };
        changed = true;
    }
    if let (Some(c), Some(t0)) = (cf.as_mut(), t0) {
        let accent = custom_accent(ui);
        ui.indent((id, "cfs_opts"), |ui| {
            changed |= custom_rows(ui, (id, "cfs"), c, t0, l1, sp, accent, spd, false);
        });
    }
    changed
}

pub(super) fn show_picture(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    layout: CardLayout,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let k = p.kind;
    let CardLayout { l1, sp } = layout;
    let tools = ctx.tools;
    let rack_tools = ctx.rack_tools;
    let job_tools = ctx.job_tools;
    let mut changed = out.changed;
    let mut open_tools = out.open_tools;
    ui.add_space(4.0);
    // the picture is etched with a V-bit along parallel lines, deeper where it is darker
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sp;
        let tool_w = (ui.available_width() - l1 - 2.0 * sp - 8.0).max(100.0);
        rlabel(ui, l1, tr("Tool"));
        rec(Setting::Tool);
        let cur = tools
            .iter()
            .find(|t| t.id == p.tool)
            .map(|t| clean(&t.name))
            .unwrap_or_else(|| tr("none").into());
        let cur = elide(ui, &cur, tool_w - 30.0);
        let (r, pk) = crate::toolpick::picker(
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
        r.tip(tr(
            "A V-bit or an engraving bit: the narrower its angle, the finer the lines",
        ));
        match pk {
            Some(crate::toolpick::Picked::Tool(t)) => {
                p.tool = t;
                changed = true;
            }
            Some(crate::toolpick::Picked::Manage) => open_tools = true,
            None => {}
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sp;
        rlabel(ui, l1, tr("Depth"));
        rec(Setting::Depth);
        let (lo, hi) = opkind::range(k, Setting::Depth);
        if dl_w(ui, 58.0, &mut p.depth, lo, hi, "") {
            changed = true;
        }
        ui.weak(crate::widgets::len_unit(ui));
        ui.weak(tr("for black"));
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sp;
        rlabel(ui, l1, tr("Spacing"));
        rec(Setting::FinishStepover);
        let mut v = p.f_so.unwrap_or(dflt(k, Setting::FinishStepover));
        let (lo, hi) = opkind::range(k, Setting::FinishStepover);
        if dv_w(ui, 48.0, &mut v, lo, hi, "") {
            p.f_so = Some(v);
            opkind::on_change(k, Setting::FinishStepover, p);
            changed = true;
        }
        ui.weak("%");
        ui.weak(tr("of the groove width"));
        if p.f_so.is_some()
            && reset_button(
                ui,
                tr("Lines as far apart as the grooves are wide at full depth"),
            )
        {
            p.f_so = None;
            changed = true;
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = sp;
                        rlabel(ui, l1, tr("Lines"));
                        rec(Setting::FinishLines);
                        let cur = p.f_dir.clone().unwrap_or_else(|| "x".into());
                        let name = |d: &str| match d { "y" => tr("Along Y"), "xy" => tr("Along X, then Y"), _ => tr("Along X") };
                        egui::ComboBox::from_id_salt(("pdir", id)).width(150.0).selected_text(name(&cur)).show_ui(ui, |ui| {
                            for d in ["x", "y", "xy"] {
                                if ui.selectable_label(cur == d, name(d)).clicked() && cur != d { p.f_dir = if d == "x" { None } else { Some(d.into()) }; changed = true; }
                            }
                        }).response.on_hover_text(tr("The direction of the lines. Both directions (twice the time) give a denser, darker picture"));
                    });
    out.changed = changed;
    out.open_tools = open_tools;
}

pub(super) fn show_relief(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    layout: CardLayout,
    tw_of: &dyn Fn(&Ui, &str) -> f32,
    ctx: &CardCtx<'_>,
    out: &mut CardOut,
) {
    let k = p.kind;
    let CardLayout { l1, sp } = layout;
    let tools = ctx.tools;
    let rack_tools = ctx.rack_tools;
    let job_tools = ctx.job_tools;
    let model_h = ctx.model_h;
    let stock_t = ctx.stock_t;
    let spd = ctx.spd;
    let mut changed = out.changed;
    let mut open_tools = out.open_tools;
    ui.add_space(4.0);
    // total depth, shared by both steps
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = sp;
        rlabel(ui, l1, tr("Depth"));
        rec(Setting::Depth);
        let (lo, hi) = opkind::range(k, Setting::Depth);
        if dl_w(ui, 58.0, &mut p.depth, lo, hi, "") {
            opkind::on_change(k, Setting::Depth, p);
            changed = true;
        }
        ui.weak(crate::widgets::len_unit(ui));
        if p.d_man {
            if reset_button(ui, tr("Follow the model's height again")) {
                p.d_man = false;
                changed = true;
            }
            ui.weak(tr("typed in"));
        } else {
            match model_h {
                Some(h) if h > stock_t + 1e-6 => {
                    ui.weak(crate::widgets::localize(
                        ui,
                        &tr_f(
                            "model is {h} mm: capped by stock",
                            &[("h", &format!("{:.1}", h))],
                        ),
                    ));
                }
                _ => {
                    ui.weak(tr("the model's height"));
                }
            }
        }
    });
    let tools_ref: &[patiocnc_core::model::Tool] = tools;
    // one pick list for both steps; `flat_only` limits it to flat end mills
    let pick = |ui: &mut Ui,
                src: (&str, OperationId),
                w: f32,
                cur: &str,
                flat_only: bool,
                tip: &str|
     -> Option<String> {
        let name = tools_ref
            .iter()
            .find(|t| t.id == cur)
            .map(|t| clean(&t.name))
            .unwrap_or_else(|| tr("none").into());
        let name = elide(ui, &name, w - 30.0);
        let mut got = None;
        let mut keep = false;
        let combo = egui::ComboBox::from_id_salt(src)
            .width(w)
            .height(420.0)
            .selected_text(name)
            .show_ui(ui, |ui| {
                for (sys, label) in [("mm", tr("Metric")), ("in", tr("Imperial"))] {
                    if !tools_ref.iter().any(|t| {
                        t.sys == sys && t.shape != "pen" && (!flat_only || t.shape == "flat")
                    }) {
                        continue;
                    }
                    ui.weak(label);
                    for t in tools_ref.iter().filter(|t| {
                        t.sys == sys && t.shape != "pen" && (!flat_only || t.shape == "flat")
                    }) {
                        let dia = patiocnc_core::toollib::fmt_dia(t.dia, &t.sys, true);
                        if ui
                            .selectable_label(cur == t.id, format!("{}  ({})", clean(&t.name), dia))
                            .clicked()
                        {
                            got = Some(t.id.clone());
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
        combo.response.tip(tip);
        got
    };
    let lw2 = tw_of(ui, tr("Stepover"))
        .max(tw_of(ui, tr("Pass")))
        .max(tw_of(ui, tr("Leave")))
        .max(tw_of(ui, tr("Tool")));
    let tool_w = (ui.available_width() - lw2 - sp - 28.0).max(100.0);
    // ---- roughing
    ui.add_space(4.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut on = !p.r_off;
                        rec(Setting::Rough);
                        if crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Roughing")).strong()).tip(tr("Removes the bulk with a flat end mill, leaving a little for the finishing step")).changed() { p.r_off = !on; changed = true; }
                        if opkind::shows(k, Setting::Tool2, p) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Tool"));
                                rec(Setting::Tool2);
                                let cur = p.tool2.clone().unwrap_or_default();
                                if let Some(id) = pick(ui, ("optool2", id), tool_w, &cur, true, tr("Flat end mill that removes the bulk (leave empty to skip)")) { p.tool2 = Some(id); changed = true; }
                            });
                            let tool_pd = p.tool2.as_deref().and_then(|id| tool_pd_of(tools, id));
                            let tool_so = p.tool2.as_deref().and_then(|id| tools_ref.iter().find(|t| t.id == id)).map(|t| t.so);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Pass"));
                                rec(Setting::PassDepth);
                                let mut v = p.pass_depth.or(tool_pd).unwrap_or(dflt(k, Setting::PassDepth));
                                let (lo, hi) = opkind::range(k, Setting::PassDepth);
                                if dl_r(ui, if crate::widgets::inches(ui) { 56.0 } else { 48.0 }, &mut v, lo, hi, "").tip(tr("Maximum depth of a single pass of the clearing and cut-out tool: it goes down in passes of this depth until the full depth is reached")).changed() { p.pass_depth = Some(v); changed = true; }
                                ui.weak(crate::widgets::len_unit(ui));
                                let n = ((p.depth / p.pass_depth.or(tool_pd).unwrap_or(dflt(k, Setting::PassDepth)).max(0.001)) - 1e-9).ceil().max(1.0) as usize;
                                ui.weak(tr_n(n as u64, "{n} layer", "{n} layers"));
                                if p.pass_depth.is_some() && reset_button(ui, tr("Use the tool's pass depth")) { p.pass_depth = None; changed = true; }
                            });
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Stepover"));
                                rec(Setting::RoughStepover);
                                let mut v = p.r_so.or(tool_so).unwrap_or(dflt(k, Setting::RoughStepover));
                                let (lo, hi) = opkind::range(k, Setting::RoughStepover);
                                if dv_w(ui, 48.0, &mut v, lo, hi, "") { p.r_so = Some(v); changed = true; }
                                ui.weak("%");
                                if p.r_so.is_some() && reset_button(ui, tr("Use the tool's stepover")) { p.r_so = None; changed = true; }
                            });
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Leave"));
                                rec(Setting::RoughLeave);
                                let mut v = p.r_leave.unwrap_or(dflt(k, Setting::RoughLeave));
                                let (lo, hi) = opkind::range(k, Setting::RoughLeave);
                                if dl_w(ui, 48.0, &mut v, lo, hi, "") { p.r_leave = Some(v); changed = true; }
                                ui.weak(crate::widgets::len_unit(ui));
                                ui.weak(tr("left for the finishing step"));
                            });
                            let t0 = p.tool2.as_deref().and_then(|tid| tools_ref.iter().find(|t| t.id == tid));
                            rec(Setting::Custom2);
                            changed |= relief_custom(ui, ("rough_cf", id), &mut p.custom2, t0, lw2, sp, spd);
                        }
                    });
    // ---- finishing
    ui.add_space(4.0);
    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut on = !p.f_off;
                        rec(Setting::Finish);
                        if crate::widgets::check(ui, &mut on, egui::RichText::new(tr("Finishing")).strong()).tip(tr("Follows the surface line by line, usually with a ball nose")).changed() { p.f_off = !on; changed = true; }
                        if opkind::shows(k, Setting::Tool, p) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Tool"));
                                rec(Setting::Tool);
                                let cur = p.tool.clone();
                                if let Some(id) = pick(ui, ("optool", id), tool_w, &cur, false, tr("Tool that carves the final surface (a ball nose works best)")) { p.tool = id; changed = true; }
                            });
                            let tool_so = tools_ref.iter().find(|t| t.id == p.tool).map(|t| t.so);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Stepover"));
                                rec(Setting::FinishStepover);
                                let mut v = p.f_so.or(tool_so).unwrap_or(dflt(k, Setting::FinishStepover));
                                let (lo, hi) = opkind::range(k, Setting::FinishStepover);
                                if dv_w(ui, 48.0, &mut v, lo, hi, "") { p.f_so = Some(v); changed = true; }
                                ui.weak("%");
                                ui.weak(tr("of the tool diameter"));
                                if p.f_so.is_some() && reset_button(ui, tr("Use the tool's stepover")) { p.f_so = None; changed = true; }
                            });
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = sp;
                                rlabel(ui, lw2, tr("Lines"));
                                rec(Setting::FinishLines);
                                let cur = p.f_dir.clone().unwrap_or_else(|| "x".into());
                                let name = |d: &str| match d { "y" => tr("Along Y"), "xy" => tr("Along X, then Y"), _ => tr("Along X") };
                                egui::ComboBox::from_id_salt(("fdir", id)).width(150.0).selected_text(name(&cur)).show_ui(ui, |ui| {
                                    for d in ["x", "y", "xy"] {
                                        if ui.selectable_label(cur == d, name(d)).clicked() && cur != d { p.f_dir = if d == "x" { None } else { Some(d.into()) }; changed = true; }
                                    }
                                }).response.on_hover_text(tr("The direction of the finishing lines. Walls that run along the lines come out rougher: choose the other direction, or both (twice the time) for an even surface"));
                            });
                            // rest machining: a smaller ball nose that finishes only what the one above could not reach
                            let main_ball = tools_ref.iter().find(|t| t.id == p.tool).filter(|t| t.shape == "ball").map(|t| t.dia);
                            if let (true, Some(md)) = (opkind::visible(k, Setting::Rest, p, tools_ref), main_ball) {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = sp;
                                    rlabel(ui, lw2, tr("Detail"));
                                    rec(Setting::Rest);
                                    let cur = p.rest.as_ref().and_then(|id| tools_ref.iter().find(|t| &t.id == id)).map(|t| clean(&t.name)).unwrap_or_else(|| tr("none").into());
                                    let w = (ui.available_width() - 100.0).max(100.0);
                                    let cur = elide(ui, &cur, w - 30.0);
                                    let (r2, pk2) = crate::toolpick::picker(ui, ("optooldetail", id), w, cur, p.rest.as_deref(), rack_tools, job_tools, tools_ref, |t| t.shape == "ball" && t.dia < md - 1e-9);
                                    match pk2 { Some(crate::toolpick::Picked::Tool(t)) => { p.rest = Some(t); changed = true; } Some(crate::toolpick::Picked::Manage) => open_tools = true, None => {} }
                                    r2.tip(tr("A smaller ball nose that finishes only the places the finishing tool could not reach: narrow grooves, fine points and inside corners (rest machining)"));
                                    if p.rest.is_some() && ui.button(tr("Remove")).on_hover_text(tr("Finish everything with the tool above")).clicked() { p.rest = None; changed = true; }
                                });
                                if let (true, Some(dt)) = (opkind::visible(k, Setting::DetailStepover, p, tools_ref), p.rest.as_ref().and_then(|id| tools_ref.iter().find(|t| &t.id == id))) {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = sp;
                                        rlabel(ui, lw2, tr("Stepover"));
                                        rec(Setting::DetailStepover);
                                        let mut v = p.d_so.unwrap_or(dt.so);
                                        let (lo, hi) = opkind::range(k, Setting::DetailStepover);
                                        if dv_w(ui, 48.0, &mut v, lo, hi, "") { p.d_so = Some(v); changed = true; }
                                        ui.weak("%");
                                        ui.weak(tr("of the detail tool"));
                                        if p.d_so.is_some() && reset_button(ui, tr("Use the tool's stepover")) { p.d_so = None; changed = true; }
                                    });
                                }
                            }
                            let t0 = tools_ref.iter().find(|t| t.id == p.tool);
                            rec(Setting::Custom);
                            changed |= relief_custom(ui, ("finish_cf", id), &mut p.custom, t0, lw2, sp, spd);
                        }
                    });
    if p.r_off && p.f_off {
        ui.add_space(2.0);
        crate::msg::line(
            ui,
            crate::app::Level::Warning,
            tr("Both steps are off: nothing will be cut."),
        );
    }
    out.changed = changed;
    out.open_tools = open_tools;
}
