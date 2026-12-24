//! Edits that generated shapes follow (Ext 5a): the transaction side of the generator coordinator (`crate::generators`).
//!
//! The originating edit runs on a working copy, the coordinator regenerates what it touched on that same copy, and the
//! difference becomes one batch of typed changes: one undo step (or one frame of the open gesture) holds the edit and what
//! followed it. Undo and redo replay those changes and never run a generator. When the coordinator refuses (a cycle, a
//! bound, a failed generator, cancellation) nothing is applied, the edit included.
//!
//! Heavy work runs off the GUI thread in two halves: [`plan_edit`] stages the edit and its regeneration on a snapshot of a
//! given edit version, then [`commit_plan`] applies it as one step only when the document is still at that version; a
//! stale or cancelled plan changes nothing.
use std::sync::atomic::AtomicBool;

use super::fit_joints::SetAt;
use super::Outcome;
use crate::document::edit::{Change, EditError};
use crate::document::{Changed, Document};
use crate::generators::{
    follow_edit, CoordError, DynGenerator, Limits, Regenerated, Request, REGISTRY,
};
use crate::model::ProjectData;
use crate::parts::lift;
use crate::tools::ToolContext;

/// What an edit followed by regeneration returns: the edit's own value and what was regenerated, or why nothing changed.
pub type Followed<R> = Outcome<Result<(R, Regenerated), CoordError>>;

/// Runs `f` on the document's working copy and then the generators it touched, and applies both as one step or
/// (`continuous`) a frame of the open gesture. When the coordinator refuses, nothing changes and the reason comes back.
pub(crate) fn run_following<R>(
    doc: &mut Document,
    registry: &[&dyn DynGenerator],
    label: Option<&str>,
    continuous: bool,
    requested: &[Request],
    f: impl FnOnce(&mut ProjectData) -> R,
) -> Result<Followed<R>, EditError> {
    if !continuous {
        doc.end_continuous();
    }
    let mut w = doc.take_working_copy();
    let r = f(&mut w);
    let never = AtomicBool::new(false);
    let report = match follow_edit(
        registry,
        doc.data(),
        &mut w,
        requested,
        &never,
        Limits::default(),
    ) {
        Ok(report) => report,
        // the working copy holds the edit: it is dropped, so the next command clones the project again
        Err(e) => {
            return Ok(Outcome {
                value: Err(e),
                changed: Changed::default(),
                revision: doc.edit_ver(),
            })
        }
    };
    if continuous && w == *doc.data() {
        doc.keep_equal_working_copy(w);
        return Ok(Outcome {
            value: Ok((r, report)),
            changed: Changed::default(),
            revision: doc.edit_ver(),
        });
    }
    let kept = super::settle(doc.data(), &mut w);
    let changes = crate::document::derive_changes(doc.data(), &w);
    let changed = if continuous {
        doc.apply_continuous(label, changes)?
    } else {
        doc.apply(label, changes)?
    };
    if !kept {
        doc.note_followed(super::with_order(None, false), continuous);
    }
    doc.keep_working_copy(w);
    Ok(Outcome {
        value: Ok((r, report)),
        changed,
        revision: doc.edit_ver(),
    })
}

/// Regenerates the sets `keys` on request (explicit regeneration, `generators::Mode::Explicit` included), each with its
/// saved settings or new ones (`Request::params`, checked against the generator's form and saved with the set), and every
/// automatic set that reads their shapes, as one undo step named `label`. Sets already up to date change nothing and make no
/// step; when the coordinator refuses, nothing changes and the reason comes back.
pub fn regenerate(
    doc: &mut Document,
    label: Option<&str>,
    keys: &[Request],
) -> Result<Outcome<Result<Regenerated, CoordError>>, EditError> {
    regenerate_with(doc, REGISTRY, label, keys)
}

/// [`regenerate`] over `registry`.
pub(crate) fn regenerate_with(
    doc: &mut Document,
    registry: &[&dyn DynGenerator],
    label: Option<&str>,
    keys: &[Request],
) -> Result<Outcome<Result<Regenerated, CoordError>>, EditError> {
    let o = run_following(doc, registry, label, false, keys, |_| ())?;
    Ok(Outcome {
        value: o.value.map(|((), r)| r),
        changed: o.changed,
        revision: o.revision,
    })
}

/// The box the selection is ("Edit box", Ext 5h): shapes of one box the Box tool made, in the drawing, and nothing else. Its
/// group and the Box form's values it was made with (a value the record lacks or this project refuses takes the default).
pub fn selected_box(
    d: &ProjectData,
    sel: &crate::selection::Selection,
) -> Option<(i64, crate::settings::Values)> {
    use crate::model::Generated;
    let g = crate::commands::fit_joints::selected_set(d, sel, |g| {
        matches!(g.generated, Some(Generated::Box(_)))
    })?;
    let Some(Generated::Box(rec)) = &g.generated else {
        return None;
    };
    let ctx = crate::settings::FieldContext { tools: &d.tools };
    let v = crate::settings::Values::from_saved(crate::tools::boxes::FIELDS, &rec.settings, &ctx);
    Some((g.id, v))
}

/// [`selected_box`] with the box also in a group.
pub fn selected_box_at(ctx: &ToolContext) -> Option<(SetAt, crate::settings::Values)> {
    super::fit_joints::set_at(ctx, selected_box)
}

/// Edit box: the box `at` made again with the Box form's `values`, which it keeps from then on; one undo step.
/// Its plates stay where they are (each one found where it stands now); a plate changed by hand leaves the box. Returns the
/// note: what could not be made again, or why nothing changed.
pub fn edit_box(
    doc: &mut Document,
    at: impl Into<SetAt>,
    values: &crate::settings::Values,
) -> Result<Outcome<Option<String>>, EditError> {
    let SetAt { scope, key } = at.into();
    let request = Request {
        key: crate::generators::InstanceKey {
            generator: crate::generators::boxes::BOXES.descriptor().id,
            scope,
            key,
        },
        params: Some(values.clone()),
    };
    let o = regenerate(doc, Some(crate::i18n::tr("Edit box")), &[request])?;
    Ok(Outcome {
        value: match o.value {
            Ok(r) => r.note(),
            Err(e) => Some(e.to_string()),
        },
        changed: o.changed,
        revision: o.revision,
    })
}

/// The relief built from shapes (Ext 5j): its record's group, the settings it was built with, and why it is out of date with
/// its shapes, if it is. None when the project's relief was not built from shapes (or no longer names them).
pub fn shapes_relief(
    d: &ProjectData,
) -> Option<(i64, crate::reliefshapes::Params, Option<String>)> {
    use crate::generators::relief::{record_params, RELIEFS};
    d.relief.as_ref()?;
    let (g, r) = d.groups.iter().find_map(|g| match &g.generated {
        Some(crate::model::Generated::ReliefShapes(r)) => Some((g, r)),
        _ => None,
    })?;
    let stale = RELIEFS.stale(d, crate::generators::SetScope::Drawing, g.id);
    Some((g.id, record_params(r), stale))
}

/// Relief from shapes, Build: the relief of the closed shapes of `sel`, each raised as `p` says, replacing the project's
/// relief, with its recipe saved (a shape group of its own holding the record, Ext 5j) so it can be rebuilt and edited. One
/// step. Returns why nothing was made, if so.
pub fn build_relief(
    doc: &mut Document,
    sel: &crate::selection::Selection,
    p: &crate::reliefshapes::Params,
) -> Result<Outcome<Result<(), String>>, EditError> {
    let d = doc.data();
    let lifted = lift::needs(d, sel).then(|| lift::lift(d, sel));
    let (d, sel) = match &lifted {
        Some(Err(why)) => {
            return Ok(Outcome {
                value: Err(crate::i18n::tr(why).to_string()),
                changed: Changed::default(),
                revision: doc.edit_ver(),
            })
        }
        Some(Ok(l)) => (&l.data, &l.selection),
        None => (d, sel),
    };
    let shapes: Vec<&crate::model::LoopData> = crate::ids::positions(d, sel)
        .into_iter()
        .filter_map(|i| d.loops.get(i))
        .collect();
    let rel = match crate::reliefshapes::from_shapes(&shapes, p, crate::i18n::tr("Shapes")) {
        Ok(rel) => rel,
        Err(e) => {
            return Ok(Outcome {
                value: Err(e),
                changed: Changed::default(),
                revision: doc.edit_ver(),
            })
        }
    };
    let rec = crate::generators::relief::record(&shapes, p, &d.loops);
    super::run(doc, Some(crate::i18n::tr("Relief from shapes")), move |d| {
        // one relief per project: the recipe of the one it replaces goes with it
        d.groups
            .retain(|g| !matches!(g.generated, Some(crate::model::Generated::ReliefShapes(_))));
        let id = d.groups.iter().map(|g| g.id).max().unwrap_or(0).max(0) + 1;
        d.groups.push(crate::model::ShapeGroup {
            id,
            name: crate::i18n::tr("Relief from shapes").to_string(),
            locked: false,
            text: None,
            linked: None,
            generated: Some(crate::model::Generated::ReliefShapes(rec)),
        });
        d.relief = Some(rel);
        Ok(())
    })
}

fn relief_request(d: &ProjectData, p: Option<&crate::reliefshapes::Params>) -> Option<Request> {
    use crate::generators::relief::{values_of, RELIEFS};
    let (key, ..) = shapes_relief(d)?;
    Some(Request {
        key: crate::generators::InstanceKey::drawing(RELIEFS.descriptor().id, key),
        params: p.map(values_of),
    })
}

fn not_from_shapes() -> String {
    crate::i18n::tr("The relief was not built from shapes.").to_string()
}

/// Rebuild: the relief built from shapes made again from its shapes as they are now, with its saved settings or `p` (which
/// it then keeps), as one step. Returns why it could not be, if so.
pub fn rebuild_relief(
    doc: &mut Document,
    p: Option<&crate::reliefshapes::Params>,
) -> Result<Outcome<Option<String>>, EditError> {
    let Some(request) = relief_request(doc.data(), p) else {
        return Ok(Outcome {
            value: Some(not_from_shapes()),
            changed: Changed::default(),
            revision: doc.edit_ver(),
        });
    };
    let o = regenerate(doc, Some(crate::i18n::tr("Rebuild relief")), &[request])?;
    Ok(Outcome {
        value: match o.value {
            Ok(r) => r.note(),
            Err(e) => Some(e.to_string()),
        },
        changed: o.changed,
        revision: o.revision,
    })
}

/// [`rebuild_relief`] staged on `snapshot` (edit version `revision`) off the GUI thread, for [`commit_plan`]; `cancel` stops
/// it (a newer request).
pub fn plan_relief_rebuild(
    snapshot: &ProjectData,
    revision: u64,
    p: Option<&crate::reliefshapes::Params>,
    cancel: &AtomicBool,
) -> Result<StagedPlan, String> {
    let request = relief_request(snapshot, p).ok_or_else(not_from_shapes)?;
    plan_edit(snapshot, revision, &[request], cancel, |_| ()).map_err(|e| e.to_string())
}

/// Keep as built: the relief built from shapes counts as up to date with its shapes as they are now, without rebuilding it
/// (its fingerprint is taken again). One step; nothing when it is up to date.
pub fn keep_relief_as_built(doc: &mut Document) -> Result<Outcome<()>, EditError> {
    super::run(doc, Some(crate::i18n::tr("Keep relief as built")), |d| {
        use crate::generators::relief::{inputs, sources};
        let mut groups = d.groups.clone();
        for g in &mut groups {
            if let Some(crate::model::Generated::ReliefShapes(r)) = &mut g.generated {
                r.inputs = inputs(&sources(d, r), r);
            }
        }
        d.groups = groups;
    })
}

/// An edit and what followed it, worked out on a snapshot of edit version `revision`, ready for [`commit_plan`].
#[derive(Clone, Debug)]
pub struct StagedPlan {
    pub revision: u64,
    changes: Vec<Change>,
    /// Whether the cutting order stays (`settle`).
    kept_order: bool,
    pub report: Regenerated,
}

impl StagedPlan {
    /// True when committing it would change nothing.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// Stages `edit` on a copy of `snapshot` (the project at edit version `revision`, `Document::edit_snapshot`), regenerates
/// what it touched and what `requested` names, and returns the typed changes for [`commit_plan`]. Safe to run on a worker
/// thread: it reads only the snapshot. Cancelled (`cancel` set, checked between generated sets and by the generators) or
/// refused, it returns the reason and stages nothing.
pub fn plan_edit(
    snapshot: &ProjectData,
    revision: u64,
    requested: &[Request],
    cancel: &AtomicBool,
    edit: impl FnOnce(&mut ProjectData),
) -> Result<StagedPlan, CoordError> {
    plan_edit_with(
        REGISTRY,
        snapshot,
        revision,
        requested,
        cancel,
        Limits::default(),
        edit,
    )
}

/// [`plan_edit`] over `registry`, within `limits`.
pub(crate) fn plan_edit_with(
    registry: &[&dyn DynGenerator],
    snapshot: &ProjectData,
    revision: u64,
    requested: &[Request],
    cancel: &AtomicBool,
    limits: Limits,
    edit: impl FnOnce(&mut ProjectData),
) -> Result<StagedPlan, CoordError> {
    let mut w = snapshot.clone();
    edit(&mut w);
    let report = follow_edit(registry, snapshot, &mut w, requested, cancel, limits)?;
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(CoordError::Cancelled);
    }
    let kept_order = super::settle(snapshot, &mut w);
    Ok(StagedPlan {
        revision,
        kept_order,
        changes: crate::document::derive_changes(snapshot, &w),
        report,
    })
}

/// Applies `plan` as one undo step, only when the document is still at the edit version it was staged for: otherwise
/// nothing changes and [`CoordError::Stale`] comes back (stage it again from the current project).
pub fn commit_plan(
    doc: &mut Document,
    label: Option<&str>,
    plan: StagedPlan,
) -> Result<Outcome<Result<Regenerated, CoordError>>, EditError> {
    // closing an open gesture can change the project: compare after it
    doc.end_continuous();
    let now = doc.edit_ver();
    if now != plan.revision {
        return Ok(Outcome {
            value: Err(CoordError::Stale {
                planned: plan.revision,
                now,
            }),
            changed: Changed::default(),
            revision: now,
        });
    }
    let changed = doc.apply(label, plan.changes)?;
    if !plan.kept_order {
        doc.note_followed(super::with_order(None, false), false);
    }
    Ok(Outcome {
        value: Ok(plan.report),
        changed,
        revision: doc.edit_ver(),
    })
}
