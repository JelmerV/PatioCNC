//! Keeps the cutting order through a change of the groups: a command changes the project, and [`keep`] then puts every shape that
//! was there back in its place, in as short a key as says so.
//!
//! A shape is found again by its id when it is placed once, and else by the instances it is placed through that are there before
//! and after. What is new comes last. A place the key cannot name (one shape of a linked copy, between others) stays with the
//! rest of its copy: whoever may not change the order compares what is cut (`parts::same_cut`).
use super::{slots, tidy, Order, Slot, COPIES};
use crate::ids::ObjectId;
use crate::model::{PartInstance, ProjectData};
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

/// Gives the shapes of `after`, which is `before` with the definition `part` as the editor left it (`sub`), the cutting order they had.
/// Each placement of the definition is cut in the order of the editor, in the places its shapes had. What is new in it follows the shape
/// before it there.
pub(crate) fn keep_edited(
    before: &ProjectData,
    after: &mut ProjectData,
    part: ObjectId,
    sub: &ProjectData,
) {
    let there = |i: &&PartInstance| i.part == part;
    let nested = before.parts.iter().flat_map(|p| &p.children);
    let opened: HashSet<ObjectId> = (before.instances.iter().chain(nested))
        .filter(there)
        .map(|i| i.id)
        .collect();
    let old: HashSet<ObjectId> = (before.parts.iter().filter(|p| p.id == part))
        .flat_map(|p| p.loops.iter().map(|l| l.id))
        .collect();
    type Path = Vec<ObjectId>;
    // in the editor: how many of the shapes that were there come first, whether it is one of them, and its place
    let mut edited: HashMap<(ObjectId, Path), (usize, bool, usize)> = HashMap::new();
    let mut stay: Vec<ObjectId> = vec![];
    {
        let defs = Defs::new(sub);
        let order = Order::new(sub, &defs, &sub.cut_order);
        let slots = slots(sub, &defs);
        for (n, i) in order.sorted(&slots).into_iter().enumerate() {
            let s = &slots[i];
            let was = s.cell.is_none() && old.contains(&s.shape) && !stay.contains(&s.shape);
            edited.insert((s.shape, path(&order, s.place)), (stay.len(), was, n));
            if was {
                stay.push(s.shape);
            }
        }
    }
    // before: where each shape was, and for each placement of the definition where those that stay were
    let mut ranks: HashMap<(ObjectId, Path), Rank> = HashMap::new();
    let mut places: HashMap<Path, Vec<Rank>> = HashMap::new();
    let mut first: HashMap<Path, Rank> = HashMap::new();
    let split = |path: &[ObjectId]| path.iter().position(|id| opened.contains(id));
    {
        let staying: HashSet<ObjectId> = stay.iter().copied().collect();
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
            if let Some(at) = split(&path) {
                first.entry(path[at..].to_vec()).or_insert(rank);
                if at == 0 && staying.contains(&s.shape) {
                    places.entry(path.clone()).or_default().push(rank);
                }
            }
            ranks.entry((s.shape, path)).or_insert(rank);
        }
    }
    let last = (!before.arrays.is_empty(), usize::MAX);
    let near = |shape: ObjectId, path: Path| -> Near {
        if let Some(&rank) = ranks.get(&(shape, path.clone())) {
            let own = split(&path) == Some(0);
            if !own {
                return (rank, 0, 0);
            }
        }
        let Some(at) = split(&path) else {
            return (last, 0, 0);
        };
        let Some(&(nth, was, n)) = edited.get(&(shape, path[..at].to_vec())) else {
            return (last, 0, 0);
        };
        let around = &path[at..];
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
    let key = {
        let defs = Defs::new(after);
        let order = Order::new(after, &defs, &none);
        let mut now: Vec<(Near, Slot)> = (slots(after, &defs).into_iter())
            .filter(|s| s.cell.is_none())
            .map(|s| (near(s.shape, path(&order, s.place)), s))
            .collect();
        now.sort_by_key(|(near, _)| *near);
        let now: Vec<(Rank, Slot)> = now.into_iter().map(|(n, s)| (n.0, s)).collect();
        written(after, &order, &now).0
    };
    after.cut_order = key;
    tidy(after);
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
