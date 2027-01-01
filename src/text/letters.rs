//! Which letter each outline of a text is of, and which outlines stay when the text is set again with other words or in another font
//! (rule 5 of contract 7, `docs/plans/all-curves.md`).
use crate::clip::Path;
use crate::ids::ObjectId;
use crate::model::{LoopData, Points, ProjectData};
use crate::shapes::keep::Succession;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The outline of a text a shape is. Its maker gives it, and it says nothing on a shape that is in no text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Letter {
    /// The letter it is of, counted from 0 in the words without their spaces.
    pub at: u32,
    /// How many letters after that one it is of too: letters that touch are one outline.
    #[serde(default, skip_serializing_if = "none")]
    pub more: u32,
    /// Its turn among the outlines of that letter, or among the holes, from the bottom up; of a single-line font, among the strokes in
    /// the order the font has them.
    #[serde(default, skip_serializing_if = "none")]
    pub nth: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hole: bool,
    /// It is of the shadow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadow: bool,
}

fn none(n: &u32) -> bool {
    *n == 0
}

/// The lines of `text`, each letter with its number ([`Letter::at`]).
pub(crate) fn lines(text: &str) -> Vec<Vec<(char, u32)>> {
    let mut next = 0;
    let mut own = |c: char| {
        let at = next;
        next += u32::from(!c.is_whitespace());
        (c, at)
    };
    text.lines()
        .map(|l| l.chars().map(&mut own).collect())
        .collect()
}

/// Which letter each of the outlines `merged` is of, that were made of the outlines `glyphs` with the letter of each. None for one with
/// no point of a letter.
pub(super) fn of_outlines(merged: &[Path], glyphs: &[(u32, Path)]) -> Vec<Option<Letter>> {
    let mut whose: HashMap<[i64; 2], (u32, u32)> = HashMap::new();
    for (at, p) in glyphs
        .iter()
        .flat_map(|(at, path)| path.iter().map(move |p| (*at, *p)))
    {
        let has = whose.entry(p).or_insert((at, at));
        *has = (has.0.min(at), has.1.max(at));
    }
    let mut out: Vec<Option<Letter>> = (merged.iter())
        .map(|path| {
            let own = path.iter().filter_map(|p| whose.get(p));
            let (from, to) = own.fold((u32::MAX, 0), |(a, b), w| (a.min(w.0), b.max(w.1)));
            (from <= to).then(|| Letter {
                at: from,
                more: to - from,
                hole: crate::clip::area(path) < 0.0,
                ..Letter::default()
            })
        })
        .collect();
    // from the bottom up, and side by side from the left
    let low = |path: &Path| {
        let least = |k: usize| path.iter().map(|p| p[k]).min().unwrap_or(0);
        (least(1), least(0))
    };
    let mut order: Vec<usize> = (0..merged.len()).collect();
    order.sort_by_cached_key(|&k| low(&merged[k]));
    let mut before: HashMap<Letter, u32> = HashMap::new();
    for k in order {
        if let Some(l) = &mut out[k] {
            let nth = before.entry(*l).or_default();
            l.nth = *nth;
            *nth += 1;
        }
    }
    out
}

/// Where the letters of the words `old` are in `new`: matched from the front, and then from the back.
fn stays(old: &str, new: &str) -> impl Fn(u32) -> Option<u32> {
    let letters = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let (old, new) = (letters(old), letters(new));
    let alike = |a: &mut dyn Iterator<Item = (&char, &char)>| a.take_while(|(a, b)| a == b).count();
    let front = alike(&mut old.iter().zip(&new));
    let left = old.len().min(new.len()) - front;
    let back = alike(&mut old.iter().rev().zip(new.iter().rev()).take(left));
    let (n, m) = (old.len(), new.len());
    move |k| match k as usize {
        k if k < front => Some(k as u32),
        k if k < n && k >= n - back => Some((m - (n - k)) as u32),
        _ => None,
    }
}

/// The outlines `new` of the words `words.1` in the place of the shapes `own` of the words `words.0`: one that stays is the shape it was
/// with a new outline, and has its id. The others have none; they are cut and drawn as the one that was there, or else as the first.
pub(crate) fn again(own: &[&LoopData], words: (&str, &str), new: Vec<LoopData>) -> Vec<LoopData> {
    let Some(first) = own.first() else {
        return new;
    };
    let to = stays(words.0, words.1);
    let now = |l: &Letter| {
        // letters that touch stay when all of them do, next to each other
        let at = to(l.at)?;
        (0..=l.more)
            .all(|k| to(l.at + k) == Some(at + k))
            .then_some(Letter { at, ..*l })
    };
    // a PutiaCNC file does not say which outline is which: with as many of them they are the same ones
    let by_turn = own.len() == new.len() && own.iter().all(|l| l.letter.is_none());
    let mut stay: HashMap<Letter, &LoopData> = HashMap::new();
    for l in own {
        if let Some(letter) = l.letter.as_ref().and_then(now) {
            stay.entry(letter).or_insert(l);
        }
    }
    let make = |(k, l): (usize, LoopData)| {
        let was = match by_turn {
            true => Some(own[k]),
            false => l.letter.as_ref().and_then(|x| stay.get(x).copied()),
        };
        let like = was.or_else(|| {
            own.iter()
                .copied()
                .find(|o| l.letter.is_some() && o.letter == l.letter)
        });
        let like = like.unwrap_or(first);
        let made = LoopData {
            pts: was.map_or_else(|| l.pts.clone(), |was| points(was, &l)),
            c: l.c,
            rc: l.rc,
            cr: l.cr,
            el: l.el,
            pt: l.pt,
            letter: l.letter,
            fj: None,
            fillet: None,
            cv: None,
            ..like.clone()
        };
        match was {
            Some(_) => made,
            None => LoopData {
                id: ObjectId::NONE,
                name: String::new(),
                start: None,
                ..made
            },
        }
    };
    new.into_iter().enumerate().map(make).collect()
}

/// How far apart, as a part of the length, two points may be for the same point of a letter: one that is bent along another path.
const BENT: f64 = 0.02;
/// And how far (1/1000 mm) for that of one that is not bent. A font draws its points about 0.12 mm apart.
const SAME: f64 = 40.0;

/// The points of `new`, an outline that a font has made in the place of `old`: the first point of the one is that of the other, and
/// everything else keeps its share of the way round from there. Points of the same letter in the same font are the same ones.
fn points(old: &LoopData, new: &LoopData) -> Points {
    let (a, b) = (Made::of(old), Made::of(new));
    let nodes = match old.is_native() {
        true => vec![],
        false => a.same(&b),
    };
    let nodes = match nodes.is_empty() {
        true => {
            let first = a.order.first().zip(b.order.first());
            let last = a.order.last().zip(b.order.last());
            let last = last.filter(|_| !old.closed() && a.order.len() > 1);
            (first.into_iter().chain(last))
                .map(|(a, b)| (*a, *b))
                .collect()
        }
        false => nodes,
    };
    let mut out = new.pts.clone();
    let (n, m) = (a.order.len(), b.order.len());
    out.renumber((old.numbers()).made_again(n, m, nodes, a.backwards != b.backwards));
    out
}

/// The nodes of an outline as its maker made them, whichever way it was turned since.
struct Made {
    backwards: bool,
    /// Their places in the outline, from the first one made.
    order: Vec<usize>,
    /// How far along each is, as a part of the length.
    shares: Vec<f64>,
    /// The length (1/1000 mm).
    long: f64,
}

impl Made {
    /// The points this has in common with `new`; none when that is another letter, or from another font.
    fn same(&self, new: &Made) -> Vec<(usize, usize)> {
        let (a, b) = (&self.shares, &new.shares);
        let near = SAME / new.long;
        // (an edge can be twice as long, where a point between two others in line was left out)
        let edge = |v: &[f64], k: usize| v.get(k + 1).unwrap_or(&1.0) - v[k];
        let alike = |k: usize| {
            let (x, y) = (edge(a, k), edge(b, k));
            (a[k] - b[k]).abs() < BENT && (x - y).abs() < near / 4.0 + 0.4 * x.max(y)
        };
        if a.len() == b.len() && (0..a.len()).all(alike) {
            let all = self.order.iter().zip(&new.order);
            return all.map(|(a, b)| (*a, *b)).collect();
        }
        let mut pairs = vec![];
        let (mut i, mut k) = (0, 0);
        while i < a.len() && k < b.len() {
            let off = a[i] - b[k];
            if off.abs() < near {
                pairs.push((self.order[i], new.order[k]));
            }
            i += usize::from(off < near);
            k += usize::from(off > -near);
        }
        if 10 * pairs.len() < 9 * a.len().max(b.len()) {
            pairs.clear();
        }
        pairs
    }

    fn of(l: &LoopData) -> Self {
        let nodes = l.nodes();
        let n = nodes.len();
        let backwards = l.numbers().backwards(n);
        let first = (0..n).min_by_key(|&k| l.numbers().at(k)).unwrap_or(0);
        let order: Vec<usize> = (0..n)
            .map(|k| match backwards {
                true => (first + n - k) % n,
                false => (first + k) % n,
            })
            .collect();
        let far = |a: usize, b: usize| {
            let (p, q) = (nodes[a], nodes[b]);
            ((p[0] - q[0]) as f64).hypot((p[1] - q[1]) as f64)
        };
        let mut long = 0.0;
        let mut shares = vec![0.0; n.min(1)];
        for w in order.windows(2) {
            long += far(w[0], w[1]);
            shares.push(long);
        }
        if let (true, Some(a), Some(b)) = (l.closed(), order.first(), order.last()) {
            long += far(*b, *a);
        }
        let long = f64::max(long, 1.0);
        shares.iter_mut().for_each(|s| *s /= long);
        Self {
            backwards,
            order,
            shares,
            long,
        }
    }
}

/// Puts the outlines `made` ([`again`]) of the text group `gid` on the drawing `d`: each that stays where it was, and the new ones after
/// the last. The tabs and starts of those that stay go along. Returns their ids.
pub(crate) fn put(d: &mut ProjectData, gid: i64, made: Vec<LoopData>) -> Vec<ObjectId> {
    let (stay, new): (Vec<_>, Vec<_>) = made.into_iter().partition(|l| l.id.is_real());
    let mut stay: HashMap<ObjectId, LoopData> = stay.into_iter().map(|l| (l.id, l)).collect();
    let own = |l: &LoopData| l.grp == Some(gid);
    let gone = |l: &LoopData| own(l) && !stay.contains_key(&l.id);
    let gone: Vec<ObjectId> = d.loops.iter().filter(|l| gone(l)).map(|l| l.id).collect();
    crate::shapes::tabs_drop(&mut d.ops, &gone);
    let mut at = d
        .loops
        .iter()
        .rposition(own)
        .map_or(d.loops.len(), |k| k + 1);
    at -= gone.len();
    d.loops.retain(|l| !gone.contains(&l.id));
    let mut kept = Succession::default();
    for slot in &mut d.loops {
        if let Some(l) = stay.remove(&slot.id) {
            kept.replace(slot, l);
        }
    }
    let n = new.len();
    crate::shapes::with_fresh_ids(d, |d| drop(d.loops.splice(at..at, new)));
    kept.carry(d);
    let fresh = at..at + n;
    let ids = (d.loops.iter().enumerate()).filter(|(k, l)| own(l) || fresh.contains(k));
    ids.map(|(_, l)| l.id).collect()
}

#[cfg(test)]
mod tests;
