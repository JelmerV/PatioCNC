//! Typed application commands (R3.2, K13): free functions over [`Document`] that build a batch of typed
//! [`Change`]s from the current project and apply it through the journal, returning an [`Outcome`]. Each has a pure builder
//! beside it (`&ProjectData` in, `Vec<Change>` out) so the GUI, the CLI and headless tests run the same decision.
//!
//! Commands never take a closure over the project. A batch includes its own reference repairs (manual tabs on a deleted
//! shape, an array or Part left without users), so its inverse puts them back.

use std::collections::{BTreeSet, HashSet};

use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::{Changed, Document};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::shapes;

/// What a command did: its value, which part of the project changed and the document's edit version afterwards (the
/// revision a generation or export request carries).
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome<T> {
    pub value: T,
    pub changed: Changed,
    pub revision: u64,
}

fn outcome<T>(doc: &Document, value: T, changed: Changed) -> Outcome<T> {
    Outcome {
        value,
        changed,
        revision: doc.edit_ver(),
    }
}

/// Replacements for the top-level shapes whose id is in `ids`, each changed by `f`; shapes `f` leaves equal are left out.
pub fn update_shapes(
    d: &ProjectData,
    ids: &BTreeSet<u64>,
    mut f: impl FnMut(&mut LoopData),
) -> Vec<Change> {
    if ids.is_empty() {
        return Vec::new();
    }
    d.loops
        .iter()
        .filter(|l| ids.contains(&l.id.get()))
        .filter_map(|l| {
            let mut v = l.clone();
            f(&mut v);
            (v != *l).then_some(Change::Shape(ListEdit::Replace { id: v.id, value: v }))
        })
        .collect()
}

/// Replacements for the operations `f` changes.
pub fn update_operations(d: &ProjectData, mut f: impl FnMut(&mut Operation)) -> Vec<Change> {
    d.ops
        .iter()
        .filter_map(|o| {
            let mut v = o.clone();
            f(&mut v);
            (v != *o).then_some(Change::Operation(Box::new(ListEdit::Replace {
                id: v.id,
                value: v,
            })))
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------------------------- P1

/// The batch that selects work coordinate system `wcs` (G54 = 0) for the job; empty when it is already chosen.
pub fn job_wcs_changes(d: &ProjectData, wcs: u8) -> Vec<Change> {
    if d.job.wcs == wcs {
        return Vec::new();
    }
    let mut job = d.job.clone();
    job.wcs = wcs;
    vec![Change::SetJob(job)]
}

/// P1: chooses the job's work coordinate system. The value is whether it changed.
pub fn set_job_wcs(doc: &mut Document, wcs: u8) -> Result<Outcome<bool>, EditError> {
    let changes = job_wcs_changes(doc.data(), wcs);
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, changed.any(), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P2

/// The batch that moves the selection by `(dx, dy)` mm: its shapes and its unlocked Part instances (as
/// `parts::translate_selection`).
pub fn translate_changes(d: &ProjectData, sel: &BTreeSet<u64>, dx: f64, dy: f64) -> Vec<Change> {
    let mut out = update_shapes(d, sel, |l| shapes::translate(l, dx, dy));
    out.extend(
        d.instances
            .iter()
            .filter(|i| sel.contains(&i.id.get()) && !i.lock)
            .filter_map(|i| {
                let mut v = i.clone();
                v.x += dx;
                v.y += dy;
                (v != *i).then_some(Change::Instance(ListEdit::Replace { id: v.id, value: v }))
            }),
    );
    out
}

/// P2: moves the selection by `(dx, dy)` mm as one step. The selection is kept.
pub fn translate_selection(
    doc: &mut Document,
    sel: &BTreeSet<u64>,
    dx: f64,
    dy: f64,
) -> Result<Outcome<()>, EditError> {
    let changes = translate_changes(doc.data(), sel, dx, dy);
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, (), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P3

/// The batch that deletes the selected top-level shapes and Part instances with the repairs the deletion needs: manual tabs on
/// a deleted shape, a Part left without instances and a live array left without its original go too (as
/// `shapes::delete_shapes` and `parts::delete_instances`, then the reference repair of an edit).
pub fn delete_changes(d: &ProjectData, sel: &BTreeSet<u64>) -> Vec<Change> {
    let gone: HashSet<ObjectId> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id.get()))
        .map(|l| l.id)
        .collect();
    let gone_inst: HashSet<ObjectId> = d
        .instances
        .iter()
        .filter(|i| sel.contains(&i.id.get()))
        .map(|i| i.id)
        .collect();
    if gone.is_empty() && gone_inst.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Change> = gone
        .iter()
        .map(|&id| Change::Shape(ListEdit::Remove { id }))
        .collect();
    // keep the order of the list, so the batch (and its label) does not depend on hashing
    out.sort_by_key(|c| match c {
        Change::Shape(ListEdit::Remove { id }) => d.loops.iter().position(|l| l.id == *id),
        _ => None,
    });
    out.extend(update_operations(d, |o| {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.retain(|t| !gone.contains(&t.s));
        }
    }));
    out.extend(
        d.instances
            .iter()
            .filter(|i| gone_inst.contains(&i.id))
            .map(|i| Change::Instance(ListEdit::Remove { id: i.id })),
    );
    let used_parts: HashSet<ObjectId> = d
        .instances
        .iter()
        .filter(|i| !gone_inst.contains(&i.id))
        .map(|i| i.part)
        .collect();
    out.extend(
        d.parts
            .iter()
            .filter(|p| !used_parts.contains(&p.id))
            .map(|p| Change::Part(ListEdit::Remove { id: p.id })),
    );
    let used_arrays: HashSet<i64> = d
        .loops
        .iter()
        .filter(|l| !gone.contains(&l.id))
        .filter_map(|l| l.arr)
        .chain(
            d.instances
                .iter()
                .filter(|i| !gone_inst.contains(&i.id))
                .filter_map(|i| i.arr),
        )
        .collect();
    out.extend(
        d.arrays
            .iter()
            .filter(|a| !used_arrays.contains(&a.id))
            .map(|a| Change::Array(ListEdit::Remove { id: a.id })),
    );
    out
}

/// P3: deletes the selected shapes and instances as one step, with their repairs (see [`delete_changes`]). The deleted
/// objects leave the selection; undo brings them back selected.
pub fn delete_selection(doc: &mut Document, sel: &BTreeSet<u64>) -> Result<Outcome<()>, EditError> {
    let changes = delete_changes(doc.data(), sel);
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, (), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P4

/// The batch that adds an operation of `kind` (not Inlay, which adds two) for the selection, as `shapes::add_operation`:
/// the new operation, its id counter, the selected shapes and Part features joining it, and the panels showing it. Also
/// the new id and the operations the shapes were already cut by.
pub fn add_operation_changes(
    d: &ProjectData,
    sel: &BTreeSet<u64>,
    kind: OpKind,
) -> Option<(Vec<Change>, OperationId, Vec<OperationId>)> {
    if kind == OpKind::Inlay {
        return None;
    }
    let mut p = shapes::new_op_params(d, kind);
    let members = kind != OpKind::Relief && kind != OpKind::Photo;
    // manual tabs copied from the last operation stay only on shapes the new one cuts (the reference repair of an edit)
    if let Some(v) = p.tab_pts.as_mut() {
        v.retain(|t| members && sel.contains(&t.s.get()) && d.loops.iter().any(|l| l.id == t.s));
    }
    let highest = d.ops.iter().map(|o| o.id.get()).max().unwrap_or(0);
    let counter = d.oid.max(highest).saturating_add(1);
    let id = OperationId::allocated(counter);
    let from = shapes::link_new_operation(d, sel, id, kind);
    let mut out = vec![
        Change::Operation(Box::new(ListEdit::Insert {
            at: d.ops.len(),
            value: Operation {
                name: String::new(),
                id,
                p,
            },
        })),
        Change::SetOpCounter(counter),
    ];
    if members {
        out.extend(update_shapes(d, sel, |l| {
            l.add_operation(id);
        }));
        let features = crate::parts::feature_ids(d, sel);
        out.extend(d.parts.iter().filter_map(|p| {
            let mut v = p.clone();
            for l in v
                .loops
                .iter_mut()
                .filter(|l| features.contains(&l.id.get()))
            {
                l.add_operation(id);
            }
            (v != *p).then_some(Change::Part(ListEdit::Replace { id: v.id, value: v }))
        }));
    }
    out.push(Change::SetActiveOperation(Some(id)));
    Some((out, id, from))
}

/// A new operation's id and the operations the shapes were already cut by.
pub type NewOperation = (OperationId, Vec<OperationId>);

/// P4: adds an operation of `kind` for the selection as one step and shows it. `None` for Inlay, which has its own command.
pub fn add_operation(
    doc: &mut Document,
    sel: &BTreeSet<u64>,
    kind: OpKind,
) -> Result<Outcome<Option<NewOperation>>, EditError> {
    let Some((changes, id, from)) = add_operation_changes(doc.data(), sel, kind) else {
        return Ok(outcome(doc, None, Changed::default()));
    };
    let changed = doc.apply(None, changes)?;
    Ok(outcome(doc, Some((id, from)), changed))
}

// ------------------------------------------------------------------------------------------------------------------- P5

/// P5: one frame of a move drag. Joins the open gesture (or opens one); `Document::end_continuous` makes the whole drag one
/// step and `Document::cancel_continuous` puts everything back.
pub fn drag_selection(
    doc: &mut Document,
    sel: &BTreeSet<u64>,
    dx: f64,
    dy: f64,
) -> Result<Outcome<()>, EditError> {
    let changes = translate_changes(doc.data(), sel, dx, dy);
    let changed = doc.apply_continuous(None, changes)?;
    Ok(outcome(doc, (), changed))
}

#[cfg(test)]
mod tests;
