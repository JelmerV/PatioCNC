//! Headless inverse history for typed transactions. Document adopts this storage in phase 2a.
//! Run all content edits on the same detached project through the journal while it is in use.

use std::collections::HashMap;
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
use footprint::Footprint;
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

pub use crate::selection::Selection;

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
        self.record_labelled(data, selection, Some(label.into()), changes, select)
    }

    /// [`Journal::record`] with the label worked out from the step itself when `None` (`changes::label`, as the history
    /// names an edit its command did not name).
    pub(crate) fn record_labelled(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        label: Option<String>,
        changes: Vec<Change>,
        select: Option<Selection>,
    ) -> Result<Changed, EditError> {
        self.record_followed(data, selection, label, changes, select, |_| Vec::new())
    }

    /// [`Journal::record_labelled`] for a step that a writer follows, such as the refresh of linked features: when the
    /// step changed the drawing or the rest, `follow` is asked for the changes that bring the project up to date with
    /// it, and those are applied and recorded as part of the same entry (their inverse first, so one undo takes back
    /// both). Atomic: when the follow-up is refused the step is taken back too, the project, the selection and both
    /// lists are left exactly as they were, and the error is [`EditError::FollowUp`] around the reason. The step's label
    /// names the step itself, not what followed it.
    pub(crate) fn record_followed(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        label: Option<String>,
        changes: Vec<Change>,
        select: Option<Selection>,
        follow: impl FnOnce(&ProjectData) -> Vec<Change>,
    ) -> Result<Changed, EditError> {
        let mut forward = footprints(&changes);
        let mut applied = apply_changes(data, changes)?;
        let label = label.unwrap_or_else(|| {
            if applied.changed.any() {
                crate::document::label::of(data, &applied.inverse)
            } else {
                String::new()
            }
        });
        if applied.changed.any() {
            let more = follow(data);
            if !more.is_empty() {
                let more_forward = footprints(&more);
                match apply_changes(data, more) {
                    Ok(followed) => {
                        for (field, footprint) in more_forward {
                            forward.entry(field).or_default().merge(footprint);
                        }
                        applied.changed = applied.changed.or(followed.changed);
                        // replay takes the follow-up back first, then the step itself
                        let mut inverse = followed.inverse;
                        inverse.append(&mut applied.inverse);
                        applied.inverse = inverse;
                    }
                    Err(e) => {
                        // the step's inverse is exact (counters included): taking it back leaves no trace
                        if edit::apply(data, applied.inverse.clone()).is_err() {
                            // not expected for a state the step itself left; if it happens, the step stays undoable
                            self.push_step(data, selection, label, applied, forward, select);
                        }
                        return Err(EditError::FollowUp(Box::new(e)));
                    }
                }
            }
        }
        Ok(self.push_step(data, selection, label, applied, forward, select))
    }

    /// Records an applied step with the selection it leaves (`select`, or the current one pruned to what still exists).
    fn push_step(
        &mut self,
        data: &ProjectData,
        selection: &mut Selection,
        label: String,
        applied: Applied,
        forward: HashMap<Discriminant<Change>, Footprint>,
        select: Option<Selection>,
    ) -> Changed {
        let mut next_selection = select.unwrap_or_else(|| selection.clone());
        prune_selection(data, &mut next_selection);
        let selection_change = selection_change(selection, &next_selection);
        *selection = next_selection;
        let changed = applied.changed;
        self.push(label, applied, forward, selection_change);
        changed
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

    /// The entry the next step of `scope` takes, without taking it: `Ok(None)` when there is none, an error when the
    /// scope would have to skip a later step it cannot commute with. Replay validation is not checked here.
    pub fn next(&self, scope: Scope, undo: bool) -> Result<Option<usize>, StepError> {
        let from = if undo { &self.undo } else { &self.redo };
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
        Ok(Some(index))
    }

    pub fn can_undo(&self, scope: Scope) -> bool {
        matches!(self.next(scope, true), Ok(Some(_)))
    }

    pub fn can_redo(&self, scope: Scope) -> bool {
        matches!(self.next(scope, false), Ok(Some(_)))
    }

    /// True when a step of `scope` is on the list but taking it is refused.
    pub fn blocked(&self, scope: Scope, undo: bool) -> bool {
        self.next(scope, undo).is_err()
    }

    /// Tries the next step of `scope` on a copy of `data` and asks `settled` about the state it leaves; for an undo that
    /// skips later steps also about each state the Edit menu then passes while it takes those back in order, which no
    /// edit left either. False when one of them is not settled; true otherwise, and when there is no such step, it is
    /// refused anyway or a replay fails (the step itself reports that).
    pub(crate) fn step_keeps(
        &self,
        data: &ProjectData,
        scope: Scope,
        undo: bool,
        mut settled: impl FnMut(&ProjectData) -> bool,
    ) -> bool {
        let Ok(Some(index)) = self.next(scope, undo) else {
            return true;
        };
        let from = if undo { &self.undo } else { &self.redo };
        let mut d = data.clone();
        let skipped = if undo { &from[index + 1..] } else { &[] };
        for entry in std::iter::once(&from[index]).chain(skipped.iter().rev()) {
            if edit::replay(&mut d, &entry.changes).is_err() {
                return true;
            }
            if !settled(&d) {
                return false;
            }
        }
        true
    }

    /// True when the next step of `scope` writes shape groups, on the drawing or in a definition: the only way a step can
    /// bring a linked feature (`shapes::linked`) into a project that has none.
    pub(crate) fn next_writes_groups(&self, scope: Scope, undo: bool) -> bool {
        let from = if undo { &self.undo } else { &self.redo };
        self.next(scope, undo).ok().flatten().is_some_and(|index| {
            from[index]
                .changes
                .iter()
                .any(|change| matches!(change, Change::Group(_) | Change::Part(_)))
        })
    }

    /// The label of the step the next undo (or redo) of `scope` takes, when it may be taken.
    pub fn next_label(&self, scope: Scope, undo: bool) -> Option<&str> {
        let list = if undo { &self.undo } else { &self.redo };
        let index = self.next(scope, undo).ok()??;
        Some(list[index].label.as_str())
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// Undo step `i`, oldest first: its label and the part of the project it changed.
    pub fn undo_step(&self, i: usize) -> Option<(&str, Kind)> {
        self.undo.get(i).map(|e| (e.label.as_str(), e.kind))
    }

    /// Redo step `i`; the last one is the next to be redone.
    pub fn redo_step(&self, i: usize) -> Option<(&str, Kind)> {
        self.redo.get(i).map(|e| (e.label.as_str(), e.kind))
    }

    /// The label of undo step `i` (oldest first), empty when there is none.
    pub fn undo_label(&self, i: usize) -> String {
        self.undo_step(i)
            .map_or_else(String::new, |(l, _)| l.to_string())
    }

    /// The label of redo step `i`, empty when there is none.
    pub fn redo_label(&self, i: usize) -> String {
        self.redo_step(i)
            .map_or_else(String::new, |(l, _)| l.to_string())
    }

    /// The part of the project each undo step changed, oldest first.
    pub fn undo_kinds(&self) -> Vec<Kind> {
        self.undo.iter().map(|e| e.kind).collect()
    }

    /// The part of the project each redo step changed; the last one is the next to be redone.
    pub fn redo_kinds(&self) -> Vec<Kind> {
        self.redo.iter().map(|e| e.kind).collect()
    }

    /// A read-only copy of `data` as it would be after undoing the newest `n` steps in order. For previews only.
    pub fn rewound(&self, data: &ProjectData, n: usize) -> Option<ProjectData> {
        let mut d = data.clone();
        for entry in self.undo.iter().rev().take(n) {
            edit::replay(&mut d, &entry.changes).ok()?;
        }
        Some(d)
    }

    fn step(
        &mut self,
        data: &mut ProjectData,
        selection: &mut Selection,
        scope: Scope,
        undo: bool,
    ) -> Result<Option<Changed>, StepError> {
        let Some(index) = self.next(scope, undo)? else {
            return Ok(None);
        };
        let (from, to) = if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        let entry = &from[index];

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

pub(crate) fn prune_selection(data: &ProjectData, selection: &mut Selection) {
    if selection.len() <= 16 {
        selection.retain(|id| id.is_real() && crate::selection::item(data, *id).is_some());
    } else {
        let mut live = crate::ids::all_ids(data);
        for part in &data.parts {
            live.remove(&part.id);
            // an instance nested in a Part is selected with the one on the drawing
            part.children.iter().for_each(|c| {
                live.remove(&c.id);
            });
        }
        selection.retain(|id| live.contains(id));
    }
}

#[cfg(test)]
mod tests;
