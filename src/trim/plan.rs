//! What a click of Trim takes away, on exact crossings (curves everywhere AC3a, contract 3 of `docs/plans/all-curves.md`).
//!
//! The shape that is trimmed is read as the curve it is, or can be lifted to; the shapes that cross it as what is drawn: the curve of a
//! curve shape, the lines of a polyline. Wherever one meets it, it can be cut: a crossing, a place where they touch, and the two ends of
//! a stretch they share. So can a place where it meets itself.
//!
//! An open end that lies on the other outline but for [`MEET_MM`] meets it too: Extend runs an end on to the points of a curve, and the
//! points of a polyline are on a grid, so few ends lie on a curve exactly. What is left over there, shorter than that, goes along.
use super::P;
use crate::curve::{dist, seg_eval, Along, Contour, CrossLimits, Meet, Moves, Pt, Seg, MIN_LEN_MM};
use crate::i18n::n_;
use crate::model::{native::DERIVE_TOL_MM, LoopData};
use crate::shapes::{bbox, twice_area};
use std::cmp::Ordering;

/// An open end this near (mm) another outline is on it, and a piece no longer than this is none. The pieces of a trim join the ends
/// they meet within the same distance.
pub(crate) const MEET_MM: f64 = 0.01;
/// How far (mm) from the crossing an end can be that runs just past it, at the smallest angle that counts as crossing there (6 degrees).
/// So large is the loop a joint with a gap of [`MEET_MM`] can make, too.
const PAST_MM: f64 = 10.0 * MEET_MM;
/// How far (mm) the box of a shape's points may be from its curve: what its points are derived within, and their rounding.
const BOX_MM: f64 = DERIVE_TOL_MM + 0.001;

/// Why a click trims nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoTrim {
    /// Nothing crosses the shape, or a closed one only once.
    Nothing,
    /// It cannot be found, or not be made: the reason in the words of `why`.
    Refused(&'static str),
}

const TOO_MUCH: &str =
    n_("There are too many crossings here to find them all, so nothing can be trimmed.");
const NOT_MADE: &str =
    n_("The pieces would be too large or have too many points, so nothing can be trimmed.");
const NO_AREA: &str = n_("This closed shape has no area, so it cannot be trimmed.");

/// What a trim click would do: the stretch that goes, and the open pieces that stay.
#[derive(Clone, Debug)]
pub struct TrimPlan {
    /// The stretch that goes, as points to draw.
    pub remove: Vec<P>,
    /// Where the curve that it is gets a node: on which segment, and at which share of the length of that, in order.
    pub(crate) cuts: Vec<(usize, f64)>,
    /// The shape with a node at each cut.
    pub(crate) whole: LoopData,
    /// The open curves that stay, with everything else the shape has. None: all of it goes.
    pub pieces: Vec<LoopData>,
    /// Which ends of each piece are at a cut: its start, its end. The others were ends before.
    pub(crate) cut: Vec<[bool; 2]>,
    /// Which segments of `whole` are in which piece.
    pub(crate) moves: Moves,
}

/// The place `at` on `c`, with the end of a segment named as the start of the next one.
fn named(c: &Contour, at: Along) -> Along {
    let last = c.segs.len() - 1;
    match at {
        Along { seg, t } if t < 1.0 || (seg == last && !c.closed) => at,
        Along { seg, .. } if seg == last => Along { seg: 0, t: 0.0 },
        Along { seg, .. } => Along {
            seg: seg + 1,
            t: 0.0,
        },
    }
}

fn order(a: &Along, b: &Along) -> Ordering {
    a.seg.cmp(&b.seg).then(a.t.total_cmp(&b.t))
}

/// Whether the stretch of segment `i` of `c` from `a` to `b` is too short to be a segment.
fn short(c: &Contour, i: usize, a: f64, b: f64) -> bool {
    let (from, s) = (c.seg_from(i), &c.segs[i]);
    let [p, middle, q] = [a, (a + b) / 2.0, b].map(|t| seg_eval(from, s, t));
    dist(p, q) < MIN_LEN_MM && dist(p, middle) < MIN_LEN_MM
}

/// The place `at`, or the node it is at: no segment is shorter than [`MIN_LEN_MM`].
fn at_node(c: &Contour, at: Along) -> Along {
    let t = match at.t {
        t if short(c, at.seg, 0.0, t) => 0.0,
        t if short(c, at.seg, t, 1.0) => 1.0,
        t => t,
    };
    named(c, Along { t, ..at })
}

fn same(c: &Contour, a: Along, b: Along) -> bool {
    a.seg == b.seg && short(c, a.seg, a.t.min(b.t), a.t.max(b.t))
}

/// The places on `c` of these meetings with `other`, which can be `c` itself. Where a shared stretch goes on, from one segment to the
/// next on either, nothing meets.
fn places(c: &Contour, other: &Contour, met: &[crate::curve::Crossing]) -> Vec<(Along, Along)> {
    let node = |k: &crate::curve::Crossing| (at_node(c, k.a), at_node(other, k.b), k.kind);
    let met: Vec<_> = met.iter().map(node).collect();
    let of = |kind: Meet| met.iter().filter(move |m| m.2 == kind);
    let at = |m: &(Along, Along, Meet), n: &(Along, Along, Meet)| {
        same(c, m.0, n.0) && same(other, m.1, n.1)
    };
    let goes_on: Vec<_> = of(Meet::OverlapEnd)
        .filter(|e| of(Meet::OverlapStart).any(|s| at(e, s)))
        .collect();
    let parts = met.iter().filter(|m| !goes_on.iter().any(|g| at(g, m)));
    parts.map(|m| (m.0, m.1)).collect()
}

/// The shape as the curve that is cut. What it still says it was made with (a fillet, a finger joint) ends with the cut.
fn curve_of(l: &LoopData) -> Option<LoopData> {
    let mut l = l.clone();
    (l.fj, l.fillet) = (None, None);
    l.lifted().ok()
}

/// The two ends of an open contour: where, and the place.
fn ends(c: &Contour) -> Vec<(Pt, Along)> {
    let last = c.segs.len() - 1;
    match c.closed {
        true => vec![],
        false => vec![
            (c.start, Along { seg: 0, t: 0.0 }),
            (c.end(), Along { seg: last, t: 1.0 }),
        ],
    }
}

/// Whether `c` goes no farther than [`PAST_MM`] from the place `a` to the later place `b`, or round from `b` to `a`.
fn at_once(c: &Contour, a: Along, b: Along) -> bool {
    let n = c.segs.len();
    let run = |a: Along, b: Along, count: usize| {
        let mut left = PAST_MM;
        (0..=count).all(|k| {
            let i = (a.seg + k) % n;
            let (from, to) = (
                if k == 0 { a.t } else { 0.0 },
                if k == count { b.t } else { 1.0 },
            );
            let at = |j: u8| {
                seg_eval(
                    c.seg_from(i),
                    &c.segs[i],
                    from + (to - from) * f64::from(j) / 4.0,
                )
            };
            left -= (0..4).map(|j| dist(at(j), at(j + 1))).sum::<f64>();
            left >= 0.0
        })
    };
    run(a, b, b.seg - a.seg) || c.closed && run(b, a, a.seg + n - b.seg)
}

/// Where `c` can be cut by what is drawn of `others` and by itself, in order, each place once.
fn cuts<'a>(c: &Contour, others: impl Iterator<Item = &'a LoopData>) -> Result<Vec<Along>, NoTrim> {
    let limits = CrossLimits::default();
    let refused = |_| NoTrim::Refused(TOO_MUCH);
    let own = c.self_crossings(limits, &|| false).map_err(refused)?;
    // (the tip of a stretch that runs back over itself is one place, at which nothing else is met; and so is a joint with a gap in it,
    // where the path can cross itself on the way over)
    let one_place = |a: Along, b: Along| match order(&a, &b) {
        Ordering::Greater => at_once(c, b, a),
        _ => at_once(c, a, b),
    };
    let own = places(c, c, &own)
        .into_iter()
        .filter(|(a, b)| !same(c, *a, *b) && !one_place(*a, *b));
    let both = own.flat_map(|(a, b)| [a, b]);
    let mut cuts: Vec<Along> = both.collect();
    let b = c.bounds();
    let reach = MEET_MM + BOX_MM;
    let near = |o: &[f64; 4]| (0..2).all(|i| o[i] - reach <= b[i + 2] && b[i] <= o[i + 2] + reach);
    for l in others.filter(|l| bbox(l).is_some_and(|o| near(&o))) {
        let Some(o) = l.outline() else { continue };
        let met = c.crossings(&o, limits, &|| false).map_err(refused)?;
        cuts.extend(places(c, &o, &met).into_iter().map(|p| p.0));
        // an end that stops just short of the other outline, or runs just past it, meets it there: once
        let meets = |end: Pt, on: &Contour| {
            let n = on.nearest(end).filter(|n| n.dist <= MEET_MM)?;
            // (two lines almost along each other cross somewhere, and that says nothing of their ends)
            let crosses = met.iter().any(|m| dist(m.p, end) <= PAST_MM);
            (!crosses).then_some(Along { seg: n.seg, t: n.t })
        };
        let theirs = ends(&o).into_iter().filter_map(|(p, _)| meets(p, c));
        cuts.extend(theirs.map(|a| at_node(c, a)));
        let ours = ends(c).into_iter();
        cuts.extend(ours.filter(|(p, _)| meets(*p, &o).is_some()).map(|e| e.1));
    }
    cuts.sort_by(order);
    cuts.dedup_by(|a, b| same(c, *a, *b));
    Ok(cuts)
}

/// A contour with a node at each of two places.
struct Cut {
    whole: Contour,
    /// Which nodes those are.
    at: [usize; 2],
    /// [`TrimPlan::cuts`].
    cuts: Vec<(usize, f64)>,
}

/// Which share of its length segment `i` of `c` has before `t`.
fn share(c: &Contour, i: usize, t: f64) -> Option<f64> {
    let long = |c: &Contour| c.length(1e-4).ok();
    let one = c.part(i, 1).ok()?;
    match one.segs[0] {
        Seg::Cubic { .. } => {
            let parts = one.split(0, t).ok()?.0;
            let [a, b] = [0, 1].map(|k| parts.part(k, 1).ok().as_ref().and_then(long));
            let (a, b) = (a?, b?);
            Some(a / (a + b)).filter(|s| s.is_finite())
        }
        _ => Some(t),
    }
}

/// `c` with a node at each of the places `a` and `b`.
fn with_nodes(c: &Contour, a: Along, b: Along) -> Option<Cut> {
    let inside = |p: Along| p.t > 0.0 && p.t < 1.0;
    // the later one first, so that the earlier one is still where it was
    let (first, last) = match order(&a, &b) {
        Ordering::Greater => (b, a),
        _ => (a, b),
    };
    let node = |p: Along| p.seg + usize::from(p.t > 0.0);
    let cuts = [first, last].into_iter().filter(|p| inside(*p));
    let cuts: Option<Vec<_>> = cuts.map(|p| Some((p.seg, share(c, p.seg, p.t)?))).collect();
    let (mut c, mut at) = (c.clone(), [node(first), node(last)]);
    if inside(last) {
        c = c.split(last.seg, last.t).ok()?.0;
    }
    if inside(first) {
        let t = if first.seg == last.seg && inside(last) {
            first.t / last.t
        } else {
            first.t
        };
        c = c.split(first.seg, t).ok()?.0;
        at[1] += 1;
    }
    if order(&a, &b) == Ordering::Greater {
        at.reverse();
    }
    Some(Cut {
        whole: c,
        at,
        cuts: cuts?,
    })
}

fn long(c: &Contour) -> bool {
    dist(c.start, c.end()) > MEET_MM || c.length(MEET_MM / 10.0).map_or(true, |l| l > MEET_MM)
}

/// The run of segments of `c` from node `from` to node `to`, which on a closed contour can go past its end: the first and how many.
fn run(c: &Contour, from: usize, to: usize) -> (usize, usize) {
    let n = c.segs.len();
    match to.cmp(&from) {
        Ordering::Greater => (from, to - from),
        _ if c.closed => (from, to + n - from),
        _ => (from, 0),
    }
}

/// What a click at `at` on `target` would do: the part between the two cuts beside it goes. An open end is such a cut when there is
/// another one. `loops` are the shapes of the drawing, among which `own` is the target as it is drawn.
pub fn plan_trim(
    target: &LoopData,
    loops: &[LoopData],
    own: usize,
    at: P,
) -> Result<TrimPlan, NoTrim> {
    let none = NoTrim::Nothing;
    let refused = NoTrim::Refused(NOT_MADE);
    if target.pt.is_some() || target.pts.len() < 4 {
        return Err(none);
    }
    let old = curve_of(target).ok_or_else(|| {
        match target.closed() && twice_area(target).abs() < 1e-6 {
            true => NoTrim::Refused(NO_AREA),
            false => refused,
        }
    })?;
    let n = old.native().ok_or(refused)?;
    let (c, ce) = (n.contour(), n.error_bound());
    let others = loops.iter().enumerate().filter(|(i, _)| *i != own);
    let mut cuts = cuts(c, others.map(|o| o.1))?;
    if cuts.len() < if c.closed { 2 } else { 1 } {
        return Err(none);
    }
    cuts.extend(ends(c).into_iter().map(|e| e.1));
    cuts.sort_by(order);
    cuts.dedup_by(|a, b| same(c, *a, *b));
    let click = c.nearest(at).ok_or(none)?;
    let click = named(
        c,
        Along {
            seg: click.seg,
            t: click.t,
        },
    );
    // the stretches between the cuts; on a closed shape the last one goes past its start
    let count = cuts.len() - usize::from(!c.closed);
    let after = cuts.partition_point(|x| order(x, &click) != Ordering::Greater);
    let here = match c.closed {
        true => (after + count - 1) % count,
        // (a click on the last end is on the last stretch)
        false => after.saturating_sub(1).min(count - 1),
    };
    // one too short to click on lies at the click: the next one is meant, and at the far end of an open shape the one before
    let order: Vec<usize> = match c.closed {
        true => (here..count).chain(0..here).collect(),
        false => (here..count).chain((0..here).rev()).collect(),
    };
    for k in order {
        let (a, b) = (cuts[k], cuts[(k + 1) % cuts.len()]);
        let cut = with_nodes(c, a, b).ok_or(refused)?;
        let gone = run(&cut.whole, cut.at[0], cut.at[1]);
        let Ok(stretch) = cut.whole.part(gone.0, gone.1) else {
            continue;
        };
        if !long(&stretch) {
            continue;
        }
        return take(&old, cut, gone, ce);
    }
    Err(none)
}

/// The plan that takes the run `gone` of segments out of the outline of `old` with nodes at the cuts.
fn take(
    old: &LoopData,
    Cut { whole, cuts, .. }: Cut,
    gone: (usize, usize),
    ce: Option<f64>,
) -> Result<TrimPlan, NoTrim> {
    let refused = |_| NoTrim::Refused(NOT_MADE);
    let count = whole.segs.len();
    let (mut from, mut n) = gone;
    if whole.closed {
        // (nothing of it is left: a closed shape is not trimmed away)
        let rest = whole.part((from + n) % count, count - n);
        if !rest.is_ok_and(|c| long(&c)) {
            return Err(NoTrim::Nothing);
        }
    } else {
        // a crumb beside the cut goes along
        let crumb = |from: usize, n: usize| n > 0 && !whole.part(from, n).is_ok_and(|c| long(&c));
        if crumb(from + n, count - from - n) {
            n = count - from;
        }
        if crumb(0, from) {
            (from, n) = (0, n + from);
        }
    }
    let stretch = whole.part(from, n).map_err(|_| NoTrim::Nothing)?;
    let limits = crate::curve::LowerLimits::default();
    let low = stretch.lower(DERIVE_TOL_MM, limits, &|| false);
    let remove = low.map_err(|_| NoTrim::Refused(NOT_MADE))?.pts;
    let edited = whole.without_segs(from, n).map_err(refused)?;
    let cut = match whole.closed {
        true => vec![[true, true]],
        // the part before it and the part after it, when there is one
        false => [(from > 0, [false, true]), (from + n < count, [true, false])]
            .into_iter()
            .filter_map(|(there, cut)| there.then_some(cut))
            .collect(),
    };
    let shape = |c: Contour| {
        let mut l = old.clone();
        l.set_native(c, ce).map(|()| l)
    };
    let pieces: Result<Vec<_>, _> = edited.pieces.into_iter().map(&shape).collect();
    Ok(TrimPlan {
        remove,
        cuts,
        pieces: pieces.map_err(|_| NoTrim::Refused(NOT_MADE))?,
        cut,
        moves: edited.moves,
        whole: shape(whole).map_err(|_| NoTrim::Refused(NOT_MADE))?,
    })
}
