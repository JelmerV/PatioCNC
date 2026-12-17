//! The coordinator: regenerates the sets an edit touched against the staged project, all or nothing.
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;

use super::{
    Bound, CoordError, DependencyIndex, DynGenerator, Finding, FindingKind, GeneratorContext,
    InstanceKey, Member, RegenError, RegenPlan, Touched,
};
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, ProjectData};

/// How much one edit may regenerate: more is refused as a whole ([`CoordError::Bounds`]), never cut short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Generated sets run.
    pub instances: usize,
    /// Member changes (replaced, added and removed shapes) over all sets.
    pub members: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            instances: 10_000,
            members: 1_000_000,
        }
    }
}

/// What the coordinator did: the sets it ran, in order, the ones whose plans changed something, and what it found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regenerated {
    pub ran: Vec<InstanceKey>,
    pub changed: Vec<InstanceKey>,
    pub findings: Vec<Finding>,
}

impl Regenerated {
    /// The findings' messages as the app's one-line note shows them: each once, in the order of the sets.
    pub fn note(&self) -> Option<String> {
        let mut seen: Vec<&str> = Vec::new();
        for f in &self.findings {
            if !seen.contains(&f.message()) {
                seen.push(f.message());
            }
        }
        (!seen.is_empty()).then(|| seen.join(" "))
    }
}

/// What applying a plan changed, so a refused edit can put `staged` back.
enum Undo {
    Replaced(usize, LoopData),
    Added(ObjectId),
    Removed(usize, LoopData, Vec<Operation>),
    Sid(u64),
}

/// Regenerates, on `staged` (the project with the originating edit already in it), every set the edit `touched` and every
/// set in `requested`, with the sets that read their shapes, in the order [`DependencyIndex::plan`] gives. Each generator
/// sees the staged project with what the earlier ones made. On success every plan is applied; on any error none is and
/// `staged` is as it was. Nothing touched or requested costs nothing; nothing to run, one index.
pub fn follow(
    registry: &[&dyn DynGenerator],
    staged: &mut ProjectData,
    touched: &Touched,
    requested: &[InstanceKey],
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    if touched.is_empty() && requested.is_empty() {
        return Ok(Regenerated::default());
    }
    let index = DependencyIndex::build(registry, staged);
    follow_indexed(registry, &index, staged, touched, requested, cancel, limits)
}

/// [`follow`] for an edit: regenerates, on `staged` (`before` with the edit made to it), what the edit touched
/// ([`Touched::between`]) and what `requested` names. The index is built once, from the staged project; on an error
/// `staged` is as it was.
pub fn follow_edit(
    registry: &[&dyn DynGenerator],
    before: &ProjectData,
    staged: &mut ProjectData,
    requested: &[InstanceKey],
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    let index = DependencyIndex::build(registry, staged);
    if index.is_empty() {
        return Ok(Regenerated::default());
    }
    let touched = Touched::between(before, staged, &index);
    follow_indexed(
        registry, &index, staged, &touched, requested, cancel, limits,
    )
}

/// [`follow`] with the index already built from `staged`.
fn follow_indexed(
    registry: &[&dyn DynGenerator],
    index: &DependencyIndex,
    staged: &mut ProjectData,
    touched: &Touched,
    requested: &[InstanceKey],
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    let mut done = Regenerated::default();
    if index.is_empty() || (touched.is_empty() && requested.is_empty()) {
        return Ok(done);
    }
    let order = index.plan(touched, requested)?;
    if order.len() > limits.instances {
        return Err(CoordError::Bounds(Bound::Instances(limits.instances)));
    }
    let pass = Pass {
        registry,
        index,
        cancel,
        limits,
    };
    let mut log = Vec::new();
    if let Err(e) = pass.run(staged, &order, &mut done, &mut log) {
        rollback(staged, log);
        return Err(e);
    }
    Ok(done)
}

/// What one run of the coordinator reads.
struct Pass<'a> {
    registry: &'a [&'a dyn DynGenerator],
    index: &'a DependencyIndex,
    cancel: &'a AtomicBool,
    limits: Limits,
}

impl Pass<'_> {
    fn run(
        &self,
        staged: &mut ProjectData,
        order: &[InstanceKey],
        done: &mut Regenerated,
        log: &mut Vec<Undo>,
    ) -> Result<(), CoordError> {
        let Pass {
            registry,
            index,
            cancel,
            limits,
        } = *self;
        let mut members = 0usize;
        for key in order {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(CoordError::Cancelled);
            }
            let Some(g) = registry.iter().find(|g| g.descriptor().id == key.generator) else {
                continue;
            };
            let plan = {
                let ctx = GeneratorContext::new(staged, cancel);
                g.regenerate(&ctx, key.key)
            };
            done.ran.push(*key);
            let plan = match plan {
                Ok(p) => p,
                Err(RegenError::Unfit(why)) => {
                    done.findings.push(Finding {
                        instance: *key,
                        kind: FindingKind::Unfit(why),
                    });
                    continue;
                }
                Err(RegenError::Cancelled) => return Err(CoordError::Cancelled),
                Err(RegenError::Failed(reason)) => {
                    return Err(CoordError::Failed {
                        instance: *key,
                        reason,
                    })
                }
            };
            members += plan.members.len();
            if members > limits.members {
                return Err(CoordError::Bounds(Bound::Members(limits.members)));
            }
            let own: HashSet<ObjectId> = index
                .instance(key)
                .map(|i| i.members.iter().copied().collect())
                .unwrap_or_default();
            let RegenPlan {
                members: edits,
                notes,
            } = plan;
            if apply(staged, *key, &own, edits, log)? {
                done.changed.push(*key);
            }
            done.findings.extend(notes.into_iter().map(|n| Finding {
                instance: *key,
                kind: FindingKind::Note(n),
            }));
        }
        Ok(())
    }
}

/// Applies one set's member changes to `staged`, logging what it overwrote; true when one changed a shape. A change to a
/// shape that is not one of `own`, or to the same member twice, is refused.
fn apply(
    staged: &mut ProjectData,
    key: InstanceKey,
    own: &HashSet<ObjectId>,
    edits: Vec<Member>,
    log: &mut Vec<Undo>,
) -> Result<bool, CoordError> {
    let invalid = |id| CoordError::Invalid { instance: key, id };
    let mut seen = HashSet::new();
    let mut changed = false;
    for e in edits {
        match e {
            Member::Replace(l) => {
                if !own.contains(&l.id) || !seen.insert(l.id) {
                    return Err(invalid(l.id));
                }
                let i = staged
                    .loops
                    .iter()
                    .position(|x| x.id == l.id)
                    .ok_or_else(|| invalid(l.id))?;
                if staged.loops[i] != l {
                    let old = std::mem::replace(&mut staged.loops[i], l);
                    log.push(Undo::Replaced(i, old));
                    changed = true;
                }
            }
            Member::Remove(id) => {
                if !own.contains(&id) || !seen.insert(id) {
                    return Err(invalid(id));
                }
                let i = staged
                    .loops
                    .iter()
                    .position(|x| x.id == id)
                    .ok_or_else(|| invalid(id))?;
                let ops = staged.ops.clone();
                let old = staged.loops.remove(i);
                crate::shapes::tabs_drop(&mut staged.ops, &[id]);
                log.push(Undo::Removed(i, old, ops));
                changed = true;
            }
            Member::Add(mut l) => {
                // after the set's last member, so the drawing order keeps the set together
                let at = staged
                    .loops
                    .iter()
                    .rposition(|x| own.contains(&x.id) || seen.contains(&x.id))
                    .map_or(staged.loops.len(), |i| i + 1);
                log.push(Undo::Sid(staged.sid));
                l.id = crate::ids::fresh(staged);
                seen.insert(l.id);
                log.push(Undo::Added(l.id));
                staged.loops.insert(at, l);
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// Puts back what [`apply`] changed, newest first.
fn rollback(staged: &mut ProjectData, log: Vec<Undo>) {
    for u in log.into_iter().rev() {
        match u {
            Undo::Replaced(i, l) => {
                if let Some(x) = staged.loops.get_mut(i) {
                    *x = l;
                }
            }
            Undo::Added(id) => staged.loops.retain(|x| x.id != id),
            Undo::Removed(i, l, ops) => {
                staged.loops.insert(i.min(staged.loops.len()), l);
                staged.ops = ops;
            }
            Undo::Sid(sid) => staged.sid = sid,
        }
    }
}
