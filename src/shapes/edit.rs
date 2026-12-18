//! Shape transforms, corner rounding, point editing, simplification, offset, and boolean combine.

use crate::ids::ObjectId;
use crate::selection::Selection;
use std::f64::consts::PI;

use crate::model::*;

use super::construct::{new_point, rounded_rect};
use super::ops::{tab_anchor, GroupCopies};
use super::query::{bbox, bbox_many, corner_at, fraction_at, point_at_fraction, points, pts_mm};
use super::{to_i, OFFSET_ARC_TOLERANCE, S};

/// Move a shape by `dx`, `dy` (mm). A native shape (CV2a) moves its contour; its points are derived again.
pub fn translate(l: &mut LoopData, dx: f64, dy: f64) {
    if l.transform_native(&affine(1.0, 0.0, 0.0, 1.0, dx, dy), false) {
        return;
    }
    let (ix, iy) = (to_i(dx), to_i(dy));
    for c in l.pts.chunks_exact_mut(2) {
        c[0] += ix;
        c[1] += iy;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CornerKind {
    Fillet,
    Chamfer,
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

/// Like `round_corners`, but only the corners at the listed point numbers (`None` = all of them).
pub fn round_corners_at(
    l: &LoopData,
    kind: CornerKind,
    size: f64,
    only: Option<&std::collections::BTreeSet<usize>>,
) -> Option<(LoopData, usize, usize)> {
    if l.cr.is_some() || l.el.is_some() || size <= 1e-6 {
        return None;
    }
    let closed = l.closed();
    let p = pts_mm(l);
    let n = p.len();
    let chosen = |i: usize| only.is_none_or(|s| s.contains(&i));
    let sharp: Vec<bool> = (0..n)
        .map(|i| chosen(i) && corner_at(&p, i, closed).is_some())
        .collect();
    let (mut done, mut limited) = (0, 0);
    let mut out: Vec<[f64; 2]> = Vec::new();
    for i in 0..n {
        let Some((phi, ua, ub, da, db)) = corner_at(&p, i, closed).filter(|_| chosen(i)) else {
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
        let step = if r > 0.02 {
            2.0 * (1.0 - 0.02 / r).acos()
        } else {
            sweep
        };
        let steps = ((sweep / step.max(1e-3)).ceil() as usize).clamp(2, 64);
        for j in 0..=steps {
            let a = dir * sweep * j as f64 / steps as f64;
            let (sn, cs) = a.sin_cos();
            out.push([
                c[0] + s0[0] * cs - s0[1] * sn,
                c[1] + s0[0] * sn + s0[1] * cs,
            ]);
        }
    }
    if done == 0 {
        return None;
    }
    let mut res = l.clone();
    res.pts = out.iter().flat_map(|q| [to_i(q[0]), to_i(q[1])]).collect();
    res.rc = None;
    Some((res, done, limited))
}

/// Rotate about a point (mm), counter-clockwise in degrees. A rotated rectangle or ellipse is no longer
/// axis-aligned, so it becomes a plain polygon; a circle stays a circle.
pub fn rotate_about(l: &mut LoopData, cx: f64, cy: f64, deg: f64) {
    let (sn, cs) = deg.to_radians().sin_cos();
    // about (cx, cy): x' = cx + (x - cx) cos - (y - cy) sin, y' = cy + (x - cx) sin + (y - cy) cos
    let m = affine(
        cs,
        sn,
        -sn,
        cs,
        cx - cs * cx + sn * cy,
        cy - sn * cx - cs * cy,
    );
    if l.transform_native(&m, false) {
        return;
    }
    for c in l.pts.chunks_exact_mut(2) {
        let (x, y) = (c[0] as f64 / S - cx, c[1] as f64 / S - cy);
        c[0] = to_i(cx + x * cs - y * sn);
        c[1] = to_i(cy + x * sn + y * cs);
    }
    l.rc = None;
    l.el = None;
}

/// The affine map `x' = a x + c y + e`, `y' = b x + d y + f` (mm).
fn affine(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> crate::curve::Affine {
    crate::curve::Affine { a, b, c, d, e, f }
}

/// Put a mirrored shape's start back where `start_mirrored` says it went.
fn restart(l: &mut LoopData, start: Option<[f64; 2]>) {
    if let Some(p) = start {
        if let Some((f, _)) = fraction_at(l, p) {
            l.start = Some(f);
        }
    }
}

/// The start point of `l` mirrored with the shape, taken before its points change. The start is a fraction of the way
/// round the outline, so it is mirrored as a point and measured again afterwards (`fraction_at`).
fn start_mirrored(l: &LoopData, mirrored: impl Fn([f64; 2]) -> [f64; 2]) -> Option<[f64; 2]> {
    point_at_fraction(l, l.start?).map(mirrored)
}

/// Mirror a shape left to right about the vertical line x = `cx` (mm). Keeps the shape's kind.
pub fn mirror_x(l: &mut LoopData, cx: f64) {
    let start = start_mirrored(l, |p| [2.0 * cx - p[0], p[1]]);
    if l.transform_native(&affine(-1.0, 0.0, 0.0, 1.0, 2.0 * cx, 0.0), true) {
        restart(l, start);
        return;
    }
    for c in l.pts.chunks_exact_mut(2) {
        c[0] = to_i(2.0 * cx - c[0] as f64 / S);
    }
    // a mirrored loop runs the other way round; keep the original order of the points
    let n = l.pts.len() / 2;
    let mut v: Vec<[i64; 2]> = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
    if n > 2 && l.closed() {
        v.reverse();
    }
    l.pts = v.into_iter().flatten().collect();
    if let Some(p) = start {
        if let Some((f, _)) = fraction_at(l, p) {
            l.start = Some(f);
        }
    }
}

/// Mirror a shape top to bottom about the horizontal line y = `cy` (mm).
pub fn mirror_y(l: &mut LoopData, cy: f64) {
    let start = start_mirrored(l, |p| [p[0], 2.0 * cy - p[1]]);
    if l.transform_native(&affine(1.0, 0.0, 0.0, -1.0, 0.0, 2.0 * cy), true) {
        restart(l, start);
        return;
    }
    for c in l.pts.chunks_exact_mut(2) {
        c[1] = to_i(2.0 * cy - c[1] as f64 / S);
    }
    let n = l.pts.len() / 2;
    let mut v: Vec<[i64; 2]> = l.pts.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
    if n > 2 && l.closed() {
        v.reverse();
    }
    l.pts = v.into_iter().flatten().collect();
    if let Some(p) = start {
        if let Some((f, _)) = fraction_at(l, p) {
            l.start = Some(f);
        }
    }
}

/// Scale about an anchor point (mm). Rectangles are rebuilt from their new bounding box so the
/// corner radius stays circular; a circle scaled non-uniformly becomes a plain ellipse.
pub fn scale_about(l: &mut LoopData, ax: f64, ay: f64, sx: f64, sy: f64) {
    // a native shape has no rectangle, circle or point mark to keep (CV2a), so it only maps
    if l.transform_native(&affine(sx, 0.0, 0.0, sy, ax - sx * ax, ay - sy * ay), false) {
        return;
    }
    for c in l.pts.chunks_exact_mut(2) {
        c[0] = to_i(ax + (c[0] as f64 / S - ax) * sx);
        c[1] = to_i(ay + (c[1] as f64 / S - ay) * sy);
    }
    if let Some(rc) = l.rc {
        if let Some(b) = bbox(l) {
            let (p, used) = rounded_rect([b[0], b[1]], [b[2], b[3]], rc * sx.abs().min(sy.abs()));
            l.pts = p.iter().flat_map(|q| [to_i(q[0]), to_i(q[1])]).collect();
            l.rc = Some(used);
        }
    }
    if l.cr.is_some() && (sx - sy).abs() > 1e-9 {
        l.cr = None;
    }
    // a point keeps its size: it only follows where its centre went
    if l.pt.is_some() {
        if let Some(b) = bbox(&l.clone()) {
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            let point = new_point([cx, cy], None);
            l.pts = point.pts;
        }
    }
}

/// Change a rectangle's corner radius, keeping its bounding box.
pub fn set_corner_radius(l: &mut LoopData, r: f64) {
    if l.rc.is_none() {
        return;
    }
    if let Some(b) = bbox(l) {
        let (p, used) = rounded_rect([b[0], b[1]], [b[2], b[3]], r);
        l.pts = p.iter().flat_map(|q| [to_i(q[0]), to_i(q[1])]).collect();
        l.rc = Some(used);
    }
}

/// Resize/move a set of loops so their combined bounding box becomes `new`.
pub fn fit_to_bbox(ls: &mut [&mut LoopData], old: [f64; 4], new: [f64; 4]) {
    let (ow, oh) = (old[2] - old[0], old[3] - old[1]);
    let sx = if ow > 1e-9 {
        (new[2] - new[0]) / ow
    } else {
        1.0
    };
    let sy = if oh > 1e-9 {
        (new[3] - new[1]) / oh
    } else {
        1.0
    };
    if sx <= 0.0 || sy <= 0.0 {
        return;
    }
    for l in ls.iter_mut() {
        scale_about(l, old[0], old[1], sx, sy);
        translate(l, new[0] - old[0], new[1] - old[1]);
    }
}

/// Forget that this was a rectangle or an ellipse: after a point is edited it is a plain polygon.
pub fn make_polygon(l: &mut LoopData) {
    // a point edit makes a polyline of a native shape too (CV2a): its current points stay, its contour goes
    l.drop_native();
    l.rc = None;
    l.cr = None;
    l.el = None;
}

/// Fewest points a shape can keep.
pub fn min_points(l: &LoopData) -> usize {
    if l.closed() {
        3
    } else {
        2
    }
}

/// Moves the points with these indices by (dx, dy) mm.
pub fn move_points(l: &mut LoopData, idx: &std::collections::BTreeSet<usize>, dx: f64, dy: f64) {
    let (ix, iy) = (to_i(dx), to_i(dy));
    for &i in idx {
        if let Some(c) = l.pts.chunks_exact_mut(2).nth(i) {
            c[0] += ix;
            c[1] += iy;
        }
    }
    make_polygon(l);
}

/// Adds a point on the edge nearest to `p`, if `p` is within `tol` mm of it. Returns the new point's index.
pub fn insert_point(l: &mut LoopData, p: [f64; 2], tol: f64) -> Option<usize> {
    let pts = points(l);
    let n = pts.len();
    if n < 2 {
        return None;
    }
    let edges = if l.closed() { n } else { n - 1 };
    let mut best: Option<(usize, f64, [f64; 2])> = None;
    for i in 0..edges {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-12 {
            continue;
        }
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
        let q = [a[0] + t * dx, a[1] + t * dy];
        let d = (p[0] - q[0]).hypot(p[1] - q[1]);
        if best.is_none_or(|bb| d < bb.1) {
            best = Some((i, d, q));
        }
    }
    let (i, d, q) = best?;
    if d > tol {
        return None;
    }
    let at = (i + 1) * 2;
    l.pts.splice(at..at, [to_i(q[0]), to_i(q[1])]);
    make_polygon(l);
    Some(i + 1)
}

/// Deletes the points with these indices, unless that would leave too few. Returns whether it did.
pub fn delete_points(l: &mut LoopData, idx: &std::collections::BTreeSet<usize>) -> bool {
    let n = l.pts.len() / 2;
    let del = idx.iter().filter(|&&i| i < n).count();
    if del == 0 || n - del < min_points(l) {
        return false;
    }
    let mut k = 0;
    let mut keep = Vec::with_capacity(l.pts.len());
    for c in l.pts.chunks_exact(2) {
        if !idx.contains(&k) {
            keep.extend_from_slice(c);
        }
        k += 1;
    }
    l.pts = keep;
    make_polygon(l);
    true
}

fn dp_keep(pts: &[[f64; 2]], tol: f64, keep: &mut [bool]) {
    // Douglas-Peucker on pts[0..], first and last point already kept
    let n = pts.len();
    if n < 3 {
        return;
    }
    let (a, b) = (pts[0], pts[n - 1]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let mut worst = (0usize, -1.0f64);
    for (i, p) in pts.iter().enumerate().take(n - 1).skip(1) {
        let d = if l2 < 1e-18 {
            (p[0] - a[0]).hypot(p[1] - a[1])
        } else {
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
            (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
        };
        if d > worst.1 {
            worst = (i, d);
        }
    }
    if worst.1 > tol {
        keep[worst.0] = true;
        dp_keep(&pts[..=worst.0], tol, &mut keep[..=worst.0]);
        dp_keep(&pts[worst.0..], tol, &mut keep[worst.0..]);
    }
}

/// Removes points that lie within `tol` mm of the line through their neighbours (Douglas-Peucker).
/// Returns (points before, points after). A shape that changes becomes a plain polygon.
pub fn simplify(l: &mut LoopData, tol: f64) -> (usize, usize) {
    let pts = points(l);
    let n = pts.len();
    if n <= min_points(l) {
        return (n, n);
    }
    let mut keep = vec![false; n];
    if l.closed() {
        // split the ring at the point farthest from point 0 and simplify both halves
        let far = (1..n)
            .max_by(|&a, &b| {
                let d = |i: usize| (pts[i][0] - pts[0][0]).hypot(pts[i][1] - pts[0][1]);
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(1);
        keep[0] = true;
        keep[far] = true;
        dp_keep(&pts[..=far], tol, &mut keep[..=far]);
        let mut second: Vec<[f64; 2]> = pts[far..].to_vec();
        second.push(pts[0]);
        let mut k2 = vec![false; second.len()];
        let last = k2.len() - 1;
        k2[0] = true;
        k2[last] = true;
        dp_keep(&second, tol, &mut k2);
        for (j, &k) in k2.iter().enumerate().take(second.len() - 1) {
            if k {
                keep[far + j] = true;
            }
        }
    } else {
        keep[0] = true;
        keep[n - 1] = true;
        dp_keep(&pts, tol, &mut keep);
    }
    let kept: Vec<[f64; 2]> = pts
        .iter()
        .zip(&keep)
        .filter(|(_, &k)| k)
        .map(|(p, _)| *p)
        .collect();
    if kept.len() < min_points(l) || kept.len() == n {
        return (n, n);
    }
    l.pts = kept.iter().flat_map(|p| [to_i(p[0]), to_i(p[1])]).collect();
    make_polygon(l);
    (n, kept.len())
}

/// A closed shape grown (`delta_mm` > 0) or shrunk (< 0) by a distance, with rounded outer corners.
/// May give several shapes (a shape pinched in two) or none (shrunk out of existence). Open shapes give none.
pub fn offset_loop(l: &LoopData, delta_mm: f64) -> Vec<LoopData> {
    if !l.closed() || l.pts.len() / 2 < 3 {
        return vec![];
    }
    let region = crate::clip::simplify_even_odd(&[l.path()]);
    let out = crate::clip::offset(&region, delta_mm * S, OFFSET_ARC_TOLERANCE);
    crate::clip::thin(&out, S * 0.02)
        .into_iter()
        .map(|p| LoopData {
            c: 1,
            ops: l.ops.clone(),
            rc: None,
            cr: None,
            el: None,
            pt: None,
            grp: None,
            ug: None,
            lay: l.lay,
            fj: None,
            pts: p.iter().flat_map(|q| [q[0], q[1]]).collect(),
            ..Default::default()
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoolOp {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

/// Combines closed shapes (in drawing order) into new ones: the union of all of them, the first one with the others cut
/// out (`swap` makes the last one the base instead), the part they all share, or the parts that belong to only one.
/// The result takes the operation of the base shape. Holes come out as shapes inside the outline.
/// Open shapes are ignored; fewer than two closed shapes give nothing.
pub fn combine(shapes: &[&LoopData], op: BoolOp, swap: bool) -> Vec<LoopData> {
    use crate::clip::{boolean, simplify_even_odd, BoolKind};
    let mut list: Vec<&LoopData> = shapes
        .iter()
        .copied()
        .filter(|l| l.closed() && l.pts.len() / 2 >= 3)
        .collect();
    if list.len() < 2 {
        return vec![];
    }
    if swap {
        list.reverse();
    }
    let regions: Vec<Vec<crate::clip::Path>> = list
        .iter()
        .map(|l| simplify_even_odd(&[l.path()]))
        .collect();
    let fold = |kind: BoolKind, rs: &[Vec<crate::clip::Path>]| -> Vec<crate::clip::Path> {
        let mut acc = rs[0].clone();
        for r in &rs[1..] {
            acc = boolean(kind, &acc, r);
        }
        acc
    };
    let out = match op {
        BoolOp::Union => fold(BoolKind::Union, &regions),
        BoolOp::Intersect => fold(BoolKind::Intersect, &regions),
        BoolOp::Exclude => fold(BoolKind::Xor, &regions),
        BoolOp::Subtract => {
            let cutters = fold(BoolKind::Union, &regions[1..]);
            boolean(BoolKind::Difference, &regions[0], &cutters)
        }
    };
    out.into_iter()
        .filter(|p| p.len() > 2)
        .map(|p| LoopData {
            c: 1,
            ops: list[0].ops.clone(),
            rc: None,
            cr: None,
            el: None,
            pt: None,
            grp: None,
            ug: None,
            lay: list[0].lay,
            fj: None,
            pts: p.iter().flat_map(|q| [q[0], q[1]]).collect(),
            ..Default::default()
        })
        .collect()
}

/// Rotate the shapes whose ids are in `sel` about `pivot` (mm, counter-clockwise degrees) and move their manual tabs along
/// (`tabs0` comes from `tab_positions`, taken before the first rotation).
pub fn rotate_selection(
    loops: &mut [LoopData],
    ops: &mut [Operation],
    sel: &Selection,
    pivot: [f64; 2],
    deg: f64,
    tabs0: &[(usize, usize, [f64; 2])],
) {
    for l in loops.iter_mut().filter(|l| sel.contains(&l.id)) {
        rotate_about(l, pivot[0], pivot[1], deg);
    }
    let (sn, cs) = deg.to_radians().sin_cos();
    for &(oi, ti, p) in tabs0 {
        let (x, y) = (p[0] - pivot[0], p[1] - pivot[1]);
        let q = [pivot[0] + x * cs - y * sn, pivot[1] + x * sn + y * cs];
        if let Some(t) = ops
            .get_mut(oi)
            .and_then(|o| o.p.tab_pts.as_mut())
            .and_then(|v| v.get_mut(ti))
        {
            if let Some(a) = tab_anchor(loops, t.s, q) {
                *t = a;
            }
        }
    }
}

/// Mirror the shapes whose ids are in `sel` about the centre of their joint bounding box: `left_right` flips them left to right (about a
/// vertical line), otherwise top to bottom. Manual tabs go with their shapes (`tabs0` comes from `tab_positions`, taken before the mirror).
/// Returns false when the selection has nothing to mirror.
pub fn mirror_selection(
    loops: &mut [LoopData],
    ops: &mut [Operation],
    sel: &Selection,
    left_right: bool,
    tabs0: &[(usize, usize, [f64; 2])],
) -> bool {
    let Some(b) = bbox_many(loops.iter().filter(|l| sel.contains(&l.id))) else {
        return false;
    };
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    for l in loops.iter_mut().filter(|l| sel.contains(&l.id)) {
        if left_right {
            mirror_x(l, c[0])
        } else {
            mirror_y(l, c[1])
        }
    }
    for &(oi, ti, p) in tabs0 {
        let q = if left_right {
            [2.0 * c[0] - p[0], p[1]]
        } else {
            [p[0], 2.0 * c[1] - p[1]]
        };
        if let Some(t) = ops
            .get_mut(oi)
            .and_then(|o| o.p.tab_pts.as_mut())
            .and_then(|v| v.get_mut(ti))
        {
            if let Some(a) = tab_anchor(loops, t.s, q) {
                *t = a;
            }
        }
    }
    true
}

/// Mirror-copy: copies of the shapes whose ids are in `sel`, mirrored beside them, and their new ids (which become the selection).
/// `left_right` mirrors about a vertical line `gap / 2` beyond the selection's right edge, otherwise about a horizontal line `gap / 2`
/// above its top edge, so the copy sits `gap` mm from the original and never overlaps it. The copies keep their operations, layer and
/// start points (which follow through `mirror_x` / `mirror_y`); grouped shapes make a group of their own (`GroupCopies`). Manual tabs
/// are copied with `u → 1 − u` (left to right) or `v → 1 − v` (top to bottom). A mirrored copy of a placed text is loose shapes: its
/// letters read backwards, which the text settings cannot say. Nothing happens (and no ids come back) when the selection is empty or
/// locked (`why::editable`).
pub fn mirror_copy_selection(
    d: &mut ProjectData,
    sel: &Selection,
    left_right: bool,
    gap: f64,
) -> Vec<ObjectId> {
    if crate::why::editable(d, sel).is_some() {
        return vec![];
    }
    let Some(b) = bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id))) else {
        return vec![];
    };
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    let axis = if left_right {
        b[2] + gap / 2.0
    } else {
        b[3] + gap / 2.0
    };
    let mut gc = GroupCopies::new(&d.loops);
    let copies: Vec<(crate::ids::ObjectId, LoopData)> = crate::ids::positions(d, sel)
        .into_iter()
        .map(|i| {
            let orig = d.loops[i].id;
            let mut l = d.loops[i].clone();
            gc.apply(&mut l);
            l.grp = None;
            if left_right {
                mirror_x(&mut l, axis)
            } else {
                mirror_y(&mut l, axis)
            }
            (orig, l)
        })
        .collect();
    let mut fresh = Vec::with_capacity(copies.len());
    for (orig, mut l) in copies {
        let to = crate::ids::fresh(d);
        l.id = to;
        d.loops.push(l);
        for o in d.ops.iter_mut() {
            let Some(v) = o.p.tab_pts.as_mut() else {
                continue;
            };
            let extra: Vec<TabPt> = v
                .iter()
                .filter(|t| t.s == orig)
                .map(|t| TabPt {
                    s: to,
                    u: if left_right { 1.0 - t.u } else { t.u },
                    v: if left_right { t.v } else { 1.0 - t.v },
                })
                .collect();
            v.extend(extra);
        }
        fresh.push(to);
    }
    fresh
}

#[cfg(test)]
mod mirror_copy_tests {
    use super::*;
    use crate::shapes::*;
    use std::collections::BTreeSet;

    /// An L-shaped outline (so a mirror is not the shape itself) and a circle beside it, in one group, both in a profile operation
    /// with two manual tabs on the L, and a start point on the L.
    fn project() -> (ProjectData, Selection, crate::ids::OperationId) {
        let mut d = blank_project().data;
        d.loops.clear();
        d.loops.push(
            new_poly(
                &[
                    [10.0, 10.0],
                    [40.0, 10.0],
                    [40.0, 20.0],
                    [20.0, 20.0],
                    [20.0, 40.0],
                    [10.0, 40.0],
                ],
                true,
                None,
            )
            .unwrap(),
        );
        d.loops.push(new_circle([30.0, 32.0], 4.0, None));
        d.loops
            .push(new_rect([100.0, 100.0], [110.0, 110.0], 0.0, None));
        crate::ids::normalize(&mut d);
        for l in &mut d.loops[..2] {
            l.ug = Some(1);
        }
        d.loops[0].start = Some(0.3);
        let sel: Selection = [d.loops[0].id, d.loops[1].id].into_iter().collect();
        add_operation(&mut d, &sel, crate::opkind::OpKind::Outside).unwrap();
        let op = crate::ids::OperationId::from_wire(d.oid).unwrap();
        let s = d.loops[0].id;
        let o = d.ops.iter_mut().find(|o| o.id == op).unwrap();
        o.p.tabs = true;
        o.p.tab_pts = Some(vec![
            TabPt { s, u: 0.1, v: 0.0 },
            TabPt { s, u: 1.0, v: 0.6 },
        ]);
        (d, sel, op)
    }

    fn point(l: &LoopData, f: f64) -> [f64; 2] {
        point_at_fraction(l, f).unwrap()
    }

    #[test]
    fn copies_sit_beside_the_original_mirrored_with_their_operations_tabs_and_start() {
        for left_right in [true, false] {
            let (mut d, sel, op) = project();
            let before = bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id))).unwrap();
            let n = d.loops.len();
            let ids = mirror_copy_selection(&mut d, &sel, left_right, 5.0);
            assert_eq!(ids.len(), 2);
            assert_eq!(d.loops.len(), n + 2);
            // fresh, unique ids that are the new shapes'
            let all: Selection = d.loops.iter().map(|l| l.id).collect();
            assert_eq!(all.len(), d.loops.len(), "ids stay unique");
            assert!(ids
                .iter()
                .all(|i| !sel.contains(i) && d.loops[n..].iter().any(|l| l.id == *i)));
            let (l, c) = (&d.loops[n], &d.loops[n + 1]);
            // beside, gap mm away, never overlapping
            let after = bbox_many([l, c]).unwrap();
            if left_right {
                assert!((after[0] - (before[2] + 5.0)).abs() < 1e-6, "{after:?}");
                assert!((after[1] - before[1]).abs() < 1e-6 && (after[3] - before[3]).abs() < 1e-6);
            } else {
                assert!((after[1] - (before[3] + 5.0)).abs() < 1e-6, "{after:?}");
                assert!((after[0] - before[0]).abs() < 1e-6 && (after[2] - before[2]).abs() < 1e-6);
            }
            // mirrored: each point of the original has its mirror image on the copy
            let axis = if left_right {
                before[2] + 2.5
            } else {
                before[3] + 2.5
            };
            let m = |p: [f64; 2]| {
                if left_right {
                    [2.0 * axis - p[0], p[1]]
                } else {
                    [p[0], 2.0 * axis - p[1]]
                }
            };
            let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3;
            for p in points(&d.loops[0]) {
                assert!(
                    points(l).iter().any(|q| near(*q, m(p))),
                    "{p:?} has no mirror image"
                );
            }
            // the start point is the mirror image of the original's
            assert!(near(point(l, l.start.unwrap()), m(point(&d.loops[0], 0.3))));
            // operations, layer, a group of their own
            assert!(l.uses_operation(op) && c.uses_operation(op));
            assert_eq!(l.lay, d.loops[0].lay);
            assert!(
                l.ug.is_some() && l.ug == c.ug && l.ug != Some(1),
                "the copies are a group of their own"
            );
            assert!(l.arr.is_none() && l.grp.is_none());
            // the tabs follow, flipped across the mirror
            let tabs = d
                .ops
                .iter()
                .find(|o| o.id == op)
                .unwrap()
                .p
                .tab_pts
                .clone()
                .unwrap();
            let copied: Vec<&TabPt> = tabs.iter().filter(|t| t.s == l.id).collect();
            assert_eq!(copied.len(), 2);
            if left_right {
                assert_eq!(
                    (copied[0].u, copied[0].v, copied[1].u, copied[1].v),
                    (0.9, 0.0, 0.0, 0.6)
                );
            } else {
                assert_eq!((copied[0].u, copied[0].v, copied[1].u), (0.1, 1.0, 1.0));
                assert!((copied[1].v - 0.4).abs() < 1e-12);
            }
            assert_eq!(
                tabs.iter().filter(|t| t.s == d.loops[0].id).count(),
                2,
                "the original keeps its tabs"
            );
        }
    }

    #[test]
    fn a_locked_or_empty_selection_makes_no_copy() {
        let (mut d, sel, _) = project();
        assert!(mirror_copy_selection(&mut d, &BTreeSet::new(), true, 5.0).is_empty());
        d.groups.push(crate::model::ShapeGroup {
            id: 7,
            name: "file.dxf".into(),
            locked: true,
            linked: None,
            generated: None,
            text: None,
        });
        d.loops[0].grp = Some(7);
        let n = d.loops.len();
        assert!(mirror_copy_selection(&mut d, &sel, true, 5.0).is_empty());
        assert_eq!(d.loops.len(), n);
    }

    #[test]
    fn a_mirrored_text_is_loose_shapes() {
        let (mut d, sel, _) = project();
        let spec: crate::model::TextSpec = serde_json::from_str(
            r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#,
        )
        .unwrap();
        d.groups.push(crate::model::ShapeGroup {
            id: 4,
            name: "Text: ab".into(),
            locked: false,
            linked: None,
            generated: None,
            text: Some(spec),
        });
        d.loops[0].grp = Some(4);
        let groups = d.groups.len();
        let ids = mirror_copy_selection(&mut d, &sel, false, 0.0);
        assert!(d
            .loops
            .iter()
            .filter(|l| ids.contains(&l.id))
            .all(|l| l.grp.is_none()));
        assert_eq!(
            d.groups.len(),
            groups,
            "no text group is made for letters that read backwards"
        );
    }
}

#[cfg(test)]
mod combine_tests {
    use super::*;
    use crate::clip;
    use crate::shapes::*;
    fn rect(x0: f64, y0: f64, x1: f64, y1: f64, op: i64) -> LoopData {
        new_rect(
            [x0, y0],
            [x1, y1],
            0.0,
            crate::ids::OperationId::from_wire(op),
        )
    }
    fn net_area(v: &[LoopData]) -> f64 {
        v.iter().map(|l| clip::area(&l.path())).sum::<f64>().abs() / (S * S)
    }
    #[test]
    fn two_overlapping_squares() {
        let (a, b) = (rect(0.0, 0.0, 10.0, 10.0, 3), rect(5.0, 0.0, 15.0, 10.0, 4));
        let l = [&a, &b];
        let u = combine(&l, BoolOp::Union, false);
        assert_eq!(u.len(), 1);
        assert!((net_area(&u) - 150.0).abs() < 0.01);
        assert_eq!(
            u[0].first_operation(),
            crate::ids::OperationId::from_wire(3)
        );
        assert!((net_area(&combine(&l, BoolOp::Intersect, false)) - 50.0).abs() < 0.01);
        let s = combine(&l, BoolOp::Subtract, false);
        assert!((net_area(&s) - 50.0).abs() < 0.01 && shapes_bbox(&s)[2] < 5.01);
        let sw = combine(&l, BoolOp::Subtract, true);
        assert!((net_area(&sw) - 50.0).abs() < 0.01 && shapes_bbox(&sw)[0] > 9.99);
        assert_eq!(
            sw[0].first_operation(),
            crate::ids::OperationId::from_wire(4),
            "the result belongs to the base shape's operation"
        );
        let x = combine(&l, BoolOp::Exclude, false);
        assert_eq!(x.len(), 2);
        assert!(
            (x.iter().map(|l| clip::area(&l.path()).abs()).sum::<f64>() / (S * S) - 100.0).abs()
                < 0.01
        );
    }
    fn shapes_bbox(v: &[LoopData]) -> [f64; 4] {
        bbox_many(v.iter()).unwrap()
    }
    #[test]
    fn a_hole_stays_a_hole_and_separate_shapes_give_nothing() {
        let (a, b) = (rect(0.0, 0.0, 10.0, 10.0, 1), rect(3.0, 3.0, 6.0, 6.0, 1));
        let s = combine(&[&a, &b], BoolOp::Subtract, false);
        assert_eq!(s.len(), 2, "outline and hole");
        assert!((net_area(&s) - 91.0).abs() < 0.01);
        let far = rect(50.0, 50.0, 60.0, 60.0, 1);
        assert!(combine(&[&a, &far], BoolOp::Intersect, false).is_empty());
        assert_eq!(combine(&[&a, &far], BoolOp::Union, false).len(), 2);
        assert!(combine(&[&a], BoolOp::Union, false).is_empty());
        // three shapes: the base minus two cutters
        let (c1, c2) = (rect(0.0, 0.0, 4.0, 10.0, 1), rect(6.0, 0.0, 10.0, 10.0, 1));
        assert!((net_area(&combine(&[&a, &c1, &c2], BoolOp::Subtract, false)) - 20.0).abs() < 0.01);
    }
}

#[cfg(test)]
mod offset_tests {
    use super::*;
    use crate::shapes::*;

    fn area(l: &LoopData) -> f64 {
        crate::clip::area(&l.path()).abs() / (S * S)
    }

    #[test]
    fn grow_and_shrink_a_rectangle() {
        let r = new_rect(
            [0.0, 0.0],
            [20.0, 10.0],
            0.0,
            crate::ids::OperationId::from_wire(3),
        );
        let g = offset_loop(&r, 2.0);
        assert_eq!(g.len(), 1);
        assert_eq!(
            g[0].first_operation(),
            crate::ids::OperationId::from_wire(3)
        );
        let b = bbox(&g[0]).unwrap();
        assert!(
            (b[0] + 2.0).abs() < 0.02
                && (b[1] + 2.0).abs() < 0.02
                && (b[2] - 22.0).abs() < 0.02
                && (b[3] - 12.0).abs() < 0.02,
            "{b:?}"
        );
        // rounded corners: area = w*h + perimeter*d + pi*d^2
        let expect = 200.0 + 60.0 * 2.0 + std::f64::consts::PI * 4.0;
        assert!(
            (area(&g[0]) - expect).abs() < 0.5,
            "{} vs {expect}",
            area(&g[0])
        );
        let s = offset_loop(&r, -2.0);
        assert_eq!(s.len(), 1);
        let b = bbox(&s[0]).unwrap();
        assert!(
            (b[0] - 2.0).abs() < 0.02 && (b[3] - 8.0).abs() < 0.02,
            "{b:?}"
        );
        assert!((area(&s[0]) - 16.0 * 6.0).abs() < 0.2);
        // too far inward: nothing is left
        assert!(offset_loop(&r, -6.0).is_empty());
        assert!(!is_rect(&g[0]) && g[0].cr.is_none());
    }

    #[test]
    fn rotating_a_selection_takes_its_manual_tabs_along() {
        let mut d = blank_project().data;
        let tool = d.tools[0].id.clone();
        let mut p = default_op_params(&tool);
        p.tabs = true;
        d.oid = 1;
        with_fresh_ids(&mut d, |d| {
            d.loops.push(new_rect(
                [0.0, 0.0],
                [40.0, 20.0],
                0.0,
                crate::ids::OperationId::from_wire(1),
            ))
        });
        let id = d.loops[0].id;
        // one tab on the right edge of the rectangle
        let tab = tab_anchor(&d.loops, id, [40.0, 10.0]).unwrap();
        p.tab_pts = Some(vec![tab]);
        d.ops.push(Operation {
            name: String::new(),
            id: crate::ids::OperationId::from_wire(1).unwrap(),
            p,
        });
        let sel: Selection = [id].into_iter().collect();
        let t0 = tab_positions(&d.loops, &d.ops, &sel);
        assert_eq!(t0.len(), 1);
        assert!((t0[0].2[0] - 40.0).abs() < 1e-6 && (t0[0].2[1] - 10.0).abs() < 1e-6);
        // 90 degrees about the centre (20, 10): the right edge becomes the top edge, the tab at (20, 30)
        rotate_selection(&mut d.loops, &mut d.ops, &sel, [20.0, 10.0], 90.0, &t0);
        let b = bbox(&d.loops[0]).unwrap();
        assert!((b[2] - b[0] - 20.0).abs() < 1e-3 && (b[3] - b[1] - 40.0).abs() < 1e-3);
        let t1 = tab_positions(&d.loops, &d.ops, &sel);
        assert_eq!(t1.len(), 1);
        assert!(
            (t1[0].2[0] - 20.0).abs() < 1e-3 && (t1[0].2[1] - 30.0).abs() < 1e-3,
            "{:?}",
            t1[0].2
        );
    }

    #[test]
    fn circles_and_open_shapes() {
        let c = new_circle([0.0, 0.0], 10.0, crate::ids::OperationId::from_wire(1));
        let g = offset_loop(&c, 1.5);
        assert_eq!(g.len(), 1);
        for p in points(&g[0]) {
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 11.5).abs() < 0.03);
        }
        let open = new_poly(
            &[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]],
            false,
            crate::ids::OperationId::from_wire(1),
        )
        .unwrap();
        assert!(offset_loop(&open, 1.0).is_empty());
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;
    use crate::shapes::*;
    #[test]
    fn a_start_point_is_a_fraction_of_the_way_round_and_survives_moving() {
        let mut l = new_rect([0.0, 0.0], [40.0, 10.0], 0.0, None);
        let first = points(&l)[0];
        assert_eq!(
            point_at_fraction(&l, 0.0).map(|p| [p[0].round(), p[1].round()]),
            Some([first[0].round(), first[1].round()])
        );
        // half-way round a 40 x 10 rectangle is the opposite corner from the first point
        let half = point_at_fraction(&l, 0.5).unwrap();
        assert!(
            ((half[0] - first[0]).abs() - 40.0).abs() < 1e-6
                && ((half[1] - first[1]).abs() - 10.0).abs() < 1e-6,
            "{half:?} {first:?}"
        );
        let (f, q) = fraction_at(&l, [20.0, -3.0]).unwrap();
        assert!(
            (q[1] - 0.0).abs() < 1e-9 && (q[0] - 20.0).abs() < 1e-9,
            "the nearest point of the bottom edge: {q:?}"
        );
        let back = point_at_fraction(&l, f).unwrap();
        assert!((back[0] - 20.0).abs() < 1e-6 && back[1].abs() < 1e-6);
        translate(&mut l, 100.0, 50.0);
        let moved = point_at_fraction(&l, f).unwrap();
        assert!(
            (moved[0] - 120.0).abs() < 1e-6 && (moved[1] - 50.0).abs() < 1e-6,
            "it moved with the shape: {moved:?}"
        );
        assert!(point_at_fraction(&new_point([0.0, 0.0], None), 0.3).is_none());
        assert!(point_at_fraction(
            &new_poly(&[[0.0, 0.0], [10.0, 0.0]], false, None).unwrap(),
            0.3
        )
        .is_none());
    }

    fn start_pt(l: &LoopData) -> [f64; 2] {
        point_at_fraction(l, l.start.expect("a start point is set"))
            .expect("a closed shape has a start point")
    }

    /// The start lands on the exact mirrored point and keeps its relative position on the outline.
    fn check_mirrored_start(l: &LoopData, want: [f64; 2]) {
        let got = start_pt(l);
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "start moved to {got:?}, the mirror of the original is {want:?}"
        );
        let f = l.start.expect("the start point is kept");
        let (again, _) = fraction_at(l, got).expect("the start still lies on the outline");
        assert!(
            (again - f).abs() < 1e-9,
            "the start keeps its relative position: {again} vs {f}"
        );
    }

    #[test]
    fn a_square_start_mirrors_in_both_directions() {
        let mk = || {
            let mut l = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
            l.start = Some(0.17);
            l
        };
        let before = start_pt(&mk());
        let mut l = mk();
        mirror_x(&mut l, 50.0);
        check_mirrored_start(&l, [2.0 * 50.0 - before[0], before[1]]);
        let mut l = mk();
        mirror_y(&mut l, 50.0);
        check_mirrored_start(&l, [before[0], 2.0 * 50.0 - before[1]]);
    }

    #[test]
    fn a_rounded_rectangle_start_mirrors_in_both_directions() {
        let mk = || {
            let mut l = new_rect([0.0, 0.0], [60.0, 40.0], 8.0, None);
            l.start = Some(0.31);
            l
        };
        let before = start_pt(&mk());
        let mut l = mk();
        mirror_x(&mut l, 30.0);
        check_mirrored_start(&l, [2.0 * 30.0 - before[0], before[1]]);
        let mut l = mk();
        mirror_y(&mut l, 20.0);
        check_mirrored_start(&l, [before[0], 2.0 * 20.0 - before[1]]);
    }

    #[test]
    fn an_irregular_polygon_start_mirrors_in_both_directions() {
        let mk = || {
            let mut l = new_poly(
                &[
                    [0.0, 0.0],
                    [30.0, 0.0],
                    [33.0, 12.0],
                    [18.0, 7.0],
                    [9.0, 25.0],
                    [-4.0, 10.0],
                ],
                true,
                None,
            )
            .unwrap();
            l.start = Some(0.42);
            l
        };
        let before = start_pt(&mk());
        let mut l = mk();
        mirror_x(&mut l, 5.0);
        check_mirrored_start(&l, [2.0 * 5.0 - before[0], before[1]]);
        let mut l = mk();
        mirror_y(&mut l, 5.0);
        check_mirrored_start(&l, [before[0], 2.0 * 5.0 - before[1]]);
    }
}
