//! Per-operation cache (`OpKey`, bounded LRU `Cache`) for `Strategy::prepare` and `Strategy::plan`.
//!
//! Three keys come from an operation's resolved [`OpInput`], and nothing else:
//! - [`prep_key`]: everything `Strategy::prepare` can read (the input's [`super::input::PrepInput`]). Prepared geometry is cached by it.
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
        &read_at(data),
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
        &read_at(data),
    )
    .iter()
    .map(fingerprint)
    .collect()
}

/// How a fingerprint reads the shapes: at the project's job accuracy (the default when it is out of range, which the generator
/// refuses before it reads any shape).
fn read_at(data: &ProjectData) -> super::input::Reading<'static> {
    super::input::Reading::at(super::accuracy::Budget::of(data).unwrap_or_default())
}

fn missing(k: usize) -> OpKey {
    let mut w = DualHashWriter::new();
    write_json(&mut w, &(k, "missing"));
    w.finish()
}

/// The prepare key of a resolved operation: a hash of the serialization of its [`super::input::PrepInput`] (everything
/// `Strategy::prepare` can read) and of the active language. A prepared operation is cached under it.
///
/// The language stays in the key while strategies write their notes as translated text at prepare time: a cached `Prepared` or
/// `Planned` holds sentences in one language. It can leave once notes are typed and translated when the output is assembled
/// (`docs/architecture/cam.md`).
pub fn prep_key(input: &OpInput) -> OpKey {
    let mut w = DualHashWriter::new();
    write_json(&mut w, &(crate::i18n::language(), &input.prep));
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
mod tests;
