//! Corner reliefs on curve shapes: the outline goes round each one on true arcs, and what is left of it stays what it was, with its
//! nodes ([`Contour::with_slot`]). Where that does not work, the area does it with polylines (`reliefs_with_undercut`).
use super::{is_corner, relief_at, Cut, Relief, HAIR_MM};
use crate::curve::{cross, dist, Contour, CrossLimits, Knots, Pt, Route, Seg, Slot};
use crate::model::LoopData;
use crate::shapes;

/// A wall shorter than this (mm) makes no corner.
const WALL_MM: f64 = 0.05;
/// Two lines that turn less than this (the sine) are one wall.
const STRAIGHT: f64 = 1e-3;

/// The closed shapes `loops` with a relief at each inside corner, and how many were made: a shape for each, or `None` for one without.
/// `None` when shapes meet, or a relief meets another shape or joins two stretches of an outline: what comes of that is not one
/// outline for each. Also when a relief that should cut does not: none is left out in silence.
pub(crate) fn reliefs(
    loops: &[&LoopData],
    tool_dia: f64,
    cut: Cut,
    style: Relief,
    undercut: f64,
) -> Option<(Vec<Option<LoopData>>, usize)> {
    let r = tool_dia / 2.0;
    let undercut = if undercut.is_finite() {
        undercut.max(0.0)
    } else {
        0.0
    };
    let shapes = loops.iter().map(|l| l.curve_to_change());
    let shapes: Vec<LoopData> = shapes.collect::<Option<_>>()?;
    let were: Vec<&Contour> = (shapes.iter())
        .map(|l| l.native().map(|n| n.contour()))
        .collect::<Option<_>>()?;
    let alone = |c: &Contour| {
        let met = c.self_crossings(CrossLimits::default(), &|| false);
        met.is_ok_and(|m| m.is_empty())
    };
    if !were.iter().all(|c| alone(c)) || !apart(&were) {
        return None;
    }
    let mut made: Vec<Option<(Contour, Knots)>> = vec![];
    let mut cuts: Vec<Vec<Slot>> = vec![];
    let mut count = 0;
    for (i, c) in were.iter().enumerate() {
        let others = || shapes.iter().enumerate().filter(move |(j, _)| *j != i);
        // a shape inside another is a hole, and one inside that an island
        let depth = others()
            .filter(|(_, o)| shapes::point_in_loop(o, c.start))
            .count();
        let left = (c.signed_area() > 0.0) == (depth % 2 == 0);
        let mut now: Option<(Contour, Knots)> = None;
        let all = slots(c, left, r, cut, style, undercut);
        let open = left == (cut == Cut::Inside);
        for slot in &all {
            let at = now.as_ref().map_or(*c, |n| &n.0);
            match at.with_slot(slot, left, cut == Cut::Inside) {
                Some(next) => {
                    let knots = match &now {
                        Some((mid, was)) => was.then(&next.knots, [c, mid, &next.contour]),
                        None => next.knots,
                    };
                    now = Some((next.contour, knots));
                    count += 1;
                }
                None if is_open(at, slot, open)? => {}
                None => return None,
            }
        }
        made.push(now);
        cuts.push(all);
    }
    let all: Vec<&Contour> = (made.iter().zip(&were))
        .map(|(m, w)| m.as_ref().map_or(*w, |m| &m.0))
        .collect();
    let meets = |(i, cuts): (usize, &Vec<Slot>)| {
        let mut others = all.iter().enumerate().filter(|(j, _)| *j != i);
        others.any(|(_, o)| cuts.iter().any(|slot| slot.meets(o)))
    };
    if !apart(&all) || cuts.iter().enumerate().any(meets) {
        return None;
    }
    let out = shapes.iter().zip(&made).map(|(l, m)| {
        let Some((c, knots)) = m else {
            return Some(None);
        };
        let (mut l, n) = (l.clone(), l.native()?);
        let route = Route {
            source: n.contour().clone(),
            knots: knots.clone(),
            near: true,
        };
        let ce = n.error_bound();
        l.set_cut(c.clone(), ce, route).ok()?;
        Some(Some(l))
    });
    Some((out.collect::<Option<_>>()?, count))
}

/// Whether there is nothing of `c` in `slot` and the slot lies on its `left` side: another relief was there already, or this one stops
/// short of the corner and the walls bend away from it.
fn is_open(c: &Contour, slot: &Slot, left: bool) -> Option<bool> {
    if slot.meets(c) {
        return Some(false);
    }
    let mut l = LoopData::default();
    l.set_native(c.clone(), None).ok()?;
    Some(shapes::point_in_loop(&l, slot.from) == (left == (c.signed_area() > 0.0)))
}

/// Whether no two of the outlines meet.
fn apart(all: &[&Contour]) -> bool {
    let boxes: Vec<[f64; 4]> = all.iter().map(|c| c.bounds()).collect();
    (0..all.len()).all(|i| {
        (0..i).all(|j| {
            let (a, b) = (boxes[i], boxes[j]);
            a[0] > b[2]
                || b[0] > a[2]
                || a[1] > b[3]
                || b[1] > a[3]
                || (all[i].crossings(all[j], CrossLimits::default(), &|| false))
                    .is_ok_and(|m| m.is_empty())
        })
    })
}

/// What the cutter takes out of the inside corners of `c`, whose area is on its left side or not.
fn slots(c: &Contour, left: bool, r: f64, cut: Cut, style: Relief, undercut: f64) -> Vec<Slot> {
    let mut out = vec![];
    for n in 0..c.node_count() {
        let (Some(i), Some(o)) = c.segs_of_node(n) else {
            continue;
        };
        let (Some(p), Some(a), Some(b)) = (c.node(n), c.tangent(i, 1.0), c.tangent(o, 0.0)) else {
            continue;
        };
        let (ua, ub) = ([-a[0], -a[1]], b);
        let psi = cross(ua, ub)
            .abs()
            .atan2(ua[0] * ub[0] + ua[1] * ub[1])
            .to_degrees();
        // a turn towards the area is a corner of the area itself
        let towards = (cross(a, b) > 0.0) == left;
        let long = [wall(c, n, false), wall(c, n, true)];
        if !is_corner(psi) || (cut == Cut::Inside) != towards || long.iter().any(|l| *l < WALL_MM) {
            continue;
        }
        let u = crate::curve::unit([ua[0] + ub[0], ua[1] + ub[1]]);
        let (from, to) = relief_at(p, [ua, ub], long, u, psi, r, style, undercut);
        let radius = r + HAIR_MM;
        out.push(Slot { from, to, radius });
    }
    out
}

/// How long the wall is that leaves node `n`: the lines up to the first that turns, or one curved segment.
fn wall(c: &Contour, n: usize, forward: bool) -> f64 {
    let segs = c.segs.len();
    let mut at = if forward {
        n % segs
    } else {
        (n + segs - 1) % segs
    };
    let ends = |k: usize| -> [Pt; 2] { [c.seg_from(k), c.segs[k].to()] };
    let Seg::Line { .. } = c.segs[at] else {
        let one = Contour::of(c.seg_from(at), vec![c.segs[at]], false);
        return one.length(1e-3).unwrap_or(0.0);
    };
    let [a, b] = ends(at);
    let way = crate::curve::unit([b[0] - a[0], b[1] - a[1]]);
    let mut long = dist(a, b);
    for _ in 1..segs {
        at = if forward { at + 1 } else { at + segs - 1 } % segs;
        let [a, b] = ends(at);
        let on = crate::curve::unit([b[0] - a[0], b[1] - a[1]]);
        let same = cross(way, on).abs() < STRAIGHT && way[0] * on[0] + way[1] * on[1] > 0.0;
        if !same || !matches!(c.segs[at], Seg::Line { .. }) {
            break;
        }
        long += dist(a, b);
    }
    long
}

#[cfg(test)]
mod tests;
