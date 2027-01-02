//! What an offset in the place of a shape must do to the places on that: each goes to the point at the distance beside it, when the offset
//! passes there. Worked out from the outlines alone; what the program says of its parts is not asked.
use super::judge::{Fault, What, Wrong, CHANGED};
use super::seen::{far, Maker, Seen, P};
use patiocnc_core::ids::OperationId;
use patiocnc_core::selection::Selection;

/// The shapes that were offset, or the groups they are in, and by how much (mm, positive).
pub struct Beside {
    pub of: Selection,
    pub by: f64,
}

/// An offset passes a point when it is no farther than this from it: a polyline that stands for a curve is this far off.
const ON_IT: f64 = 0.03;
/// A place this near the end of a side (mm) can go with either.
const AT_END: f64 = 0.06;

/// Where a place `p` of `b` can be on the outlines `now` and needs no word, and whether it is there for sure.
fn there(b: &Seen, p: P, by: f64, now: &[&Seen]) -> (Vec<P>, bool) {
    let s = b.line.on(p).0;
    let ends = (0..b.line.nodes.len()).map(|k| b.line.node(k).0);
    let at_end = ends.clone().any(|q| far(p, q) < AT_END);
    let (u, v) = (b.line.at(s - 1e-3), b.line.at(s + 1e-3));
    let len = far(u, v).max(1e-12);
    let right = [(v[1] - u[1]) / len, (u[0] - v[0]) / len];
    let beside = [by, -by].map(|by| [p[0] + by * right[0], p[1] + by * right[1]]);
    let on = |q: &P| now.iter().any(|a| a.line.on(*q).1 < ON_IT);
    let all: Vec<P> = beside.into_iter().filter(on).collect();
    let sure = !at_end && !all.is_empty();
    (all, sure)
}

/// How far (radians) a bowed side turns over the short straight piece of it that `p` is on.
fn turn(b: &Seen, p: P) -> f64 {
    let (s, n) = (b.line.on(p).0, b.line.pts.len());
    let k = b.line.along.partition_point(|v| *v <= s).clamp(1, n) - 1;
    let way = |k: usize| {
        let (a, b) = (b.line.pts[k % n], b.line.pts[(k + 1) % n]);
        (b[1] - a[1]).atan2(b[0] - a[0])
    };
    let corner = |k: usize| b.line.nodes.contains(&(k % n));
    let by = |k: usize| {
        let by = (way(k + n) - way(k + n - 1)).rem_euclid(std::f64::consts::TAU);
        by.min(std::f64::consts::TAU - by)
    };
    let at = [k, k + 1].into_iter().filter(|k| !corner(*k));
    at.map(by).fold(0.0, f64::max)
}

/// The faults of the shapes that were offset in place, and which of `before` they are. What came of them is marked in `used`.
pub fn judge(
    before: &[Seen],
    after: &[Seen],
    did: &Beside,
    said: bool,
    used: &mut [bool],
) -> (Vec<Fault>, Vec<usize>) {
    let (mut bad, mut judged) = (vec![], vec![]);
    let new = |a: &Seen| !before.iter().any(|b| b.shape == a.shape) && a.made_by.is_none();
    let is_of = |b: &Seen| did.of.contains(&b.shape) || b.top.is_some_and(|t| did.of.contains(&t));
    let linked = |s: &Seen| !matches!(s.made_by, None | Some(Maker::Text | Maker::Set));
    // the shape that a new outline is the best offset of
    let source = |a: &Seen| {
        let off = |b: &Seen| {
            let off = a.line.pts.iter().map(|p| b.line.on(*p).1 - did.by);
            off.map(f64::abs).sum::<f64>()
        };
        let of = before.iter().filter(|b| b.nth == a.nth && b.line.closed);
        let of = of.filter(|b| is_of(b)).map(|b| (off(b), b.shape));
        (of.min_by(|x, y| x.0.total_cmp(&y.0))).map(|x| x.1)
    };
    for (i, b) in before.iter().enumerate() {
        let mine = is_of(b);
        let same = |a: &Seen| (a.shape, a.within, a.nth) == (b.shape, b.within, b.nth);
        let Some(own) = after.iter().position(same) else {
            continue;
        };
        if !mine || linked(b) || !b.line.closed || after[own].line.pts == b.line.pts {
            continue;
        }
        judged.push(i);
        let pieces = (0..after.len()).filter(|&k| {
            k == own
                || new(&after[k]) && after[k].nth == b.nth && source(&after[k]) == Some(b.shape)
        });
        let pieces: Vec<usize> = pieces.collect();
        pieces.iter().for_each(|k| used[*k] = true);
        if b.nth > 0 {
            continue;
        }
        let now: Vec<&Seen> = pieces.iter().map(|k| &after[*k]).collect();
        let mut fault = |what, wrong, p: P, at: Option<P>| {
            bad.push(Fault {
                what,
                wrong,
                made: None,
                text: format!(
                    "shape {} offset by {:.3}: {p:.3?} is at {at:.3?}",
                    b.shape.get(),
                    did.by
                ),
            });
        };
        let mut left: Vec<(Option<OperationId>, P)> = vec![];
        for a in &now {
            left.extend(a.tabs.iter().map(|t| (Some(t.0), t.1)));
            left.extend(a.start.map(|p| (None, p)));
        }
        let mut had: Vec<(Option<OperationId>, P)> =
            b.tabs.iter().map(|t| (Some(t.0), t.1)).collect();
        had.extend(b.start.map(|p| (None, p)));
        // those that can only be at one place come first
        had.sort_by_key(|(_, p)| !there(b, *p, did.by, &now).1);
        for (op, p) in had {
            let what = op.map_or(What::Start, |_| What::Tab);
            let (all, sure) = there(b, p, did.by, &now);
            let off = |q: P| all.iter().map(|w| far(*w, q)).fold(f64::INFINITY, f64::min);
            let most = CHANGED + did.by * turn(b, p);
            let own = left.iter().enumerate().filter(|t| t.1 .0 == op);
            let nearest = |by: &dyn Fn(P) -> f64| {
                let near = own.clone().min_by(|x, y| by(x.1 .1).total_cmp(&by(y.1 .1)));
                near.map(|x| (x.0, x.1 .1))
            };
            if sure {
                match nearest(&off) {
                    Some((k, q)) if off(q) < most => drop(left.swap_remove(k)),
                    Some((k, q)) => {
                        left.swap_remove(k);
                        fault(what, Wrong::Misplaced, p, Some(q));
                    }
                    None => fault(what, Wrong::Lost, p, None),
                }
                continue;
            }
            let along = 2.0 * did.by + 0.1 + AT_END;
            // nothing is beside it: it goes along to the next side no farther than the distance, or that is said
            match nearest(&|q| far(p, q)) {
                Some((k, q)) => {
                    left.swap_remove(k);
                    if far(p, q) > along && !said {
                        fault(what, Wrong::Silent, p, Some(q));
                    }
                }
                // (two that come to the same corner are one tab then)
                None => {
                    let one = |t: &(OperationId, P)| Some(t.0) == op && far(t.1, p) < along;
                    if !said && !now.iter().any(|a| a.tabs.iter().any(one)) {
                        fault(what, Wrong::Silent, p, None);
                    }
                }
            }
        }
        for (op, p) in left {
            let what = op.map_or(What::Start, |_| What::Tab);
            fault(what, Wrong::Extra, p, Some(p));
        }
    }
    (bad, judged)
}
