//! The Trim and Extend commands (Ext 2a-2): a trimmed shape is replaced by its pieces, which join the open ends they meet.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::{run, run_selecting, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::model::LoopData;
use crate::shapes;

/// Trim: shape `id` is replaced by `pieces` (none: it goes, with its manual tabs); pieces whose ends meet other open shapes'
/// ends join them. The result becomes the selection.
pub fn trim(
    doc: &mut Document,
    id: ObjectId,
    pieces: Vec<LoopData>,
) -> Result<Outcome<()>, EditError> {
    let Some(t) = crate::ids::positions(doc.data(), &Selection::from([id]))
        .first()
        .copied()
    else {
        return run(doc, None, |_| ());
    };
    let consumed = if pieces.is_empty() {
        vec![]
    } else {
        doc.consumed_curves(&[id])
    };
    let o = run_selecting(
        doc,
        None,
        |d| {
            let n_before = d.loops.len();
            let mut it = pieces.into_iter();
            match it.next() {
                // the first piece takes the shape's place, so every other shape keeps its position
                Some(first) => {
                    d.loops[t] = first;
                    d.loops.extend(it);
                }
                None => {
                    let gone = d.loops[t].id;
                    d.loops.remove(t);
                    shapes::tabs_drop(&mut d.ops, &[gone]);
                }
            }
            join_after_trim(d, t, n_before)
        },
        |sel| Some(sel.clone()),
    )?;
    doc.note_consumed_curves(consumed);
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Extend: shape `id` is replaced by its extended version `r`; the selection is cleared.
pub fn extend(doc: &mut Document, id: ObjectId, r: LoopData) -> Result<Outcome<()>, EditError> {
    let o = super::edit_shapes(doc, None, &Selection::from([id]), false, |l| *l = r.clone())?;
    doc.sel_mut().clear();
    Ok(o)
}

/// After a trim, the pieces whose ends meet (the cut points of two shapes trimmed against each other)
/// become one path, closed when it comes round, and the result is selected, so what you see is what you get.
fn join_after_trim(d: &mut crate::model::ProjectData, t: usize, n_before: usize) -> Selection {
    let n = d.loops.len();
    // the pieces made now: the one in the shape's place (if the shape is still there) and the appended ones
    let mut made: std::collections::BTreeSet<usize> = (n_before..n).collect();
    if n >= n_before {
        made.insert(t);
    }
    made.retain(|&i| i < n);
    let tol = 0.01;
    let loops = &d.loops;
    let ends = |l: &crate::model::LoopData| -> Vec<[f64; 2]> {
        if l.closed() || l.pts.len() < 4 || l.pt.is_some() {
            return Vec::new();
        }
        let k = l.pts.len();
        vec![
            [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S],
            [
                l.pts[k - 2] as f64 / shapes::S,
                l.pts[k - 1] as f64 / shapes::S,
            ],
        ]
    };
    let mine: Vec<[f64; 2]> = made.iter().flat_map(|&i| ends(&loops[i])).collect();
    let mut scope = made.clone();
    for (j, l) in loops.iter().enumerate() {
        if made.contains(&j) {
            continue;
        }
        if ends(l)
            .iter()
            .any(|e| mine.iter().any(|m| (m[0] - e[0]).hypot(m[1] - e[1]) <= tol))
        {
            scope.insert(j);
        }
    }
    // a curve shape next to the cut keeps its curve: Clean up's Join would make a polyline of it with the pieces, and
    // nothing here names it (Trim's own pieces are polylines, native curves CV4a)
    scope.retain(|&j| !d.loops[j].is_native());
    let opts = crate::cleanup::Options {
        join: true,
        duplicates: false,
        tiny: false,
        tol,
    };
    let (res, removed, _) =
        crate::cleanup::clean_alike(&d.loops, &d.cut_alike(&d.loops), Some(&scope), opts);
    let remap = |i: usize| i - removed.iter().filter(|&&r| r < i).count();
    // the pieces that are new get their ids when the edit normalizes them; the selection is worked out after that by position
    let sel_pos: Vec<usize> = made
        .iter()
        .filter(|i| !removed.contains(i))
        .map(|&i| remap(i))
        .collect();
    if res != d.loops {
        let gone: Vec<ObjectId> = removed
            .iter()
            .filter_map(|&i| d.loops.get(i).map(|l| l.id))
            .collect();
        shapes::tabs_drop(&mut d.ops, &gone);
        d.loops = res;
    }
    crate::flute::normalize_ids(d);
    sel_pos
        .iter()
        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
        .collect()
}
