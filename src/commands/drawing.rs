//! Drawing clean-up commands (Ext 2a-2): Clean up, fillet and chamfer, dog-bones, detaching shapes from an operation and
//! grouping. The GUI works out the new geometry (it shows it first); the command makes the step.

use crate::selection::Selection;
use std::collections::HashMap;

use super::{edit_shapes, run, run_selecting, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::shapes;

/// Clean up: the shapes become `res` (the result of `cleanup::clean`); the shapes `gone` take their tabs with them.
pub fn clean_up(
    doc: &mut Document,
    gone: &[ObjectId],
    res: Vec<LoopData>,
) -> Result<Outcome<()>, EditError> {
    run(doc, Some(tr("Clean up drawing")), |d| {
        shapes::tabs_drop(&mut d.ops, gone);
        d.loops = res;
    })
}

/// The groups of placed texts among the shapes at `idx`: a text whose letters change is no longer what the font draws.
fn text_groups(d: &ProjectData, ids: impl Iterator<Item = Option<i64>>) -> Vec<i64> {
    let mut texts: Vec<i64> = ids
        .flatten()
        .filter(|g| d.groups.iter().any(|x| x.id == *g && x.text.is_some()))
        .collect();
    texts.sort_unstable();
    texts.dedup();
    texts
}

/// Makes the texts `texts` plain outlines: their shapes leave the group, and the group goes.
pub(crate) fn unmake_texts(d: &mut ProjectData, texts: &[i64]) {
    for g in texts {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
            l.grp = None;
        }
        d.groups.retain(|x| x.id != *g);
    }
}

/// Fillet and chamfer: each shape id in `changes` becomes its rounded version. A changed text becomes plain outlines; the
/// groups of those texts come back.
pub fn replace_corners(
    doc: &mut Document,
    changes: Vec<(ObjectId, LoopData)>,
) -> Result<Outcome<Vec<i64>>, EditError> {
    run(doc, Some(tr("Fillet and chamfer")), |d| {
        let mut by_id: HashMap<ObjectId, LoopData> = changes.into_iter().collect();
        let texts = text_groups(
            d,
            d.loops
                .iter()
                .filter(|l| by_id.contains_key(&l.id))
                .map(|l| l.grp),
        );
        for l in &mut d.loops {
            if let Some(r) = by_id.remove(&l.id) {
                *l = r;
            }
        }
        unmake_texts(d, &texts);
        texts
    })
}

/// Dog-bones: the shapes at positions `idx` (ascending) are replaced by `result`, which becomes the selection. A changed
/// text becomes plain outlines; the groups of those texts come back.
pub fn dogbones(
    doc: &mut Document,
    idx: &[usize],
    result: Vec<LoopData>,
) -> Result<Outcome<Vec<i64>>, EditError> {
    let o = run_selecting(
        doc,
        Some(tr("Dog-bone corners")),
        |d| {
            let texts = text_groups(d, idx.iter().filter_map(|&i| d.loops.get(i)).map(|l| l.grp));
            let gone: Vec<ObjectId> = idx
                .iter()
                .filter_map(|&i| d.loops.get(i))
                .map(|l| l.id)
                .collect();
            for &i in super::removable(idx.iter().copied(), d.loops.len())
                .iter()
                .rev()
            {
                d.loops.remove(i);
            }
            shapes::tabs_drop(&mut d.ops, &gone);
            unmake_texts(d, &texts);
            let start = d.loops.len();
            d.loops.extend(result);
            crate::ids::normalize(d);
            (
                d.loops[start..].iter().map(|l| l.id).collect::<Selection>(),
                texts,
            )
        },
        |(sel, _): &(Selection, _)| Some(sel.clone()),
    )?;
    let (_, texts) = o.value;
    Ok(Outcome {
        value: texts,
        changed: o.changed,
        revision: o.revision,
    })
}

/// Replaces one shape by `l` (Simplify, rounding the selected points of the shape being edited).
pub fn replace_shape(doc: &mut Document, l: LoopData) -> Result<Outcome<()>, EditError> {
    let ids = Selection::from([l.id]);
    edit_shapes(doc, None, &ids, false, |s| *s = l.clone())
}

/// Detaches the top-level shapes `ids` from operation `op` (the delete question's Detach); true when one was attached.
pub fn detach(
    doc: &mut Document,
    ids: &Selection,
    op: OperationId,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| crate::deps::detach(d, ids, op))
}

/// Group: the objects `ids` become one group on layer `target`; see `selection::group_on_layer`.
pub fn group_on_layer(
    doc: &mut Document,
    ids: &Selection,
    target: LayerId,
) -> Result<Outcome<Option<Selection>>, EditError> {
    run(doc, Some(tr("Group")), |d| {
        crate::selection::group_on_layer(d, ids, target)
    })
}
