//! The cut direction on the canvas: a start marker naming the operation, its kind and its direction, and arrows along
//! its first pass (`path_cues`), for the operation hovered, selected or active, while the toolpath is up to date.
use crate::app::{App, View};
use eframe::egui::{self, Color32, Stroke, Vec2};
use patiocnc_core::i18n::{tr, tr_f};
pub fn draw(painter: &egui::Painter, view: &View, app: &App) {
    if !app.ui.prefs.show_cut_cues.unwrap_or(true) || app.gen_stale() {
        return;
    }
    let Some(out) = &app.tp.state.output else {
        return;
    };
    let mut focus = crate::hoverlink::ids(painter.ctx());
    if focus.is_empty() && !app.doc.selection().is_empty() {
        focus = app
            .doc
            .data()
            .loops
            .iter()
            .filter(|l| app.doc.selection().contains(&l.id))
            .flat_map(|l| l.ops.iter().copied())
            .collect();
    }
    if focus.is_empty() {
        focus.extend(app.canvas.solo_op.or(app.doc.data().act));
    }
    let step_mm = 90.0 / app.canvas.scale.max(0.05) as f64;
    let key = (app.tp.state.out_ver, step_mm.to_bits());
    let cid = egui::Id::unique("cutcues_memo");
    let cues: std::sync::Arc<Vec<patiocnc_core::path_cues::Cue>> = match painter.ctx().data(|d| {
        d.get_temp::<(
            (u64, u64),
            std::sync::Arc<Vec<patiocnc_core::path_cues::Cue>>,
        )>(cid)
    }) {
        Some((k, v)) if k == key => v,
        _ => {
            let v = std::sync::Arc::new(patiocnc_core::path_cues::cues(&out.moves, step_mm, 8));
            painter
                .ctx()
                .data_mut(|d| d.insert_temp(cid, (key, std::sync::Arc::clone(&v))));
            v
        }
    };
    let mut labels: Vec<egui::Rect> = Vec::new();
    for cue in cues.iter() {
        let Some(op) = app.doc.data().ops.get(cue.op) else {
            continue;
        };
        if !focus.contains(&op.id) {
            continue;
        }
        let p = view.w2s(cue.point);
        if !painter.clip_rect().shrink(10.0).contains(p) {
            continue;
        }
        let color = crate::theme::op_color(cue.op, app.ui.theme.dark);
        let d = Vec2::new(cue.direction[0] as f32, -cue.direction[1] as f32);
        let n = Vec2::new(-d.y, d.x);
        if cue.start {
            painter.circle_filled(p, 5.0, Color32::WHITE);
            painter.circle_stroke(p, 5.0, Stroke::new(2.0_f32, color));
            let kind = op.p.kind.label();
            // the direction the generator cuts: an unknown value climbs
            let direction = match op.p.cut_dir() {
                patiocnc_core::modes::CutDir::Climb => tr("Climb"),
                patiocnc_core::modes::CutDir::Conventional => tr("Conventional"),
            };
            let label = tr_f(
                "Start {n} · {kind} · {direction}",
                &[
                    ("n", &(cue.op + 1)),
                    ("kind", &kind),
                    ("direction", &direction),
                ],
            );
            let g = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), color);
            let rect = painter.clip_rect();
            let mut at = egui::pos2(
                (p.x + 9.0)
                    .min(rect.right() - g.size().x - 4.0)
                    .max(rect.left() + 4.0),
                (p.y + 9.0).min(rect.bottom() - g.size().y - 4.0),
            );
            for _ in 0..12 {
                let area =
                    egui::Rect::from_min_size(at - Vec2::splat(3.0), g.size() + Vec2::splat(6.0));
                let Some(overlap) = labels.iter().find(|r| r.intersects(area)) else {
                    break;
                };
                at.y = if overlap.bottom() + g.size().y + 9.0 < rect.bottom() {
                    overlap.bottom() + 6.0
                } else {
                    overlap.top() - g.size().y - 6.0
                };
            }
            let area =
                egui::Rect::from_min_size(at - Vec2::splat(3.0), g.size() + Vec2::splat(6.0));
            labels.push(area);
            painter.rect_filled(area, 3.0, app.ui.theme.view());
            painter.galley(at, g, color);
        } else {
            painter.line_segment(
                [p - d * 5.0 + n * 4.0, p + d * 5.0],
                Stroke::new(2.0_f32, color),
            );
            painter.line_segment(
                [p - d * 5.0 - n * 4.0, p + d * 5.0],
                Stroke::new(2.0_f32, color),
            );
        }
    }
}
