//! Keeps the cutting order through a change of the groups: a command changes the project, and [`keep`] then puts every shape that
//! was there back in its place, in as short a key as says so.
//!
//! A shape is found again by its id when it is placed once, and else by the instances it is placed through that are there before
//! and after. What is new comes last. A place the key cannot name (one shape of a linked copy, between others) stays with the
//! rest of its copy: whoever may not change the order compares what is cut (`parts::same_cut`).
use super::{slots, tidy, Order, Slot, COPIES};
use crate::ids::ObjectId;
use crate::model::{LoopData, PartInstance, ProjectData};
use crate::nesting::Defs;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// A live-array cell as the cutting order has it: the array's index, the row and the column.
pub(crate) type Cell = (usize, u32, u32);

/// What a shape or group was in the project before.
#[derive(Clone, Debug)]
pub(crate) struct Origin {
    /// Its id there.
    pub id: ObjectId,
    /// The live-array cell it was made of.
    pub cell: Option<Cell>,
    /// The instances it came out of, innermost first: with them gone, nothing else tells the shapes of linked copies apart.
    pub out_of: Vec<ObjectId>,
}

impl Origin {
    pub fn of(id: ObjectId) -> Self {
        Self {
            id,
            cell: None,
            out_of: vec![],
        }
    }
}

/// What stands for something else than its id says, or came out of an instance.
pub(crate) type Was = HashMap<ObjectId, Origin>;

/// What a slot is told by: the shape, the instances it is placed through (innermost first) and the cell.
type Known = (ObjectId, Vec<ObjectId>, Option<Cell>);

/// A place in the order as it was: whether it came after the live-array copies, and how manieth it was.
type Rank = (bool, usize);

pub(super) fn path(order: &Order, at: Option<usize>) -> Vec<ObjectId> {
    at.map_or_else(Vec::new, |at| super::age(&order.places, at))
}

/// Gives the shapes of `after` the cutting order they had in `before`, in the list of loose shapes and in the key. `was` says which
/// ids are new and for what. `flat` is the index of a live array of `before` whose copies are things of their own in `after`.
pub(crate) fn keep(before: &ProjectData, after: &mut ProjectData, was: &Was, flat: Option<usize>) {
    let old = crate::ids::all_ids(before);
    let there: HashSet<ObjectId> = (crate::ids::all_ids(after).into_iter())
        .map(|id| was.get(&id).map_or(id, |w| w.id))
        .chain(was.values().flat_map(|w| w.out_of.iter().copied()))
        .filter(|id| old.contains(id))
        .collect();
    let mut by_id: HashMap<(ObjectId, Option<Cell>), Vec<Rank>> = HashMap::new();
    let mut by_path: HashMap<Known, Rank> = HashMap::new();
    {
        let defs = Defs::new(before);
        let order = Order::new(before, &defs, &before.cut_order);
        let slots = with_cells(before, slots(before, &defs), &order, flat);
        for (n, i) in order.sorted(&slots).into_iter().enumerate() {
            let s = &slots[i];
            let rank = (order.rank(s).0 == 2, n);
            by_id.entry((s.shape, s.cell)).or_default().push(rank);
            let mut path = path(&order, s.place);
            path.retain(|id| there.contains(id));
            by_path.entry((s.shape, path, s.cell)).or_insert(rank);
        }
    }
    // the slots of `after` without array copies, and where each was
    let find = |s: &Slot, path: Vec<ObjectId>| -> Rank {
        let mut cell = None;
        let mut then = |id: ObjectId| {
            let w = was.get(&id).cloned().unwrap_or(Origin::of(id));
            cell = cell.or(w.cell);
            (w.id, w.out_of)
        };
        let (shape, out_of) = then(s.shape);
        let mut known = out_of;
        for id in path {
            let (id, out_of) = then(id);
            known.push(id);
            known.extend(out_of);
        }
        known.retain(|id| there.contains(id));
        let path = known;
        match by_id.get(&(shape, cell)).map(Vec::as_slice) {
            Some([one]) => Some(*one),
            Some(_) => by_path.get(&(shape, path, cell)).copied(),
            None => None,
        }
        .unwrap_or((true, usize::MAX))
    };
    let none = [];
    let ranks: HashMap<ObjectId, usize> = (after.loops.iter().enumerate())
        .map(|(index, l)| {
            let s = Slot {
                shape: l.id,
                place: None,
                index,
                cell: None,
            };
            (l.id, find(&s, vec![]).1)
        })
        .collect();
    after.loops.sort_by_key(|l| ranks.get(&l.id).copied());
    let key = {
        let defs = Defs::new(after);
        let order = Order::new(after, &defs, &none);
        let mut now: Vec<(Rank, Slot)> = (slots(after, &defs).into_iter())
            .filter(|s| s.cell.is_none())
            .map(|s| match s.place {
                // the list of loose shapes has the order already
                None => ((false, ranks.get(&s.shape).copied().unwrap_or(0)), s),
                Some(_) => (find(&s, path(&order, s.place)), s),
            })
            .collect();
        if after.arrays.is_empty() {
            // without copies between them there is no difference
            now.iter_mut().for_each(|(rank, _)| rank.0 = false);
        }
        now.sort_by_key(|(rank, _)| *rank);
        written(after, &order, &now).0
    };
    after.cut_order = key;
    tidy(after);
}

/// Where a shape comes in the order that [`keep_edited`] writes: its [`Rank`], then before (-1), at or after the shape that was there,
/// in the order of the editor.
type Near = (Rank, i8, usize);

/// The instances a shape is placed through, innermost first.
type Path = Vec<ObjectId>;

/// The shapes of a drawing without its live-array copies, in cutting order, each with the instances it is placed through.
fn sequence(d: &ProjectData) -> Vec<(ObjectId, Path)> {
    let defs = Defs::new(d);
    let order = Order::new(d, &defs, &d.cut_order);
    let slots = slots(d, &defs);
    (order.sorted(&slots).into_iter())
        .map(|i| &slots[i])
        .filter(|s| s.cell.is_none())
        .map(|s| (s.shape, path(&order, s.place)))
        .collect()
}

/// Whether the group editor's drawing `sub`, opened as `opened`, has groups and other shapes in them, or another order. Without groups
/// that counts when the project has a key (`keyed`): it can name shapes that have other ids now, as those of a group made there and
/// broken up again do.
pub(crate) fn regrouped(opened: &ProjectData, sub: &ProjectData, keyed: bool) -> bool {
    let grouped = !(opened.instances.is_empty() && sub.instances.is_empty());
    (grouped || keyed) && sequence(opened) != sequence(sub)
}

/// Finds the shapes that got another id in the editor, as those of a group that was unlinked do: one of `now` in `sub` that has no
/// place in `was` of `opened` yet gets that of the first shape left over there with the same outline on the stock.
fn same_outlines(
    opened: &ProjectData,
    was: &[(ObjectId, Path)],
    sub: &ProjectData,
    now: &[(ObjectId, Path)],
    from: &mut [Option<usize>],
) {
    let taken: HashSet<usize> = from.iter().flatten().copied().collect();
    if taken.len() == was.len() || from.iter().all(Option::is_some) {
        return;
    }
    let (old, new) = (outlines(opened), outlines(sub));
    let mut left: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in (0..was.len()).filter(|k| !taken.contains(k)) {
        if let Some((points, _)) = old.get(&was[k]) {
            left.entry(*points).or_default().push(k);
        }
    }
    // of shapes on top of each other the one with the same id
    for by_id in [true, false] {
        for (s, from) in now.iter().zip(from.iter_mut()) {
            let (None, Some((points, b))) = (&from, new.get(s)) else {
                continue;
            };
            let same = |k: &usize| {
                let other = old.get(&was[*k]).map(|(_, o)| o);
                (!by_id || was[*k].0 == s.0)
                    && other.is_some_and(|o| o.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.002))
            };
            let Some(left) = left.get_mut(points) else {
                continue;
            };
            *from = left.iter().position(same).map(|n| left.remove(n));
        }
    }
}

/// The shapes of `opened` and those of `sub` in cutting order, and for each of these its place among the first when it was there.
#[allow(clippy::type_complexity)] // three lists that belong together
fn matched(
    opened: &ProjectData,
    sub: &ProjectData,
) -> (
    Vec<(ObjectId, Path)>,
    Vec<(ObjectId, Path)>,
    Vec<Option<usize>>,
) {
    let (was, now) = (sequence(opened), sequence(sub));
    // a shape that went into or out of a group in the editor is the one with its id, when there is no doubt
    let once = |all: &[(ObjectId, Path)]| {
        let mut n: HashMap<ObjectId, (usize, usize)> = HashMap::new();
        for (k, (id, _)) in all.iter().enumerate() {
            n.entry(*id).or_insert((0, k)).0 += 1;
        }
        n
    };
    let (was_once, now_once) = (once(&was), once(&now));
    let at: HashMap<&(ObjectId, Path), usize> =
        was.iter().enumerate().map(|(k, s)| (s, k)).collect();
    // one that is where it was goes before one that has its id: a copy made there can be left with the ids, when the group it was made
    // from is unlinked and gets others
    let mut from: Vec<Option<usize>> = now.iter().map(|s| at.get(s).copied()).collect();
    same_outlines(opened, &was, sub, &now, &mut from);
    let mut taken: HashSet<usize> = from.iter().flatten().copied().collect();
    for (s, from) in now.iter().zip(&mut from).filter(|(_, f)| f.is_none()) {
        let one = |n: &HashMap<ObjectId, (usize, usize)>| {
            n.get(&s.0).filter(|(n, _)| *n == 1).map(|(_, k)| *k)
        };
        let known = one(&now_once).and_then(|_| one(&was_once));
        *from = known.filter(|k| taken.insert(*k));
    }
    (was, now, from)
}

/// How many points each shape of a drawing has and the box around it on the stock (mm), by the instances it is placed through.
fn outlines(d: &ProjectData) -> HashMap<(ObjectId, Path), (usize, [f64; 4])> {
    let defs = Defs::new(d);
    let order = Order::new(d, &defs, &d.cut_order);
    let outline = |l: &LoopData| Some((l.pts.len(), crate::shapes::bbox(l)?));
    let mut out: HashMap<_, _> = (d.loops.iter())
        .filter_map(|l| Some(((l.id, vec![]), outline(l)?)))
        .collect();
    let levels = d.instances.iter().flat_map(|i| defs.levels(i));
    for (at, level) in levels.enumerate() {
        let path = path(&order, Some(at));
        for l in &level.part.loops {
            let placed = crate::parts::shape_world(&level.place, l);
            if let Some(o) = outline(&placed) {
                out.insert((l.id, path.clone()), o);
            }
        }
    }
    out
}

/// Gives the shapes of `after`, which is `before` with the definition `part` as the editor left it (`sub`, opened as `opened`), the
/// cutting order they had. Each placement of the definition is cut in the order of the editor, in the places its shapes had. What is
/// new in it follows the shape before it there. A name in the key means the oldest place that has it, so a group that came out of a
/// linked copy may have to be older than its twin in another one: the two change ids then. When both would need their own places in
/// between, the new one becomes a group of its own, with new ids: nothing else can say the order. False when that does not help either:
/// the person is told then ([`super::changed`]).
#[must_use]
pub(crate) fn keep_edited(
    before: &ProjectData,
    after: &mut ProjectData,
    part: ObjectId,
    opened: &ProjectData,
    sub: &ProjectData,
) -> bool {
    if keep_edited_as(before, after, part, opened, sub, &[]) {
        return true;
    }
    let made = placements(opened);
    let there = placements(after);
    let new = placements(sub).into_iter().filter(|i| !made.contains(i));
    let twins: Vec<(ObjectId, ObjectId)> = new
        .filter_map(|(id, part)| {
            let twin = |(i, p): &&(ObjectId, ObjectId)| *p == part && *i < id;
            Some((id, there.iter().filter(twin).min()?.0))
        })
        .collect();
    let one = twins.iter().map(std::slice::from_ref);
    for swap in std::iter::once(&twins[..]).chain(one) {
        let (mut other, mut sub) = (after.clone(), sub.clone());
        for d in [&mut other, &mut sub] {
            exchange(d, swap);
        }
        if keep_edited_as(before, &mut other, part, opened, &sub, swap) {
            *after = other;
            return true;
        }
    }
    let (mut other, mut sub) = (after.clone(), sub.clone());
    for (id, _) in twins {
        unlink(&mut other, &mut sub, id);
    }
    let kept = keep_edited_as(before, &mut other, part, opened, &sub, &[]);
    if kept {
        *after = other;
    }
    kept
}

/// Whether the outlines that `before` and `after` both cut are cut in the same order. Shapes have other ids after some edits, but the
/// ones that stay are where they were.
pub(crate) fn same_order(before: &ProjectData, after: &ProjectData) -> bool {
    let (a, b) = (
        crate::expand::cutting(before),
        crate::expand::cutting(after),
    );
    let count = |d: &ProjectData| {
        let mut n: HashMap<Vec<i64>, usize> = HashMap::new();
        for l in &d.loops {
            *n.entry(l.pts.clone()).or_default() += 1;
        }
        n
    };
    let (was, now) = (count(&a), count(&b));
    // of shapes on top of each other nobody can say which one went
    let common = |d: &ProjectData| -> Vec<Vec<i64>> {
        let all = d.loops.iter().map(|l| &l.pts);
        all.filter(|p| was.get(*p) == now.get(*p))
            .cloned()
            .collect()
    };
    common(&a) == common(&b)
}

/// Gives the placed group `id` of the project `d`, which is in the editor's drawing `sub` too, a definition of its own in both.
fn unlink(d: &mut ProjectData, sub: &mut ProjectData, id: ObjectId) {
    let Some(&(_, part)) = placements(d).iter().find(|(i, _)| *i == id) else {
        return;
    };
    let held = crate::nesting::reachable_from(d, [part]);
    let opened = sub.clone();
    let (of, was) = crate::parts::regroup::copy_definitions(d, &held);
    let made = d.parts.iter().filter(|p| of.values().any(|c| *c == p.id));
    sub.parts.extend(made.cloned());
    for d in [d, &mut *sub] {
        let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
        for i in d.instances.iter_mut().chain(nested).filter(|i| i.id == id) {
            i.part = of.get(&part).copied().unwrap_or(part);
        }
    }
    let was = was.into_iter().map(|(id, of)| (id, Origin::of(of)));
    keep(&opened, sub, &was.collect(), None);
}

/// Every placed group with its definition, those in groups too.
fn placements(d: &ProjectData) -> Vec<(ObjectId, ObjectId)> {
    let nested = d.parts.iter().flat_map(|p| &p.children);
    (d.instances.iter().chain(nested))
        .map(|i| (i.id, i.part))
        .collect()
}

/// Gives the two placed groups of each pair the id of the other.
fn exchange(d: &mut ProjectData, pairs: &[(ObjectId, ObjectId)]) {
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in d.instances.iter_mut().chain(nested) {
        for &(a, b) in pairs {
            if i.id == a {
                i.id = b;
            } else if i.id == b {
                i.id = a;
            }
        }
    }
}

/// [`keep_edited`] with the ids as they are, those of `swapped` exchanged. False when the key cannot say the order.
fn keep_edited_as(
    before: &ProjectData,
    after: &mut ProjectData,
    part: ObjectId,
    opened: &ProjectData,
    sub: &ProjectData,
    swapped: &[(ObjectId, ObjectId)],
) -> bool {
    let nested = before.parts.iter().flat_map(|p| &p.children);
    let placing: HashSet<ObjectId> = (before.instances.iter().chain(nested))
        .filter(|i| i.part == part)
        .map(|i| i.id)
        .collect();
    let (was, now, from) = matched(opened, sub);
    // what each shape was called before, also for the copies outside the opened group of a definition that the editor changed
    let mut named: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut name = |was: &[(ObjectId, Path)], now: &[(ObjectId, Path)], from: &[Option<usize>]| {
        let known = |(s, from): (&(ObjectId, Path), &Option<usize>)| Some((s.0, was[(*from)?].0));
        for (now, was) in now.iter().zip(from).filter_map(known) {
            named.entry(now).or_insert(was);
        }
    };
    name(&was, &now, &from);
    for part in crate::nesting::outside(sub) {
        let of = |d: &ProjectData| ProjectData {
            loops: vec![],
            instances: vec![PartInstance {
                part,
                ..PartInstance::default()
            }],
            cut_order: vec![],
            ..d.clone()
        };
        let (opened, sub) = (of(opened), of(sub));
        if opened.parts != sub.parts {
            let (was, now, from) = matched(&opened, &sub);
            name(&was, &now, &from);
        }
    }
    // in the editor: how many of the shapes that were there come first, whether it is one of them, and its place
    let mut edited: HashMap<&(ObjectId, Path), (usize, bool, usize)> = HashMap::new();
    let mut stay: Vec<usize> = vec![];
    for ((n, s), from) in now.iter().enumerate().zip(from) {
        edited.insert(s, (stay.len(), from.is_some(), n));
        stay.extend(from);
    }
    // the places are those of the shapes that stay, in the order the editor opened them
    stay.sort_unstable();
    // before: where each shape was, and for each placement of the definition where those that stay were
    let mut ranks: HashMap<(ObjectId, Path), Rank> = HashMap::new();
    // outside the definition a shape is told by the instances around it that are there before and after: one in a linked copy of a
    // group that was regrouped in the editor is regrouped too
    let (then, there) = (crate::ids::all_ids(before), crate::ids::all_ids(after));
    let both = |mut path: Path| {
        path.retain(|id| then.contains(id) && there.contains(id));
        path
    };
    let mut inner: HashMap<Path, HashMap<(ObjectId, Path), Rank>> = HashMap::new();
    let mut first: HashMap<Path, Rank> = HashMap::new();
    let split = |path: &[ObjectId]| path.iter().position(|id| placing.contains(id));
    {
        let defs = Defs::new(before);
        let order = Order::new(before, &defs, &before.cut_order);
        let slots = slots(before, &defs);
        for (n, i) in order.sorted(&slots).into_iter().enumerate() {
            let s = &slots[i];
            if s.cell.is_some() {
                continue;
            }
            let rank = (order.rank(s).0 == 2 && !before.arrays.is_empty(), n);
            let path = path(&order, s.place);
            match split(&path) {
                Some(at) => {
                    let around = path[at..].to_vec();
                    first.entry(around.clone()).or_insert(rank);
                    let own = inner.entry(around).or_default();
                    own.entry((s.shape, path[..at].to_vec())).or_insert(rank);
                }
                None => drop(ranks.entry((s.shape, both(path))).or_insert(rank)),
            }
        }
    }
    let last = (!before.arrays.is_empty(), usize::MAX);
    let places: HashMap<Path, Vec<Rank>> = (inner.into_iter())
        .map(|(around, own)| {
            let rank = |k: &usize| own.get(&was[*k]).copied().unwrap_or(last);
            (around, stay.iter().map(rank).collect())
        })
        .collect();
    let near = |shape: ObjectId, path: Path| -> Near {
        let Some(at) = split(&path) else {
            let shape = named.get(&shape).copied().unwrap_or(shape);
            let was = |id| {
                let pair = swapped.iter().find(|(a, b)| id == *a || id == *b);
                pair.map_or(id, |&(a, b)| if id == a { b } else { a })
            };
            let path = both(path.into_iter().map(was).collect());
            let rank = ranks.get(&(shape, path)).copied();
            return (rank.unwrap_or(last), 0, 0);
        };
        let around = &path[at..];
        let Some(&(nth, was, n)) = edited.get(&(shape, path[..at].to_vec())) else {
            return (last, 0, 0);
        };
        let there = places.get(around).map_or(&[][..], Vec::as_slice);
        match (was, nth.checked_sub(1)) {
            (true, _) => (there.get(nth).copied().unwrap_or(last), 0, 0),
            (false, Some(before)) => (there.get(before).copied().unwrap_or(last), 1, n),
            (false, None) => {
                let first = there.first().or(first.get(around));
                (first.copied().unwrap_or(last), -1, n)
            }
        }
    };
    let none = [];
    let (key, kept) = {
        let defs = Defs::new(after);
        let order = Order::new(after, &defs, &none);
        let mut now: Vec<(Near, Slot)> = (slots(after, &defs).into_iter())
            .filter(|s| s.cell.is_none())
            .map(|s| (near(s.shape, path(&order, s.place)), s))
            .collect();
        now.sort_by_key(|(near, _)| *near);
        let now: Vec<(Rank, Slot)> = now.into_iter().map(|(n, s)| (n.0, s)).collect();
        written(after, &order, &now)
    };
    after.cut_order = key;
    tidy(after);
    kept
}

/// A shape in the cutting order: its id and the instances it is placed through (none for a loose one), and whether it is cut after the
/// live-array copies.
type Cut = ((ObjectId, Vec<ObjectId>), bool);

/// The cutting order of `d` without array copies. The shapes `single` are in one place only, and told by their id.
fn cuts(d: &ProjectData, key: &[ObjectId], single: &HashSet<ObjectId>) -> Vec<Cut> {
    let defs = Defs::new(d);
    let order = Order::new(d, &defs, key);
    let mut slots = slots(d, &defs);
    slots.retain(|s| s.cell.is_none());
    (order.sorted(&slots).into_iter())
        .map(|i| {
            let s = &slots[i];
            let path = match single.contains(&s.shape) {
                true => vec![],
                false => path(&order, s.place),
            };
            (
                (s.shape, path),
                order.rank(s).0 == 2 && !d.arrays.is_empty(),
            )
        })
        .collect()
}

/// Gives the shapes of `out` the cutting order of `after`: the project a tool left when the shapes of some groups were loose, as in
/// `lifted`, before it ran. `out` is `after` with those shapes back in their groups, and `before` is `lifted` with them there. What a
/// live array makes the loose shapes cut before is cut where it was, with what is new after the shape before it.
pub(crate) fn keep_lowered(
    before: &ProjectData,
    lifted: &ProjectData,
    after: &ProjectData,
    out: &mut ProjectData,
) {
    let single: HashSet<ObjectId> = (lifted.loops.iter().chain(&after.loops))
        .map(|l| l.id)
        .collect();
    let was = cuts(before, &before.cut_order, &single);
    let mut want = cuts(after, &after.cut_order, &single);
    if was != cuts(lifted, &lifted.cut_order, &single) {
        let mut follows: HashMap<Option<ObjectId>, Vec<ObjectId>> = HashMap::new();
        let old: HashSet<&(ObjectId, Vec<ObjectId>)> = was.iter().map(|(k, _)| k).collect();
        let mut last = None;
        for (k, _) in &want {
            match old.contains(k) {
                true => last = Some(k.0),
                false => follows.entry(last).or_default().push(k.0),
            }
        }
        let there: HashSet<&(ObjectId, Vec<ObjectId>)> = want.iter().map(|(k, _)| k).collect();
        let mut merged: Vec<Cut> = vec![];
        let mut new = |merged: &mut Vec<Cut>, after: Option<ObjectId>, late: bool| {
            let ids = follows.remove(&after).unwrap_or_default();
            merged.extend(ids.into_iter().map(|id| ((id, vec![]), late)));
        };
        new(&mut merged, None, false);
        for (k, late) in &was {
            if there.contains(k) {
                merged.push((k.clone(), *late));
            }
            new(&mut merged, Some(k.0), *late);
        }
        want = merged;
    }
    out.cut_order.clone_from(&before.cut_order);
    tidy(out);
    if cuts(out, &out.cut_order, &single) == want {
        return;
    }
    let ranks: HashMap<&(ObjectId, Vec<ObjectId>), Rank> = (want.iter().enumerate())
        .map(|(n, (k, late))| (k, (*late, n)))
        .collect();
    let none = [];
    let key = {
        let defs = Defs::new(out);
        let order = Order::new(out, &defs, &none);
        let rank = |s: &Slot| {
            let path = match single.contains(&s.shape) {
                true => vec![],
                false => path(&order, s.place),
            };
            let last = (!out.arrays.is_empty(), usize::MAX);
            ranks.get(&(s.shape, path)).copied().unwrap_or(last)
        };
        let mut now: Vec<(Rank, Slot)> = (slots(out, &defs).into_iter())
            .filter(|s| s.cell.is_none())
            .map(|s| (rank(&s), s))
            .collect();
        now.sort_by_key(|(rank, _)| *rank);
        // when no key gives this order, the step tells the person (`in_order`)
        written(out, &order, &now).0
    };
    out.cut_order = key;
    tidy(out);
}

/// Where each shape comes in the cutting order: by its id and the instance it is directly in, and by its id alone (none for the
/// instance), which is the first of its places.
pub(crate) fn ranks(d: &ProjectData) -> HashMap<(ObjectId, Option<ObjectId>), usize> {
    let defs = Defs::new(d);
    let slots = slots(d, &defs);
    let mut out = HashMap::new();
    let order = Order::new(d, &defs, &d.cut_order);
    for (n, i) in order.sorted(&slots).into_iter().enumerate() {
        let s = &slots[i];
        out.entry((s.shape, None)).or_insert(n);
        if let Some(at) = s.place {
            out.entry((s.shape, Some(order.places[at].id))).or_insert(n);
        }
    }
    out
}

/// `slots` of `d`, with every copy of array number `flat` instead of the few that are enough to compare orders.
fn with_cells(d: &ProjectData, slots: Vec<Slot>, order: &Order, flat: Option<usize>) -> Vec<Slot> {
    let mut out: Vec<Slot> = (slots.into_iter()).filter(|s| s.cell.is_none()).collect();
    let Some((a, g)) = flat.and_then(|a| Some((a, d.arrays.get(a)?))) else {
        return out;
    };
    let tops: HashSet<ObjectId> = (d.instances.iter().filter(|i| i.arr == Some(g.id)))
        .map(|i| i.id)
        .collect();
    let originals: Vec<Slot> = (out.iter())
        .filter(|s| match s.place {
            None => d.loops[s.index].arr == Some(g.id),
            Some(at) => {
                (super::age(&order.places, at).last()).is_some_and(|top| tops.contains(top))
            }
        })
        .copied()
        .collect();
    // the size of the cells says nothing about their order
    for cell in crate::arrays::cells(g, [0.0; 4]) {
        out.extend(originals.iter().map(|s| Slot {
            cell: Some((a, cell.row, cell.col)),
            ..*s
        }));
    }
    out
}

/// Whether `key` puts the slots of `d` in the order `now` has them, and the live-array copies behind what they follow: those of the
/// loose shapes and of what comes before the copies, then what comes after them, and its copies.
fn gives(d: &ProjectData, key: &[ObjectId], now: &[(Rank, Slot)]) -> bool {
    let nth: HashMap<(Option<usize>, usize), (bool, usize)> = (now.iter().enumerate())
        .map(|(n, (rank, s))| ((s.place, s.index), (rank.0, n)))
        .collect();
    let defs = Defs::new(d);
    let slots = slots(d, &defs);
    let mut want: Vec<usize> = (0..slots.len()).collect();
    want.sort_by_key(|&i| {
        let s = &slots[i];
        let (late, n) = nth.get(&(s.place, s.index)).copied().unwrap_or_default();
        (late, s.cell.is_some(), s.cell, n)
    });
    Order::new(d, &defs, key).sorted(&slots) == want
}

/// The shortest key found that puts the slots of `d` in the order `now` has them, and whether it does: no key can cut other shapes
/// between those of a linked copy. `order` is that of `d` without a key.
pub(super) fn written(
    d: &ProjectData,
    order: &Order,
    now: &[(Rank, Slot)],
) -> (Vec<ObjectId>, bool) {
    let [short, full] = keys(order, now);
    if short != full && gives(d, &short, now) {
        return (short, true);
    }
    let kept = gives(d, &full, now);
    (full, kept)
}

/// The key that names every group where `now` has it, and before it the same without the names at the end that the default order may
/// make up for. It does not when live-array copies are cut before the groups that are not named.
fn keys(order: &Order, now: &[(Rank, Slot)]) -> [Vec<ObjectId>; 2] {
    let places = &order.places;
    // the slots of each place with those nested in it: a run of the default order
    let mut own: Vec<Option<Range<usize>>> = vec![None; places.len()];
    let mut placed: Vec<(usize, usize)> = (now.iter())
        .filter_map(|(_, s)| Some((s.place?, s.index)))
        .collect();
    placed.sort_unstable();
    let nth: HashMap<(usize, usize), usize> = (placed.iter().enumerate())
        .map(|(n, &at)| (at, n))
        .collect();
    for (n, &(place, _)) in placed.iter().enumerate() {
        let mut at = Some(place);
        while let Some(p) = at {
            let run = own[p].get_or_insert(n..n + 1);
            run.end = n + 1;
            at = places[p].parent;
        }
    }
    // what a name means: the oldest place that has it
    let mut oldest: HashMap<ObjectId, usize> = HashMap::new();
    let mut name = |id: ObjectId, at: usize| {
        let was = oldest.entry(id).or_insert(at);
        if *was != at && super::age(places, at) < super::age(places, *was) {
            *was = at;
        }
    };
    for (at, p) in places.iter().enumerate() {
        name(p.id, at);
    }
    for (_, s) in now {
        if let Some(at) = s.place {
            name(s.shape, at);
        }
    }
    let means = |id: ObjectId, at: usize| oldest.get(&id) == Some(&at);
    let first_of = order.oldest_places();

    // the names before and after the copies; with each whole top-level instance its place
    let mut names: [Vec<(ObjectId, Option<usize>)>; 2] = Default::default();
    let mut mark = None;
    let mut said: HashSet<ObjectId> = HashSet::new();
    let mut k = 0;
    // where the names after the last loose shape begin
    let mut tail = 0;
    while let Some((rank, s)) = now.get(k) {
        k += 1;
        let Some(place) = s.place else {
            mark = Some(s.shape);
            tail = names[0].len();
            continue;
        };
        if !rank.0 {
            if let Some(mark) = mark.take() {
                names[0].push((mark, None));
                tail = names[0].len();
            }
        }
        let first = nth.get(&(place, s.index)).copied().unwrap_or(0);
        // the largest group that comes whole and in its usual order from here
        let whole = |p: usize| {
            let run = own[p].clone()?;
            let next = now.get(k - 1..k - 1 + run.len())?;
            // another placement of a definition is cut in the order of the oldest one
            let copy = first_of.get(&places[p].part) != Some(&p);
            let same = |(n, (r, s)): (usize, &(Rank, Slot))| {
                let nth = s.place.and_then(|at| nth.get(&(at, s.index)));
                r.0 == rank.0
                    && nth.is_some_and(|k| {
                        if copy {
                            run.contains(k)
                        } else {
                            *k == first + n
                        }
                    })
            };
            (means(places[p].id, p)
                && (copy || run.start == first)
                && next.iter().enumerate().all(same))
            .then_some(run.len())
        };
        let around = std::iter::successors(Some(place), |&p| places[p].parent);
        let mut best = None;
        let mut near = None;
        for p in around {
            if let Some(n) = whole(p) {
                best = Some((p, n));
            }
            near = near.or_else(|| means(places[p].id, p).then_some(p));
        }
        let (id, top) = match (best, near) {
            (Some((p, n)), _) => {
                k += n - 1;
                (places[p].id, places[p].parent.is_none().then_some(p))
            }
            (None, _) if means(s.shape, place) => (s.shape, None),
            (None, Some(p)) => (places[p].id, None),
            (None, None) => continue,
        };
        if said.insert(id) {
            names[usize::from(rank.0)].push((id, top));
        }
    }
    let [mut early, mut late] = names;
    let full = joined(&early, &late);
    // instances at the end, in the order of their list, come there without a name
    let unnamed = |names: &mut Vec<(ObjectId, Option<usize>)>, from: usize| {
        let mut next = usize::MAX;
        while names.len() > from {
            match names.last() {
                Some((_, Some(at))) if *at < next => next = *at,
                _ => break,
            }
            names.pop();
        }
    };
    unnamed(&mut late, 0);
    if now.iter().all(|(rank, _)| !rank.0) && late.is_empty() {
        unnamed(&mut early, tail);
        // the mark they followed marks nothing now
        if early.len() == tail && tail > 0 && early[tail - 1].1.is_none() {
            let loose = |id| now.iter().any(|(_, s)| s.place.is_none() && s.shape == id);
            if loose(early[tail - 1].0) {
                early.pop();
            }
        }
    }
    [joined(&early, &late), full]
}

/// The key of the names before and after the live-array copies.
fn joined(
    early: &[(ObjectId, Option<usize>)],
    late: &[(ObjectId, Option<usize>)],
) -> Vec<ObjectId> {
    let ids = |names: &[(ObjectId, Option<usize>)]| -> Vec<ObjectId> {
        names.iter().map(|(id, _)| *id).collect()
    };
    let mut key = ids(early);
    if !late.is_empty() {
        key.push(COPIES);
        key.extend(ids(late));
    }
    key
}
