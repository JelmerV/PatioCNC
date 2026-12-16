//! Holding tabs, automatic and manual, on the outlines of the operations that have them; while tabs are placed, the tab
//! under the pointer and where a click would put a new one.
use super::OverlayFrame;
use crate::canvas::tabs::{hovered_tab, nearest_outline, part_tab_marks, TAB_REACH_PX};
use crate::theme::op_color;
use eframe::egui::{Color32, Stroke};
use patiocnc_core::opkind::OpKind;

/// Where a holding tab is drawn: its point on the outline and the outline's direction there.
type TabSpot = ([f64; 2], [f64; 2]);

pub(super) fn paint(f: &OverlayFrame) {
    let (app, painter) = (f.app, f.painter);
    let d = app.doc.data();
    let th = app.ui.theme;
    let editing_tabs = f.inter.editing_tabs;
    let hover_w = f.frame.hover_w;
    let hov_tab = editing_tabs.and_then(|id| hover_w.and_then(|w| hovered_tab(app, id, w)));
    for (k, o) in d.ops.iter().enumerate() {
        if !o.p.tabs || !matches!(o.p.kind, OpKind::Outside | OpKind::Inside | OpKind::Online) {
            continue;
        }
        // manual tabs follow their shapes; automatic ones sit where the generated toolpath really leaves them (an estimate while it is
        // being regenerated); the copies of live arrays have theirs too, each on its own copy
        let marks: Option<Vec<[f64; 2]>> = app
            .tp
            .state
            .output
            .as_ref()
            .filter(|_| !app.gen_stale())
            .map(|out| {
                out.tab_marks
                    .iter()
                    .filter(|m| m.op == k)
                    .map(|m| m.mid)
                    .collect()
            });
        let items = patiocnc_core::arrays::tab_spots(d, k, marks.as_deref());
        let editing = editing_tabs == Some(o.id);
        let col = op_color(k, th.dark);
        let half = o.p.tab_w.unwrap_or(5.0) / 2.0;
        // the operation's own tabs, then (manual tabs only) those its Parts hold, on every instance
        let mut marks: Vec<(crate::app::TabRef, Option<TabSpot>)> = items
            .into_iter()
            .enumerate()
            .map(|(i, it)| (crate::app::TabRef::Own(i), it))
            .collect();
        if o.p.tab_pts.is_some() {
            marks.extend(
                part_tab_marks(d, o.id)
                    .into_iter()
                    .map(|(r, q, t)| (r, Some((q, t)))),
            );
        }
        for (tref, item) in marks.iter() {
            let Some((t, tang)) = item else { continue };
            let (a, b) = (
                f.to_s([t[0] - tang[0] * half, t[1] - tang[1] * half]),
                f.to_s([t[0] + tang[0] * half, t[1] + tang[1] * half]),
            );
            let hot = editing && hov_tab == Some(*tref);
            painter.line_segment(
                [a, b],
                Stroke::new(
                    if editing { 10.0_f32 } else { 9.0 },
                    Color32::WHITE.gamma_multiply(0.95),
                ),
            );
            painter.line_segment(
                [a, b],
                Stroke::new(
                    if editing { 6.0_f32 } else { 5.5 },
                    if hot { th.accent() } else { col },
                ),
            );
            if editing {
                painter.circle(
                    f.to_s(*t),
                    4.0,
                    Color32::WHITE,
                    Stroke::new(1.5_f32, if hot { th.accent() } else { col }),
                );
            }
        }
    }
    if let (Some(id), Some(w)) = (editing_tabs, hover_w) {
        if hov_tab.is_none() && app.canvas.tab_drag.is_none() {
            if let Some((_, q, dist, tang)) = nearest_outline(app, id, w) {
                if dist * app.canvas.scale as f64 <= TAB_REACH_PX {
                    let half = d
                        .ops
                        .iter()
                        .find(|o| o.id == id)
                        .and_then(|o| o.p.tab_w)
                        .unwrap_or(5.0)
                        / 2.0;
                    let (a, b) = (
                        f.to_s([q[0] - tang[0] * half, q[1] - tang[1] * half]),
                        f.to_s([q[0] + tang[0] * half, q[1] + tang[1] * half]),
                    );
                    painter.line_segment(
                        [a, b],
                        Stroke::new(6.0_f32, th.accent().gamma_multiply(0.45)),
                    );
                }
            }
        }
    }
}
