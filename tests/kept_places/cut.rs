//! What Trim must do to a shape and to what its pieces join, worked out from the outlines there were: where they cross each other, here
//! between short straight pieces, and which part the click is on. What the program says it takes away is checked against that.
use super::did::Did;
use super::judge::{Fault, What, Wrong, CHANGED, SAME};
use super::seen::{far, Line, Maker, Seen, P};
use patiocnc_core::ids::OperationId;

/// A click of Trim.
pub struct Cut {
    pub at: P,
    /// The part that is shown in red before it.
    pub red: Vec<P>,
}

/// This near (mm) a node or the other outline it is not for sure that they cross.
const NEAR: f64 = 0.02;
/// How far (mm) the short pieces of the curve `line` can be from it, and so from those of the same curve cut elsewhere: those of a large
/// one are longer.
fn flat(line: &Line) -> f64 {
    (line.len() / 20_000.0).max(0.2)
}
/// An open end this near another outline is on it for sure.
const ON: f64 = 0.005;
/// What is left over beside a cut and no longer than this goes along.
const LEFT: f64 = 0.01;
/// How far along `line` (mm) a crossing of two curves can be from that of their short pieces: they can cross at a small angle, and those
/// of a large one are longer.
fn edge(line: &Line) -> f64 {
    0.6 + 0.001 * line.len()
}

/// Where an outline crosses others: how far along it is for sure, and where it may be cut as well. That is where they touch, go along
/// each other or meet at a node: whether that is a cut hangs on less than the short pieces can tell.
#[derive(Default)]
struct Cuts {
    sure: Vec<f64>,
    maybe: Vec<f64>,
}

impl Cuts {
    /// Those of `a` and `b`. `own`: they are one outline.
    fn add(&mut self, a: &Line, b: &Line, own: bool) {
        let flat = flat(a).max(flat(b));
        let pieces = |l: &Line| {
            let n = l.pts.len();
            let last = if l.closed { n } else { n - 1 };
            let of = |k: usize| (l.pts[k], l.pts[(k + 1) % n]);
            (0..last).map(of).collect::<Vec<_>>()
        };
        let (pa, pb) = (pieces(a), pieces(b));
        // how far beside a piece a point is
        let beside = |(a, b): (P, P), p: P| {
            let of = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            of / far(a, b).max(1e-12)
        };
        let mut from = 0.0;
        for (i, x) in pa.iter().enumerate() {
            let len = far(x.0, x.1);
            for (j, y) in pb.iter().enumerate() {
                let next = (i + 1) % pa.len() == j || (j + 1) % pa.len() == i;
                if own && i == j {
                    continue;
                }
                let (s, t) = (beside(*y, x.0), beside(*y, x.1));
                let (u, v) = (beside(*x, y.0), beside(*x, y.1));
                let well = |a: f64, b: f64| a * b < 0.0 && a.abs().min(b.abs()) > NEAR;
                let meet = s * t <= 0.0 && u * v <= 0.0 && s != t && !(own && next);
                // (the curves are this near their short pieces, which at a small angle moves the crossing far along)
                let by = if meet {
                    NEAR * len / (s - t).abs()
                } else {
                    0.0
                };
                if by > 0.5 {
                    let steps = (by / 0.5).ceil().min(200.0) as i32;
                    let to = |k: i32| from + len * s / (s - t) + f64::from(k) * 0.5;
                    self.maybe.extend((-steps..=steps).map(to));
                } else if well(s, t) && well(u, v) && !(own && next) {
                    self.sure.push(from + len * s / (s - t));
                } else if meet {
                    self.maybe.push(from + len * s / (s - t));
                }
            }
            from += len;
        }
        // where one comes to the other, and goes from it
        if own {
            // and all along where it lies on itself
            let step = (a.len() / 2000.0).max(0.5);
            let along = (0..)
                .map(|k| f64::from(k) * step)
                .take_while(|s| *s < a.len());
            let nodes = (0..a.nodes.len()).map(|k| a.node(k).1);
            for s in along.chain(nodes).chain([a.len()]) {
                let on = a.beside(a.at(s), flat);
                self.maybe
                    .extend(on.iter().filter(|t| (*t - s).abs() > 4.0 * flat));
            }
        } else {
            self.maybe
                .extend(b.pts.iter().flat_map(|p| a.beside(*p, flat)));
            let ours = a.pts.iter().zip(&a.along);
            self.maybe
                .extend(ours.filter(|x| b.on(*x.0).1 <= flat).map(|x| *x.1));
        }
        if !own {
            // an open end that is on the other is a cut of it (on a curve the short pieces can't tell so small a distance)
            let ends = [b.at(0.0), b.at(b.len())];
            let ends = ends.into_iter().filter(|p| !b.closed && a.on(*p).1 <= ON);
            let cut = match a.nodes.len() == a.pts.len() {
                true => &mut self.sure,
                false => &mut self.maybe,
            };
            cut.extend(ends.map(|p| a.on(p).0));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Kept,
    Gone,
    /// Beside a cut: it can be either.
    Edge,
}

/// Which part of `line` is cut away by a click at `at`: from how far along to how far. `red` is that part as the program shows it, and
/// says which of the places that may be a cut is one. An error is why it cannot be that part.
fn gone(line: &Line, others: &[&Line], at: P, red: &Line) -> Result<(f64, f64), String> {
    let (near, flat) = (edge(line), flat(line));
    let mut cuts = Cuts::default();
    others.iter().for_each(|o| cuts.add(line, o, false));
    cuts.add(line, line, true);
    let len = line.len();
    // the places it can be cut, and the two ends, of which one that goes past the start of a closed one is a round on
    let ends = if line.closed { vec![] } else { vec![0.0, len] };
    let all: Vec<f64> = (cuts.sure.iter().chain(&cuts.maybe).chain(&ends))
        .copied()
        .collect();
    let round = |s: f64| if line.closed { s.rem_euclid(len) } else { s };
    let apart = |a: f64, b: f64| {
        let by = (a - b).abs();
        if line.closed {
            by.min(len - by)
        } else {
            by
        }
    };
    let mut wrong = String::from("its ends are on no cut");
    // (beside a narrow tip an end can be on either side: the one that fits best)
    let mut best: Option<(f64, (f64, f64))> = None;
    for from in line.beside(red.at(0.0), flat) {
        for to in line.beside(red.at(red.len()), flat) {
            for (a, b) in [(from, to), (to, from)] {
                let on = |c: f64| all.iter().any(|x| apart(*x, c) < near);
                if !on(a) || !on(b) {
                    continue;
                }
                let long = if line.closed { round(b - a) } else { b - a };
                if (long - red.len()).abs() > near {
                    wrong = format!("it is {:.3} long, and {long:.3} from cut to cut", red.len());
                    continue;
                }
                let inside = |s: f64| round(s - a) > near && round(s - a) < long - near;
                let over = |s: f64| round(s - a + near) <= long + 2.0 * near;
                if !line.beside(at, flat).into_iter().any(over) {
                    wrong = "the click is not on it".into();
                } else if let Some(s) = cuts.sure.iter().find(|s| inside(**s)) {
                    wrong = format!("it goes past a cut, {s:.3} of {a:.3} to {b:.3}");
                } else {
                    // (both halves can be as long: it is the one that is red halfway)
                    let half = far(line.at(a + long / 2.0), red.at(red.len() / 2.0));
                    let off = (long - red.len()).abs() + half;
                    if best.is_none_or(|b| off < b.0) {
                        best = Some((off, (a, a + long)));
                    }
                }
            }
        }
    }
    best.map(|b| b.1).ok_or(wrong)
}

fn part(line: &Line, away: (f64, f64), p: P) -> Part {
    part_at(line, away, &line.passes(p, flat(line)))
}

/// The same of a place that is at any of `at`, each how far along.
fn part_at(line: &Line, (from, to): (f64, f64), at: &[f64]) -> Part {
    let (len, near) = (line.len(), edge(line));
    // (an outline can pass a place twice: then it is there as long as one of the two is)
    let of = |s: f64| {
        let s = if line.closed {
            from - near + (s - from + near).rem_euclid(len)
        } else {
            s
        };
        let ends = if line.closed {
            (true, true)
        } else {
            (from > LEFT, to < len - LEFT)
        };
        let at_cut = |c: f64, cut: bool| cut && (s - c).abs() < near;
        if at_cut(from, ends.0) || at_cut(to, ends.1) {
            Part::Edge
        } else if s > from - near && s < to + near {
            Part::Gone
        } else {
            Part::Kept
        }
    };
    let all: Vec<Part> = at.iter().copied().map(of).collect();
    match all.first() {
        Some(x) if all.iter().all(|y| x == y) => *x,
        _ => Part::Edge,
    }
}

fn all_tabs(s: &Seen) -> impl Iterator<Item = &(OperationId, P)> {
    s.tabs.iter().chain(&s.waiting)
}

/// A trim changes its own shape and what a piece of it joins at a cut, and nothing else. `away` is the part of `b` that went, `took` are the
/// shapes that are not there as they were, and `now` what was made.
fn only_at_cuts(
    b: &Seen,
    (from, to): (f64, f64),
    red: &Line,
    (before, took): (&[Seen], &[&Seen]),
    (after, now): (&[Seen], &[&Seen]),
) -> Vec<String> {
    let (line, len) = (&b.line, b.line.len());
    // each cut, and how far the part beside it goes on that stays
    let sides = match line.closed {
        true => {
            let left = len - (to - from);
            [(from, -left), (to, left)]
        }
        false => [(from, -from), (to, len - to)],
    };
    let sides: Vec<_> = sides.into_iter().filter(|s| s.1.abs() > LEFT).collect();
    let red = [red.at(0.0), red.at(red.len())];
    let at_cut = |p: P| {
        let cut = |s: f64| {
            let by = |q: &P| far(*q, line.at(s));
            let [x, y] = &red;
            far(if by(x) <= by(y) { *x } else { *y }, p) <= NEAR
        };
        sides.iter().any(|s| cut(s.0))
    };
    let name = |x: &Seen| format!("shape {} ({:?})", x.shape.get(), x.label);
    let mut bad = vec![];
    for x in took {
        if ![0.0, x.line.len()]
            .into_iter()
            .any(|s| at_cut(x.line.at(s)))
        {
            bad.push(format!("{} joined, and ends at no cut", name(x)));
        }
        if x.ops != b.ops || x.made_by.is_some() {
            let text = "joined, and is cut by others or made from something";
            bad.push(format!("{} {text}", name(x)));
        }
    }
    for a in now {
        let beside = |s: &(f64, f64)| line.at(s.0 + (s.1 / 2.0).clamp(-5.0, 5.0));
        // (the short pieces of a curve, cut elsewhere, are this far apart)
        let near = flat(line);
        if !sides.iter().any(|s| a.line.on(beside(s)).1 < near) {
            bad.push(format!("{} has no piece in it", name(a)));
        }
    }
    let follows = |x: &Seen| {
        let changed = |s: &_| *s == b.shape || took.iter().any(|t| t.shape == *s);
        x.nth > 0 || x.made_by == Some(Maker::Text) || x.from.iter().any(changed)
    };
    let others = (before.iter())
        .filter(|x| x.shape != b.shape && !follows(x) && took.iter().all(|t| t.shape != x.shape));
    for x in others {
        let same = |a: &Seen| {
            (a.shape, a.within, a.nth) == (x.shape, x.within, x.nth)
                && (a.line.closed, &a.line.pts, a.native) == (x.line.closed, &x.line.pts, x.native)
                && (&a.ops, &a.label, a.start) == (&x.ops, &x.label, x.start)
                && (&a.tabs, &a.waiting) == (&x.tabs, &x.waiting)
        };
        if !after.iter().any(same) {
            bad.push(format!("{} was no part of it, and changed", name(x)));
        }
    }
    bad
}

/// The faults of the click `cut`, and which of `before` it changed: the shape itself and those its pieces joined. Marks what they are now
/// in `used`.
pub fn judge(
    before: &[Seen],
    after: &[Seen],
    did: &Did,
    cut: &Cut,
    used: &mut [bool],
) -> (Vec<Fault>, Vec<usize>) {
    let own = |b: &Seen| did.pieces == Some(b.shape) && b.nth == 0;
    let Some(own) = before.iter().position(own) else {
        return Default::default();
    };
    let b = &before[own];
    let linked = |s: &Seen| {
        s.made_by
            .is_some_and(|m| !matches!(m, Maker::Text | Maker::Set))
    };
    let was = |a: &Seen| before.iter().find(|x| (x.shape, x.nth) == (a.shape, a.nth));
    // an open path whose outline is another one joined
    let joined = |x: &Seen| !x.line.closed && !linked(x) && x.shape != b.shape;
    let as_it_was =
        |a: &Seen| (before.iter()).any(|x| x.shape == a.shape && x.line.pts == a.line.pts);
    let changed = |a: &Seen| match was(a) {
        None => !linked(a) && a.nth == 0,
        Some(x) => x.shape == b.shape || joined(x) && !as_it_was(a),
    };
    let now: Vec<usize> = (0..after.len()).filter(|k| changed(&after[*k])).collect();
    now.iter().for_each(|k| used[*k] = true);
    let now: Vec<&Seen> = now.iter().map(|k| &after[*k]).collect();
    let is_left = |x: &Seen| {
        after
            .iter()
            .any(|a| a.shape == x.shape && a.line.pts == x.line.pts)
    };
    let took = |x: &Seen| joined(x) && !is_left(x);
    let mut judged: Vec<usize> = (0..before.len()).filter(|k| took(&before[*k])).collect();
    let took: Vec<&Seen> = judged.iter().map(|k| &before[*k]).collect();
    judged.push(own);

    let mut bad = vec![];
    let mut fault = |what, wrong, text: String| {
        bad.push(Fault {
            what,
            wrong,
            made: None,
            text: format!("shape {} trimmed at {:.3?}: {text}", b.shape.get(), cut.at),
        });
    };
    // (the copies of an array are not looked at)
    let copy = |x: &Seen| x.nth > 0 && x.within.is_none();
    let others: Vec<&Line> = (before.iter())
        .filter(|x| (x.shape, x.nth) != (b.shape, b.nth) && !copy(x))
        .map(|x| &x.line)
        .collect();
    let (same, flat) = (if b.native { SAME } else { CHANGED }, flat(&b.line));
    let mut say = None;

    // the outline itself: what stays, and what was shown in red
    let red = Line::new(cut.red.clone(), false, vec![]);
    let away = match gone(&b.line, &others, cut.at, &red) {
        Ok(away) => away,
        Err(why) => {
            fault(What::Start, Wrong::Misplaced, format!("what is red: {why}"));
            return (bad, judged);
        }
    };
    for text in only_at_cuts(b, away, &red, (before, &took), (after, &now)) {
        fault(What::Start, Wrong::Extra, text);
    }
    let on_now = |p: P| now.iter().any(|a| a.line.on(p).1 < flat);
    for k in 0..200 {
        let p = b.line.at((f64::from(k) + 0.5) / 200.0 * b.line.len());
        let elsewhere = || took.iter().any(|x| x.line.on(p).1 < flat);
        let is = [on_now(p), red.on(p).1 < flat];
        // (at a narrow tip a place on the other side can be this near to where it is cut)
        let at_cut = [0.0, red.len()].iter().any(|s| far(red.at(*s), p) < flat);
        // (and where it crosses itself, one on the other pass)
        let part = match part_at(&b.line, away, &b.line.beside(p, 2.0 * flat)) {
            _ if at_cut => Part::Edge,
            part => part,
        };
        let right = match part {
            Part::Kept => is == [true, false],
            Part::Gone => is[1] && (!is[0] || elsewhere()),
            Part::Edge => is[0] || is[1],
        };
        if !right {
            let text = format!("the outline at {p:.3?} is there and red: {is:?}, {away:.3?}");
            fault(What::Start, Wrong::Misplaced, text);
            break;
        }
    }
    for a in &now {
        let cut_by = was(a).map_or(&b.ops, |x| &x.ops);
        if a.ops != *cut_by || a.ops != b.ops {
            let text = format!("shape {} is cut by others", a.shape.get());
            fault(What::Tab, Wrong::Lost, text);
        }
    }

    // the tabs of it and of what joined, those that wait on an open path too
    let mut there: Vec<(OperationId, P)> = now.iter().flat_map(|a| all_tabs(a)).copied().collect();
    let mut met: Vec<(OperationId, P)> = vec![];
    let mut missing = vec![];
    let own = all_tabs(b).map(|t| (t, part(&b.line, away, t.1), same));
    let theirs = took
        .iter()
        .flat_map(|x| all_tabs(x))
        .map(|t| (t, Part::Kept, SAME));
    for (t, part, tol) in own.chain(theirs) {
        let near = |x: &(OperationId, P)| x.0 == t.0 && far(x.1, t.1) <= tol;
        let k = there.iter().position(near);
        match (part, k) {
            (Part::Gone, _) => say = Some(What::Tab),
            (_, Some(k)) => met.push(there.swap_remove(k)),
            (Part::Edge, None) => {}
            (Part::Kept, None) if met.iter().any(near) => {}
            (Part::Kept, None) => missing.push(t),
        }
    }
    for t in missing {
        let text = format!("wanted at {:.3?}, others {there:.3?}", t.1);
        fault(What::Tab, Wrong::Lost, text);
    }
    for t in there {
        // (one at a cut moves to the end that is there)
        if part(&b.line, away, t.1) != Part::Edge {
            fault(What::Tab, Wrong::Extra, format!("at {:.3?}", t.1));
        }
    }

    // the start: on an outline that is closed again by what it joined, else there is none
    let starts: Vec<P> = now.iter().filter_map(|a| a.start).collect();
    let round = |p: P| now.iter().any(|a| a.line.closed && a.line.on(p).1 < same);
    let stays = b
        .start
        .filter(|p| part(&b.line, away, *p) == Part::Kept && round(*p));
    let may_be = |p: P, q: P| match part(&b.line, away, p) {
        Part::Kept => far(p, q) <= same,
        Part::Edge => far(p, q) <= 2.0 * edge(&b.line),
        Part::Gone => false,
    };
    match (b.start, stays, starts.first()) {
        (_, Some(p), Some(q)) if far(p, *q) <= same => {}
        (_, Some(p), q) => fault(
            What::Start,
            Wrong::Lost,
            format!("wanted at {p:.3?}, {q:.3?}"),
        ),
        (Some(p), None, None) if part(&b.line, away, p) != Part::Edge => say = Some(What::Start),
        // (one beside a cut can be at the end that is there; one that went does not come back somewhere else)
        (Some(p), None, Some(q)) if may_be(p, *q) => {}
        (_, None, Some(q)) => fault(What::Start, Wrong::Extra, format!("at {q:.3?}")),
        _ => {}
    }
    // (a path that goes as a whole was taken away on purpose)
    if let Some(what) = say.filter(|_| !did.said && !now.is_empty()) {
        fault(what, Wrong::Silent, "without a word".into());
    }
    (bad, judged)
}
