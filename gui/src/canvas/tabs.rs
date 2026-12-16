//! Placing holding tabs by hand on an operation's outline.
use super::*;
use crate::app::TabRef;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::parts;

// ------------------------------------------------------------------- manual holding tabs

/// How close (screen pixels) the pointer must be to an outline to add a tab there.
pub(super) const TAB_REACH_PX: f64 = 16.0;

/// Where a new tab would go: on a top-level shape, or on a Part's shape as one instance places it (the Part then holds the tab and
/// every instance shows it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Near {
    Top(patiocnc_core::ids::ObjectId),
    Feature { shape: ObjectId, inst: ObjectId },
}

/// Closest point on the closed shapes of operation `op_id`, placed Parts included: (where, point, distance, direction).
pub(super) fn nearest_outline(
    app: &App,
    op_id: OperationId,
    w: [f64; 2],
) -> Option<(Near, [f64; 2], f64, [f64; 2])> {
    let d = app.doc.data();
    let top = d
        .loops
        .iter()
        .filter(|l| l.uses_operation(op_id) && l.closed())
        .filter_map(|l| {
            shapes::nearest_on_loop(l, w).map(|(q, dist, t)| (Near::Top(l.id), q, dist, t))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2));
    let feature = parts::nearest_feature(d, op_id, w).and_then(|(shape, inst, _, _)| {
        let placed = parts::feature_world(d, shape, inst)?;
        shapes::nearest_on_loop(&placed, w)
            .map(|(q, dist, t)| (Near::Feature { shape, inst }, q, dist, t))
    });
    [top, feature]
        .into_iter()
        .flatten()
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// The manual tabs that Parts hold for operation `op_id`, on every shown instance: (tab, point, outline direction).
pub(super) fn part_tab_marks(
    d: &patiocnc_core::model::ProjectData,
    op_id: OperationId,
) -> Vec<(TabRef, [f64; 2], [f64; 2])> {
    parts::placed_tabs(d, op_id)
        .into_iter()
        .filter_map(|t| {
            let s = d
                .parts
                .iter()
                .find(|p| p.id == t.part)?
                .tabs
                .get(t.index)?
                .s;
            let placed = parts::feature_world(d, s, t.instance)?;
            shapes::nearest_on_loop(&placed, t.at).map(|(q, _, tang)| {
                (
                    TabRef::Part {
                        part: t.part,
                        index: t.index,
                    },
                    q,
                    tang,
                )
            })
        })
        .collect()
}

/// The placed tab under the pointer, if any: one of the operation's own, or a Part's on any of its instances.
pub(super) fn hovered_tab(app: &App, op_id: OperationId, w: [f64; 2]) -> Option<TabRef> {
    let d = app.doc.data();
    let s = app.canvas.scale as f64;
    let own = d
        .ops
        .iter()
        .find(|o| o.id == op_id)?
        .p
        .tab_pts
        .as_ref()?
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            shapes::tab_resolve(&d.loops, op_id, t).map(|(q, _)| (TabRef::Own(i), q))
        });
    let held = part_tab_marks(d, op_id).into_iter().map(|(r, q, _)| (r, q));
    own.chain(held)
        .map(|(r, q)| (r, (q[0] - w[0]).hypot(q[1] - w[1]) * s))
        .filter(|(_, d)| *d < 11.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| r)
}

/// Small bar shown while tabs are being placed.
pub(super) fn tab_bar(ctx: &egui::Context, app: &mut App, rect: Rect) {
    let Some(id) = app.canvas.tab_edit else {
        return;
    };
    let n = app
        .doc
        .data()
        .ops
        .iter()
        .find(|o| o.id == id)
        .and_then(|o| o.p.tab_pts.as_ref())
        .map_or(0, |v| v.len())
        + parts::part_tab_count(app.doc.data(), id);
    let k = app
        .doc
        .data()
        .ops
        .iter()
        .position(|o| o.id == id)
        .map_or(0, |k| k + 1);
    let mut done = false;
    let _bar = egui::Area::new(egui::Id::unique("tabbar"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min + Vec2::new(10.0, 66.0 + app.canvas.palette_extra))
        .show(ctx, |ui| {
            crate::theme::components::floating_bar(ui)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(patiocnc_core::i18n::tr_nf(
                            n as u64,
                            "Placing tabs for operation {k} · {n} tab",
                            "Placing tabs for operation {k} · {n} tabs",
                            &[("k", &k)],
                        ));
                        ui.add_space(6.0);
                        if crate::icons::icon_text_button(
                            ui,
                            Icon::Check,
                            patiocnc_core::i18n::tr("Done"),
                            patiocnc_core::i18n::tr("Stop placing tabs (Esc)"),
                            None,
                        )
                        .clicked()
                        {
                            done = true;
                        }
                    });
                });
        });
    app.canvas.bars_bottom = app.canvas.bars_bottom.max(_bar.response.rect.bottom());
    if done {
        app.canvas.tab_edit = None;
    }
}
