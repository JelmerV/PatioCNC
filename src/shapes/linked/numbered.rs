//! The permanent numbers of a linked result that is made again. An edit says what became of each node, but a result is drawn anew from
//! its sources, so here is worked out which of its points are the ones it had. Its tabs, its start and the corners picked on it then
//! stay where they are.
use super::Feature;
use crate::curve::{Numbers, Seg};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
use crate::selection::Selection;
use crate::shapes::{fillet::cut, to_i, twice_area, CornerKind};
use std::collections::{BTreeSet, HashMap};

/// A linked feature as the last edit found it.
#[derive(Clone, Debug, Default)]
pub(super) struct Before {
    /// Its outlines.
    pub(super) made: Vec<LoopData>,
    /// The source and settings of a fillet.
    pub(super) of: Option<(LoopData, Feature)>,
}

/// How far (1/1000 mm) a point of an outline that was turned along with its source may be from the one that is made there.
const NEAR: i64 = 10;

/// The linked features of `d`, for the refresh after an edit of it.
pub(super) fn before(d: &ProjectData) -> HashMap<(ObjectId, i64), Before> {
    let parts = d.parts.iter().map(|p| (p.id, &p.groups, &p.loops));
    std::iter::once((ObjectId::NONE, &d.groups, &d.loops))
        .chain(parts)
        .flat_map(|(by, groups, loops)| {
            groups.iter().filter_map(move |g| {
                let f = g.linked.as_ref()?;
                let of = match f {
                    Feature::Fillet { source, .. } => {
                        let l = loops.iter().find(|l| l.id == *source);
                        l.map(|l| (l.clone(), f.clone()))
                    }
                    _ => None,
                };
                let made = loops.iter().filter(|l| l.grp == Some(g.id));
                let made = made.cloned().collect();
                Some(((by, g.id), Before { made, of }))
            })
        })
        .collect()
}

/// What a node of a fillet's outline is: the number of the node of the source it comes from, and which of those made for a corner.
type Name = (u32, usize, usize);

/// The outline that the fillet `f` makes of `source`: where its nodes are and what each of them is, and the numbers of the source.
struct Named {
    nodes: Vec<[i64; 2]>,
    names: Vec<Name>,
    source: Numbers,
}

impl Named {
    fn of(source: &LoopData, f: &Feature) -> Option<Self> {
        let Feature::Fillet {
            radius_mm, corners, ..
        } = f
        else {
            return None;
        };
        let (curve, made) = cut(source, CornerKind::Fillet, *radius_mm, corners.as_ref())?;
        let (c, source) = (&made.contour, curve.numbers());
        let nodes = (0..c.node_count()).filter_map(|k| c.node(k));
        Some(Named {
            nodes: nodes.map(|p| p.map(to_i)).collect(),
            names: (made.from.iter().map(|o| (source.at(o.node), o.k, o.n))).collect(),
            source: source.clone(),
        })
    }
}

/// The same node of an outline that runs the other way.
fn turned((at, k, n): Name) -> Name {
    (at, n.saturating_sub(k + 1), n)
}

/// Node `i` of `a` is node `shift + i` of `b`, or `shift - i` when that runs the other way: where all of them are near.
fn listing(a: &[[i64; 2]], b: &[[i64; 2]]) -> Option<(usize, bool)> {
    let n = a.len();
    if n != b.len() || n == 0 {
        return None;
    }
    let near = |p: &[i64; 2], q: &[i64; 2]| (0..2).all(|k| (p[k] - q[k]).abs() <= NEAR);
    let all = |&(shift, back): &(usize, bool)| {
        let to = |i: usize| match back {
            true => (shift + n - i) % n,
            false => (shift + i) % n,
        };
        (0..n).all(|i| near(&a[i], &b[to(i)]))
    };
    let firsts = (0..n).filter(|&k| near(&a[0], &b[k]));
    firsts.flat_map(|k| [(k, false), (k, true)]).find(all)
}

/// The one point of `b` that the first of `a` is, when both have the same sides in order, each in its own direction: moved, or resized
/// along its sides. None when two would do.
fn shifted(a: &[[i64; 2]], b: &[[i64; 2]]) -> Option<usize> {
    let n = a.len();
    if n != b.len() || n < 3 {
        return None;
    }
    let side = |v: &[[i64; 2]], i: usize| {
        let (p, q) = (v[i % n], v[(i + 1) % n]);
        [(q[0] - p[0]) as f64, (q[1] - p[1]) as f64]
    };
    let along = |a: [f64; 2], b: [f64; 2]| {
        let across = (a[0] * b[1] - a[1] * b[0]).abs();
        let longer = a[0].hypot(a[1]).max(b[0].hypot(b[1]));
        // the end of the shorter side lies this near the longer one: both are rounded
        a[0] * b[0] + a[1] * b[1] > 0.0 && across <= 4.0 * longer
    };
    let mut firsts = (0..n).filter(|k| (0..n).all(|i| along(side(a, i), side(b, i + k))));
    firsts.next().filter(|_| firsts.next().is_none())
}

/// The straight sides of a curve, and what is bowed between two of them: the node each begins at, how many segments it has and
/// whether it is bowed. A corner that was stretched can have more segments than the arc it was.
fn runs(l: &LoopData) -> Option<Vec<(usize, usize, bool)>> {
    let segs = &l.native()?.contour().segs;
    let n = segs.len();
    let bowed = |k: usize| !matches!(segs[k % n], Seg::Line { .. });
    let first = (0..n).find(|&k| !bowed(k))?;
    let mut out: Vec<(usize, usize, bool)> = vec![];
    for k in first..first + n {
        match out.last_mut() {
            Some(last) if last.2 && bowed(k) => last.1 += 1,
            _ => out.push((k % n, 1, bowed(k))),
        }
    }
    Some(out)
}

/// The nodes of `a` that `b` has, and whether that runs the other way, when both have straight and bowed sides in the same order: for a
/// fillet that could not be made for a while and was stretched meanwhile. None when that fits at more than one place.
fn alike(a: &LoopData, b: &LoopData) -> Option<(Vec<(usize, usize)>, bool)> {
    let (x, y) = (runs(a)?, runs(b)?);
    let n = x.len();
    if n != y.len() {
        return None;
    }
    let back = (twice_area(a) > 0.0) != (twice_area(b) > 0.0);
    let other = |shift: usize, i: usize| match back {
        true => (shift + n - i) % n,
        false => (shift + i) % n,
    };
    let mut shifts = (0..n).filter(|&s| (0..n).all(|i| x[i].2 == y[other(s, i)].2));
    let shift = shifts.next().filter(|_| shifts.next().is_none())?;
    let (from, to) = (a.nodes().len(), b.nodes().len());
    let mut pairs = vec![];
    for (i, &(node, count, _)) in x.iter().enumerate() {
        let (first, many, _) = y[other(shift, i)];
        // where the other begins, and with as many segments the nodes inside too
        let inside = if count == many { count } else { 1 };
        pairs.extend((0..inside).map(|k| {
            let on = if back { first + many - k } else { first + k };
            ((node + k) % from, on % to)
        }));
    }
    Some((pairs, back))
}

/// Gives `now`, which is made in the place of the result `was`, the numbers of the points it still has. `before`: the
/// feature as the edit found it; `after`: the source and settings a fillet is made from now.
pub(super) fn again(
    was: &LoopData,
    now: &mut LoopData,
    before: Option<&Before>,
    after: Option<(&LoopData, &Feature)>,
) {
    let (a, b) = (was.nodes(), now.nodes());
    let n = a.len();
    let put = |pairs: Vec<(usize, usize)>, back: bool| -> Numbers {
        let numbers = was.numbers().carried(n, b.len(), pairs);
        if back {
            numbers.turned()
        } else {
            numbers
        }
    };
    let all = |(shift, back): (usize, bool)| {
        let to = |i| (i, if back { shift + n - i } else { shift + i } % n);
        put((0..n).map(to).collect(), back)
    };
    let by_name = || {
        let (old, f) = before?.of.as_ref()?;
        let (source, g) = after?;
        let old = Named::of(old, f)?;
        // an edit that moved or resized the outline too, or a frame of a drag, which counts from its start: then it goes on from
        // the one the last edit made
        let last = before?.made.iter().find(|l| l.id == was.id);
        let of = |l: &LoopData| {
            let (shift, back) = listing(&old.nodes, &l.nodes())?;
            Some((shift, back, l.numbers().clone()))
        };
        let (shift, back, numbers) = of(was).or_else(|| of(last?))?;
        let n = old.nodes.len();
        let new = Named::of(source, g).filter(|x| x.nodes.len() == b.len())?;
        let other = new.source.turned_from(&old.source);
        let at: HashMap<Name, usize> = old.names.into_iter().zip(0..).collect();
        let from = |(to, name): (usize, Name)| {
            let i = *at.get(&if other { turned(name) } else { name })?;
            let i = if back { shift + n - i } else { shift + i } % n;
            Some((i, to))
        };
        let pairs: Vec<_> = new.names.into_iter().enumerate().filter_map(from).collect();
        let numbers = numbers.carried(n, b.len(), pairs);
        Some(if other != back {
            numbers.turned()
        } else {
            numbers
        })
    };
    // an edit of the outline itself, which its source did not follow, comes to nothing
    let as_it_was = || {
        let old = before?.made.iter().find(|l| l.id == was.id)?;
        let (shift, back) = listing(&old.nodes(), &b)?;
        let m = b.len();
        let to = |i| (i, if back { shift + m - i } else { shift + i } % m);
        let numbers = (old.numbers()).carried(m, m, (0..m).map(to));
        Some(if back { numbers.turned() } else { numbers })
    };
    let numbers = (listing(&a, &b).map(all))
        .or_else(as_it_was)
        .or_else(by_name)
        .or_else(|| shifted(&a, &b).map(|k| all((k, false))))
        .or_else(|| alike(was, now).map(|(pairs, back)| put(pairs, back)));
    match numbers {
        Some(numbers) => now.renumber(numbers),
        None => now.number_as(was),
    }
}

/// `sel` with the linked offsets and fillets of what is in it, when a linked fillet of picked corners follows one of these: what turns or
/// mirrors `sel` takes them along. Made again from a turned or mirrored square they would look as they did, and nothing would tell
/// which corner is which.
pub(crate) fn with_results(d: &ProjectData, sel: &Selection) -> Selection {
    let mut all = sel.clone();
    loop {
        let own = |g: &&ShapeGroup| match &g.linked {
            Some(f @ (Feature::Offset { .. } | Feature::Fillet { .. })) => {
                f.sources().all(|s| all.contains(&s))
            }
            _ => false,
        };
        let made: BTreeSet<i64> = d.groups.iter().filter(own).map(|g| g.id).collect();
        let of = |l: &&LoopData| l.grp.is_some_and(|g| made.contains(&g)) && !all.contains(&l.id);
        let more: Vec<_> = d.loops.iter().filter(of).map(|l| l.id).collect();
        if more.is_empty() {
            break;
        }
        all.extend(more);
    }
    let picked = |g: &ShapeGroup| {
        matches!(&g.linked, Some(Feature::Fillet { source, corners: Some(_), .. })
            if all.contains(source) && !sel.contains(source))
    };
    match d.groups.iter().any(picked) {
        true => all,
        false => sel.clone(),
    }
}
