//! Comparison baseline and detached save snapshots.

use std::sync::{Arc, Weak};

use crate::history::{drawing_eq, rest_eq};
use crate::model::ProjectData;

use super::LibrarySync;

/// The immutable data a save worker must write. Pass this token back on success.
pub struct SaveSnapshot {
    token: Arc<()>,
    data: Arc<ProjectData>,
}

impl SaveSnapshot {
    pub fn data(&self) -> &ProjectData {
        &self.data
    }
}

struct PendingSave {
    token: Weak<()>,
    baseline: Arc<ProjectData>,
}

pub(super) struct SavedState {
    baseline: Arc<ProjectData>,
    pending: Vec<PendingSave>,
}

impl SavedState {
    pub(super) fn new(data: &ProjectData) -> Self {
        Self {
            baseline: Arc::new(data.clone()),
            pending: Vec::new(),
        }
    }

    pub(super) fn dirty(&self, data: &ProjectData) -> bool {
        !drawing_eq(&self.baseline, data) || !rest_eq(&self.baseline, data)
    }

    pub(super) fn begin(&mut self, data: &ProjectData) -> SaveSnapshot {
        self.prune();
        let token = Arc::new(());
        let data = Arc::new(data.clone());
        self.pending.push(PendingSave {
            token: Arc::downgrade(&token),
            baseline: Arc::clone(&data),
        });
        SaveSnapshot { token, data }
    }

    pub(super) fn complete(&mut self, snapshot: SaveSnapshot) -> bool {
        let token = Arc::downgrade(&snapshot.token);
        let Some(index) = self
            .pending
            .iter()
            .position(|save| save.token.ptr_eq(&token))
        else {
            return false;
        };
        if let Some(save) = self.pending.drain(..=index).next_back() {
            self.baseline = save.baseline;
        }
        true
    }

    pub(super) fn rebase(&mut self, sync: &LibrarySync) {
        sync.rebase(Arc::make_mut(&mut self.baseline));
        self.prune();
        for save in &mut self.pending {
            // The worker still holds the exact original bytes-to-be-written.
            sync.rebase(Arc::make_mut(&mut save.baseline));
        }
    }

    fn prune(&mut self) {
        self.pending.retain(|save| save.token.strong_count() > 0);
    }
}
