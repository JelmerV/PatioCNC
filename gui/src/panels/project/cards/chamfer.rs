//! The Chamfer card's own rows: its width, pass depth and overrun (Depth), what its tool reaches, and the side (Path).

use eframe::egui::Ui;
use patiocnc_core::i18n::{tr, tr_f, tr_n};
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{OpParams, Tool};
use patiocnc_core::opkind::{self, Setting};

use super::super::{dflt, label_for, rec, row_on, tip_of};
use super::rows::{card_section, changed_if};
use crate::fields::row::seg_width;
use crate::panels::tool_pd_of;
use crate::widgets::fmt_len;

/// Width, pass depth and the overrun (behind *Advanced options* unless set), then a line with how deep the tip goes and how far
/// the tool reaches beyond the edge. Returns whether something changed.
pub(super) fn depth_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    tools: &[Tool],
    stock_t: f64,
    adv: bool,
    lmin: f32,
) -> bool {
    let k = p.kind;
    let tool_pd = tool_pd_of(tools, &p.tool);
    let back = tool_pd.unwrap_or(dflt(k, Setting::PassDepth));
    let mut pass = p.pass_depth.unwrap_or(back);
    let mut set_on = p.overrun.is_some();
    let mut over = p.overrun.unwrap_or(dflt(k, Setting::Overrun));
    let over_row = row_on(p, Setting::Overrun, tools, adv);
    let over_set = p.overrun.is_some();
    let mut width = p.depth;
    rec(Setting::Depth);
    rec(Setting::PassDepth);
    let mut s = card_section("op_chamfer_depth", id, lmin)
        .setting(
            k,
            Setting::Depth,
            label_for(k, Setting::Depth, "Width"),
            &mut width,
        )
        .tip(tip_of(k, Setting::Depth))
        .setting(
            k,
            Setting::PassDepth,
            label_for(k, Setting::PassDepth, "Pass"),
            &mut pass,
        )
        .tip(tip_of(k, Setting::PassDepth))
        .reset(back)
        .overridden(p.pass_depth.is_some())
        .reset_tip(tr("Use the tool's pass depth"))
        .beside();
    if over_row {
        rec(Setting::Overrun);
        s = s
            .check(
                "overrun_on",
                tr("Set how much deeper the tip goes"),
                &mut set_on,
            )
            .tip(tip_of(k, Setting::Overrun));
        if over_set {
            s = s.setting(
                k,
                Setting::Overrun,
                label_for(k, Setting::Overrun, "Deeper by"),
                &mut over,
            );
        }
    }
    let out = s.show(ui);
    p.depth = width;
    let pass_key = Setting::PassDepth.name();
    if out.reset(&pass_key) {
        p.pass_depth = None;
    } else if out.changed(&pass_key) {
        p.pass_depth = (!tool_pd.is_some_and(|t| (t - pass).abs() < 1e-9)).then_some(pass);
    }
    if out.changed("overrun_on") {
        p.overrun = set_on.then(|| dflt(k, Setting::Overrun));
    } else if out.changed(Setting::Overrun.name()) {
        p.overrun = Some(over);
    }
    let tool = tools.iter().find(|t| t.id == p.tool);
    match tool
        .and_then(|t| patiocnc_core::toolpath::chamfer_preview(t, p.depth, p.overrun, stock_t))
    {
        Some(c) => {
            let pd = p.pass_depth.or(tool_pd).unwrap_or(back).max(0.001);
            let n = ((c.depth / pd) - 1e-9).ceil().max(1.0) as u64;
            ui.weak(tr_f(
                "Tip {d} deep, {p} from the edge; reaches {r} beyond it · {passes}",
                &[
                    ("d", &fmt_len(ui, c.depth)),
                    ("p", &fmt_len(ui, c.offset)),
                    ("r", &fmt_len(ui, c.reach)),
                    ("passes", &tr_n(n, "{n} pass", "{n} passes")),
                ],
            ))
            .on_hover_text(tr("The side the tool reaches into should be cleared first, as deep as the tip goes: by the profile, pocket or bore that cuts that edge"));
        }
        None if tool.is_some() => {
            ui.weak(tr(
                "This tool cannot cut a chamfer this wide: choose a V-bit, or a wider one",
            ));
        }
        None => {}
    }
    out.changed
}

/// Outside (a part's edge) or inside (a hole's or a pocket's rim). Returns whether it changed.
pub(super) fn side_row(ui: &mut Ui, id: OperationId, p: &mut OpParams, lmin: f32) -> bool {
    let k = p.kind;
    rec(Setting::ChamferSide);
    let names = [tr("Outside"), tr("Inside")];
    let cur = usize::from(opkind::chamfer_inside(p));
    let mut pick = cur;
    let w = seg_width(ui, &names);
    let out = card_section("op_chamfer_side", id, lmin)
        .custom(
            Setting::ChamferSide.name().as_str(),
            label_for(k, Setting::ChamferSide, "Side"),
            w,
            |ui, w| {
                let (c, r) = crate::fields::choice(
                    ui,
                    ("chamfer_side", id),
                    w,
                    &names,
                    &[
                        tr("Break the outer edge of the shapes: a part's edge"),
                        tr("Break the inner edge of the shapes: a hole's, a cut-out's or a pocket's rim"),
                    ],
                    cur,
                );
                if let Some(i) = c {
                    pick = i;
                }
                changed_if(r, pick != cur)
            },
        )
        .tip(tip_of(k, Setting::ChamferSide))
        .show(ui);
    if pick != cur {
        p.side = (pick == 1).then(|| "inside".to_string());
    }
    out.changed
}
