//! Manual-tab commands (Ext 2b-1): an operation's own tabs are typed operation edits; a placed Part's tabs live in its Part.

use super::{edit_operation, run, run_continuous, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::ids::ObjectId;
use crate::ids::OperationId;
use crate::model::TabPt;
use crate::parts;

/// Adds a manual tab at `anchor` to operation `op`.
pub fn add(doc: &mut Document, op: OperationId, anchor: TabPt) -> Result<Outcome<()>, EditError> {
    edit_operation(doc, None, op, false, |o| {
        if let Some(v) = o.p.tab_pts.as_mut() {
            v.push(anchor);
        }
    })
}

/// One frame of dragging manual tab `i` of operation `op` to `anchor`.
pub fn drag(
    doc: &mut Document,
    op: OperationId,
    i: usize,
    anchor: TabPt,
) -> Result<Outcome<()>, EditError> {
    edit_operation(doc, None, op, true, |o| {
        if let Some(t) = o.p.tab_pts.as_mut().and_then(|v| v.get_mut(i)) {
            *t = anchor;
        }
    })
}

/// Removes manual tab `i` of operation `op`.
pub fn remove(doc: &mut Document, op: OperationId, i: usize) -> Result<Outcome<()>, EditError> {
    edit_operation(doc, None, op, false, |o| {
        if let Some(v) = o.p.tab_pts.as_mut() {
            if i < v.len() {
                v.remove(i);
            }
        }
    })
}

/// Adds a tab of operation `op` to the Part placed as instance `inst`, where `w` meets its shape `shape`.
pub fn add_part_tab(
    doc: &mut Document,
    op: OperationId,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| parts::add_part_tab(d, op, shape, inst, w))
}

/// One frame of dragging tab `index` of Part `part` to where `w` meets Part shape `shape` on instance `inst`.
pub fn drag_part_tab(
    doc: &mut Document,
    part: ObjectId,
    index: usize,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Result<Outcome<bool>, EditError> {
    run_continuous(doc, None, |d| {
        parts::move_part_tab(d, part, index, shape, inst, w)
    })
}

/// Removes tab `index` of Part `part`.
pub fn remove_part_tab(
    doc: &mut Document,
    part: ObjectId,
    index: usize,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| parts::remove_part_tab(d, part, index))
}
