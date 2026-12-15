//! The Trim and Extend tool.
use super::*;
use patiocnc_core::ids::ObjectId;

pub(super) enum TrimHover {
    Trim(ObjectId, patiocnc_core::trim::TrimPlan),
    Extend(ObjectId, patiocnc_core::trim::ExtendPlan),
    Nothing,
}

/// What a click at `w` would trim or extend: the shape nearest the pointer (open ones only when extending).
pub(super) fn trim_hover(app: &App, w: [f64; 2], tol: f64) -> Option<TrimHover> {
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
pub(super) fn trim_click(
    doc: &mut crate::app::Document,
    trim_extend: bool,
    w: [f64; 2],
    tol: f64,
) -> bool {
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
