//! Fit joints commands (fit-joints plan J4), what the Fit joints tool (J5) calls: make a fitted set from selected closed
//! shapes, find the fitted set the selection is, and fit a set again with new settings. Each is one undo step; the shapes
//! that read the fitted ones follow in the same step. The generator that fits a set again when the stock's thickness
//! changes is `generators::fit_joints`.
use std::collections::BTreeSet;

use super::Outcome;
use crate::document::edit::EditError;
use crate::document::Document;
use crate::fit_joints::Outcome as FeatureOutcome;
use crate::generators::fit_joints::{self as fitted, params_of};
use crate::generators::{Member, RegenError, RegenPlan, SetScope, REGISTRY};
use crate::i18n::tr;
use crate::model::{Generated, LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;

pub use crate::generators::fit_joints::{FitParams, SetGroup, Target};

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

/// Why the selected shapes cannot become a fitted set, if they cannot.
fn refuse(d: &ProjectData, shapes: &[&LoopData]) -> Option<&'static str> {
    if shapes.is_empty() {
        return Some(tr(
            "Select the closed shapes of a design to fit its joints.",
        ));
    }
    if let Some(why) = shapes.iter().find_map(|l| crate::why::reshape(d, l)) {
        return Some(tr(why));
    }
    let text = |l: &&LoopData| {
        l.grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()))
    };
    shapes
        .iter()
        .any(text)
        .then(|| tr("A placed text cannot be fitted: its letters follow its words."))
}

/// Fit joints: the closed shapes of `sel` (drawn, imported, or the shapes of an earlier fitted set as they are now) become a
/// fitted set: their joints are detected and fitted with `p` for the stock, and a shape group of their own keeps the
/// design as drawn and the settings, so the set follows the stock's thickness from then on. Open paths and drill points in
/// the selection are left out. One undo step. The shapes leave the groups they were in (a box or a fitted set they belonged
/// to is detached; a group left empty goes) and forget their finger specs. Returns why nothing was made, if so.
pub fn fit_selection(
    doc: &mut Document,
    sel: &Selection,
    p: &FitParams,
) -> Result<Outcome<Result<FitReport, String>>, EditError> {
    super::run(doc, Some(tr("Fit joints")), |w| {
        let shapes: Vec<&LoopData> = crate::ids::positions(w, sel)
            .into_iter()
            .filter_map(|i| w.loops.get(i))
            .filter(|l| l.closed() && l.pt.is_none())
            .collect();
        if let Some(why) = refuse(w, &shapes) {
            return Err(why.to_string());
        }
        let shapes: Vec<LoopData> = shapes.into_iter().cloned().collect();
        let (rec, made, det, out) = fitted::make(&shapes, p, w.stock.t);
        if det.features.is_empty() {
            return Err(tr("No joints were found in these shapes.").to_string());
        }
        let count = |f: fn(&FeatureOutcome) -> bool| out.outcomes.iter().filter(|o| f(o)).count();
        let key = w.groups.iter().map(|g| g.id).max().unwrap_or(0).max(0) + 1;
        let left: BTreeSet<i64> = shapes.iter().filter_map(|l| l.grp).collect();
        for l in made {
            if let Some(x) = w.loops.iter_mut().find(|x| x.id == l.id) {
                *x = LoopData {
                    grp: Some(key),
                    ..l
                };
            }
        }
        let loops = &w.loops;
        w.groups
            .retain(|g| !left.contains(&g.id) || loops.iter().any(|l| l.grp == Some(g.id)));
        w.groups.push(ShapeGroup {
            id: key,
            name: tr("Fit joints").to_string(),
            locked: false,
            text: None,
            linked: None,
            generated: Some(Generated::FitJoints(rec)),
        });
        Ok(FitReport {
            key,
            features: det.features.len(),
            adjusted: count(|o| matches!(o, FeatureOutcome::Adjusted { .. })),
            unchanged: count(|o| matches!(o, FeatureOutcome::Unchanged(_))),
            refused: count(|o| matches!(o, FeatureOutcome::Refused { .. })),
        })
    })
}

/// The fitted set the selection is: shapes of one fitted set, in the drawing, and nothing else. Its group and its settings.
pub fn selected_fit_set(d: &ProjectData, sel: &Selection) -> Option<(i64, FitParams)> {
    let mut grp = None;
    for id in sel {
        let g = d.loops.iter().find(|l| l.id == *id)?.grp?;
        if grp.is_some_and(|k| k != g) {
            return None;
        }
        grp = Some(g);
    }
    let g = d.groups.iter().find(|g| Some(g.id) == grp)?;
    match &g.generated {
        Some(Generated::FitJoints(rec)) => Some((g.id, params_of(rec))),
        _ => None,
    }
}

/// Applies a fitted set's plan (its members replaced, its group) to `scope` of `w`.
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
        let plan = fitted::refit(scope.loops(w).unwrap_or(&[]), &g, &rec, w.stock.t, Some(p));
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
