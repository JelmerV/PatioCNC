//! Headless gesture, journal and saved-state coordination over an owned project.
//! The live Document adopts the journal at the separate writer migration.

use crate::document::Changed;
use crate::history::journal::{Budget, Gesture, Journal, Selection, StepError};
use crate::history::Scope;
use crate::model::{Machine, ProjectData, Tool};

use super::edit::{Change, EditError};

mod saved;
mod sync;

use saved::SavedState;
pub(crate) use sync::LibrarySync;

pub use saved::SaveSnapshot;

#[derive(Debug, PartialEq, Eq)]
pub struct SyncReport {
    pub changed: bool,
    pub reassigned_operations: usize,
    /// Labels of the undo or redo steps that may no longer be replayed safely: undo steps newest first, then redo steps.
    pub invalidated_steps: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SyncResult {
    Deferred,
    Applied(SyncReport),
}

/// A detached project owned by the headless coordinator. The caller supplies
/// data already normalized at the import boundary.
pub struct JournaledProject {
    data: ProjectData,
    selection: Selection,
    journal: Journal,
    gesture: Option<Gesture>,
    deferred_syncs: Vec<LibrarySync>,
    completed_syncs: Vec<SyncReport>,
    revision: u64,
    saved: SavedState,
}

impl JournaledProject {
    pub fn new(data: ProjectData, budget: Budget) -> Self {
        Self {
            saved: SavedState::new(&data),
            data,
            selection: Selection::new(),
            journal: Journal::new(budget),
            gesture: None,
            deferred_syncs: Vec::new(),
            completed_syncs: Vec::new(),
            revision: 0,
        }
    }

    pub fn replace(&mut self, data: ProjectData) {
        self.saved = SavedState::new(&data);
        self.data = data;
        self.selection.clear();
        self.journal.clear();
        self.gesture = None;
        self.deferred_syncs.clear();
        self.completed_syncs.clear();
        self.bump();
    }

    pub fn data(&self) -> &ProjectData {
        &self.data
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn dirty(&self) -> bool {
        self.saved.dirty(&self.data)
    }

    pub fn begin_save(&mut self) -> SaveSnapshot {
        self.saved.begin(&self.data)
    }

    /// Accept only a successful write of this snapshot. Dropping its token
    /// leaves the baseline intact. A replacement or newer success supersedes it.
    pub fn complete_save(&mut self, snapshot: SaveSnapshot) -> bool {
        self.saved.complete(snapshot)
    }

    pub fn begin_gesture(&mut self, label: impl Into<String>) -> Result<(), EditError> {
        self.commit_gesture()?;
        self.gesture = Some(Gesture::new(Some(label.into()), &self.selection));
        Ok(())
    }

    pub fn update_gesture(
        &mut self,
        changes: Vec<Change>,
        select: Option<Selection>,
    ) -> Result<Changed, EditError> {
        let gesture = self.gesture.as_mut().ok_or(EditError::NoActiveGesture)?;
        let (changed, revised) =
            gesture.update(&mut self.data, &mut self.selection, changes, select, |_| {
                Vec::new()
            })?;
        if revised {
            self.bump();
        }
        Ok(changed)
    }

    pub fn commit_gesture(&mut self) -> Result<(), EditError> {
        if let Some(gesture) = &self.gesture {
            gesture.commit(&mut self.journal, &mut self.data, &self.selection)?;
            self.close_gesture();
        }
        Ok(())
    }

    pub fn cancel_gesture(&mut self) -> Result<Changed, EditError> {
        let Some(gesture) = &self.gesture else {
            return Ok(Changed::default());
        };
        let (changed, revised) = gesture.cancel(&mut self.data, &mut self.selection)?;
        if revised {
            self.bump();
        }
        self.close_gesture();
        Ok(changed)
    }

    pub fn record(
        &mut self,
        label: impl Into<String>,
        changes: Vec<Change>,
        select: Option<Selection>,
    ) -> Result<Changed, EditError> {
        self.commit_gesture()?;
        let changed =
            self.journal
                .record(&mut self.data, &mut self.selection, label, changes, select)?;
        if changed.any() {
            self.bump();
        }
        Ok(changed)
    }

    pub fn undo(&mut self, scope: Scope) -> Result<Option<Changed>, StepError> {
        self.commit_gesture().map_err(StepError::Invalid)?;
        let changed = self
            .journal
            .undo(&mut self.data, &mut self.selection, scope)?;
        if changed.is_some() {
            self.bump();
        }
        Ok(changed)
    }

    pub fn redo(&mut self, scope: Scope) -> Result<Option<Changed>, StepError> {
        self.commit_gesture().map_err(StepError::Invalid)?;
        let changed = self
            .journal
            .redo(&mut self.data, &mut self.selection, scope)?;
        if changed.is_some() {
            self.bump();
        }
        Ok(changed)
    }

    pub fn sync_tools(&mut self, tools: Vec<Tool>, mark_dirty_if_changed: bool) -> SyncResult {
        self.sync(LibrarySync::tools(tools, mark_dirty_if_changed))
    }

    pub fn sync_machine(
        &mut self,
        machine: &Machine,
        keep_post: Option<&Machine>,
        mark_dirty_if_changed: bool,
    ) -> SyncResult {
        self.sync(LibrarySync::machine(
            machine,
            keep_post,
            mark_dirty_if_changed,
        ))
    }

    /// Results of syncs deferred until a gesture ended, in arrival order.
    pub fn take_sync_reports(&mut self) -> Vec<SyncReport> {
        std::mem::take(&mut self.completed_syncs)
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn close_gesture(&mut self) {
        self.gesture = None;
        for sync in std::mem::take(&mut self.deferred_syncs) {
            let report = self.apply_sync(sync);
            self.completed_syncs.push(report);
        }
    }

    fn sync(&mut self, sync: LibrarySync) -> SyncResult {
        if self.gesture.is_some() {
            self.deferred_syncs.push(sync);
            SyncResult::Deferred
        } else {
            SyncResult::Applied(self.apply_sync(sync))
        }
    }

    fn apply_sync(&mut self, sync: LibrarySync) -> SyncReport {
        let report = sync.apply(&mut self.data, &mut self.journal);
        if report.changed {
            self.bump();
            if !sync.mark_dirty_if_changed {
                self.saved.rebase(&sync);
            }
        }
        report
    }
}

#[cfg(test)]
mod tests;
