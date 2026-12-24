use std::f64::consts::PI;

use crate::model::LoopData;

use super::S;

/// Bounding box `[x0, y0, x1, y1]` in mm.
pub fn bbox(l: &LoopData) -> Option<[f64; 4]> {
    if l.pts.len() < 2 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for c in l.pts.chunks_exact(2) {
        x0 = x0.min(c[0]);
        x1 = x1.max(c[0]);
        y0 = y0.min(c[1]);
        y1 = y1.max(c[1]);
    }
    let mut b = [x0 as f64 / S, y0 as f64 / S, x1 as f64 / S, y1 as f64 / S];
    // a native shape's box is its curve's (native curves CV2d increment 4): its derived points lie on the curve but can miss
    // an extreme between two of them (a drawn circle's top, 0.005 mm above its lowering), so the selection's size, the
    // inspector's width and height and a resize would read a circle as smaller than it is. The points stay inside the box.
    if l.cv.is_some() {
        if let Some(n) = l.native() {
            let e = n.contour().bounds();
            b = [
                b[0].min(e[0]),
                b[1].min(e[1]),
                b[2].max(e[2]),
                b[3].max(e[3]),
            ];
        }
    }
    Some(b)
}

pub fn bbox_many<'a>(ls: impl IntoIterator<Item = &'a LoopData>) -> Option<[f64; 4]> {
    let mut r: Option<[f64; 4]> = None;
    for l in ls {
        if let Some(b) = bbox(l) {
            r = Some(match r {
                None => b,
                Some(a) => [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ],
            });
        }
    }
    r
}

/// Corners sharper than this (interior angle) count as corners; the vertices of a flattened curve do not.
const SHARP: f64 = 150.0 * PI / 180.0;

pub(super) fn pts_mm(l: &LoopData) -> Vec<[f64; 2]> {
    let mut p: Vec<[f64; 2]> = l
        .pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
        .collect();
    p.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6);
    if l.closed()
        && p.len() > 1
        && (p[0][0] - p[p.len() - 1][0]).hypot(p[0][1] - p[p.len() - 1][1]) < 1e-6
    {
        p.pop();
    }
    p
}

pub(super) type CornerInfo = (f64, [f64; 2], [f64; 2], f64, f64);

/// Interior angle at vertex `i` and the unit vectors towards its neighbours, if it is a corner.
pub(super) fn corner_at(p: &[[f64; 2]], i: usize, closed: bool) -> Option<CornerInfo> {
    let n = p.len();
    if n < 3 || (!closed && (i == 0 || i + 1 == n)) {
        return None;
    }
    let (a, v, b) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
    let (da, db) = (
        (a[0] - v[0]).hypot(a[1] - v[1]),
        (b[0] - v[0]).hypot(b[1] - v[1]),
    );
    if da < 1e-6 || db < 1e-6 {
        return None;
    }
    let (ua, ub) = (
        [(a[0] - v[0]) / da, (a[1] - v[1]) / da],
        [(b[0] - v[0]) / db, (b[1] - v[1]) / db],
    );
    let phi = (ua[0] * ub[0] + ua[1] * ub[1]).clamp(-1.0, 1.0).acos();
    if !(0.05..=SHARP).contains(&phi) {
        return None;
    }
    Some((phi, ua, ub, da, db))
}

/// Number of sharp corners a shape has (circles and ellipses have none).
pub fn corner_count(l: &LoopData) -> usize {
    if l.el.is_some() || super::is_circle(l) {
        return 0;
    }
    let p = pts_mm(l);
    (0..p.len())
        .filter(|&i| corner_at(&p, i, l.closed()).is_some())
        .count()
}

pub fn has_corners(l: &LoopData) -> bool {
    corner_count(l) > 0
}

/// Zero-allocation borrowed iterator over the shape's points in mm.
pub fn iter_points(
    l: &LoopData,
) -> impl ExactSizeIterator<Item = [f64; 2]> + DoubleEndedIterator + '_ {
    l.pts
        .chunks_exact(2)
        .map(|c| [c[0] as f64 / S, c[1] as f64 / S])
}

#[inline]
fn pt_mm(pts: &[i64], idx: usize) -> [f64; 2] {
    [pts[idx * 2] as f64 / S, pts[idx * 2 + 1] as f64 / S]
}

pub(crate) fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}

/// The residual vector from the nearest point of segment `ab` to `p` (same arithmetic as [`seg_dist`]).
#[inline]
fn seg_residual(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-18 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0)
    };
    [p[0] - a[0] - t * dx, p[1] - a[1] - t * dy]
}

/// Relative band within which two squared distances may order differently from their `hypot`s
/// (both are within a few ulps of the exact value; this is many orders of magnitude wider).
const NEAR_TIE: f64 = 1e-12;

/// Running minimum of `hypot` over segments, ranked by the cheaper squared distance.
///
/// `hypot` is evaluated only for a segment whose squared distance is a new best or ties the best
/// within [`NEAR_TIE`], so the result is bit-identical to the minimum of `hypot` over every segment
/// (the pre-R5 definition) while the inner loop stays square-root free. A segment outside the band
/// cannot hold the minimum `hypot`, and one dropped by a later strict improvement cannot either.
struct MinHypot {
    best_sq: f64,
    best: f64,
}

impl MinHypot {
    fn new() -> Self {
        Self {
            best_sq: f64::INFINITY,
            best: f64::INFINITY,
        }
    }

    /// Offers a residual; true when it became (or tied below) the running minimum `hypot`.
    #[inline]
    fn offer(&mut self, r: [f64; 2]) -> bool {
        let d2 = r[0] * r[0] + r[1] * r[1];
        if d2 < self.best_sq * (1.0 - NEAR_TIE) {
            self.best_sq = d2;
            self.best = r[0].hypot(r[1]);
            true
        } else if d2 <= self.best_sq * (1.0 + NEAR_TIE) {
            self.best_sq = self.best_sq.min(d2);
            let h = r[0].hypot(r[1]);
            if h < self.best {
                self.best = h;
                return true;
            }
            false
        } else {
            false
        }
    }
}

/// Distance in mm from a point to the outline.
pub fn dist_to_loop(l: &LoopData, p: [f64; 2]) -> f64 {
    let n = l.pts.len() / 2;
    if n == 0 {
        return f64::INFINITY;
    }
    let first = pt_mm(&l.pts, 0);
    if n == 1 {
        return (p[0] - first[0]).hypot(p[1] - first[1]);
    }
    if p[0].is_finite() && p[1].is_finite() && p[0].abs().max(p[1].abs()) < 1e100 {
        let mut m = MinHypot::new();
        let mut prev = first;
        for i in 1..n {
            let cur = pt_mm(&l.pts, i);
            m.offer(seg_residual(p, prev, cur));
            prev = cur;
        }
        if l.closed() {
            m.offer(seg_residual(p, prev, first));
        }
        if m.best.is_finite() {
            return m.best;
        }
    }
    let mut d = f64::INFINITY;
    let mut prev = first;
    for i in 1..n {
        let cur = pt_mm(&l.pts, i);
        d = d.min(seg_dist(p, prev, cur));
        prev = cur;
    }
    if l.closed() {
        d = d.min(seg_dist(p, prev, first));
    }
    d
}

/// Total perimeter length of a closed loop in mm.
fn closed_perimeter(pts: &[i64], n: usize) -> f64 {
    let mut total = 0.0;
    let first = pt_mm(pts, 0);
    let mut prev = first;
    for i in 1..n {
        let cur = pt_mm(pts, i);
        total += (cur[0] - prev[0]).hypot(cur[1] - prev[1]);
        prev = cur;
    }
    total += (first[0] - prev[0]).hypot(first[1] - prev[1]);
    total
}

/// The point a fraction `f` (0 to 1) of the way round a closed shape's outline from its first point; `None` for an open shape or a point.
pub fn point_at_fraction(l: &LoopData, f: f64) -> Option<[f64; 2]> {
    let n = l.pts.len() / 2;
    if !l.closed() || l.pt.is_some() || n < 3 || !f.is_finite() {
        return None;
    }
    let total = closed_perimeter(&l.pts, n);
    if total <= 0.0 {
        return None;
    }
    let mut left = f.rem_euclid(1.0) * total;
    let first = pt_mm(&l.pts, 0);
    let mut prev = first;
    for i in 1..=n {
        let cur = if i == n { first } else { pt_mm(&l.pts, i) };
        let len = (cur[0] - prev[0]).hypot(cur[1] - prev[1]);
        if left <= len && len > 0.0 {
            let t = left / len;
            return Some([
                prev[0] + (cur[0] - prev[0]) * t,
                prev[1] + (cur[1] - prev[1]) * t,
            ]);
        }
        left -= len;
        prev = cur;
    }
    Some(first)
}

/// How far round a closed shape's outline (0 to 1, from its first point) the point of the outline nearest to `p` is, and that point.
pub fn fraction_at(l: &LoopData, p: [f64; 2]) -> Option<(f64, [f64; 2])> {
    let n = l.pts.len() / 2;
    if !l.closed() || l.pt.is_some() || n < 3 {
        return None;
    }
    let total = closed_perimeter(&l.pts, n);
    if total <= 0.0 {
        return None;
    }
    let first = pt_mm(&l.pts, 0);
    let (mut best, mut along, mut walked) = ((f64::INFINITY, 0.0, first), 0.0, 0.0);
    let mut prev = first;
    for i in 1..=n {
        let cur = if i == n { first } else { pt_mm(&l.pts, i) };
        let (dx, dy) = (cur[0] - prev[0], cur[1] - prev[1]);
        let len2 = dx * dx + dy * dy;
        let len = len2.sqrt();
        let t = if len2 > 0.0 {
            (((p[0] - prev[0]) * dx + (p[1] - prev[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = [prev[0] + dx * t, prev[1] + dy * t];
        let d = (p[0] - q[0]).hypot(p[1] - q[1]);
        if d < best.0 {
            best = (d, walked + t * len, q);
            along = best.1;
        }
        walked += len;
        prev = cur;
    }
    Some(((along / total).rem_euclid(1.0), best.2))
}

pub fn point_in_loop(l: &LoopData, p: [f64; 2]) -> bool {
    if !l.closed() || !p[0].is_finite() || !p[1].is_finite() {
        return false;
    }
    let n = l.pts.len() / 2;
    if n == 0 {
        return false;
    }
    let mut inside = false;
    let mut b = pt_mm(&l.pts, n - 1);
    for i in 0..n {
        let a = pt_mm(&l.pts, i);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        b = a;
    }
    inside
}

/// Squared distance from point `p` to axis-aligned box `[x0, y0, x1, y1]`.
#[inline]
fn point_to_bbox_dist_sq(p: [f64; 2], b: [f64; 4]) -> f64 {
    let dx = if p[0] < b[0] {
        b[0] - p[0]
    } else if p[0] > b[2] {
        p[0] - b[2]
    } else {
        0.0
    };
    let dy = if p[1] < b[1] {
        b[1] - p[1]
    } else if p[1] > b[3] {
        p[1] - b[3]
    } else {
        0.0
    };
    dx * dx + dy * dy
}

/// Index of the loop under `p`: nearest outline within `tol` mm, otherwise the smallest closed
/// shape that contains the point.
pub fn pick(loops: &[LoopData], p: [f64; 2], tol: f64) -> Option<usize> {
    pick_where(loops, p, tol, |_| true)
}

/// Like [`pick`], among the shapes `ok` accepts.
pub fn pick_where(
    loops: &[LoopData],
    p: [f64; 2],
    tol: f64,
    ok: impl Fn(&LoopData) -> bool,
) -> Option<usize> {
    if !p[0].is_finite() || !p[1].is_finite() {
        return None;
    }
    let prune_tol = tol.is_finite() && p[0].abs().max(p[1].abs()) < 1e100;
    let mut best: Option<(usize, f64)> = None;
    if !(prune_tol && tol < 0.0) {
        for (i, l) in loops.iter().enumerate().filter(|(_, l)| ok(l)) {
            if prune_tol {
                let Some(b) = bbox(l) else { continue };
                let limit = best.map_or(tol, |(_, bd)| bd);
                if point_to_bbox_dist_sq(p, b) > limit * limit + 1e-12 {
                    continue;
                }
            }
            let d = dist_to_loop(l, p);
            if d <= tol && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
    }
    if let Some((i, _)) = best {
        return Some(i);
    }
    let mut inner: Option<(usize, f64)> = None;
    for (i, l) in loops.iter().enumerate().filter(|(_, l)| ok(l)) {
        if !l.closed() {
            continue;
        }
        let Some(b) = bbox(l) else { continue };
        if p[0] < b[0] || p[0] > b[2] || p[1] < b[1] || p[1] > b[3] {
            continue;
        }
        let area = (b[2] - b[0]) * (b[3] - b[1]);
        if inner.is_some_and(|(_, a)| area >= a) {
            continue;
        }
        if point_in_loop(l, p) {
            inner = Some((i, area));
        }
    }
    inner.map(|(i, _)| i)
}

/// Does the loop's bounding box lie fully inside the rectangle `[x0, y0, x1, y1]`?
pub fn inside_box(l: &LoopData, r: [f64; 4]) -> bool {
    bbox(l).is_some_and(|b| b[0] >= r[0] && b[1] >= r[1] && b[2] <= r[2] && b[3] <= r[3])
}

/// Whether any part of a shape touches the box, including a box wholly inside a closed shape.
/// Segment clipping avoids false positives from overlapping bounding boxes alone.
pub fn touches_box(l: &LoopData, r: [f64; 4]) -> bool {
    let Some(b) = bbox(l) else { return false };
    if b[2] < r[0] || b[0] > r[2] || b[3] < r[1] || b[1] > r[3] {
        return false;
    }
    let n_pts = l.pts.len() / 2;
    for i in 0..n_pts {
        let p = pt_mm(&l.pts, i);
        if p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3] {
            return true;
        }
    }
    let n_segs = if l.closed() {
        n_pts
    } else {
        n_pts.saturating_sub(1)
    };
    for i in 0..n_segs {
        let a = pt_mm(&l.pts, i);
        let b = pt_mm(&l.pts, (i + 1) % n_pts);
        let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
        let mut hit = true;
        for axis in 0..2 {
            let d = b[axis] - a[axis];
            if d.abs() < 1e-12 {
                if a[axis] < r[axis] || a[axis] > r[axis + 2] {
                    hit = false;
                    break;
                }
            } else {
                let (u, v) = ((r[axis] - a[axis]) / d, (r[axis + 2] - a[axis]) / d);
                t0 = t0.max(u.min(v));
                t1 = t1.min(u.max(v));
                if t0 > t1 {
                    hit = false;
                    break;
                }
            }
        }
        if hit {
            return true;
        }
    }
    l.closed() && point_in_loop(l, [r[0], r[1]])
}

/// Closest point on a loop's outline: (point, distance, unit tangent), all in mm.
pub fn nearest_on_loop(l: &LoopData, p: [f64; 2]) -> Option<([f64; 2], f64, [f64; 2])> {
    let n_pts = l.pts.len() / 2;
    if n_pts < 2 {
        return None;
    }
    let n_segs = if l.closed() { n_pts } else { n_pts - 1 };
    let fast_sq = p[0].is_finite() && p[1].is_finite() && p[0].abs().max(p[1].abs()) < 1e100;
    let mut m = MinHypot::new();
    let mut best: Option<([f64; 2], f64, [f64; 2])> = None;
    for i in 0..n_segs {
        let a = pt_mm(&l.pts, i);
        let b = pt_mm(&l.pts, (i + 1) % n_pts);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-18 {
            continue;
        }
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
        let q = [a[0] + t * dx, a[1] + t * dy];
        if fast_sq {
            // the first segment with the smallest `hypot` wins, as before (see `MinHypot`)
            if m.offer([p[0] - q[0], p[1] - q[1]]) {
                let len = l2.sqrt();
                best = Some((q, m.best, [dx / len, dy / len]));
            }
        } else {
            let d = (p[0] - q[0]).hypot(p[1] - q[1]);
            if best.is_none_or(|bb| d < bb.1) {
                let len = l2.sqrt();
                best = Some((q, d, [dx / len, dy / len]));
            }
        }
    }
    best
}

/// The shape's points in mm.
pub fn points(l: &LoopData) -> Vec<[f64; 2]> {
    iter_points(l).collect()
}

#[cfg(test)]
mod crossing_tests {
    use super::super::*;

    #[test]
    fn crossing_selection_uses_geometry_including_edges_and_open_lines() {
        let r = new_rect([10.0, 10.0], [30.0, 30.0], 0.0, None);
        assert!(!inside_box(&r, [20.0, 20.0, 40.0, 40.0]));
        assert!(touches_box(&r, [20.0, 20.0, 40.0, 40.0]));
        assert!(touches_box(&r, [15.0, 15.0, 20.0, 20.0]));
        assert!(touches_box(&r, [30.0, 10.0, 40.0, 20.0]));
        assert!(!touches_box(&r, [31.0, 10.0, 40.0, 20.0]));
        let line = new_poly(&[[0.0, 0.0], [100.0, 100.0]], false, None).unwrap();
        assert!(touches_box(&line, [40.0, 40.0, 60.0, 60.0]));
        assert!(!touches_box(&line, [0.0, 80.0, 20.0, 100.0]));
        let c = new_circle([0.0, 0.0], 10.0, None);
        assert!(!touches_box(&c, [9.0, 9.0, 11.0, 11.0]));
    }

    #[test]
    fn zero_alloc_queries_match_reference_semantics_and_edge_cases() {
        let outer = new_rect([0.0, 0.0], [100.0, 100.0], 0.0, None);
        let inner = new_rect([20.0, 20.0], [40.0, 40.0], 0.0, None);
        let circle = new_circle([75.0, 75.0], 12.0, None);
        let line = new_poly(&[[10.0, 90.0], [50.0, 90.0]], false, None).unwrap();
        let loops = vec![outer.clone(), inner.clone(), circle.clone(), line.clone()];

        // iter_points matches points() forward and backward with exact length
        for l in &loops {
            let v = points(l);
            let it = iter_points(l);
            assert_eq!(it.len(), v.len());
            assert_eq!(it.collect::<Vec<_>>(), v);
            let mut rev = v.clone();
            rev.reverse();
            assert_eq!(iter_points(l).rev().collect::<Vec<_>>(), rev);
        }

        // pick: edge within tol wins over interior; smallest enclosing closed shape wins interior
        assert_eq!(pick(&loops, [20.0, 30.0], 0.5), Some(1));
        assert_eq!(pick(&loops, [30.0, 30.0], 0.5), Some(1));
        assert_eq!(pick(&loops, [10.0, 10.0], 0.5), Some(0));
        assert_eq!(pick(&loops, [75.0, 75.0], 0.5), Some(2));
        assert_eq!(pick(&loops, [30.0, 90.2], 0.5), Some(3));
        assert_eq!(pick(&loops, [150.0, 150.0], 0.5), None);

        // tie-breaking: first shape wins equal edge distance and equal interior area
        let dup = vec![inner.clone(), inner.clone()];
        assert_eq!(pick(&dup, [20.0, 30.0], 1.0), Some(0));
        assert_eq!(pick(&dup, [30.0, 30.0], 1.0), Some(0));

        // hostile / non-finite / negative tol
        assert_eq!(pick(&loops, [f64::NAN, 10.0], 1.0), None);
        assert_eq!(pick(&loops, [f64::INFINITY, 10.0], 1.0), None);
        assert_eq!(pick(&loops, [30.0, 30.0], -1.0), Some(1)); // negative tol skips edges, still picks interior
        assert_eq!(pick(&loops, [200.0, 200.0], f64::INFINITY), Some(0)); // outer corner (100,100) is closest when tol = inf
        assert!(dist_to_loop(&outer, [1e150, 1e150]).is_finite());

        // point_at_fraction / fraction_at round trip
        for f in [0.0, 0.125, 0.25, 0.5, 0.75, 0.99] {
            let pt = point_at_fraction(&outer, f).unwrap();
            let (back, q) = fraction_at(&outer, pt).unwrap();
            assert!((pt[0] - q[0]).hypot(pt[1] - q[1]) < 1e-9);
            assert!((back - f).abs() < 1e-9, "f={f} back={back}");
        }

        // empty & 1-point loops
        let empty = LoopData::default();
        assert_eq!(dist_to_loop(&empty, [0.0, 0.0]), f64::INFINITY);
        assert!(!point_in_loop(&empty, [0.0, 0.0]));
        assert!(nearest_on_loop(&empty, [0.0, 0.0]).is_none());
        let single = LoopData {
            pts: vec![3000, 4000],
            ..Default::default()
        };
        assert!((dist_to_loop(&single, [0.0, 0.0]) - 5.0).abs() < 1e-9);
    }
}
