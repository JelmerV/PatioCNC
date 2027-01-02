//! The permanent numbers of the nodes of an outline (curves everywhere AC2b, contract 7 of `docs/plans/all-curves.md`). An edge is
//! named by the node it leaves from, so a tab, a chosen start and a picked corner name a node and stay with it, whatever happens to
//! the rest of the outline.
//!
//! A new outline has 1, 2, 3… in order, which takes no memory and nothing in a file. An edit says where each node went
//! ([`Numbers::carried`]); a new node gets a number above every one the outline has had.
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// The most a number in a file may be: far more nodes than a file can hold, with room above it for new ones.
pub const MAX_NUMBER: u32 = 1 << 30;

/// The numbers of the nodes of one outline, in the order of its nodes. How many there are is known by the outline that has them.
#[derive(Clone)]
pub struct Numbers {
    /// Empty for 1, 2, 3….
    list: Vec<u32>,
    /// The highest number the outline has had: a new node does not get the number of one that is gone.
    top: u32,
    /// Turned round an odd number of times. The numbers show the direction of an outline with three nodes or more; a circle of two
    /// arcs has the same numbers in both directions, and its two edges change places. It compares what an edit was given with
    /// what it made and is neither saved nor part of what makes two outlines equal.
    turned: bool,
    /// How often its maker made it again and said only which nodes are the same ones: between two of these a place keeps its share of
    /// the length, wherever the outline lies, and when none is, it can have another size. Like `turned` it compares two outlines, and is not saved.
    again: u32,
    /// How wide (mm) the reliefs are at most that areas made of it got, added up. It compares two outlines too.
    area: f64,
    /// Which outline they are of. What an edit makes of an outline has the numbers carried from it, and this with them. An outline
    /// that was made anew has 1, 2, 3… as well, which say nothing about the nodes of another.
    of: u64,
}

impl Default for Numbers {
    fn default() -> Self {
        static OUTLINES: AtomicU64 = AtomicU64::new(1);
        let of = OUTLINES.fetch_add(1, Ordering::Relaxed);
        Numbers {
            list: Vec::new(),
            top: 0,
            turned: false,
            again: 0,
            area: 0.0,
            of,
        }
    }
}

/// Only what makes two of them equal: shapes are compared by what this writes too.
impl std::fmt::Debug for Numbers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Numbers").field(&self.list).finish()
    }
}

impl PartialEq for Numbers {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}

impl Numbers {
    /// The numbers `list`, which are all different, in the place of these.
    fn with(&self, list: Vec<u32>, top: u32) -> Self {
        let plain = (list.iter().zip(1..)).all(|(&n, k)| n == k);
        let top = top.max(list.iter().copied().max().unwrap_or(0));
        let list = if plain { Vec::new() } else { list };
        Numbers { list, top, ..*self }
    }

    /// The number of node `k`, for an outline that has such a node.
    pub fn at(&self, k: usize) -> u32 {
        match self.list.get(k) {
            Some(&n) => n,
            None => u32::try_from(k + 1).unwrap_or(u32::MAX),
        }
    }

    /// The node with the number `n` of an outline with `count` nodes.
    pub fn find(&self, n: u32, count: usize) -> Option<usize> {
        if self.list.is_empty() {
            let k = (n as usize).checked_sub(1)?;
            return (k < count).then_some(k);
        }
        self.list.iter().position(|&m| m == n)
    }

    /// Whether they are the numbers of an outline with `count` nodes.
    pub fn fit(&self, count: usize) -> bool {
        self.list.is_empty() || self.list.len() == count
    }

    /// These, with the numbers for new nodes above those of `other` too, which has `count` nodes.
    pub(crate) fn above(mut self, other: &Self, count: usize) -> Self {
        self.top = self.top.max(other.top_of(count));
        self
    }

    /// These as the numbers of the outline that `other` is of too: who made the one from the other says so.
    pub(crate) fn of_outline(mut self, other: &Self) -> Self {
        (self.of, self.turned) = (other.of, other.turned);
        (self.again, self.area) = (other.again, other.area);
        self
    }

    /// The memory they hold.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.list.capacity() * size_of::<u32>()
    }

    /// Whether they are of the outline with the numbers `other`, or of what edits made of it: a number both have is the same node.
    pub fn same_outline(&self, other: &Self) -> bool {
        self.of == other.of
    }

    /// Whether the maker of the outline made it again since it had the numbers `other` ([`Numbers::again`]).
    pub fn again_from(&self, other: &Self) -> bool {
        self.again != other.again
    }

    /// How wide (mm) the reliefs are at most that the outline got since it had the numbers `other`, as part of an area
    /// ([`Numbers::of_area`]). None: it is no such outline.
    pub(crate) fn area_from(&self, other: &Self) -> Option<f64> {
        let by = (self.area - other.area).abs();
        (by > 0.0).then_some(by)
    }

    /// The same numbers for the outline of an area that was made of this one and reliefs no wider than `by` (mm). It can run through its
    /// parts in another order and the other way round, and have some of them once that were there twice.
    pub(crate) fn of_area(mut self, by: f64) -> Self {
        self.area += by;
        self
    }

    /// Whether the outline runs the other way than the one with the numbers `other` that it was made from.
    pub fn turned_from(&self, other: &Self) -> bool {
        self.turned != other.turned
    }

    /// The numbers after an edit that made `after` nodes of `before`: node `from` went to `to` for each pair of `nodes`. A node in no
    /// pair is new, and so is the second node made of one.
    pub fn carried(
        &self,
        before: usize,
        after: usize,
        nodes: impl IntoIterator<Item = (usize, usize)>,
    ) -> Self {
        let mut top = self.top_of(before);
        let mut list = vec![0; after];
        let mut gone = vec![false; before];
        for (from, to) in nodes {
            let (Some(taken), Some(slot)) = (gone.get_mut(from), list.get_mut(to)) else {
                continue;
            };
            if !*taken && *slot == 0 {
                (*slot, *taken) = (self.at(from), true);
            }
        }
        let new = list.iter().filter(|n| **n == 0).count();
        if (top as usize).saturating_add(new) <= MAX_NUMBER as usize {
            for n in list.iter_mut().filter(|n| **n == 0) {
                top += 1;
                *n = top;
            }
        } else {
            // only a file can have brought them this high: the lowest that no node had before the edit
            let had: HashSet<u32> = (0..before).map(|k| self.at(k)).collect();
            let free = (1..).filter(|n| !had.contains(n));
            let new = list.iter_mut().filter(|n| **n == 0);
            new.zip(free).for_each(|(n, free)| *n = free);
        }
        self.with(list, top)
    }

    /// One more node, after the last of `before`.
    pub(super) fn grow(&mut self, before: usize) {
        // a new outline as it is made stays 1, 2, 3…
        if !self.list.is_empty() || self.top_of(before) > before as u32 {
            *self = self.carried(before, before + 1, (0..before).map(|k| (k, k)));
        }
    }

    /// The last of `before` nodes gone: it became one with the first.
    pub(super) fn shrink(&mut self, before: usize) {
        if !self.list.is_empty() {
            *self = self.carried(before, before - 1, (0..before - 1).map(|k| (k, k)));
        }
    }

    /// The same numbers for the outline turned round.
    pub fn turned(mut self) -> Self {
        self.turned = !self.turned;
        self
    }

    /// The numbers for an outline with `after` nodes that its maker made again: `nodes` are the same ones, as for [`Numbers::carried`],
    /// and what lies between two of these is in the place of what was there, by share of the length. `turned`: it runs the other way.
    pub(crate) fn made_again(
        &self,
        before: usize,
        after: usize,
        nodes: impl IntoIterator<Item = (usize, usize)>,
        turned: bool,
    ) -> Self {
        let mut out = self.carried(before, after, nodes);
        if self.backwards(before) != turned {
            // the new ones count the way the maker makes them, so that this can be asked of them again
            let top = self.top_of(before);
            let slots = || (0..after).filter(|&k| out.at(k) > top);
            let new: Vec<(usize, u32)> = slots().zip(slots().rev().map(|k| out.at(k))).collect();
            new.into_iter().for_each(|(k, n)| out.list[k] = n);
        }
        out.again += 1;
        out.turned ^= turned;
        out
    }

    /// Whether the numbers of the `count` nodes count down along the outline: it runs the other way than it was made.
    pub(crate) fn backwards(&self, count: usize) -> bool {
        let up = |k: &usize| self.at(*k) < self.at((k + 1) % count);
        !self.list.is_empty() && 2 * (0..count).filter(up).count() < count
    }

    /// All new numbers for the `after` nodes that replace all `before`.
    pub fn replaced(&self, before: usize, after: usize) -> Self {
        self.carried(before, after, [])
    }

    /// [`Numbers::replaced`] by the maker of the outline, which made it again in another size: no node is the one it was, and the
    /// outline in its new box is in the place of the old one.
    pub(crate) fn resized(&self, before: usize, after: usize) -> Self {
        let mut out = self.replaced(before, after);
        out.again += 1;
        out
    }

    fn top_of(&self, count: usize) -> u32 {
        self.top.max(match self.list.is_empty() {
            true => u32::try_from(count).unwrap_or(MAX_NUMBER),
            false => 0,
        })
    }

    /// What a file says of them: the first and last number of each run, up or down by one, in order; empty for 1, 2, 3….
    pub fn runs(&self) -> Vec<u32> {
        let mut out: Vec<u32> = vec![];
        let mut way = 0i64;
        for &n in &self.list {
            let step = out.last().map(|&last| i64::from(n) - i64::from(last));
            match step {
                Some(s) if s.abs() == 1 && (way == 0 || way == s) => {
                    way = s;
                    if let Some(last) = out.last_mut() {
                        *last = n;
                    }
                }
                _ => {
                    out.extend([n, n]);
                    way = 0;
                }
            }
        }
        out
    }

    /// The numbers of the runs a file has for an outline of `count` nodes; `None` for a wrong count, a number twice or one out of
    /// range.
    pub fn from_runs(runs: &[u32], count: usize) -> Option<Self> {
        if runs.is_empty() {
            return Some(Numbers::default());
        }
        let (pairs, rest) = runs.as_chunks::<2>();
        // counted before anything is made of them
        let total: u64 = (pairs.iter())
            .map(|&[a, b]| u64::from(a.abs_diff(b)) + 1)
            .sum();
        let in_range = runs.iter().all(|n| (1..=MAX_NUMBER).contains(n));
        if !rest.is_empty() || !in_range || total != count as u64 {
            return None;
        }
        let mut list = Vec::with_capacity(count);
        for &[a, b] in pairs {
            if a <= b {
                list.extend(a..=b);
            } else {
                list.extend((b..=a).rev());
            }
        }
        let mut seen = HashSet::with_capacity(count);
        (list.iter().all(|n| seen.insert(*n))).then(|| Numbers::default().with(list, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(n: &Numbers, count: usize) -> Vec<u32> {
        (0..count).map(|k| n.at(k)).collect()
    }

    #[test]
    fn an_edit_keeps_the_numbers_of_the_nodes_that_stay() {
        let new = Numbers::default();
        // a node added after the second of four
        let added = new.carried(4, 5, [(0, 0), (1, 1), (2, 3), (3, 4)]);
        assert_eq!(list(&added, 5), [1, 2, 5, 3, 4]);
        assert_eq!(added.find(3, 5), Some(3));
        assert_eq!(added.find(6, 5), None);
        // it goes again, and the next new one gets another number
        let gone = added.carried(5, 4, [(0, 0), (1, 1), (3, 2), (4, 3)]);
        assert_eq!(gone, new);
        assert!(gone.runs().is_empty());
        assert_eq!(
            list(&gone.carried(4, 5, (0..4).map(|k| (k, k))), 5),
            [1, 2, 3, 4, 6]
        );
        // one node that becomes two: the first of them is it
        assert_eq!(
            list(&new.carried(3, 4, [(1, 0), (2, 1), (0, 2), (1, 3)]), 4),
            [2, 3, 1, 4]
        );
        assert_eq!(list(&new.replaced(3, 2), 2), [4, 5]);
    }

    #[test]
    fn turning_shows_with_two_nodes_too() {
        let new = Numbers::default();
        let turned = new.carried(2, 2, [(0, 0), (1, 1)]).turned();
        assert_eq!(turned, new);
        assert!(turned.turned_from(&new));
        assert!(!turned.clone().turned().turned_from(&new));
    }

    #[test]
    fn a_file_holds_runs() {
        let new = Numbers::default();
        for (order, runs) in [
            (vec![0, 1, 2, 3, 4], vec![]),
            (vec![0, 4, 3, 2, 1], vec![1, 1, 5, 2]),
            (vec![2, 3, 4, 0, 1], vec![3, 5, 1, 2]),
            (vec![1, 0, 2, 4, 3], vec![2, 1, 3, 3, 5, 4]),
        ] {
            let n = new.carried(5, 5, order.into_iter().enumerate().map(|(k, o)| (o, k)));
            assert_eq!(n.runs(), runs);
            assert_eq!(Numbers::from_runs(&runs, 5), Some(n));
        }
    }

    #[test]
    fn the_highest_number_of_a_file_leaves_room_for_new_nodes() {
        let runs = [2, 4, MAX_NUMBER, MAX_NUMBER];
        let file = Numbers::from_runs(&runs, 4).expect("opens");
        let mut n = file.clone();
        for before in 4..9 {
            // one node more after the first, and what is saved opens again
            let stay = (0..before).map(|k| (k, if k == 0 { 0 } else { k + 1 }));
            n = n.carried(before, before + 1, stay);
            let saved = Numbers::from_runs(&n.runs(), before + 1);
            assert_eq!(saved, Some(n.clone()), "{before} nodes");
        }
        assert_eq!(list(&n, 9), [2, 8, 7, 6, 5, 1, 3, 4, MAX_NUMBER]);
        assert_eq!(list(&file.replaced(4, 2), 2), [1, 5]);
    }

    #[test]
    fn a_file_with_wrong_numbers_is_refused() {
        for bad in [
            &[1, 4][..],                   // four of five
            &[1, 6],                       // six
            &[1, 3, 3, 4],                 // a number twice
            &[1, 5, 6],                    // half a run
            &[0, 4],                       // no such number
            &[MAX_NUMBER, MAX_NUMBER + 4], // out of range
            &[1, u32::MAX, 1, u32::MAX],   // far too many, which are not made
        ] {
            assert_eq!(Numbers::from_runs(bad, 5), None, "{bad:?}");
        }
    }
}
