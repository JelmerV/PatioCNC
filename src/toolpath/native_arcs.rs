//! Exact arcs for paths that follow a native curve on its line (CV3b): a run of straight cuts whose ends all lie on one arc of
//! an operation's native curves becomes that arc ([`oppath::ArcSeg`]), with the drawn centre and radius. Nothing is fitted: a
//! run is matched only against arcs the drawing holds, so a polygon, a cubic or a legacy shape keeps its straight cuts.
//!
//! The planner works on the derived points, which lie on the arc to within the µm grid, and its chords stay within the job
//! accuracy's motion share of it. A matched run is replaced by the arc it came from; the emitter writes it as `G2`/`G3` when
//! the post may and its rounding keeps both ends on one radius, else as chords within the same motion share (`ArcSeg::tol`),
//! so a post without arcs cuts no worse than the points did.
//!
//! A run is matched only when every move in it is a straight XY cut at one height, feed, pass and kind, each end lies on the
//! circle within [`ON_ARC`], each chord's middle lies inside the circle by no more than the motion share (plus the µm rounding of its ends) and
//! within the span of one of the drawing's arcs on that circle, and the run turns one way by less than a full turn. Anything
//! else (a tab, a ramp, a lead, a corner slowdown that changes the feed) ends the run, and what is left stays as it was.
//!
//! A compensated wall (Outside, Inside, Pocket) is matched the same way against the circles concentric with the drawing's at
//! the operation's offset distances ([`apply_walls`], CV3c).
use super::input::Contour;
use super::oppath::{arc_sweep, ArcSeg, Cancel, GenError, Item, MoveKind, OpPath};
use crate::curve::{arc_geom, Seg as CurveSeg};
use std::collections::HashMap;
use std::f64::consts::TAU;

/// How far (mm) a planned point may be from a native arc's circle and still be on it: the derived points are on the arc before
/// rounding to the µm grid (0.0007 mm), and transforms and offsets of zero add a little floating-point noise.
pub(super) const ON_ARC: f64 = 0.002;

/// The arcs of an operation's native shapes, grouped by circle: one entry per circle, with the angular spans of its arcs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Circle {
    pub(super) c: [f64; 2],
    pub(super) r: f64,
    /// `(start angle, signed sweep)` of each arc on this circle, radians.
    pub(super) spans: Vec<(f64, f64)>,
}

impl Circle {
    /// Whether the direction `a` (radians) lies within one of the arcs, `slack` radians wider at each end.
    fn covers(&self, a: f64, slack: f64) -> bool {
        self.spans.iter().any(|&(a0, sw)| {
            // the angle from the arc's start, measured the way the arc turns, in [0, 2π)
            let d = if sw >= 0.0 { a - a0 } else { a0 - a };
            let d = d.rem_euclid(TAU);
            d <= sw.abs() + slack || d >= TAU - slack
        })
    }
}

/// The circles of the native shapes among `shapes`, and the motion share their points were read at (the smallest, if they
/// differ). `None` when no shape holds an arc.
pub(super) fn circles(shapes: &[Contour]) -> Option<(Vec<Circle>, f64)> {
    // circles within 1e-6 mm of each other are one: a hash of 1e-6 mm cells finds them without comparing every pair
    const SAME: f64 = 1e-6;
    let mut out: Vec<Circle> = Vec::new();
    let mut seen: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut tol = f64::INFINITY;
    for s in shapes {
        let Some(cv) = s.curve() else { continue };
        for (i, seg) in cv.contour.segs.iter().enumerate() {
            let CurveSeg::Arc { to, bulge } = *seg else {
                continue;
            };
            let g = arc_geom(cv.contour.seg_from(i), to, bulge);
            if !(g.radius.is_finite() && g.radius > 0.0) {
                continue;
            }
            tol = tol.min(cv.tol);
            let same = |c: &Circle| {
                (c.c[0] - g.center[0]).hypot(c.c[1] - g.center[1]) <= 1e-6
                    && (c.r - g.radius).abs() <= 1e-6
            };
            // the first circle within 1e-6 mm of this one: such a circle is filed in this key's cell or a neighbour
            let key = |v: [f64; 3]| v.map(|x| (x / SAME).floor() as i64);
            let k = key([g.center[0], g.center[1], g.radius]);
            let mut hit: Option<usize> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dr in -1..=1 {
                        let n = [k[0] + dx, k[1] + dy, k[2] + dr];
                        for &j in seen.get(&n).into_iter().flatten() {
                            if same(&out[j]) && hit.is_none_or(|h| j < h) {
                                hit = Some(j);
                            }
                        }
                    }
                }
            }
            match hit {
                Some(j) => out[j].spans.push((g.a0, g.sweep)),
                None => {
                    seen.entry(k).or_default().push(out.len());
                    out.push(Circle {
                        c: g.center,
                        r: g.radius,
                        spans: vec![(g.a0, g.sweep)],
                    });
                }
            }
        }
    }
    (!out.is_empty() && tol.is_finite()).then_some((out, tol))
}

/// A straight cut along the wall (`MoveKind::Cut`, or `Ramp` descending along it), flat or sloping: its end, the height at its
/// end, feed, pass, kind and lap.
fn any_cut(it: &Item, cur: [f64; 3]) -> Option<([f64; 2], f64, f64, u32, MoveKind, bool)> {
    let Item::Move(s) = it else { return None };
    if s.rapid || !matches!(s.kind, MoveKind::Cut | MoveKind::Ramp) {
        return None;
    }
    let to = [s.x().unwrap_or(cur[0]), s.y().unwrap_or(cur[1])];
    Some((to, s.z().unwrap_or(cur[2]), s.feed, s.pass, s.kind, s.lap))
}

/// A feed move that goes nowhere from `cur`: not rapid, and X, Y and Z (where given) where the tool already is, to a nanometre (the
/// end of a lead-in arc is worked out on its own and can miss the wall's start in the last digit).
fn still_feed(it: &Item, cur: [f64; 3]) -> bool {
    let Item::Move(s) = it else { return false };
    !s.rapid
        && s.x().is_none_or(|x| (x - cur[0]).abs() < 1e-6)
        && s.y().is_none_or(|y| (y - cur[1]).abs() < 1e-6)
        && s.z().is_none_or(|z| (z - cur[2]).abs() < 1e-6)
}

/// Where the tool is after `it`, from `cur`.
fn after(it: &Item, cur: [f64; 3]) -> [f64; 3] {
    match it {
        Item::Move(s) => [
            s.x().unwrap_or(cur[0]),
            s.y().unwrap_or(cur[1]),
            s.z().unwrap_or(cur[2]),
        ],
        Item::Arc(a) => [a.to[0], a.to[1], a.z.unwrap_or(cur[2])],
        _ => cur,
    }
}

/// Whether the chord `p`–`q` stands for a piece of `c` turning `ccw`: both ends on the circle, its middle inside the circle by
/// at most `tol` (a chord of the arc, not a line that only touches it), turning the right way by less than a half turn, within
/// one of the drawing's arcs. Rejects sub-nanometre chords (< 1e-6 mm) so `arc_sweep` cannot treat a tiny chord as a full turn.
fn on(c: &Circle, p: [f64; 2], q: [f64; 2], ccw: bool, tol: f64) -> bool {
    if (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-6 {
        return false;
    }
    let dist = |a: [f64; 2]| (a[0] - c.c[0]).hypot(a[1] - c.c[1]);
    if (dist(p) - c.r).abs() > ON_ARC || (dist(q) - c.r).abs() > ON_ARC {
        return false;
    }
    let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    let sag = c.r - dist(mid);
    // a chord of the derived points stands at most `tol` inside, plus the µm rounding of its ends (QUANT_ERR_MM)
    if sag < -ON_ARC || sag > tol + crate::curve::QUANT_ERR_MM {
        return false;
    }
    let (u, v) = (
        [p[0] - c.c[0], p[1] - c.c[1]],
        [q[0] - c.c[0], q[1] - c.c[1]],
    );
    let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
    if turn == 0.0 || (turn > 0.0) != ccw {
        return false;
    }
    let slack = ON_ARC / c.r;
    let am = (mid[1] - c.c[1]).atan2(mid[0] - c.c[0]);
    c.covers(am, slack)
}

/// [`restore`] on a planned path from `from`, against the arcs of `shapes` (nothing to do when none holds one).
pub(super) fn apply(
    path: &mut OpPath,
    from: [f64; 3],
    shapes: &[Contour],
    cancel: &Cancel,
) -> Result<(), GenError> {
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    if let Some((circles, tol)) = circles(shapes) {
        restore(&mut path.items, from, &circles, tol, tol, cancel)?;
    }
    Ok(())
}

/// [`restore`] on a compensated wall (CV3c): the wall of a native arc at distance `d` from it is the concentric arc of radius
/// `r + d` or `r - d` over the same angles, so a run of cuts on such a circle becomes that arc, with the drawn centre. `dists`
/// are the distances (mm) the operation offsets its shapes by: the tool's radius at each depth, with any stock left on the
/// walls. `kern` is the kernel share the walls were offset within (`OpCtx::kern`): a chord of the wall may stand inside its
/// circle by that and the motion share. Nothing is fitted: a run is matched only against those circles, as on the line.
pub(super) fn apply_walls(
    items: &mut Vec<Item>,
    from: [f64; 3],
    shapes: &[Contour],
    dists: &[f64],
    kern: Option<f64>,
    cancel: &Cancel,
) -> Result<(), GenError> {
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    if let Some((drawn, tol)) = circles(shapes) {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let walls = concentric(&drawn, dists);
        if !walls.is_empty() {
            // the wall's chords stand inside its circle by the points' motion share and the offset's kernel share
            restore(items, from, &walls, tol, tol + kern.unwrap_or(0.0), cancel)?;
        }
    }
    Ok(())
}

/// The circles at each of `dists` (mm) from `drawn`, outside and inside (where a radius is left), over the same spans.
pub(super) fn concentric(drawn: &[Circle], dists: &[f64]) -> Vec<Circle> {
    let mut ds: Vec<f64> = dists
        .iter()
        .copied()
        .filter(|d| d.is_finite() && *d > 0.0)
        .collect();
    ds.sort_by(f64::total_cmp);
    ds.dedup_by(|a, b| (*a - *b).abs() <= 1e-9);
    let mut out = Vec::with_capacity(drawn.len() * ds.len() * 2);
    for c in drawn {
        for &d in &ds {
            for r in [c.r + d, c.r - d] {
                if r > ON_ARC {
                    out.push(Circle {
                        c: c.c,
                        r,
                        spans: c.spans.clone(),
                    });
                }
            }
        }
    }
    out
}

/// The circles near a point, by a grid over their bounding boxes, so a path is matched against the few circles it can lie on
/// rather than all of them (a drawing of thousands of holes made every move try every circle).
struct Grid {
    origin: [f64; 2],
    cell: f64,
    cells: HashMap<[i64; 2], Vec<usize>>,
    /// Circles whose box would fill more than [`Grid::MAX_CELLS`] cells: tried for every point.
    big: Vec<usize>,
}

impl Grid {
    const MAX_CELLS: i64 = 64;

    fn new(circles: &[Circle], cancel: &Cancel) -> Result<Self, GenError> {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        let mut sum = 0.0;
        for (i, c) in circles.iter().enumerate() {
            cancel.check_every(i, 256)?;
            for k in 0..2 {
                lo[k] = lo[k].min(c.c[k] - c.r);
                hi[k] = hi[k].max(c.c[k] + c.r);
            }
            sum += 2.0 * c.r;
        }
        let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        // about one circle a cell, never more than 256 cells across
        let cell = (sum / circles.len().max(1) as f64)
            .max(extent / 256.0)
            .max(1e-3);
        let mut g = Grid {
            origin: lo,
            cell,
            cells: HashMap::new(),
            big: Vec::new(),
        };
        for (i, c) in circles.iter().enumerate() {
            cancel.check_every(i, 256)?;
            let a = g.at([c.c[0] - c.r - ON_ARC, c.c[1] - c.r - ON_ARC]);
            let b = g.at([c.c[0] + c.r + ON_ARC, c.c[1] + c.r + ON_ARC]);
            if (b[0] - a[0] + 1) * (b[1] - a[1] + 1) > Self::MAX_CELLS {
                g.big.push(i);
                continue;
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    g.cells.entry([x, y]).or_default().push(i);
                }
            }
        }
        Ok(g)
    }

    fn at(&self, p: [f64; 2]) -> [i64; 2] {
        [0, 1].map(|k| ((p[k] - self.origin[k]) / self.cell).floor() as i64)
    }

    /// The circles whose box holds `p`, in their order in the drawing.
    /// Zero allocation when `self.big` is empty (cells are inserted in ascending circle index order).
    fn near(&self, p: [f64; 2]) -> std::borrow::Cow<'_, [usize]> {
        let cell = self.cells.get(&self.at(p)).map_or(&[][..], Vec::as_slice);
        if self.big.is_empty() {
            return std::borrow::Cow::Borrowed(cell);
        }
        let mut v = Vec::with_capacity(cell.len() + self.big.len());
        v.extend_from_slice(cell);
        v.extend_from_slice(&self.big);
        v.sort_unstable();
        std::borrow::Cow::Owned(v)
    }
}

/// Replace, in `items` (from `from`), each run of two or more straight cuts along one arc of `circles` by that arc. `tol` is the
/// motion share: the most a chord of the run may stand inside the circle, and how finely the arc is written as chords when the
/// post cannot write it. Returns how many runs became arcs.
pub(super) fn restore(
    items: &mut Vec<Item>,
    from: [f64; 3],
    circles: &[Circle],
    tol: f64,
    sag: f64,
    cancel: &Cancel,
) -> Result<usize, GenError> {
    let grid = Grid::new(circles, cancel)?;
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    let mut cur = from;
    let mut made = 0;
    let mut i = 0;
    let mut step = 0;
    while i < items.len() {
        // counted per step, not per item: a run moves `i` by its length and could skip every multiple
        cancel.check_every(step, 256)?;
        step += 1;
        // feeds that do not move, right before a run (the first cut after a plunge, the start of a ramp or what a lead-in
        // leaves, there only to set the feed): the arc writes its own feed, and a line with no motion before the arc is one the
        // independent cross-check cannot pair. Any kind: a ramp's or a plunge's still feed is the same line.
        // (after a lead-in there may be two: a plunge to the height the tool is at, then a cut to where it is)
        let mut k = i;
        while k < items.len() && still_feed(&items[k], cur) {
            k += 1;
        }
        let prev = match out.last() {
            Some(Item::Arc(a)) => Some((a.center, a.ccw)),
            _ => None,
        };
        if let Some((n, arc)) = run_at(&items[k..], cur, circles, &grid, tol, sag, prev) {
            cur = [arc.to[0], arc.to[1], arc.z.unwrap_or(cur[2])];
            out.push(Item::Arc(Box::new(arc)));
            made += 1;
            i = k + n;
        } else {
            cur = after(&items[i], cur);
            out.push(items[i].clone());
            i += 1;
        }
    }
    *items = out;
    Ok(made)
}

/// The longest run of cuts at the start of `items` along one circle, and the arc it becomes: two or more cuts, or a single cut
/// right after an arc (`prev`: that arc's centre and direction) that goes on along the same circle the same way. That is how a
/// full lap ends: a run stops short of a whole turn, and its last chord would otherwise stay a straight cut inside the circle.
fn run_at(
    items: &[Item],
    cur: [f64; 3],
    circles: &[Circle],
    grid: &Grid,
    tol: f64,
    sag: f64,
    prev: Option<([f64; 2], bool)>,
) -> Option<(usize, ArcSeg)> {
    let (q1, z1, feed, pass, kind, lap) = any_cut(items.first()?, cur)?;
    let p0 = [cur[0], cur[1]];
    // (chords, max radial error, arc)
    let mut best: Option<(usize, f64, ArcSeg)> = None;
    let near = grid.near(p0);
    for c in near.iter().map(|&i| &circles[i]) {
        let rerr = |pt: [f64; 2]| ((pt[0] - c.c[0]).hypot(pt[1] - c.c[1]) - c.r).abs();
        for ccw in [true, false] {
            if !on(c, p0, q1, ccw, sag) {
                continue;
            }
            let first = arc_sweep(p0, c.c, q1, ccw).abs();
            // a ramp descends evenly with the angle (a helix); a flat run keeps its height exactly
            let slope = (z1 - cur[2]) / first;
            let (mut n, mut p, mut z, mut swept) = (1, q1, z1, first);
            let mut err = rerr(p0).max(rerr(q1));
            while let Some(next) = items.get(n) {
                let Some((q, zq, f, ps, k, l)) = any_cut(next, [p[0], p[1], z]) else {
                    break;
                };
                let step = arc_sweep(p, c.c, q, ccw).abs();
                let level = if slope == 0.0 {
                    zq == z
                } else {
                    (zq - (cur[2] + slope * (swept + step))).abs() <= tol
                };
                if (f, ps, k, l) != (feed, pass, kind, lap)
                    || !level
                    || !on(c, p, q, ccw, sag)
                    || swept + step >= TAU - 1e-9
                {
                    break;
                }
                err = err.max(rerr(q));
                swept += step;
                p = q;
                z = zq;
                n += 1;
            }
            // Never emit a short arc whose start and end are within 1e-9 mm (arc_sweep treats that as a full turn).
            if (p[0] - p0[0]).hypot(p[1] - p0[1]) < 1e-9 && swept < TAU - 1e-3 {
                continue;
            }
            let goes_on = prev == Some((c.c, ccw));
            let better = best
                .as_ref()
                .is_none_or(|b| n > b.0 || (n == b.0 && err < b.1));
            if (n >= 2 || goes_on) && better {
                best = Some((
                    n,
                    err,
                    ArcSeg {
                        center: c.c,
                        to: p,
                        z: (z != cur[2]).then_some(z),
                        ccw,
                        feed,
                        pass,
                        kind,
                        tol,
                        lap,
                    },
                ));
            }
        }
    }
    best.map(|(n, _, arc)| (n, arc))
}

#[cfg(test)]
mod tests;
