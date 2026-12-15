//! Drawing commands (Ext 2a-2): replacing one shape, detaching shapes from an operation and grouping. Clean up, fillet and
//! chamfer and dog-bones are registered tools now (`crate::tools`); what they share with them is [`unmake_texts`].

use crate::selection::Selection;

use super::{edit_shapes, run, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::i18n::tr;
use crate::ids::{LayerId, OperationId};
use crate::model::{LoopData, ProjectData};

/// Makes the texts `texts` plain outlines: their shapes leave the group, and the group goes.
pub(crate) fn unmake_texts(d: &mut ProjectData, texts: &[i64]) {
    for g in texts {
        for l in d.loops.iter_mut().filter(|l| l.grp == Some(*g)) {
            l.grp = None;
        }
        d.groups.retain(|x| x.id != *g);
    }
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
