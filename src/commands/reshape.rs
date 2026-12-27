//! The commit of an edit that gives shapes on the drawing another outline: their manual tabs and chosen start go along
//! (`shapes::keep`). Every command that changes the outline of a loose shape that
//! goes on under its id ends here.
use super::{commit, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::ids::OperationId;
use crate::model::{LoopData, ProjectData, ShapeGroup, TabPt};
use crate::shapes::keep::{start_after, tabs_after, Kept};
use crate::shapes::numbers;
use std::collections::BTreeMap;

/// The changes that make the groups of `d` with the numbers of `groups` these.
pub(super) fn put_back(groups: &[ShapeGroup], d: &ProjectData) -> Vec<Change> {
    let other = |v: &&ShapeGroup| d.groups.iter().any(|g| g.id == v.id && g != *v);
    let replace = |v: &ShapeGroup| ListEdit::Replace {
        id: v.id,
        value: v.clone(),
    };
    (groups.iter().filter(other))
        .map(|v| Change::Group(replace(v)))
        .collect()
}

/// Puts each of `shapes` in the place of the shape with its id, as one step called `label` or, with `began`, a frame of the open
/// gesture. The start they come with is not looked at: it is always worked out here, from the place of the start of the shape
/// replaced. So a caller that made a curve of a polyline first, whose start is another part of the way round, cannot get it wrong.
///
/// The frames of an edit count from `began`, the project as it was when the edit began ([`Document::frame`]), not from the frame
/// before: a drag through a place where two parts of the outline meet, or one there and back, leaves every tab on its own part.
pub(super) fn reshape(
    doc: &mut Document,
    label: Option<&str>,
    shapes: Vec<LoopData>,
    how: Kept,
    began: Option<&ProjectData>,
) -> Result<Outcome<()>, EditError> {
    let d = doc.data();
    let mut changes = vec![];
    // the corners picked on a shape are counted from where the edit began, too
    let mut groups = began.unwrap_or(d).groups.clone();
    groups.retain(|g| numbers::reads(g, |id| shapes.iter().any(|l| l.id == id)));
    let mut lists: BTreeMap<OperationId, Vec<TabPt>> = BTreeMap::new();
    for mut new in shapes {
        let Some(now) = d.loops.iter().find(|l| l.id == new.id) else {
            continue;
        };
        let was = began.and_then(|b| b.loops.iter().find(|l| l.id == new.id));
        let was = was.unwrap_or(now);
        new.start = start_after(was, &new, how);
        numbers::edited(&mut groups, was, &new, how == Kept::Along);
        for o in &d.ops {
            let Some(own_list) = o.p.tab_pts.as_ref() else {
                continue;
            };
            let first = began.and_then(|b| b.ops.iter().find(|b| b.id == o.id));
            let first = first.unwrap_or(o).p.tab_pts.iter().flatten();
            let own: Vec<TabPt> = first.filter(|t| t.s == new.id).copied().collect();
            if own.is_empty() {
                continue;
            }
            let mut moved = tabs_after(&own, was, &new, how).into_iter();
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
    changes.extend(put_back(&groups, d));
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
    commit(doc, label, changes, began.is_some())
}
