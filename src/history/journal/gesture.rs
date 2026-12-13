//! An open gesture stages inverse changes independently of both history stacks.

use std::collections::HashSet;
use std::mem::discriminant;

use crate::document::edit::{self, Applied, Change, EditError};
use crate::document::Changed;
use crate::model::ProjectData;

use super::{apply_changes, footprints, prune_selection, selection_change, Journal, Selection};

pub(crate) struct Gesture {
    label: String,
    before: Selection,
    inverse: Vec<Change>,
}

impl Gesture {
    pub(crate) fn new(label: String, selection: &Selection) -> Self {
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

    pub(crate) fn commit(
        &self,
        journal: &mut Journal,
        data: &mut ProjectData,
        selection: &Selection,
    ) -> Result<(), EditError> {
        let forward = edit::inspect_inverse(data, self.inverse.iter().rev().cloned())?;
        if forward.changed.any() {
            let fields: HashSet<_> = forward.inverse.iter().map(discriminant).collect();
            let inverse = self
                .inverse
                .iter()
                .rev()
                .filter(|change| fields.contains(&discriminant(*change)))
                .cloned()
                .collect();
            journal.push(
                &self.label,
                Applied {
                    changed: forward.changed,
                    inverse,
                },
                footprints(&forward.inverse),
                selection_change(&self.before, selection),
            );
        }
        Ok(())
    }

    pub(crate) fn cancel(
        &self,
        data: &mut ProjectData,
        selection: &mut Selection,
    ) -> Result<(Changed, bool), EditError> {
        let applied = edit::apply(data, self.inverse.iter().rev().cloned())?;
        let revised = !applied.inverse.is_empty() || *selection != self.before;
        selection.clone_from(&self.before);
        Ok((applied.changed, revised))
    }
}
