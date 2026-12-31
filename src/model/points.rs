//! The points of a shape with the permanent numbers of its nodes ([`Numbers`]). They read as the plain list of coordinates and
//! change only through functions that say what became of the edges, so an edit cannot leave a tab on the wrong one unnoticed.
use std::collections::HashMap;
use std::ops::Deref;

use crate::curve::Numbers;

/// X0, Y0, X1, Y1, ... in 1/1000 mm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Points {
    xy: Vec<i64>,
    /// Those of the points of a polyline. A curve shape has the numbers of its contour instead, and none here.
    numbers: Numbers,
}

impl Deref for Points {
    type Target = [i64];
    fn deref(&self) -> &[i64] {
        &self.xy
    }
}

impl<'a> IntoIterator for &'a Points {
    type Item = &'a i64;
    type IntoIter = std::slice::Iter<'a, i64>;
    fn into_iter(self) -> Self::IntoIter {
        self.xy.iter()
    }
}

impl PartialEq<Vec<i64>> for Points {
    fn eq(&self, other: &Vec<i64>) -> bool {
        self.xy == *other
    }
}

impl PartialEq<Points> for Vec<i64> {
    fn eq(&self, other: &Points) -> bool {
        *self == other.xy
    }
}

impl<const N: usize> PartialEq<[i64; N]> for Points {
    fn eq(&self, other: &[i64; N]) -> bool {
        self.xy == *other
    }
}

impl Points {
    /// The points of a new outline: its nodes are 1, 2, 3….
    pub fn new(xy: Vec<i64>) -> Self {
        Points {
            xy,
            numbers: Numbers::default(),
        }
    }

    /// The points `xy` with the numbers `numbers`; `None` when there are not as many.
    pub fn numbered(xy: Vec<i64>, numbers: Numbers) -> Option<Self> {
        (numbers.fit(xy.len() / 2)).then_some(Points { xy, numbers })
    }

    pub fn numbers(&self) -> &Numbers {
        &self.numbers
    }

    /// Put `numbers` on the points, when they are as many.
    pub(crate) fn renumber(&mut self, numbers: Numbers) {
        if numbers.fit(self.count()) {
            self.numbers = numbers;
        }
    }

    /// Give nodes made from here on numbers above those of `other` too.
    pub(crate) fn number_above(&mut self, other: &Points) {
        let numbers = std::mem::take(&mut self.numbers);
        self.numbers = numbers.above(&other.numbers, other.count());
    }

    /// The memory it holds, for the budget of the undo list.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.xy.capacity() * size_of::<i64>() + self.numbers.heap_bytes()
    }

    pub fn count(&self) -> usize {
        self.xy.len() / 2
    }

    /// The coordinates, to move nodes: every edge stays an edge between the same two nodes.
    pub fn moving(&mut self) -> &mut [i64] {
        &mut self.xy
    }

    /// The points in the opposite order: every edge runs the other way.
    pub fn reverse(&mut self) {
        let n = self.count();
        self.xy.truncate(2 * n);
        self.xy.as_chunks_mut::<2>().0.reverse();
        let nodes = (0..n).map(|k| (k, n - 1 - k));
        self.numbers = self.numbers.carried(n, n, nodes).turned();
    }

    /// The points of a closed outline starting at point `first` instead.
    pub fn start_at(&mut self, first: usize) {
        let n = self.count();
        if first < n {
            self.xy.truncate(2 * n);
            self.xy.rotate_left(2 * first);
            let nodes = (0..n).map(|k| (k, (k + n - first) % n));
            self.numbers = self.numbers.carried(n, n, nodes);
        }
    }

    /// The points `xy` instead: point `from` of these is point `to` of those for each pair of `nodes`, and the others are new.
    pub fn edited(&mut self, xy: Vec<i64>, nodes: impl IntoIterator<Item = (usize, usize)>) {
        let (before, after) = (self.count(), xy.len() / 2);
        self.numbers = self.numbers.carried(before, after, nodes);
        self.xy = xy;
    }

    /// The points `xy` that the maker of the outline made in the place of these ([`Numbers::made_again`]).
    pub(crate) fn made_again(
        &self,
        xy: Vec<i64>,
        nodes: impl IntoIterator<Item = (usize, usize)>,
        turned: bool,
    ) -> Self {
        let (before, after) = (self.count(), xy.len() / 2);
        let numbers = (self.numbers).made_again(before, after, nodes, turned);
        Points { xy, numbers }
    }

    /// Only the points `kept`, in this order.
    pub fn keep(&mut self, kept: &[usize]) {
        let xy = (kept.iter())
            .filter_map(|&k| self.xy.get(2 * k..2 * k + 2))
            .flatten();
        let xy = xy.copied().collect();
        self.edited(xy, kept.iter().enumerate().map(|(new, &old)| (old, new)));
    }

    /// The point `p` as a new one before point `at`.
    pub fn insert(&mut self, at: usize, p: [i64; 2]) {
        let n = self.count();
        let mut xy = self.xy.clone();
        xy.splice(2 * at..2 * at, p);
        self.edited(xy, (0..n).map(|k| (k, k + usize::from(k >= at))));
    }

    /// The points `xy` of the same outline drawn again: with as many, each is the one it was; otherwise all are new.
    pub fn redrawn(&mut self, xy: Vec<i64>) {
        let n = self.count();
        let same = if xy.len() / 2 == n { n } else { 0 };
        self.edited(xy, (0..same).map(|k| (k, k)));
    }
}

/// How far apart (1/1000 mm along either axis) two nodes may be to count as the same place: a rounding of each.
const SAME_PLACE: i64 = 1;

/// Which of the places `now` each of `was` is, as pairs, each used once; in the order of `was`. An outline can pass a place more than
/// once: which node there is which, the nodes before and after it say that are alone at their place, and one of which they do not say
/// it has no pair. `turned`: `now` runs the other way, where fewer than three nodes are alone.
pub(crate) fn same_places(was: &[[i64; 2]], now: &[[i64; 2]], turned: bool) -> Vec<(usize, usize)> {
    let mut at: HashMap<[i64; 2], Vec<usize>> = HashMap::with_capacity(now.len());
    for (k, p) in now.iter().enumerate() {
        at.entry(*p).or_default().push(k);
    }
    let mut by: HashMap<[i64; 2], Vec<usize>> = HashMap::with_capacity(was.len());
    let mut rounded = vec![];
    for (k, p) in was.iter().enumerate() {
        match at.contains_key(p) {
            true => by.entry(*p).or_default().push(k),
            false => rounded.push(k),
        }
    }
    for k in rounded {
        let [x, y] = was[k];
        let near = (-SAME_PLACE..=SAME_PLACE)
            .flat_map(|dx| (-SAME_PLACE..=SAME_PLACE).map(move |dy| [x + dx, y + dy]));
        // (not the place of another node, unless that is a rounding of the same one)
        let free = |p: &[i64; 2]| {
            let taken = |v: &Vec<usize>| v.iter().any(|o| was[*o] != was[k]);
            at.contains_key(p) && !by.get(p).is_some_and(taken)
        };
        if let Some(p) = near.into_iter().find(free) {
            by.entry(p).or_default().push(k);
        }
    }
    let mut to: Vec<Option<usize>> = vec![None; was.len()];
    let mut place: Vec<Option<[i64; 2]>> = vec![None; was.len()];
    let mut alone = vec![];
    for (p, from) in &by {
        from.iter().for_each(|k| place[*k] = Some(*p));
        if let ([a], [b]) = (&from[..], &at[p][..]) {
            to[*a] = Some(*b);
            alone.push(*a);
        }
    }
    alone.sort_unstable();
    let (n, m) = (was.len(), now.len());
    let there: Vec<usize> = alone.iter().filter_map(|k| to[*k]).collect();
    let turned = runs_back(&there, m).unwrap_or(turned);
    // from each node that is alone to the next, round the outline
    let gaps: Vec<[usize; 2]> = match alone.first() {
        None => vec![[n; 2]],
        Some(first) => {
            let next = alone.iter().skip(1).copied().chain([first + n]);
            alone.iter().zip(next).map(|(a, b)| [*a, b]).collect()
        }
    };
    let mut used = vec![false; m];
    to.iter().flatten().for_each(|k| used[*k] = true);
    for [a, b] in gaps {
        let from: Vec<usize> = match a == n {
            true => (0..n).collect(),
            false => (a + 1..b).map(|k| k % n).collect(),
        };
        if from.iter().all(|k| place[*k].is_none()) {
            continue;
        }
        let step = if turned { m - 1 } else { 1 };
        let start = if a == n { None } else { to[a] };
        let begin = start.map_or(if turned { m - 1 } else { 0 }, |k| (k + step) % m);
        let end = to.get(b % n).copied().flatten();
        let mut there: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        let mut k = begin;
        for _ in 0..m - usize::from(start.is_some()) {
            if Some(k) == end {
                break;
            }
            there.entry(now[k]).or_default().push(k);
            k = (k + step) % m;
        }
        let mut own: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
        for (i, k) in from.iter().enumerate() {
            let Some(p) = place[*k] else {
                continue;
            };
            // points drawn twice in a row are one
            if i > 0 && place[from[i - 1]] == Some(p) && there.get(&p).is_some_and(|v| v.len() == 1)
            {
                continue;
            }
            own.entry(p).or_default().push(*k);
        }
        for (p, from) in own {
            let Some(there) = there.get(&p).filter(|v| v.len() == from.len()) else {
                continue;
            };
            for (a, b) in from.iter().zip(there) {
                if !std::mem::replace(&mut used[*b], true) {
                    to[*a] = Some(*b);
                }
            }
        }
    }
    let pair = |(k, to): (usize, Option<usize>)| Some((k, to?));
    to.into_iter().enumerate().filter_map(pair).collect()
}

/// Whether nodes that came one after another are in the opposite order at the places `now` of an outline of `count` nodes, wherever it
/// begins; three of them say so.
pub(crate) fn runs_back(now: &[usize], count: usize) -> Option<bool> {
    let next = now.iter().cycle().skip(1);
    let steps = now.iter().zip(next).map(|(a, b)| (b + count - a) % count);
    let rounds = steps.sum::<usize>() / count.max(1);
    (now.len() > 2).then_some(2 * rounds > now.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Points {
        Points::new(vec![0, 0, 9, 0, 9, 9, 0, 9])
    }

    fn numbers(p: &Points) -> Vec<u32> {
        (0..p.count()).map(|k| p.numbers().at(k)).collect()
    }

    #[test]
    fn the_points_keep_their_numbers() {
        let mut p = square();
        p.insert(2, [9, 5]);
        assert_eq!(p[..], [0, 0, 9, 0, 9, 5, 9, 9, 0, 9]);
        assert_eq!(numbers(&p), [1, 2, 5, 3, 4]);
        p.reverse();
        assert_eq!(p[..], [0, 9, 9, 9, 9, 5, 9, 0, 0, 0]);
        assert_eq!(numbers(&p), [4, 3, 5, 2, 1]);
        p.start_at(3);
        assert_eq!(numbers(&p), [2, 1, 4, 3, 5]);
        p.keep(&[0, 1, 2, 3]);
        assert_eq!(numbers(&p), [2, 1, 4, 3]);
        p.moving()[0] = 10;
        assert_eq!(p[..], [10, 0, 0, 0, 0, 9, 9, 9]);
        p.redrawn(vec![0, 0, 9, 0, 9, 9]);
        assert_eq!(numbers(&p), [6, 7, 8]);
    }

    #[test]
    fn nodes_are_found_at_their_place() {
        let was = [[0, 0], [9000, 0], [0, 0], [5, 5]];
        let now = [[1, 0], [0, 0], [4000, 0], [9000, -1]];
        // (which of the two at the origin is still there is not known)
        assert_eq!(same_places(&was, &now, false), [(1, 3)]);
        let was = [[0, 0], [9000, 0], [9000, 0], [5, 5]];
        assert_eq!(same_places(&was, &now, false), [(0, 1), (1, 3)]);
    }

    /// Up along a slit to 2 and back: its nodes 1 and 3 lie at one place, and so do 0 and 4.
    #[test]
    fn a_node_where_another_lies_too_is_the_one_between_its_neighbours() {
        let was = [[0, 0], [0, 30], [0, 60], [0, 30], [0, 0], [90, 0], [90, 90]];
        let without = |k: usize| -> Vec<[i64; 2]> {
            let all = was.iter().enumerate().filter(|x| x.0 != k);
            all.map(|x| *x.1).collect()
        };
        for gone in 0..was.len() {
            let own = |k: &usize| *k != gone;
            let there = |k: usize| k - usize::from(k > gone);
            for first in 0..6 {
                let mut now = without(gone);
                now.rotate_left(first);
                let to = |k: usize| (k, (there(k) + 6 - first) % 6);
                let want: Vec<_> = (0..7).filter(own).map(to).collect();
                let found = same_places(&was, &now, false);
                assert_eq!(found, want, "without {gone}, from {first}");
                now.reverse();
                let back: Vec<_> = want.iter().map(|x| (x.0, 5 - x.1)).collect();
                let found = same_places(&was, &now, true);
                assert_eq!(found, back, "without {gone}, from {first}, turned");
            }
        }
    }
}
