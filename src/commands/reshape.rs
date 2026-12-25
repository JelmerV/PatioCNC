//! The commit of an edit that gives shapes on the drawing another outline: their manual tabs and chosen start go along
//! (`shapes::keep`). Every command that changes the contour of a loose curve ends here.
use super::{commit, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::ids::OperationId;
use crate::model::{LoopData, TabPt};
use crate::shapes::keep::{start_after, tabs_after, Kept};
use std::collections::BTreeMap;

/// Puts each of `shapes` in the place of the shape with its id, as one step called `label` or (`continuous`) a frame of the open
/// gesture. A start that is not the one of the shape replaced was chosen by the caller, and stays.
///
/// The frames of a gesture count from the shape as it was when the gesture began, not from the frame before: a drag through a
/// place where two parts of the outline meet, or one there and back, leaves every tab on its own part.
pub(super) fn reshape(
    doc: &mut Document,
    label: Option<&str>,
    shapes: Vec<LoopData>,
    how: Kept,
    continuous: bool,
) -> Result<Outcome<()>, EditError> {
    let d = doc.data();
    let mut changes = vec![];
    let mut lists: BTreeMap<OperationId, Vec<TabPt>> = BTreeMap::new();
    for mut new in shapes {
        let Some(now) = d.loops.iter().find(|l| l.id == new.id) else {
            continue;
        };
        let began = doc.shape_before_gesture(new.id).filter(|_| continuous);
        // the gesture may have chosen another start or moved a tab before this: then the frame counts from now
        if new.start == now.start {
            let from = began.filter(|b| start_after(b, now, how) == now.start);
            new.start = start_after(from.unwrap_or(now), &new, how);
        }
        for o in &d.ops {
            let Some(own) = o.p.tab_pts.as_ref() else {
                continue;
            };
            if !own.iter().any(|t| t.s == new.id) {
                continue;
            }
            let first = doc.operation_before_gesture(o.id);
            let first = first.map_or(Some(own), |o| o.p.tab_pts.as_ref());
            let from = (began.zip(first)).filter(|(b, t)| tabs_after(t, b, now, how) == *own);
            let list = lists.entry(o.id).or_insert_with(|| own.clone());
            *list = match from {
                Some((began, first)) => {
                    let moved = tabs_after(first, began, &new, how);
                    let of_this = |(t, m): (&TabPt, TabPt)| if t.s == new.id { m } else { *t };
                    list.iter().zip(moved).map(of_this).collect()
                }
                None => tabs_after(list, now, &new, how),
            };
        }
        if new != *now {
            let edit = ListEdit::Replace {
                id: new.id,
                value: new,
            };
            changes.push(Change::Shape(edit));
        }
    }
    for (id, list) in lists {
        let Some(o) = d.ops.iter().find(|o| o.id == id) else {
            continue;
        };
        if o.p.tab_pts.as_ref() != Some(&list) {
            let mut value = o.clone();
            value.p.tab_pts = Some(list);
            let edit = ListEdit::Replace { id, value };
            changes.push(Change::Operation(Box::new(edit)));
        }
    }
    commit(doc, label, changes, continuous)
}
