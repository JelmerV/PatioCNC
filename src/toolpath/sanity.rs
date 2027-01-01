//! What a project may hold before generation starts (`pipeline::resolve_job`).
use super::note::{Note, NoteCode};
use super::GenError;
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;
use crate::opkind::Setting;

/// Refuses an inlay whose shapes are repeated: its plug follows one pocket.
pub(crate) fn inlays_placed_once(data: &ProjectData) -> Result<(), GenError> {
    let conflicts = crate::parts::inlay_conflicts(data);
    conflicts.into_iter().next().map_or(Ok(()), |(k, why)| {
        Err(GenError::failed(NoteCode::InlayPlacement, why).for_op(k, data.ops[k].id))
    })
}

/// Numbers no machine could use: a damaged or hand-edited project file can hold them, and they would make the generator run for
/// hours, use all the memory or write infinite times. They are refused with a message instead.
pub(super) fn sanity(data: &ProjectData) -> Result<(), GenError> {
    let refused = |text: String| Err(GenError::failed(NoteCode::OutOfRange, text));
    let ok = |v: f64, max: f64| v.is_finite() && v.abs() <= max;
    let st = &data.stock;
    if !(ok(st.w, 1e5) && ok(st.h, 1e5) && ok(st.t, 1e5)) {
        return refused(tr("The stock size is out of range (up to 100 m).").into());
    }
    if !ok(data.job.safe, 1e4) {
        return refused(tr("The safe height is out of range.").into());
    }
    if !data
        .machine
        .as_ref()
        .and_then(|m| m.park)
        .is_none_or(|p| ok(p, 1e4))
    {
        return refused(tr("The machine's parking height is out of range.").into());
    }
    for t in &data.tools {
        if !(ok(t.dia, 1e3)
            && ok(t.pd, 1e4)
            && ok(t.so, 1e4)
            && ok(t.feed, 1e6)
            && ok(t.plunge, 1e6)
            && ok(t.rpm, 1e6))
        {
            return refused(tr_f(
                "Tool {v}: a value is out of range.",
                &[("v", &(if t.name.is_empty() { &t.id } else { &t.name }))],
            ));
        }
    }
    if data
        .loops
        .iter()
        .any(|l| l.pts.iter().any(|v| !ok(*v as f64, 1e9)))
    {
        return refused(tr("A shape has a point far outside any work area.").into());
    }
    for (k, o) in data.ops.iter().enumerate() {
        if !ok(o.p.depth, 1e4) || o.p.through_offset.is_some_and(|v| !ok(v, 1e4)) {
            let why = tr_f(
                "Operation {n}: the depth is out of range. Set it again.",
                &[("n", &(k + 1))],
            );
            let note = Note::error(NoteCode::OutOfRange, why).setting(Setting::Depth);
            return Err(GenError::from(note).for_op(k, o.id));
        }
    }
    Ok(())
}
