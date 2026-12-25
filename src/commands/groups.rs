//! The group commands: group, ungroup, put into and take out of a group (`structure`), copies of their own and linked ones (`copies`),
//! and resizing (`resize`). A group is a definition placed once or more (`nesting`), on the drawing or in another group.
//!
//! Each is one undo step, and all or nothing: it is worked out on a copy of the project, and what must stay the same is compared
//! there. One that cannot be done leaves the project as it was and says why ([`Refused`]): `why::groups` knows most reasons before
//! it is tried, and the comparison finds the rest. [`Done::notices`] is what the user has to know about one that was done.
//!
//! Commands that only change what is in which group cut every shape as before, in the same order, with the same start points and
//! manual tabs (`parts::same`). Where one of those comes out a rounding error away, the program is made and compared. Those that copy or resize leave every other outline alone.
mod copies;
mod opened;
mod resize;
mod structure;
#[cfg(test)]
mod tests;

pub use copies::{array, duplicate_independent, duplicate_linked, unlink};
pub(crate) use opened::group_opened;
pub use resize::{fit_to_stock, resize_drag, resize_unlinked};
pub use structure::{add_to_group, group, import, remove_from_group, ungroup};

use super::{follow, run_selecting, settle, Outcome};
use crate::cut_order::{self, Was};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::{n_, tr};
use crate::ids::OperationId;
use crate::model::{LoopData, ProjectData, ShapeGroup, Units};
use crate::parts::same::{same_cut, Differs};
use crate::selection::Selection;
use crate::shapes::linked::{self, Memo};
use crate::{expand, nesting, parts};
use std::collections::BTreeSet;

/// What a group command did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    /// The group or groups it made, or what it worked on: the new selection.
    pub selection: Selection,
    /// What to tell the user besides, one sentence or two each.
    pub notices: Vec<String>,
}

/// A group command that did nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// What is in the way and what to do instead, for the user.
    Why(String),
    /// The document refused the step.
    Edit(EditError),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Why(why) => f.write_str(why),
            Refused::Edit(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Refused {}

pub type Answer = Result<Outcome<Done>, Refused>;

/// A command worked out: the project after it, and what it did.
struct Plan {
    data: ProjectData,
    done: Done,
}

fn why(reason: &'static str) -> Refused {
    Refused::Why(tr(reason).into())
}

/// Refuses a command `why::groups` has a reason against.
fn ask(reason: crate::why::Reason) -> Result<(), Refused> {
    reason.map_or(Ok(()), |r| Err(why(r)))
}

/// Does what `plan` makes of the project as one step called `label`.
fn step(
    doc: &mut Document,
    label: &str,
    plan: impl FnOnce(&ProjectData, &Memo) -> Result<Plan, Refused>,
) -> Answer {
    doc.end_continuous();
    let Plan { data, done } = plan(doc.data(), doc.linked_memo())?;
    let select = done.selection.clone();
    let out = run_selecting(doc, Some(label), |d| *d = data, |()| Some(select));
    let out = out.map_err(Refused::Edit)?;
    Ok(Outcome {
        value: done,
        changed: out.changed,
        revision: out.revision,
    })
}

/// Why a try did not keep what it has to.
#[derive(Debug)]
enum Miss {
    /// Something is cut differently: another try may do better.
    Cut(Differs),
    /// A reason that no other try changes.
    Why(String),
}

impl From<Miss> for Refused {
    fn from(m: Miss) -> Self {
        match m {
            Miss::Cut(Differs::Order) => why(n_("The shapes would be cut in another order than now, because linked copies or a live array are cut between them. Unlink the copies, or flatten or remove the array first.")),
            Miss::Cut(Differs::Shape) => why(n_("A shape, start point or holding tab would not stay exactly where it is, which can change the program. Move or turn the group back to where it was made, or set the start point or tab again, then try again.")),
            Miss::Why(text) => Refused::Why(text),
        }
    }
}

/// What must hold for the project `w` that a command made of `before`: its groups can be expanded and it can be cut when it could before.
fn sound(before: &ProjectData, w: &ProjectData) -> Result<(), Miss> {
    nesting::check(w).map_err(|e| Miss::Why(e.to_string()))?;
    if linked::check_cutting(before).is_ok() {
        linked::check_cutting(w).map_err(Miss::Why)?;
    }
    let was = parts::inlay_conflicts(before);
    match (parts::inlay_conflicts(w).into_iter()).find(|c| !was.contains(c)) {
        Some(new) if parts::inlay_conflicts(w).len() > was.len() => Err(Miss::Why(new)),
        _ => Ok(()),
    }
}

/// The project `w` as it is after the repairs and the refresh that follow a step on `before`.
fn afterwards(before: &ProjectData, w: &ProjectData) -> ProjectData {
    let mut now = w.clone();
    follow(before, &mut now, false);
    // the caller compares the order
    let _ = settle(before, &mut now);
    now
}

/// The last look at a command that changes no more than what is in which group: keeps the cutting order and compares what is cut.
/// Returns the names of the linked features that no longer follow their sources.
fn only_regrouped(
    before: &ProjectData,
    w: &mut ProjectData,
    was: &Was,
    memo: &Memo,
) -> Result<Vec<String>, Miss> {
    cut_order::keep(before, w, was, None);
    sound(before, w)?;
    let mut lost = vec![];
    if linked::any(before) {
        let after = |w: &mut ProjectData| {
            follow(before, w, false);
            let _ = settle(before, w);
        };
        let kept = linked::keep_outlines(before, w, memo, after);
        lost = kept.map_err(|why| Miss::Why(tr(why).into()))?;
    }
    let now = afterwards(before, w);
    let rounded = same_cut(before, &now).map_err(Miss::Cut)?;
    if !rounded.is_empty() && !same_program(before, &now, &rounded) {
        return Err(Miss::Cut(Differs::Shape));
    }
    Ok(lost)
}

/// Most points of the shapes operations may have together for [`same_program`] to try them.
const MAX_TRIED_POINTS: usize = 200_000;

/// Whether the operations `ops` have the same program in `a` and in `b`, in both units, to the last byte.
fn same_program(before: &ProjectData, now: &ProjectData, ops: &BTreeSet<OperationId>) -> bool {
    let of = |d: &ProjectData| {
        let mut d = expand::cutting(d).into_owned();
        d.ops.retain(|o| ops.contains(&o.id));
        d.loops.retain(|l| ops.iter().any(|o| l.uses_operation(*o)));
        // what they are made from is not asked here
        d.loops.iter_mut().for_each(|l| l.grp = None);
        d.groups.clear();
        d
    };
    let (a, b) = (of(before), of(now));
    if a.loops.iter().map(|l| l.pts.len() / 2).sum::<usize>() > MAX_TRIED_POINTS {
        return false;
    }
    let program = |d: &ProjectData, units| -> Result<Vec<Vec<String>>, String> {
        let parts = crate::sheets::generate(d, units)?;
        Ok(parts.iter().map(|p| p.out.lines.to_vec()).collect())
    };
    [Units::Metric, Units::Imperial]
        .into_iter()
        .all(|u| match program(&a, u) {
            // no program without the rest of the project
            Err(_) => program(before, u) == program(now, u),
            cut => cut == program(&b, u),
        })
}

/// Says which linked features and texts became plain shapes, and takes away the groups they had in `w`, which hold no settings now.
fn lost_notice(before: &ProjectData, w: &mut ProjectData, names: &[String], out: &mut Vec<String>) {
    if names.is_empty() {
        return;
    }
    let bare = |g: &ShapeGroup| g.linked.is_none() && g.text.is_none() && g.generated.is_none();
    // an imported drawing is such a group from the start
    let held = before.parts.iter().flat_map(|p| &p.groups);
    let there: Vec<&String> = (before.groups.iter().chain(held))
        .filter(|g| bare(g))
        .map(|g| &g.name)
        .collect();
    let gone = |g: &ShapeGroup| bare(g) && names.contains(&g.name) && !there.contains(&&g.name);
    let tidy = |groups: &mut Vec<ShapeGroup>, loops: &mut [LoopData]| {
        let ids: Vec<i64> = groups.iter().filter(|g| gone(g)).map(|g| g.id).collect();
        groups.retain(|g| !ids.contains(&g.id));
        for l in loops.iter_mut() {
            l.grp = l.grp.filter(|g| !ids.contains(g));
        }
    };
    tidy(&mut w.groups, &mut w.loops);
    for p in &mut w.parts {
        tidy(&mut p.groups, &mut p.loops);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    out.push(linked::unlinked_text(&names));
}
