//! Linked design features (`shapes::linked`: Tile Fill, Linked Offset, Fillet and Inlay) as commands. Each makes one
//! step and selects the feature's outlines; a refused feature changes nothing and says why. `Document` refreshes every
//! feature after any step, so these only place or change the definition and its first outlines.

use super::{derived, outcome, Outcome};
use crate::document::edit::EditError;
use crate::document::{Changed, Document};
use crate::ids::LayerId;
use crate::parts::lift;
use crate::selection::Selection;
use crate::shapes::linked::{self, Feature};

/// The outlines of the feature a command placed, or why the feature was refused.
pub type Placed = Result<Selection, &'static str>;

fn place(
    doc: &mut Document,
    label: &str,
    f: impl FnOnce(&mut crate::model::ProjectData) -> Placed,
) -> Result<Outcome<Placed>, EditError> {
    doc.end_continuous();
    // a text along an outline of the feature follows it in this step
    let (placed, changes, sets) = derived(doc.data(), f);
    // a refused feature leaves the project as it was, whatever the helper touched on its working copy
    let Ok(outlines) = placed else {
        return Ok(outcome(doc, placed, Changed::default()));
    };
    // the selection is part of the step: undoing the feature puts the earlier selection back
    let selected = Some(outlines.clone());
    let changed = doc.remaking(sets.remade, |doc| {
        doc.apply_selecting(Some(label), changes, selected)
    })?;
    doc.note_followed(sets.note, false);
    Ok(outcome(doc, Ok(outlines), changed))
}

/// Adds linked feature `feature` (`editing` none), with new outlines on `layer`, or changes the settings and sources of
/// the feature of group `editing`; its outlines become the selection. A feature of a shape in a group without linked copies goes into
/// that group; all its sources have to be in it.
pub fn put(
    doc: &mut Document,
    editing: Option<i64>,
    feature: Feature,
    layer: Option<LayerId>,
) -> Result<Outcome<Placed>, EditError> {
    let label = feature.label();
    let sources: Selection = feature.sources().collect();
    // sources in a group: the feature is made beside them, and the group stays selected when it was
    if editing.is_none() && lift::needs(doc.data(), &sources) {
        let selected = doc.selection().clone();
        return place(doc, label, |d| {
            let made = |d: &mut crate::model::ProjectData, _: &Selection| {
                let ids = linked::put(d, None, feature, layer)?;
                let from = |id| (id, sources.iter().copied().collect());
                Ok((ids.clone(), ids.into_iter().map(from).collect()))
            };
            lift::through(d, &sources, made, &selected).map(|(ids, _)| ids)
        });
    }
    place(doc, label, |d| linked::put(d, editing, feature, layer))
}

/// Linked Inlay: the pocket and plug operations for the closed outlines of `sel`, with the mirrored plug kept as a linked
/// feature on `layer`; the plug's outlines become the selection.
pub fn add_inlay(
    doc: &mut Document,
    sel: &Selection,
    layer: Option<LayerId>,
) -> Result<Outcome<Placed>, EditError> {
    place(doc, crate::i18n::tr("Linked Inlay"), |d| {
        // the plug of outlines in a group goes beside them in it
        let made = |d: &mut crate::model::ProjectData, sources: &Selection| {
            let ids = linked::add_inlay(d, sources, layer)?;
            let from = |id| (id, sources.iter().copied().collect());
            Ok((ids.clone(), ids.into_iter().map(from).collect()))
        };
        lift::through(d, sel, made, sel).map(|(ids, _)| ids)
    })
}
