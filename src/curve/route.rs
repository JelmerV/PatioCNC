//! What became of each part of an outline that was cut or had something put in its place: the edit knows it, so it is never looked for,
//! as an outline can pass one spot more than once.
use super::corners::{at_len, seg_len};
use super::nodes::nearest_on;
use super::{dist, Along, Contour, MIN_LEN_MM};

/// Places of two outlines that are the same ones, in the order of both. Between two of them the one goes along with the other: by the
/// parameter on one segment each, as that of a part of a segment is, and else by length.
#[derive(Clone, Debug, Default)]
pub struct Knots(pub(super) Vec<[Along; 2]>);

/// A parameter this much smaller than the one before is a rounding, and no new round.
const ROUNDING: f64 = 1e-6;

/// A place as one number, in segments from the start.
fn order(at: &Along) -> f64 {
    at.seg as f64 + at.t
}

/// The place `s` segments from the start of `c`, or that many rounds further.
fn along(c: &Contour, s: f64) -> Along {
    let segs = c.segs.len();
    let s = match c.closed {
        true => s.rem_euclid(segs as f64),
        false => s.clamp(0.0, segs as f64),
    };
    let seg = (s as usize).min(segs - 1);
    let t = (s - seg as f64).min(1.0);
    Along { seg, t }
}

/// Whether one segment has both.
fn on_one(a: f64, b: f64) -> bool {
    b <= a.floor() + 1.0
}

/// How long (mm) `c` is from `a` to `b`, counted in segments and over the start of a closed one.
fn length(c: &Contour, a: f64, b: f64) -> f64 {
    let segs = c.segs.len();
    let (first, last) = (a.floor() as usize, b.ceil() as usize);
    let one = |k: usize| {
        let (from, s) = (c.seg_from(k % segs), &c.segs[k % segs]);
        let to = |x: f64| seg_len(from, s, (x - k as f64).clamp(0.0, 1.0));
        to(b) - to(a)
    };
    (first..last).map(one).sum()
}

/// The place `want` mm on from `a`, and no farther than `b`.
fn after(c: &Contour, a: f64, b: f64, want: f64) -> f64 {
    let segs = c.segs.len();
    let (mut left, mut at) = (want, a);
    while at < b {
        let k = at.floor();
        let end = b.min(k + 1.0);
        let long = length(c, at, end);
        if left < long {
            let (from, s) = (c.seg_from(k as usize % segs), &c.segs[k as usize % segs]);
            let before = seg_len(from, s, at - k);
            return (k + at_len(from, s, seg_len(from, s, 1.0), before + left)).min(end);
        }
        (left, at) = (left - long, end);
    }
    b
}

impl Contour {
    /// The share of the length of segment `seg` that is before the parameter `t`.
    pub(crate) fn share_at(&self, Along { seg, t }: Along) -> f64 {
        let (from, s) = (self.seg_from(seg), &self.segs[seg]);
        let whole = seg_len(from, s, 1.0);
        match whole > 0.0 && t > 0.0 && t < 1.0 {
            true => (seg_len(from, s, t) / whole).clamp(0.0, 1.0),
            false => t,
        }
    }

    /// The place with the share `share` of the length of segment `seg` before it.
    pub(crate) fn at_share(&self, seg: usize, share: f64) -> Along {
        let (from, s) = (self.seg_from(seg), &self.segs[seg]);
        let whole = seg_len(from, s, 1.0);
        let t = match whole > 0.0 {
            true => at_len(from, s, whole, share * whole),
            false => share,
        };
        Along { seg, t }
    }
}

impl Knots {
    /// Counted on and on, so that both only go up, and a round of a closed outline from the first to the first again.
    fn unrolled(&self, outlines: [&Contour; 2]) -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = Vec::with_capacity(self.0.len() + 1);
        let round = outlines.map(|c| c.segs.len() as f64);
        for knot in &self.0 {
            let mut at = [order(&knot[0]), order(&knot[1])];
            if let Some(last) = out.last() {
                for k in 0..2 {
                    while outlines[k].closed && at[k] < last[k] - ROUNDING {
                        at[k] += round[k];
                    }
                    at[k] = at[k].max(last[k]);
                }
            }
            out.push(at);
        }
        if let Some(first) = out.first().copied().filter(|_| outlines[0].closed) {
            out.push([first[0] + round[0], first[1] + round[1]]);
        }
        out
    }

    /// What takes places of the first of `outlines` to the second, or back when `back` is set.
    pub(crate) fn way<'a>(&self, outlines: [&'a Contour; 2], back: bool) -> Way<'a> {
        let mut knots = self.unrolled(outlines);
        let [a, b] = outlines;
        if back {
            knots.iter_mut().for_each(|k| k.swap(0, 1));
        }
        Way {
            knots,
            from: if back { b } else { a },
            to: if back { a } else { b },
        }
    }

    /// These from `first` to `mid`, and then `next`, which are from that to `last`.
    pub(crate) fn then(&self, next: &Knots, [first, mid, last]: [&Contour; 3]) -> Knots {
        let (on, back) = (next.way([mid, last], false), self.way([first, mid], true));
        let own = self.0.iter().map(|[a, b]| [*a, on.place(*b).0]);
        let own: Vec<[Along; 2]> = own.collect();
        let new = next.0.iter().map(|[a, b]| [back.place(*a).0, *b]);
        // in the order of the last outline, and of the first where that is one place
        let begin = own.first().or(next.0.first());
        let begin = begin.map_or([0.0; 2], |k| [order(&k[0]), order(&k[1])]);
        let round = [first, last].map(|c| c.segs.len() as f64);
        let key = |k: &[Along; 2]| {
            let at = [0, 1].map(|i| {
                let by = order(&k[i]) - begin[i];
                match first.closed && by < -ROUNDING {
                    true => by + round[i],
                    false => by,
                }
            });
            (at[1], at[0])
        };
        let mut all: Vec<[Along; 2]> = own.into_iter().chain(new).collect();
        all.sort_by(|a, b| {
            let (a, b) = (key(a), key(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        all.dedup();
        Knots(all)
    }

    /// The same for both outlines run through the other way, from the same first node each.
    pub(crate) fn turned(&self, outlines: [&Contour; 2]) -> Knots {
        let turn = |c: &Contour, at: Along| along(c, c.segs.len() as f64 - order(&at));
        let one = |[a, b]: &[Along; 2]| [turn(outlines[0], *a), turn(outlines[1], *b)];
        Knots(self.0.iter().rev().map(one).collect())
    }

    /// The same when the second outline begins at its node `first`; it has `count`.
    pub(super) fn begun_at(&self, first: usize, count: usize) -> Knots {
        let one = |[was, now]: &[Along; 2]| {
            let seg = (now.seg + count - first) % count;
            [*was, Along { seg, ..*now }]
        };
        Knots(self.0.iter().map(one).collect())
    }
}

/// See [`Knots::way`].
pub(crate) struct Way<'a> {
    knots: Vec<[f64; 2]>,
    from: &'a Contour,
    to: &'a Contour,
}

impl Way<'_> {
    /// [`Way::place`], and from a part that was cut off to the nearest of what is in the place of that part: a relief takes what was
    /// beside its corner no farther than it has to. Only that part is looked at, and not what else of the outline comes near. What was
    /// on a segment of which nothing is left is gone.
    pub(crate) fn place_near(&self, at: Along) -> (Along, bool) {
        let (now, gone) = self.place(at);
        let p = self.from.eval(at.seg, at.t);
        let off = |now: Along| Some(dist(p?, self.to.eval(now.seg, now.t)?));
        if off(now).is_none_or(|d| d <= MIN_LEN_MM) {
            return (now, gone);
        }
        let Some((a, b)) = self.cut_part(&at) else {
            return (now, gone);
        };
        let segs = self.to.segs.len();
        let near = (a.floor() as usize..b.ceil() as usize).filter_map(|k| {
            let (seg, whole) = (k % segs, k as f64);
            let t = nearest_on(self.to.seg_from(seg), &self.to.segs[seg], p?).0;
            let t = t.clamp((a - whole).max(0.0), (b - whole).min(1.0));
            let at = Along { seg, t };
            Some((at, off(at)?))
        });
        let near = near.min_by(|a, b| a.1.total_cmp(&b.1));
        (near.map_or(now, |n| n.0), gone || !self.has(at.seg))
    }

    /// What is in the place of the part that was cut off and had the place `at`: from and to where on the other outline.
    fn cut_part(&self, at: &Along) -> Option<(f64, f64)> {
        let mut s = order(at);
        if self.from.closed && s < self.knots.first()?[0] {
            s += self.from.segs.len() as f64;
        }
        let k = self.knots.partition_point(|k| k[0] <= s).checked_sub(1)?;
        let (mut first, mut last) = (k, k + 1);
        // (one relief that was made after another cut it in two)
        while first > 0 && !self.is_still(first - 1, 0.0, f64::INFINITY) {
            first -= 1;
        }
        while last + 1 < self.knots.len() && !self.is_still(last, 0.0, f64::INFINITY) {
            last += 1;
        }
        Some((self.knots[first][1], self.knots.get(last)?[1]))
    }

    /// Whether anything is left of segment `seg` where it was.
    fn has(&self, seg: usize) -> bool {
        let segs = self.from.segs.len() as f64;
        let mut starts = [seg as f64, seg as f64 + segs].into_iter();
        let parts = self.knots.len().saturating_sub(1);
        starts.any(|from| (0..parts).any(|k| self.is_still(k, from, from + 1.0)))
    }

    /// Whether the part after knot `k`, as far as it is between `from` and `to`, is there and where it was.
    fn is_still(&self, k: usize, from: f64, to: f64) -> bool {
        let (lo, hi) = (self.knots[k][0].max(from), self.knots[k + 1][0].min(to));
        if hi <= lo || length(self.from, lo, hi) <= MIN_LEN_MM {
            return false;
        }
        let mid = along(self.from, (lo + hi) / 2.0);
        let now = self.place(mid).0;
        let (p, q) = (self.from.eval(mid.seg, mid.t), self.to.eval(now.seg, now.t));
        p.zip(q).is_some_and(|(p, q)| dist(p, q) <= MIN_LEN_MM)
    }

    /// Where the place `at` went, and whether what it was on is gone: then that is the nearest that is left.
    pub(crate) fn place(&self, at: Along) -> (Along, bool) {
        let Some(first) = self.knots.first() else {
            return (at, false);
        };
        let mut s = order(&at);
        if self.from.closed && s < first[0] {
            s += self.from.segs.len() as f64;
        }
        let k = self.knots.partition_point(|k| k[0] <= s);
        let (Some(p), Some(q)) = (
            k.checked_sub(1).map(|k| self.knots[k]),
            self.knots.get(k).copied(),
        ) else {
            let end = if k == 0 { first } else { &self.knots[k - 1] };
            return (along(self.to, end[1]), false);
        };
        let (from, to) = (self.from, self.to);
        if s == p[0] {
            return (along(to, p[1]), false);
        }
        if p[1] == q[1] {
            let gone = length(from, p[0], q[0]) > MIN_LEN_MM;
            return (along(to, p[1]), gone);
        }
        let on = match on_one(p[0], q[0]) && on_one(p[1], q[1]) {
            true => p[1] + (s - p[0]) / (q[0] - p[0]) * (q[1] - p[1]),
            false => {
                let whole = length(from, p[0], q[0]);
                let share = match whole > 0.0 {
                    true => length(from, p[0], s) / whole,
                    false => 0.0,
                };
                after(to, p[1], q[1], share * length(to, p[1], q[1]))
            }
        };
        (along(to, on), false)
    }
}

/// The outline that one was made from with parts of it cut away, and what became of each part.
#[derive(Clone, Debug)]
pub struct Route {
    pub(crate) source: Contour,
    pub(crate) knots: Knots,
    /// Whether what was on a part that was cut off goes to the nearest of what is there now, and not by length ([`Way::place_near`]).
    pub(crate) near: bool,
}

impl Route {
    /// With both run through the other way; `made` is the other one.
    pub(crate) fn turned(&self, made: &Contour) -> Route {
        Route {
            knots: self.knots.turned([&self.source, made]),
            source: self.source.reversed().0,
            near: self.near,
        }
    }
}
