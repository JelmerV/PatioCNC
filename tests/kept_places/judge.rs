//! Where each place has to be after an edit, worked out from the outlines alone: contract 7, "What is kept", of
//! `docs/plans/all-curves.md`. Nothing here asks the project how it stores a place.
use super::seen::{far, Line, Maker, Seen, P};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::selection::Selection;
use std::collections::{BTreeMap, BTreeSet};

/// How far (mm) a place may be from where it was, on an edge that is as it was: the points of a shape in a turned group are rounded.
const SAME: f64 = 0.0075;
/// And on an edge that changed: a curve and the polyline of it differ a little in length.
const CHANGED: f64 = 0.05;
/// And where the corner beside it was cut off, on what is left of the edge or on the corner.
const CUT_OFF: f64 = 0.3;
/// And on a copy, wherever it lies: only a chain of short lines is measured there.
const COPY: f64 = 0.012;
/// And on a corner of a linked fillet with another radius: it begins and ends elsewhere on the sides.
const CORNER: f64 = 3.0;
/// A place that goes no farther than this stays: its shape is in a turned group, or its box was measured again.
const ROUNDING: f64 = 0.003;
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
    /// It took those away for another shape, which has their tabs and start now.
    pub taken_over: bool,
    /// The new shapes are pieces of this one, which may be one of them.
    pub pieces: Option<ObjectId>,
    /// The outlines were opened and closed again: a tab waited, and the start is automatic again.
    pub opened: bool,
    /// It made linked outlines again from other settings.
    pub remade: bool,
    /// How many places the user set or took away with it.
    pub set: usize,
    /// It gave drawn shapes another size or round corners along their own axes.
    pub sized: bool,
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
            taken_over: false,
            pieces: None,
            opened: false,
            remade: false,
            set: 0,
            sized: false,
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
    /// It joined the shapes `gone` to others, or they were drawn twice.
    pub fn taken_over(self, gone: Selection) -> Self {
        Self {
            taken_over: true,
            ..self.gone(gone)
        }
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
    pub fn sized(self) -> Self {
        Self {
            sized: true,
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
    sized: bool,
    to: &'a dyn Fn(P) -> P,
}

impl<'a> Follow<'a> {
    fn new(old: &'a Line, new: &Line, to: &'a dyn Fn(P) -> P, sized: bool) -> Self {
        let moved = old.moved(to);
        // (the ends of a path can be at one point)
        let ring = |l: &Line| l.closed || far(l.at(0.0), l.at(l.len())) < SAME;
        let turned = if ring(old) && ring(new) {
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
        if count == new.nodes.len() && !one_for_one {
            pairs = Self::by_number(old, &new, to);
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
            return Now::At(self.new.at(from.1), CHANGED, ds > SAME);
        }
        // an outline with other nodes in the same place, or of the same form
        let still = far((self.to)(p), p) < ROUNDING;
        let other = self.old.nodes.len() != self.new.nodes.len();
        if other && (self.sized || still) && self.new.on((self.to)(p)).1 <= SAME {
            return Now::At((self.to)(p), CHANGED, false);
        }
        let place = |f: f64| self.new.at(from.1 + f * dt);
        let was = |f: f64| (self.to)(self.old.at(from.0 + f * ds));
        let as_it_was = [0.25, 0.5, 0.75]
            .iter()
            .all(|f| far(place(*f), was(*f)) < SAME);
        let f = ((s - from.0) / ds).clamp(0.0, 1.0);
        match as_it_was {
            true => Now::At((self.to)(p), if other { CHANGED } else { SAME }, false),
            false => Now::At(place(f), if other { CUT_OFF } else { CHANGED }, false),
        }
    }

    /// Where the node of the old outline at `p` is, while it has one there.
    fn node(&self, p: P) -> Option<P> {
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

    fn unchanged(&self) -> bool {
        let count = self.old.nodes.len();
        count == self.new.nodes.len()
            && (0..count).all(|k| self.new.on((self.to)(self.old.node(k).0)).1 < SAME)
            && (self.old.len() - self.new.len()).abs() < 0.01
    }
}

/// The places that should be on one outline, and which are there.
#[derive(Clone, Default)]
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
    /// The corners of a fillet that is made again begin and end elsewhere.
    fn widen(&mut self) {
        let tabs = self.tabs.iter_mut().map(|t| &mut t.2);
        for tol in tabs.chain(self.start.as_mut().map(|s| &mut s.1)) {
            *tol = if *tol > SAME { CORNER } else { *tol };
        }
    }

    /// The sides of a fillet that is made again get longer and shorter with those of its source, and a place on one keeps its share of
    /// it. Which side that is, only the corners it ends at say: another straight one in about the same direction will do.
    fn or_same_share(&mut self, old: &Seen, new: &Seen) {
        let side = |l: &Line, k: usize| {
            let end = (k + 1) % l.nodes.len();
            [l.node(k).0, l.node(end).0]
        };
        let dir = |[a, b]: [P; 2]| {
            let len = far(a, b).max(1e-9);
            [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
        };
        let share = |[a, b]: [P; 2], p: P| far(a, p) / far(a, b).max(1e-9);
        let on = |[a, b]: [P; 2], p: P| far(a, p) + far(p, b) - far(a, b) < 1e-4;
        // how much a side `q` has the same share of is in the direction of the one `p` is on
        let there = |p: P, q: P| -> Option<f64> {
            let (n, m) = (old.line.nodes.len(), new.line.nodes.len());
            let was = (0..n)
                .map(|k| side(&old.line, k))
                .filter(|s| on(*s, p) && far(s[0], s[1]) > 1.0);
            let alike = was.flat_map(|a| {
                let now = (0..m).map(|k| side(&new.line, k));
                let now = now.filter(|b| {
                    on(*b, q) && (share(a, p) - share(*b, q)).abs() * far(b[0], b[1]) < CHANGED
                });
                let along = now.map(|b| (dir(a), dir(b)));
                along
                    .map(|(u, v)| u[0] * v[0] + u[1] * v[1])
                    .collect::<Vec<_>>()
            });
            alike.filter(|along| *along > 0.9).max_by(f64::total_cmp)
        };
        let near = |p: P, q: P, tol: f64| far(p, q) <= tol;
        self.widen();
        if old.tabs.len() == self.tabs.len() {
            for (was, w) in old.tabs.iter().zip(&mut self.tabs) {
                let own = new.tabs.iter().filter(|t| t.0 == w.0);
                let own: Vec<P> = own.map(|t| t.1).collect();
                let alike = own.into_iter().filter_map(|q| Some((there(was.1, q)?, q)));
                w.1 = alike
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .map_or(w.1, |a| a.1);
            }
        }
        if let (Some(was), Some(w), Some(q)) = (old.start, &mut self.start, new.start) {
            if !near(w.0, q, w.1) && there(was, q).is_some() {
                w.0 = q;
            }
        }
    }

    /// A place that is where it was, on an outline that was drawn again with other corners, is right too: by their share of a side that got
    /// shorter it would have moved a little.
    fn or_still(&mut self, old: &Seen, new: &Seen) {
        let there = |p: P| new.line.on(p).1 < SAME;
        let still = |p: P, q: P| far(p, q) < SAME && there(p);
        if old.tabs.len() == self.tabs.len() {
            for (was, w) in old.tabs.iter().zip(&mut self.tabs) {
                if new.tabs.iter().any(|t| t.0 == w.0 && still(was.1, t.1)) {
                    w.1 = was.1;
                }
            }
        }
        if let (Some(p), Some(w), Some(q)) = (old.start, &mut self.start, new.start) {
            if still(p, q) {
                w.0 = p;
            }
        }
    }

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
            let all = there.iter().enumerate().filter(|t| near(t.1));
            let by = |t: &(usize, &&(OperationId, P))| far(t.1 .1, w.1);
            match all.min_by(|x, y| by(x).total_cmp(&by(y))).map(|x| x.0) {
                Some(k) => met.push(*there.swap_remove(k)),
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
                // one with another
                None if met.iter().any(|t| t.0 == w.0 && far(t.1, w.1) <= ONE + w.2) => {}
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

/// How far the copy `s` of an array that only moves its copies is from the first: that follows the size of the shape.
fn pitch(s: &Seen, all: &[Seen]) -> P {
    let first = |a: &&Seen| (a.shape, a.within, a.nth) == (s.shape, s.within, 0);
    let Some(f) = all.iter().find(first).filter(|_| s.nth > 0) else {
        return [0.0; 2];
    };
    let by = |k: usize| {
        let (p, q) = (s.line.pts[k], f.line.pts[k]);
        [p[0] - q[0], p[1] - q[1]]
    };
    let straight = (0..s.line.pts.len()).all(|k| far(by(k), by(0)) < 0.002);
    if straight {
        by(0)
    } else {
        [0.0; 2]
    }
}

/// Where the point `p` of a shape goes when its box and axes go from `a` to `b`.
fn stretched(a: [P; 3], b: [P; 3], p: P) -> P {
    let axis = |f: &[P; 3], k: usize| [f[k][0] - f[0][0], f[k][1] - f[0][1]];
    let share = |k: usize| {
        let v = axis(&a, k);
        let d = [p[0] - a[0][0], p[1] - a[0][1]];
        (d[0] * v[0] + d[1] * v[1]) / (v[0] * v[0] + v[1] * v[1])
    };
    let (x, y, u, v) = (share(1), share(2), axis(&b, 1), axis(&b, 2));
    [b[0][0] + x * u[0] + y * v[0], b[0][1] + x * u[1] + y * v[1]]
}

/// What must be on `new`, that `old` became, and whether that has to be said.
fn wanted(
    old: &Seen,
    seen: &Seen,
    to: &dyn Fn(P) -> P,
    sized: bool,
) -> (Wanted, Option<What>, bool) {
    let new = &seen.line;
    let line = old.curve.as_ref().filter(|_| seen.native);
    // the same box, though listed from another corner, moves nothing
    let turned = |(a, b): &([P; 3], [P; 3])| {
        let across = |k: usize| [2.0 * a[0][0] - a[k][0], 2.0 * a[0][1] - a[k][1]];
        let same = |k: usize, j: usize| far(b[k], a[j]).min(far(b[k], across(j))) < ROUNDING;
        same(0, 0) && (same(1, 1) && same(2, 2) || same(1, 2) && same(2, 1))
    };
    let frames = (old.frame.zip(seen.frame)).filter(|f| sized && !turned(f));
    let along = |p| frames.map_or_else(|| to(p), |(a, b)| stretched(a, b, p));
    let f = Follow::new(line.unwrap_or(&old.line), new, &along, sized);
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
        match f.node(*c) {
            Some(q) => want.corners.push((q, CHANGED)),
            None => say = Some(What::Corner),
        }
    }
    let same = f.unchanged();
    (want, say, same)
}

/// The places of `b`, which went for another shape, that no shape has now.
fn not_taken_over(b: &Seen, after: &[Seen]) -> Vec<Fault> {
    let near = |a: P, p: P| far(a, p) < 2.0 * CHANGED;
    let tab = |t: &(OperationId, P)| {
        let has = |a: &Seen| a.tabs.iter().any(|x| x.0 == t.0 && near(x.1, t.1));
        !after.iter().any(has)
    };
    let start = |p: &P| !after.iter().any(|a| a.start.is_some_and(|q| near(q, *p)));
    let tabs = b.tabs.iter().filter(|t| tab(t)).map(|t| (What::Tab, t.1));
    let start = b.start.filter(start).map(|p| (What::Start, p));
    let fault = |(what, p)| Fault {
        what,
        wrong: Wrong::Silent,
        made: None,
        text: format!("{} went, and what it had at {p:?} without a word", name(b)),
    };
    tabs.chain(start).map(fault).collect()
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
    let linked = |m: &Maker| !matches!(m, Maker::Text | Maker::Set);
    for b in before {
        let taken = did.gone.contains(&b.shape) || b.top.is_some_and(|t| did.gone.contains(&t));
        if taken && !after.iter().any(|a| (a.shape, a.top) == (b.shape, b.top)) {
            if did.taken_over && !did.said {
                bad.extend(not_taken_over(b, after));
            }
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
                // a linked set can be made again with fewer shapes when nothing is in the way any more
                let made = made_by.or(b.made_by.filter(linked));
                let lost = |what| Fault {
                    what,
                    wrong: Wrong::Lost,
                    made,
                    text: format!("{} is not there any more", name(b)),
                };
                bad.extend(places.map(lost));
            }
            continue;
        };
        used[k] = true;
        let as_it_was = |a: &Seen| {
            (a.line.pts == b.line.pts && a.line.closed == b.line.closed)
                && (a.tabs == b.tabs && a.start == b.start && a.corners == b.corners)
        };
        if did.how == How::Same && !did.opened && as_it_was(&after[k]) {
            continue;
        }
        let first = |a: &&Seen| {
            let a = (a.shape, a.within, a.nth);
            a == (after[k].shape, after[k].within, 0) && after[k].nth > 0
        };
        if let Some(first) = after.iter().find(first).filter(|_| b.nth > 0) {
            bad.extend(as_first(&after[k], first));
            continue;
        }
        let (was, now) = (pitch(b, before), pitch(&after[k], after));
        let on = |p: P| {
            let q = to([p[0] - was[0], p[1] - was[1]]);
            [q[0] + now[0], q[1] + now[1]]
        };
        let late = b.made_by.is_some() && made_by.is_none();
        // moved without what it is made from, a linked outline is made again where it was
        let same = b.line.nodes.len() == after[k].line.nodes.len()
            && (b.line.pts.iter()).all(|p| after[k].line.on(*p).1 < SAME);
        // (or it lies on itself after half a turn, and has its places at the other side)
        let there = |(was, now): (P, P)| far(on(was), now) < CHANGED;
        let tabs = b.tabs.iter().zip(&after[k].tabs);
        let mut places = tabs
            .map(|(a, b)| (a.1, b.1))
            .chain(b.start.zip(after[k].start));
        let same = same && !places.all(there);
        let to: &dyn Fn(P) -> P = match did.how {
            How::Same if late && same => &|p| p,
            How::Same => &on,
            _ => &to,
        };
        let (mut want, mut say, same) = wanted(b, &after[k], to, did.sized);
        if did.opened && b.start.is_some() && !same_start(b, &after[k]) {
            (want.start, say) = (None, Some(What::Start));
        }
        if !b.line.closed && after[k].line.closed {
            // they waited for this
            let ends = &after[k];
            want.tabs = ends.tabs.iter().map(|t| (t.0, t.1, SAME)).collect();
        }
        let node = |c: &P| (0..b.line.nodes.len()).any(|k| far(b.line.node(k).0, *c) <= CHANGED);
        // a set in a turned group that would not come out exactly the same outside it is let go of, with a message
        let let_go = did.how == How::Found && did.said && after[k].corners.is_empty();
        if !did.gone.is_empty() || let_go || !b.corners.iter().all(node) {
            // the fillet can have gone, or an edit before this one was wrong
            want.corners = after[k].corners.iter().map(|c| (*c, SAME)).collect();
            say = say.filter(|s| *s != What::Corner);
        }
        // made again now though its sources changed before: a tab on it was in the way
        let late = after[k].made_by.filter(|m| linked(m) && !same);
        let made = made_by.or(late);
        if made_by == Some(Maker::Fillet) {
            // which side is which is a guess: what the numbers say is right when it fits either
            let mut first = want.clone();
            first.widen();
            want.or_same_share(b, &after[k]);
            if first.check(&after[k], ops, made).is_empty() {
                want = first;
            }
            if corners_of(b, after) < corners_of(b, before) {
                // two sides became one: a place on them has its share of another length
                let tabs = want.tabs.iter_mut().map(|t| &mut t.2);
                let all = tabs.chain(want.start.as_mut().map(|s| &mut s.1));
                all.for_each(|tol| *tol = f64::INFINITY);
            }
            if want.tabs.len() == after[k].tabs.len() {
                // its corners have other nodes; which side a place was on is not always to be seen here, though its number says it
                say = say.filter(|s| *s == What::Corner);
            }
        }
        let stays = |p: P| far(to(p), p) < ROUNDING;
        let still = did.how == How::Same && b.line.pts.iter().all(|p| stays(*p));
        if still || did.sized || made_by == Some(Maker::Fillet) {
            want.or_still(b, &after[k]);
        }
        if still && b.tabs == after[k].tabs && b.start == after[k].start {
            // (on an outline that runs over itself it can seem to have moved)
            say = say.filter(|s| *s == What::Corner);
        }
        let boxes = b.frame.zip(after[k].frame);
        let other = b.line.nodes.len() != after[k].line.nodes.len();
        if other
            && boxes.is_some_and(|(a, b)| {
                (1..3).any(|k| (far(a[0], a[k]) - far(b[0], b[k])).abs() > ROUNDING)
            })
        {
            // a rounded rectangle gets or loses its straight sides when it is resized: some corners go on as they were
            let there = &after[k];
            if want.tabs.len() == there.tabs.len() {
                want.tabs = there.tabs.iter().map(|t| (t.0, t.1, SAME)).collect();
            }
            want.start = want.start.and(there.start).map(|p| (p, SAME));
        }
        // the one of two copies that stays takes the tabs of the other, and its start when it has none
        for g in before.iter().filter(|g| did.gone.contains(&g.shape)) {
            let from = |a: &(OperationId, P)| {
                let near = |t: &(OperationId, P)| t.0 == a.0 && far(t.1, a.1) < CHANGED;
                let own = |w: &(OperationId, P, f64)| w.0 == a.0 && far(w.1, a.1) < SAME;
                g.tabs.iter().any(near) && !want.tabs.iter().any(own)
            };
            let more: Vec<_> = after[k].tabs.iter().filter(|a| from(a)).copied().collect();
            want.tabs.extend(more.into_iter().map(|t| (t.0, t.1, SAME)));
            let start = g.start.filter(|_| did.taken_over && b.start.is_none());
            let there = |p: &P| after[k].start.is_some_and(|q| far(*p, q) < CHANGED);
            want.start = want.start.or(start.filter(there).map(|p| (p, CHANGED)));
        }
        bad.extend(want.check(&after[k], ops, made));
        // (the first copy says it for all)
        if let Some(what) = say.filter(|_| !did.said && b.nth == 0) {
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

/// The copy `a` of an array, which can be turned or mirrored, has its places where the first one has them.
fn as_first(a: &Seen, first: &Seen) -> Vec<Fault> {
    // how far each place is from every node says where it is, whichever way the copy lies
    let of = |s: &Seen, p: P| -> Vec<f64> {
        let mut d: Vec<f64> = (0..s.line.nodes.len())
            .map(|k| far(s.line.node(k).0, p))
            .collect();
        d.sort_by(f64::total_cmp);
        d
    };
    let places = |s: &Seen| {
        let tabs = s.tabs.iter().map(|t| (Some(t.0), of(s, t.1)));
        tabs.chain(s.start.map(|p| (None, of(s, p)))).collect()
    };
    let (own, mut want): (Vec<_>, Vec<_>) = (places(a), places(first));
    let mut bad = vec![];
    let mut fault = |op: Option<OperationId>, wrong| {
        bad.push(Fault {
            what: op.map_or(What::Start, |_| What::Tab),
            wrong,
            made: None,
            text: format!("{}: not as on the first copy", name(a)),
        });
    };
    for (op, d) in own {
        let same = |w: &(Option<OperationId>, Vec<f64>)| {
            w.0 == op
                && w.1.len() == d.len()
                && w.1.iter().zip(&d).all(|(a, b)| (a - b).abs() < CHANGED)
        };
        match want.iter().position(same) {
            Some(k) => {
                want.remove(k);
            }
            None => fault(op, Wrong::Misplaced),
        }
    }
    want.into_iter().for_each(|w| fault(w.0, Wrong::Lost));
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

/// How many nodes the outlines in `all` have that `b` follows.
fn corners_of(b: &Seen, all: &[Seen]) -> usize {
    let own = all.iter().filter(|x| b.from.contains(&x.shape));
    own.map(|x| x.line.nodes.len()).sum()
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
    let faults = |a: &Seen| wanted(b, a, to, false).0.check(a, ops, None).len();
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
        // (at the very end of a piece it can be either)
        let beside = || own.iter().any(|&k| after[k].line.on(p).1 <= CHANGED);
        let cut = k.is_none() && !beside();
        if cut || what == What::Start && !k.is_some_and(|k| after[k].line.closed) {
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
    if let Some(what) = say.filter(|_| !did.said && b.nth == 0) {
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
