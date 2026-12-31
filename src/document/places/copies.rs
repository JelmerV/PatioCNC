//! What became of the tabs and starts of the shapes a tool takes away for another one: those it joined to another and those drawn twice.
//! The tool says which one each went for ([`crate::tools::Removed`]), and what that one does not have now is told. So is what goes with
//! an outline that its maker does not make any more: a plate, a letter. What goes with a shape that is only deleted is not.
use super::{Told, ON_MM};
use crate::document::edit::{Change, ListEdit};
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, Operation, PartDef, Place, ProjectData};
use crate::parts::{regroup::first_places, to_local, to_world};
use crate::shapes::places;
use std::collections::{BTreeMap, HashMap, HashSet};

type P = [f64; 2];

/// The shapes that go, each with the one that stays: none for one its maker does not make any more.
pub(in crate::document) type Copies = BTreeMap<ObjectId, ObjectId>;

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
    let ids = copies.iter().flat_map(|(id, to)| [*id, *to]).collect();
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
    // the tabs each shape that stays had, and those that came
    let mut had: HashMap<ObjectId, Vec<(OperationId, P)>> = HashMap::new();
    for (id, to) in copies {
        let (Some(was), None) = (before.get(id), after.get(id)) else {
            continue;
        };
        if to.is_none() {
            out.gone.insert(*id);
            told.start = told.start.or(was.l.start.map(|_| false));
            told.gone += was.tabs.len();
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
