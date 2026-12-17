//! Features as edge moves (slotfit §6.2, §6.3, §6.8 step 1): every feature asks its segments to move along their normals.
//!
//! A width feature (slot, mortise) moves its walls so that it is `target + clearance` wide, as its width anchor says; a
//! depth feature (finger edge, tab, notch) moves its inner lines (keep outside) or its outer lines (keep inside) so that it
//! is `target + depth_offset` deep. Round ends move with their walls (they are rebuilt between them), other rigid members
//! (rounded bottom corners, lead-ins) are carried by the wall beside them. A feature that moves first has its walls made
//! exactly parallel (and the steps of a depth feature square to its edge) when they are within the tolerance, as slotfit's
//! wall squaring does. The requests of all features go into one table; two different requests for one segment are a
//! conflict.
use super::adjust::{DepthAnchor, WidthAnchor};
use super::detect::{Feature, FeatureKind, Roles};
use super::parts::Part;
use super::segments::{cross, dot, sub, unit, Contour, P};
use std::collections::BTreeMap;

/// Two requests for one segment agree within this (mm), as slotfit.
pub(crate) const MOVE_EPS: f64 = 1e-9;
/// Walls already this close to parallel (radians) are left as they are, as slotfit.
const EXACT_RAD: f64 = 1e-15;
/// The steps of a depth feature within this (degrees) of square to its edge are squared (slotfit's `angle_snap` for a
/// drawing of normal quality).
pub(crate) const ANGLE_SNAP_DEG: f64 = 0.1;

/// A segment of a part: part, contour and segment index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place {
    pub part: usize,
    pub contour: usize,
    pub seg: usize,
}

/// How one segment moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Move {
    /// A line moves along its material normal by `disp_mm` (positive into the material); `dir`, when set, first turns it
    /// about its midpoint to that direction (wall squaring).
    Line { disp_mm: f64, dir: Option<P> },
    /// The segment moves as a whole (a rigid member carried by its wall).
    Translate(P),
    /// A round end rebuilt between its two (moved) walls, with half their distance as radius.
    Rebuild,
}

impl Move {
    /// Whether the move changes anything.
    pub fn moves(&self) -> bool {
        match *self {
            Move::Line { disp_mm, dir } => disp_mm != 0.0 || dir.is_some(),
            Move::Translate(t) => t != [0.0, 0.0],
            Move::Rebuild => true,
        }
    }

    /// The same move within [`MOVE_EPS`].
    fn agrees(&self, o: &Move) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() <= MOVE_EPS;
        let same = |a: P, b: P| near(a[0], b[0]) && near(a[1], b[1]);
        match (*self, *o) {
            (
                Move::Line {
                    disp_mm: a,
                    dir: da,
                },
                Move::Line {
                    disp_mm: b,
                    dir: db,
                },
            ) => {
                near(a, b)
                    && match (da, db) {
                        (None, None) => true,
                        (Some(x), Some(y)) => same(x, y),
                        _ => false,
                    }
            }
            (Move::Translate(a), Move::Translate(b)) => same(a, b),
            (Move::Rebuild, Move::Rebuild) => true,
            _ => false,
        }
    }
}

/// One feature's request for one segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Request {
    pub at: Place,
    /// Index of the feature in the detection's features.
    pub feature: usize,
    pub mv: Move,
}

/// Every request by segment (the first one for a segment is kept), and the conflicts: two features asking one segment to
/// move differently.
#[derive(Clone, Debug, Default)]
pub(crate) struct Table {
    pub items: BTreeMap<Place, Request>,
    /// (feature of the request kept, feature of the other request, the segment).
    pub conflicts: Vec<(usize, usize, Place)>,
}

impl Table {
    pub fn add(&mut self, r: Request) {
        match self.items.get(&r.at) {
            None => {
                self.items.insert(r.at, r);
            }
            Some(old) => {
                if !old.mv.agrees(&r.mv) && old.feature != r.feature {
                    self.conflicts.push((old.feature, r.feature, r.at));
                }
            }
        }
    }

    /// The moves of one contour, by segment index.
    pub fn contour(&self, part: usize, contour: usize) -> BTreeMap<usize, Move> {
        self.items
            .iter()
            .filter(|(p, _)| p.part == part && p.contour == contour)
            .map(|(p, r)| (p.seg, r.mv))
            .collect()
    }
}

/// What a feature is fitted to: its group's settings with the feature's own overrides applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ask {
    pub target_mm: f64,
    pub clearance_mm: f64,
    pub depth_offset_mm: f64,
    pub width_anchor: WidthAnchor,
    pub depth_anchor: DepthAnchor,
}

/// Material normal of a direction: into the material, which lies left of an outline and right of a hole (both walked
/// counter-clockwise).
pub(crate) fn normal(d: P, hole: bool) -> P {
    if hole {
        [d[1], -d[0]]
    } else {
        [-d[1], d[0]]
    }
}

/// Distance of `p` from the line of segment `k`, positive on the material side.
fn offset(c: &Contour, k: usize, p: P) -> f64 {
    let s = &c.segs[k];
    dot(normal(s.dir(), c.hole), sub(p, s.a))
}

fn angle(a: P, b: P) -> f64 {
    cross(a, b).abs().atan2(dot(a, b))
}

/// The requests of one feature (`fi`, its roles as segment indices) for the fit it asks; a move within [`MOVE_EPS`] of
/// nothing is none.
pub(crate) fn requests(
    fi: usize,
    f: &Feature,
    roles: &Roles<usize>,
    part: &Part,
    ask: &Ask,
    parallel_tolerance_deg: f64,
) -> Vec<Request> {
    let c = &part.contours[f.contour];
    let at = |seg: usize| Place {
        part: f.part,
        contour: f.contour,
        seg,
    };
    let snap = |v: f64| if v.abs() <= MOVE_EPS { 0.0 } else { v };
    let line = |seg: usize, disp: f64, dir: Option<P>| Request {
        at: at(seg),
        feature: fi,
        mv: Move::Line {
            disp_mm: snap(disp),
            dir,
        },
    };
    let mut out = vec![];
    if !f.kind.is_width() {
        let d = ask.target_mm + ask.depth_offset_mm;
        let delta = snap(d - f.measure_mm);
        let squared = if delta != 0.0 {
            square_steps(c, roles)
        } else {
            BTreeMap::new()
        };
        match ask.depth_anchor {
            DepthAnchor::KeepInside => {
                out.extend(roles.outer.iter().map(|&k| line(k, -delta, None)))
            }
            DepthAnchor::KeepOutside => {
                out.extend(roles.inner.iter().map(|&k| line(k, delta, None)))
            }
        }
        out.extend(squared.into_iter().map(|(k, d)| line(k, 0.0, Some(d))));
        return out;
    }
    let (Some(&a), Some(&b)) = (roles.walls.first(), roles.walls.last()) else {
        return out;
    };
    if a == b {
        return out;
    }
    let w = ask.target_mm + ask.clearance_mm;
    let mut measured = f.measure_mm;
    let mut dirs: [Option<P>; 2] = [None, None];
    if snap(w - measured) != 0.0 {
        if let Some((m, width)) = square_walls(c, a, b, parallel_tolerance_deg) {
            dirs = [Some(m), Some([-m[0], -m[1]])];
            measured = width;
        }
    }
    let (left, _right) = left_right(f, part, a, b);
    // the wall that stays, if one does
    let kept = match ask.width_anchor {
        WidthAnchor::Centre => None,
        WidthAnchor::Left => Some(left == a),
        WidthAnchor::Right => Some(left != a),
    };
    let n = c.segs.len();
    let next = |k: usize| (k + 1) % n;
    let prev = |k: usize| (k + n - 1) % n;
    // a wall that stays is not turned when it carries a curve (a rounded bottom corner): the curve stays too, and the
    // two would no longer meet. The other wall is made parallel to it instead.
    if let (Some(keep_a), true) = (kept, dirs[0].is_some()) {
        let (keep, other, i) = if keep_a { (a, b, 0) } else { (b, a, 1) };
        let carries = roles.rigid.iter().any(|&k| {
            let walls = [prev(k), next(k)];
            !c.segs[k].is_line() && walls.contains(&keep) && !walls.contains(&other)
        });
        if carries {
            let d = c.segs[keep].dir();
            dirs[i] = None;
            dirs[1 - i] = Some([-d[0], -d[1]]);
            measured = cross(d, sub(c.segs[other].midpoint(), c.segs[keep].a)).abs();
        }
    }
    let dw = w - measured;
    let (da, db) = match kept {
        None => (dw / 2.0, dw / 2.0),
        Some(true) => (0.0, dw),
        Some(false) => (dw, 0.0),
    };
    out.push(line(a, da, dirs[0]));
    out.push(line(b, db, dirs[1]));
    // rigid members: a round end between the walls is rebuilt, the others move with the wall beside them
    let wall_vec = |k: usize, disp: f64, dir: Option<P>| {
        let n = normal(dir.unwrap_or(c.segs[k].dir()), c.hole);
        let v = snap(disp);
        [n[0] * v, n[1] * v]
    };
    let still = snap(da) == 0.0 && snap(db) == 0.0 && dirs == [None, None];
    for &k in &roles.rigid {
        let walls = [prev(k), next(k)];
        let round = !c.segs[k].is_line() && walls.contains(&a) && walls.contains(&b);
        let mv = if round && still {
            // nothing to rebuild between walls that stay: the round end keeps its points
            Move::Translate([0.0, 0.0])
        } else if round {
            Move::Rebuild
        } else if walls.contains(&a) {
            Move::Translate(wall_vec(a, da, dirs[0]))
        } else {
            Move::Translate(wall_vec(b, db, dirs[1]))
        };
        out.push(Request {
            at: at(k),
            feature: fi,
            mv,
        });
    }
    out
}

/// Distance of `p` from the piece of line between `a` and `b`.
fn distance(a: P, b: P, p: P) -> f64 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 {
        (dot(ap, ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t)
}

/// The left and right wall: looking into a slot from its mouth; for a mortise looking from the nearest outline edge, where for walls parallel to that edge the near wall is the left one (slotfit's rule).
fn left_right(f: &Feature, part: &Part, a: usize, b: usize) -> (usize, usize) {
    let c = &part.contours[f.contour];
    let (ma, mb) = (c.segs[a].midpoint(), c.segs[b].midpoint());
    if f.kind == FeatureKind::Slot {
        // wall a runs into the slot; the slot lies on its right when it is the left wall
        let right_of_a = cross(c.segs[a].dir(), sub(mb, ma)) < 0.0;
        return if right_of_a { (a, b) } else { (b, a) };
    }
    let outer = part.outline();
    let mut best: Option<(f64, usize)> = None;
    for (k, s) in outer.segs.iter().enumerate() {
        if !s.is_line() {
            continue;
        }
        // to the edge itself, not to its line: the line of a short step elsewhere on the outline can pass close by
        let d = distance(s.a, s.b, ma);
        if best.is_none_or(|x| d < x.0) {
            best = Some((d, k));
        }
    }
    let Some((_, e)) = best else {
        return (a, b);
    };
    let view = normal(outer.segs[e].dir(), false);
    if dot(view, c.segs[a].dir()).abs() < 0.5 {
        let (da, db) = (offset(outer, e, ma), offset(outer, e, mb));
        return if da <= db { (a, b) } else { (b, a) };
    }
    if cross(view, sub(ma, mb)) > 0.0 {
        (a, b)
    } else {
        (b, a)
    }
}

/// Walls `a` and `b` turned about their midpoints to be exactly parallel when they are within the tolerance but not yet:
/// the new direction of `a` and the distance between them.
fn square_walls(c: &Contour, a: usize, b: usize, parallel_tolerance_deg: f64) -> Option<(P, f64)> {
    let (sa, sb) = (&c.segs[a], &c.segs[b]);
    if !(sa.is_line() && sb.is_line()) {
        return None;
    }
    let (da, db) = (sa.dir(), sb.dir());
    let ang = angle(da, [-db[0], -db[1]]);
    if !(ang > EXACT_RAD && ang <= parallel_tolerance_deg.to_radians()) {
        return None;
    }
    let m = unit(sub(da, db));
    Some((m, cross(m, sub(sb.midpoint(), sa.midpoint())).abs()))
}

/// The steps (connectors) of a depth feature turned square to its longest piece when they are within
/// [`ANGLE_SNAP_DEG`] but not yet.
fn square_steps(c: &Contour, roles: &Roles<usize>) -> BTreeMap<usize, P> {
    let mut out = BTreeMap::new();
    let longest = roles
        .outer
        .iter()
        .chain(&roles.inner)
        .copied()
        .filter(|&k| c.segs[k].is_line())
        .fold(None, |best: Option<usize>, k| match best {
            Some(b) if c.segs[b].length_mm >= c.segs[k].length_mm => Some(b),
            _ => Some(k),
        });
    let Some(e) = longest else {
        return out;
    };
    let e = c.segs[e].dir();
    let across = [-e[1], e[0]];
    for &k in &roles.connectors {
        let s = &c.segs[k];
        if !s.is_line() {
            continue;
        }
        let d = s.dir();
        let target = if dot(d, across) > 0.0 {
            across
        } else {
            [-across[0], -across[1]]
        };
        let ang = angle(d, target);
        if ang > EXACT_RAD && ang <= ANGLE_SNAP_DEG.to_radians() {
            out.insert(k, target);
        }
    }
    out
}

/// A feature left as drawn asks the segments it would move to stay where they are (§6.8), so a feature sharing one of
/// them cannot move it.
pub(crate) fn stays(fi: usize, f: &Feature, roles: &Roles<usize>, part: &Part) -> Vec<Request> {
    let c = &part.contours[f.contour];
    let segs: Vec<usize> = if f.kind.is_width() {
        roles.walls.iter().chain(&roles.rigid).copied().collect()
    } else {
        roles.outer.iter().chain(&roles.inner).copied().collect()
    };
    segs.into_iter()
        .map(|k| Request {
            at: Place {
                part: f.part,
                contour: f.contour,
                seg: k,
            },
            feature: fi,
            mv: if c.segs[k].is_line() {
                Move::Line {
                    disp_mm: 0.0,
                    dir: None,
                }
            } else {
                Move::Translate([0.0, 0.0])
            },
        })
        .collect()
}
