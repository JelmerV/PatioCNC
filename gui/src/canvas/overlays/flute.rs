//! The paths of Flute operations while there is no toolpath to show them (`toolpath::flute_lines`, worked out once per document
//! version before painting: `App::flute_paths`): the line the tool weaves over each path, in the operation's colour and fainter
//! where the pattern lifts the tool out of the stock, and in Operations a tag at the end of each path of the operation on hand its
//! depth profile is read from, so what *Flip* did is seen on the drawing.
use super::OverlayFrame;
use crate::app::App;
use crate::theme::op_color;
use eframe::egui::{self, Pos2, Rect, Stroke, Vec2};
use patiocnc_core::flute::Profile;
use patiocnc_core::i18n::tr;
use patiocnc_core::model::Operation;
use patiocnc_core::workflow::Step;
use std::collections::BTreeSet;

/// Whether the toolpath on screen shows operation `op` as it is now: it is drawn, it has the operation and no change since has made
/// it out of date (`stale`, indices into the project it was made from).
pub(super) fn has_toolpath(app: &App, op: &Operation, stale: Option<&BTreeSet<usize>>) -> bool {
    let tp = &app.tp.state;
    app.canvas.overlays.toolpath
        && tp.output.is_some()
        && tp
            .out_from
            .as_ref()
            .and_then(|d| d.ops.iter().position(|o| o.id == op.id))
            .is_some_and(|k| stale.is_none_or(|s| !s.contains(&k)))
}

pub(super) fn paint(f: &OverlayFrame) {
    let Some(ops) = &f.prep.flute_paths else {
        return;
    };
    let (d, dark) = (f.app.doc.data(), f.app.ui.theme.dark);
    let view = f.frame.rect.expand(4.0);
    let stale = f.prep.stale.as_ref().map(|s| s.all());
    for lines in ops.iter() {
        let Some(op) = d.ops.get(lines.op) else {
            continue;
        };
        if !has_toolpath(f.app, op, stale.as_ref()) {
            let solo = f.app.canvas.solo_op.is_none_or(|id| id == op.id);
            let ink = op_color(lines.op, dark).gamma_multiply(if solo { 1.0 } else { 0.12 });
            for l in &lines.woven {
                weave(f, l, ink, view);
            }
        }
    }
    if f.app.ui.step == Step::Operations {
        for lines in ops.iter() {
            if let Some(op) = d.ops.get(lines.op).filter(|o| Some(o.id) == d.act) {
                tags(f, op, lines.op, &lines.ins);
            }
        }
    }
}

/// One path as the tool follows it, drawn in runs that are in the stock or out of it.
fn weave(f: &OverlayFrame, pts: &[[f64; 3]], ink: egui::Color32, view: Rect) {
    let mut run: Vec<Pos2> = Vec::new();
    let mut lifted = false;
    let mut bounds = Rect::NOTHING;
    let end = |run: &mut Vec<Pos2>, bounds: &mut Rect, lifted: bool| {
        if run.len() > 1 && view.intersects(*bounds) {
            let ink = if lifted {
                ink.gamma_multiply(0.35)
            } else {
                ink
            };
            f.painter
                .add(egui::Shape::line(run.clone(), Stroke::new(1.5_f32, ink)));
        }
        run.clear();
        *bounds = Rect::NOTHING;
    };
    for (i, p) in pts.iter().enumerate() {
        let q = f.to_s([p[0], p[1]]);
        let up = p[2] <= 0.0;
        if i > 0 && up != lifted {
            // the runs meet at the point where the tool comes out
            run.push(q);
            bounds.extend_with(q);
            end(&mut run, &mut bounds, lifted);
        }
        lifted = up;
        // points closer than half a pixel make no difference, but the last one closes the run
        if i + 1 == pts.len() || run.last().is_none_or(|l| l.distance(q) >= 0.5) {
            run.push(q);
            bounds.extend_with(q);
        }
    }
    end(&mut run, &mut bounds, lifted);
}

/// The tags at the ends the profile is read from: *In* of a taper, *Start* of a ramp. One that would cover another is left out.
fn tags(f: &OverlayFrame, op: &Operation, k: usize, ins: &[([f64; 2], [f64; 2])]) {
    let ramp =
        op.p.flute
            .as_ref()
            .is_some_and(|f| matches!(f.profile, Profile::Ramp { .. }));
    let theme = &f.app.ui.theme;
    let ink = op_color(k, theme.dark);
    let g = f.painter.layout_no_wrap(
        if ramp { tr("Start") } else { tr("In") }.into(),
        egui::FontId::proportional(11.0),
        ink,
    );
    let size = g.size() + Vec2::new(8.0, 4.0);
    let mut placed: Vec<Rect> = Vec::new();
    for (at, away) in ins {
        let p = f.to_s(*at);
        if !f.frame.rect.contains(p) {
            continue;
        }
        let dir = Vec2::new(away[0] as f32, -away[1] as f32);
        // beyond the end of the path, clear of it whichever way it runs
        let reach = 7.0 + (dir.x.abs() * size.x + dir.y.abs() * size.y) / 2.0;
        let r = Rect::from_center_size(p + dir * reach, size);
        if placed.iter().any(|o| o.intersects(r)) {
            continue;
        }
        f.painter.rect(
            r,
            crate::theme::radius::S,
            theme.view(),
            Stroke::new(1.0_f32, ink),
            egui::StrokeKind::Inside,
        );
        f.painter
            .galley(r.center() - g.size() / 2.0, std::sync::Arc::clone(&g), ink);
        f.painter.circle_filled(p, 2.5, ink);
        placed.push(r);
    }
}
