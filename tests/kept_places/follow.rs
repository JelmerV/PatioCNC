//! Where the places of one outline are on what an edit made of it, as [`super::judge`] says it must be: by the nodes that are where
//! they were, and by share of the length between them.
use super::judge::{CHANGED, CUT_OFF, ROUNDING, SAME};
use super::overlaps;
use super::seen::{far, Line, P};

/// Where a place of an outline is on what it became.
pub enum Now {
    /// Here, this exactly, and whether that is another edge than before.
    At(P, f64, bool),
    Gone,
}

/// One outline and what it became, with the places known to be the same ones, in order: how far along each.
pub struct Follow<'a> {
    old: &'a Line,
    new: Line,
    pairs: Vec<(f64, f64)>,
    sized: bool,
    /// Its corners were cut anew: with as many nodes as before they are others all the same.
    recut: bool,
    /// One of the two crosses itself or lies on itself.
    twice: bool,
    to: &'a dyn Fn(P) -> P,
}

impl<'a> Follow<'a> {
    /// `rounded` and `recut`: the corners were made again, and those points say nothing by their count.
    pub fn new(
        old: &'a Line,
        new: &Line,
        to: &'a dyn Fn(P) -> P,
        [sized, rounded, recut]: [bool; 3],
    ) -> Self {
        if old.closed && new.closed && (old.over_itself() || new.over_itself()) {
            let ways = [new.clone(), new.reversed()].map(|new| {
                let (long, pairs) = overlaps::pairs(old, &new, to, recut);
                let to_it = Self {
                    old,
                    new,
                    pairs,
                    sized,
                    recut,
                    twice: true,
                    to,
                };
                (long, to_it)
            });
            let [one, other] = ways;
            return if other.0 > one.0 { other.1 } else { one.1 };
        }
        let moved = old.moved(to);
        // (the ends of a path can be at one point)
        let ring = |l: &Line| l.closed || far(l.at(0.0), l.at(l.len())) < SAME;
        let turned = if ring(old) && ring(new) {
            moved.area() * new.area() < 0.0
        } else {
            // by the nodes that are still there, or else by the end that is nearest to the first one
            let on = |k: usize| Some(new.on(to(old.node(k).0))).filter(|x| x.1 <= SAME);
            let on: Vec<f64> = (0..old.nodes.len()).filter_map(on).map(|x| x.0).collect();
            let back = |w: &&[f64]| w[1] < w[0];
            let (p, n) = (moved.pts[0], new.pts.len() - 1);
            let turned = match on.len() {
                0 | 1 => far(p, new.pts[n]) + 1e-6 < far(p, new.pts[0]),
                k => 2 * on.windows(2).filter(back).count() > k - 1,
            };
            !old.closed && !new.closed && turned
        };
        let new = if turned { new.reversed() } else { new.clone() };
        let mut pairs = vec![];
        let count = old.nodes.len();
        for k in 0..count {
            let (p, s) = old.node(k);
            let (mut t, off) = new.on(to(p));
            if !old.closed && !new.closed && ring(&new) {
                t = match k {
                    0 => 0.0,
                    k if k + 1 == count => new.len(),
                    _ => t,
                };
            }
            if off <= SAME {
                pairs.push((s, t));
            }
        }
        let still = (0..count).all(|k| far(to(old.node(k).0), old.node(k).0) < ROUNDING);
        let nodes: Vec<f64> = (0..new.nodes.len()).map(|k| new.node(k).1).collect();
        let at_node = |t: f64| nodes.iter().any(|n| (n - t).abs() < 1e-3);
        let one_for_one = pairs.len() == count && pairs.iter().all(|x| at_node(x.1));
        let as_many = count == new.nodes.len();
        let numbered = || Self::by_number(old, &new, to);
        // (made again and hardly another: its nodes are the same ones all the same)
        let near = |x: &(f64, f64)| far(to(old.at(x.0)), new.at(x.1)) < CHANGED;
        let by_place =
            (rounded || recut) && !pairs.is_empty() && !(as_many && numbered().iter().all(near));
        let place = |k: usize| far(to(old.node(k).0), new.node(k).0) <= SAME;
        if as_many && (0..count).all(place) {
            // (an open path can pass one of its nodes again)
            pairs = (0..count).map(|k| (old.node(k).1, new.node(k).1)).collect();
        } else if as_many && !one_for_one && !by_place {
            pairs = numbered();
        } else if still {
            for k in 0..new.nodes.len() {
                let (p, t) = new.node(k);
                let (s, off) = old.on(p);
                if off <= SAME {
                    pairs.push((s, t));
                }
            }
        }
        let mut out = Self {
            old,
            new,
            pairs,
            sized,
            recut,
            twice: false,
            to,
        };
        out.settle();
        out
    }

    /// The nodes one for one, from the first that fits best.
    fn by_number(old: &Line, new: &Line, to: &dyn Fn(P) -> P) -> Vec<(f64, f64)> {
        let n = old.nodes.len();
        let off = |j: usize| -> f64 {
            let one = |k| far(to(old.node(k).0), new.node((k + j) % n).0);
            (0..n).map(one).sum()
        };
        let shifts = if old.closed { n } else { 1 };
        let j = (0..shifts).min_by(|a, b| off(*a).total_cmp(&off(*b)));
        let j = j.unwrap_or(0);
        let pair = |k| (old.node(k).1, new.node((k + j) % n).1);
        (0..n).map(pair).collect()
    }

    /// In order along the old outline, and only those that are in order on the new one.
    fn settle(&mut self) {
        let (a, b) = (self.old.len(), self.new.len());
        for (s, t) in &mut self.pairs {
            if self.old.closed && a - *s < 1e-6 {
                *s = 0.0;
            }
            if self.new.closed && b - *t < 1e-6 {
                *t = 0.0;
            }
        }
        self.pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
        self.pairs.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-6);
        let mut kept: Vec<(f64, f64)> = vec![];
        let mut gone = 0.0;
        for (s, t) in std::mem::take(&mut self.pairs) {
            let Some(last) = kept.last() else {
                kept.push((s, t));
                continue;
            };
            let on = if self.new.closed {
                (t - last.1).rem_euclid(b)
            } else {
                t - last.1
            };
            if self.new.closed && b - on < SAME {
                // a rounding back: the same place
                continue;
            }
            if on >= -1e-9 && gone + on <= b + 1e-6 {
                gone += on;
                kept.push((s, t));
            }
        }
        self.pairs = kept;
    }

    /// Where the place at `p` is. When the outline passes there more than once each of its places there will do, and the one is taken
    /// that is nearest to one of `there`, where places are now.
    pub fn now(&self, p: P, there: &[P]) -> Now {
        let all = self.old.passes(p, SAME);
        if all.len() < 2 {
            return self.now_at(self.old.on(p).0, p);
        }
        let off = |now: &Now| match now {
            Now::At(q, ..) => (there.iter().map(|t| far(*t, *q))).fold(f64::MAX, f64::min),
            Now::Gone => f64::INFINITY,
        };
        let all = all.into_iter().map(|s| self.now_at(s, p));
        let best = all.min_by(|a, b| off(a).total_cmp(&off(b)));
        best.expect("a place")
    }

    fn now_at(&self, s: f64, p: P) -> Now {
        let (a, b) = (self.old.len(), self.new.len());
        let Some(&first) = self.pairs.first() else {
            return Now::At(self.new.at(s / a * b), CHANGED, true);
        };
        let i = self.pairs.iter().rposition(|x| x.0 <= s + 1e-9);
        let last = self.pairs[self.pairs.len() - 1];
        let (from, to) = match i {
            Some(i) if i + 1 < self.pairs.len() => (self.pairs[i], self.pairs[i + 1]),
            _ if self.old.closed && self.new.closed => {
                let from = i.map_or((last.0 - a, last.1), |_| last);
                let ahead = if i.is_none() { 0.0 } else { a };
                (from, (first.0 + ahead, first.1))
            }
            _ => {
                // past the last place both have
                let (_, off) = self.new.on((self.to)(p));
                return match off <= SAME {
                    true => Now::At((self.to)(p), SAME, false),
                    false => Now::Gone,
                };
            }
        };
        let (ds, mut dt) = (to.0 - from.0, to.1 - from.1);
        if self.new.closed {
            dt = dt.rem_euclid(b);
            if self.pairs.len() == 1 {
                dt = b;
            }
        }
        if dt < 1e-6 {
            return Now::At(self.new.at(from.1), CHANGED, ds > SAME);
        }
        // an outline with other nodes in the same place, or of the same form
        let still = far((self.to)(p), p) < ROUNDING;
        let other = self.recut || self.old.nodes.len() != self.new.nodes.len();
        // (where it runs over itself, only between the two)
        let on = |p: P| self.new.on((self.to)(p)).1 <= SAME;
        let beside = || {
            [-0.5, 0.5]
                .iter()
                .filter(|d| on(self.old.at(s + **d)))
                .count()
        };
        let there = || match self.twice {
            // (a curve drawn anew can cross the old one right there: then the outline beside it is another)
            false => on(p) && beside() > 0,
            true => {
                let all = self.new.passes((self.to)(p), SAME);
                let mut on = all.iter().map(|t| (t - from.1).rem_euclid(b));
                on.any(|on| on <= dt + SAME || b - on < SAME)
            }
        };
        if other && (self.sized || still) && there() {
            // a larger round corner that begins right there leaves the side so slowly that the place can be on either
            let at_corner = self.sized && !self.twice && beside() < 2;
            let tol = if at_corner { CUT_OFF } else { CHANGED };
            return Now::At((self.to)(p), tol, false);
        }
        let place = |f: f64| self.new.at(from.1 + f * dt);
        let was = |f: f64| (self.to)(self.old.at(from.0 + f * ds));
        let f = ((s - from.0) / ds).clamp(0.0, 1.0);
        // how far the edge is from where it was: a place on it can be that much more off
        let off = [0.25, 0.5, 0.75, f].map(|f| far(place(f), was(f)));
        let off = off.into_iter().fold(0.0, f64::max);
        if off < SAME {
            let tol = if other { CHANGED } else { SAME + off };
            return Now::At((self.to)(p), tol, false);
        }
        Now::At(place(f), if other { CUT_OFF } else { CHANGED }, false)
    }

    /// Where the node of the old outline at `p` is, while it has one there.
    pub fn node(&self, p: P) -> Option<P> {
        // (another part of the outline can run over it)
        let mut nodes = (0..self.old.nodes.len()).map(|k| self.old.node(k));
        let s = nodes
            .find(|n| far(n.0, p) < SAME)
            .map_or_else(|| self.old.on(p).0, |n| n.1);
        let round = self.old.len();
        // (the ends of a path can be at one point too)
        let ring = self.old.closed || far(self.old.at(0.0), self.old.at(round)) < SAME;
        let there = |x: &&(f64, f64)| {
            (x.0 - s).abs() < 1e-3 || ring && ((x.0 - s).abs() - round).abs() < 1e-3
        };
        let q = self.new.at(self.pairs.iter().find(there)?.1);
        let near = |k| far(self.new.node(k).0, q) <= CHANGED;
        (0..self.new.nodes.len()).any(near).then_some(q)
    }

    pub fn unchanged(&self) -> bool {
        let count = self.old.nodes.len();
        count == self.new.nodes.len()
            && (0..count).all(|k| self.new.on((self.to)(self.old.node(k).0)).1 < SAME)
            && (self.old.len() - self.new.len()).abs() < 0.01
    }
}
