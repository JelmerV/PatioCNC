//! Fit joints commands (fit-joints plan J4), what the Fit joints tool (J5) calls: make a fitted set from selected closed
//! shapes, find the fitted set the selection is, and fit a set again with new settings. Each is one undo step; the shapes
//! that read the fitted ones follow in the same step. The generator that fits a set again when the stock's thickness
//! changes is `generators::fit_joints`.
use std::collections::BTreeSet;
use std::sync::Arc;

use super::Outcome;
use crate::document::edit::EditError;
use crate::document::Document;
use crate::fit_joints::Outcome as FeatureOutcome;
use crate::generators::fit_joints::{self as fitted, params_of};
use crate::generators::{Member, RegenError, RegenPlan, SetScope, REGISTRY};
use crate::i18n::{tr, tr_f};
use crate::ids::ObjectId;
use crate::model::{Generated, LoopData, ProjectData, ShapeGroup};
use crate::parts::lift::{self, Lifted};
use crate::selection::Selection;
use crate::settings::Values;
use crate::shapes::keep::Succession;
use crate::sheets::{self, Under};
use crate::tools::ToolContext;

pub use crate::generators::fit_joints::{FitParams, SetGroup, Target};

/// Where a generated set is, for the commands that make it again: its scope and its key there. A key alone is one in the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetAt {
    pub scope: SetScope,
    pub key: i64,
}

impl From<i64> for SetAt {
    fn from(key: i64) -> Self {
        let scope = SetScope::Drawing;
        Self { scope, key }
    }
}

/// The selection as a set is looked for in it: with the shapes of its groups loose, and of those the closed ones. `None` when it
/// holds none of a group, or one that cannot be changed from outside.
pub(crate) fn through_groups(ctx: &ToolContext) -> Option<(Arc<Lifted>, Selection)> {
    let l = ctx.lifted()?.ok()?;
    let closed = |s: &&LoopData| s.closed() && s.pt.is_none() && l.selection.contains(&s.id);
    let sel = l.data.loops.iter().filter(closed).map(|s| s.id).collect();
    Some((l, sel))
}

/// The set that `find` sees in the selection of `ctx`, also when it is in a group: the whole group selected, or shapes in it.
pub(crate) fn set_at<T>(
    ctx: &ToolContext,
    find: impl Fn(&ProjectData, &Selection) -> Option<(i64, T)>,
) -> Option<(SetAt, T)> {
    let Some((l, sel)) = through_groups(ctx) else {
        return find(ctx.data, ctx.selection).map(|(k, v)| (k.into(), v));
    };
    let (key, v) = find(&l.data, &sel)?;
    let at = match l.own_group(key) {
        Some((part, key)) => SetAt {
            scope: SetScope::Part(part),
            key,
        },
        None => key.into(),
    };
    Some((at, v))
}

/// What making a fitted set did: its group, and what became of its features.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitReport {
    /// The set's shape group (its key).
    pub key: i64,
    /// Features detected.
    pub features: usize,
    /// Fitted to their target.
    pub adjusted: usize,
    /// Left as drawn: off, not adjustable, in a joint with such a feature, or fitting already.
    pub unchanged: usize,
    /// Their fit failed: kept as drawn, with the reason (`fit_joints::Outcome::Refused`).
    pub refused: usize,
}

/// Why the closed shapes `shapes` of the selection `sel` cannot become a fitted set, if they cannot: what the Fit joints
/// tool refuses (`tools::fit_joints::refusal`).
fn refuse(d: &ProjectData, sel: &Selection, shapes: &[&LoopData]) -> Option<&'static str> {
    if shapes.is_empty() {
        return Some(tr(
            "Select the closed shapes of a design to fit its joints.",
        ));
    }
    crate::tools::fit_joints::refusal(d, sel, shapes).map(tr)
}

/// Fit joints: the closed shapes of `sel` (drawn or imported) become a fitted set: their joints are detected and fitted with
/// `p` for the stock, and a shape group of their own keeps the design as drawn and the settings, so the set follows the
/// stock's thickness from then on. A shape that is a member of a fitted set already starts from the shape that set's
/// record says was drawn, not from the fitted one (`generators::fit_joints::seed`), so adding a shape to a fitted set
/// keeps the drawing; only when that set was changed since it was fitted are its shapes taken as they are. The
/// per-feature settings are those of `p` ([`carried_overrides`] gives the ones the earlier sets had). Open paths and drill points in
/// the selection are left out. One undo step. The shapes forget their finger specs and become one group ([`regroup`]: a
/// whole imported drawing stays its group; otherwise they leave the groups they were in, a box they belonged to is
/// detached, and a group left empty goes). Returns why nothing was made, if so.
pub fn fit_selection(
    doc: &mut Document,
    sel: &Selection,
    p: &FitParams,
) -> Result<Outcome<Result<FitReport, String>>, EditError> {
    super::run(doc, Some(tr("Fit joints")), |w| {
        let first = sheets::or_first(w, ObjectId::NONE).stock.t;
        fit_shapes(w, sel, p, true, first)
    })
}

/// Fit afresh from the shapes as they are: the way out for a fitted set that can no longer be fitted again from its drawing
/// (changed since it was fitted, or fitted by a version whose record this one cannot follow). The shapes of the fitted set
/// of group `key` in the drawing, as they are now, become the set's design as drawn; their joints are detected and fitted
/// with `p`, and the group keeps its id, name and lock with the new record in place of the old one. One undo step. Returns
/// why nothing was made, if so.
pub fn fit_afresh(
    doc: &mut Document,
    at: impl Into<SetAt>,
    p: &FitParams,
) -> Result<Outcome<Result<FitReport, String>>, EditError> {
    let SetAt { scope, key } = at.into();
    super::run(doc, Some(tr("Fit joints afresh")), |w| {
        let set = scope.groups(w).into_iter().flatten();
        let Some(made_for) = (set.filter(|g| g.id == key))
            .filter_map(|g| match &g.generated {
                Some(Generated::FitJoints(rec)) => Some(rec.t),
                _ => None,
            })
            .next()
        else {
            return Err(tr("These shapes are not a fitted set.").to_string());
        };
        let sel: Selection = members(w, scope, key).map(|l| l.id).collect();
        if scope == SetScope::Drawing {
            return fit_shapes(w, &sel, p, false, made_for);
        }
        let mut made = Err(String::new());
        let fit = |w: &mut ProjectData, sel: &Selection| {
            made = fit_shapes(w, sel, p, false, made_for);
            Ok((sel.clone(), lift::Made::new()))
        };
        lift::through(w, &sel, fit, &sel)?;
        // it was fitted where the group stands, under another number
        made.map(|r| FitReport { key, ..r })
    })
}

/// The shapes of set `key` in `scope`.
fn members(d: &ProjectData, scope: SetScope, key: i64) -> impl Iterator<Item = &LoopData> {
    let all = scope.loops(d).into_iter().flatten();
    all.filter(move |l| l.grp == Some(key))
}

/// The closed shapes of `sel` made a fitted set with `p`; `drawn`: members of fitted sets start from their drawing
/// (`generators::fit_joints::seed`), otherwise every shape is taken as it is. They are fitted for the sheet they lie on; `beside`: for a
/// sheet this thick when they lie on none.
fn fit_shapes(
    w: &mut ProjectData,
    sel: &Selection,
    p: &FitParams,
    drawn: bool,
    beside: f64,
) -> Result<FitReport, String> {
    let shapes: Vec<&LoopData> = crate::ids::positions(w, sel)
        .into_iter()
        .filter_map(|i| w.loops.get(i))
        .filter(|l| l.closed() && l.pt.is_none())
        .collect();
    if let Some(why) = refuse(w, sel, &shapes) {
        return Err(why.to_string());
    }
    let ids: Vec<ObjectId> = shapes.iter().map(|l| l.id).collect();
    let stock_t = match sheets::under(w, &ids) {
        Under::One(t) => t,
        Under::Nothing => beside,
        Under::Mixed(ts) => return Err(crate::tools::fit_joints::mixed_text(&ts)),
    };
    let design = if drawn {
        fitted::seed(&w.loops, &w.groups, &shapes).design
    } else {
        shapes.into_iter().cloned().collect()
    };
    let (rec, made, done) = fitted::make(&design, p, stock_t);
    let (det, out) = (&done.detection, &done.fitted);
    if det.features.is_empty() {
        return Err(tr("No joints were found in these shapes.").to_string());
    }
    let count = |f: fn(&FeatureOutcome) -> bool| out.outcomes.iter().filter(|o| f(o)).count();
    let members: Vec<ObjectId> = made.iter().map(|l| l.id).collect();
    let mut became = Succession::default();
    for l in made {
        if let Some(x) = w.loops.iter_mut().find(|x| x.id == l.id) {
            became.replace(x, l);
        }
    }
    became.carry(w);
    let key = regroup(
        w,
        &members,
        tr("Fit joints").to_string(),
        Generated::FitJoints(rec),
    );
    Ok(FitReport {
        key,
        features: det.features.len(),
        adjusted: count(|o| matches!(o, FeatureOutcome::Adjusted { .. })),
        unchanged: count(|o| matches!(o, FeatureOutcome::Unchanged(_))),
        refused: count(|o| matches!(o, FeatureOutcome::Refused { .. })),
    })
}

/// The shapes `members` of `w` become one shape group that keeps `record`; its key. How a fitted set is made, by
/// [`fit_selection`] and by the Fit joints tool's plan (`tools::PlanEdit::Group`).
///
/// When the members are all the shapes of one group that is nothing else (an imported drawing, a group made by hand, or a
/// fitted set fitted again: no text, linked feature or other record), that group stays, with its id, name and lock, and
/// takes the record: an imported drawing keeps its file name in the list. Otherwise the members leave the groups they were
/// in (a group left empty goes) for a new group: named after the one group they all came from ("box.svg (fitted)"), or
/// `name` when they came from several or none.
pub(crate) fn regroup(
    w: &mut ProjectData,
    members: &[ObjectId],
    name: String,
    record: Generated,
) -> i64 {
    let ids: std::collections::HashSet<ObjectId> = members.iter().copied().collect();
    let from: BTreeSet<Option<i64>> = w
        .loops
        .iter()
        .filter(|l| ids.contains(&l.id))
        .map(|l| l.grp)
        .collect();
    let one = match from.iter().next() {
        Some(Some(g)) if from.len() == 1 => w.groups.iter().position(|x| x.id == *g),
        _ => None,
    };
    let fitted_before = |g: &ShapeGroup| matches!(g.generated, Some(Generated::FitJoints(_)));
    if let Some(i) = one {
        let g = &w.groups[i];
        let plain =
            g.text.is_none() && g.linked.is_none() && (g.generated.is_none() || fitted_before(g));
        let whole = w
            .loops
            .iter()
            .filter(|l| l.grp == Some(g.id))
            .all(|l| ids.contains(&l.id));
        if plain && whole {
            w.groups[i].generated = Some(record);
            return w.groups[i].id;
        }
    }
    let name = match one.map(|i| &w.groups[i]) {
        Some(g) if fitted_before(g) => g.name.clone(),
        Some(g) if !g.name.is_empty() => tr_f("{name} (fitted)", &[("name", &g.name)]),
        _ => name,
    };
    let key = w.groups.iter().map(|g| g.id).max().unwrap_or(0).max(0) + 1;
    let mut left: BTreeSet<i64> = BTreeSet::new();
    for l in w.loops.iter_mut().filter(|l| ids.contains(&l.id)) {
        left.extend(l.grp);
        l.grp = Some(key);
    }
    let loops = &w.loops;
    w.groups
        .retain(|g| !left.contains(&g.id) || loops.iter().any(|l| l.grp == Some(g.id)));
    w.groups.push(ShapeGroup {
        id: key,
        name,
        locked: false,
        text: None,
        linked: None,
        generated: Some(record),
    });
    key
}

/// The per-feature settings of the fitted sets the closed shapes of `sel` are members of: what the Fit joints tool starts
/// with when it opens on shapes fitted before together with others.
pub fn carried_overrides(
    d: &ProjectData,
    sel: &Selection,
) -> std::collections::BTreeMap<u64, crate::fit_joints::Override> {
    let shapes: Vec<&LoopData> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id) && l.closed() && l.pt.is_none())
        .collect();
    if shapes.iter().all(|l| l.grp.is_none()) {
        return Default::default();
    }
    fitted::seed(&d.loops, &d.groups, &shapes).overrides
}

/// The group the selection is the shapes of, when it is `wanted`: shapes of that one group, in the drawing, and nothing else.
/// Asked every frame a tool is open and for the joints overlay, with any selection: the first shape's group settles
/// most of them, and the rest are looked up once (not each among all the shapes).
pub(crate) fn selected_set<'a>(
    d: &'a ProjectData,
    sel: &Selection,
    wanted: impl Fn(&ShapeGroup) -> bool,
) -> Option<&'a ShapeGroup> {
    let first = sel.iter().next()?;
    let grp = d.loops.iter().find(|l| l.id == *first)?.grp?;
    let g = d
        .groups
        .iter()
        .find(|g| g.id == grp)
        .filter(|g| wanted(g))?;
    let members: std::collections::HashSet<ObjectId> = d
        .loops
        .iter()
        .filter(|l| l.grp == Some(grp))
        .map(|l| l.id)
        .collect();
    sel.iter().all(|id| members.contains(id)).then_some(g)
}

/// The fitted set the selection is: shapes of one fitted set, in the drawing, and nothing else. Its group and its settings.
pub fn selected_fit_set(d: &ProjectData, sel: &Selection) -> Option<(i64, FitParams)> {
    let g = selected_set(d, sel, |g| {
        matches!(g.generated, Some(Generated::FitJoints(_)))
    })?;
    match &g.generated {
        Some(Generated::FitJoints(rec)) => Some((g.id, params_of(rec))),
        _ => None,
    }
}

/// Applies a fitted set's plan (its members replaced, its group) to `scope` of `w`. Tabs and starts stay as the generators leave them
/// when the stock's thickness changes, so that a set fitted there and back is as it was.
fn apply(w: &mut ProjectData, scope: SetScope, plan: RegenPlan) {
    let (loops, groups) = match scope {
        SetScope::Drawing => (&mut w.loops, &mut w.groups),
        SetScope::Part(id) => match w.parts.iter_mut().find(|p| p.id == id) {
            Some(p) => (&mut p.loops, &mut p.groups),
            None => return,
        },
    };
    for m in plan.members {
        // a fitted set is only ever replaced in place
        if let Member::Replace(l) = m {
            if let Some(x) = loops.iter_mut().find(|x| x.id == l.id) {
                *x = l;
            }
        }
    }
    if let Some(g) = plan.group {
        if let Some(x) = groups.iter_mut().find(|x| x.id == g.id) {
            *x = g;
        }
    }
}

/// Fit joints again: the fitted set of group `key` in `scope` fitted again from its drawn design with the settings `p`, which
/// it keeps from then on (an explicit edit, as the tool's OK); its shapes stay where they stand. One undo step, with what
/// follows the shapes. A set changed by hand is detached instead. Returns the note: what could not be fitted, or why
/// nothing changed.
pub fn refit_set(
    doc: &mut Document,
    scope: SetScope,
    key: i64,
    p: &FitParams,
) -> Result<Outcome<Option<String>>, EditError> {
    let o = super::regen::run_following(doc, REGISTRY, Some(tr("Fit joints")), false, &[], |w| {
        let g = scope
            .groups(w)
            .and_then(|gs| gs.iter().find(|g| g.id == key))
            .cloned();
        let Some((g, rec)) = g.and_then(|g| match &g.generated {
            Some(Generated::FitJoints(r)) => Some((g.clone(), r.clone())),
            _ => None,
        }) else {
            return Some(tr("These shapes are not a fitted set.").to_string());
        };
        let loops = scope.loops(w).unwrap_or(&[]);
        let members: Vec<ObjectId> = (loops.iter().filter(|l| l.grp == Some(key)))
            .map(|l| l.id)
            .collect();
        // on no sheet, or on sheets of different thickness, it keeps the thickness it was made for
        let stock_t = sheets::under(w, &members).one().unwrap_or(rec.t);
        let plan = fitted::refit(loops, &g, &rec, stock_t, Some(p));
        match plan {
            Ok(plan) => {
                let note = (!plan.notes.is_empty()).then(|| plan.notes.join(" "));
                apply(w, scope, plan);
                note
            }
            Err(RegenError::Unfit(m) | RegenError::Failed(m)) => Some(m),
            Err(RegenError::Cancelled) => None,
        }
    })?;
    Ok(Outcome {
        value: match o.value {
            Ok((note, r)) => {
                let notes: Vec<String> = note.into_iter().chain(r.note()).collect();
                (!notes.is_empty()).then(|| notes.join(" "))
            }
            Err(e) => Some(e.to_string()),
        },
        changed: o.changed,
        revision: o.revision,
    })
}

/// The fitted set the selection is, with the Fit joints form's values it keeps (`tools::fit_joints`): what the tool shows
/// when it is opened on a fitted set.
pub fn selected_fit_values(d: &ProjectData, sel: &Selection) -> Option<(i64, Values)> {
    selected_fit_set(d, sel).map(|(key, p)| (key, crate::tools::fit_joints::values_of(&p)))
}

/// The Fit joints tool's OK on a fitted set: the set `at` fitted again from its drawn design with
/// the form's `values` (the same settings for every thickness group its design has), which it keeps from then on, as
/// [`refit_set`]. One undo step. Returns the note: what could not be fitted, or why nothing changed.
pub fn edit_fit_set(
    doc: &mut Document,
    at: impl Into<SetAt>,
    values: &Values,
) -> Result<Outcome<Option<String>>, EditError> {
    let SetAt { scope, key } = at.into();
    let tp = match crate::tools::fit_joints::params(values) {
        Ok(tp) => tp,
        Err(e) => {
            return Ok(Outcome {
                value: Some(e.message()),
                changed: Default::default(),
                revision: doc.edit_ver(),
            })
        }
    };
    let p = (scope.groups(doc.data()).into_iter().flatten())
        .find(|g| g.id == key)
        .and_then(|g| match &g.generated {
            Some(Generated::FitJoints(rec)) => Some(tp.for_design(&fitted::design_of(rec))),
            _ => None,
        })
        .unwrap_or_else(|| tp.fit_params(1));
    refit_set(doc, scope, key, &p)
}

/// The Fit joints tool's way out for a set it cannot fit again from its drawing: [`fit_afresh`] for the set `at`
/// with the form's `values` (the same settings for every thickness group its shapes have). One undo step. Returns the
/// note: why nothing was made.
pub fn afresh_fit_set(
    doc: &mut Document,
    at: impl Into<SetAt>,
    values: &Values,
) -> Result<Outcome<Option<String>>, EditError> {
    let at = at.into();
    let tp = match crate::tools::fit_joints::params(values) {
        Ok(tp) => tp,
        Err(e) => {
            return Ok(Outcome {
                value: Some(e.message()),
                changed: Default::default(),
                revision: doc.edit_ver(),
            })
        }
    };
    let shapes: Vec<LoopData> = members(doc.data(), at.scope, at.key).cloned().collect();
    let p = tp.for_design(&shapes);
    let o = fit_afresh(doc, at, &p)?;
    Ok(Outcome {
        value: o.value.err(),
        changed: o.changed,
        revision: o.revision,
    })
}

/// [`selected_fit_values`] with the set also in a group.
pub fn selected_fit_values_at(ctx: &ToolContext) -> Option<(SetAt, Values)> {
    set_at(ctx, selected_fit_values)
}

/// [`carried_overrides`] of a selection that may hold groups.
pub fn carried_overrides_at(
    ctx: &ToolContext,
) -> std::collections::BTreeMap<u64, crate::fit_joints::Override> {
    match through_groups(ctx) {
        Some((l, sel)) => carried_overrides(&l.data, &sel),
        None => carried_overrides(ctx.data, ctx.selection),
    }
}
