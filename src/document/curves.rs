//! What an edit does to native curve shapes (native curves CV2a, increment 3), checked for every batch the document applies:
//! one that would take the project past the points a file can be opened with is refused, and the curved shapes an edit
//! turned into polylines are named afterwards, so Undo can be chosen knowingly (CVD4 as amended on 19 December 2026).
use std::collections::HashMap;

use super::edit::{Change, EditError, ListEdit};
use crate::i18n;
use crate::ids::ObjectId;
use crate::model::native::{self, MAX_LOAD_POINTS};
use crate::model::{LoopData, PartDef, ProjectData};

/// Drops the contour of every shape `changes` write whose points no longer come from it (an edit that changed the points
/// without knowing the curve): it is a polyline, and would otherwise be counted by [`check_points`] at its curve's cost.
/// The document applies only batches passed through here, a load derives every contour's points afresh and undo returns to
/// states it applied, so no project the document holds keeps a stale contour.
pub(crate) fn drop_stale(changes: &mut [Change]) {
    let fix = |l: &mut LoopData| {
        if l.cv.is_some() && !l.is_native() {
            l.drop_native();
        }
    };
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                fix(value)
            }
            Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                value.loops.iter_mut().for_each(fix)
            }
            _ => {}
        }
    }
}

/// What a shape's contour costs, read from the contour it holds without hashing its points again: that would run over
/// every derived coordinate on every frame of a drag. Exact, since the document holds no stale contour ([`drop_stale`]).
fn shape_cost(l: &LoopData) -> usize {
    l.cv.as_ref().map_or(0, native::Native::cost)
}

fn total(d: &ProjectData) -> usize {
    d.loops
        .iter()
        .chain(d.parts.iter().flat_map(|p| p.loops.iter()))
        .map(shape_cost)
        .sum()
}

fn part_cost(p: &PartDef) -> usize {
    p.loops.iter().map(shape_cost).sum()
}

/// Refuses `changes` when they bring native shapes and leave the project's derived points above [`MAX_LOAD_POINTS`]: such
/// a project could be saved but not opened again. A batch that adds no native shape, or lowers the total, always passes.
pub(crate) fn check_points(d: &ProjectData, changes: &[Change]) -> Result<(), EditError> {
    let adds = changes.iter().any(|c| match c {
        Change::Shape(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
            value.cv.is_some()
        }
        Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
            value.loops.iter().any(|l| l.cv.is_some())
        }
        _ => false,
    });
    if !adds {
        return Ok(());
    }
    let before = total(d);
    // each shape's and Part's cost as the batch leaves it, by id; the first write of an id replaces what it had
    let mut shapes: HashMap<ObjectId, (usize, usize)> = HashMap::new();
    let mut parts: HashMap<ObjectId, (usize, usize)> = HashMap::new();
    // looked up by id once, not searched for each change
    let loops: HashMap<ObjectId, &LoopData> = d.loops.iter().map(|l| (l.id, l)).collect();
    let old_shape = |id: ObjectId| loops.get(&id).map_or(0, |l| shape_cost(l));
    let old_part = |id: ObjectId| d.parts.iter().find(|p| p.id == id).map_or(0, part_cost);
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. }) => {
                shapes.entry(value.id).or_insert((0, 0)).1 = shape_cost(value);
            }
            Change::Shape(ListEdit::Replace { id, value }) => {
                shapes.entry(*id).or_insert((old_shape(*id), 0)).1 = shape_cost(value);
            }
            Change::Shape(ListEdit::Remove { id }) => {
                shapes.entry(*id).or_insert((old_shape(*id), 0)).1 = 0;
            }
            Change::Part(ListEdit::Insert { value, .. }) => {
                parts.entry(value.id).or_insert((0, 0)).1 = part_cost(value);
            }
            Change::Part(ListEdit::Replace { id, value }) => {
                parts.entry(*id).or_insert((old_part(*id), 0)).1 = part_cost(value);
            }
            Change::Part(ListEdit::Remove { id }) => {
                parts.entry(*id).or_insert((old_part(*id), 0)).1 = 0;
            }
            _ => {}
        }
    }
    let (gone, added) = shapes
        .values()
        .chain(parts.values())
        .fold((0usize, 0usize), |(g, a), (old, new)| (g + old, a + new));
    let after = before.saturating_sub(gone).saturating_add(added);
    if after > MAX_LOAD_POINTS && after > before {
        return Err(EditError::TooManyCurvePoints);
    }
    Ok(())
}

/// A curved shape an edit turned into a polyline: its id, its name, and whether the edit removed it (`true`) rather than
/// replacing it.
pub(crate) type Lost = (ObjectId, String, bool);

/// Whether `l` has a curve to lose. A curve shape of straight lines alone (a drawn rectangle, polygon, star or line) is the same
/// outline as a polyline.
fn is_curved(l: &LoopData) -> bool {
    l.native().is_some_and(|n| !n.contour().only_lines())
}

/// The curved shapes `changes` turn into polylines, by id and name: a shape that is curved in `d` and is replaced by one
/// that is not native. Unnamed shapes are counted, not named.
pub(crate) fn lost_curves(d: &ProjectData, changes: &[Change]) -> Vec<Lost> {
    changes
        .iter()
        .filter_map(|c| match c {
            Change::Shape(ListEdit::Replace { id, value }) if !value.is_native() => d
                .loops
                .iter()
                .find(|l| l.id == *id && is_curved(l))
                .map(|l| (l.id, l.name.clone(), false)),
            _ => None,
        })
        .collect()
}

/// The shapes on the drawing and in groups.
fn all_shapes(d: &ProjectData) -> impl Iterator<Item = &LoopData> {
    d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops))
}

/// The curved shapes among `ids` in `d`, as removed: for a shape tool whose plan removes them to add polyline results
/// made from them (Combine, an Offset that splits a shape; native curves CV4a), named after the step like a shape replaced
/// by a polyline.
pub(crate) fn consumed(d: &ProjectData, ids: &[ObjectId]) -> Vec<Lost> {
    all_shapes(d)
        .filter(|l| ids.contains(&l.id) && is_curved(l))
        .map(|l| (l.id, l.name.clone(), true))
        .collect()
}

/// The shapes of `lost` that are still lost in `d`, each once: a replaced one that is a polyline now, a removed one that
/// is still gone. A drag frame that lost a curve and a later frame that brought it back, a cancelled gesture and an undone
/// step leave nothing to say.
pub(crate) fn still_lost(d: &ProjectData, lost: Vec<Lost>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    lost.into_iter()
        .filter(|(id, _, _)| seen.insert(*id))
        .filter(
            |(id, _, removed)| match all_shapes(d).find(|l| l.id == *id) {
                Some(l) => !l.is_native(),
                None => *removed,
            },
        )
        .map(|(_, name, _)| name)
        .collect()
}

/// What to tell the person about curved shapes that became polylines: `names` from [`still_lost`], empty for unnamed ones.
pub(crate) fn lost_note(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let named: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| !n.is_empty())
        .collect();
    let n = names.len().to_string();
    Some(match (names.len(), named.as_slice()) {
        (1, [name]) => i18n::tr_f(
            "The curved shape \"{name}\" became a polyline. Undo brings its curves back.",
            &[("name", name)],
        ),
        (1, _) => i18n::tr("A curved shape became a polyline. Undo brings its curves back.").into(),
        (_, []) => i18n::tr_f(
            "{n} curved shapes became polylines. Undo brings their curves back.",
            &[("n", &n)],
        ),
        _ => i18n::tr_f(
            "{n} curved shapes became polylines ({names}). Undo brings their curves back.",
            &[("n", &n), ("names", &named.join(", "))],
        ),
    })
}
