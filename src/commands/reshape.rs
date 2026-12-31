//! The commit of an edit that gives shapes on the drawing another outline. Their manual tabs and chosen start go along in the document
//! (`document::places`).
use super::{commit, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::model::LoopData;

/// Puts each of `shapes` in the place of the shape with its id, as one step called `label` or, `continuous`, a frame of the open gesture.
/// The start of the shape stays what it is: an edit gives the outline, and the document says what that made of the start.
pub(super) fn reshape(
    doc: &mut Document,
    label: Option<&str>,
    shapes: Vec<LoopData>,
    continuous: bool,
) -> Result<Outcome<()>, EditError> {
    let replace = |l: LoopData| {
        let now = doc.data().loops.iter().find(|n| n.id == l.id)?;
        let start = now.start;
        let value = LoopData { start, ..l };
        (value != *now).then_some(Change::Shape(ListEdit::Replace { id: now.id, value }))
    };
    let changes = shapes.into_iter().filter_map(replace).collect();
    commit(doc, label, changes, continuous)
}
