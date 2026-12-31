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

/// Which of the places `now` each of `was` is, as pairs, each used once; in the order of `was`.
pub(crate) fn same_places(was: &[[i64; 2]], now: &[[i64; 2]]) -> Vec<(usize, usize)> {
    let mut at: HashMap<[i64; 2], Vec<usize>> = HashMap::with_capacity(now.len());
    for (k, p) in now.iter().enumerate().rev() {
        at.entry(*p).or_default().push(k);
    }
    let mut take = |p: [i64; 2]| at.get_mut(&p).and_then(Vec::pop);
    let mut out = vec![];
    for (k, &[x, y]) in was.iter().enumerate() {
        let near = (-SAME_PLACE..=SAME_PLACE)
            .flat_map(|dx| (-SAME_PLACE..=SAME_PLACE).map(move |dy| [x + dx, y + dy]));
        if let Some(to) = std::iter::once([x, y]).chain(near).find_map(&mut take) {
            out.push((k, to));
        }
    }
    out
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
        assert_eq!(same_places(&was, &now), [(0, 1), (1, 3), (2, 0)]);
    }
}
