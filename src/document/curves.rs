//! What an edit does to native curve shapes (native curves CV2a, increment 3), checked for every batch the document applies:
//! one that would take the project past the points a file can be opened with is refused, and the curved shapes an edit
//! turned into polylines are named afterwards, so Undo can be chosen knowingly (CVD4 as amended on 19 December 2026).
use std::collections::HashMap;

use super::edit::{Change, EditError, ListEdit};
use crate::i18n;
use crate::ids::ObjectId;
use crate::model::native::{self, MAX_LOAD_POINTS};
use crate::model::{LoopData, PartDef, ProjectData};

/// What a shape's contour costs, read from the contour it holds without checking that its points still come from it: a
/// check over every derived coordinate would run on every frame of a drag. A shape whose points were changed without its
/// contour is counted until it is saved as a polyline, which can only refuse more.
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
    let old_shape = |id: ObjectId| d.loops.iter().find(|l| l.id == id).map_or(0, shape_cost);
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

/// The names of the curved shapes `changes` turn into polylines: a shape that is native in `d` and is replaced by one that
/// is not. Unnamed shapes are counted, not named.
pub(crate) fn lost_curves(d: &ProjectData, changes: &[Change]) -> Vec<String> {
    changes
        .iter()
        .filter_map(|c| match c {
            Change::Shape(ListEdit::Replace { id, value }) if !value.is_native() => d
                .loops
                .iter()
                .find(|l| l.id == *id && l.is_native())
                .map(|l| l.name.clone()),
            _ => None,
        })
        .collect()
}

/// What to tell the person about curved shapes that became polylines: `names` from [`lost_curves`], empty for unnamed ones.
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
