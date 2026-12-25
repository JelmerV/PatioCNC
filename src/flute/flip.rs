//! The paths a Flute operation reads from their other end ([`Flute::flip`]): which shapes are flipped, how a flip follows its shape
//! through an edit, and where the flipped paths stand among the shapes an operation cuts.
//!
//! A flip is stored as the shape's id in the operation's own settings, so the same shape can be flipped in one operation and not in
//! another, and a project without flips is written as it always was. A flipped shape of a Part is flipped on every instance. An id
//! that names no shape is never cut and never read, so an edit that forgets one costs nothing; the commands drop the ones they make.
use super::{Flute, Profile};
use crate::expand::ShapeRef;
use crate::i18n::tr;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, OpParams, Operation, ProjectData};
use crate::selection::Selection;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// The flip lists of the operations that have any.
fn lists(ops: &mut [Operation]) -> impl Iterator<Item = &mut Vec<ObjectId>> {
    ops.iter_mut()
        .filter_map(|o| o.p.flute.as_mut())
        .map(|f| &mut f.flip)
        .filter(|v| !v.is_empty())
}

/// Whether any operation of `d` has a flipped path.
pub(crate) fn any(d: &ProjectData) -> bool {
    d.ops
        .iter()
        .any(|o| o.p.flute.as_ref().is_some_and(|f| !f.flip.is_empty()))
}

/// Every shape of the project: the drawing's own, then those of its Parts.
fn shapes(d: &ProjectData) -> impl Iterator<Item = &LoopData> {
    d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops))
}

/// A new operation starts with the settings of the last one, and a preset with those of its operation, but not with its flips.
pub(crate) fn unflipped(p: &mut OpParams) {
    if let Some(f) = p.flute.as_mut() {
        f.flip.clear();
    }
}

/// A copy of a shape is flipped where its original is: `copies` are (original, copy) pairs.
pub(crate) fn copied(ops: &mut [Operation], copies: &[(ObjectId, ObjectId)]) {
    for v in lists(ops) {
        let new: Vec<ObjectId> = copies
            .iter()
            .filter(|(from, to)| v.contains(from) && !v.contains(to))
            .map(|(_, to)| *to)
            .collect();
        v.extend(new);
    }
}

/// [`copied`] for a map from original to copy, in the order of the originals' ids.
pub(crate) fn copied_by(ops: &mut [Operation], map: &HashMap<ObjectId, ObjectId>) {
    let mut pairs: Vec<_> = map.iter().map(|(a, b)| (*a, *b)).collect();
    pairs.sort_unstable();
    copied(ops, &pairs);
}

/// `ids::normalize`, with the flips following the shapes it renumbers: a shape that shared its id with another one (the pieces of a
/// trimmed path do) is a copy of it.
pub(crate) fn normalize_ids(d: &mut ProjectData) {
    if !any(d) {
        return crate::ids::normalize(d);
    }
    let before: Vec<ObjectId> = shapes(d).map(|l| l.id).collect();
    crate::ids::normalize(d);
    let copies: Vec<_> = before
        .into_iter()
        .zip(shapes(d).map(|l| l.id))
        .filter(|(from, to)| from.is_real() && from != to)
        .collect();
    copied(&mut d.ops, &copies);
}

/// The shapes `gone` were deleted: they are no longer flipped.
pub(crate) fn dropped(ops: &mut [Operation], gone: &HashSet<ObjectId>) {
    for v in lists(ops) {
        v.retain(|id| !gone.contains(id));
    }
}

/// [`dropped`] for an edit that worked on a whole project: the shapes `before` had and `after` has not. A shape neither has is left
/// alone: the group editor's own drawing holds the Part only, and its operations still name flipped paths outside it.
pub(crate) fn forget_removed(before: &ProjectData, after: &mut ProjectData) {
    if !any(after) {
        return;
    }
    let left: HashSet<ObjectId> = shapes(after).map(|l| l.id).collect();
    let gone = shapes(before)
        .map(|l| l.id)
        .filter(|id| !left.contains(id))
        .collect();
    dropped(&mut after.ops, &gone);
}

/// Loading a file: only the ids that name exactly one shape stay, each once, before ids are handed out to shapes that have none
/// (so none of them can be taken for a flipped one).
pub(crate) fn keep_named(d: &mut ProjectData) {
    if !any(d) {
        return;
    }
    let mut named: HashMap<ObjectId, usize> = HashMap::new();
    for l in shapes(d) {
        *named.entry(l.id).or_default() += 1;
    }
    for v in lists(&mut d.ops) {
        let mut seen = HashSet::new();
        v.retain(|id| id.is_real() && named.get(id) == Some(&1) && seen.insert(*id));
    }
}

/// The cutting projection (`expand::cutting`) of the flips: `from` says which shape each of `data`'s shapes came from. Each list
/// then names the projected shapes (every instance and array copy of a flipped one), so projecting twice is projecting once, and
/// `turned` says where they stand among the shapes their operation cuts, which is all a cut reads of them.
pub(crate) fn project(data: &mut Cow<ProjectData>, from: &[ShapeRef]) {
    if !any(data) {
        return;
    }
    let ProjectData { ops, loops, .. } = data.to_mut();
    for o in ops.iter_mut() {
        let id = o.id;
        let Some(f) = o.p.flute.as_mut() else {
            continue;
        };
        let wanted: HashSet<ObjectId> = f.flip.drain(..).collect();
        f.turned.clear();
        let mine = loops
            .iter()
            .zip(from)
            .filter(|(l, _)| l.uses_operation(id))
            .enumerate();
        for (place, (l, r)) in mine {
            if wanted.contains(&r.shape) {
                f.flip.push(l.id);
                f.turned.push(place);
            }
        }
    }
}

/// The paths of operation `op` that a flip can act on, in drawing order: the shapes it cuts that are not drill points, a Part's once
/// for all its instances.
fn paths(d: &ProjectData, op: &Operation) -> Vec<ObjectId> {
    shapes(d)
        .filter(|l| l.uses_operation(op.id) || d.op_cuts_by_layer(op, l))
        .filter(|l| !crate::shapes::is_point(l) && l.pts.len() >= 4)
        .map(|l| l.id)
        .collect()
}

/// What the card says and does about the flips of one operation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flips {
    /// How many paths the operation cuts, a Part's counted once.
    pub paths: usize,
    /// How many of them are flipped.
    pub flipped: usize,
    /// Those that are selected (a selected Part instance selects its Part's paths).
    pub selected: Vec<ObjectId>,
}

/// The flips of operation `op` as the card shows them for the selection `sel`.
pub fn flips(d: &ProjectData, op: OperationId, sel: &Selection) -> Flips {
    let Some(o) = d.ops.iter().find(|o| o.id == op) else {
        return Flips::default();
    };
    let all = paths(d, o);
    let flip: HashSet<ObjectId> =
        o.p.flute
            .iter()
            .flat_map(|f| f.flip.iter().copied())
            .collect();
    let features = crate::parts::feature_ids(d, sel);
    Flips {
        paths: all.len(),
        flipped: all.iter().filter(|id| flip.contains(id)).count(),
        selected: all
            .into_iter()
            .filter(|id| sel.contains(id) || features.contains(id))
            .collect(),
    }
}

impl Flips {
    /// Why the selected paths cannot be flipped in an operation with the settings `f`; `None` when they can.
    pub fn why(&self, f: &Flute) -> Option<&'static str> {
        if !f.has_ends() {
            Some(tr(
                "In and Out are the same length: there is nothing to flip",
            ))
        } else if self.selected.is_empty() {
            Some(tr(
                "Select one or more paths of this operation in the drawing first",
            ))
        } else {
            None
        }
    }
}

impl Flute {
    /// Turns the paths `ids` round: each reads its depth profile from the other end than it did.
    pub fn toggle_flip(&mut self, ids: &[ObjectId]) {
        for id in ids {
            match self.flip.iter().position(|f| f == id) {
                Some(i) => {
                    self.flip.remove(i);
                }
                None => self.flip.push(*id),
            }
        }
    }

    /// Whether the two ends of a path can differ, so that flipping it changes something.
    pub fn has_ends(&self) -> bool {
        match self.profile {
            Profile::Constant => false,
            Profile::Ramp { .. } => true,
            Profile::Taper { inl, out, .. } => inl.max(0.0) != out.max(0.0),
        }
    }
}
