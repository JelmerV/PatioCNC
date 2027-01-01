//! What became of the tabs and starts of the shapes a tool takes away for another one: those it joined to another and those drawn twice.
//! The tool says which one each went for ([`crate::tools::Removed`]), and what that one does not have now is told. So is what goes with
//! an outline that its maker does not make any more: a plate, a letter. What goes with a shape that is only deleted is not.
use super::{Told, ON_MM};
use crate::document::edit::{Change, ListEdit};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartDef, Place, ProjectData};
use crate::parts::{regroup::first_places, to_local, to_world};
use crate::shapes::{keep::REACH_MM, places};
use std::cmp::Ordering::Equal;
use std::collections::{BTreeMap, HashMap, HashSet};

type P = [f64; 2];

/// What took the place of a shape that goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Instead {
    /// This one, which stays.
    Shape(ObjectId),
    /// The shapes that come in the same step: its outline went into them.
    New,
    /// Nothing: its maker does not make it any more.
    Nothing,
}

/// The shapes that go.
pub(in crate::document) type Copies = BTreeMap<ObjectId, Instead>;

/// A shape in a project: the group that holds it (none for the drawing), its outline and its tabs.
struct There<'a> {
    part: ObjectId,
    l: &'a LoopData,
    tabs: Vec<(OperationId, Place)>,
}

/// The shapes `ids` of a project with these shapes, groups and operations.
fn find<'a>(
    ids: &HashSet<ObjectId>,
    loops: impl Iterator<Item = &'a LoopData>,
    parts: impl Iterator<Item = &'a PartDef>,
    ops: impl Iterator<Item = &'a Operation>,
) -> HashMap<ObjectId, There<'a>> {
    let mut out = HashMap::new();
    let mut put = |part: ObjectId, l: &'a LoopData| {
        if ids.contains(&l.id) {
            let tabs = vec![];
            out.insert(l.id, There { part, l, tabs });
        }
    };
    loops.for_each(|l| put(ObjectId::NONE, l));
    let mut tabs = vec![];
    for p in parts {
        p.loops.iter().for_each(|l| put(p.id, l));
        tabs.extend(p.tabs.iter().map(|t| (t.s, t.op, t.place)));
    }
    for o in ops {
        let own = o.p.tab_pts.iter().flatten();
        tabs.extend(own.map(|t| (t.s, o.id, t.place)));
    }
    for (id, op, place) in tabs {
        if let Some(there) = out.get_mut(&id) {
            there.tabs.push((op, place));
        }
    }
    out
}

/// What the changes of one list make of its entries: none for one that goes.
struct Changed<'a, Id, T>(HashMap<Id, Option<&'a T>>);

impl<'a, Id: Copy + Eq + std::hash::Hash + 'a, T> Changed<'a, Id, T> {
    fn of(edits: impl Iterator<Item = &'a ListEdit<Id, T>>, id: impl Fn(&T) -> Id) -> Self {
        let mut out = HashMap::new();
        for e in edits {
            match e {
                ListEdit::Insert { value, .. } => out.insert(id(value), Some(value)),
                ListEdit::Replace { id, value } => out.insert(*id, Some(value)),
                ListEdit::Remove { id } => out.insert(*id, None),
                ListEdit::Move { .. } => None,
            };
        }
        Self(out)
    }

    /// `list` after them, in any order.
    fn after(self, list: &'a [T], id: impl Fn(&T) -> Id) -> impl Iterator<Item = &'a T> {
        let same = |t: &&T| !self.0.contains_key(&id(t));
        let same: Vec<&T> = list.iter().filter(same).collect();
        same.into_iter().chain(self.0.into_values().flatten())
    }
}

/// What was told of the shapes that go.
#[derive(Default)]
pub(super) struct Copied {
    gone: HashSet<ObjectId>,
    /// How many tabs of an operation went with them on the drawing (no group) or in a group, less those that came there from them.
    fewer: HashMap<(ObjectId, OperationId), isize>,
}

impl Copied {
    pub(super) fn has(&self, id: ObjectId) -> bool {
        self.gone.contains(&id)
    }

    /// How many tabs of the operation `op` other shapes in `part` lost, when there were `was` and are `now`.
    pub(super) fn lost(&self, part: ObjectId, op: OperationId, was: usize, now: usize) -> usize {
        let own = self.fewer.get(&(part, op)).copied().unwrap_or(0);
        (was as isize - now as isize - own).max(0) as usize
    }
}

/// Tells what became of the tabs and starts of the shapes that `changes` takes away for another one.
pub(super) fn tell(
    d: &ProjectData,
    changes: &[Change],
    copies: &Copies,
    told: &mut Told,
) -> Copied {
    let mut out = Copied::default();
    if copies.is_empty() {
        return out;
    }
    let stays = copies.values().filter_map(|to| match to {
        Instead::Shape(id) => Some(*id),
        _ => None,
    });
    let mut ids: HashSet<ObjectId> = copies.keys().copied().chain(stays).collect();
    let new = match copies.values().any(|to| *to == Instead::New) {
        true => new_shapes(d, changes),
        false => HashSet::new(),
    };
    ids.extend(&new);
    let before = find(&ids, d.loops.iter(), d.parts.iter(), d.ops.iter());
    let shapes = changes.iter().filter_map(|c| match c {
        Change::Shape(e) => Some(e),
        _ => None,
    });
    let parts = changes.iter().filter_map(|c| match c {
        Change::Part(e) => Some(e),
        _ => None,
    });
    let ops = changes.iter().filter_map(|c| match c {
        Change::Operation(e) => Some(&**e),
        _ => None,
    });
    let after = find(
        &ids,
        Changed::of(shapes, |l| l.id).after(&d.loops, |l| l.id),
        Changed::of(parts, |p| p.id).after(&d.parts, |p| p.id),
        Changed::of(ops, |o| o.id).after(&d.ops, |o| o.id),
    );
    let all = before.values().chain(after.values()).map(|t| t.part);
    let at = first_places(d, &all.filter(|p| *p != ObjectId::NONE).collect());
    // everything is compared where it is on the stock
    let world = |part: ObjectId, p: P| at.get(&part).map_or(p, |at| to_world(at, p));
    let local = |part: ObjectId, p: P| at.get(&part).map_or(p, |at| to_local(at, p));
    let point = |t: &There, p: &Place| Some(world(t.part, places::point_at(t.l, p)?.0));
    let near = |p: P, q: P| (p[0] - q[0]).hypot(p[1] - q[1]) <= ON_MM;
    joined(
        copies,
        [&before, &after],
        &new,
        (&point, &local),
        &mut out,
        told,
    );
    // the tabs each shape that stays had, and those that came
    let mut had: HashMap<ObjectId, Vec<(OperationId, P)>> = HashMap::new();
    for (id, to) in copies {
        let (Some(was), None) = (before.get(id), after.get(id)) else {
            continue;
        };
        let to = match to {
            Instead::Shape(to) => to,
            Instead::New => continue,
            Instead::Nothing => &ObjectId::NONE,
        };
        if to.is_none() {
            out.gone.insert(*id);
            told.taken_start |= was.l.start.is_some();
            told.taken += was.tabs.len();
            for (op, _) in &was.tabs {
                *out.fewer.entry((was.part, *op)).or_default() += 1;
            }
            continue;
        }
        let Some(stays) = after.get(to) else {
            continue;
        };
        out.gone.insert(*id);
        // where a place of the shape that goes is on the one that stays, which can have fewer points
        let on = |p: &Place| {
            let p = local(stays.part, point(was, p)?);
            point(stays, &places::nearest(stays.l, p)?)
        };
        if let Some(start) = &was.l.start {
            let now = stays.l.start.and_then(|s| point(stays, &s));
            let has = on(start).zip(now).is_some_and(|(p, q)| near(p, q));
            told.duplicate |= !has;
        }
        let had = had.entry(*to).or_insert_with(|| {
            let own = before.get(to).into_iter();
            let own = own.flat_map(|t| t.tabs.iter().map(move |(op, p)| (t, op, p)));
            own.filter_map(|(t, op, p)| Some((*op, point(t, p)?)))
                .collect()
        });
        let now: Vec<(OperationId, P)> = (stays.tabs.iter())
            .filter_map(|(op, p)| Some((*op, point(stays, p)?)))
            .collect();
        for (op, place) in &was.tabs {
            *out.fewer.entry((was.part, *op)).or_default() += 1;
            let has = |of: &[(OperationId, P)], p| of.iter().any(|t| t.0 == *op && near(t.1, p));
            match on(place).filter(|p| has(&now, *p)) {
                None => told.gone += 1,
                Some(p) if has(had, p) => told.merged += 1,
                Some(p) => {
                    had.push((*op, p));
                    *out.fewer.entry((stays.part, *op)).or_default() -= 1;
                }
            }
        }
    }
    out
}

/// The shapes that `changes` adds, on the drawing and in groups.
fn new_shapes(d: &ProjectData, changes: &[Change]) -> HashSet<ObjectId> {
    let mut out = HashSet::new();
    for c in changes {
        match c {
            Change::Shape(ListEdit::Insert { value, .. }) => out.extend([value.id]),
            Change::Part(ListEdit::Insert { value, .. } | ListEdit::Replace { value, .. }) => {
                out.extend(value.loops.iter().map(|l| l.id));
            }
            _ => {}
        }
    }
    let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
    let had: HashSet<ObjectId> = all.map(|l| l.id).collect();
    out.retain(|id| !had.contains(id));
    out
}

/// Tells of the shapes that went into the shapes `new`: what is not on one of these went with its part of the outline.
fn joined(
    copies: &Copies,
    [before, after]: [&HashMap<ObjectId, There>; 2],
    new: &HashSet<ObjectId>,
    (point, local): (
        &impl Fn(&There, &Place) -> Option<P>,
        &impl Fn(ObjectId, P) -> P,
    ),
    out: &mut Copied,
    told: &mut Told,
) {
    let far = |p: P, q: P| (p[0] - q[0]).hypot(p[1] - q[1]);
    let made = || after.iter().filter(|(id, _)| new.contains(id)).map(|a| a.1);
    // the tabs that came, each for one that was there
    let mut came: Vec<(OperationId, P, bool)> = vec![];
    for a in made() {
        for (op, p) in &a.tabs {
            *out.fewer.entry((a.part, *op)).or_default() -= 1;
            came.extend(point(a, p).map(|p| (*op, p, false)));
        }
    }
    let starts: Vec<P> = made().filter_map(|a| point(a, &a.l.start?)).collect();
    for id in copies.iter().filter(|c| *c.1 == Instead::New).map(|c| c.0) {
        let (Some(was), None) = (before.get(id), after.get(id)) else {
            continue;
        };
        out.gone.insert(*id);
        if let Some(p) = was.l.start.as_ref().and_then(|s| point(was, s)) {
            let other = |a: &There| {
                a.l.start.is_some()
                    && places::nearest(a.l, local(a.part, p))
                        .and_then(|q| point(a, &q))
                        .is_some_and(|q| far(p, q) <= REACH_MM)
            };
            match starts.iter().any(|q| far(p, *q) <= REACH_MM) {
                true => {}
                false if made().any(other) => told.one_start = true,
                false => told.start = Some(false),
            }
        }
        for (op, place) in &was.tabs {
            *out.fewer.entry((was.part, *op)).or_default() += 1;
            let Some(p) = point(was, place) else { continue };
            let here = came.iter_mut().filter(|t| t.0 == *op);
            let here = here.map(|t| (far(p, t.1), t)).filter(|t| t.0 <= REACH_MM);
            let nearest =
                here.min_by(|a, b| (a.1 .2, a.0).partial_cmp(&(b.1 .2, b.0)).unwrap_or(Equal));
            match nearest {
                None => told.gone += 1,
                Some((_, t)) if t.2 => told.merged += 1,
                Some((_, t)) => t.2 = true,
            }
        }
    }
}
