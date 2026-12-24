//! Whether two projects cut the same: what a command that only changes the groups is held to.
use crate::expand;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::shapes;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

/// How two projects differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Differs {
    /// The same shapes are cut, but in another order.
    Order,
    /// A shape, start point or tab is another one, or is cut by something else.
    Shape,
}

/// Where a tab is and the direction of the outline there; none for one that is on no outline.
type On = Option<([f64; 2], [f64; 2])>;

/// A shape as it is cut, without what the groups are meant to change: ids, group marks and locks.
#[derive(Clone, Debug, PartialEq)]
struct Cut {
    shape: LoopData,
    start: Option<[f64; 2]>,
    tabs: Vec<(OperationId, On)>,
    flipped: Vec<OperationId>,
}

/// What `d` cuts, in order. The tabs of an operation count when it places none now ("Holding tabs" off) as well: they come back with
/// that switch.
fn sequence(d: &ProjectData) -> Vec<Cut> {
    let mut d = Cow::Borrowed(d);
    if d.ops.iter().any(|o| !o.p.tabs && o.p.tab_pts.is_some()) {
        d.to_mut().ops.iter_mut().for_each(|o| o.p.tabs = true);
    }
    let e = expand::cutting(&d);
    let mut tabs: HashMap<ObjectId, Vec<_>> = HashMap::new();
    let at: HashMap<ObjectId, usize> = (e.loops.iter().enumerate())
        .map(|(k, l)| (l.id, k))
        .collect();
    let mut flips: HashMap<ObjectId, Vec<OperationId>> = HashMap::new();
    for o in &e.ops {
        for t in o.p.tab_pts.iter().flatten() {
            if let Some(&k) = at.get(&t.s) {
                let on = shapes::tab_resolve(std::slice::from_ref(&e.loops[k]), o.id, t);
                // one on no outline holds nothing, and is not among those of a Part
                if on.is_some() {
                    tabs.entry(t.s).or_default().push((o.id, on));
                }
            }
        }
        for id in o.p.flute.iter().flat_map(|f| &f.flip) {
            flips.entry(*id).or_default().push(o.id);
        }
    }
    let plugs: HashSet<OperationId> = (e.ops.iter().filter(|o| o.p.kind == OpKind::Plug))
        .map(|o| o.id)
        .collect();
    (e.loops.iter())
        .map(|l| {
            let mut shape = l.clone();
            (shape.id, shape.grp) = (ObjectId::NONE, None);
            (shape.start, shape.lock) = (None, false);
            // a plug operation works on the area inside, wherever the outline starts
            if l.closed() && !l.ops.is_empty() && l.ops.iter().all(|o| plugs.contains(o)) {
                let n = l.pts.len() / 2;
                let first = (0..n).min_by_key(|&k| (l.pts[2 * k], l.pts[2 * k + 1], k));
                shape.pts.rotate_left(2 * first.unwrap_or(0));
            }
            Cut {
                shape,
                start: l.start.and_then(|f| shapes::point_at_fraction(l, f)),
                tabs: tabs.remove(&l.id).unwrap_or_default(),
                flipped: flips.remove(&l.id).unwrap_or_default(),
            }
        })
        .collect()
}

/// How far apart (mm) a start point or tab can be for a rounding error.
const ROUNDING: f64 = 1e-9;

fn close(a: &[f64; 2], b: &[f64; 2]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= ROUNDING)
}

impl Cut {
    /// The same, but for rounding errors in the start point and tabs.
    fn near(&self, other: &Self) -> bool {
        let start = match (&self.start, &other.start) {
            (Some(a), Some(b)) => close(a, b),
            (a, b) => a == b,
        };
        let tabs = self.tabs.iter().zip(&other.tabs);
        let tab = |(a, b): (&(OperationId, On), &(OperationId, On))| {
            a.0 == b.0
                && match (&a.1, &b.1) {
                    (Some(a), Some(b)) => close(&a.0, &b.0) && close(&a.1, &b.1),
                    (a, b) => a == b,
                }
        };
        (&self.shape, &self.flipped) == (&other.shape, &other.flipped)
            && start
            && self.tabs.len() == other.tabs.len()
            && tabs.into_iter().all(tab)
    }
}

/// The words for each, sorted: for a comparison without order, which is only made when the one with it fails.
fn sorted(all: &[Cut]) -> Vec<String> {
    let words = |c: &Cut| format!("{:?} {:?} {}", c.shape, c.flipped, c.tabs.len());
    let mut out: Vec<String> = all.iter().map(words).collect();
    out.sort_unstable();
    out
}

/// Whether `a` and `b` cut the same: each operation the same shapes in the same order, with the same start points and tabs; and
/// whether they hold the same shapes, those that are not cut included. Returns the operations that cut a shape whose start point or
/// tab is a rounding error away: measured again on a shape in a group, not every number comes out as it was. Nearly always that does
/// not reach the program, but only the program can tell.
pub(crate) fn same_cut(a: &ProjectData, b: &ProjectData) -> Result<BTreeSet<OperationId>, Differs> {
    let (x, y) = (sequence(a), sequence(b));
    let mut rounded = BTreeSet::new();
    if x != y {
        if sorted(&x) != sorted(&y) {
            return Err(Differs::Shape);
        }
        // the order counts within an operation; one that clears the area of a plug takes its outlines all at once
        for o in a.ops.iter().filter(|o| o.p.kind != OpKind::Plug) {
            let of = |v: &[Cut]| -> Vec<Cut> {
                let own = v.iter().filter(|c| c.shape.uses_operation(o.id));
                own.cloned().collect()
            };
            let (x, y) = (of(&x), of(&y));
            if x == y {
                continue;
            }
            if x.iter().zip(&y).any(|(x, y)| x.shape != y.shape) {
                return Err(Differs::Order);
            }
            if !x.iter().zip(&y).all(|(x, y)| x.near(y)) {
                // equal shapes in another order, or another point on one
                let mut left = y;
                for c in &x {
                    match left.iter().position(|l| c.near(l)) {
                        Some(k) => drop(left.swap_remove(k)),
                        None => return Err(Differs::Shape),
                    }
                }
                return Err(Differs::Order);
            }
            rounded.insert(o.id);
        }
    }
    let skips = |d: &ProjectData| {
        let nested = d.parts.iter().flat_map(|p| &p.children);
        d.instances.iter().chain(nested).any(|i| i.skip)
    };
    if skips(a) || skips(b) {
        let all = |d: &ProjectData| {
            let mut d = d.clone();
            let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
            (d.instances.iter_mut().chain(nested)).for_each(|i| i.skip = false);
            sorted(&sequence(&d))
        };
        if all(a) != all(b) {
            return Err(Differs::Shape);
        }
    }
    Ok(rounded)
}

/// Whether everything `a` cuts is cut the same by `b`, which may cut more: a copy leaves what was there alone.
pub(crate) fn still_cut(a: &ProjectData, b: &ProjectData) -> bool {
    let mut there: HashMap<String, usize> = HashMap::new();
    for c in sequence(b) {
        *there.entry(format!("{c:?}")).or_default() += 1;
    }
    sequence(a).iter().all(|c| {
        let n = there.get_mut(&format!("{c:?}"));
        n.filter(|n| **n > 0).map(|n| *n -= 1).is_some()
    })
}
