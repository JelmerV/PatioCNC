//! Keeps the cutting order of what is left when a shape or placement goes: one the key names, or by which the key names others.
use super::{keep, slots, tidy, Order, Slot};
use crate::ids::{all_ids, ObjectId};
use crate::model::ProjectData;
use crate::nesting::Defs;
use std::collections::{HashMap, HashSet};

/// A live-array copy, by the array's own id: another array may be gone.
type Cell = Option<(i64, u32, u32)>;

/// What a shape is told by: its id, the instances it is placed through and the live-array cell.
type Known = (ObjectId, Vec<ObjectId>, Cell);

fn known(d: &ProjectData, order: &Order, s: &Slot) -> Known {
    let array = |a: usize| d.arrays.get(a).map_or(0, |g| g.id);
    let cell = s.cell.map(|(a, row, col)| (array(a), row, col));
    (s.shape, keep::path(order, s.place), cell)
}

/// Where the shapes of a project were cut.
struct Before {
    /// Whether it came after the live-array copies, and how manieth it was.
    /// None where the instances that told two apart are gone.
    ranks: HashMap<Known, Option<(bool, usize)>>,
    /// The same for a shape that is placed once.
    once: HashMap<ObjectId, Option<(bool, usize)>>,
    ids: HashSet<ObjectId>,
    /// The ids that are still there.
    there: HashSet<ObjectId>,
}

impl Before {
    fn new(d: &ProjectData, ids: HashSet<ObjectId>, there: HashSet<ObjectId>) -> Self {
        let mut ranks = HashMap::new();
        let mut once = HashMap::new();
        let defs = Defs::new(d);
        let order = Order::new(d, &defs, &d.cut_order);
        let slots = slots(d, &defs);
        for (n, i) in order.sorted(&slots).into_iter().enumerate() {
            let s = &slots[i];
            let rank = (order.rank(s).0 == 2, n);
            let (shape, mut path, cell) = known(d, &order, s);
            path.retain(|id| there.contains(id));
            if cell.is_none() {
                once.entry(shape)
                    .and_modify(|r| *r = None)
                    .or_insert(Some(rank));
            }
            (ranks.entry((shape, path, cell)))
                .and_modify(|r| *r = None)
                .or_insert(Some(rank));
        }
        Self {
            ranks,
            once,
            ids,
            there,
        }
    }

    /// The slots of `after` in the order they are cut now, each with its rank here (none: it is new).
    fn found(&self, after: &ProjectData) -> Vec<(Slot, Option<(bool, usize)>)> {
        let defs = Defs::new(after);
        let order = Order::new(after, &defs, &after.cut_order);
        let slots = slots(after, &defs);
        let mut placed: HashMap<ObjectId, usize> = HashMap::new();
        for s in slots.iter().filter(|s| s.cell.is_none()) {
            *placed.entry(s.shape).or_default() += 1;
        }
        let rank = |s: &Slot| {
            let (shape, mut path, cell) = known(after, &order, s);
            let new = path.iter().any(|id| !self.ids.contains(id));
            path.retain(|id| self.there.contains(id));
            let own = (!new).then(|| self.ranks.get(&(shape, path, cell)).copied().flatten());
            let single = || match placed.get(&shape) {
                Some(1) if cell.is_none() => self.once.get(&shape).copied().flatten(),
                _ => None,
            };
            own.flatten().or_else(single)
        };
        let sorted = order.sorted(&slots).into_iter();
        sorted.map(|i| (slots[i], rank(&slots[i]))).collect()
    }
}

/// How often a shape comes right after one that it was cut before.
fn swapped(found: &[(Slot, Option<(bool, usize)>)]) -> usize {
    let ranks: Vec<usize> = found.iter().filter_map(|(_, r)| Some((*r)?.1)).collect();
    ranks.windows(2).filter(|w| w[0] > w[1]).count()
}

/// Gives the shapes that `after` still has of `before` the cutting order they had, when something of `before` is gone: the shapes a
/// deleted placement named, and the group that followed a deleted loose shape, stay where they were. A loose shape that takes the
/// place of one that went comes before what followed that one. The list of loose shapes stays as the command left it, and without a
/// key nothing changes. A command that keeps the order itself (`keep`, `keep_edited`) has left nothing to do here.
///
/// False when no key gives that order: then the person is told ([`changed`]). It cannot happen when something only goes: what is cut
/// between the shapes of the oldest placement can be named, and the next oldest one was cut whole.
#[must_use]
pub(crate) fn keep_rest(before: &ProjectData, after: &mut ProjectData) -> bool {
    if before.cut_order.is_empty() {
        return true;
    }
    let (old, now) = (all_ids(before), all_ids(after));
    if old.iter().all(|id| now.contains(id)) {
        return true;
    }
    let there = old.intersection(&now).copied().collect();
    let was = Before::new(before, old, there);
    let found = was.found(after);
    let wrong = swapped(&found);
    let gone: Vec<usize> = (before.loops.iter())
        .filter(|l| !now.contains(&l.id))
        .filter_map(|l| Some((*was.once.get(&l.id)?)?.1))
        .collect();
    let new = |id: &ObjectId| !was.ids.contains(id);
    let replaced = !gone.is_empty() && after.loops.iter().any(|l| new(&l.id));
    if wrong == 0 && !replaced {
        return true;
    }
    let loose: Vec<(usize, usize)> = (found.iter())
        .filter(|(s, _)| s.place.is_none() && s.cell.is_none())
        .filter_map(|(s, r)| Some(((*r)?.1, s.index)))
        .collect();
    // how many of the loose shapes come before what was cut at `n`
    let anchor = |n: usize| {
        let last = loose.iter().filter(|(m, _)| *m < n).max();
        let next = loose.iter().map(|(m, _)| *m).filter(|m| *m > n).min();
        let at = last.map_or(0, |(_, index)| index + 1);
        let from = last.map_or(0, |(m, _)| *m);
        let gap = |m: &&usize| **m >= from && next.is_none_or(|next| **m < next);
        let (went, stood): (Vec<usize>, Vec<usize>) =
            gone.iter().filter(gap).partition(|m| **m < n);
        let come = after.loops[at..].iter().take_while(|l| new(&l.id)).count();
        match (went.len(), stood.len()) {
            (0, _) => at,
            (_, 0) => at + come,
            (went, _) => at + went.min(come),
        }
    };
    // after the live-array copies or not, the loose shapes before it, whether it is a grouped one, and where that was
    type Place = (bool, usize, bool, usize);
    let mut last: Place = (false, 0, true, 0);
    let mut order: Vec<(Place, Slot)> = Vec::new();
    for (s, rank) in found.iter().filter(|(s, _)| s.cell.is_none()) {
        last = match (s.place, rank) {
            (None, _) => (false, s.index + 1, false, 0),
            (Some(_), Some((late, n))) => (*late && !after.arrays.is_empty(), anchor(*n), true, *n),
            // a new one stays behind what it follows
            (Some(_), None) => (last.0, last.1, true, last.3),
        };
        order.push((last, *s));
    }
    order.sort_by_key(|(place, _)| *place);
    let (key, kept) = {
        let defs = Defs::new(after);
        let order: Vec<_> = (order.into_iter().enumerate())
            .map(|(n, (place, s))| ((place.0, n), s))
            .collect();
        keep::written(after, &Order::new(after, &defs, &[]), &order)
    };
    let left = std::mem::replace(&mut after.cut_order, key);
    tidy(after);
    if !kept && swapped(&was.found(after)) >= wrong {
        after.cut_order = left;
    }
    kept || wrong == 0
}

/// Whether the shapes that `after` still has of `before` are cut in the order they were: for a step on the shapes of groups
/// (`parts::lift`), which has put the order right itself (`keep_lowered`), so that [`keep_rest`] has nothing to move.
pub(crate) fn in_order(before: &ProjectData, after: &ProjectData) -> bool {
    let (old, now) = (all_ids(before), all_ids(after));
    let there = old.intersection(&now).copied().collect();
    swapped(&Before::new(before, old, there).found(after)) == 0
}

/// What the person is told when a step could not keep the cutting order.
pub(crate) fn changed() -> String {
    crate::i18n::tr("The shapes are cut in another order now, because linked copies or a live array are cut between them. Undo takes the step back.").into()
}
