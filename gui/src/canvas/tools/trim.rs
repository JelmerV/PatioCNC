//! The Trim and Extend tool: a click removes the part of a shape up to the nearest crossings, or runs an open end on to the next
//! shape (Extend, in the options bar).
use super::{CanvasEvent, Hooks, ToolFrame};
use crate::app::App;
use eframe::egui::{self, Color32, Stroke, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::shapes;

pub(super) const HOOKS: Hooks = Hooks {
    event,
    key: |_, _| {},
    hover: |_, _, _, _| None,
    cursor: |_, _| None,
    cancel: |_| false,
    preview: |_, _, _, _, _| None,
    paint,
    hint: |app| {
        if app.canvas.shapes.trim_extend {
            tr("Click near an open end to run it on to the next shape")
        } else {
            tr("Click the part to remove, up to the nearest crossings")
        }
    },
};

/// The reach of a click, 8 pixels.
fn reach(app: &App) -> f64 {
    8.0 / app.canvas.scale as f64
}

fn event(app: &mut App, f: &ToolFrame, e: CanvasEvent) {
    if let (CanvasEvent::Click { .. }, Some(w)) = (e, f.hover) {
        let tol = reach(app);
        if trim_click(&mut app.doc, app.canvas.shapes.trim_extend, w, tol) {
            app.after_doc_edit();
        }
    }
}

/// What a click here would do: the piece that goes in red, the run-on in green, or why nothing would happen.
fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, _: Option<[f64; 2]>) {
    let Some(w) = f.hover else { return };
    let to_s = |p: [f64; 2]| f.view.w2s(p);
    match trim_hover(app, w, reach(app)) {
        Some(TrimHover::Trim(_, plan)) => {
            painter.add(egui::Shape::line(
                plan.remove.iter().map(|q| to_s(*q)).collect(),
                Stroke::new(4.0_f32, Color32::from_rgb(220, 50, 47)),
            ));
        }
        Some(TrimHover::Extend(_, plan)) => {
            painter.line_segment(
                [to_s(plan.from), to_s(plan.to)],
                Stroke::new(3.0_f32, Color32::from_rgb(40, 160, 90)),
            );
            painter.circle_filled(to_s(plan.to), 4.0, Color32::from_rgb(40, 160, 90));
        }
        Some(TrimHover::Nothing) => {
            let m = if app.canvas.shapes.trim_extend {
                "nothing to run on to"
            } else {
                "nothing crosses here"
            };
            painter.text(
                to_s(w) + Vec2::new(12.0, 14.0),
                egui::Align2::LEFT_TOP,
                m,
                egui::FontId::proportional(12.0),
                app.ui.theme.hud(),
            );
        }
        None => {}
    }
}

enum TrimHover {
    Trim(ObjectId, patiocnc_core::trim::TrimPlan),
    Extend(ObjectId, patiocnc_core::trim::ExtendPlan),
    Nothing,
}

/// What a click at `w` would trim or extend: the shape nearest the pointer (open ones only when extending).
fn trim_hover(app: &App, w: [f64; 2], tol: f64) -> Option<TrimHover> {
    trim_hover_doc(&app.doc, app.canvas.shapes.trim_extend, w, tol)
}

fn trim_hover_doc(
    doc: &crate::app::Document,
    trim_extend: bool,
    w: [f64; 2],
    tol: f64,
) -> Option<TrimHover> {
    let loops = &doc.data().loops;
    let t = loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !shapes::is_point(l) && (!trim_extend || !l.closed()))
        // a hidden shape cannot be seen to be trimmed, and a locked one is not to be changed
        .filter(|(_, l)| {
            !doc.data().shape_hidden(l)
                && !doc.loop_locked_ref(l)
                && patiocnc_core::why::reshape(doc.data(), l).is_none()
        })
        .map(|(i, l)| (i, l.id, shapes::dist_to_loop(l, w)))
        .filter(|(_, _, d)| *d <= tol)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, id, _)| (i, id))?;
    Some(if trim_extend {
        match patiocnc_core::trim::plan_extend(loops, t.0, w) {
            Some(p) => TrimHover::Extend(t.1, p),
            None => TrimHover::Nothing,
        }
    } else {
        match patiocnc_core::trim::plan_trim(loops, t.0, w) {
            Some(p) => TrimHover::Trim(t.1, p),
            None => TrimHover::Nothing,
        }
    })
}

/// Applies a Trim or Extend click directly to `doc`; returns `true` when the document changed.
fn trim_click(doc: &mut crate::app::Document, trim_extend: bool, w: [f64; 2], tol: f64) -> bool {
    let hover = trim_hover_doc(doc, trim_extend, w, tol);
    let id = match &hover {
        Some(TrimHover::Trim(id, _)) | Some(TrimHover::Extend(id, _)) => *id,
        _ => return false,
    };
    let Some(t) =
        patiocnc_core::ids::positions(doc.data(), &patiocnc_core::selection::Selection::from([id]))
            .first()
            .copied()
    else {
        return false;
    };
    match hover {
        Some(TrimHover::Trim(_, plan)) => {
            let pieces = patiocnc_core::trim::trimmed_shapes(&doc.data().loops[t], &plan);
            patiocnc_core::commands::trim::trim(doc, id, pieces).is_ok_and(|o| o.changed.any())
        }
        Some(TrimHover::Extend(_, plan)) => {
            let r = patiocnc_core::trim::extended_shape(&doc.data().loops[t], &plan);
            patiocnc_core::commands::trim::extend(doc, id, r).is_ok_and(|o| o.changed.any())
        }
        _ => false,
    }
}
