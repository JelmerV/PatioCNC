//! Headless inverse history for typed transactions. Document adopts this storage in phase 2a.
//! Run all content edits on the same detached project through the journal while it is in use.

use std::collections::{BTreeSet, HashMap};
use std::mem::discriminant;
use std::num::NonZeroUsize;

use crate::document::edit::{self, Change, EditError};
use crate::document::Changed;
use crate::ids::ObjectId;
use crate::model::ProjectData;

use super::{Kind, Scope};

mod footprint;
mod memory;
use footprint::Footprint;

/// The existing production entry limit. The byte limit is explicit until its default is approved.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub entries: NonZeroUsize,
    pub bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            entries: NonZeroUsize::new(60).unwrap_or(NonZeroUsize::MIN),
            bytes: usize::MAX,
        }
    }
}

pub type Selection = BTreeSet<ObjectId>;

struct SelectionChange {
    before: Box<[ObjectId]>,
    after: Box<[ObjectId]>,
}

struct Entry {
    label: String,
    changes: Box<[Change]>,
    kind: Kind,
    footprint: Footprint,
    selection: Option<SelectionChange>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum StepError {
    /// A Both step cannot cross a project step in the drawing scope (M1).
    MixedScope { intervening: String },
    /// A skipped step has overlapping writes, references, or collection positions.
    Conflict { intervening: String },
    /// Replay failed validation without changing the state or moving the entry.
    Invalid(EditError),
}

#[derive(Default)]
pub struct Journal {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    budget: Budget,
    retained_bytes: usize,
}

impl Journal {
    pub fn new(budget: Budget) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    /// The newest entry can exceed the requested byte budget on its own.
    pub fn over_budget(&self) -> bool {
        self.retained_bytes > self.budget.bytes
    }

    /// Apply a discrete transaction. View and allocation counter changes take effect
    /// immediately but don't enter history. Selection-only and no-op edits keep redo.
    pub fn record(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        label: impl Into<String>,
        changes: Vec<Change>,
        select: Option<Selection>,
    ) -> Result<Changed, EditError> {
        // Each variant targets one project field. Keep its forward dependencies
        // separate until staging tells us which fields actually changed.
        let mut forward = HashMap::<_, Footprint>::new();
        for change in &changes {
            forward.entry(discriminant(change)).or_default().add(change);
        }

        let (mut sid, mut oid) = (data.sid, data.oid);
        let changes = changes.into_iter().map(|change| match change {
            Change::SetShapeCounter(n) => {
                sid = sid.max(n);
                Change::SetShapeCounter(sid)
            }
            Change::SetOpCounter(n) => {
                oid = oid.max(n);
                Change::SetOpCounter(oid)
            }
            other => other,
        });
        let mut applied = edit::apply(data, changes)?;

        let mut next_selection = select.unwrap_or_else(|| selection.clone());
        prune_selection(data, &mut next_selection);
        let selection_change = (next_selection != *selection).then(|| SelectionChange {
            before: selection.iter().copied().collect(),
            after: next_selection.iter().copied().collect(),
        });
        *selection = next_selection;

        let kind = match (applied.changed.drawing, applied.changed.rest) {
            (false, false) => return Ok(applied.changed),
            (true, false) => Kind::Drawing,
            (false, true) => Kind::Project,
            (true, true) => Kind::Both,
        };
        applied.inverse.retain(is_history_change);
        let mut footprint = Footprint::default();
        for change in &applied.inverse {
            if let Some(field) = forward.remove(&discriminant(change)) {
                footprint.merge(field);
            }
            footprint.add(change);
        }
        if selection_change.is_some() {
            footprint.write_selection();
        }
        footprint.finish();

        self.invalidate_redo(kind, &footprint);
        self.undo.push(Entry {
            label: label.into(),
            changes: applied.inverse.into_boxed_slice(),
            kind,
            footprint,
            selection: selection_change,
        });
        self.enforce_budget(true);
        Ok(applied.changed)
    }

    pub fn undo(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        scope: Scope,
    ) -> Result<Option<Changed>, StepError> {
        self.step(data, selection, scope, true)
    }

    pub fn redo(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        scope: Scope,
    ) -> Result<Option<Changed>, StepError> {
        self.step(data, selection, scope, false)
    }

    fn step(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        scope: Scope,
        undo: bool,
    ) -> Result<Option<Changed>, StepError> {
        let (from, to) = if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let Some(index) = from.iter().rposition(|entry| entry.kind.matches(scope)) else {
            return Ok(None);
        };
        let entry = &from[index];
        for skipped in &from[index + 1..] {
            if entry.kind == Kind::Both {
                return Err(StepError::MixedScope {
                    intervening: skipped.label.clone(),
                });
            }
            if entry.footprint.conflicts(&skipped.footprint) {
                return Err(StepError::Conflict {
                    intervening: skipped.label.clone(),
                });
            }
        }

        // Keep the entry in place until replay validates. The opposite batch is built
        // from the values actually replaced in the current state.
        let applied = edit::replay(data, &entry.changes).map_err(StepError::Invalid)?;
        let mut entry = from.remove(index);
        entry.changes = applied.inverse.into_boxed_slice();
        if let Some(change) = &entry.selection {
            let ids = if undo { &change.before } else { &change.after };
            *selection = ids.iter().copied().collect();
            prune_selection(data, selection);
        } else if !selection.is_empty() {
            // A later edit may have selected an object removed by this replay.
            // Remember that transition in chronological order for the return trip.
            let mut live = selection.clone();
            prune_selection(data, &mut live);
            if live != *selection {
                let (before, after) = if undo {
                    (&live, &*selection)
                } else {
                    (&*selection, &live)
                };
                entry.selection = Some(SelectionChange {
                    before: before.iter().copied().collect(),
                    after: after.iter().copied().collect(),
                });
                entry.footprint.write_selection();
                entry.footprint.finish();
                *selection = live;
            }
        }
        to.push(entry);
        self.enforce_budget(!undo);
        Ok(Some(applied.changed))
    }

    fn invalidate_redo(&mut self, kind: Kind, footprint: &Footprint) {
        // Visit in replay order. If a prerequisite redo is removed, also remove
        // steps that cannot commute past it. Disjoint opposite-scope redo survives.
        let mut removed = Vec::<Footprint>::new();
        for index in (0..self.redo.len()).rev() {
            let entry = &self.redo[index];
            if kind == Kind::Both
                || entry.kind == Kind::Both
                || kind == entry.kind
                || footprint.conflicts(&entry.footprint)
                || removed.iter().any(|f| f.conflicts(&entry.footprint))
            {
                removed.push(self.redo.remove(index).footprint);
            }
        }
    }

    fn enforce_budget(&mut self, newest_undo: bool) {
        self.retained_bytes = memory::retained_bytes(&self.undo, &self.redo);
        while self.undo.len() + self.redo.len() > 1
            && (self.undo.len() + self.redo.len() > self.budget.entries.get() || self.over_budget())
        {
            // Evict the farthest undo first, then the farthest redo. Evicting a
            // middle entry could leave a surviving replay without its prerequisite.
            if self.undo.len() > usize::from(newest_undo) {
                self.undo.remove(0);
            } else {
                self.redo.remove(0);
            }
            self.retained_bytes = memory::retained_bytes(&self.undo, &self.redo);
        }
    }
}

fn is_history_change(change: &Change) -> bool {
    !matches!(
        change,
        Change::SetActiveOperation(_)
            | Change::SetHiddenOperations(_)
            | Change::SetShapeCounter(_)
            | Change::SetOpCounter(_)
    )
}

fn prune_selection(data: &ProjectData, selection: &mut Selection) {
    if selection.len() <= 16 {
        selection.retain(|id| id.is_real() && crate::selection::item(data, id.get()).is_some());
    } else {
        let mut live = crate::ids::all_ids(data);
        for part in &data.parts {
            live.remove(&part.id);
        }
        selection.retain(|id| live.contains(id));
    }
}

#[cfg(test)]
mod tests;
