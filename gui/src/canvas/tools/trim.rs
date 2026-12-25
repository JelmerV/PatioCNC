//! The Trim and Extend tool: a click removes the part of a shape up to the nearest crossings, or runs an open end on to the next
//! shape (Extend, in the options bar).
use super::{CanvasEvent, Hooks, ToolFrame};
use crate::app::App;
use eframe::egui::{self, Color32, Stroke, Vec2};
use patiocnc_core::i18n::tr;
use patiocnc_core::model::LoopData;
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
        match trim_click(&mut app.doc, app.canvas.shapes.trim_extend, w, tol) {
            Ok(true) => app.after_doc_edit(),
            Ok(false) => {}
            Err(why) => app.say(crate::app::Level::Warning, tr(why).to_string()),
        }
    }
}

/// What a click here would do: the piece that goes in red, the run-on in green, or why nothing would happen.
fn paint(app: &App, painter: &egui::Painter, f: &ToolFrame, _: Option<[f64; 2]>) {
    let Some(w) = f.hover else { return };
    let to_s = |p: [f64; 2]| f.view.w2s(p);
    let hint = |m: &str| {
        painter.text(
            to_s(w) + Vec2::new(12.0, 14.0),
            egui::Align2::LEFT_TOP,
            m,
            egui::FontId::proportional(12.0),
            app.ui.theme.hud(),
        );
    };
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
            hint(m);
        }
        Some(TrimHover::Refused(why)) => hint(tr(why)),
        None => {}
    }
}

enum TrimHover {
    Trim(LoopData, patiocnc_core::trim::TrimPlan),
    Extend(LoopData, patiocnc_core::trim::ExtendPlan),
    Nothing,
    /// The nearest shape is in a group that cannot be changed from outside: why.
    Refused(&'static str),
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
    let d = doc.data();
    let loops = &*patiocnc_core::commands::trim::in_view(doc);
    let own = d.loops.len();
    let (t, id) = loops
        .iter()
        .enumerate()
        .filter(|(_, l)| !shapes::is_point(l) && (!trim_extend || !l.closed()))
        // a hidden shape cannot be seen to be trimmed, and a locked one is not to be changed
        .filter(|(i, l)| {
            !d.shape_hidden(l)
                && !doc.loop_locked_ref(l)
                && (*i >= own || patiocnc_core::why::reshape(d, l).is_none())
        })
        .map(|(i, l)| (i, l.id, shapes::dist_to_loop(l, w)))
        .filter(|(_, _, d)| *d <= tol)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(i, id, _)| (i, id))?;
    let shape = match patiocnc_core::commands::trim::from_group(doc, id) {
        None => loops.get(t)?.clone(),
        Some(Ok(l)) => l,
        Some(Err(why)) => return Some(TrimHover::Refused(why)),
    };
    let plan = if trim_extend {
        patiocnc_core::trim::plan_extend(loops, t, w).map(|p| TrimHover::Extend(shape, p))
    } else {
        patiocnc_core::trim::plan_trim(loops, t, w).map(|p| TrimHover::Trim(shape, p))
    };
    Some(plan.unwrap_or(TrimHover::Nothing))
}

/// Applies a Trim or Extend click directly to `doc`; returns `true` when the document changed, or why the shape cannot be changed.
fn trim_click(
    doc: &mut crate::app::Document,
    trim_extend: bool,
    w: [f64; 2],
    tol: f64,
) -> Result<bool, &'static str> {
    use patiocnc_core::commands::trim;
    let done = match trim_hover_doc(doc, trim_extend, w, tol) {
        Some(TrimHover::Trim(l, plan)) => {
            let pieces = patiocnc_core::trim::trimmed_shapes(&l, &plan);
            trim::trim(doc, l.id, pieces)
        }
        Some(TrimHover::Extend(l, plan)) => {
            trim::extend(doc, l.id, patiocnc_core::trim::extended_shape(&l, &plan))
        }
        Some(TrimHover::Refused(why)) => return Err(why),
        Some(TrimHover::Nothing) | None => return Ok(false),
    };
    Ok(done.is_ok_and(|o| o.changed.any()))
}
