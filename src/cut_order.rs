//! The cutting order of grouped shapes (`ProjectData::cut_order`, decision G14).
//!
//! Some operations visit shapes in project order, so grouping shapes must not change where they come in it. Without the key the
//! order of the project as it is cut (`expand::cutting`) is: the loose shapes in the order of `loops`, the live-array copies of
//! loose shapes, the shapes of the instances (instance by instance, a group's own shapes before those of the groups in it), and the
//! live-array copies of instances. The key moves grouped shapes from there to a place among the loose ones.
//!
//! It is a list of ids, read from the front:
//! - a loose shape: what follows is cut after it. `loops` alone decides the order of the loose shapes; here they are only marks. A
//!   mark that is gone counts no more, so what followed it follows the mark before it.
//! - a shape of a group: that shape is cut here.
//! - an instance, top-level or nested: its shapes that are not named themselves are cut here, in their usual order.
//! - [`COPIES`]: the live-array copies of everything before it are cut here; at the end when it is left out. What is named after it
//!   comes before the instances the key does not name.
//!
//! A shape or nested instance that a linked copy places more than once is named only where it was first: under the oldest instance
//! (the one with the lowest id). The other places, like everything the key does not name, stay in the default order. So making a
//! linked copy or an array never moves what was there, and ids that keep their owner through nesting keep the order too.
//!
//! The order holds places, not geometry: nothing here reads a point. [`tidy`] runs wherever references are repaired.
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::nesting::Defs;
use std::collections::{HashMap, HashSet};

/// The mark for the live-array copies (see the module notes). No shape has this id.
pub const COPIES: ObjectId = ObjectId::NONE;

/// One place a definition is put in the drawing, live-array copies not counted.
struct Place {
    id: ObjectId,
    /// Its place in the list this one is nested in.
    parent: Option<usize>,
}

/// A shape of the project as it is cut, to be ordered: a loose one, a shape of a placed definition, or the live-array copy of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    /// The original's own id.
    pub shape: ObjectId,
    /// The place that holds it (an index into the places given to [`Order`]); none for a loose shape.
    pub place: Option<usize>,
    /// Where the original is in its list of shapes: `loops`, or the definition's.
    pub index: usize,
    /// For a live-array copy: the array's index, the row and the column.
    pub cell: Option<(usize, u32, u32)>,
}

/// Where an original is cut: the region (0 among the loose shapes, 2 after the copies), then within it.
type Rank = (u8, usize, usize, usize, usize);

/// Orders places by age: by the instance's id, then those around it.
fn age(places: &[Place], mut at: usize) -> Vec<ObjectId> {
    let mut ids = vec![places[at].id];
    while let Some(p) = places[at].parent {
        ids.push(places[p].id);
        at = p;
    }
    ids
}

/// The instance (top-level or nested) of the oldest placement of a definition: the one the key's names in it mean.
pub(crate) fn oldest_placement(d: &ProjectData, part: ObjectId) -> Option<ObjectId> {
    let nested = d.parts.iter().flat_map(|p| &p.children);
    (d.instances.iter().chain(nested))
        .filter(|i| i.part == part)
        .map(|i| i.id)
        .min()
}

/// The key read for one expansion.
pub(crate) struct Order<'a> {
    key: &'a [ObjectId],
    places: Vec<Place>,
    /// The entry that names a shape at a place, by its id.
    shapes: HashMap<(usize, ObjectId), usize>,
    /// The entry that names what is at a place, the place itself or the nearest around it.
    blocks: HashMap<usize, usize>,
    /// For each entry, how many loose shapes come before it.
    anchor: Vec<usize>,
    /// The entry the live-array copies are at.
    copies: usize,
}

impl<'a> Order<'a> {
    /// `key` read for the instances of `d`.
    pub fn new(d: &ProjectData, defs: &Defs, key: &'a [ObjectId]) -> Self {
        let mut entry: HashMap<ObjectId, usize> = HashMap::with_capacity(key.len());
        for (p, id) in key.iter().enumerate() {
            entry.entry(*id).or_insert(p);
        }
        let mut places: Vec<Place> = Vec::new();
        // the places each entry could mean: a shape in a place, or a place itself
        let mut named: HashMap<ObjectId, Vec<usize>> = HashMap::new();
        for inst in &d.instances {
            let base = places.len();
            for level in defs.levels(inst) {
                let at = places.len();
                let id = level.place.id;
                places.push(Place {
                    id,
                    parent: level.parent.map(|p| base + p),
                });
                for id in level.part.loops.iter().map(|l| l.id).chain([id]) {
                    if entry.contains_key(&id) {
                        named.entry(id).or_default().push(at);
                    }
                }
            }
        }
        let mut shapes = HashMap::new();
        let mut blocks: HashMap<usize, usize> = HashMap::new();
        for (id, at) in &named {
            let oldest = match at.as_slice() {
                [one] => Some(*one),
                many => many.iter().copied().min_by_key(|&a| (age(&places, a), a)),
            };
            if let (Some(at), Some(&p)) = (oldest, entry.get(id)) {
                if places[at].id == *id {
                    blocks.insert(at, p);
                } else {
                    shapes.insert((at, *id), p);
                }
            }
        }
        // a nested place belongs to the nearest named one around it; the one around it comes first in the list
        for at in 0..places.len() {
            if !blocks.contains_key(&at) {
                if let Some(&p) = places[at].parent.and_then(|q| blocks.get(&q)) {
                    blocks.insert(at, p);
                }
            }
        }
        let loose: HashMap<ObjectId, usize> = d
            .loops
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, l)| l.id != COPIES)
            .map(|(i, l)| (l.id, i))
            .collect();
        let mut last = 0;
        let anchor = key
            .iter()
            .map(|id| {
                if let Some(i) = loose.get(id) {
                    last = i + 1;
                }
                last
            })
            .collect();
        Self {
            key,
            places,
            shapes,
            blocks,
            anchor,
            copies: entry.get(&COPIES).copied().unwrap_or(key.len()),
        }
    }

    /// The entry of the key that names the original of `s`, if one does.
    fn entry(&self, s: &Slot) -> Option<usize> {
        let at = s.place?;
        self.shapes
            .get(&(at, s.shape))
            .or_else(|| self.blocks.get(&at))
            .copied()
    }

    fn rank(&self, s: &Slot) -> Rank {
        let Some(at) = s.place else {
            return (0, s.index + 1, 0, 0, 0);
        };
        match self.entry(s) {
            Some(p) if p < self.copies => (0, self.anchor[p], p + 1, at, s.index),
            Some(p) => (2, 0, p, at, s.index),
            None => (2, 1, 0, at, s.index),
        }
    }

    /// The slots in cutting order, as indices.
    pub fn sorted(&self, slots: &[Slot]) -> Vec<usize> {
        let mut out: Vec<usize> = (0..slots.len()).collect();
        out.sort_by_cached_key(|&i| {
            let s = &slots[i];
            let rank = self.rank(s);
            match s.cell {
                None => (rank.0, (0, 0, 0), rank),
                Some(cell) => (rank.0 + 1, cell, rank),
            }
        });
        out
    }
}

/// Every shape of the drawing, and up to two copies of each original of a live array (as many as it takes for a change of the order
/// to show), in the default order. Skipped instances count: being cut again must not move a shape.
fn slots(d: &ProjectData, defs: &Defs) -> Vec<Slot> {
    let loose = |array: Option<i64>| {
        d.loops
            .iter()
            .enumerate()
            .filter(move |(_, l)| array.is_none() || l.arr == array)
            .map(|(index, l)| Slot {
                shape: l.id,
                place: None,
                index,
                cell: None,
            })
    };
    let cells: Vec<(usize, i64, u32)> = d
        .arrays
        .iter()
        .enumerate()
        .flat_map(|(a, g)| (1..g.cell_count().min(3) as u32).map(move |c| (a, g.id, c)))
        .collect();
    let mut out: Vec<Slot> = loose(None).collect();
    for &(a, id, c) in &cells {
        out.extend(loose(Some(id)).map(|s| Slot {
            cell: Some((a, 0, c)),
            ..s
        }));
    }
    let from = out.len();
    // the array each placed shape is an original of, beside its slot
    let mut arrays: Vec<Option<i64>> = Vec::new();
    let mut at = 0;
    for inst in &d.instances {
        for level in defs.levels(inst) {
            for (index, l) in level.part.loops.iter().enumerate() {
                out.push(Slot {
                    shape: l.id,
                    place: Some(at),
                    index,
                    cell: None,
                });
                arrays.push(inst.arr);
            }
            at += 1;
        }
    }
    let to = out.len();
    for &(a, id, c) in &cells {
        for i in from..to {
            if arrays[i - from] == Some(id) {
                out.push(Slot {
                    cell: Some((a, 0, c)),
                    ..out[i]
                });
            }
        }
    }
    out
}

/// Repairs the key: ids that name nothing in the drawing and repeated ones go, and so does what changes nothing, so a project in
/// the default order has no key. Changes nothing the second time.
pub fn tidy(d: &mut ProjectData) {
    if d.cut_order.is_empty() {
        return;
    }
    let mut key = std::mem::take(&mut d.cut_order);
    let used = crate::nesting::used(d);
    let mut known: HashSet<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    known.extend(d.instances.iter().map(|i| i.id));
    for p in d.parts.iter().filter(|p| used.contains(&p.id)) {
        known.extend(p.loops.iter().map(|l| l.id));
        known.extend(p.children.iter().map(|c| c.id));
    }
    known.insert(COPIES);
    // taken from the set, so a repeat finds nothing
    key.retain(|id| known.remove(id));
    let defs = Defs::new(d);
    let slots = slots(d, &defs);
    let order = |key: &[ObjectId]| Order::new(d, &defs, key).sorted(&slots);
    let want = order(&key);
    if want.iter().enumerate().all(|(k, &i)| k == i) {
        key.clear();
    } else if let Some(m) = key.iter().position(|id| *id == COPIES) {
        if order(&key[..m]) == want {
            key.truncate(m);
        }
    }
    d.cut_order = key;
}

/// Drops the ids nothing in the project has. Run by `ids::normalize` before it hands out new ids.
pub(crate) fn forget_missing(d: &mut ProjectData) {
    if !d.cut_order.is_empty() {
        let live = crate::ids::all_ids(d);
        d.cut_order.retain(|id| *id == COPIES || live.contains(id));
    }
}

/// The present cutting order with everything named: the loose shapes, what the key places among and after them, and the instances
/// it does not name. A command that groups, nests, moves between groups or ungroups takes this first and gives it to [`record`]
/// when it is done: shapes and instances that keep their ids then keep their place.
pub fn explicit(d: &ProjectData) -> Vec<ObjectId> {
    let loose: HashSet<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let defs = Defs::new(d);
    let order = Order::new(d, &defs, &d.cut_order);
    let mut after: Vec<Vec<ObjectId>> = vec![vec![]; d.loops.len() + 1];
    let mut late = vec![COPIES];
    for (p, id) in order.key.iter().enumerate() {
        if loose.contains(id) || *id == COPIES {
            continue;
        }
        if p < order.copies {
            after[order.anchor[p]].push(*id);
        } else {
            late.push(*id);
        }
    }
    let named: HashSet<ObjectId> = order.key.iter().copied().collect();
    let mut out = after[0].clone();
    for (l, follow) in d.loops.iter().zip(&after[1..]) {
        out.push(l.id);
        out.extend(follow);
    }
    out.extend(late);
    out.extend(
        d.instances
            .iter()
            .map(|i| i.id)
            .filter(|id| !named.contains(id)),
    );
    out
}

/// Makes `order` (from [`explicit`], before the change) the cutting order, as far as it differs from the default.
pub fn record(d: &mut ProjectData, order: Vec<ObjectId>) {
    d.cut_order = order;
    tidy(d);
}

/// The place in the cutting order of an instance that is about to be broken into shapes, so they can take it. Made before the
/// change, applied after it; none when the project has no key, and the new shapes then stay where they are, after the loose ones.
pub(crate) struct Breaking {
    /// Every loose shape and every shape of the instance, in cutting order, with the entry that names it.
    order: Vec<(Broken, Option<usize>)>,
}

/// A shape in [`Breaking`]: a loose one by id, or one of the instance by its level (`Defs::levels`) and its index there.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Broken {
    Loose(ObjectId),
    Placed(usize, usize),
}

impl Breaking {
    pub fn before(d: &ProjectData, top: ObjectId) -> Option<Self> {
        if d.cut_order.is_empty() {
            return None;
        }
        let defs = Defs::new(d);
        let order = Order::new(d, &defs, &d.cut_order);
        let slots = slots(d, &defs);
        let first = order
            .places
            .iter()
            .position(|p| p.parent.is_none() && p.id == top)?;
        let count = 1 + order.places[first + 1..]
            .iter()
            .take_while(|p| p.parent.is_some())
            .count();
        let own = first..first + count;
        let order = order
            .sorted(&slots)
            .into_iter()
            .map(|i| &slots[i])
            .filter(|s| s.cell.is_none())
            .filter_map(|s| match s.place {
                None => Some((Broken::Loose(s.shape), None)),
                Some(at) if own.contains(&at) => {
                    Some((Broken::Placed(at - first, s.index), order.entry(s)))
                }
                Some(_) => None,
            })
            .collect();
        Some(Self { order })
    }

    /// Puts the shapes made (`made`: by level and index, the new loose shape, or the instance that was kept whole) in their place in
    /// `loops`, and names them in the key where the broken ones were.
    pub fn apply(self, d: &mut ProjectData, made: &HashMap<(usize, usize), ObjectId>) {
        let now = |b: &Broken| match b {
            Broken::Loose(id) => Some(*id),
            Broken::Placed(level, index) => made.get(&(*level, *index)).copied(),
        };
        let mut rank: HashMap<ObjectId, usize> = HashMap::new();
        let mut instead: HashMap<usize, Vec<ObjectId>> = HashMap::new();
        for (k, (b, entry)) in self.order.iter().enumerate() {
            let Some(id) = now(b) else { continue };
            rank.entry(id).or_insert(k);
            if let Some(p) = entry {
                instead.entry(*p).or_default().push(id);
            }
        }
        d.loops
            .sort_by_key(|l| rank.get(&l.id).copied().unwrap_or(usize::MAX));
        let key = std::mem::take(&mut d.cut_order);
        for (p, id) in key.into_iter().enumerate() {
            match instead.remove(&p) {
                Some(ids) => d.cut_order.extend(ids),
                None => d.cut_order.push(id),
            }
        }
        tidy(d);
    }
}

mod keep;
pub(crate) use keep::{keep, ranks, Origin, Was};
#[cfg(test)]
mod tests;
