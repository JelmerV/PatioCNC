//! The typed dependency index: which generated sets read what, which sets an edit touched, and the order to regenerate
//! them in.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{CoordError, Dependency, DynGenerator, Instance, InstanceKey, Mode, SetScope};
use crate::ids::ObjectId;
use crate::model::ProjectData;

/// The dependencies an edit changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched(pub BTreeSet<Dependency>);

impl Touched {
    pub fn of(deps: impl IntoIterator<Item = Dependency>) -> Self {
        Self(deps.into_iter().collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The dependencies that differ between `before` and `after`, of the kinds `index` watches (so an index that reads
    /// only the stock never compares the drawing): shapes, groups and operations by stable id, added and removed ones
    /// included. Shapes and groups are compared in the drawing and in every Part: shape ids are one id space, and a group
    /// id that is in two scopes touches the readers in both (they find nothing to change in the scope that did not).
    pub fn between(before: &ProjectData, after: &ProjectData, index: &DependencyIndex) -> Self {
        let mut t = BTreeSet::new();
        let w = &index.watched;
        if w.thickness && before.stock.t != after.stock.t {
            t.insert(Dependency::StockThickness);
        }
        if w.size && (before.stock.w != after.stock.w || before.stock.h != after.stock.h) {
            t.insert(Dependency::StockSize);
        }
        if w.shapes {
            diff(
                &all_scopes(before, |p| &p.loops, &before.loops),
                &all_scopes(after, |p| &p.loops, &after.loops),
                |l| l.id,
                Dependency::Shape,
                &mut t,
            );
        }
        if w.groups {
            let scopes: BTreeSet<SetScope> =
                SetScope::all(before).chain(SetScope::all(after)).collect();
            for scope in scopes {
                let none = &[][..];
                diff(
                    scope.groups(before).unwrap_or(none),
                    scope.groups(after).unwrap_or(none),
                    |g| g.id,
                    Dependency::Group,
                    &mut t,
                );
            }
        }
        if w.operations {
            diff(
                &before.ops,
                &after.ops,
                |o| o.id,
                Dependency::Operation,
                &mut t,
            );
        }
        Self(t)
    }
}

/// The items of the drawing (`own`) and of every Part (`of`), in that order.
fn all_scopes<'a, T>(
    d: &'a ProjectData,
    of: impl Fn(&'a crate::model::PartDef) -> &'a Vec<T>,
    own: &'a [T],
) -> Vec<&'a T> {
    own.iter()
        .chain(d.parts.iter().flat_map(|p| of(p).iter()))
        .collect()
}

/// Adds `dep(id)` to `out` for every item of `a` and `b` that is in one but not the other, or differs.
fn diff<T: PartialEq, K: std::hash::Hash + Eq + Copy>(
    a: &[T],
    b: &[T],
    key: impl Fn(&T) -> K,
    dep: impl Fn(K) -> Dependency,
    out: &mut BTreeSet<Dependency>,
) {
    let old: HashMap<K, &T> = a.iter().map(|x| (key(x), x)).collect();
    let mut seen = std::collections::HashSet::new();
    for x in b {
        let k = key(x);
        seen.insert(k);
        if old.get(&k).is_none_or(|o| *o != x) {
            out.insert(dep(k));
        }
    }
    for k in old.keys() {
        if !seen.contains(k) {
            out.insert(dep(*k));
        }
    }
}

/// Which kinds of dependency any set reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Watched {
    thickness: bool,
    size: bool,
    shapes: bool,
    groups: bool,
    operations: bool,
}

/// Every generated set of a project, what each depends on, and which set made each generated shape.
pub struct DependencyIndex {
    /// In registry order, then scope (the drawing, then each Part), then by key.
    sets: Vec<(InstanceKey, u16, Mode, Instance)>,
    by_dep: BTreeMap<Dependency, Vec<usize>>,
    owner: HashMap<ObjectId, usize>,
    at: HashMap<InstanceKey, usize>,
    watched: Watched,
}

impl DependencyIndex {
    /// The index of `d` over the generators of `registry`.
    pub fn build(registry: &[&dyn DynGenerator], d: &ProjectData) -> Self {
        let mut sets = Vec::new();
        for g in registry {
            let desc = g.descriptor();
            for scope in SetScope::all(d) {
                let mut found = g.instances(d, scope);
                found.sort_by_key(|i| i.key);
                for i in found {
                    let key = InstanceKey {
                        generator: desc.id,
                        scope,
                        key: i.key,
                    };
                    sets.push((key, desc.order, desc.mode, i));
                }
            }
        }
        let mut by_dep: BTreeMap<Dependency, Vec<usize>> = BTreeMap::new();
        let mut owner = HashMap::new();
        let mut watched = Watched::default();
        for (n, (_, _, _, i)) in sets.iter().enumerate() {
            for dep in &i.dependencies {
                match dep {
                    Dependency::StockThickness => watched.thickness = true,
                    Dependency::StockSize => watched.size = true,
                    Dependency::Shape(_) => watched.shapes = true,
                    Dependency::Group(_) => watched.groups = true,
                    Dependency::Operation(_) => watched.operations = true,
                }
                by_dep.entry(*dep).or_default().push(n);
            }
            for m in &i.members {
                owner.insert(*m, n);
            }
        }
        let at = sets
            .iter()
            .enumerate()
            .map(|(n, (k, ..))| (*k, n))
            .collect();
        Self {
            sets,
            by_dep,
            owner,
            at,
            watched,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// Whether a set reads a shape, a group, an operation or the stock's size.
    pub fn reads_edits(&self) -> bool {
        let w = &self.watched;
        w.size || w.shapes || w.groups || w.operations
    }

    /// Whether a set reads the thickness of the sheet it lies on.
    pub fn reads_thickness(&self) -> bool {
        self.watched.thickness
    }

    /// The automatic sets that read the thickness of the sheet they lie on, with the shapes they made.
    pub(crate) fn on_sheets(&self) -> impl Iterator<Item = (InstanceKey, &[ObjectId])> {
        (self.sets.iter())
            .filter(|(_, _, mode, i)| {
                *mode == Mode::Automatic && i.dependencies.contains(&Dependency::StockThickness)
            })
            .map(|(key, _, _, i)| (*key, &i.members[..]))
    }

    /// The set `key` as the index found it.
    pub fn instance(&self, key: &InstanceKey) -> Option<&Instance> {
        self.position(key).map(|n| &self.sets[n].3)
    }

    fn position(&self, key: &InstanceKey) -> Option<usize> {
        self.at.get(key).copied()
    }

    /// The sets that read a shape set `n` made, other than `n` itself. A shape two sets list as theirs counts for the one
    /// set [`Self::sources`] names (`owner`), so a reader waits for, and is released by, the same set.
    fn readers(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        let members = &self.sets[n].3.members;
        members
            .iter()
            .filter(move |m| self.owner.get(*m) == Some(&n))
            .filter_map(|m| self.by_dep.get(&Dependency::Shape(*m)))
            .flatten()
            .copied()
            .filter(move |r| *r != n)
    }

    /// The sets that read set `n`'s output: the sets that made a shape `n` depends on, other than `n`.
    fn sources(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        self.sets[n]
            .3
            .dependencies
            .iter()
            .filter_map(|d| match d {
                Dependency::Shape(id) => self.owner.get(id).copied(),
                _ => None,
            })
            .filter(move |s| *s != n)
    }

    /// The sets to regenerate after an edit that touched `touched`, with the sets in `requested` (explicit regeneration),
    /// in the order to run them: every automatic set that reads a touched dependency, every requested one, and every
    /// automatic set that reads a shape one of those makes, each after the sets it reads. Sets that read each other's
    /// shapes in a loop are refused, before anything runs.
    pub fn plan(
        &self,
        touched: &Touched,
        requested: &[InstanceKey],
    ) -> Result<Vec<InstanceKey>, CoordError> {
        let mut pending: Vec<usize> = touched
            .0
            .iter()
            .filter_map(|d| self.by_dep.get(d))
            .flatten()
            .copied()
            .filter(|n| self.sets[*n].2 == Mode::Automatic)
            .chain(requested.iter().filter_map(|k| self.position(k)))
            .collect();
        let mut run = BTreeSet::new();
        while let Some(n) = pending.pop() {
            if run.insert(n) {
                pending.extend(
                    self.readers(n)
                        .filter(|r| self.sets[*r].2 == Mode::Automatic),
                );
            }
        }
        self.order(&run)
    }

    /// `run` in dependency order; ties go by registry order, then scope (the drawing, then Parts by id), then key: never by
    /// where a Part stands in the project's list.
    fn order(&self, run: &BTreeSet<usize>) -> Result<Vec<InstanceKey>, CoordError> {
        let rank = |n: usize| {
            let (key, order, ..) = &self.sets[n];
            (*order, key.scope, key.key, n)
        };
        let mut waiting: BTreeMap<usize, usize> = run
            .iter()
            .map(|&n| {
                let srcs: BTreeSet<usize> = self.sources(n).filter(|s| run.contains(s)).collect();
                (n, srcs.len())
            })
            .collect();
        let mut ready: BTreeSet<(u16, SetScope, i64, usize)> = waiting
            .iter()
            .filter(|(_, w)| **w == 0)
            .map(|(n, _)| rank(*n))
            .collect();
        let mut out = Vec::with_capacity(run.len());
        while let Some(first) = ready.pop_first() {
            let n = first.3;
            waiting.remove(&n);
            out.push(self.sets[n].0);
            let readers: BTreeSet<usize> = self.readers(n).filter(|r| run.contains(r)).collect();
            for r in readers {
                if let Some(w) = waiting.get_mut(&r) {
                    *w -= 1;
                    if *w == 0 {
                        ready.insert(rank(r));
                    }
                }
            }
        }
        if waiting.is_empty() {
            Ok(out)
        } else {
            let mut keys: Vec<InstanceKey> = waiting.keys().map(|n| self.sets[*n].0).collect();
            keys.sort();
            Err(CoordError::Cycle(keys))
        }
    }
}
