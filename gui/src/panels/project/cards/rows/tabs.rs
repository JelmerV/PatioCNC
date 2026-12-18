//! Holding tabs.
use super::*;
/// What the tab rows asked for besides their own values.
#[derive(Default)]
pub(in super::super) struct TabsOut {
    pub changed: bool,
    pub part_tabs_act: Option<(OperationId, Option<usize>)>,
    pub set_active_op: Option<OperationId>,
}

/// Holding tabs: on or off, placed evenly or by hand, how many and how big, and the buttons to place them.
pub(in super::super) fn tab_rows(
    ui: &mut Ui,
    id: OperationId,
    p: &mut OpParams,
    ctx: &CardCtx<'_>,
    tab_edit: &mut Option<OperationId>,
    lmin: f32,
) -> TabsOut {
    let k = p.kind;
    let mut res = TabsOut::default();
    rec(Setting::Tabs);
    let layout = opkind::shows(k, Setting::TabLayout, p);
    let manual = p.tab_pts.is_some();
    let mut place = manual as usize;
    let (mut n, mut w, mut h) = (
        p.tab_n.unwrap_or(dflt(k, Setting::TabCount)),
        p.tab_w.unwrap_or(dflt(k, Setting::TabWidth)),
        p.tab_h.unwrap_or(dflt(k, Setting::TabHeight)),
    );
    let names = [tr("Automatic"), tr("Manual")];
    let mut s = card_section("op_tabs", id, lmin).check("tabs", tr("Holding tabs"), &mut p.tabs);
    if layout {
        rec(Setting::TabLayout);
        s = s
            .custom("placement", tr("Placement"), seg_width(ui, &names), |ui, _| {
                let (c, r) = crate::zoomcard::seg2(ui, names, ["", tr("Starts from the evenly spaced tabs, which you can then move, add or remove")], place);
                let ch = c.is_some_and(|i| i != place);
                if let Some(i) = c {
                    place = i;
                }
                changed_if(r, ch)
            })
            .tip(tr("Automatic spaces the tabs evenly; manual lets you put each one where you want it"));
        if !manual {
            s = s.setting(k, Setting::TabCount, tr("Count"), &mut n).tip(tr(
                "Number of holding tabs, spread evenly along the outline",
            ));
        }
        s = s
            .setting(k, Setting::TabWidth, tr("Width"), &mut w)
            .tip(tr("Length of each tab along the outline"))
            .setting(k, Setting::TabHeight, tr("Height"), &mut h)
            .tip(tr(
                "How tall each tab is, measured up from the bottom of the cut",
            ))
            .beside();
    }
    let out = s.show(ui);
    res.changed = out.changed;
    if !layout {
        return res;
    }
    let row = |key: &str| out.rows.iter().find(|r| r.key == egui::Id::unique(key));
    if row("placement").is_some_and(|r| r.changed) {
        if place == 0 && manual {
            p.tab_pts = None;
            res.part_tabs_act = Some((id, None));
            if *tab_edit == Some(id) {
                *tab_edit = None;
            }
        }
        if place == 1 && !manual {
            let n = p
                .tab_n
                .unwrap_or(dflt(k, Setting::TabCount))
                .round()
                .max(1.0) as usize;
            p.tab_pts = Some(patiocnc_core::shapes::auto_tabs(ctx.loops, id, n));
            // the Parts' shapes start from evenly spaced tabs too, held by the Part for every instance
            res.part_tabs_act = Some((id, Some(n)));
        }
    }
    if row(&Setting::TabCount.name()).is_some_and(|r| r.changed) {
        p.tab_n = Some(n.round());
    }
    let (rw, rh) = (
        row(&Setting::TabWidth.name()),
        row(&Setting::TabHeight.name()),
    );
    if rw.is_some_and(|r| r.changed) {
        p.tab_w = Some(w);
    }
    if rh.is_some_and(|r| r.changed) {
        p.tab_h = Some(h);
    }
    let key = egui::Id::unique(("tab_columns", id));
    match tab_columns(&out, rw, rh) {
        Some(c) => ui.data_mut(|x| {
            x.insert_temp(key, c);
        }),
        None => ui.data_mut(|x| {
            x.remove::<[(f32, f32, f32); 2]>(key);
        }),
    }
    if let Some(tp) = p.tab_pts.as_mut() {
        ui.horizontal(|ui| {
            let editing = *tab_edit == Some(id);
            let (label, tip) = if editing {
                (tr("Done"), tr("Stop placing tabs (Esc)"))
            } else {
                (tr("Place tabs"), tr("Click on the outline in the drawing to add tabs; drag to move them, right-click to remove"))
            };
            let icon = if editing { crate::icons::Icon::Check } else { crate::icons::Icon::Add };
            if crate::icons::icon_text_button(ui, icon, label, tip, None).clicked() {
                *tab_edit = if editing { None } else { Some(id) };
                res.set_active_op = Some(id);
            }
            ui.weak(tr_n((tp.len() + ctx.held_tabs) as u64, "{n} tab", "{n} tabs"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                if (!tp.is_empty() || ctx.held_tabs > 0) && ui.button(tr("Clear")).tip(tr("Remove all tabs of this operation")).clicked() {
                    tp.clear();
                    res.part_tabs_act = Some((id, None));
                    res.changed = true;
                }
            });
        });
    }
    res
}

/// The columns the helical entry's Circle and Angle line up with: the right edges of Width's and Height's labels, the left
/// edges and the widths of their fields. None when the tab section put its labels above the controls (a label's cell is then
/// as wide as the card, and a helix row in that column would run past it).
pub(in super::super) fn tab_columns(
    out: &crate::fields::row::SectionOutput,
    w: Option<&crate::fields::row::RowOutput>,
    h: Option<&crate::fields::row::RowOutput>,
) -> Option<[(f32, f32, f32); 2]> {
    let col =
        |r: &crate::fields::row::RowOutput| (r.rects.0.max.x, r.rects.1.min.x, r.rects.1.width());
    match (out.stacked, w, h) {
        (false, Some(a), Some(b)) => Some([col(a), col(b)]),
        _ => None,
    }
}
