//! The coordinator: regenerates the sets an edit touched against the staged project, all or nothing. A set's plan is applied
//! in the set's scope (the drawing, or a Part's definition) and may change only what the set owns.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use super::{
    Bound, CoordError, Dependency, DependencyIndex, DynGenerator, Finding, FindingKind, Fonts,
    GeneratorContext, Instance, InstanceKey, Member, Owned, RegenError, RegenPlan, Request,
    SetScope, Touched,
};
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, PartTabPt, ProjectData, Relief, ShapeGroup};
use crate::settings::{same_form, FieldContext, Values};
use crate::sheets::{self, Boards, Under};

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

/// The outlines that were made again in an edit, which its changes do not say. Whoever makes sets again hands it to
/// `Document::remaking` with the changes, or tabs and starts go without a word.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use]
pub struct Remade {
    /// Those that were replaced, as they lay then: moved by the edit that was followed but not made again yet.
    pub(crate) from: Vec<LoopData>,
    /// Those their sets do not have any more.
    pub(crate) gone: Vec<Gone>,
}

/// An outline that a set does not have any more, and what was on it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gone {
    pub id: ObjectId,
    pub tabs: usize,
    pub start: bool,
}

impl Remade {
    /// What was made again after it in the same edit, added to it.
    pub(crate) fn then(mut self, later: Self) -> Self {
        self.from.extend(later.from);
        self.gone.extend(later.gone);
        self
    }
}

/// What the coordinator did: the sets it ran, in order, the ones whose plans changed something, and what it found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regenerated {
    pub ran: Vec<InstanceKey>,
    pub changed: Vec<InstanceKey>,
    pub findings: Vec<Finding>,
    /// The outlines it made again, for `Document::remaking`.
    pub remade: Remade,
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
    Replaced(SetScope, usize, LoopData),
    Added(SetScope, ObjectId),
    Removed(SetScope, usize, LoopData, Vec<Operation>, Vec<PartTabPt>),
    Sid(u64),
    Operation(usize, Box<Operation>),
    Group(SetScope, usize, ShapeGroup),
    Relief(Option<Relief>),
}

/// Regenerates, on `staged` (the project with the originating edit already in it), every set the edit `touched` and every
/// set `requested`, with the sets that read their shapes, in the order [`DependencyIndex::plan`] gives. Each generator
/// sees the staged project with what the earlier ones made. On success every plan is applied; on any error none is and
/// `staged` is as it was. Nothing touched or requested costs nothing; nothing to run, one index.
pub fn follow(
    registry: &[&dyn DynGenerator],
    staged: &mut ProjectData,
    touched: &Touched,
    requested: &[Request],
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
    requested: &[Request],
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    let index = DependencyIndex::build(registry, staged);
    if index.is_empty() {
        // settings for a set that is not there are still refused
        check_params(registry, &index, staged, requested)?;
        return Ok(Regenerated::default());
    }
    let mut touched = Touched::between(before, staged, &index);
    let mut requested = requested.to_vec();
    if index.reads_thickness() && (sheets::several(before) || sheets::several(staged)) {
        touched.0.remove(&Dependency::StockThickness);
        request(
            &mut requested,
            on_other_boards(&index, &Boards::new(before), staged, true),
        );
    }
    follow_indexed(
        registry, &index, staged, &touched, &requested, cancel, limits,
    )
}

/// Adds `keys` to `requested`, each with its saved settings, unless it is there already.
fn request(requested: &mut Vec<Request>, keys: Vec<InstanceKey>) {
    for key in keys {
        if !requested.iter().any(|r| r.key == key) {
            requested.push(key.into());
        }
    }
}

/// With several sheets: the sets of `index` (built from `after`) that lie elsewhere on the sheets than they `was`, or on a sheet that
/// got another thickness (`thicker`). A set made for the sheet it is on already changes nothing when it is made again, so a drag that
/// ends on a sheet of another thickness always ends with the set made for it.
fn on_other_boards(
    index: &DependencyIndex,
    was: &Boards,
    after: &ProjectData,
    thicker: bool,
) -> Vec<InstanceKey> {
    let is = Boards::new(after);
    (index.on_sheets())
        .filter(|(_, members)| {
            is.moved_since(was, members) || (thicker && is.under(members) != was.under(members))
        })
        .map(|(key, _)| key)
        .collect()
}

/// Regenerates, on `staged`, the sets that lie on sheet `k` (its place in `sheets::all`), whose thickness changed.
pub(crate) fn follow_sheet(
    registry: &[&dyn DynGenerator],
    staged: &mut ProjectData,
    k: usize,
) -> Result<Regenerated, CoordError> {
    let index = DependencyIndex::build(registry, staged);
    if !index.reads_thickness() {
        return Ok(Regenerated::default());
    }
    let boards = Boards::new(staged);
    let on: Vec<Request> = (index.on_sheets())
        .filter(|(_, members)| boards.sheets(members).contains(&k))
        .map(|(key, _)| key.into())
        .collect();
    let never = AtomicBool::new(false);
    let none = Touched::default();
    follow_indexed(
        registry,
        &index,
        staged,
        &none,
        &on,
        &never,
        Limits::default(),
    )
}

/// [`follow_edit`] for an ordinary edit (Ext 5i: a shape moved, a group or an operation changed): the stock's thickness is
/// left to the stock commands, which follow it themselves, so a set is never made twice for one edit. With several sheets a set that
/// moved is made for the sheet it is on now, unless `moves` is false: a frame of a drag leaves that to its end ([`follow_moves`]).
/// Nothing to do, and no diff, when no set reads what ordinary edits change.
pub fn follow_ordinary_edit(
    registry: &[&dyn DynGenerator],
    before: &ProjectData,
    staged: &mut ProjectData,
    moves: bool,
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    let index = DependencyIndex::build(registry, staged);
    let mut moved = Vec::new();
    if moves && index.reads_thickness() && (sheets::several(before) || sheets::several(staged)) {
        let was = Boards::new(before);
        request(&mut moved, on_other_boards(&index, &was, staged, false));
    }
    if !index.reads_edits() && moved.is_empty() {
        return Ok(Regenerated::default());
    }
    let mut touched = Touched::between(before, staged, &index);
    touched.0.remove(&Dependency::StockThickness);
    follow_indexed(registry, &index, staged, &touched, &moved, cancel, limits)
}

/// Regenerates, on `staged`, the sets whose shapes lie elsewhere on the sheets than they `was`, for the sheet they are on now, and nothing
/// else the edit in between touched.
pub(crate) fn follow_moves(
    registry: &[&dyn DynGenerator],
    was: &Boards,
    staged: &mut ProjectData,
) -> Result<Regenerated, CoordError> {
    let index = DependencyIndex::build(registry, staged);
    if !index.reads_thickness() {
        return Ok(Regenerated::default());
    }
    let mut moved = Vec::new();
    request(&mut moved, on_other_boards(&index, was, staged, false));
    follow_indexed(
        registry,
        &index,
        staged,
        &Touched::default(),
        &moved,
        &AtomicBool::new(false),
        Limits::default(),
    )
}

/// Refuses, before anything runs, settings that do not fit their generator's form (its fields, and each value by the
/// generator's own limits, whatever limits the request's form declares) and settings for a set that is not in the project:
/// they would be dropped without a word. A request without settings for a set that is gone runs nothing.
fn check_params(
    registry: &[&dyn DynGenerator],
    index: &DependencyIndex,
    staged: &ProjectData,
    requested: &[Request],
) -> Result<(), CoordError> {
    use crate::i18n::tr;
    let ctx = FieldContext {
        tools: &staged.tools,
    };
    for r in requested {
        let Some(v) = &r.params else { continue };
        let refuse = |reason: String| CoordError::Params {
            instance: r.key,
            reason,
        };
        let form = registry
            .iter()
            .find(|g| g.descriptor().id == r.key.generator)
            .and_then(|g| g.form())
            .ok_or_else(|| refuse(tr("it takes no settings").to_string()))?;
        if !same_form(v.form(), form) {
            return Err(refuse(tr("another form").to_string()));
        }
        v.check_as(form, &ctx).map_err(|e| refuse(e.message()))?;
        if index.instance(&r.key).is_none() {
            return Err(refuse(tr("that set is no longer there").to_string()));
        }
    }
    Ok(())
}

/// [`follow`] with the index already built from `staged`.
fn follow_indexed(
    registry: &[&dyn DynGenerator],
    index: &DependencyIndex,
    staged: &mut ProjectData,
    touched: &Touched,
    requested: &[Request],
    cancel: &AtomicBool,
    limits: Limits,
) -> Result<Regenerated, CoordError> {
    let mut done = Regenerated::default();
    check_params(registry, index, staged, requested)?;
    if index.is_empty() || (touched.is_empty() && requested.is_empty()) {
        return Ok(done);
    }
    let keys: Vec<InstanceKey> = requested.iter().map(|r| r.key).collect();
    let order = index.plan(touched, &keys)?;
    if order.len() > limits.instances {
        return Err(CoordError::Bounds(Bound::Instances(limits.instances)));
    }
    let pass = Pass {
        registry,
        index,
        requested,
        cancel,
        limits,
    };
    let mut log = Vec::new();
    if let Err(e) = pass.run(staged, &order, &mut done, &mut log) {
        rollback(staged, log);
        return Err(e);
    }
    for u in log {
        match u {
            Undo::Replaced(_, _, l) => done.remade.from.push(l),
            Undo::Removed(_, _, l, ops, in_part) => {
                let own = ops.iter().flat_map(|o| o.p.tab_pts.iter().flatten());
                let own = own.map(|t| t.s).chain(in_part.iter().map(|t| t.s));
                done.remade.gone.push(Gone {
                    id: l.id,
                    tabs: own.filter(|s| *s == l.id).count(),
                    start: l.start.is_some(),
                });
            }
            _ => {}
        }
    }
    Ok(done)
}

/// What one run of the coordinator reads.
struct Pass<'a> {
    registry: &'a [&'a dyn DynGenerator],
    index: &'a DependencyIndex,
    requested: &'a [Request],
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
            requested,
            cancel,
            limits,
        } = *self;
        let mut members = 0usize;
        // where each set lies: read once, as nothing generated here lies on another sheet than what it is made again from
        let asked = index.reads_thickness() || requested.iter().any(|r| r.params.is_some());
        let boards = (sheets::several(staged) && asked).then(|| Boards::new(staged));
        for key in order {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(CoordError::Cancelled);
            }
            let Some(g) = registry.iter().find(|g| g.descriptor().id == key.generator) else {
                continue;
            };
            let params: Option<&Values> = requested
                .iter()
                .find(|r| r.key == *key)
                .and_then(|r| r.params.as_ref());
            let empty = Instance::default();
            let inst = index.instance(key).unwrap_or(&empty);
            let under = (boards.as_ref())
                .filter(|_| {
                    params.is_some() || inst.dependencies.contains(&Dependency::StockThickness)
                })
                .map(|b| b.under(&inst.members));
            if let (Some(under), None) = (&under, params) {
                // it stays as it was made: beside the sheets nothing says what it should be, and on two kinds of sheet nothing fits both
                match under {
                    Under::Nothing => continue,
                    Under::One(_) => {}
                    Under::Mixed(ts) => {
                        done.findings.push(Finding {
                            instance: *key,
                            kind: FindingKind::Note(sheets::mixed_note(
                                crate::i18n::tr(g.descriptor().name),
                                ts,
                            )),
                        });
                        continue;
                    }
                }
            }
            let plan = {
                let mut ctx = GeneratorContext::scoped(staged, key.scope, &Fonts, cancel);
                if let Some(under) = under {
                    ctx = ctx.on_board(under.one());
                }
                g.regenerate(&ctx, key.key, params)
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
            let RegenPlan {
                members: edits,
                operations,
                mut group,
                relief,
                notes,
            } = plan;
            let mut added = HashMap::new();
            let mut changed = apply(staged, *key, inst, edits, &mut added, log)?;
            // the record names added members by the handles the plan gave them
            if let Some(r) = group.as_mut().and_then(|g| g.generated.as_mut()) {
                r.remap(|id| added.get(&id).copied().unwrap_or(id));
            }
            changed |= apply_owned(staged, *key, inst, operations, group, relief, log)?;
            if changed {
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

/// The shapes of `scope` in `d`, to change.
fn loops_mut(d: &mut ProjectData, scope: SetScope) -> Option<&mut Vec<LoopData>> {
    match scope {
        SetScope::Drawing => Some(&mut d.loops),
        SetScope::Part(id) => d
            .parts
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut p.loops),
    }
}

fn groups_mut(d: &mut ProjectData, scope: SetScope) -> Option<&mut Vec<ShapeGroup>> {
    match scope {
        SetScope::Drawing => Some(&mut d.groups),
        SetScope::Part(id) => d
            .parts
            .iter_mut()
            .find(|p| p.id == id)
            .map(|p| &mut p.groups),
    }
}

/// Applies one set's member changes to its scope in `staged`, logging what it overwrote; true when one changed a shape. A
/// change to a shape that is not one of the set's members, or to the same member twice, is refused.
fn apply(
    staged: &mut ProjectData,
    key: InstanceKey,
    inst: &Instance,
    edits: Vec<Member>,
    added: &mut HashMap<ObjectId, ObjectId>,
    log: &mut Vec<Undo>,
) -> Result<bool, CoordError> {
    let invalid = |id| CoordError::Invalid { instance: key, id };
    let own: HashSet<ObjectId> = inst.members.iter().copied().collect();
    let scope = key.scope;
    let mut seen = HashSet::new();
    let mut changed = false;
    for e in edits {
        match e {
            Member::Replace(l) => {
                if !own.contains(&l.id) || !seen.insert(l.id) {
                    return Err(invalid(l.id));
                }
                let loops = loops_mut(staged, scope).ok_or_else(|| invalid(l.id))?;
                let i = loops
                    .iter()
                    .position(|x| x.id == l.id)
                    .ok_or_else(|| invalid(l.id))?;
                if loops[i] != l {
                    let old = std::mem::replace(&mut loops[i], l);
                    log.push(Undo::Replaced(scope, i, old));
                    changed = true;
                }
            }
            Member::Remove(id) => {
                if !own.contains(&id) || !seen.insert(id) {
                    return Err(invalid(id));
                }
                let loops = loops_mut(staged, scope).ok_or_else(|| invalid(id))?;
                let i = loops
                    .iter()
                    .position(|x| x.id == id)
                    .ok_or_else(|| invalid(id))?;
                let old = loops.remove(i);
                let ops = staged.ops.clone();
                crate::shapes::tabs_drop(&mut staged.ops, &[id]);
                let mut part_tabs = Vec::new();
                if let SetScope::Part(pid) = scope {
                    if let Some(p) = staged.parts.iter_mut().find(|p| p.id == pid) {
                        part_tabs = p.tabs.clone();
                        p.tabs.retain(|t| t.s != id);
                    }
                }
                log.push(Undo::Removed(scope, i, old, ops, part_tabs));
                changed = true;
            }
            Member::Add(mut l) => {
                log.push(Undo::Sid(staged.sid));
                let handle = l.id;
                l.id = crate::ids::fresh(staged);
                if !handle.is_none() {
                    added.insert(handle, l.id);
                }
                let id = l.id;
                let loops = loops_mut(staged, scope).ok_or_else(|| invalid(id))?;
                // after the set's last member, so the drawing order keeps the set together
                let at = loops
                    .iter()
                    .rposition(|x| own.contains(&x.id) || seen.contains(&x.id))
                    .map_or(loops.len(), |i| i + 1);
                seen.insert(id);
                log.push(Undo::Added(scope, id));
                loops.insert(at, l);
                changed = true;
            }
        }
    }
    Ok(changed)
}

/// Applies a plan's replacements of what the set owns besides its shapes; anything it does not own is refused.
fn apply_owned(
    staged: &mut ProjectData,
    key: InstanceKey,
    inst: &Instance,
    operations: Vec<Operation>,
    group: Option<ShapeGroup>,
    relief: Option<Relief>,
    log: &mut Vec<Undo>,
) -> Result<bool, CoordError> {
    let refuse = |what| CoordError::NotOwned {
        instance: key,
        what,
    };
    let mut changed = false;
    let mut seen = HashSet::new();
    for o in operations {
        let what = Owned::Operation(o.id);
        if !inst.owned_ops.contains(&o.id) || !seen.insert(o.id) {
            return Err(refuse(what));
        }
        let i = staged
            .ops
            .iter()
            .position(|x| x.id == o.id)
            .ok_or_else(|| refuse(what))?;
        if staged.ops[i] != o {
            let old = std::mem::replace(&mut staged.ops[i], o);
            log.push(Undo::Operation(i, Box::new(old)));
            changed = true;
        }
    }
    if let Some(g) = group {
        let what = Owned::Group(g.id);
        if inst.group != Some(g.id) {
            return Err(refuse(what));
        }
        let groups = groups_mut(staged, key.scope).ok_or_else(|| refuse(what))?;
        let i = groups
            .iter()
            .position(|x| x.id == g.id)
            .ok_or_else(|| refuse(what))?;
        if groups[i] != g {
            let old = std::mem::replace(&mut groups[i], g);
            log.push(Undo::Group(key.scope, i, old));
            changed = true;
        }
    }
    if let Some(r) = relief {
        if !inst.owns_relief || key.scope != SetScope::Drawing {
            return Err(refuse(Owned::Relief));
        }
        if staged.relief.as_ref() != Some(&r) {
            let old = staged.relief.replace(r);
            log.push(Undo::Relief(old));
            changed = true;
        }
    }
    Ok(changed)
}

/// Puts back what [`apply`] and [`apply_owned`] changed, newest first.
fn rollback(staged: &mut ProjectData, log: Vec<Undo>) {
    for u in log.into_iter().rev() {
        match u {
            Undo::Replaced(scope, i, l) => {
                if let Some(x) = loops_mut(staged, scope).and_then(|v| v.get_mut(i)) {
                    *x = l;
                }
            }
            Undo::Added(scope, id) => {
                if let Some(v) = loops_mut(staged, scope) {
                    v.retain(|x| x.id != id);
                }
            }
            Undo::Removed(scope, i, l, ops, part_tabs) => {
                if let Some(v) = loops_mut(staged, scope) {
                    v.insert(i.min(v.len()), l);
                }
                staged.ops = ops;
                if let SetScope::Part(pid) = scope {
                    if let Some(p) = staged.parts.iter_mut().find(|p| p.id == pid) {
                        p.tabs = part_tabs;
                    }
                }
            }
            Undo::Sid(sid) => staged.sid = sid,
            Undo::Operation(i, o) => {
                if let Some(x) = staged.ops.get_mut(i) {
                    *x = *o;
                }
            }
            Undo::Group(scope, i, g) => {
                if let Some(x) = groups_mut(staged, scope).and_then(|v| v.get_mut(i)) {
                    *x = g;
                }
            }
            Undo::Relief(r) => staged.relief = r,
        }
    }
}
