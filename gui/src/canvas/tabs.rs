//! Placing holding tabs by hand on an operation's outline.
use super::*;
use crate::app::TabRef;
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
    Feature { shape: u64, inst: u64 },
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
                .find(|p| p.id.get() == t.part)?
                .tabs
                .get(t.index)?
                .s;
            let placed = parts::feature_world(d, s.get(), t.instance)?;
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

/// `pointer_w` is the pointer of the frame (where the button came up, on the frame of the release). A tab always stays on an outline:
/// that is not a snap the keys can turn off, and no grid or object snap applies to it.
#[allow(clippy::too_many_arguments)] // Canvas interaction helper taking per-frame pointer and view state
pub(super) fn tab_interaction(
    ctx: &egui::Context,
    app: &mut App,
    resp: &egui::Response,
    view: &View,
    op_id: OperationId,
    hover_w: Option<[f64; 2]>,
    pointer_w: Option<[f64; 2]>,
) {
    let prim = PointerButton::Primary;
    if resp.drag_started_by(prim) {
        if let Some(w) = ctx.input(|i| i.pointer.press_origin()).map(|p| view.s2w(p)) {
            app.canvas.tab_drag = hovered_tab(app, op_id, w);
        }
    }
    if resp.dragged_by(prim) || resp.drag_stopped_by(prim) {
        if let (Some(tab), Some(cur)) = (app.canvas.tab_drag, pointer_w) {
            match (tab, nearest_outline(app, op_id, cur)) {
                (TabRef::Own(i), Some((Near::Top(id), q, _, _))) => {
                    if let Some(anchor) = shapes::tab_anchor(&app.doc.data().loops, id, q) {
                        app.edit_continuous(None, |d| {
                            if let Some(t) = d
                                .ops
                                .iter_mut()
                                .find(|o| o.id == op_id)
                                .and_then(|o| o.p.tab_pts.as_mut())
                                .and_then(|v| v.get_mut(i))
                            {
                                *t = anchor;
                            }
                        });
                    }
                }
                // a Part's tab slides along the Part's shapes, on whichever instance the pointer is
                (TabRef::Part { part, index }, Some((Near::Feature { shape, inst }, q, _, _)))
                    if parts::instance(app.doc.data(), inst)
                        .is_some_and(|i| i.part.get() == part) =>
                {
                    app.edit_continuous(None, |d| {
                        parts::move_part_tab(d, part, index, shape, inst, q);
                    });
                }
                _ => {}
            }
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
    }
    if resp.drag_stopped_by(prim) {
        app.canvas.tab_drag = None;
    }
    if resp.clicked_by(prim) {
        if let Some(w) = hover_w {
            if hovered_tab(app, op_id, w).is_none() {
                if let Some((near, q, dist, _)) = nearest_outline(app, op_id, w) {
                    if dist * app.canvas.scale as f64 <= TAB_REACH_PX {
                        match near {
                            Near::Top(id) => {
                                if let Some(anchor) =
                                    shapes::tab_anchor(&app.doc.data().loops, id, q)
                                {
                                    app.edit(None, |d| {
                                        if let Some(v) = d
                                            .ops
                                            .iter_mut()
                                            .find(|o| o.id == op_id)
                                            .and_then(|o| o.p.tab_pts.as_mut())
                                        {
                                            v.push(anchor);
                                        }
                                    });
                                }
                            }
                            Near::Feature { shape, inst } => {
                                app.edit(None, |d| {
                                    parts::add_part_tab(d, op_id, shape, inst, q);
                                });
                            }
                        }
                    }
                }
            }
        }
    }
    if resp.clicked_by(PointerButton::Secondary) {
        match hover_w.and_then(|w| hovered_tab(app, op_id, w)) {
            Some(TabRef::Own(i)) => {
                app.edit(None, |d| {
                    if let Some(v) = d
                        .ops
                        .iter_mut()
                        .find(|o| o.id == op_id)
                        .and_then(|o| o.p.tab_pts.as_mut())
                    {
                        if i < v.len() {
                            v.remove(i);
                        }
                    }
                });
            }
            Some(TabRef::Part { part, index }) => {
                app.edit(None, |d| {
                    parts::remove_part_tab(d, part, index);
                });
            }
            None => app.ui.esc_request = true, // not on a tab: leave the mode, as Esc does
        }
    }
    if app.canvas.tab_drag.is_none() {
        if let Some(w) = hover_w {
            if hovered_tab(app, op_id, w).is_some() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            } else if nearest_outline(app, op_id, w)
                .is_some_and(|n| n.2 * app.canvas.scale as f64 <= TAB_REACH_PX)
            {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }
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
    let _bar = egui::Area::new(egui::Id::new("tabbar"))
        .order(egui::Order::Middle)
        .fixed_pos(rect.min + Vec2::new(10.0, 66.0 + app.canvas.palette_extra))
        .show(ctx, |ui| {
            crate::theme::components::floating_bar(ui)
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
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
