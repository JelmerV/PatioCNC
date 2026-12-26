//! The commit of an edit that gives shapes on the drawing another outline: their manual tabs and chosen start go along
//! (`shapes::keep`). Every command that changes the outline of a loose shape that
//! goes on under its id ends here.
use super::{commit, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::ids::OperationId;
use crate::model::{LoopData, TabPt};
use crate::shapes::keep::{start_after, tabs_after, Kept};
use std::collections::BTreeMap;

/// Puts each of `shapes` in the place of the shape with its id, as one step called `label` or (`continuous`) a frame of the open
/// gesture. The start they come with is not looked at: it is always worked out here, from the place of the start of the shape
/// replaced. So a caller that made a curve of a polyline first, whose start is another part of the way round, cannot get it wrong.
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
        let from = began.filter(|b| start_after(b, now, how) == now.start);
        new.start = start_after(from.unwrap_or(now), &new, how);
        for o in &d.ops {
            let Some(own_list) = o.p.tab_pts.as_ref() else {
                continue;
            };
            let of_this = |v: &[TabPt]| -> Vec<TabPt> {
                v.iter().filter(|t| t.s == new.id).copied().collect()
            };
            let own = of_this(own_list);
            if own.is_empty() {
                continue;
            }
            // only this shape's tabs: a drag may change several shapes in turn
            let first = match doc.operation_before_gesture(o.id) {
                Some(o) => o.p.tab_pts.as_deref().map_or(vec![], of_this),
                None => own.clone(),
            };
            let from = began.filter(|b| tabs_after(&first, b, now, how) == own);
            let mut moved = match from {
                Some(b) => tabs_after(&first, b, &new, how),
                None => tabs_after(&own, now, &new, how),
            }
            .into_iter();
            let list = lists.entry(o.id).or_insert_with(|| own_list.clone());
            // each in the place of one of them in the list
            *list = (std::mem::take(list).into_iter())
                .filter_map(|t| if t.s == new.id { moved.next() } else { Some(t) })
                .collect();
            list.extend(moved);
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
