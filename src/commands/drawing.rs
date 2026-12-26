//! Drawing commands (Ext 2a-2): replacing one shape, and detaching shapes from an operation. Clean up, fillet and
//! chamfer and dog-bones are registered tools now (`crate::tools`); what they share with them is [`unmake_texts`].

use crate::selection::Selection;

use super::reshape::reshape;
use super::{run, Outcome};
use crate::document::edit::EditError;
use crate::document::{Document, FrameOf};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::shapes::keep::Kept;

/// Makes the texts `texts` plain outlines: their shapes leave the group, and the group goes.
pub(crate) fn unmake_texts(d: &mut ProjectData, texts: &[i64]) {
    for g in texts {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
            l.grp = None;
        }
        d.groups.retain(|x| x.id != *g);
    }
}

/// Replaces one shape by `l`, the same shape with another outline (Simplify of the shape being edited); its manual tabs and
/// chosen start keep their places on it.
pub fn replace_shape(doc: &mut Document, l: LoopData) -> Result<Outcome<()>, EditError> {
    doc.on_purpose(|doc| reshape(doc, None, vec![l], Kept::Nearest, None))
}

/// Changes the points of the polyline `id` with `f`, as one step or (`continuous`) a frame of the open gesture. A manual tab and a
/// chosen start stay on their edge when `f` only moves points, and at their place when it adds or takes away some.
pub fn edit_points(
    doc: &mut Document,
    id: ObjectId,
    continuous: bool,
    f: impl FnOnce(&mut LoopData),
) -> Result<Outcome<()>, EditError> {
    let mut l = (doc.data().loops.iter().find(|l| l.id == id)).cloned();
    if let Some(l) = l.as_mut() {
        f(l);
    }
    let l = l.into_iter().collect();
    if continuous {
        return doc.frame(FrameOf::Outline(id), |doc, began| {
            reshape(doc, None, l, Kept::Along, Some(began))
        });
    }
    reshape(doc, None, l, Kept::Along, None)
}

/// Detaches the top-level shapes `ids` from operation `op` (the delete question's Detach); true when one was attached.
pub fn detach(
    doc: &mut Document,
    ids: &Selection,
    op: OperationId,
) -> Result<Outcome<bool>, EditError> {
    run(doc, None, |d| crate::deps::detach(d, ids, op))
}
