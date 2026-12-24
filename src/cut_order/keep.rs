//! Keeps the cutting order through a change of the groups: a command changes the project, and [`keep`] then puts every shape that
//! was there back in its place, in as short a key as says so.
//!
//! A shape is found again by its id when it is placed once, and else by the instances it is placed through that are there before
//! and after. What is new comes last. A place the key cannot name (one shape of a linked copy, between others) stays with the
//! rest of its copy: whoever may not change the order compares what is cut (`parts::same_cut`).
use super::{slots, tidy, Order, Slot, COPIES};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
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

fn path(order: &Order, at: Option<usize>) -> Vec<ObjectId> {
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
        written(&order, &now)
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

/// Whether the group editor's drawing `sub`, opened as `opened`, has groups and other shapes in them, or another order.
pub(crate) fn regrouped(opened: &ProjectData, sub: &ProjectData) -> bool {
    let grouped = !(opened.instances.is_empty() && sub.instances.is_empty());
    grouped && sequence(opened) != sequence(sub)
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
    for (s, from) in now.iter().zip(from).filter(|(_, f)| f.is_none()) {
        let Some((points, b)) = new.get(s) else {
            continue;
        };
        let same = |k: &usize| {
            let other = old.get(&was[*k]).map(|(_, o)| o);
            other.is_some_and(|o| o.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.002))
        };
        let Some(left) = left.get_mut(points) else {
            continue;
        };
        *from = left.iter().position(same).map(|n| left.remove(n));
    }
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
/// new in it follows the shape before it there.
pub(crate) fn keep_edited(
    before: &ProjectData,
    after: &mut ProjectData,
    part: ObjectId,
    opened: &ProjectData,
    sub: &ProjectData,
) {
    let nested = before.parts.iter().flat_map(|p| &p.children);
    let placing: HashSet<ObjectId> = (before.instances.iter().chain(nested))
        .filter(|i| i.part == part)
        .map(|i| i.id)
        .collect();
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
    let mut from: Vec<Option<usize>> = (now.iter())
        .map(|s| {
            let one = |n: &HashMap<ObjectId, (usize, usize)>| {
                n.get(&s.0).filter(|(n, _)| *n == 1).map(|(_, k)| *k)
            };
            (at.get(s).copied()).or_else(|| one(&now_once).and_then(|_| one(&was_once)))
        })
        .collect();
    same_outlines(opened, &was, sub, &now, &mut from);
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
                None => drop(ranks.insert((s.shape, path), rank)),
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
    let key = {
        let defs = Defs::new(after);
        let order = Order::new(after, &defs, &none);
        let mut now: Vec<(Near, Slot)> = (slots(after, &defs).into_iter())
            .filter(|s| s.cell.is_none())
            .map(|s| (near(s.shape, path(&order, s.place)), s))
            .collect();
        now.sort_by_key(|(near, _)| *near);
        let now: Vec<(Rank, Slot)> = now.into_iter().map(|(n, s)| (n.0, s)).collect();
        written(&order, &now)
    };
    after.cut_order = key;
    tidy(after);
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

/// The shortest key found that puts the slots in the order `now` has them. `order` is that of the same project without a key.
fn written(order: &Order, now: &[(Rank, Slot)]) -> Vec<ObjectId> {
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
    let mut key: Vec<ObjectId> = early.into_iter().map(|(id, _)| id).collect();
    if !late.is_empty() {
        key.push(COPIES);
        key.extend(late.into_iter().map(|(id, _)| id));
    }
    key
}
