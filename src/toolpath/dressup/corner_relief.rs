//! Corner relief dressup (dogbone and T-bone) for inside corners on Profile and Pocket wall cuts.
//!
//! Reads only [`Role`] and cutter geometry — never operation kinds, `Em`, `Event`, or `post`.
use super::super::geom::{path_f, S};
use super::super::oppath::{MoveKind, PathBuilder};
use super::{DressupSettings, Role};
use crate::clip::{self, Path};
use crate::opsettings::Corners;
use std::sync::{Arc, OnceLock};

/// Corner relief style applied to sharp inside corners on wall cuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::toolpath) enum CornerRelief {
    /// Out and back along the corner bisector by `L = r * (1 / sin(theta / 2) - 1)`.
    Dogbone,
    /// Out and back parallel to the shorter wall (cutting into the longer wall) by the smallest
    /// `t > 0` with `|v + t * d - P| = r`.
    TBone,
    /// The same into the shorter wall. Of a tenon that is its side, which goes into the other part: the notch is out of sight there,
    /// but it takes wood from the tenon, so it is only cut where enough is left ([`has_room`]).
    TBoneShort,
}

impl From<Corners> for CornerRelief {
    fn from(c: Corners) -> Self {
        match c {
            Corners::Dogbone => Self::Dogbone,
            Corners::TBone => Self::TBone,
            Corners::TBoneShort => Self::TBoneShort,
        }
    }
}

/// Interior angles (degrees) that get a relief: corners wider than `MAX_ANGLE` are already nearly reached (and tessellated curves
/// stay untouched, as in `crate::joints`). In one sharper than `MIN_ANGLE` the cutter would go more than 0.6 of its radius into the
/// walls beside the corner (a dogbone; a T-bone 1.4), so it goes without, with a note. Under `SPIKE` it is no corner but a flaw of
/// the drawing.
pub(in crate::toolpath) const MIN_ANGLE: f64 = 45.0;
const MAX_ANGLE: f64 = 140.0;
const SPIKE: f64 = 5.0;

/// One sharp inside corner of the design region that the cutter cannot reach without relief.
#[derive(Debug, Clone, Copy)]
pub(in crate::toolpath) struct DesignCorner {
    /// Design corner point (mm).
    pub(in crate::toolpath) p: [f64; 2],
    /// Unit vector along wall A (towards previous vertex).
    pub(in crate::toolpath) ua: [f64; 2],
    /// Unit vector along wall B (towards next vertex).
    pub(in crate::toolpath) ub: [f64; 2],
    /// Length of straight wall A (mm).
    pub(in crate::toolpath) da: f64,
    /// Length of straight wall B (mm).
    pub(in crate::toolpath) db: f64,
    /// Interior angle between the two walls (radians, in `[MIN_ANGLE, MAX_ANGLE]`).
    pub(in crate::toolpath) theta: f64,
    /// Unit bisector pointing from `p` into the cutter side (towards the offset vertex).
    pub(in crate::toolpath) u: [f64; 2],
}

/// Returns whether a cut of `role` cuts the wall to size and which side (`true` = inside shapes,
/// `false` = outside shapes / notches) receives corner relief.
///
/// Inner pocket rings (`gen > 0`), trochoidal loop rings (`loops: true`), on-line cuts and `Other`
/// never receive corner relief.
pub(in crate::toolpath) fn cut_side(role: Role) -> Option<bool> {
    match role {
        Role::Profile { inside } => Some(inside),
        Role::Finish
        | Role::PocketRing {
            gen: 0,
            loops: false,
            ..
        } => Some(true),
        _ => None,
    }
}

/// Dogbone move length from the offset vertex towards the corner along the bisector (mm):
/// `L = r * (1 / sin(theta / 2) - 1)`.
pub(in crate::toolpath) fn dogbone_len(theta: f64, r: f64) -> f64 {
    r * (1.0 / (theta / 2.0).sin() - 1.0)
}

/// Unit direction of a T-bone move from the offset vertex: parallel to the shorter wall so the
/// relief notch enters the longer wall and leaves the shorter wall untouched, or the other way round (`short`).
pub(in crate::toolpath) fn tbone_dir(c: &DesignCorner, short: bool) -> [f64; 2] {
    if (c.da >= c.db) != short {
        [-c.ub[0], -c.ub[1]]
    } else {
        [-c.ua[0], -c.ua[1]]
    }
}

/// T-bone move length from toolpath vertex `v` in unit direction `d` for design corner `p` and
/// cutter radius `r`: smallest `t > 0` satisfying `|v + t * d - p| = r`.
pub(in crate::toolpath) fn tbone_len(v: [f64; 2], p: [f64; 2], d: [f64; 2], r: f64) -> f64 {
    let w = [v[0] - p[0], v[1] - p[1]];
    let b = w[0] * d[0] + w[1] * d[1];
    let c = w[0] * w[0] + w[1] * w[1] - r * r;
    if c <= 0.0 || b >= 0.0 {
        return 0.0;
    }
    // Analytically `|w x d| == r` so `disc == 0`; clamp small negative rounding noise to 0.
    let disc = (b * b - c).max(0.0);
    (-b - disc.sqrt()).max(0.0)
}

/// Finds all sharp inside corners of `region` on the side the cutter works on (`cut_inside`: `true`
/// for pockets and inside profiles, `false` for outside profiles / notches), using the same angle
/// limits and orientation rule as `crate::joints`.
pub(in crate::toolpath) fn find_design_corners(
    region: &[Path],
    cut_inside: bool,
) -> Vec<DesignCorner> {
    corners_between(region, cut_inside, MIN_ANGLE..=MAX_ANGLE)
}

/// The corners of `region` that a cutter of radius `r` relieves.
pub(in crate::toolpath) fn relieved(
    region: &[Path],
    cut_inside: bool,
    style: CornerRelief,
    r: f64,
) -> Vec<DesignCorner> {
    let mut corners = find_design_corners(region, cut_inside);
    if style == CornerRelief::TBoneShort {
        corners.retain(|c| has_room(region, c, r));
    }
    corners
}

/// How many corners of `region` go without a relief because the wall it would go into has no room for it ([`has_room`]).
pub(in crate::toolpath) fn no_room(
    region: &[Path],
    cut_inside: bool,
    style: CornerRelief,
    r: f64,
) -> usize {
    find_design_corners(region, cut_inside).len() - relieved(region, cut_inside, style, r).len()
}

/// Whether a T-bone may go into the shorter wall of corner `c`: the wall is as long as the cutter is wide, so its far end stays, and
/// what lies behind it is twice as wide as the cutter, so half of a tenon with a notch in both sides is left.
fn has_room(region: &[Path], c: &DesignCorner, r: f64) -> bool {
    const HAIR: f64 = 1e-3;
    let (wall, len) = if c.da >= c.db {
        (c.ub, c.db)
    } else {
        (c.ua, c.da)
    };
    if len < 2.0 * r - HAIR {
        return false;
    }
    // nothing of the outline may lie behind the whole width of the notch: along the wall 0..2r from the corner, and 0..4r into it
    let d = tbone_dir(c, true);
    let det = wall[0] * d[1] - wall[1] * d[0];
    let on = |q: &[i64; 2]| {
        let v = [q[0] as f64 / S - c.p[0], q[1] as f64 / S - c.p[1]];
        [
            (v[0] * d[1] - v[1] * d[0]) / det,
            (wall[0] * v[1] - wall[1] * v[0]) / det,
        ]
    };
    let size = [2.0 * r - HAIR, 4.0 * r - HAIR];
    !region.iter().any(|path| {
        let ends = path.iter().zip(path.iter().cycle().skip(1));
        ends.map(|(a, b)| (on(a), on(b)))
            .any(|(a, b)| crosses(a, b, HAIR, size))
    })
}

/// Whether the line from `a` to `b` comes inside the box from `lo` to `hi`.
fn crosses(a: [f64; 2], b: [f64; 2], lo: f64, hi: [f64; 2]) -> bool {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for k in 0..2 {
        let v = b[k] - a[k];
        if v.abs() < 1e-12 {
            if a[k] <= lo || a[k] >= hi[k] {
                return false;
            }
            continue;
        }
        let (p, q) = ((lo - a[k]) / v, (hi[k] - a[k]) / v);
        (t0, t1) = (t0.max(p.min(q)), t1.min(p.max(q)));
    }
    t0 < t1
}

/// How many corners of `region` go without a relief because they are too sharp (`MIN_ANGLE`).
pub(in crate::toolpath) fn too_sharp(region: &[Path], cut_inside: bool) -> usize {
    corners_between(region, cut_inside, SPIKE..=MIN_ANGLE - 1e-6).len()
}

/// The inside corners of `region` with an interior angle (degrees) in `angles`.
fn corners_between(
    region: &[Path],
    cut_inside: bool,
    angles: std::ops::RangeInclusive<f64>,
) -> Vec<DesignCorner> {
    if region.is_empty() {
        return Vec::new();
    }
    let big =
        region
            .iter()
            .map(|p| clip::area(p))
            .fold(0.0_f64, |m, a| if a.abs() > m.abs() { a } else { m });
    let left_is_region = big > 0.0;
    let mut out = Vec::new();
    for path in region {
        let n = path.len();
        if n < 3 {
            continue;
        }
        let pt = |i: usize| {
            let q = path[i % n];
            [q[0] as f64 / S, q[1] as f64 / S]
        };
        for i in 0..n {
            let (a, p, b) = (pt(i + n - 1), pt(i), pt(i + 1));
            let (va, vb) = ([a[0] - p[0], a[1] - p[1]], [b[0] - p[0], b[1] - p[1]]);
            let (da0, db0) = (va[0].hypot(va[1]), vb[0].hypot(vb[1]));
            if da0 < 0.05 || db0 < 0.05 {
                continue;
            }
            let (ua, ub) = ([va[0] / da0, va[1] / da0], [vb[0] / db0, vb[1] / db0]);
            let theta = (ua[0] * ub[0] + ua[1] * ub[1]).clamp(-1.0, 1.0).acos();
            let psi = theta.to_degrees();
            if !angles.contains(
                &(if (psi - MIN_ANGLE).abs() < 0.01 {
                    MIN_ANGLE
                } else {
                    psi
                }),
            ) {
                continue;
            }
            let turn = (p[0] - a[0]) * (b[1] - p[1]) - (p[1] - a[1]) * (b[0] - p[0]);
            let towards_region = (turn > 0.0) == left_is_region;
            if cut_inside != towards_region {
                continue;
            }
            let bis = [ua[0] + ub[0], ua[1] + ub[1]];
            let bl = bis[0].hypot(bis[1]);
            if bl < 1e-9 {
                continue;
            }
            let u = [bis[0] / bl, bis[1] / bl];
            // Walk past any collinear intermediate nodes so T-bone compares full wall lengths.
            let da = straight_run(n, i, false, ua, &pt);
            let db = straight_run(n, i, true, ub, &pt);
            out.push(DesignCorner {
                p,
                ua,
                ub,
                da,
                db,
                theta,
                u,
            });
        }
    }
    out
}

/// Total straight-wall length starting at vertex `i` in direction `dir` (step +1 if `forward`, -1 otherwise).
fn straight_run(
    n: usize,
    i: usize,
    forward: bool,
    dir: [f64; 2],
    pt: &impl Fn(usize) -> [f64; 2],
) -> f64 {
    let mut len = 0.0;
    let mut cur = i;
    for _ in 0..n {
        let nxt = if forward {
            (cur + 1) % n
        } else {
            (cur + n - 1) % n
        };
        let (a, b) = (pt(cur), pt(nxt));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dy);
        if l < 1e-9 {
            cur = nxt;
            continue;
        }
        let dot = (dx * dir[0] + dy * dir[1]) / l;
        if dot < 0.9995 {
            break;
        }
        len += l;
        cur = nxt;
    }
    len
}

/// The reliefs of a path along the wall: the cutter's radius `r`, and the stock the path leaves on the wall for a finishing pass (0:
/// it cuts the wall to size). A path that leaves stock opens the reliefs that the finishing pass cuts, no other, and none further.
#[derive(Debug, Clone)]
pub(in crate::toolpath) struct Relief {
    pub(in crate::toolpath) r: f64,
    pub(in crate::toolpath) leave: f64,
    pub(in crate::toolpath) fin: Arc<Finishing>,
    /// The corners it may open, where the path is made from less than the whole design (a pocket's cleanup): that has corners of its own.
    pub(in crate::toolpath) only: Option<Arc<Vec<DesignCorner>>>,
}

/// The closed contours of the finishing pass, of the depth passes that leave stock for it (`rough`) and of those that cut a narrow place to
/// size themselves (`narrow`), and the reliefs the finishing pass cuts: worked out once, for the first path that asks.
#[derive(Debug, Default)]
pub(in crate::toolpath) struct Finishing {
    contours: Vec<Vec<[f64; 2]>>,
    rough: Vec<Vec<[f64; 2]>>,
    narrow: Vec<Vec<[f64; 2]>>,
    cuts: OnceLock<Vec<Finished>>,
}

/// A relief the finishing pass cuts: its corner, the vertex it starts from, where it ends, and the one vertex of the depth passes it is
/// opened from (none when no vertex reaches it).
#[derive(Debug)]
struct Finished {
    c: DesignCorner,
    from: [f64; 2],
    end: [f64; 2],
    open: Option<[f64; 2]>,
}

impl Finishing {
    pub(in crate::toolpath) fn new(contours: &[&Path], rough: &[&Path], narrow: &[&Path]) -> Self {
        let mm = |paths: &[&Path]| {
            let paths = paths.iter().filter(|p| !p.is_empty());
            paths.map(|p| path_f(p, false, true)).collect()
        };
        Self {
            contours: mm(contours),
            rough: mm(rough),
            narrow: mm(narrow),
            cuts: OnceLock::new(),
        }
    }

    fn cuts(&self, corners: &[DesignCorner], relief: &Relief, style: CornerRelief) -> &[Finished] {
        self.cuts.get_or_init(|| {
            (self.contours.iter())
                .flat_map(|pts| {
                    let cut = to_size(pts, corners, relief.r, style).into_iter();
                    cut.map(|(i, c, end)| Finished {
                        c,
                        from: pts[i],
                        end,
                        open: self.opened_from(&c, pts[i], relief),
                    })
                })
                .collect()
        })
    }

    /// The vertex of the depth passes from which the relief of corner `c` that starts at `from` is opened: the one of the same corner, else
    /// the nearest. Beside a short wall they have no such vertex, or have one for two corners.
    fn opened_from(&self, c: &DesignCorner, from: [f64; 2], relief: &Relief) -> Option<[f64; 2]> {
        let all = || self.rough.iter().flatten().copied();
        let own = nearest(all(), c, relief.r + relief.leave).map(|(_, v)| v);
        if let Some(v) = own.filter(|v| self.clear(*v, from)) {
            return Some(v);
        }
        let mut near: Vec<(f64, [f64; 2])> = all()
            .map(|v| ((v[0] - from[0]).hypot(v[1] - from[1]), v))
            .filter(|(d, _)| *d <= relief.r + 3.0 * relief.leave)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        (near.into_iter().take(8).map(|(_, v)| v)).find(|v| self.clear(*v, from))
    }

    /// Whether the straight line from `v` to the point `from` of a contour crosses none of the contours: the cutter stays clear of the walls.
    fn clear(&self, v: [f64; 2], from: [f64; 2]) -> bool {
        // up to a hair before the contour it ends on
        let l = (v[0] - from[0]).hypot(v[1] - from[1]);
        let k = 1.0 - (0.01 / l.max(1e-9)).min(1.0);
        let to = [0, 1].map(|a| v[a] + (from[a] - v[a]) * k);
        let side = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        let walls = self.contours.iter().chain(&self.narrow);
        !walls.flat_map(|c| c.windows(2)).any(|w| {
            let apart = (0..2).any(|a| {
                w[0][a].max(w[1][a]) < v[a].min(to[a]) || w[0][a].min(w[1][a]) > v[a].max(to[a])
            });
            !apart
                && side(v, to, w[0]) * side(v, to, w[1]) <= 0.0
                && side(w[0], w[1], v) * side(w[0], w[1], to) < 0.0
        })
    }
}

/// Which of the points `pts` is the vertex of a path `r` from both walls of corner `c`, if one is.
fn nearest(
    pts: impl Iterator<Item = [f64; 2]>,
    c: &DesignCorner,
    r: f64,
) -> Option<(usize, [f64; 2])> {
    let ideal = vertex(c, r);
    let tol = (0.15 * r).max(0.05);
    pts.enumerate()
        .map(|(i, v)| ((v[0] - ideal[0]).hypot(v[1] - ideal[1]), i, v))
        .filter(|(d, _, _)| *d <= tol)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i, v)| (i, v))
}

/// Whether a cutter of radius `r` at the vertex `v` does not reach corner `c` yet.
fn starts(c: &DesignCorner, v: [f64; 2], r: f64) -> bool {
    (v[0] - c.p[0]).hypot(v[1] - c.p[1]) > r + 1e-3
}

/// The vertex of a path `far` from both walls of corner `c`.
fn vertex(c: &DesignCorner, far: f64) -> [f64; 2] {
    let l = far / (c.theta / 2.0).sin();
    [c.p[0] + c.u[0] * l, c.p[1] + c.u[1] * l]
}

/// The way into a relief from the path's vertex: past the first point to the second, and back the same way. The two are one point when it
/// is a straight line.
pub(in crate::toolpath) type Way = [[f64; 2]; 2];

/// The way into the relief `f` for a path with the vertex `v` that leaves `leave` mm on the walls: never past the finishing pass's vertex
/// but along its own relief, so that it cuts nothing the finishing pass does not. A T-bone goes to that vertex first and then all the way.
/// A dogbone stays the stock to leave short of where the finishing pass ends, straight from a vertex in the middle of the corner.
fn way(f: &Finished, v: [f64; 2], leave: f64, style: CornerRelief) -> Way {
    if style != CornerRelief::Dogbone {
        return [f.from, f.end];
    }
    let u = f.c.u;
    let end = [0, 1].map(|k| f.end[k] + u[k] * leave);
    // how far along the middle line of the corner, and beside it
    let out = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]) * u[0] + (a[1] - b[1]) * u[1];
    let aside = ((v[0] - end[0]) * u[1] - (v[1] - end[1]) * u[0]).abs();
    if aside <= 0.02 && out(v, end) >= 0.0 {
        [end; 2]
    } else if out(f.from, end) > 0.0 {
        [f.from, end]
    } else {
        [f.from; 2]
    }
}

/// Cuts a relief at height `z` (machine), out from `from` and back.
pub(in crate::toolpath) fn emit_relief(
    b: &mut PathBuilder,
    s: &DressupSettings,
    from: [f64; 2],
    [via, end]: Way,
    z: f64,
) {
    let mut to = |q: [f64; 2]| b.feed(Some(q[0]), Some(q[1]), Some(z), s.feed, MoveKind::Relief);
    if via != end {
        to(via);
    }
    to(end);
    if via != end {
        to(via);
    }
    to(from);
}

/// Where a cutter of radius `r` that starts at `v` touches the corner `c`.
fn target(c: &DesignCorner, v: [f64; 2], r: f64, style: CornerRelief) -> [f64; 2] {
    match style {
        CornerRelief::Dogbone => {
            let l = dogbone_len(c.theta, r);
            [v[0] - c.u[0] * l, v[1] - c.u[1] * l]
        }
        CornerRelief::TBone | CornerRelief::TBoneShort => {
            let d = tbone_dir(c, style == CornerRelief::TBoneShort);
            let t = tbone_len(v, c.p, d, r);
            [v[0] + d[0] * t, v[1] + d[1] * t]
        }
    }
}

/// The reliefs an operation with this setting may cut in the sharp inside corners of `region`, worked out from the design alone
/// for the checks: each corner, and the line the centre of a cutter with radius `r` follows out and back.
pub(crate) fn relief_lines(
    region: &[Path],
    cut_inside: bool,
    style: Corners,
    r: f64,
) -> Vec<([f64; 2], [[f64; 2]; 2])> {
    relieved(region, cut_inside, style.into(), r)
        .iter()
        .map(|c| {
            let v = vertex(c, r);
            (c.p, [v, target(c, v, r, style.into())])
        })
        .collect()
}

/// The reliefs of a closed path `pts` (`pts.last() == pts.first()`) that cuts its walls to size: the place of the vertex in `pts`, the
/// corner and where the cutter ends.
fn to_size(
    pts: &[[f64; 2]],
    corners: &[DesignCorner],
    r: f64,
    style: CornerRelief,
) -> Vec<(usize, DesignCorner, [f64; 2])> {
    let mut out = Vec::new();
    let mut taken = std::collections::HashSet::new();
    if pts.len() < 4 || r <= 1e-6 {
        return out;
    }
    for c in corners {
        // Search `1..pts.len()` so each distinct vertex of a closed loop (including `pts[0] == pts[last]`)
        // is matched at most once, and a relief at `pts[0]` runs when completing the pass at `pts[last]`.
        let Some((k, v)) = nearest(pts[1..].iter().copied(), c, r) else {
            continue;
        };
        if taken.contains(&k) || !starts(c, v, r) {
            continue;
        }
        let end = target(c, v, r, style);
        if (end[0] - v[0]).hypot(end[1] - v[1]) > 1e-4 {
            taken.insert(k);
            out.push((k + 1, *c, end));
        }
    }
    out
}

/// Matches `corners` to the vertices of a closed toolpath `pts` (where `pts.last() == pts.first()`), returning a parallel table: after
/// arriving at `pts[i]` (`i >= 1`), go each way in `out[i]` out and back, as `MoveKind::Relief` moves.
pub(in crate::toolpath) fn match_reliefs(
    pts: &[[f64; 2]],
    corners: &[DesignCorner],
    relief: &Relief,
    style: CornerRelief,
) -> Vec<Vec<Way>> {
    let mut out = vec![Vec::new(); pts.len()];
    if pts.len() < 4 || corners.is_empty() {
        return out;
    }
    if relief.leave <= 0.0 {
        for (i, _, end) in to_size(pts, corners, relief.r, style) {
            out[i].push([end; 2]);
        }
        return out;
    }
    for f in relief.fin.cuts(corners, relief, style) {
        let Some(v) = f.open else { continue };
        let here = |q: &[f64; 2]| (q[0] - v[0]).abs().max((q[1] - v[1]).abs()) < 1e-6;
        let Some(i) = pts[1..].iter().position(here).map(|k| k + 1) else {
            continue;
        };
        let way = way(f, pts[i], relief.leave, style);
        if (way[1][0] - pts[i][0]).hypot(way[1][1] - pts[i][1]) > 1e-4 {
            out[i].push(way);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    #[test]
    fn dogbone_length_matches_formula_at_60_90_and_120_degrees() {
        let r = 3.0;
        // 60 deg: sin(30) = 0.5 -> L = r * (2 - 1) = r
        let l60 = dogbone_len(60.0_f64.to_radians(), r);
        assert!((l60 - r).abs() < 1e-12, "60 deg: {l60}");
        // 90 deg: sin(45) = sqrt(2)/2 -> L = r * (sqrt(2) - 1)
        let l90 = dogbone_len(90.0_f64.to_radians(), r);
        let expect90 = r * (std::f64::consts::SQRT_2 - 1.0);
        assert!((l90 - expect90).abs() < 1e-12, "90 deg: {l90}");
        // 120 deg: sin(60) = sqrt(3)/2 -> L = r * (2/sqrt(3) - 1)
        let l120 = dogbone_len(120.0_f64.to_radians(), r);
        let expect120 = r * (2.0 / 3.0_f64.sqrt() - 1.0);
        assert!((l120 - expect120).abs() < 1e-12, "120 deg: {l120}");
    }

    #[test]
    fn tbone_length_and_wall_choice_at_60_90_and_120_degrees() {
        let r = 3.0;
        for deg in [60.0_f64, 90.0, 120.0] {
            let theta = deg.to_radians();
            // Wall A along +X (longer: 40 mm), Wall B at angle `theta` (shorter: 20 mm)
            let p = [0.0, 0.0];
            let ua = [1.0, 0.0];
            let ub = [theta.cos(), theta.sin()];
            let bis = [ua[0] + ub[0], ua[1] + ub[1]];
            let bl = bis[0].hypot(bis[1]);
            let u = [bis[0] / bl, bis[1] / bl];
            let far = r / (theta / 2.0).sin();
            let v = [p[0] + u[0] * far, p[1] + u[1] * far];
            let corner = DesignCorner {
                p,
                ua,
                ub,
                da: 40.0,
                db: 20.0,
                theta,
                u,
            };
            let d = tbone_dir(&corner, false);
            // Notch goes into the longer wall A, so the cutter backs along -ub (parallel to shorter wall B)
            assert!((d[0] + ub[0]).abs() < 1e-12 && (d[1] + ub[1]).abs() < 1e-12);
            let t = tbone_len(v, p, d, r);
            let expect_t = r / (theta / 2.0).tan();
            assert!(
                (t - expect_t).abs() < 1e-9,
                "{deg} deg: t={t}, expect={expect_t}"
            );
            let q = [v[0] + d[0] * t, v[1] + d[1] * t];
            let dist = (q[0] - p[0]).hypot(q[1] - p[1]);
            assert!(
                (dist - r).abs() < 1e-9,
                "{deg} deg: |q - P| = {dist}, expected {r}"
            );
        }

        // Swapping lengths so wall B is longer flips the direction to -ua (notch into wall B)
        let corner_b = DesignCorner {
            p: [0.0, 0.0],
            ua: [1.0, 0.0],
            ub: [0.0, 1.0],
            da: 20.0,
            db: 40.0,
            theta: std::f64::consts::FRAC_PI_2,
            u: [std::f64::consts::FRAC_1_SQRT_2; 2],
        };
        assert_eq!(tbone_dir(&corner_b, false), [-1.0, 0.0]);
        // and the notch in the shorter wall is always the other one, also between walls of one length
        assert_eq!(tbone_dir(&corner_b, true), [0.0, -1.0]);
        let even = DesignCorner {
            da: 40.0,
            ..corner_b
        };
        assert_ne!(tbone_dir(&even, true), tbone_dir(&even, false));
    }

    #[test]
    fn rounded_corners_and_convex_outside_corners_get_no_relief() {
        // A rectangle with corner radius >= cutter radius has no sharp inside corners.
        let rounded = shapes::new_rect(
            [0.0, 0.0],
            [40.0, 20.0],
            4.0,
            crate::ids::OperationId::from_wire(1),
        );
        let reg = clip::simplify_even_odd(&[rounded.path()]);
        assert!(
            find_design_corners(&reg, true).is_empty(),
            "filleted rectangle should have 0 sharp corners"
        );

        // A plain rectangle cut on the outside has 0 concave notches (only 4 convex corners).
        let rect = shapes::new_rect(
            [0.0, 0.0],
            [40.0, 20.0],
            0.0,
            crate::ids::OperationId::from_wire(1),
        );
        let reg = clip::simplify_even_odd(&[rect.path()]);
        assert_eq!(
            find_design_corners(&reg, true).len(),
            4,
            "pocket/inside finds 4 corners"
        );
        assert_eq!(
            find_design_corners(&reg, false).len(),
            0,
            "outside finds 0 notches on plain rectangle"
        );

        // An L-shaped part cut on the outside has exactly 1 concave notch corner.
        let lshape = shapes::new_poly(
            &[
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, 10.0],
                [20.0, 10.0],
                [20.0, 30.0],
                [0.0, 30.0],
            ],
            true,
            crate::ids::OperationId::from_wire(1),
        )
        .unwrap();
        let reg = clip::simplify_even_odd(&[lshape.path()]);
        let notches = find_design_corners(&reg, false);
        assert_eq!(notches.len(), 1, "L-shape has 1 outside notch");
        assert!((notches[0].p[0] - 20.0).abs() < 1e-3 && (notches[0].p[1] - 10.0).abs() < 1e-3);
    }

    #[test]
    fn cut_side_matches_wall_roles_only() {
        assert_eq!(cut_side(Role::Profile { inside: false }), Some(false));
        assert_eq!(cut_side(Role::Profile { inside: true }), Some(true));
        assert_eq!(cut_side(Role::Finish), Some(true));
        assert_eq!(
            cut_side(Role::PocketRing {
                gen: 0,
                entry: false,
                skin: false,
                loops: false
            }),
            Some(true)
        );
        assert_eq!(
            cut_side(Role::PocketRing {
                gen: 0,
                entry: false,
                skin: true,
                loops: false
            }),
            Some(true)
        );
        assert_eq!(
            cut_side(Role::PocketRing {
                gen: 1,
                entry: true,
                skin: false,
                loops: true
            }),
            None
        );
        assert_eq!(
            cut_side(Role::PocketRing {
                gen: 1,
                entry: false,
                skin: false,
                loops: false
            }),
            None
        );
        assert_eq!(cut_side(Role::Line), None);
        assert_eq!(cut_side(Role::Other), None);
    }
}
