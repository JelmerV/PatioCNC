//! The numbers a project may hold before generation starts (`pipeline::resolve_job`).
use crate::i18n::{tr, tr_f};
use crate::model::ProjectData;

/// Numbers no machine could use: a damaged or hand-edited project file can hold them, and they would make the generator run for
/// hours, use all the memory or write infinite times. They are refused with a message instead.
pub(super) fn sanity(data: &ProjectData) -> Result<(), String> {
    let ok = |v: f64, max: f64| v.is_finite() && v.abs() <= max;
    let st = &data.stock;
    if !(ok(st.w, 1e5) && ok(st.h, 1e5) && ok(st.t, 1e5)) {
        return Err(tr("The stock size is out of range (up to 100 m).").into());
    }
    if !ok(data.job.safe, 1e4) {
        return Err(tr("The safe Z is out of range.").into());
    }
    if !data
        .machine
        .as_ref()
        .and_then(|m| m.park)
        .is_none_or(|p| ok(p, 1e4))
    {
        return Err(tr("The machine's parking height is out of range.").into());
    }
    for t in &data.tools {
        if !(ok(t.dia, 1e3)
            && ok(t.pd, 1e4)
            && ok(t.so, 1e4)
            && ok(t.feed, 1e6)
            && ok(t.plunge, 1e6)
            && ok(t.rpm, 1e6))
        {
            return Err(tr_f(
                "Tool {v}: a value is out of range.",
                &[(
                    "v",
                    &crate::unit_text::verbatim(if t.name.is_empty() { &t.id } else { &t.name }),
                )],
            ));
        }
    }
    if data
        .loops
        .iter()
        .any(|l| l.pts.iter().any(|v| !ok(*v as f64, 1e9)))
    {
        return Err(tr("A shape has a point far outside any work area.").into());
    }
    for o in &data.ops {
        if !ok(o.p.depth, 1e4) || o.p.through_offset.is_some_and(|v| !ok(v, 1e4)) {
            return Err(tr("An operation's depth is out of range.").into());
        }
    }
    Ok(())
}
