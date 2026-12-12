//! Bounded 2D spatial grid indexing committed sweep IDs with zero-clone rollback.

use super::evidence::CommittedSweep;
use std::collections::HashMap;

/// Hard cap on spatial-grid bucket entries.
pub(super) const MAX_BUCKET_ENTRIES: usize = 1_000_000;
/// Hard cap on spatial cells inspected in one segment clearance query (O(1) worst-case bound).
const MAX_QUERY_CELLS: usize = 64;
/// Hard cap on unique candidate sweeps evaluated per clearance query. A fine V-bit floor
/// stepover leaves hundreds of short sweeps in a cell; at 256 the query gave up there and the
/// V-bit repeated its upper floor passes over floor the end mill had already cleared.
const MAX_QUERY_CANDS: usize = 1_024;

#[derive(Clone, Copy, Debug)]
pub(super) struct GridCheckpoint {
    pub(super) log_len: usize,
    pub(super) bucket_entries: usize,
}

/// Uniform grid mapping `(ix, iy)` cells to committed sweep indices with rollback support.
pub(super) struct SweepGrid {
    cell: f64,
    buckets: HashMap<(i32, i32), Vec<u32>>,
    bucket_entries: usize,
    rollback_log: Vec<(i32, i32)>,
    recording_rollback: bool,
}

impl SweepGrid {
    pub(super) fn new(cell: f64) -> Self {
        Self {
            cell: cell.clamp(4.0, 32.0),
            buckets: HashMap::new(),
            bucket_entries: 0,
            rollback_log: Vec::new(),
            recording_rollback: false,
        }
    }

    pub(super) fn checkpoint(&mut self) -> GridCheckpoint {
        self.recording_rollback = true;
        GridCheckpoint {
            log_len: self.rollback_log.len(),
            bucket_entries: self.bucket_entries,
        }
    }

    pub(super) fn rollback(&mut self, cp: GridCheckpoint) {
        while self.rollback_log.len() > cp.log_len {
            let key = self.rollback_log.pop().unwrap();
            if let Some(vec) = self.buckets.get_mut(&key) {
                vec.pop();
            }
        }
        if self.rollback_log.is_empty() {
            self.recording_rollback = false;
        }
        self.bucket_entries = cp.bucket_entries;
    }

    /// Insert `id` into every cell overlapped by `[lo, hi]`. Returns `false` if inserting would
    /// exceed `MAX_BUCKET_ENTRIES` (caller treats overflow conservatively).
    pub(super) fn insert_aabb(&mut self, id: u32, lo: [f64; 2], hi: [f64; 2]) -> bool {
        let ix0 = (lo[0] / self.cell).floor() as i32;
        let ix1 = (hi[0] / self.cell).floor() as i32;
        let iy0 = (lo[1] / self.cell).floor() as i32;
        let iy1 = (hi[1] / self.cell).floor() as i32;
        let count =
            ((ix1 as i64 - ix0 as i64 + 1).max(0) * (iy1 as i64 - iy0 as i64 + 1).max(0)) as usize;
        if self.bucket_entries.saturating_add(count) > MAX_BUCKET_ENTRIES {
            return false;
        }
        for ix in ix0..=ix1 {
            for iy in iy0..=iy1 {
                self.buckets.entry((ix, iy)).or_default().push(id);
                if self.recording_rollback {
                    self.rollback_log.push((ix, iy));
                }
            }
        }
        self.bucket_entries += count;
        true
    }

    /// Gather unique sweep IDs whose buckets overlap `[lo, hi]` and reach at least `min_depth`.
    /// Returns `false` if the query exceeds the O(1) cell/candidate budget (conservative refusal).
    pub(super) fn query_aabb_candidates(
        &self,
        sweeps: &[CommittedSweep],
        max_depth: f64,
        lo: [f64; 2],
        hi: [f64; 2],
        min_depth: f64,
        out: &mut Vec<u32>,
    ) -> bool {
        out.clear();
        if sweeps.is_empty() || max_depth < min_depth {
            return false;
        }
        let ix0 = (lo[0] / self.cell).floor() as i32;
        let ix1 = (hi[0] / self.cell).floor() as i32;
        let iy0 = (lo[1] / self.cell).floor() as i32;
        let iy1 = (hi[1] / self.cell).floor() as i32;
        let n_cells =
            ((ix1 as i64 - ix0 as i64 + 1).max(0) * (iy1 as i64 - iy0 as i64 + 1).max(0)) as usize;
        if n_cells > MAX_QUERY_CELLS {
            return false;
        }
        for ix in ix0..=ix1 {
            for iy in iy0..=iy1 {
                if let Some(list) = self.buckets.get(&(ix, iy)) {
                    for &id in list {
                        let s = &sweeps[id as usize];
                        if s.a[2].max(s.b[2]) >= min_depth {
                            out.push(id);
                            if out.len() > MAX_QUERY_CANDS * 4 {
                                out.sort_unstable();
                                out.dedup();
                                if out.len() > MAX_QUERY_CANDS {
                                    return false;
                                }
                            }
                        }
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        !out.is_empty() && out.len() <= MAX_QUERY_CANDS
    }
}
