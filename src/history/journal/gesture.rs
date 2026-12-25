//! An open gesture stages inverse changes independently of both history stacks.

use std::collections::HashSet;
use std::mem::discriminant;

use crate::document::edit::{self, Applied, Change, EditError, ListEdit};
use crate::document::Changed;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, ProjectData};

use super::{apply_changes, footprints, prune_selection, selection_change, Journal, Selection};

pub(crate) struct Gesture {
    /// `None`: named from the net change when it closes.
    label: Option<String>,
    before: Selection,
    inverse: Vec<Change>,
}

impl Gesture {
    pub(crate) fn new(label: Option<String>, selection: &Selection) -> Self {
        Self {
            label,
            before: selection.clone(),
            inverse: Vec::new(),
        }
    }

    /// Shape `id` as it was when the gesture began, when the gesture changed it.
    pub(crate) fn shape_before(&self, id: ObjectId) -> Option<&LoopData> {
        self.inverse.iter().find_map(|c| match c {
            Change::Shape(ListEdit::Replace { value, .. }) if value.id == id => Some(value),
            _ => None,
        })
    }

    /// Operation `id` as it was when the gesture began, when the gesture changed it.
    pub(crate) fn operation_before(&self, id: OperationId) -> Option<&Operation> {
        self.inverse.iter().find_map(|c| match c {
            Change::Operation(e) => match &**e {
                ListEdit::Replace { value, .. } if value.id == id => Some(value),
                _ => None,
            },
            _ => None,
        })
    }

    /// Applies one frame and joins it to the gesture. When it changed the drawing or the rest, `follow` is asked for the
    /// changes that bring the project up to date with it (the refresh of linked features), which join the gesture too.
    /// Atomic like [`Journal::record_followed`]: a refused follow-up takes the frame back as well, with
    /// [`EditError::FollowUp`]. Returns what changed and whether the data changed at all (counters included).
    pub(crate) fn update(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        changes: Vec<Change>,
        select: Option<Selection>,
        follow: impl FnOnce(&ProjectData) -> Vec<Change>,
    ) -> Result<(Changed, bool), EditError> {
        let Applied {
            mut changed,
            mut inverse,
        } = apply_changes(data, changes)?;
        if changed.any() {
            let more = follow(data);
            if !more.is_empty() {
                // A gesture with no name of its own is named now, from the person's frames so far: named when it closes,
                // it would be named after everything that followed them ("Replace 7 shapes" for the drag of one rectangle).
                let label = self.label.is_none().then(|| {
                    let mut own = self.inverse.clone();
                    edit::prepend_inverse(&mut own, inverse.clone());
                    own.reverse();
                    crate::document::label::of(data, &own)
                });
                match apply_changes(data, more) {
                    Ok(followed) => {
                        changed = changed.or(followed.changed);
                        let mut both = followed.inverse;
                        both.append(&mut inverse);
                        inverse = both;
                        if let Some(label) = label {
                            self.label = (!label.is_empty()).then_some(label);
                        }
                    }
                    Err(e) => {
                        // the frame's inverse is exact: taking it back leaves the gesture as it was
                        if edit::apply(data, inverse.clone()).is_err() {
                            // not expected; if it happens, the frame joins the gesture so closing or cancelling takes it
                            self.join(data, selection, inverse, select);
                        }
                        return Err(EditError::FollowUp(Box::new(e)));
                    }
                }
            }
        }
        let revised = !inverse.is_empty();
        self.join(data, selection, inverse, select);
        Ok((changed, revised))
    }

    fn join(
        &mut self,
        data: &ProjectData,
        selection: &mut Selection,
        mut inverse: Vec<Change>,
        select: Option<Selection>,
    ) {
        inverse.retain(|change| {
            !matches!(change, Change::SetShapeCounter(_) | Change::SetOpCounter(_))
        });
        edit::prepend_inverse(&mut self.inverse, inverse);
        if let Some(select) = select {
            *selection = select;
        }
        prune_selection(data, selection);
    }

    /// Records the gesture's net change as one step. False when it ended where it began (no step).
    pub(crate) fn commit(
        &self,
        journal: &mut Journal,
        data: &mut ProjectData,
        selection: &Selection,
    ) -> Result<bool, EditError> {
        let forward = edit::inspect_inverse(data, self.inverse.iter().rev().cloned())?;
        if forward.changed.any() {
            let fields: HashSet<_> = forward.inverse.iter().map(discriminant).collect();
            let inverse: Vec<Change> = self
                .inverse
                .iter()
                .rev()
                .filter(|change| fields.contains(&discriminant(*change)))
                .cloned()
                .collect();
            let label = self
                .label
                .clone()
                .unwrap_or_else(|| crate::document::label::of(data, &inverse));
            journal.push(
                label,
                Applied {
                    changed: forward.changed,
                    inverse,
                },
                footprints(&forward.inverse),
                selection_change(&self.before, selection),
            );
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn cancel(
        &self,
        data: &mut ProjectData,
        selection: &mut Selection,
    ) -> Result<(Changed, bool), EditError> {
        // replayed like an undo: view choices of operations the gesture added are repaired, not refused
        let back: Vec<Change> = self.inverse.iter().rev().cloned().collect();
        let applied = edit::replay(data, &back)?;
        let revised = !applied.inverse.is_empty() || *selection != self.before;
        selection.clone_from(&self.before);
        Ok((applied.changed, revised))
    }
}
