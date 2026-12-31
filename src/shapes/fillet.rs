//! Round and bevel polygon corners, including corners on finely sampled curves.
use super::{
    corner_radius, is_round,
    query::{corner_at, pts_mm},
    to_i, CornerKind, CURVE_EDIT_TOL_MM,
};
use crate::model::{Fillet, LoopData};
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;

type Point = [f64; 2];

/// Rebuild before reusing a saved source. A later geometry edit must never be overwritten by stale coordinates.
/// A translation, including that of a pasted copy, is safe to carry back to the original.
fn original(l: &LoopData) -> Option<(LoopData, Option<BTreeSet<usize>>)> {
    let saved = l.fillet.as_ref()?;
    let (own, count) = (saved.source.numbers(), saved.source.count());
    let corners = saved.corners.as_ref();
    let corners = corners.map(|v| v.iter().filter_map(|&n| own.find(n, count)).collect());
    let mut source = l.clone();
    source.fillet = None;
    source.pts.clone_from(&saved.source);
    // what is made of it anew must not take a number that is on the old one
    source.pts.number_above(&l.pts);
    let only = corners.as_ref();
    let was = round_raw(&source, CornerKind::Fillet, saved.radius, only, saved.curve)?.shape;
    if was.pts.len() != l.pts.len() || was.pts.len() < 2 {
        return None;
    }
    let delta = [
        l.pts[0].checked_sub(was.pts[0])?,
        l.pts[1].checked_sub(was.pts[1])?,
    ];
    if !was
        .pts
        .iter()
        .zip(&l.pts)
        .enumerate()
        .all(|(i, (a, b))| a.checked_add(delta[i % 2]) == Some(*b))
    {
        return None;
    }
    for (i, v) in source.pts.moving().iter_mut().enumerate() {
        *v = v.checked_add(delta[i % 2])?;
    }
    Some((source, corners))
}

pub fn fillet_radius(l: &LoopData) -> Option<f64> {
    if let Some(radius) = corner_radius(l).filter(|r| *r > 0.) {
        return Some(radius);
    }
    let saved = l.fillet.as_ref()?;
    original(l).map(|_| saved.radius)
}

/// Rounds (fillet, `size` = radius) or bevels (chamfer, `size` = distance along each edge) every sharp corner.
/// A corner too tight for the size gets the largest one that fits. Returns the new shape, the number of
/// corners done and how many of them had to be made smaller; `None` when there is no corner.
pub fn round_corners(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
) -> Option<(LoopData, usize, usize)> {
    round_corners_at(l, kind, size, None)
}

/// Like `round_corners`, but only the corners at the listed points (`None` = all of them).
pub fn round_corners_at(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
    only: Option<&std::collections::BTreeSet<usize>>,
) -> Option<(LoopData, usize, usize)> {
    if kind == CornerKind::Fillet && only.is_none() {
        if let Some((source, corners)) = original(l) {
            let curve = l.fillet.as_ref().is_some_and(|f| f.curve);
            return round_raw(&source, kind, size, corners.as_ref(), curve).map(Rounded::parts);
        }
    }
    round_raw(l, kind, size, only, l.is_native()).map(Rounded::parts)
}

/// What a point of a rounded outline is: point `k` of the `n` drawn for the corner at `point` of the outline that was rounded, or
/// that point itself, with 0 for both.
#[derive(Clone, Copy, Debug)]
pub(super) struct Origin {
    pub point: usize,
    pub k: usize,
    pub n: usize,
}

pub(super) struct Rounded {
    pub shape: LoopData,
    /// Of each point of `shape`.
    pub from: Vec<Origin>,
    /// The corners done, and those of them that had to be made smaller.
    pub done: usize,
    pub limited: usize,
}

impl Rounded {
    /// The corners `only` of `l` with the radius `size`.
    pub(super) fn of(l: &LoopData, size: f64, only: Option<&BTreeSet<usize>>) -> Option<Self> {
        round_raw(l, CornerKind::Fillet, size, only, l.is_native())
    }

    fn parts(self) -> (LoopData, usize, usize) {
        (self.shape, self.done, self.limited)
    }
}

/// `curve`: the points of `l` are those of a curve shape, whose fillet is as fine as its other edits (CV4a); a polyline's keeps
/// the 0.02 mm it always had.
fn round_raw(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
    only: Option<&std::collections::BTreeSet<usize>>,
    curve: bool,
) -> Option<Rounded> {
    // the points of a small round corner can look like corners themselves
    let round = is_round(l) || corner_radius(l).is_some_and(|r| r > 0.0);
    if round || !size.is_finite() || size <= 1e-6 {
        return None;
    }
    let (tol, most) = if curve {
        (CURVE_EDIT_TOL_MM, 1024)
    } else {
        (0.02, 64)
    };
    let closed = l.closed();
    let p = pts_mm(l);
    let n = p.len();
    // each of these in `l`, where a point can be there twice
    let first = |k: &usize| *k == 0 || p_of(l, *k) != p_of(l, *k - 1);
    let at: Vec<usize> = (0..l.pts.count()).filter(first).take(n).collect();
    let chosen = |i: usize| {
        let next = at.get(i + 1).copied().unwrap_or(l.pts.count());
        only.is_none_or(|s| s.range(at[i]..next).next().is_some())
    };
    let sharp: Vec<bool> = (0..n)
        .map(|i| chosen(i) && corner_at(&p, i, closed).is_some())
        .collect();
    let bends = bends(&p, closed, &sharp, kind, size, tol, most);
    let (mut done, mut limited) = (0, 0);
    let mut out: Vec<[f64; 2]> = Vec::new();
    // the points that stay, and where they are now: a corner is gone, and all that takes its place is new
    let mut stay: Vec<(usize, usize)> = Vec::with_capacity(n);
    let mut from: Vec<Origin> = Vec::new();
    let made = |i: usize, n: usize| {
        let point = at[i];
        (0..n).map(move |k| Origin { point, k, n })
    };
    for i in 0..n {
        if let Some(bend) = bends.get(&i) {
            if !bend.is_empty() {
                done += 1;
            }
            out.extend_from_slice(bend);
            from.extend(made(i, bend.len()));
            continue;
        }
        let Some((phi, ua, ub, da, db)) = corner_at(&p, i, closed).filter(|_| chosen(i)) else {
            stay.push((at[i], out.len()));
            from.push(Origin {
                point: at[i],
                k: 0,
                n: 0,
            });
            out.push(p[i]);
            continue;
        };
        // a neighbour that is a corner too may use half of the shared edge, the other half is its own
        let (ia, ib) = ((i + n - 1) % n, (i + 1) % n);
        let (la, lb) = (
            da * if sharp[ia] { 0.5 } else { 1.0 },
            db * if sharp[ib] { 0.5 } else { 1.0 },
        );
        let want = if kind == CornerKind::Fillet {
            size / (phi / 2.0).tan()
        } else {
            size
        };
        let t = want.min(la).min(lb);
        if t < 1e-4 {
            stay.push((at[i], out.len()));
            from.push(Origin {
                point: at[i],
                k: 0,
                n: 0,
            });
            out.push(p[i]);
            continue;
        }
        if t < want - 1e-9 {
            limited += 1;
        }
        done += 1;
        let v = p[i];
        let (t1, t2) = (
            [v[0] + ua[0] * t, v[1] + ua[1] * t],
            [v[0] + ub[0] * t, v[1] + ub[1] * t],
        );
        if kind == CornerKind::Chamfer {
            out.push(t1);
            out.push(t2);
            from.extend(made(i, 2));
            continue;
        }
        let r = t * (phi / 2.0).tan();
        let bis = [ua[0] + ub[0], ua[1] + ub[1]];
        let bl = bis[0].hypot(bis[1]);
        let k = r / (phi / 2.0).sin() / bl;
        let c = [v[0] + bis[0] * k, v[1] + bis[1] * k];
        let (s0, e0) = ([t1[0] - c[0], t1[1] - c[1]], [t2[0] - c[0], t2[1] - c[1]]);
        let sweep = PI - phi;
        let dir = if s0[0] * e0[1] - s0[1] * e0[0] >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let step = if r > tol {
            2.0 * (1.0 - tol / r).acos()
        } else {
            sweep
        };
        let steps = ((sweep / step.max(1e-3)).ceil() as usize).clamp(2, most);
        for j in 0..=steps {
            let a = dir * sweep * j as f64 / steps as f64;
            let (sn, cs) = a.sin_cos();
            out.push([
                c[0] + s0[0] * cs - s0[1] * sn,
                c[1] + s0[0] * sn + s0[1] * cs,
            ]);
        }
        from.extend(made(i, steps + 1));
    }
    if done == 0 {
        return None;
    }
    let mut res = l.clone();
    res.drop_native();
    res.fillet = (kind == CornerKind::Fillet).then(|| {
        Box::new(Fillet {
            source: res.pts.clone(),
            radius: size,
            corners: only.map(|points| points.iter().map(|&k| res.pts.numbers().at(k)).collect()),
            curve,
        })
    });
    let xy = out.iter().flat_map(|q| [to_i(q[0]), to_i(q[1])]).collect();
    res.pts.edited(xy, stay);
    res.rc = None;
    Some(Rounded {
        shape: res,
        from,
        done,
        limited,
    })
}

fn p_of(l: &LoopData, k: usize) -> &[i64] {
    &l.pts[2 * k..2 * k + 2]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn along(p: Point, u: Point, t: f64) -> Point {
    [p[0] + t * u[0], p[1] + t * u[1]]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

struct Edge {
    index: usize,
    start: Point,
    unit: Point,
    length: f64,
    distance: f64,
}

// Follow one side up to the next true corner or open end. Two selected
// corners share the available arc length, even across a run of short chords.
fn side(p: &[Point], i: usize, forward: bool, closed: bool, sharp: &[bool]) -> (Vec<Edge>, f64) {
    let n = p.len();
    let mut edges = Vec::new();
    let mut distance = 0.;
    let mut a = i;
    for _ in 0..n {
        let b = if forward {
            (a + 1) % n
        } else {
            (a + n - 1) % n
        };
        let v = sub(p[b], p[a]);
        let length = v[0].hypot(v[1]);
        edges.push(Edge {
            index: a,
            start: p[a],
            unit: [v[0] / length, v[1] / length],
            length,
            distance,
        });
        distance += length;
        if sharp[b] {
            return (edges, distance / 2.);
        }
        if (!closed && (b == 0 || b + 1 == n)) || corner_at(p, b, closed).is_some() {
            break;
        }
        a = b;
    }
    (edges, distance)
}

// Intersect the inward parallels of the two chords. Advance past a sample
// whenever the foot of the perpendicular falls beyond that sample.
fn tangent(a: &[Edge], b: &[Edge], radius: f64) -> Option<(usize, usize, Point, f64, f64)> {
    let sign = cross(a.first()?.unit, b.first()?.unit).signum();
    let (mut i, mut j) = (0, 0);
    loop {
        let (u, v) = (a.get(i)?, b.get(j)?);
        let det = cross(u.unit, v.unit);
        if det * sign < 1e-6 {
            return None;
        }
        let offset = |edge: &Edge, r| along(edge.start, [-edge.unit[1], edge.unit[0]], r);
        let x = offset(u, sign * radius);
        let y = offset(v, -sign * radius);
        let (s, t) = (
            cross(sub(y, x), v.unit) / det,
            cross(sub(y, x), u.unit) / det,
        );
        if s > u.length + 1e-8 {
            i += 1;
            continue;
        }
        if t > v.length + 1e-8 {
            j += 1;
            continue;
        }
        if s < -1e-8 || t < -1e-8 {
            return None;
        }
        return Some((i, j, along(x, u.unit, s), s, t));
    }
}

fn bends(
    p: &[Point],
    closed: bool,
    sharp: &[bool],
    kind: CornerKind,
    radius: f64,
    tol: f64,
    most: usize,
) -> HashMap<usize, Vec<Point>> {
    let mut out = HashMap::new();
    if kind != CornerKind::Fillet {
        return out;
    }
    for i in 0..p.len() {
        if !sharp[i] {
            continue;
        }
        let Some((phi, _, _, da, db)) = corner_at(p, i, closed) else {
            continue;
        };
        if radius / (phi / 2.).tan() <= da.min(db) {
            continue;
        }
        let (a, max_a) = side(p, i, false, closed, sharp);
        let (b, max_b) = side(p, i, true, closed, sharp);
        let Some((ia, ib, c, s, t)) = tangent(&a, &b, radius) else {
            continue;
        };
        if a[ia].distance + s > max_a + 1e-8 || b[ib].distance + t > max_b + 1e-8 {
            continue;
        }
        let start = sub(along(a[ia].start, a[ia].unit, s), c);
        let end = sub(along(b[ib].start, b[ib].unit, t), c);
        let sweep = cross(start, end).atan2(start[0] * end[0] + start[1] * end[1]);
        let angle = 2. * (1. - tol / radius).clamp(-1., 1.).acos();
        let count = ((sweep.abs() / angle.max(1e-3)).ceil() as usize).clamp(2, most);
        for edge in a[..=ia].iter().chain(&b[..=ib]) {
            out.insert(edge.index, Vec::new());
        }
        let arc = (0..=count)
            .map(|k| {
                let (sin, cos) = (sweep * k as f64 / count as f64).sin_cos();
                [
                    c[0] + start[0] * cos - start[1] * sin,
                    c[1] + start[0] * sin + start[1] * cos,
                ]
            })
            .collect();
        out.insert(i, arc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{blank_project, linked::Feature, new_poly, translate};

    #[test]
    fn a_fillet_crosses_short_samples_on_a_curve_but_stops_at_the_next_corner() {
        let mut f = blank_project();
        let mut l = new_poly(
            &[
                [0., 0.],
                [0.2, 0.],
                [1., 0.02],
                [4., 0.3],
                [10., 1.],
                [10., 10.],
                [0., 10.],
                [0., 0.2],
            ],
            true,
            None,
        )
        .unwrap();
        l.id = crate::ids::ObjectId::from_wire(1);
        let picked = BTreeSet::from([0]);
        let (r, done, limited) =
            round_corners_at(&l, CornerKind::Fillet, 2., Some(&picked)).unwrap();
        assert_eq!((done, limited), (1, 0));
        let p = pts_mm(&r);
        assert!(p[0][1] > 2. && p[0][1] < 2.2);
        assert!(p.iter().all(|q| q[0] > 1. || q[1] > 0.3));
        let feature = |radius_mm| Feature::Fillet {
            source: l.id,
            radius_mm,
            corners: Some(l.numbers_of_nodes(&picked)),
        };
        f.data.loops.push(l.clone());
        assert!(feature(2.).contours(&f.data).is_ok());
        assert!(feature(20.).contours(&f.data).is_err());
    }

    #[test]
    fn changing_a_saved_fillet_uses_its_unrounded_points_and_corner_selection() {
        let mut f = blank_project();
        let l = new_poly(&[[0., 0.], [10., 0.], [10., 10.], [0., 10.]], true, None).unwrap();
        let picked = BTreeSet::from([1]);
        let make = |r| {
            round_corners_at(&l, CornerKind::Fillet, r, Some(&picked))
                .unwrap()
                .0
        };
        f.data.loops.push(make(2.));
        let back = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
        let mut saved = back.data.loops[0].clone();
        assert_eq!(fillet_radius(&saved), Some(2.));
        translate(&mut saved, 5., 7.);
        let mut expected = make(3.);
        translate(&mut expected, 5., 7.);
        assert_eq!(
            round_corners(&saved, CornerKind::Fillet, 3.).unwrap().0.pts[..],
            expected.pts[..]
        );
        saved.pts.moving()[0] += 100;
        assert_eq!(fillet_radius(&saved), None);
    }

    /// A curve shape's fillet makes a polyline, as fine as its other edits, whose radius can still be changed after a save.
    #[test]
    fn a_curve_shapes_fillet_stays_editable_at_the_curve_tolerance() {
        use crate::curve::{Contour, Seg};
        let mut c = Contour::new([0., 0.]);
        c.segs = vec![
            Seg::Line { to: [40., 0.] },
            Seg::Cubic {
                c1: [40., 20.],
                c2: [20., 40.],
                to: [0., 40.],
            },
            Seg::Line { to: [0., 0.] },
        ];
        c.closed = true;
        let mut l = LoopData::default();
        l.set_native(c, None).unwrap();
        let make = |r| round_corners(&l, CornerKind::Fillet, r).unwrap().0;
        let first = make(3.);
        assert!(!first.is_native() && !first.fillet.as_ref().unwrap().source.is_empty());
        let mut f = blank_project();
        f.data.loops.push(first);
        let back = crate::load_project(&crate::save_project(&f).unwrap()).unwrap();
        let saved = &back.data.loops[0];
        assert_eq!(fillet_radius(saved), Some(3.));
        let again = round_corners(saved, CornerKind::Fillet, 5.).unwrap().0;
        assert_eq!(again.pts[..], make(5.).pts[..]);
    }
}
