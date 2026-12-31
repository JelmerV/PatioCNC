//! Where each place has to be after an edit, worked out from the outlines alone: contract 7, "What is kept", of
//! `docs/plans/all-curves.md`. Nothing here asks the project how it stores a place.
use super::seen::{far, Line, Maker, Seen, P};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::selection::Selection;
use std::collections::{BTreeMap, BTreeSet};

/// How far (mm) a place may be from where it was, on an edge that is as it was: the points of a shape in a turned group are rounded.
const SAME: f64 = 0.007;
/// And on an edge that changed: a curve and the polyline of it differ a little in length.
const CHANGED: f64 = 0.05;
/// And on a copy, wherever it lies: only a chain of short lines is measured there.
const COPY: f64 = 0.012;
/// Two tabs this near each other are one.
const ONE: f64 = 0.011;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The shapes go on under their ids.
    Same,
    /// Groups change: a shape is found again by where it lies.
    Found,
    /// The same, and there may be fewer or more of them, each new one a copy of one that was there.
    Copies,
}

/// Where a place of a shape goes.
pub type To = Box<dyn Fn(&Seen, P) -> P>;

/// What an edit did to the outlines.
pub struct Did {
    pub how: How,
    /// Where it put a node of a shape.
    pub to: To,
    /// The shapes and groups it took away, which is what was asked for.
    pub gone: Selection,
    /// The new shapes are pieces of this one, which may be one of them.
    pub pieces: Option<ObjectId>,
    /// The outlines were opened and closed again: a tab waited, and the start is automatic again.
    pub opened: bool,
    /// It made linked outlines again from other settings.
    pub remade: bool,
    /// How many places the user set or took away with it.
    pub set: usize,
    /// It said something.
    pub said: bool,
    /// Its faults count under this name when it is not the command's.
    pub name: Option<&'static str>,
}

impl Did {
    fn new(how: How) -> Self {
        Self {
            how,
            to: Box::new(|_, p| p),
            gone: Selection::new(),
            pieces: None,
            opened: false,
            remade: false,
            set: 0,
            said: false,
            name: None,
        }
    }
    /// It changed outlines, or nothing.
    pub fn edit() -> Self {
        Self::new(How::Same)
    }
    /// It changed groups, and moved nothing.
    pub fn regrouped() -> Self {
        Self::new(How::Found)
    }
    pub fn copied() -> Self {
        Self::new(How::Copies)
    }
    /// The nodes of the shapes `of` accepts went to `to`.
    pub fn moved(of: impl Fn(&Seen) -> bool + 'static, to: impl Fn(P) -> P + 'static) -> Self {
        Self {
            to: Box::new(move |s, p| if of(s) { to(p) } else { p }),
            ..Self::edit()
        }
    }
    pub fn gone(self, gone: Selection) -> Self {
        Self { gone, ..self }
    }
    pub fn pieces_of(id: ObjectId) -> Self {
        Self {
            pieces: Some(id),
            ..Self::edit()
        }
    }
    pub fn opened(self) -> Self {
        Self {
            opened: true,
            ..self
        }
    }
    pub fn remade(self) -> Self {
        Self {
            remade: true,
            ..self
        }
    }
    pub fn sets(self, set: usize) -> Self {
        Self { set, ..self }
    }
    pub fn named(self, name: &'static str) -> Self {
        Self {
            name: Some(name),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    Tab,
    Start,
    Corner,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wrong {
    Lost,
    Misplaced,
    /// It is there and should not be.
    Extra,
    /// The place went or moved to another edge without a message.
    Silent,
}

#[derive(Clone, Debug)]
pub struct Fault {
    pub what: What,
    pub wrong: Wrong,
    /// What made the outline again, when it was not the edit itself.
    pub made: Option<Maker>,
    pub text: String,
}

/// Where a place of an outline is on what it became.
enum Now {
    /// Here, this exactly, and whether that is another edge than before.
    At(P, f64, bool),
    Gone,
}

/// One outline and what it became, with the places known to be the same ones, in order: how far along each.
struct Follow<'a> {
    old: &'a Line,
    new: Line,
    pairs: Vec<(f64, f64)>,
    to: &'a dyn Fn(P) -> P,
}

impl<'a> Follow<'a> {
    fn new(old: &'a Line, new: &Line, to: &'a dyn Fn(P) -> P) -> Self {
        let moved = old.moved(to);
        let turned = if old.closed && new.closed {
            moved.area() * new.area() < 0.0
        } else {
            let (p, n) = (moved.pts[0], new.pts.len() - 1);
            !old.closed && !new.closed && far(p, new.pts[n]) + 1e-6 < far(p, new.pts[0])
        };
        let new = if turned { new.reversed() } else { new.clone() };
        let mut pairs = vec![];
        let count = old.nodes.len();
        for k in 0..count {
            let (p, s) = old.node(k);
            let (t, off) = new.on(to(p));
            if off <= SAME {
                pairs.push((s, t));
            }
        }
        let still = (0..count).all(|k| far(to(old.node(k).0), old.node(k).0) < 1e-9);
        if pairs.len() < count && count == new.nodes.len() {
            pairs = Self::by_number(old, &new, to);
        } else if still {
            for k in 0..new.nodes.len() {
                let (p, t) = new.node(k);
                let (s, off) = old.on(p);
                if off <= SAME / 2.0 {
                    pairs.push((s, t));
                }
            }
        }
        let mut out = Self {
            old,
            new,
            pairs,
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
            if on >= -1e-9 && gone + on <= b + 1e-6 {
                gone += on;
                kept.push((s, t));
            }
        }
        self.pairs = kept;
    }

    fn now(&self, p: P) -> Now {
        let s = self.old.on(p).0;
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
            return Now::At(self.new.at(from.1), CHANGED, true);
        }
        let place = |f: f64| self.new.at(from.1 + f * dt);
        let was = |f: f64| (self.to)(self.old.at(from.0 + f * ds));
        let as_it_was = [0.25, 0.5, 0.75]
            .iter()
            .all(|f| far(place(*f), was(*f)) < SAME);
        let f = ((s - from.0) / ds).clamp(0.0, 1.0);
        match as_it_was {
            true => Now::At((self.to)(p), SAME, false),
            false => Now::At(place(f), CHANGED, false),
        }
    }

    fn unchanged(&self) -> bool {
        let count = self.old.nodes.len();
        count == self.new.nodes.len()
            && (0..count).all(|k| self.new.on((self.to)(self.old.node(k).0)).1 < SAME)
            && (self.old.len() - self.new.len()).abs() < 0.01
    }
}

/// The places that should be on one outline, and which are there.
#[derive(Default)]
struct Wanted {
    tabs: Vec<(OperationId, P, f64)>,
    start: Option<(P, f64)>,
    corners: Vec<(P, f64)>,
}

fn name(s: &Seen) -> String {
    format!(
        "shape {} in {:?} #{}",
        s.shape.get(),
        s.within.map(|i| i.get()),
        s.nth
    )
}

impl Wanted {
    fn check(&self, a: &Seen, ops: &BTreeSet<OperationId>, made: Option<Maker>) -> Vec<Fault> {
        let mut bad = vec![];
        let mut fault = |what, wrong, text: String| {
            bad.push(Fault {
                what,
                wrong,
                made,
                text: format!("{}: {text}", name(a)),
            });
        };
        let mut there: Vec<&(OperationId, P)> =
            a.tabs.iter().filter(|t| ops.contains(&t.0)).collect();
        let mut missing: Vec<&(OperationId, P, f64)> = vec![];
        let mut met: Vec<(OperationId, P)> = vec![];
        for w in &self.tabs {
            let near = |t: &&(OperationId, P)| t.0 == w.0 && far(t.1, w.1) <= w.2;
            match there.iter().position(near) {
                Some(k) => met.push(*there.swap_remove(k)),
                None if met.iter().any(|t| t.0 == w.0 && far(t.1, w.1) <= ONE + w.2) => {}
                None => missing.push(w),
            }
        }
        for w in missing {
            let by = |t: &&(OperationId, P)| far(t.1, w.1);
            let same = there.iter().enumerate().filter(|(_, t)| t.0 == w.0);
            match same.min_by(|x, y| by(x.1).total_cmp(&by(y.1))).map(|x| x.0) {
                Some(k) => {
                    let t = there.swap_remove(k);
                    let text = format!("{:.3} mm off, wanted {:.3?}", far(t.1, w.1), w.1);
                    fault(What::Tab, Wrong::Misplaced, text);
                }
                None => fault(What::Tab, Wrong::Lost, format!("wanted at {:.3?}", w.1)),
            }
        }
        for t in there {
            fault(What::Tab, Wrong::Extra, format!("at {:.3?}", t.1));
        }
        match (self.start, a.start) {
            (Some((w, tol)), Some(is)) if far(w, is) > tol => {
                let text = format!("{:.3} mm off, wanted {w:.3?}", far(w, is));
                fault(What::Start, Wrong::Misplaced, text);
            }
            (Some((w, _)), None) => fault(What::Start, Wrong::Lost, format!("wanted at {w:.3?}")),
            (None, Some(is)) => fault(What::Start, Wrong::Extra, format!("at {is:.3?}")),
            _ => {}
        }
        let mut there = a.corners.clone();
        for (w, tol) in &self.corners {
            match there.iter().position(|c| far(*c, *w) <= *tol) {
                Some(k) => {
                    there.swap_remove(k);
                }
                None => fault(What::Corner, Wrong::Lost, format!("wanted at {w:.3?}")),
            }
        }
        for c in there {
            fault(What::Corner, Wrong::Extra, format!("at {c:.3?}"));
        }
        bad
    }
}

/// What must be on `new`, that `old` became, and whether that has to be said.
fn wanted(old: &Seen, new: &Line, to: &dyn Fn(P) -> P) -> (Wanted, Option<What>, bool) {
    let f = Follow::new(&old.line, new, to);
    let mut want = Wanted::default();
    let mut say = None;
    if new.closed && old.line.closed {
        for (op, p) in &old.tabs {
            match f.now(*p) {
                Now::At(q, tol, other) => {
                    want.tabs.push((*op, q, tol));
                    say = say.or(other.then_some(What::Tab));
                }
                Now::Gone => say = Some(What::Tab),
            }
        }
        if let Some(p) = old.start {
            match f.now(p) {
                Now::At(q, tol, other) => {
                    want.start = Some((q, tol));
                    say = say.or(other.then_some(What::Start));
                }
                Now::Gone => say = Some(What::Start),
            }
        }
    } else if old.start.is_some() {
        say = Some(What::Start);
    }
    for c in &old.corners {
        let node = |q: P| (0..f.new.nodes.len()).any(|k| far(f.new.node(k).0, q) <= CHANGED);
        match f.now(*c) {
            Now::At(q, tol, _) if node(q) => want.corners.push((q, tol)),
            _ => say = Some(What::Corner),
        }
    }
    let same = f.unchanged();
    (want, say, same)
}

/// The faults of an edit that turned the shapes `before` into `after`. `ops`: the operations there were.
pub fn judge(
    before: &[Seen],
    after: &[Seen],
    did: &Did,
    ops: &BTreeSet<OperationId>,
) -> Vec<Fault> {
    let mut bad = vec![];
    let mut used = vec![false; after.len()];
    for b in before {
        let taken = did.gone.contains(&b.shape) || b.top.is_some_and(|t| did.gone.contains(&t));
        if taken && !after.iter().any(|a| (a.shape, a.top) == (b.shape, b.top)) {
            continue;
        }
        let to = |p: P| (did.to)(b, p);
        // a text or a box is made again by its own command only
        let made_by = b
            .made_by
            .filter(|_| did.remade || other_sources(b, before, after));
        if did.pieces == Some(b.shape) {
            bad.extend(pieces(b, before, after, did, ops, &mut used));
            continue;
        }
        let found = match did.how {
            How::Same => {
                let same = |a: &&(usize, &Seen)| a.1.shape == b.shape && a.1.nth == b.nth;
                let all: Vec<_> = after.iter().enumerate().collect();
                let within = all.iter().find(|a| same(a) && a.1.within == b.within);
                within.map(|a| a.0)
            }
            How::Found | How::Copies => found(b, after, &used, &to, ops),
        };
        let Some(k) = found else {
            // an array can have fewer copies
            if did.how != How::Copies && b.nth == 0 {
                let tabs = b.tabs.iter().map(|_| What::Tab);
                let places = tabs.chain(b.start.map(|_| What::Start));
                let lost = |what| Fault {
                    what,
                    wrong: Wrong::Lost,
                    made: made_by,
                    text: format!("{} is not there any more", name(b)),
                };
                bad.extend(places.map(lost));
            }
            continue;
        };
        used[k] = true;
        let (mut want, mut say, same) = wanted(b, &after[k].line, &to);
        if did.opened && b.start.is_some() && !same_start(b, &after[k]) {
            (want.start, say) = (None, Some(What::Start));
        }
        if !b.line.closed && after[k].line.closed {
            // they waited for this
            let ends = &after[k];
            want.tabs = ends.tabs.iter().map(|t| (t.0, t.1, SAME)).collect();
        }
        let node = |c: &P| (0..b.line.nodes.len()).any(|k| far(b.line.node(k).0, *c) <= CHANGED);
        if !did.gone.is_empty() || !b.corners.iter().all(node) {
            // the fillet can have gone, or an edit before this one was wrong
            want.corners = after[k].corners.iter().map(|c| (*c, SAME)).collect();
            say = say.filter(|s| *s != What::Corner);
        }
        let linked = |m: &Maker| !matches!(m, Maker::Text | Maker::Set);
        // made again now though its sources changed before: a tab on it was in the way
        let late = after[k].made_by.filter(|m| linked(m) && !same);
        let made = made_by.or(late);
        bad.extend(want.check(&after[k], ops, made));
        if let Some(what) = say.filter(|_| !did.said) {
            bad.push(Fault {
                what,
                wrong: Wrong::Silent,
                made,
                text: name(b),
            });
        }
    }
    for (_, a) in after.iter().enumerate().filter(|(k, _)| !used[*k]) {
        if did.how == How::Copies {
            bad.extend(copy(a, before, ops));
            continue;
        }
        if a.nth > 0 {
            // one more copy of an array
            continue;
        }
        // a new shape has no tabs, but it can have the start of the shape it was made from
        let want = Wanted {
            start: a.start.map(|p| (p, SAME)),
            ..Wanted::default()
        };
        bad.extend(want.check(a, ops, None));
    }
    bad
}

/// The outlines that `b` follows are not what they were.
fn other_sources(b: &Seen, before: &[Seen], after: &[Seen]) -> bool {
    let of = |all: &[Seen]| -> Vec<Vec<P>> {
        let own = all.iter().filter(|x| b.from.contains(&x.shape));
        own.map(|x| x.line.pts.clone()).collect()
    };
    of(before) != of(after)
}

fn same_start(a: &Seen, b: &Seen) -> bool {
    a.start.zip(b.start).is_some_and(|(a, b)| far(a, b) <= SAME)
}

/// The one of `after` that lies where `b` went, the one with the right places first.
fn found(
    b: &Seen,
    after: &[Seen],
    used: &[bool],
    to: &dyn Fn(P) -> P,
    ops: &BTreeSet<OperationId>,
) -> Option<usize> {
    let line = b.line.moved(to);
    let there = |a: &Seen| {
        a.line.closed == line.closed
            && (a.line.len() - line.len()).abs() < 0.05
            && (0..line.nodes.len()).all(|k| a.line.on(line.node(k).0).1 < SAME)
    };
    let fits = after
        .iter()
        .enumerate()
        .filter(|(k, a)| !used[*k] && there(a));
    let faults = |a: &Seen| wanted(b, &a.line, to).0.check(a, ops, None).len();
    let best = fits.map(|(k, a)| (faults(a), k));
    best.min().map(|(_, k)| k)
}

/// The places of `b` on its pieces.
fn pieces(
    b: &Seen,
    before: &[Seen],
    after: &[Seen],
    did: &Did,
    ops: &BTreeSet<OperationId>,
    used: &mut [bool],
) -> Vec<Fault> {
    let is_new = |a: &Seen| !before.iter().any(|x| x.shape == a.shape);
    let near = |a: &Seen| (0..a.line.nodes.len()).any(|k| b.line.on(a.line.node(k).0).1 < SAME);
    let own: Vec<usize> = (0..after.len())
        .filter(|&k| after[k].shape == b.shape || is_new(&after[k]) && near(&after[k]))
        .collect();
    let mut want: BTreeMap<usize, Wanted> = own.iter().map(|k| (*k, Wanted::default())).collect();
    let mut say = None;
    let mut put = |p: P, what: What| -> Option<usize> {
        let on = |k: &&usize| after[**k].line.on(p).1 <= SAME;
        let k = own.iter().find(on).copied();
        if k.is_none() || what == What::Start && !k.is_some_and(|k| after[k].line.closed) {
            say = Some(what);
        }
        k
    };
    for (op, p) in &b.tabs {
        if let Some(w) = put(*p, What::Tab).and_then(|k| want.get_mut(&k)) {
            w.tabs.push((*op, *p, SAME));
        }
    }
    if let Some(p) = b.start {
        if let Some(w) = put(p, What::Start).and_then(|k| want.get_mut(&k)) {
            w.start = Some((p, SAME));
        }
    }
    let mut bad = vec![];
    for (k, mut w) in want {
        used[k] = true;
        if !after[k].line.closed {
            // tabs wait there, and there is no start
            (w.tabs, w.start) = (vec![], None);
        }
        // the corners of a linked fillet are the source's, which is one shape
        w.corners = after[k].corners.iter().map(|c| (*c, SAME)).collect();
        bad.extend(w.check(&after[k], ops, None));
    }
    if let Some(what) = say.filter(|_| !did.said) {
        bad.push(Fault {
            what,
            wrong: Wrong::Silent,
            made: None,
            text: name(b),
        });
    }
    bad
}

/// The faults of `a`, a copy of one of `before`, wherever it lies.
fn copy(a: &Seen, before: &[Seen], ops: &BTreeSet<OperationId>) -> Vec<Fault> {
    let mut best: Option<Vec<Fault>> = None;
    for b in before {
        for turned in [false, true] {
            let line = if turned {
                b.line.reversed()
            } else {
                b.line.clone()
            };
            for first in congruent(&line, &a.line) {
                let start = line.node(0).1;
                let place = |p: P| a.line.at(first + line.on(p).0 - start);
                let want = Wanted {
                    tabs: b.tabs.iter().map(|t| (t.0, place(t.1), COPY)).collect(),
                    start: b.start.map(|p| (place(p), COPY)),
                    // a copy of the source is no source
                    corners: a.corners.iter().map(|c| (*c, SAME)).collect(),
                };
                let bad = want.check(a, ops, None);
                if best.as_ref().is_none_or(|x| bad.len() < x.len()) {
                    best = Some(bad);
                }
            }
        }
    }
    best.unwrap_or_default()
}

/// How far along `a` the first node of `b` can be, when `a` is `b` turned, mirrored or moved.
fn congruent(b: &Line, a: &Line) -> Vec<f64> {
    let n = b.nodes.len();
    if n != a.nodes.len() || a.closed != b.closed || (a.len() - b.len()).abs() > 0.02 {
        return vec![];
    }
    let shifts = if a.closed { n } else { 1 };
    let apart = |l: &Line, i: usize, j: usize| far(l.node(i % n).0, l.node(j % n).0);
    let fits = |j: usize| {
        (0..n).all(|k| {
            let to = |by| (apart(b, k, k + by) - apart(a, k + j, k + j + by)).abs() < SAME;
            to(1) && to(2) && to(n / 2)
        })
    };
    (0..shifts)
        .filter(|j| fits(*j))
        .map(|j| a.node(j).1)
        .collect()
}
