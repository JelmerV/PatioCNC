//! An open gesture stages inverse changes independently of both history stacks.

use std::collections::HashSet;
use std::mem::discriminant;

use crate::document::edit::{self, Applied, Change, EditError};
use crate::document::Changed;
use crate::model::ProjectData;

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

    pub(crate) fn update(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        changes: Vec<Change>,
        select: Option<Selection>,
    ) -> Result<(Changed, bool), EditError> {
        let Applied {
            changed,
            mut inverse,
        } = apply_changes(data, changes)?;
        let revised = !inverse.is_empty();
        inverse.retain(|change| {
            !matches!(change, Change::SetShapeCounter(_) | Change::SetOpCounter(_))
        });
        edit::prepend_inverse(&mut self.inverse, inverse);
        if let Some(select) = select {
            *selection = select;
        }
        prune_selection(data, selection);
        Ok((changed, revised))
    }

    /// Joins a follow-up batch (the refresh of linked features) to the frame just applied. A gesture with no name of
    /// its own is named now, from the person's frames so far: named when it closes, it would be named after everything
    /// that followed them ("Replace 7 shapes" for the drag of one rectangle).
    pub(crate) fn follow(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        changes: Vec<Change>,
    ) -> Result<(Changed, bool), EditError> {
        if self.label.is_none() {
            let own: Vec<Change> = self.inverse.iter().rev().cloned().collect();
            let label = crate::document::label::of(data, &own);
            self.label = (!label.is_empty()).then_some(label);
        }
        self.update(data, selection, changes, None)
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
