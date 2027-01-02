//! Where each place has to be after an edit, worked out from the outlines alone: contract 7, "What is kept", of
//! `docs/plans/all-curves.md`. Nothing here asks the project how it stores a place.
use super::beside;
use super::cut;
use super::did::{Did, How, Shared};
use super::follow::{Follow, Now};
use super::joined::joined;
use super::rounding::{in_the_box, same_rounding};
use super::seen::{far, Line, Maker, Seen, P};
use patiocnc_core::ids::OperationId;
use std::collections::{BTreeMap, BTreeSet};

/// How far (mm) a place may be from where it was, on an edge that is as it was: the points of a shape in a turned group are rounded.
pub const SAME: f64 = 0.0075;
/// And on an edge that changed: a curve and the polyline of it differ a little in length.
pub const CHANGED: f64 = 0.05;
/// And where the corner beside it was cut off, on what is left of the edge or on the corner.
pub const CUT_OFF: f64 = 0.3;
/// And on a copy of `line`, wherever it lies: only a chain of short lines is measured there, which on a curve of over 800 mm are longer.
fn on_copy(line: &Line) -> f64 {
    (line.len() / 40_000.0).max(0.02)
}
/// And on a corner of a linked fillet with another radius: it begins and ends elsewhere on the sides.
pub const CORNER: f64 = 3.0;
/// A place that goes no farther than this stays: its shape is in a turned group, or its box was measured again.
pub const ROUNDING: f64 = 0.003;
/// Two tabs this near each other are one.
const ONE: f64 = 0.011;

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

/// The places that should be on one outline, and which are there.
#[derive(Clone, Default)]
pub struct Wanted {
    pub tabs: Vec<(OperationId, P, f64)>,
    pub start: Option<(P, f64)>,
    pub corners: Vec<(P, f64)>,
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
    fn tolerate(&mut self, least: f64) {
        let tabs = self.tabs.iter_mut().map(|t| &mut t.2);
        let all = tabs.chain(self.start.as_mut().map(|s| &mut s.1));
        all.for_each(|tol| *tol = tol.max(least));
    }

    /// The corners of a fillet that is made again begin and end elsewhere.
    fn widen(&mut self) {
        let tabs = self.tabs.iter_mut().map(|t| &mut t.2);
        for tol in tabs.chain(self.start.as_mut().map(|s| &mut s.1)) {
            *tol = if *tol > SAME { CORNER } else { *tol };
        }
    }

    /// The sides of a fillet that is made again get longer and shorter with those of its source, and a place on one keeps its share of
    /// it, but for what the corner beside it takes. Which side that is, only the corners it ends at say: another straight one in about the
    /// same direction will do.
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
            // (of a corner, which is made anew, only a piece in the same direction is found)
            let long = |s: &[P; 2]| far(s[0], s[1]) > 1.0;
            let was = (0..n).map(|k| side(&old.line, k)).filter(|s| on(*s, p));
            let alike = was.flat_map(|a| {
                let now = (0..m).map(|k| side(&new.line, k));
                let now = now.filter(|b| {
                    let same = (share(a, p) - share(*b, q)).abs() * far(b[0], b[1]) < CUT_OFF;
                    on(*b, q) && long(&a) == long(b) && (same || !long(&a))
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
    /// shorter it would have moved a little. `recut`: so is one hardly farther from there than that outline is (by its share of a large
    /// rounding it is a little beside the nearest).
    fn or_still(&mut self, old: &Seen, new: &Seen, recut: bool) {
        let still = |p: P, q: P| {
            let off = new.line.on(p).1;
            far(p, q) < SAME && off < SAME
                || recut && (far(p, q) < 1.25 * off + CUT_OFF || same_rounding(old, new, p, q))
        };
        if old.tabs.len() == self.tabs.len() {
            let all = self.tabs.clone();
            // (another tab can have come to where this one was)
            let other = |t: &P, k: usize, op: OperationId| {
                let mut all = all.iter().enumerate();
                far(old.tabs[k].1, *t) > SAME
                    && all.any(|(j, w)| j != k && w.0 == op && far(w.1, *t) < SAME)
            };
            for (k, (was, w)) in old.tabs.iter().zip(&mut self.tabs).enumerate() {
                // (one that did not move at all is not this one)
                let moved = |t: &(OperationId, P)| {
                    let mut all = old.tabs.iter().enumerate();
                    !all.any(|(j, o)| j != k && o.0 == t.0 && far(o.1, t.1) < SAME)
                };
                let near = |t: &(OperationId, P)| t.0 == w.0 && far(t.1, w.1) <= w.2 && moved(t);
                if recut && new.tabs.iter().any(near) {
                    continue;
                }
                let here = |t: &&(OperationId, P)| t.0 == w.0 && still(was.1, t.1);
                let here = new.tabs.iter().filter(here);
                let here = here.filter(|t| !other(&t.1, k, w.0));
                if let Some(t) = here.min_by(|a, b| far(a.1, was.1).total_cmp(&far(b.1, was.1))) {
                    w.1 = t.1;
                }
            }
        }
        if let (Some(p), Some(w), Some(q)) = (old.start, &mut self.start, new.start) {
            if still(p, q) {
                w.0 = q;
            }
        }
    }

    /// A place on a part that the area does not have can have moved along to where that part ends, and one on a part that it has is there.
    fn or_at_an_end(&mut self, old: &Seen, new: &Seen) {
        let end = |p: P| match new.line.on(p).1 > CHANGED {
            true => old.line.end_of_gone(old.line.on(p).0, &new.line),
            false => Some(p),
        };
        let there = |was: &(OperationId, P)| {
            let p = end(was.1)?;
            let mut all = new.tabs.iter();
            all.find(|t| t.0 == was.0 && far(t.1, p) < CHANGED)
        };
        if old.tabs.len() == self.tabs.len() {
            let all = old.tabs.iter().zip(&mut self.tabs);
            all.for_each(|(was, w)| w.1 = there(was).map_or(w.1, |t| t.1));
        } else if old.tabs.iter().all(|t| there(t).is_some()) {
            self.tabs = new.tabs.iter().map(|t| (t.0, t.1, SAME)).collect();
        }
        if let (Some(p), Some(w), Some(q)) = (old.start, &mut self.start, new.start) {
            if end(p).is_some_and(|p| far(p, q) < CHANGED) {
                w.0 = q;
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
pub fn stretched(a: [P; 3], b: [P; 3], p: P) -> P {
    let axis = |f: &[P; 3], k: usize| [f[k][0] - f[0][0], f[k][1] - f[0][1]];
    let share = |k: usize| {
        let v = axis(&a, k);
        let d = [p[0] - a[0][0], p[1] - a[0][1]];
        (d[0] * v[0] + d[1] * v[1]) / (v[0] * v[0] + v[1] * v[1])
    };
    let (x, y, u, v) = (share(1), share(2), axis(&b, 1), axis(&b, 2));
    [b[0][0] + x * u[0] + y * v[0], b[0][1] + x * u[1] + y * v[1]]
}

/// The same for an outline that was made again, on which the places `pairs` are where they were on `old`.
fn shared(old: &Seen, (new, pairs, tol): &Shared) -> (Wanted, Option<What>, bool) {
    let (a, b) = (old.line.len(), new.len());
    let to = |p: P| {
        let s = old.line.on(p).0;
        let k = pairs.iter().rposition(|x| x.0 <= s + 1e-9);
        let last = pairs.len() - 1;
        let from = k.map_or((pairs[last].0 - a, pairs[last].1), |k| pairs[k]);
        let next = k.map_or(0, |k| k + 1);
        let to = (pairs.get(next).copied()).unwrap_or((pairs[0].0 + a, pairs[0].1));
        let mut on = (to.1 - from.1).rem_euclid(b);
        if pairs.len() == 1 {
            on = b;
        }
        new.at(from.1 + (s - from.0) / (to.0 - from.0) * on)
    };
    let tabs = old.tabs.iter().map(|(op, p)| (*op, to(*p), CHANGED));
    let mut want = Wanted {
        tabs: tabs.collect(),
        start: old.start.map(|p| (to(p), CHANGED)),
        corners: vec![],
    };
    let mut say = None;
    for c in &old.corners {
        // (a side can run back over it)
        let node = (0..old.line.nodes.len()).map(|k| old.line.node(k));
        let node = node.min_by(|a, b| far(a.0, *c).total_cmp(&far(b.0, *c)));
        let s = node.expect("a node").1;
        // (the first node is also at the end)
        let off = |x: &(f64, f64)| (x.0 - s).abs().min(a - (x.0 - s).abs());
        // (where the two have no corner in common it is one near it)
        let near = pairs.iter().min_by(|x, y| off(x).total_cmp(&off(y)));
        match near.filter(|x| off(x) < 1e-3 || *tol > 0.0) {
            Some(x) => want.corners.push((new.at(x.1), tol.max(CHANGED))),
            None => say = Some(What::Corner),
        }
    }
    want.tolerate(*tol);
    (want, say, false)
}

/// What must be on `new`, that `old` became, and whether that has to be said.
fn wanted(
    old: &Seen,
    seen: &Seen,
    to: &dyn Fn(P) -> P,
    [sized, recut]: [bool; 2],
) -> (Wanted, Option<What>, bool) {
    // (a rounded rectangle in another size has other points: its four sides and corners are the same ones)
    let other = old.line.nodes.len() != seen.line.nodes.len();
    let curves = old.curve.as_ref().zip(seen.curve.as_ref());
    let curves = curves.filter(|(a, b)| !sized && other && a.nodes.len() == b.nodes.len());
    let new = curves.map_or(&seen.line, |c| c.1);
    let line = (old.curve.as_ref()).filter(|_| seen.native || curves.is_some());
    // the same box, though listed from another corner, moves nothing
    let turned = |(a, b): &([P; 3], [P; 3])| {
        let across = |k: usize| [2.0 * a[0][0] - a[k][0], 2.0 * a[0][1] - a[k][1]];
        let same = |k: usize, j: usize| far(b[k], a[j]).min(far(b[k], across(j))) < ROUNDING;
        same(0, 0) && (same(1, 1) && same(2, 2) || same(1, 2) && same(2, 1))
    };
    let frames = (old.frame.zip(seen.frame)).filter(|f| sized && !turned(f));
    let along = |p| frames.map_or_else(|| to(p), |(a, b)| stretched(a, b, p));
    let rounded = sized && frames.is_none() && !seen.native;
    let f = Follow::new(
        line.unwrap_or(&old.line),
        new,
        &along,
        [sized, rounded, recut],
    );
    let mut want = Wanted::default();
    let mut say = None;
    let on_it = |op: OperationId| -> Vec<P> {
        let own = seen.tabs.iter().filter(|t| t.0 == op);
        own.map(|t| t.1).collect()
    };
    if new.closed && old.line.closed {
        for (op, p) in &old.tabs {
            match f.now(*p, &on_it(*op)) {
                Now::At(q, tol, other) => {
                    want.tabs.push((*op, q, tol));
                    say = say.or(other.then_some(What::Tab));
                }
                Now::Gone => say = Some(What::Tab),
            }
        }
        if let Some(p) = old.start {
            match f.now(p, seen.start.as_slice()) {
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
            // (where the outline has two nodes, the one that was picked can be the one that was cut)
            Some(_)
                if recut
                    && old.line.twice(*c)
                    && !seen.corners.iter().any(|d| far(*c, *d) < SAME) =>
            {
                say = Some(What::Corner);
            }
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
    let trimmed = did
        .cut
        .as_ref()
        .map(|cut| cut::judge(before, after, did, cut, &mut used));
    let (faults, mut judged) = trimmed.unwrap_or_default();
    bad.extend(faults);
    if let Some(by) = &did.beside {
        let (faults, offset) = beside::judge(before, after, by, did.said, &mut used);
        bad.extend(faults);
        judged.extend(offset);
    }
    for (_, b) in before.iter().enumerate().filter(|b| !judged.contains(&b.0)) {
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
                bad.extend(places.map(lost).filter(|_| !(did.fewer && did.said)));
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
        let again = did.again.as_ref().filter(|a| a.0.contains(&b.shape));
        let answers = again.map(|a| a.1(b, &after[k].line)).unwrap_or_default();
        let answers = answers.iter().map(|a| shared(b, a));
        // (corners cut anew can be the same ones, as those of a drawn rectangle are, or others)
        let recut = [false, true].into_iter().filter(|r| !r || did.recut);
        let plain = recut.map(|r| {
            let mut a = wanted(b, &after[k], to, [did.sized, r]);
            if did.recut {
                a.0.or_still(b, &after[k], true);
            }
            a
        });
        let faults = |a: &(Wanted, Option<What>, bool)| a.0.check(&after[k], ops, None).len();
        let best = answers.min_by_key(faults);
        let best = best.or_else(|| plain.min_by_key(faults));
        let (mut want, mut say, same) = best.expect("an answer");
        if did.moves && again.is_some() {
            let tab = (!b.tabs.is_empty()).then_some(What::Tab);
            say = say.or(tab).or(b.start.map(|_| What::Start));
            // no node is the same one
            say = say.or((!want.corners.is_empty()).then_some(What::Corner));
            want.corners.clear();
        }
        // (fingers deeper than half the plate cross each other: which side is which can't be said, so that has to be; and a place where
        // the outline runs over itself is on two of its sides)
        let over = || b.line.over_itself() || did.said && after[k].line.over_itself();
        if again.is_some() && over() {
            want.tolerate(f64::INFINITY);
        }
        if did.joined && did.said {
            want.or_at_an_end(b, &after[k]);
            let on = |i: &usize| {
                let p = b.line.at(b.line.len() * *i as f64 / 100.0);
                after[k].line.on(p).1 < SAME
            };
            // the reliefs of a tiny shape took all of it, but for where they cross it at the corners
            if (0..100).filter(on).count() < 10 {
                want.tolerate(f64::INFINITY);
            }
        }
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
        let nodes = |x: &Seen| x.curve.as_ref().unwrap_or(&x.line).nodes.len();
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
            // (an arc of its source that was stretched is two cubics now: then only the box says where it was)
            let boxed = nodes(b) != nodes(&after[k]);
            if let Some(sized) = boxed.then(|| in_the_box(b, &after[k])) {
                if sized.check(&after[k], ops, made).is_empty() {
                    (want.tabs, want.start) = (sized.tabs, sized.start);
                }
            }
            if corners_of(b, after) < corners_of(b, before) || did.again.is_some() {
                // two sides became one, or its source was made with other sides: a place on them has its share of another length
                want.tolerate(f64::INFINITY);
            }
            if want.tabs.len() == after[k].tabs.len() {
                // its corners have other nodes; which side a place was on is not always to be seen here, though its number says it
                say = say.filter(|s| *s == What::Corner);
            }
        }
        let stays = |p: P| far(to(p), p) < ROUNDING;
        let still = did.how == How::Same && b.line.pts.iter().all(|p| stays(*p));
        if still || did.sized || made_by == Some(Maker::Fillet) {
            want.or_still(b, &after[k], false);
        }
        // (a relief goes through its corner: what was there still is, though its side can be gone)
        let least = if did.recut { CHANGED } else { 1e-9 };
        let tabs = || b.tabs.iter().zip(&after[k].tabs);
        let as_many = b.tabs.len() == after[k].tabs.len();
        let tabs = as_many && tabs().all(|(a, b)| a.0 == b.0 && far(a.1, b.1) < least);
        let starts = b.start.zip(after[k].start);
        let start = starts.map_or(b.start == after[k].start, |(a, b)| far(a, b) < least);
        if still && tabs && start {
            // (on an outline that runs over itself it can seem to have moved)
            say = say.filter(|s| *s == What::Corner);
        }
        let boxes = b.frame.zip(after[k].frame);
        if nodes(b) != nodes(&after[k])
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
    if did.joined {
        let gone: Vec<_> = (before.iter())
            .filter(|b| did.gone.contains(&b.shape) && b.nth == 0)
            .collect();
        let new = after
            .iter()
            .enumerate()
            .filter(|(k, a)| !used[*k] && a.nth == 0);
        let new: Vec<_> = new.map(|(_, a)| a).collect();
        bad.extend(joined(&gone, &new, did.said));
        return bad;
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
        let mut want = Wanted {
            start: a.start.map(|p| (p, SAME)),
            ..Wanted::default()
        };
        if a.line.closed {
            // (open paths that were joined into it: their tabs waited for that)
            let gone = |b: &Seen| after.iter().all(|x| x.shape != b.shape);
            for b in before.iter().filter(|b| !b.line.closed) {
                let own = b.shape == a.shape;
                let here = |t: &&(OperationId, P)| own || gone(b) && a.line.on(t.1).1 < CHANGED;
                let waited = b.waiting.iter().filter(here);
                want.tabs.extend(waited.map(|t| (t.0, t.1, CHANGED)));
            }
        }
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
    let faults = |a: &Seen| wanted(b, a, to, [false; 2]).0.check(a, ops, None).len();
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
                // (from the node before it: the rounding of thousands of short edges adds up)
                let place = |p: P| {
                    let (n, s) = (line.nodes.len(), line.on(p).0);
                    let on = |k: usize| (s - line.node(k).1).rem_euclid(line.len());
                    let k = (0..n).min_by(|a, b| on(*a).total_cmp(&on(*b)));
                    let k = k.expect("a node");
                    let long = |l: &Line, k: usize| {
                        let (from, to) = (l.node(k % n).1, l.node((k + 1) % n).1);
                        (to - from).rem_euclid(l.len())
                    };
                    let (was, now) = (long(&line, k), long(&a.line, k + first));
                    let scale = if was * now > 0.0 { now / was } else { 1.0 };
                    a.line.at(a.line.node((k + first) % n).1 + on(k) * scale)
                };
                let want = Wanted {
                    tabs: b
                        .tabs
                        .iter()
                        .map(|t| (t.0, place(t.1), on_copy(&b.line)))
                        .collect(),
                    start: b.start.map(|p| (place(p), on_copy(&b.line))),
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

/// Which node of `a` the first one of `b` can be, when `a` is `b` turned, mirrored or moved.
fn congruent(b: &Line, a: &Line) -> Vec<usize> {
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
    (0..shifts).filter(|j| fits(*j)).collect()
}
