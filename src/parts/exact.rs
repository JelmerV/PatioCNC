//! Start points and manual tabs of shapes that become a Part, kept where they are to the last bit.
//!
//! Both are measured again on the placed shape (`shape_world`, `tab_on`), which can move them by a rounding error of some 1e-14 mm.
//! That is enough to change the program: a start in the middle of an edge with an odd length in 1/1000 mm lies halfway between two
//! numbers the program can hold, and the error decides which one it writes. So the values stored in the Part are the ones nearest to
//! the true ones that come out right when placed.
use super::{shape_world, tab_on, to_world};
use crate::ids::ObjectId;
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt};
use crate::shapes;
use std::collections::{HashMap, HashSet};

/// How many steps of rounding error the search goes to each side: for a start (one number), and for a tab (two).
const START_STEPS: i32 = 256;
const TAB_STEPS: i32 = 12;
/// The tries that makes for one of them, after the first.
const START_TRIES: u64 = 2 * START_STEPS as u64;
const TAB_TRIES: u64 = (2 * TAB_STEPS as u64 + 1).pow(2) - 1;

/// Every try goes over all points of a shape. Most points that all tries after the first may go over, for everything made in one go
/// ([`shares`] says how much of it each Part gets); beyond it only the values as they are get a try.
pub(crate) const SEARCH_WORK: u64 = 100_000_000;

#[cfg(test)]
thread_local! {
    /// The points gone over by tries on this thread, first tries included.
    pub(crate) static WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The points gone over by the searches on this thread, counted from zero again after `reset`.
#[cfg(test)]
pub(crate) fn exact_work(reset: bool) -> u64 {
    WORK.with(|w| if reset { w.replace(0) } else { w.get() })
}

/// The most work [`settle`] can spend on shapes with these starts and these tabbed shapes, from both origins `make::settled` tries.
pub(super) fn need(loops: &[LoopData], tabs: &[PartTabPt]) -> u64 {
    let points: HashMap<ObjectId, u64> = loops.iter().map(|l| (l.id, points(l))).collect();
    let starts = (loops.iter().filter(|l| l.start.is_some())).map(points_of(START_TRIES));
    let tabs = tabs.iter().map(|t| {
        let n = points.get(&t.s).copied().unwrap_or(0);
        n.saturating_mul(TAB_TRIES)
    });
    (starts.chain(tabs).fold(0, u64::saturating_add)).saturating_mul(2)
}

/// `work` divided over Parts that can use `needs`: what a small need asks for is given in full, and the large ones share the rest
/// equally. So a few outlines that cannot come out right however long they are searched take nothing from the others.
pub(super) fn shares(needs: &[u64], work: u64) -> Vec<u64> {
    let mut order: Vec<usize> = (0..needs.len()).collect();
    order.sort_by_key(|&k| needs[k]);
    let mut out = vec![0; needs.len()];
    let mut left = work;
    for (done, k) in order.into_iter().enumerate() {
        out[k] = needs[k].min(left / (needs.len() - done) as u64);
        left -= out[k];
    }
    out
}

fn points(l: &LoopData) -> u64 {
    l.pts.len() as u64 / 2
}

fn points_of(tries: u64) -> impl Fn(&LoopData) -> u64 {
    move |l| points(l).saturating_mul(tries)
}

/// The tries of a search: the first always, more as long as `left` pays `cost` for each.
fn paid<'a, T>(
    tries: impl Iterator<Item = T> + 'a,
    left: &'a mut u64,
    cost: u64,
) -> impl Iterator<Item = T> + 'a {
    tries.enumerate().map_while(move |(k, t)| {
        if k > 0 {
            *left = left.checked_sub(cost)?;
        }
        #[cfg(test)]
        WORK.with(|w| w.set(w.get() + cost));
        Some(t)
    })
}

/// `0, 1, -1, 2, -2, …` up to `n` steps to each side.
fn around(n: i32) -> impl Iterator<Item = f64> + Clone {
    std::iter::once(0.0).chain((1..=n).flat_map(|k| [f64::from(k), -f64::from(k)]))
}

/// Moves the start points and tabs of `part`, just made, by rounding errors until `inst` places them on `starts` (by shape) and
/// `tabs` (each a point and the direction of the outline there; none for a tab that is on no outline).
/// One for which there is no such value keeps the one it has, and the answer is false; with `all_or_none` the search ends there. That is common: with the Part's origin 64 mm or
/// more from a shape's points the numbers are too coarse to reach every place (150 of 400 random groups with starts and tabs).
pub(super) fn settle(
    inst: &PartInstance,
    part: &mut PartDef,
    starts: &[Option<[f64; 2]>],
    tabs: &[Option<([f64; 2], [f64; 2])>],
    all_or_none: bool,
    left: &mut u64,
) -> bool {
    let mut all = true;
    for (l, want) in part.loops.iter_mut().zip(starts) {
        if let (Some(f), Some(want)) = (l.start, want) {
            let placed = shape_world(inst, l);
            let lands = |f: f64| {
                let p = shapes::point_at_fraction(l, f).map(|p| to_world(inst, p))?;
                let (f, _) = shapes::fraction_at(&placed, p)?;
                shapes::point_at_fraction(&placed, f)
            };
            let found = paid(around(START_STEPS), left, points(l))
                .map(|k| f + k * f64::EPSILON / 4.0)
                .find(|f| lands(*f) == Some(*want));
            all &= found.is_some();
            if all_or_none && !all {
                return false;
            }
            l.start = found.or(l.start);
        }
    }
    let tabbed: HashSet<ObjectId> = part.tabs.iter().map(|t| t.s).collect();
    let placed: HashMap<ObjectId, LoopData> = (part.loops.iter())
        .filter(|l| tabbed.contains(&l.id))
        .map(|l| (l.id, shape_world(inst, l)))
        .collect();
    for (t, want) in part.tabs.iter_mut().zip(tabs) {
        let (Some(want), Some(placed)) = (want, placed.get(&t.s)) else {
            continue;
        };
        // a step the size of the error at this place
        let step = f64::EPSILON * (inst.x.abs().max(inst.y.abs()) + 1.0) / 4.0;
        let from = *t;
        let steps = around(TAB_STEPS).flat_map(|j| around(TAB_STEPS).map(move |k| (j, k)));
        let found = paid(steps, left, points(placed))
            .map(|(j, k)| {
                let mut t = from;
                t.x += j * step;
                t.y += k * step;
                t
            })
            .find(|t| {
                tab_on(inst, t, placed)
                    .and_then(|a| shapes::tab_resolve(std::slice::from_ref(placed), t.op, &a))
                    == Some(*want)
            });
        all &= found.is_some();
        if all_or_none && !all {
            return false;
        }
        *t = found.unwrap_or(from);
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_needs_are_met_and_large_ones_share_the_rest() {
        assert_eq!(shares(&[], 100), Vec::<u64>::new());
        assert_eq!(shares(&[5, 1000, 10, 500], 100), [5, 43, 10, 42]);
        assert_eq!(shares(&[u64::MAX, 7], 100), [93, 7]);
        assert_eq!(shares(&[1000, 1000], 1), [0, 1]);
    }
}
