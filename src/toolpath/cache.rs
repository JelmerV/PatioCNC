//! Per-operation cache (`OpKey`, bounded LRU `Cache`) for `Strategy::prepare` and `Strategy::plan`.
//!
//! Three keys come from an operation's resolved [`OpInput`], and nothing else:
//! - [`prep_key`]: everything `Strategy::prepare` can read (the input without its `plan` part). Prepared geometry is cached by it.
//! - [`plan_key`]: the input's [`super::input::PlanEnv`], what the plan and its safety proofs read beyond the prepare key. A plan is
//!   memoised by `(prep_key, plan_key, from)`, `from` being the tool's exact start position.
//! - [`fingerprint`]: both together, the public [`OpKey`] of [`op_key`] and [`op_keys`]. `stale::stale_ops` compares fingerprints, so
//!   the UI's "updating" marks agree with what the cache recomputes.
use super::input::{OpEnv, OpInput, PlanEnv};
use super::strategy::{Planned, Prepared};
use crate::model::{Machine, ProjectData, Units};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::Hasher;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Default memory budget for cached `Prepared` operation geometry (256 MB).
pub const DEFAULT_PREP_MAX_BYTES: usize = 256 * 1024 * 1024;
/// Default memory budget for memoised `Planned` operation toolpaths (128 MB).
pub const DEFAULT_PLAN_MAX_BYTES: usize = 128 * 1024 * 1024;

/// 128-bit in-process content key (a prepare key, a plan key or a fingerprint; see the module doc). Never leaves the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OpKey([u64; 2]);

/// Streams bytes directly into two independent deterministic 64-bit hashers (SipHash-1-3 and FNV-1a)
/// without allocating an intermediate JSON buffer.
struct DualHashWriter {
    sip: DefaultHasher,
    fnv: u64,
}

impl DualHashWriter {
    fn new() -> Self {
        Self {
            sip: DefaultHasher::new(),
            fnv: 0xcbf2_9ce4_8422_2325,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        self.sip.write(bytes);
        let mut h = self.fnv;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.fnv = h;
    }

    fn finish(self) -> OpKey {
        OpKey([self.sip.finish(), self.fnv])
    }
}

impl Write for DualHashWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.feed(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn write_json<T: serde::Serialize>(w: &mut DualHashWriter, val: &T) {
    let _ = serde_json::to_writer(&mut *w, val);
    w.feed(&[0xff]);
}

/// The full fingerprint of operation `k` in `data` under normalized `machine` and output `units` ([`fingerprint`]): expands the
/// project, resolves the operation's inputs ([`super::input::resolve`]) and hashes everything its prepare and its plan read. Two
/// fingerprints differ whenever a cached prepare or plan of the operation could differ (apart from the tool's start position). For
/// every operation at once, use [`op_keys`].
pub fn op_key(data: &ProjectData, machine: &Machine, k: usize, units: Units) -> OpKey {
    let expanded = crate::expand::cutting(data);
    let data = expanded.as_ref();
    match super::input::resolve(
        data,
        OpEnv::of(data, machine),
        &PlanEnv::of(data, machine),
        k,
        units,
    ) {
        Some(input) => fingerprint(&input),
        None => missing(k),
    }
}

/// The fingerprint ([`op_key`]) of every operation of `data`, resolving the expanded project once.
pub fn op_keys(data: &ProjectData, machine: &Machine, units: Units) -> Vec<OpKey> {
    let expanded = crate::expand::cutting(data);
    let data = expanded.as_ref();
    super::input::resolve_all(
        data,
        OpEnv::of(data, machine),
        &PlanEnv::of(data, machine),
        units,
    )
    .iter()
    .map(fingerprint)
    .collect()
}

fn missing(k: usize) -> OpKey {
    let mut w = DualHashWriter::new();
    write_json(&mut w, &(k, "missing"));
    w.finish()
}

/// The prepare key of a resolved operation: a hash of the serialization of its [`OpInput`] (every field but `plan`, so everything
/// `Strategy::prepare` can read) and of the active language. A prepared operation is cached under it.
///
/// The language stays in the key while strategies write their notes as translated text at prepare time: a cached `Prepared` or
/// `Planned` holds sentences in one language. It can leave once notes are typed and translated when the output is assembled
/// (`docs/architecture/cam.md`).
pub fn prep_key(input: &OpInput) -> OpKey {
    let mut w = DualHashWriter::new();
    write_json(&mut w, &(crate::i18n::language(), input));
    w.finish()
}

/// The plan key of a resolved operation: a hash of its [`super::input::PlanEnv`] (the machine travel, raw and effective, holder,
/// stock, clamps and motion model its plan and safety proofs read), or a constant for the kinds that read none. A plan is memoised
/// under `(prep_key, plan_key, from)`, so an edit to these re-plans the operation and keeps its prepared geometry.
pub fn plan_key(input: &OpInput) -> OpKey {
    let mut w = DualHashWriter::new();
    write_json(&mut w, &input.plan);
    w.finish()
}

/// The full fingerprint of a resolved operation: its [`prep_key`] and [`plan_key`] together. The stale preview (`stale::stale_ops`)
/// compares these, so an operation is never shown current after an edit that changes what its prepare or its plan reads.
pub fn fingerprint(input: &OpInput) -> OpKey {
    let (p, q) = (prep_key(input), plan_key(input));
    let mut w = DualHashWriter::new();
    write_json(&mut w, &(p.0, q.0));
    w.finish()
}

/// Bit-exact representation of a 3D starting point `[f64; 3]`, used beside `OpKey` in the plan memo.
#[inline]
fn from_bits(from: [f64; 3]) -> [u64; 3] {
    [from[0].to_bits(), from[1].to_bits(), from[2].to_bits()]
}

struct LruMap<K, V> {
    entries: HashMap<K, (u64, usize, V)>,
    tick: u64,
    bytes: usize,
    max_bytes: usize,
}

impl<K: Eq + std::hash::Hash + Copy, V: Clone> LruMap<K, V> {
    fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            tick: 0,
            bytes: 0,
            max_bytes,
        }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        let entry = self.entries.get_mut(key)?;
        self.tick += 1;
        entry.0 = self.tick;
        Some(entry.2.clone())
    }

    fn insert(&mut self, key: K, bytes: usize, val: V) {
        if self.max_bytes == 0 || bytes > self.max_bytes {
            return;
        }
        if let Some((_, old_bytes, _)) = self.entries.remove(&key) {
            self.bytes = self.bytes.saturating_sub(old_bytes);
        }
        while self.bytes + bytes > self.max_bytes {
            let Some((&oldest, _)) = self.entries.iter().min_by_key(|(_, (t, _, _))| *t) else {
                break;
            };
            if let Some((_, b, _)) = self.entries.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(b);
            }
        }
        self.tick += 1;
        self.bytes += bytes;
        self.entries.insert(key, (self.tick, bytes, val));
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
}

/// Counters and memory usage reported by [`Cache::stats`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub prepare_hits: usize,
    pub prepare_runs: usize,
    pub plan_hits: usize,
    pub plan_runs: usize,
    pub prep_entries: usize,
    pub prep_bytes: usize,
    pub plan_entries: usize,
    pub plan_bytes: usize,
}

struct CacheState {
    prep: LruMap<OpKey, Arc<Prepared>>,
    plan: LruMap<(OpKey, OpKey, [u64; 3]), Arc<Planned>>,
}

struct CacheInner {
    enabled: bool,
    state: Mutex<CacheState>,
    prepare_hits: AtomicUsize,
    prepare_runs: AtomicUsize,
    plan_hits: AtomicUsize,
    plan_runs: AtomicUsize,
}

/// Thread-safe, cloneable handle to the per-operation `prepare` + `plan` cache.
#[derive(Clone)]
pub struct Cache(Arc<CacheInner>);

impl Default for Cache {
    fn default() -> Self {
        Self::new()
    }
}

fn env_no_cache() -> bool {
    std::env::var_os("PATIOCNC_NO_CACHE").is_some_and(|v| !v.is_empty() && v != "0")
}

impl Cache {
    /// Creates a cache with the default memory budgets (256 MB prepared, 128 MB plans),
    /// disabled when `PATIOCNC_NO_CACHE=1` is set in the environment.
    pub fn new() -> Self {
        if env_no_cache() {
            Self::disabled()
        } else {
            Self::with_budget(DEFAULT_PREP_MAX_BYTES, DEFAULT_PLAN_MAX_BYTES)
        }
    }

    /// Creates an enabled cache with explicit byte budgets (ignores `PATIOCNC_NO_CACHE`).
    pub fn with_budget(prep_max_bytes: usize, plan_max_bytes: usize) -> Self {
        Self(Arc::new(CacheInner {
            enabled: prep_max_bytes > 0 || plan_max_bytes > 0,
            state: Mutex::new(CacheState {
                prep: LruMap::new(prep_max_bytes),
                plan: LruMap::new(plan_max_bytes),
            }),
            prepare_hits: AtomicUsize::new(0),
            prepare_runs: AtomicUsize::new(0),
            plan_hits: AtomicUsize::new(0),
            plan_runs: AtomicUsize::new(0),
        }))
    }

    /// Creates a disabled cache that stores nothing while still recording run counts.
    pub fn disabled() -> Self {
        Self(Arc::new(CacheInner {
            enabled: false,
            state: Mutex::new(CacheState {
                prep: LruMap::new(0),
                plan: LruMap::new(0),
            }),
            prepare_hits: AtomicUsize::new(0),
            prepare_runs: AtomicUsize::new(0),
            plan_hits: AtomicUsize::new(0),
            plan_runs: AtomicUsize::new(0),
        }))
    }

    pub fn is_enabled(&self) -> bool {
        self.0.enabled
    }

    pub fn clear(&self) {
        if let Ok(mut s) = self.0.state.lock() {
            s.prep.clear();
            s.plan.clear();
        }
    }

    /// Resets hit/run counters while keeping cached entries intact.
    pub fn reset_counts(&self) {
        self.0.prepare_hits.store(0, Ordering::Relaxed);
        self.0.prepare_runs.store(0, Ordering::Relaxed);
        self.0.plan_hits.store(0, Ordering::Relaxed);
        self.0.plan_runs.store(0, Ordering::Relaxed);
    }

    pub fn stats(&self) -> CacheStats {
        let (prep_entries, prep_bytes, plan_entries, plan_bytes) = self
            .0
            .state
            .lock()
            .map(|s| {
                (
                    s.prep.entries.len(),
                    s.prep.bytes,
                    s.plan.entries.len(),
                    s.plan.bytes,
                )
            })
            .unwrap_or((0, 0, 0, 0));
        CacheStats {
            prepare_hits: self.0.prepare_hits.load(Ordering::Relaxed),
            prepare_runs: self.0.prepare_runs.load(Ordering::Relaxed),
            plan_hits: self.0.plan_hits.load(Ordering::Relaxed),
            plan_runs: self.0.plan_runs.load(Ordering::Relaxed),
            prep_entries,
            prep_bytes,
            plan_entries,
            plan_bytes,
        }
    }

    pub(super) fn get_prep(&self, key: OpKey) -> Option<Arc<Prepared>> {
        if !self.0.enabled {
            return None;
        }
        let hit = self.0.state.lock().ok()?.prep.get(&key);
        if hit.is_some() {
            self.0.prepare_hits.fetch_add(1, Ordering::Relaxed);
        }
        hit
    }

    pub(super) fn record_prep_run(&self) {
        self.0.prepare_runs.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn insert_prep(&self, key: OpKey, prep: Arc<Prepared>) {
        if !self.0.enabled {
            return;
        }
        if let Ok(mut s) = self.0.state.lock() {
            s.prep.insert(key, prep.bytes, prep);
        }
    }

    pub(super) fn get_plan(
        &self,
        key: OpKey,
        plan_key: OpKey,
        from: [f64; 3],
    ) -> Option<Arc<Planned>> {
        if !self.0.enabled {
            return None;
        }
        let hit = self
            .0
            .state
            .lock()
            .ok()?
            .plan
            .get(&(key, plan_key, from_bits(from)));
        if hit.is_some() {
            self.0.plan_hits.fetch_add(1, Ordering::Relaxed);
        }
        hit
    }

    pub(super) fn record_plan_run(&self) {
        self.0.plan_runs.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn insert_plan(
        &self,
        key: OpKey,
        plan_key: OpKey,
        from: [f64; 3],
        planned: Arc<Planned>,
    ) {
        if !self.0.enabled || !planned.produced {
            return;
        }
        let bytes = planned.estimated_bytes();
        if let Ok(mut s) = self.0.state.lock() {
            s.plan
                .insert((key, plan_key, from_bits(from)), bytes, planned);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GridArray, OpParams, Operation, TabPt};
    use crate::opkind::OpKind;

    #[test]
    fn lru_evicts_least_recently_used_and_respects_budget() {
        let mut lru: LruMap<u32, u32> = LruMap::new(100);
        lru.insert(1, 40, 10);
        lru.insert(2, 40, 20);
        // touch 1 so 2 becomes the least recently used
        assert_eq!(lru.get(&1), Some(10));
        lru.insert(3, 40, 30);
        assert_eq!(lru.get(&2), None, "2 should have been evicted");
        assert_eq!(lru.get(&1), Some(10));
        assert_eq!(lru.get(&3), Some(30));
        assert!(lru.bytes <= 100);
        // an oversized item is skipped rather than clearing valid entries
        lru.insert(4, 150, 40);
        assert_eq!(lru.get(&4), None);
        assert_eq!(lru.get(&1), Some(10));
    }

    /// A profile operation on a 10 x 4 rectangle at (10, 10) (shape id 1), plus an unrelated shape (id 2).
    fn tab_project(tabs: Option<Vec<TabPt>>) -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        let tool = d
            .tools
            .iter()
            .find(|t| t.shape == "flat")
            .unwrap()
            .id
            .clone();
        let mut p = crate::shapes::default_op_params(&tool);
        p.kind = OpKind::Outside;
        p.tabs = true;
        p.tab_pts = tabs;
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        let mut cut = crate::shapes::new_rect(
            [10.0, 10.0],
            [20.0, 14.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        );
        cut.id = crate::ids::ObjectId::from_wire(1);
        d.loops.push(cut);
        let mut other = crate::shapes::new_rect([40.0, 40.0], [50.0, 44.0], 0.0, None);
        other.id = crate::ids::ObjectId::from_wire(2);
        d.loops.push(other);
        d
    }

    fn tab(u: f64, v: f64) -> TabPt {
        TabPt {
            s: crate::ids::ObjectId::from_wire(1),
            u,
            v,
        }
    }

    fn key(d: &ProjectData) -> OpKey {
        op_key(d, &Machine::default(), 0, Units::Metric)
    }

    #[test]
    fn typed_id_migration_preserves_fixture_fingerprints() {
        let project = crate::load_project(include_str!(
            "../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        let data = &project.data;
        let fingerprints = crate::history::part_fingerprints(data);
        let operation = op_key(data, data.machine.as_ref().unwrap(), 0, Units::Metric);
        assert_eq!(fingerprints, (5545660861280991604, 3308572194209289611));
        // re-pinned when the key's content changes on purpose (Ext 7c: a ported kind is keyed by its resolved settings)
        assert_eq!(
            operation,
            OpKey([14832415115815903237, 6197093247711718705])
        );
    }

    #[test]
    fn op_key_is_id_and_order_invariant_with_manual_tabs() {
        let base = tab_project(Some(vec![tab(0.25, 0.5)]));
        let k = key(&base);

        let mut reordered = base.clone();
        reordered.loops.swap(0, 1);
        assert_eq!(key(&reordered), k, "reordering shapes");

        let mut deleted = base.clone();
        deleted.loops.retain(|l| l.id.get() != 2);
        assert_eq!(key(&deleted), k, "deleting an unrelated shape");

        let mut added = base.clone();
        let mut extra = crate::shapes::new_rect([60.0, 60.0], [70.0, 64.0], 0.0, None);
        extra.id = crate::ids::ObjectId::from_wire(3);
        added.loops.push(extra);
        assert_eq!(key(&added), k, "adding an unrelated shape");

        // an unrelated live array, and its copy count
        let mut arrayed = base.clone();
        arrayed.loops[1].arr = Some(1);
        arrayed.arrays.push(GridArray {
            id: 1,
            cols: 3,
            rows: 2,
            ..GridArray::default()
        });
        assert_eq!(key(&arrayed), k, "an unrelated live array");
        arrayed.arrays[0].cols = 5;
        arrayed.arrays[0].rows = 4;
        assert_eq!(key(&arrayed), k, "an unrelated live array's copy count");

        // the shape and its tab renamed together: ids never enter the key
        let mut renamed = base.clone();
        renamed.loops[0].id = crate::ids::ObjectId::from_wire(99);
        renamed.ops[0].p.tab_pts.as_mut().unwrap()[0].s = crate::ids::ObjectId::from_wire(99);
        assert_eq!(key(&renamed), k, "renaming the shape and its tab id");
    }

    #[test]
    fn op_key_tracks_the_operations_manual_tabs() {
        let base = tab_project(Some(vec![tab(0.25, 0.5), tab(0.75, 0.5)]));
        let k = key(&base);

        let mut moved = base.clone();
        moved.ops[0].p.tab_pts.as_mut().unwrap()[0].u = 0.3;
        assert_ne!(key(&moved), k, "moving a tab");

        let mut added = base.clone();
        added.ops[0].p.tab_pts.as_mut().unwrap().push(tab(0.5, 0.0));
        assert_ne!(key(&added), k, "adding a tab");

        let mut removed = base.clone();
        removed.ops[0].p.tab_pts.as_mut().unwrap().pop();
        assert_ne!(key(&removed), k, "removing a tab");
    }

    #[test]
    fn op_key_tells_none_from_empty_manual_tabs() {
        let auto = tab_project(None);
        let empty = tab_project(Some(vec![]));
        assert_ne!(
            key(&auto),
            key(&empty),
            "None (auto) differs from Some(vec![]) (manual, none placed)"
        );
    }

    /// Two profile operations: one on shape 1 (at x=10..20), one on shape 2 (at x=40..50) with manual tabs.
    /// `tabs_first` places the manual-tab op at index 0 so its starting position `from` is unaffected when the
    /// other op changes (testing both `prepare_hits` and `plan_hits`); `false` places it at index 1 so the
    /// edited op precedes it in `ops` (testing `op_key` invariance and `prepare_hits` even when `from` moves).
    fn two_op_manual_tab_project(tabs_first: bool) -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        d.stock.w = 200.0;
        d.stock.h = 150.0;
        let tool = d
            .tools
            .iter()
            .find(|t| t.shape == "flat")
            .unwrap()
            .id
            .clone();
        let mut p_plain = crate::shapes::default_op_params(&tool);
        p_plain.kind = OpKind::Outside;
        let mut p_tabs = crate::shapes::default_op_params(&tool);
        p_tabs.kind = OpKind::Outside;
        p_tabs.tabs = true;
        p_tabs.tab_pts = Some(vec![
            TabPt {
                s: crate::ids::ObjectId::from_wire(2),
                u: 0.5,
                v: 0.0,
            },
            TabPt {
                s: crate::ids::ObjectId::from_wire(2),
                u: 0.5,
                v: 1.0,
            },
        ]);
        if tabs_first {
            d.ops.push(Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(2).unwrap(),
                p: p_tabs,
            });
            d.ops.push(Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(1).unwrap(),
                p: p_plain,
            });
        } else {
            d.ops.push(Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(1).unwrap(),
                p: p_plain,
            });
            d.ops.push(Operation {
                name: String::new(),
                id: crate::ids::OperationId::from_wire(2).unwrap(),
                p: p_tabs,
            });
        }
        let mut s1 = crate::shapes::new_rect(
            [10.0, 10.0],
            [20.0, 20.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        );
        s1.id = crate::ids::ObjectId::from_wire(1);
        let mut s2 = crate::shapes::new_rect(
            [40.0, 10.0],
            [50.0, 20.0],
            0.0,
            crate::ids::OperationId::from_wire(2),
        );
        s2.id = crate::ids::ObjectId::from_wire(2);
        d.loops = vec![s1, s2];
        d.sid = 2;
        d
    }

    #[test]
    fn editing_op1_or_array1_keeps_op2_manual_tab_cache_warm() {
        use crate::toolpath::{generate_cached_with, Cancel};
        let post = crate::post::for_machine(&Machine::default()).unwrap();
        let props = std::collections::BTreeMap::new();

        for (tabs_first, tab_op_idx) in [(true, 0usize), (false, 1usize)] {
            // 1. Plain shapes: adding, reordering, or deleting shapes of the other op keeps the manual-tab op cached.
            let mut base = two_op_manual_tab_project(tabs_first);
            let cache = Cache::new();
            generate_cached_with(
                &base,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();

            let mut added = base.clone();
            let mut extra = crate::shapes::new_rect(
                [10.0, 30.0],
                [20.0, 40.0],
                0.0,
                crate::ids::OperationId::from_wire(1),
            );
            extra.id = crate::ids::ObjectId::from_wire(3);
            added.loops.insert(0, extra);
            added.sid = 3;
            assert_eq!(
                op_key(&added, &Machine::default(), tab_op_idx, Units::Metric),
                op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
            );
            cache.reset_counts();
            generate_cached_with(
                &added,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();
            let s = cache.stats();
            assert!(
                s.prepare_hits >= 1,
                "manual-tab op should hit prepare cache after adding other op's shape: {s:?}"
            );
            if tabs_first {
                assert!(
                    s.plan_hits >= 1,
                    "manual-tab op should also hit plan cache when its `from` is unchanged: {s:?}"
                );
            }

            let mut reordered = added.clone();
            reordered.loops.reverse();
            assert_eq!(
                op_key(&reordered, &Machine::default(), tab_op_idx, Units::Metric),
                op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
            );
            cache.reset_counts();
            generate_cached_with(
                &reordered,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();
            let s = cache.stats();
            assert!(
                s.prepare_hits >= 1,
                "manual-tab op should hit prepare cache after reordering shapes: {s:?}"
            );
            if tabs_first {
                assert!(
                    s.plan_hits >= 1,
                    "manual-tab op should hit plan cache after reordering shapes: {s:?}"
                );
            }

            let mut deleted = added.clone();
            deleted.loops.retain(|l| l.id.get() != 1);
            assert_eq!(
                op_key(&deleted, &Machine::default(), tab_op_idx, Units::Metric),
                op_key(&base, &Machine::default(), tab_op_idx, Units::Metric)
            );
            cache.reset_counts();
            generate_cached_with(
                &deleted,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();
            let s = cache.stats();
            assert!(
                s.prepare_hits >= 1,
                "manual-tab op should hit prepare cache after deleting other op's shape: {s:?}"
            );
            if tabs_first {
                assert!(
                    s.plan_hits >= 1,
                    "manual-tab op should hit plan cache after deleting other op's shape: {s:?}"
                );
            }

            // 2. Live arrays: growing live array 1's copy count keeps the manual-tab op on live array 2 cached.
            base.loops[0].arr = Some(1);
            base.loops[1].arr = Some(2);
            base.arrays.push(GridArray {
                id: 1,
                cols: 2,
                rows: 1,
                sx: 5.0,
                sy: 5.0,
                ..GridArray::default()
            });
            base.arrays.push(GridArray {
                id: 2,
                cols: 2,
                rows: 1,
                sx: 5.0,
                sy: 5.0,
                ..GridArray::default()
            });
            let cache = Cache::new();
            generate_cached_with(
                &base,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();

            let mut grown = base.clone();
            grown.arrays[0].cols = 3;
            grown.arrays[0].rows = 2;
            assert_eq!(
                op_key(
                    &crate::expand::cutting(&grown),
                    &Machine::default(),
                    tab_op_idx,
                    Units::Metric
                ),
                op_key(
                    &crate::expand::cutting(&base),
                    &Machine::default(),
                    tab_op_idx,
                    Units::Metric
                ),
                "changing live array 1's copy count must not change manual-tab op's key"
            );
            cache.reset_counts();
            generate_cached_with(
                &grown,
                Units::Metric,
                &*post,
                &props,
                &cache,
                &Cancel::never(),
            )
            .unwrap();
            let s = cache.stats();
            assert!(
                s.prepare_hits >= 1,
                "manual-tab op on live array 2 should hit prepare cache when array 1 grows: {s:?}"
            );
            if tabs_first {
                assert!(
                    s.plan_hits >= 1,
                    "manual-tab op on live array 2 should hit plan cache when array 1 grows: {s:?}"
                );
            }
        }
    }

    /// A V-carve with a flat clearing tool (op 0) and a pocket (op 1) on their own shapes, plus a shape no operation uses.
    fn input_project() -> ProjectData {
        let mut d = crate::shapes::blank_project().data;
        let flat = d
            .tools
            .iter()
            .find(|t| t.shape == "flat")
            .unwrap()
            .id
            .clone();
        let vbit = d
            .tools
            .iter()
            .find(|t| t.shape == "vbit")
            .unwrap()
            .id
            .clone();
        let mut v = crate::shapes::default_op_params(&vbit);
        v.kind = OpKind::VCarve;
        v.flat = Some(2.0);
        v.tool2 = Some(flat.clone());
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p: v,
        });
        let mut p = crate::shapes::default_op_params(&flat);
        p.kind = OpKind::Pocket;
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(2).unwrap(),
            p,
        });
        for (id, op, x) in [(1, 1, 10.0), (2, 2, 40.0), (3, 0, 80.0)] {
            let mut l = crate::shapes::new_rect(
                [x, 10.0],
                [x + 20.0, 30.0],
                0.0,
                crate::ids::OperationId::from_wire(op),
            );
            l.id = crate::ids::ObjectId::from_wire(id);
            d.loops.push(l);
        }
        d
    }

    fn keys(d: &ProjectData) -> Vec<OpKey> {
        (0..d.ops.len())
            .map(|k| op_key(d, &Machine::default(), k, Units::Metric))
            .collect()
    }

    #[test]
    fn op_keys_resolves_the_same_keys_as_op_key() {
        let d = input_project();
        assert_eq!(op_keys(&d, &Machine::default(), Units::Metric), keys(&d));
        let mut arrayed = d.clone();
        arrayed.loops[0].arr = Some(1);
        arrayed.arrays.push(GridArray {
            id: 1,
            cols: 3,
            rows: 2,
            sx: 5.0,
            sy: 5.0,
            ..GridArray::default()
        });
        assert_eq!(
            op_keys(&arrayed, &Machine::default(), Units::Metric),
            keys(&arrayed)
        );
        assert_ne!(
            keys(&arrayed)[0],
            keys(&d)[0],
            "the array's copies are the V-carve's shapes"
        );
        assert_eq!(keys(&arrayed)[1], keys(&d)[1], "the pocket has no copies");
    }

    /// Every value an operation's strategy reads changes that operation's key (and only its own when it is not shared).
    #[test]
    fn every_resolved_input_changes_the_key() {
        let base = input_project();
        let k0 = keys(&base);
        let tool_of = |d: &ProjectData, k: usize| d.ops[k].p.tool.clone();
        type Edit = Box<dyn Fn(&mut ProjectData)>;
        let edits: Vec<(&str, Edit, [bool; 2])> = vec![
            (
                "V-bit angle",
                Box::new(move |d| {
                    let t = tool_of(d, 0);
                    d.tools.iter_mut().find(|x| x.id == t).unwrap().angle += 10.0;
                }),
                [true, false],
            ),
            (
                "flat depth",
                Box::new(|d| d.ops[0].p.flat = Some(1.0)),
                [true, false],
            ),
            (
                "clearing pass depth",
                Box::new(|d| d.ops[0].p.flat_pass = Some(0.5)),
                [true, false],
            ),
            (
                "clearing stock",
                Box::new(|d| d.ops[0].p.flat_stock = Some(0.2)),
                [true, false],
            ),
            (
                "wall stock",
                Box::new(|d| d.ops[1].p.w_leave = Some(0.3)),
                [false, true],
            ),
            (
                "pocket clearing",
                Box::new(|d| d.ops[1].p.adaptive = true),
                [false, true],
            ),
            (
                "pocket corners, helix and corner slowing",
                Box::new(|d| {
                    d.ops[1].p.corners = Some("dogbone".into());
                    d.ops[1].p.helix = true;
                    d.ops[1].p.cslow = Some(50.0);
                }),
                [false, true],
            ),
            (
                "ramp and cut direction",
                Box::new(|d| {
                    d.ops[1].p.ramp = !d.ops[1].p.ramp;
                    d.ops[1].p.dir = "conv".into();
                }),
                [false, true],
            ),
            (
                "the pocket's cleanup tool",
                Box::new(|d| d.ops[1].p.rest = Some("missing".into())),
                [false, true],
            ),
            (
                "custom feeds",
                Box::new(|d| {
                    d.ops[1].p.custom = Some(crate::model::CustomFeeds {
                        feed: Some(321.0),
                        ..Default::default()
                    })
                }),
                [false, true],
            ),
            (
                "second custom feeds",
                Box::new(|d| {
                    d.ops[0].p.custom2 = Some(crate::model::CustomFeeds {
                        feed: Some(321.0),
                        ..Default::default()
                    })
                }),
                [true, false],
            ),
            (
                "selected geometry",
                Box::new(|d| crate::shapes::translate(&mut d.loops[1], 1.0, 0.0)),
                [false, true],
            ),
            (
                "start point",
                Box::new(|d| d.loops[1].start = Some(0.25)),
                [false, true],
            ),
            // the flat end mill is the V-carve's clearing tool and the pocket's tool
            (
                "shared tool diameter",
                Box::new(move |d| {
                    let t = tool_of(d, 1);
                    d.tools.iter_mut().find(|x| x.id == t).unwrap().dia += 0.5;
                }),
                [true, true],
            ),
            ("safe height", Box::new(|d| d.job.safe += 1.0), [true, true]),
            ("air cut", Box::new(|d| d.job.air = true), [true, true]),
            (
                "stock thickness",
                Box::new(|d| d.stock.t += 1.0),
                [true, true],
            ),
            (
                "machine feed limit",
                Box::new(|d| {
                    d.machine = Some(Machine {
                        feed_max: Some(500.0),
                        ..Machine::default()
                    })
                }),
                [true, true],
            ),
            // the pocket's too-wide-tool advice may name any flat end mill of the library
            (
                "a flat end mill added to the library",
                Box::new(|d| {
                    let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                    t.id = "spare".into();
                    t.dia = 0.8;
                    t.name = "Spare 0.8".into();
                    d.tools.push(t);
                }),
                [false, true],
            ),
        ];
        for (what, edit, changes) in edits {
            let mut d = base.clone();
            edit(&mut d);
            let m = d.machine.clone().unwrap_or_default();
            let k1: Vec<OpKey> = (0..d.ops.len())
                .map(|k| op_key(&d, &m, k, Units::Metric))
                .collect();
            for k in 0..2 {
                assert_eq!(
                    k1[k] != k0[k],
                    changes[k],
                    "{what}: op {k} key {}",
                    if changes[k] {
                        "should change"
                    } else {
                        "should not change"
                    }
                );
            }
        }
    }

    /// Values no strategy reads never invalidate a cached operation.
    #[test]
    fn values_no_strategy_reads_keep_the_key() {
        let base = input_project();
        let k0 = keys(&base);
        type Edit = Box<dyn Fn(&mut ProjectData, &mut Machine)>;
        let edits: Vec<(&str, Edit)> = vec![
            (
                "a shape's name and lock",
                Box::new(|d, _| {
                    d.loops[0].name = "Sign".into();
                    d.loops[0].lock = true;
                }),
            ),
            (
                "a shape's id, layer, group and eye",
                Box::new(|d, _| {
                    d.loops[0].id = crate::ids::ObjectId::from_wire(77);
                    d.loops[0].lay = Some(crate::ids::LayerId::from_wire(4));
                    d.loops[0].grp = Some(2);
                    d.loops[0].hide = true;
                }),
            ),
            (
                "a used tool's notes, colour and unit system",
                Box::new(|d, _| {
                    let id = d.ops[1].p.tool.clone();
                    let t = d.tools.iter_mut().find(|t| t.id == id).unwrap();
                    t.notes = "sharpen".into();
                    t.sys = "in".into();
                }),
            ),
            (
                "the unused shape",
                Box::new(|d, _| crate::shapes::translate(&mut d.loops[2], 5.0, 5.0)),
            ),
            (
                "the operation's name",
                Box::new(|d, _| d.ops[1].name = "Clear".into()),
            ),
            (
                "the operation's preset link",
                Box::new(|d, _| d.ops[1].p.preset = Some("x".into())),
            ),
            // a ported kind (the pocket) is keyed by its resolved settings: what its kind does not use is not in them
            (
                "the pocket's tab, lead and V-carve settings",
                Box::new(|d, _| {
                    let p = &mut d.ops[1].p;
                    p.tabs = true;
                    p.tab_w = Some(9.0);
                    p.lead = Some(2.0);
                    p.flat = Some(1.0);
                    p.tool2 = Some(p.tool.clone());
                }),
            ),
            (
                "the pocket's finishing step without stock to leave, and trochoidal settings under adaptive",
                Box::new(|d, _| {
                    let p = &mut d.ops[1].p;
                    p.f_pass = Some(0.5);
                    p.troch_so = Some(30.0);
                }),
            ),
            (
                "a ball nose added to the library",
                Box::new(|d, _| {
                    let mut t = d.tools.iter().find(|t| t.shape == "flat").unwrap().clone();
                    t.id = "ball".into();
                    t.shape = "ball".into();
                    t.dia = 0.8;
                    d.tools.push(t);
                }),
            ),
            (
                "work zero and WCS",
                Box::new(|d, _| {
                    d.stock.zr = "c".into();
                    d.job.wcs = 2;
                }),
            ),
            // the rapid rate and the travel are V-carve planning inputs (`planning_inputs_change_only_the_plan_key`)
            (
                "machine rigidity and post",
                Box::new(|_, m| {
                    m.rigid = "heavy".into();
                    m.post = Some("builtin:mach3".into());
                }),
            ),
        ];
        for (what, edit) in edits {
            let mut d = base.clone();
            let mut m = Machine::default();
            edit(&mut d, &mut m);
            let k1: Vec<OpKey> = (0..d.ops.len())
                .map(|k| op_key(&d, &m, k, Units::Metric))
                .collect();
            assert_eq!(k1, k0, "{what} must not change any operation's key");
        }
    }

    /// A profile is keyed by its resolved settings: a setting a profile does not use, or that its kind (on the line) turns off,
    /// keeps the key; one it uses changes it.
    #[test]
    fn a_profile_is_keyed_by_the_settings_it_uses() {
        let mut base = tab_project(None);
        base.ops[0].p.tabs = false;
        assert_eq!(base.ops[0].p.kind, OpKind::Outside);
        let k0 = key(&base);
        type Edit = Box<dyn Fn(&mut OpParams)>;
        let unused: Vec<(&str, Edit)> = vec![
            ("clearing", Box::new(|p| p.adaptive = true)),
            ("trochoidal", Box::new(|p| p.troch = true)),
            (
                "a leftover second tool",
                Box::new(|p| p.tool2 = Some(p.tool.clone())),
            ),
            (
                "a leftover cleanup tool",
                Box::new(|p| p.rest = Some("x".into())),
            ),
            ("tab sizes without tabs", Box::new(|p| p.tab_w = Some(8.0))),
            (
                "a finishing step without stock to leave",
                Box::new(|p| p.f_pass = Some(0.4)),
            ),
            ("a V-carve's flat depth", Box::new(|p| p.flat = Some(1.0))),
        ];
        for (what, edit) in unused {
            let mut d = base.clone();
            edit(&mut d.ops[0].p);
            assert_eq!(key(&d), k0, "{what} must keep the key");
        }
        let used: Vec<(&str, Edit)> = vec![
            ("tabs", Box::new(|p| p.tabs = !p.tabs)),
            ("lead", Box::new(|p| p.lead = Some(1.0))),
            ("corners", Box::new(|p| p.corners = Some("tbone".into()))),
            ("helix", Box::new(|p| p.helix = true)),
            ("corner slowing", Box::new(|p| p.cslow = Some(30.0))),
            ("stock to leave", Box::new(|p| p.w_leave = Some(0.2))),
            ("kind", Box::new(|p| p.kind = OpKind::Inside)),
            ("pause", Box::new(|p| p.pause = Some(String::new()))),
        ];
        for (what, edit) in used {
            let mut d = base.clone();
            edit(&mut d.ops[0].p);
            assert_ne!(key(&d), k0, "{what} must change the key");
        }
        // on the line, the walls are off: their settings keep the key
        let mut online = base.clone();
        online.ops[0].p.kind = OpKind::Online;
        let k1 = key(&online);
        online.ops[0].p.helix = true;
        online.ops[0].p.corners = Some("dogbone".into());
        online.ops[0].p.lead = Some(1.0);
        assert_eq!(key(&online), k1);
    }

    /// What a V-carve's plan and safety proofs read (travel, raw machine, holder, clamps, stock, motion) changes its plan key and
    /// fingerprint and never its prepare key; operations of other kinds keep every key.
    #[test]
    fn planning_inputs_change_only_the_plan_key() {
        use super::super::input::{resolve_all, OpEnv, PlanEnv};
        use crate::model::Clamp;
        fn all(d: &ProjectData, m: &Machine) -> Vec<(OpKey, OpKey, OpKey)> {
            let d = crate::expand::cutting(d);
            resolve_all(&d, OpEnv::of(&d, m), &PlanEnv::of(&d, m), Units::Metric)
                .iter()
                .map(|i| (prep_key(i), plan_key(i), fingerprint(i)))
                .collect()
        }
        let known = Machine {
            x: 400.0,
            y: 300.0,
            z: 80.0,
            ..Machine::default()
        };
        let mut base = input_project();
        base.machine = Some(known.clone());
        let k0 = all(&base, &known);
        type Edit = Box<dyn Fn(&mut ProjectData, &mut Machine)>;
        let both = |d: &mut ProjectData, m: &mut Machine, f: &dyn Fn(&mut Machine)| {
            f(m);
            d.machine = Some(m.clone());
        };
        let edits: Vec<(&str, Edit)> = vec![
            (
                "no machine selected, same effective numbers",
                Box::new(|d, _| d.machine = None),
            ),
            (
                "X travel",
                Box::new(move |d, m| both(d, m, &|m| m.x = 410.0)),
            ),
            (
                "Y travel",
                Box::new(move |d, m| both(d, m, &|m| m.y = 310.0)),
            ),
            (
                "Z travel",
                Box::new(move |d, m| both(d, m, &|m| m.z = 90.0)),
            ),
            (
                "raw zero travel",
                Box::new(|d, _| d.machine.as_mut().unwrap().x = 0.0),
            ),
            (
                "holder on",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.holder_on = true;
                        m.holder = Some(20.0);
                    })
                }),
            ),
            (
                "holder diameter",
                Box::new(move |d, m| both(d, m, &|m| m.holder = Some(22.0))),
            ),
            (
                "rapid",
                Box::new(move |d, m| both(d, m, &|m| m.rapid = 9000.0)),
            ),
            (
                "time correction",
                Box::new(move |d, m| both(d, m, &|m| m.tsc = 1.5)),
            ),
            (
                "axis rate X",
                Box::new(move |d, m| both(d, m, &|m| m.rate = Some(3000.0))),
            ),
            (
                "axis rate Y",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.rate = Some(3000.0);
                        m.rate_y = Some(2000.0);
                    })
                }),
            ),
            (
                "axis rate Z",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.rate = Some(3000.0);
                        m.rate_z = Some(800.0);
                    })
                }),
            ),
            (
                "acceleration X",
                Box::new(move |d, m| both(d, m, &|m| m.accel = Some(500.0))),
            ),
            (
                "acceleration Y",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.accel = Some(500.0);
                        m.accel_y = Some(300.0);
                    })
                }),
            ),
            (
                "acceleration Z",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.accel = Some(500.0);
                        m.accel_z = Some(200.0);
                    })
                }),
            ),
            (
                "junction deviation",
                Box::new(move |d, m| {
                    both(d, m, &|m| {
                        m.accel = Some(500.0);
                        m.junction = Some(0.05);
                    })
                }),
            ),
            (
                "clamp added",
                Box::new(|d, _| {
                    d.clamps.push(Clamp {
                        x: -30.0,
                        y: 0.0,
                        w: 20.0,
                        h: 20.0,
                        height: 15.0,
                    })
                }),
            ),
        ];
        for (what, edit) in edits {
            let mut d = base.clone();
            let mut m = known.clone();
            edit(&mut d, &mut m);
            let k1 = all(&d, &m);
            assert_eq!(
                k1[0].0, k0[0].0,
                "{what}: the V-carve's prepare key must not change"
            );
            assert_ne!(
                k1[0].1, k0[0].1,
                "{what}: the V-carve's plan key must change"
            );
            assert_ne!(
                k1[0].2, k0[0].2,
                "{what}: the V-carve's fingerprint must change"
            );
            assert_eq!(k1[1], k0[1], "{what}: the pocket keeps every key");
        }
        // an acceleration on Y without one on X leaves the motion model (and so the plan) unchanged
        let mut d = base.clone();
        d.machine.as_mut().unwrap().accel_y = Some(300.0);
        assert_eq!(
            all(&d, d.machine.as_ref().unwrap()),
            k0,
            "accel_y alone is not read"
        );
        // a clamp edit is the clamp's position, size or height, or its removal
        let mut with = base.clone();
        with.clamps.push(Clamp {
            x: -30.0,
            y: 0.0,
            w: 20.0,
            h: 20.0,
            height: 15.0,
        });
        let kc = all(&with, &known);
        type ClampEdit = (&'static str, fn(&mut Clamp));
        let clamp_edits: [ClampEdit; 5] = [
            ("x", |c| c.x += 1.0),
            ("y", |c| c.y += 1.0),
            ("w", |c| c.w += 1.0),
            ("h", |c| c.h += 1.0),
            ("height", |c| c.height += 1.0),
        ];
        for (what, f) in clamp_edits {
            let mut d = with.clone();
            f(&mut d.clamps[0]);
            let k1 = all(&d, &known);
            assert!(
                k1[0].0 == kc[0].0 && k1[0].1 != kc[0].1 && k1[1] == kc[1],
                "clamp {what}"
            );
        }
        assert_eq!(
            all(&base, &known),
            k0,
            "removing the clamp gives the old keys back"
        );
    }

    #[test]
    fn the_relief_model_is_keyed_only_for_relief_operations() {
        let mut d = input_project();
        let k0 = keys(&d);
        d.relief = Some(crate::model::Relief {
            name: "m".into(),
            nx: 2,
            ny: 2,
            res: 1.0,
            zmax: 3.0,
            hm: "AAAAAAAAAAA=".into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            edge: false,
        });
        assert_eq!(
            keys(&d),
            k0,
            "a V-carve and a pocket do not read the relief"
        );
        d.ops[1].p.kind = OpKind::Relief;
        let k1 = keys(&d)[1];
        d.relief.as_mut().unwrap().name = "renamed".into();
        assert_eq!(keys(&d)[1], k1, "the model's name is not read");
        d.ops[1].p.kind = OpKind::Pocket;
        d.ops[1].p.kind = OpKind::Relief;
        let k1 = keys(&d)[1];
        d.relief.as_mut().unwrap().scale = 2.0;
        assert_ne!(keys(&d)[1], k1, "a relief operation reads the model");
    }
}
