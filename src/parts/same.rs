//! Whether two projects cut the same: what a command that only changes the groups is held to.
use crate::expand;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, ProjectData};
use crate::opkind::OpKind;
use crate::shapes;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

/// How two projects that cut the same shapes match up.
pub(crate) struct Same {
    /// The operations that cut a shape whose start point or tab is a rounding error away: measured again on a shape in a group, not
    /// every number comes out as it was. Nearly always that does not reach the program, but only the program can tell.
    pub rounded: BTreeSet<OperationId>,
    /// For each shape the first one cuts, which of the shapes the second cuts it is.
    pub at: Vec<usize>,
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

/// What `d` cuts, in the order of `expand::cutting`. The tabs of an operation count when it places none now ("Holding tabs" off) as well: they come back with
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
            shape.renumber(crate::curve::Numbers::default());
            (shape.id, shape.grp) = (ObjectId::NONE, None);
            (shape.start, shape.lock) = (None, false);
            // a plug operation works on the area inside, wherever the outline starts
            if l.closed() && !l.ops.is_empty() && l.ops.iter().all(|o| plugs.contains(o)) {
                let n = l.pts.len() / 2;
                let first = (0..n).min_by_key(|&k| (l.pts[2 * k], l.pts[2 * k + 1], k));
                shape.pts.start_at(first.unwrap_or(0));
                shape.pts.renumber(crate::curve::Numbers::default());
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
        self.alike(other) && start && tabs.into_iter().all(tab)
    }

    /// The same outline, wherever it starts and its tabs are.
    fn alike(&self, other: &Self) -> bool {
        (&self.shape, &self.flipped) == (&other.shape, &other.flipped)
            && self.tabs.len() == other.tabs.len()
    }
}

/// The words for each, sorted: for a comparison of what is not cut, where start points and tabs do not matter.
fn sorted(all: &[Cut]) -> Vec<String> {
    let words = |c: &Cut| format!("{:?} {:?} {}", c.shape, c.flipped, c.tabs.len());
    let mut out: Vec<String> = all.iter().map(words).collect();
    out.sort_unstable();
    out
}

/// Finds each of `x` among `y`, wherever it comes there. None when they are not the same shapes.
fn matched(x: &[Cut], y: &[Cut], area: &HashSet<OperationId>) -> Option<Same> {
    let mut out = Same {
        rounded: BTreeSet::new(),
        at: vec![0; x.len()],
    };
    if x.len() != y.len() {
        return None;
    }
    let sorted = |all: &[Cut]| {
        let mut by: Vec<usize> = (0..all.len()).collect();
        by.sort_by_key(|&k| (&*all[k].shape.pts, &all[k].shape.ops));
        by
    };
    let (mine, theirs) = (sorted(x), sorted(y));
    let outline = |a: &usize, b: &usize| {
        (&x[*a].shape.pts, &x[*a].shape.ops) == (&x[*b].shape.pts, &x[*b].shape.ops)
    };
    let mut from = 0;
    // outlines that lie on each other are told apart by the rest of what they say, those that are exactly the same first
    for own in mine.chunk_by(outline) {
        let mut left = theirs[from..from + own.len()].to_vec();
        from += own.len();
        let mut take = |k: usize, same: &dyn Fn(&Cut, &Cut) -> bool| {
            let n = left.iter().position(|&l| same(&x[k], &y[l]))?;
            Some(left.swap_remove(n))
        };
        let mut rest = vec![];
        for &k in own {
            match take(k, &|a, b| a == b) {
                Some(l) => out.at[k] = l,
                None => rest.push(k),
            }
        }
        for k in rest {
            let by = x[k].shape.ops.iter().filter(|o| !area.contains(o));
            let by: Vec<OperationId> = by.copied().collect();
            out.at[k] = match by.is_empty() {
                // not cut, or only cleared around: it does not matter where it starts
                true => take(k, &Cut::alike)?,
                false => take(k, &Cut::near)?,
            };
            out.rounded.extend(by);
        }
    }
    Some(out)
}

/// Whether `a` and `b` cut the same: each operation the same shapes, in any order, with the same start points and tabs; and whether
/// they hold the same shapes, those that are not cut included. None when they do not.
pub(crate) fn same_cut(a: &ProjectData, b: &ProjectData) -> Option<Same> {
    // a plug operation clears the area around its outlines, wherever they start
    let area: HashSet<OperationId> = (a.ops.iter().filter(|o| o.p.kind == OpKind::Plug))
        .map(|o| o.id)
        .collect();
    let same = matched(&sequence(a), &sequence(b), &area)?;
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
            return None;
        }
    }
    Some(same)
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
