//! Which parts of a stretch of an outline are still there on the outline an edit made of it.
//!
//! An outline can cross itself, or run back over itself: along a slit, or to an island and back. A node then lies on more than one
//! part of the other outline. So every place where one lies is taken, and of those pairs the ones that keep the order of both
//! outlines and have the most length in common are the same places.
use super::near::Boxes;
use super::{far, inside, lerp, on_piece, Line, Motion, Run, Stretches, NO_LENGTH_MM, ON_MM, P};
use std::collections::HashMap;

/// What a node that is a node of the other outline too counts for (mm), so that of two answers with as much in common the one with
/// more nodes is taken.
const NODE: f64 = 1e-9;
/// A node where the other outline passes more often than this says nothing about where it is.
const PASSES: usize = 12;
/// How many beginnings are tried for a whole closed outline.
const TRIES: usize = 4;

/// The places of a stretch that are certain on the new outline, in order: how far along the old one, which part of the new one, how
/// far along that. And how much (mm) of the stretch lies there as it did.
#[derive(Default)]
pub(super) struct Same {
    pub(super) places: Vec<(f64, usize, f64)>,
    pub(super) long: f64,
}

/// A place on both, counted along the stretch and along the parts of the new outline one after another.
#[derive(Clone, Copy, Debug)]
struct Pair {
    s: f64,
    t: f64,
    part: usize,
    /// A node of both, or an end of the stretch.
    sure: bool,
}

/// Where the counting of [`Pair`] begins: on the old outline, and for each part how far it counts from and where that is.
struct From {
    s: f64,
    parts: Vec<(f64, f64)>,
}

impl From {
    fn at(&self, p: &Pair) -> (f64, f64) {
        let (by, from) = self.parts[p.part];
        (self.s + p.s, from + p.t - by)
    }
}

impl Line<'_> {
    /// `s` counted from the start of the outline, once round at most.
    fn round(&self, s: f64) -> f64 {
        match self.closed() && self.len > 0.0 {
            true => s.rem_euclid(self.len),
            false => s,
        }
    }

    /// Every place within `within` (mm) of `p` on the stretch from `from` over `long`, one for each time the outline passes.
    pub(super) fn passes(&self, from: f64, long: f64, p: P, within: f64, out: &mut Vec<f64>) {
        let mut found: Vec<(f64, f64)> = vec![];
        let boxes = self.boxes.get_or_init(|| Boxes::of(&self.points));
        let end = from + long;
        let turns = match self.closed() {
            true => (from / self.len).floor() as i64..=(end / self.len).floor() as i64,
            false => 0..=0,
        };
        for by in turns.map(|k| k as f64 * self.len) {
            boxes.near(p, within, &mut |some| {
                let last = self.points.len().min(some.end + 1);
                for w in self.points[some.start..last].windows(2) {
                    let ((a, q), (b, r)) = (w[0], w[1]);
                    let (lo, hi) = (from.max(a + by), end.min(b + by));
                    if hi < lo || b <= a {
                        continue;
                    }
                    let at = |s: f64| lerp(q, r, (s - by - a) / (b - a));
                    let (t, there) = on_piece(at(lo), at(hi), p);
                    let (t, off) = (lo + t * (hi - lo), far(there, p));
                    if off > within {
                        continue;
                    }
                    match found.last_mut().filter(|f| t - f.0 <= 2.0 * within) {
                        Some(f) if off < f.1 => *f = (t, off),
                        Some(_) => {}
                        None => found.push((t, off)),
                    }
                }
            });
        }
        out.clear();
        out.extend(found.iter().map(|f| f.0));
    }

    /// `s`, or the node within `within` (mm) of it.
    fn at_node(&self, s: f64, within: f64) -> f64 {
        let at = self.round(s);
        let k = self.nodes.partition_point(|n| n.1 < at);
        let after = self.nodes.get(k).map_or(self.len, |n| n.1);
        let before = k.checked_sub(1).map_or(0.0, |k| self.nodes[k].1);
        let node = if after - at < at - before {
            after
        } else {
            before
        };
        match (node - at).abs() <= within {
            true => s + node - at,
            false => s,
        }
    }

    /// The edges that arrive and leave at `s`: the same one between two nodes.
    fn edges_at(&self, s: f64) -> [usize; 2] {
        let s = self.round(s);
        let s = if self.len - s < NO_LENGTH_MM && self.closed() {
            0.0
        } else {
            s
        };
        let last = self.nodes.len() - 1;
        let arrives = self.nodes.partition_point(|n| n.1 < s - NO_LENGTH_MM);
        let leaves = self.nodes.partition_point(|n| n.1 <= s + NO_LENGTH_MM);
        [arrives, leaves].map(|k| k.checked_sub(1).unwrap_or(last))
    }

    /// Whether no point is drawn between `s` and `long` further.
    fn is_straight(&self, s: f64, long: f64) -> bool {
        let s = self.round(s);
        let next = self.points.partition_point(|p| p.0 <= s + NO_LENGTH_MM);
        (self.points.get(next)).is_some_and(|p| p.0 >= s + long - NO_LENGTH_MM)
    }

    fn is_node(&self, s: f64) -> bool {
        let s = self.round(s);
        let k = self.nodes.partition_point(|n| n.1 < s - NO_LENGTH_MM);
        let there = self.nodes.get(k).map_or(self.len, |n| n.1);
        (there - s).abs() <= NO_LENGTH_MM
    }
}

impl Run {
    pub(super) fn same(&self, of: &Stretches) -> Same {
        let mut by = 0.0;
        let mut from = From {
            s: self.from,
            parts: vec![],
        };
        for part in &self.now {
            from.parts.push((by, part.from));
            by += part.long + 1.0;
        }
        let mut pairs = vec![];
        for (k, part) in self.now.iter().enumerate() {
            let there = [(0.0, 0.0), (self.long, part.long)];
            for ((s, t), _) in there.into_iter().zip(part.ends).filter(|e| e.1) {
                let (t, part) = (from.parts[k].0 + t, k);
                let sure = true;
                pairs.push(Pair { s, t, part, sure });
            }
        }
        let Some(to) = &self.to else {
            return self.taken(&from, &pairs, (0.0, (0..pairs.len()).collect()));
        };
        self.between(of, to, &from, &mut pairs);
        in_order(&mut pairs);
        let links = links(of, to, &from, &pairs);
        if !(of.both.is_empty() && of.old.closed() && of.new.closed()) {
            return self.taken(&from, &pairs, chain(&pairs, &links));
        }
        // round the whole outline, which can begin elsewhere now: from the longest stretch both have
        let mut long: Vec<(f64, usize)> = (links.iter().flatten()).map(|l| (l.1, l.0)).collect();
        if long.is_empty() {
            long.extend(
                (0..pairs.len())
                    .filter(|k| pairs[*k].sure)
                    .map(|k| (0.0, k)),
            );
        }
        long.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let most = covered(&pairs, &links);
        let mut best = Same::default();
        for (_, k) in long.into_iter().take(TRIES) {
            let first = pairs[k];
            let (old, new) = (of.old.len, of.new.len);
            let sure = true;
            let here = |p: &Pair| Pair {
                s: turn(p.s - first.s, old),
                t: turn(p.t - first.t, new),
                sure: p.sure,
                ..*p
            };
            let mut round: Vec<Pair> = pairs.iter().map(here).collect();
            round[k].sure = sure;
            let (s, t) = (old, new);
            round.push(Pair {
                s,
                t,
                part: 0,
                sure,
            });
            in_order(&mut round);
            let from = From {
                s: first.s,
                parts: vec![(0.0, first.t)],
            };
            let links = self::links(of, to, &from, &round);
            let mut found = chain(&round, &links);
            found.1.retain(|k| round[*k].s < old - NO_LENGTH_MM);
            let mut found = self.taken(&from, &round, found);
            for x in found.places.iter_mut().filter(|x| x.0 >= old) {
                (x.0, x.2) = (x.0 - old, x.2 - new);
            }
            found
                .places
                .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.total_cmp(&b.2)));
            if found.long > best.long || best.places.is_empty() {
                best = found;
            }
            if best.long >= most - ON_MM {
                break;
            }
        }
        best
    }

    fn taken(&self, from: &From, pairs: &[Pair], (long, kept): (f64, Vec<usize>)) -> Same {
        let place = |k: usize| {
            let (s, t) = from.at(&pairs[k]);
            (s, pairs[k].part, t)
        };
        let places = kept.into_iter().map(place).collect();
        Same { places, long }
    }

    /// The nodes of either outline between the ends with every place where they lie on the other one, when `to` took it along.
    fn between(&self, of: &Stretches, to: &Motion, from: &From, out: &mut Vec<Pair>) {
        let (old, new) = (&of.old, &of.new);
        let by = to.near();
        // the ends are there already; round a whole outline both are the same node, and one could be taken for the other
        let is_end = |ends: [bool; 2], from: f64, long: f64, s: f64| {
            ends[0] && s - from < NO_LENGTH_MM || ends[1] && from + long - s < NO_LENGTH_MM
        };
        let mut ends = [false; 2];
        for part in &self.now {
            ends = [ends[0] || part.ends[0], ends[1] || part.ends[1]];
        }
        let mut found = vec![];
        for s in inside(old, self.from, self.long) {
            if is_end(ends, self.from, self.long, s) {
                continue;
            }
            let p = to.of(old.at(s));
            for (k, part) in self.now.iter().enumerate() {
                new.passes(part.from, part.long, p, by[0], &mut found);
                found.truncate(if found.len() > PASSES { 0 } else { PASSES });
                out.extend(found.iter().map(|t| {
                    let end = part.from + part.long;
                    let t = new.at_node(*t, by[0]).clamp(part.from, end);
                    Pair {
                        s: s - self.from,
                        t: from.parts[k].0 + t - part.from,
                        part: k,
                        sure: new.is_node(t),
                    }
                }));
            }
        }
        for (k, part) in self.now.iter().enumerate() {
            for t in inside(new, part.from, part.long) {
                if is_end(part.ends, part.from, part.long, t) {
                    continue;
                }
                let Some(p) = to.back(new.at(t)) else {
                    continue;
                };
                old.passes(self.from, self.long, p, by[1], &mut found);
                found.truncate(if found.len() > PASSES { 0 } else { PASSES });
                out.extend(found.iter().map(|s| {
                    let end = self.from + self.long;
                    let s = old.at_node(*s, by[1]).clamp(self.from, end);
                    Pair {
                        s: s - self.from,
                        t: from.parts[k].0 + t - part.from,
                        part: k,
                        sure: old.is_node(s),
                    }
                }));
            }
        }
    }
}

/// `by` counted on a round of `len`, where a hair before the beginning is the beginning.
fn turn(by: f64, len: f64) -> f64 {
    let by = by.rem_euclid(len);
    if len - by < NO_LENGTH_MM {
        0.0
    } else {
        by
    }
}

fn in_order(pairs: &mut Vec<Pair>) {
    pairs.sort_by(|a, b| a.s.total_cmp(&b.s).then(a.t.total_cmp(&b.t)));
    pairs.dedup_by(|a, b| {
        let same = (a.s - b.s).abs() < NO_LENGTH_MM && (a.t - b.t).abs() < NO_LENGTH_MM;
        b.sure |= same && a.sure;
        same
    });
}

/// For each pair the one before it on the same edge of both outlines, when both run the same way from there, and how long that is.
fn links(of: &Stretches, to: &Motion, from: &From, pairs: &[Pair]) -> Vec<Option<(usize, f64)>> {
    let mut left: HashMap<(usize, usize, usize), usize> = HashMap::with_capacity(pairs.len());
    let near = to.near()[0];
    let mut one = |(k, p): (usize, &Pair)| {
        let (s, t) = from.at(p);
        let ([a, b], [c, d]) = (of.old.edges_at(s), of.new.edges_at(t));
        let link = left.get(&(p.part, a, c)).copied().filter(|&k| {
            let was = &pairs[k];
            let (long, now) = (p.s - was.s, p.t - was.t);
            let (s, t) = from.at(was);
            let there = |f: &f64| {
                let p = to.of(of.old.at(s + f * long));
                of.new.on(of.new.round(t), now, p, near).is_some()
            };
            // between two straight pieces with the ends on each other all of it is
            let straight = || of.old.is_straight(s, long) && of.new.is_straight(t, now);
            let runs = long > NO_LENGTH_MM && now > NO_LENGTH_MM;
            runs && (straight() || [0.5, 0.25, 0.75].iter().all(there))
        });
        left.insert((p.part, b, d), k);
        link.map(|k| (k, p.s - pairs[k].s))
    };
    pairs.iter().enumerate().map(&mut one).collect()
}

/// How much of the old stretch has a link: no answer can have more.
fn covered(pairs: &[Pair], links: &[Option<(usize, f64)>]) -> f64 {
    let mut all: Vec<(f64, f64)> = (links.iter().zip(pairs))
        .filter_map(|(l, p)| Some((pairs[(*l)?.0].s, p.s)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut end, mut sum) = (0.0, 0.0);
    for (a, b) in all {
        sum += (b - a.max(end)).max(0.0);
        end = b.max(end);
    }
    sum
}

/// The pairs that are in order on both outlines and have the most length in common, and that length. A pair without a link is only
/// among them when it is sure.
fn chain(pairs: &[Pair], links: &[Option<(usize, f64)>]) -> (f64, Vec<usize>) {
    let mut ranks: Vec<f64> = pairs.iter().map(|p| p.t).collect();
    ranks.sort_by(f64::total_cmp);
    // the best end so far of a chain up to each rank, in a tree of partial maxima
    let mut tree: Vec<(f64, Option<usize>)> = vec![(0.0, None); pairs.len() + 1];
    let mut found: Vec<(f64, Option<usize>, bool)> = Vec::with_capacity(pairs.len());
    for (k, p) in pairs.iter().enumerate() {
        let rank = ranks.partition_point(|t| *t < p.t) + 1;
        let (mut long, mut before) = (0.0, None);
        let mut r = rank;
        while r > 0 {
            if tree[r].0 > long {
                (long, before) = tree[r];
            }
            r &= r - 1;
        }
        let mut linked = false;
        if let Some((from, by)) = links[k] {
            if found[from].0 + by >= long {
                (long, before, linked) = (found[from].0 + by, Some(from), true);
            }
        }
        long += if p.sure { NODE } else { 0.0 };
        found.push((long, before, linked));
        let mut r = rank;
        while r < tree.len() {
            if long > tree[r].0 {
                tree[r] = (long, Some(k));
            }
            r += r & r.wrapping_neg();
        }
    }
    let mut best = 0.0;
    let mut at = None;
    for (k, f) in found.iter().enumerate() {
        if f.0 >= best {
            (best, at) = (f.0, Some(k));
        }
    }
    let mut kept = vec![];
    let mut held = false;
    while let Some(k) = at {
        let (_, before, linked) = found[k];
        if held || linked || pairs[k].sure {
            kept.push(k);
        }
        (at, held) = (before, linked);
    }
    kept.reverse();
    (best, kept)
}
