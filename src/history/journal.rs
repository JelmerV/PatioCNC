//! Headless inverse history for typed transactions. Document adopts this storage in phase 2a.
//! Run all content edits on the same detached project through the journal while it is in use.

use std::collections::{BTreeSet, HashMap};
use std::mem::{discriminant, Discriminant};
use std::num::NonZeroUsize;

use crate::document::edit::{self, Applied, Change, EditError, ListEdit};
use crate::document::Changed;
use crate::ids::{ObjectId, OperationId};
use crate::model::ProjectData;

use super::{Kind, Scope};

mod footprint;
mod gesture;
mod memory;
pub use footprint::Footprint;
pub(crate) use gesture::Gesture;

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
    pub(crate) before: Box<[ObjectId]>,
    pub(crate) after: Box<[ObjectId]>,
}

pub struct Entry {
    pub label: String,
    pub(crate) changes: Box<[Change]>,
    pub kind: Kind,
    pub footprint: Footprint,
    pub(crate) selection: Option<SelectionChange>,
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

    pub(crate) fn undo_entries(&self) -> &[Entry] {
        &self.undo
    }

    pub(crate) fn redo_entries(&self) -> &[Entry] {
        &self.redo
    }

    /// The newest entry can exceed the requested byte budget on its own.
    pub fn over_budget(&self) -> bool {
        self.retained_bytes > self.budget.bytes
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::new(self.budget);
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
        let forward = footprints(&changes);
        let applied = apply_changes(data, changes)?;
        let mut next_selection = select.unwrap_or_else(|| selection.clone());
        prune_selection(data, &mut next_selection);
        let selection_change = selection_change(selection, &next_selection);
        *selection = next_selection;
        let changed = applied.changed;
        self.push(label, applied, forward, selection_change);
        Ok(changed)
    }

    fn push(
        &mut self,
        label: impl Into<String>,
        mut applied: Applied,
        mut forward: HashMap<Discriminant<Change>, Footprint>,
        selection_change: Option<SelectionChange>,
    ) {
        let kind = match (applied.changed.drawing, applied.changed.rest) {
            (false, false) => return,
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

    pub(crate) fn reconcile_tools(
        &mut self,
        tools_changed: bool,
        reassigned: &[OperationId],
        removed_cutter_ids: &[&str],
    ) -> Vec<String> {
        self.reconcile_sync(
            &Footprint::tool_sync(tools_changed, reassigned),
            removed_cutter_ids,
        )
    }

    pub(crate) fn reconcile_machine(&mut self, machine: bool, safe_z: bool) -> Vec<String> {
        self.reconcile_sync(&Footprint::machine_sync(machine, safe_z), &[])
    }

    /// Discard steps whose replay would overwrite a synchronized field, restore a
    /// now-missing cutter, or require another discarded step. Return their labels.
    fn reconcile_sync(&mut self, impact: &Footprint, removed_cutter_ids: &[&str]) -> Vec<String> {
        let mut discarded = Vec::new();
        for stack in [&mut self.undo, &mut self.redo] {
            let mut removed = Vec::<Footprint>::new();
            for index in (0..stack.len()).rev() {
                let entry = &stack[index];
                let loses_cutter = !removed_cutter_ids.is_empty()
                    && entry.changes.iter().any(|change| match change {
                        Change::Operation(edit) => match edit.as_ref() {
                            ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. } => {
                                removed_cutter_ids.contains(&value.p.tool.as_str())
                            }
                            _ => false,
                        },
                        _ => false,
                    });
                if loses_cutter
                    || impact.writes_overlap(&entry.footprint)
                    || removed.iter().any(|step| step.conflicts(&entry.footprint))
                {
                    let mut entry = stack.remove(index);
                    discarded.push(entry.label);
                    // A synced value is already authoritative. Other entries
                    // may depend on it without depending on the discarded edit.
                    entry.footprint.remove_synced_keys(impact);
                    removed.push(entry.footprint);
                }
            }
        }
        self.retained_bytes = memory::retained_bytes(&self.undo, &self.redo);
        discarded
    }
}

fn footprints(changes: &[Change]) -> HashMap<Discriminant<Change>, Footprint> {
    // Keep forward dependencies separate until staging identifies the fields
    // that actually changed.
    let mut fields = HashMap::<_, Footprint>::new();
    for change in changes {
        fields.entry(discriminant(change)).or_default().add(change);
    }
    fields
}

fn apply_changes(data: &mut ProjectData, changes: Vec<Change>) -> Result<Applied, EditError> {
    let (mut sid, mut oid) = (data.sid, data.oid);
    edit::apply(
        data,
        changes.into_iter().map(|change| match change {
            Change::SetShapeCounter(n) => {
                sid = sid.max(n);
                Change::SetShapeCounter(sid)
            }
            Change::SetOpCounter(n) => {
                oid = oid.max(n);
                Change::SetOpCounter(oid)
            }
            other => other,
        }),
    )
}

fn selection_change(before: &Selection, after: &Selection) -> Option<SelectionChange> {
    (before != after).then(|| SelectionChange {
        before: before.iter().copied().collect(),
        after: after.iter().copied().collect(),
    })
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
