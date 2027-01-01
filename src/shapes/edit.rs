//! Shape transforms, corner rounding, point editing, simplification, offset, and boolean combine.

use crate::curve::primitive::PrimitiveValue;
use crate::ids::ObjectId;
use crate::model::native::affine;
use crate::selection::Selection;

use crate::model::*;

use super::construct::{new_point, rounded_rect};
use super::drawn::{line_nodes, set_line_nodes};
use super::ops::{as_copy, tabs_to_copy};
use super::places::moved;
use super::query::{bbox, bbox_many, points};
use super::{to_i, S};

/// Move a shape by `dx`, `dy` (mm); a native one (CV2a) by its contour.
pub fn translate(l: &mut LoopData, dx: f64, dy: f64) {
    if l.transform_native(&affine(1.0, 0.0, 0.0, 1.0, dx, dy), false) {
        return;
    }
    l.drop_native();
    let (ix, iy) = (to_i(dx), to_i(dy));
    for c in l.pts.moving().chunks_exact_mut(2) {
        c[0] += ix;
        c[1] += iy;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CornerKind {
    Fillet,
    Chamfer,
}

/// Rotate about a point (mm), counter-clockwise in degrees. A rotated rectangle or ellipse is no longer
/// axis-aligned, so it becomes a plain polygon; a circle stays a circle.
pub fn rotate_about(l: &mut LoopData, cx: f64, cy: f64, deg: f64) {
    let (sn, cs) = deg.to_radians().sin_cos();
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
    l.drop_native();
    for c in l.pts.moving().chunks_exact_mut(2) {
        let (x, y) = (c[0] as f64 / S - cx, c[1] as f64 / S - cy);
        c[0] = to_i(cx + x * cs - y * sn);
        c[1] = to_i(cy + x * sn + y * cs);
    }
    l.rc = None;
    l.el = None;
}

/// The start of the mirrored shape `l`, which was `was`: none when it has no start.
fn restart(l: &mut LoopData, was: Option<LoopData>) {
    l.start = was.and_then(|was| Some(moved(&was, l, was.start?)));
}

/// Mirror a shape left to right about the vertical line x = `cx` (mm). Keeps the shape's kind.
pub fn mirror_x(l: &mut LoopData, cx: f64) {
    let was = l.start.map(|_| l.clone());
    if l.transform_native(&affine(-1.0, 0.0, 0.0, 1.0, 2.0 * cx, 0.0), true) {
        restart(l, was);
        return;
    }
    l.drop_native();
    for c in l.pts.moving().chunks_exact_mut(2) {
        c[0] = to_i(2.0 * cx - c[0] as f64 / S);
    }
    // a mirrored loop runs the other way round; keep the original order of the points
    if l.pts.count() > 2 && l.closed() {
        l.pts.reverse();
    }
    restart(l, was);
}

/// Mirror a shape top to bottom about the horizontal line y = `cy` (mm).
pub fn mirror_y(l: &mut LoopData, cy: f64) {
    let was = l.start.map(|_| l.clone());
    if l.transform_native(&affine(1.0, 0.0, 0.0, -1.0, 0.0, 2.0 * cy), true) {
        restart(l, was);
        return;
    }
    l.drop_native();
    for c in l.pts.moving().chunks_exact_mut(2) {
        c[1] = to_i(2.0 * cy - c[1] as f64 / S);
    }
    if l.pts.count() > 2 && l.closed() {
        l.pts.reverse();
    }
    restart(l, was);
}

/// Scale about an anchor point (mm). Rectangles are rebuilt from their new bounding box so the
/// corner radius stays circular; a circle scaled non-uniformly becomes a plain ellipse.
pub fn scale_about(l: &mut LoopData, ax: f64, ay: f64, sx: f64, sy: f64) {
    // a native shape has no rectangle, circle or point mark to keep
    if l.transform_native(&affine(sx, 0.0, 0.0, sy, ax - sx * ax, ay - sy * ay), false) {
        return;
    }
    l.drop_native();
    for c in l.pts.moving().chunks_exact_mut(2) {
        c[0] = to_i(ax + (c[0] as f64 / S - ax) * sx);
        c[1] = to_i(ay + (c[1] as f64 / S - ay) * sy);
    }
    if let Some(rc) = l.rc {
        if let Some(b) = bbox(l) {
            let (p, used) = rounded_rect([b[0], b[1]], [b[2], b[3]], rc * sx.abs().min(sy.abs()));
            redraw_rect(l, &p, true);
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
            l.pts.redrawn(point.pts.to_vec());
        }
    }
}

/// The corners `p` of a rectangle for the points of `l`. A rectangle that was turned or mirrored begins at another corner or runs the
/// other way than one that is drawn: each point stays the one it is nearest to. Round corners of another radius can have more points or
/// fewer. Each still begins and ends where it did when the rectangle was `resized`; otherwise its sides are where they were, and only
/// the corners are others.
fn redraw_rect(l: &mut LoopData, p: &[[f64; 2]], resized: bool) {
    let xy: Vec<[i64; 2]> = p.iter().map(|q| [to_i(q[0]), to_i(q[1])]).collect();
    let old = l.pts.as_chunks::<2>().0;
    let (n, m) = (xy.len(), old.len());
    let same = n == m;
    if n < 4 || !same && (!resized || n.min(m) < 8 || m % 4 > 0) {
        l.pts.redrawn(xy.concat());
        return;
    }
    // the points to go by: where each corner begins and ends, unless there are as many
    let ends = |n: usize| (0..4).flat_map(move |c| [c * (n / 4), (c + 1) * (n / 4) - 1]);
    let nodes: Vec<(usize, usize)> = match same {
        true => (0..n).map(|k| (k, k)).collect(),
        false => ends(m).zip(ends(n)).collect(),
    };
    let at = |k: usize, first: usize, back: bool| (first + if back { n - k } else { k }) % n;
    let off = |first: usize, back: bool| -> f64 {
        let gap = |&(j, k): &(usize, usize)| {
            let (a, b) = (old[j], xy[at(k, first, back)]);
            (a[0] - b[0]).abs() as f64 + (a[1] - b[1]).abs() as f64
        };
        nodes.iter().map(gap).sum()
    };
    let all = (0..4).flat_map(|c| [(c * (n / 4), false), ((c * (n / 4) + n - 1) % n, true)]);
    let best = all.min_by(|a, b| off(a.0, a.1).total_cmp(&off(b.0, b.1)));
    let (first, back) = best.unwrap_or((0, false));
    let xy: Vec<i64> = (0..n).flat_map(|k| xy[at(k, first, back)]).collect();
    match same {
        true => l.pts.redrawn(xy),
        false => l.pts = l.pts.made_again(xy, nodes, false),
    }
}

/// Change a rectangle's corner radius, keeping its size and place.
pub fn set_corner_radius(l: &mut LoopData, r: f64) {
    let p = l
        .primitive()
        .and_then(|p| p.with(PrimitiveValue::Radius(r.max(0.0))));
    if p.is_some_and(|p| l.set_primitive(p).is_ok()) {
        return;
    }
    if l.rc.is_none() {
        return;
    }
    if let Some(b) = bbox(l) {
        let (p, used) = rounded_rect([b[0], b[1]], [b[2], b[3]], r);
        redraw_rect(l, &p, false);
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
    let m = affine(sx, 0.0, 0.0, sy, new[0] - sx * old[0], new[1] - sy * old[1]);
    for l in ls.iter_mut() {
        if l.transform_native(&m, false) {
            continue;
        }
        scale_about(l, old[0], old[1], sx, sy);
        translate(l, new[0] - old[0], new[1] - old[1]);
    }
}

/// Forget that this was a rectangle or an ellipse: after a point is edited it is a plain polygon.
pub fn make_polygon(l: &mut LoopData) {
    // a point edit makes a polyline of a native shape too (CV2a): its current points stay, its contour goes
    l.drop_native();
    l.fillet = None;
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
    // the points of a curve shape are nodes of its polyline from here on
    l.drop_native();
    let pts = l.pts.moving();
    for &i in idx {
        if let Some(c) = pts.get_mut(2 * i..2 * i + 2) {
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
    make_polygon(l);
    l.pts.insert(i + 1, [to_i(q[0]), to_i(q[1])]);
    Some(i + 1)
}

/// Deletes the points with these indices, unless that would leave too few. Returns whether it did.
pub fn delete_points(l: &mut LoopData, idx: &std::collections::BTreeSet<usize>) -> bool {
    let n = l.pts.len() / 2;
    let del = idx.iter().filter(|&&i| i < n).count();
    if del == 0 || n - del < min_points(l) {
        return false;
    }
    make_polygon(l);
    let kept: Vec<usize> = (0..n).filter(|k| !idx.contains(k)).collect();
    l.pts.keep(&kept);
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
/// Returns (points before, points after). A shape that changes becomes a plain polygon; a curve shape of straight lines alone stays
/// one, and one with arcs or curves is left as it is.
pub fn simplify(l: &mut LoopData, tol: f64) -> (usize, usize) {
    let nodes = line_nodes(l);
    let curve = l.native().map(|n| n.contour().node_count());
    let pts = nodes.unwrap_or_else(|| points(l));
    let n = curve.unwrap_or(pts.len());
    if pts.len() != n || n <= min_points(l) {
        return (n, n);
    }
    let stay = simplified(&pts, l.closed(), tol);
    let kept: Vec<[f64; 2]> = stay.iter().map(|&k| pts[k]).collect();
    if kept.len() < min_points(l) || kept.len() == n {
        return (n, n);
    }
    if curve.is_some() {
        let done = set_line_nodes(l, &kept);
        return (n, if done { kept.len() } else { n });
    }
    make_polygon(l);
    l.pts.keep(&stay);
    (n, kept.len())
}

/// Which points of a path [`simplify`] keeps.
fn simplified(pts: &[[f64; 2]], closed: bool, tol: f64) -> Vec<usize> {
    let n = pts.len();
    let mut keep = vec![false; n];
    if closed {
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
        dp_keep(pts, tol, &mut keep);
    }
    (0..n).filter(|&k| keep[k]).collect()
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
            lay: list[0].lay,
            fj: None,
            pts: Points::new(p.iter().flat_map(|q| [q[0], q[1]]).collect()),
            ..Default::default()
        })
        .collect()
}

/// Rotate the shapes whose ids are in `sel` about `pivot` (mm, counter-clockwise degrees).
pub fn rotate_selection(loops: &mut [LoopData], sel: &Selection, pivot: [f64; 2], deg: f64) {
    for l in loops.iter_mut().filter(|l| sel.contains(&l.id)) {
        rotate_about(l, pivot[0], pivot[1], deg);
    }
}

/// Mirror the shapes whose ids are in `sel` about the centre of their joint bounding box: `left_right` flips them left to right (about a
/// vertical line), otherwise top to bottom. Manual tabs go with their shapes.
/// Returns false when the selection has nothing to mirror.
pub fn mirror_selection(
    loops: &mut [LoopData],
    ops: &mut [Operation],
    sel: &Selection,
    left_right: bool,
) -> bool {
    let Some(b) = bbox_many(loops.iter().filter(|l| sel.contains(&l.id))) else {
        return false;
    };
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    mirror_selection_about(loops, ops, sel, left_right, c)
}

/// [`mirror_selection`] about `c`, for shapes that are mirrored together with something else.
pub fn mirror_selection_about(
    loops: &mut [LoopData],
    ops: &mut [Operation],
    sel: &Selection,
    left_right: bool,
    c: [f64; 2],
) -> bool {
    let mut any = false;
    for l in loops.iter_mut().filter(|l| sel.contains(&l.id)) {
        any = true;
        let old = l.clone();
        mirror_about(l, left_right, if left_right { c[0] } else { c[1] });
        let tabs = ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut());
        for t in tabs.flatten().filter(|t| t.s == old.id) {
            t.place = moved(&old, l, t.place);
        }
    }
    any
}

/// Mirrors `l` about the vertical line at `at`, or the horizontal one.
fn mirror_about(l: &mut LoopData, left_right: bool, at: f64) {
    if left_right {
        mirror_x(l, at)
    } else {
        mirror_y(l, at)
    }
}

/// Mirror-copy: copies of the shapes whose ids are in `sel`, mirrored beside them, and their new ids (which become the selection).
/// `left_right` mirrors about a vertical line `gap / 2` beyond the selection's right edge, otherwise about a horizontal line `gap / 2`
/// above its top edge, so the copy sits `gap` mm from the original and never overlaps it. The copies keep their operations, layer and
/// start points, and their manual tabs. A mirrored copy of a placed text is loose shapes: its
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
    mirror_copy_selection_at(d, sel, left_right, mirror_copy_axis(b, left_right, gap))
}

/// The line a mirror-copy of what is in the box `b` is mirrored about: `gap / 2` beyond its right edge or its top edge.
pub fn mirror_copy_axis(b: [f64; 4], left_right: bool, gap: f64) -> f64 {
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    (if left_right { b[2] } else { b[3] }) + gap / 2.0
}

/// [`mirror_copy_selection`] about the line `axis`, for shapes that are copied together with something else; the caller has checked
/// that the selection can be copied.
pub fn mirror_copy_selection_at(
    d: &mut ProjectData,
    sel: &Selection,
    left_right: bool,
    axis: f64,
) -> Vec<ObjectId> {
    let copies: Vec<(crate::ids::ObjectId, LoopData)> = crate::ids::positions(d, sel)
        .into_iter()
        .map(|i| {
            let orig = d.loops[i].id;
            let mut l = d.loops[i].clone();
            as_copy(&mut l);
            l.grp = None;
            mirror_about(&mut l, left_right, axis);
            (orig, l)
        })
        .collect();
    let mut fresh = Vec::with_capacity(copies.len());
    for (orig, mut l) in copies {
        l.id = crate::ids::fresh(d);
        if let Some(from) = d.loops.iter().find(|o| o.id == orig) {
            tabs_to_copy(&mut d.ops, from, &l);
        }
        fresh.push(l.id);
        d.loops.push(l);
    }
    fresh
}

#[cfg(test)]
mod mirror_copy_tests {
    use super::*;
    use crate::shapes::places::{point_at, start_point};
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
        d.loops[0].start = crate::shapes::places::round(&d.loops[0], 0.3);
        let sel: Selection = [d.loops[0].id, d.loops[1].id].into_iter().collect();
        add_operation(&mut d, &sel, crate::opkind::OpKind::Outside).unwrap();
        let op = crate::ids::OperationId::from_wire(d.oid).unwrap();
        let s = d.loops[0].id;
        let o = d.ops.iter_mut().find(|o| o.id == op).unwrap();
        o.p.tabs = true;
        o.p.tab_pts = Some(vec![
            TabPt {
                s,
                place: crate::model::Place::new(1, 0.1),
            },
            TabPt {
                s,
                place: crate::model::Place::new(2, 0.6),
            },
        ]);
        (d, sel, op)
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
            assert!(near(
                start_point(l).unwrap(),
                m(start_point(&d.loops[0]).unwrap())
            ));
            // operations and layer
            assert!(l.uses_operation(op) && c.uses_operation(op));
            assert_eq!(l.lay, d.loops[0].lay);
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
            for (t, was) in copied.iter().zip(&tabs) {
                let at = |l, t: &TabPt| point_at(l, &t.place).unwrap().0;
                assert!(near(at(l, t), m(at(&d.loops[0], was))));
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
        assert!(g[0].ops.is_empty());
        assert_eq!(r.first_operation(), crate::ids::OperationId::from_wire(3));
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
        let at = |d: &crate::model::ProjectData| {
            let tabs = d.ops[0].p.tab_pts.as_ref().unwrap();
            assert_eq!(tabs.len(), 1);
            places::point_at(&d.loops[0], &tabs[0].place).unwrap().0
        };
        let t0 = at(&d);
        assert!((t0[0] - 40.0).abs() < 1e-6 && (t0[1] - 10.0).abs() < 1e-6);
        // 90 degrees about the centre (20, 10): the right edge becomes the top edge, the tab at (20, 30)
        rotate_selection(&mut d.loops, &sel, [20.0, 10.0], 90.0);
        let b = bbox(&d.loops[0]).unwrap();
        assert!((b[2] - b[0] - 20.0).abs() < 1e-3 && (b[3] - b[1] - 40.0).abs() < 1e-3);
        let t1 = at(&d);
        assert!(
            (t1[0] - 20.0).abs() < 1e-3 && (t1[1] - 30.0).abs() < 1e-3,
            "{t1:?}"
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
    fn a_start_point_is_a_place_on_the_outline_and_survives_moving() {
        let mut l = new_rect([0.0, 0.0], [40.0, 10.0], 0.0, None);
        let first = points(&l)[0];
        assert_eq!(
            places::point_round(&l, 0.0).map(|p| [p[0].round(), p[1].round()]),
            Some([first[0].round(), first[1].round()])
        );
        // half-way round a 40 x 10 rectangle is the opposite corner from the first point
        let half = places::point_round(&l, 0.5).unwrap();
        assert!(
            ((half[0] - first[0]).abs() - 40.0).abs() < 1e-6
                && ((half[1] - first[1]).abs() - 10.0).abs() < 1e-6,
            "{half:?} {first:?}"
        );
        l.start = places::nearest(&l, [20.0, -3.0]);
        let q = start_pt(&l);
        assert!(
            (q[1] - 0.0).abs() < 1e-9 && (q[0] - 20.0).abs() < 1e-9,
            "the nearest point of the bottom edge: {q:?}"
        );
        translate(&mut l, 100.0, 50.0);
        let moved = start_pt(&l);
        assert!(
            (moved[0] - 120.0).abs() < 1e-6 && (moved[1] - 50.0).abs() < 1e-6,
            "it moved with the shape: {moved:?}"
        );
        assert!(places::point_round(&new_point([0.0, 0.0], None), 0.3).is_none());
    }

    fn start_pt(l: &LoopData) -> [f64; 2] {
        places::start_point(l).expect("a closed shape has a start point")
    }

    /// The start lands on the exact mirrored point.
    fn check_mirrored_start(l: &LoopData, want: [f64; 2]) {
        let got = start_pt(l);
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "start moved to {got:?}, the mirror of the original is {want:?}"
        );
    }

    #[test]
    fn a_square_start_mirrors_in_both_directions() {
        let mk = || {
            let mut l = new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None);
            l.start = places::round(&l, 0.17);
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
            l.start = places::round(&l, 0.31);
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
            l.start = places::round(&l, 0.42);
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

    /// A mirrored rectangle runs from another corner than a drawn one: its sides stay the ones they were when it is resized.
    #[test]
    fn a_resized_rectangle_keeps_a_place_on_its_own_side() {
        for (radius, mirrored) in [(0.0, false), (0.0, true), (8.0, false), (8.0, true)] {
            let mut l = new_rect([0.0, 0.0], [60.0, 40.0], radius, None);
            if mirrored {
                mirror_x(&mut l, 30.0);
            }
            let at = [[24.0, 0.0], [60.0, 22.0], [24.0, 40.0], [0.0, 22.0]];
            let on = at.map(|p| places::nearest(&l, p).expect("a place"));
            let was = l.clone();
            scale_about(&mut l, 0.0, 0.0, 2.0, 2.0);
            for (p, place) in at.iter().zip(on) {
                let place = moved(&was, &l, place);
                let q = places::point_at(&l, &place).expect("on it").0;
                let off = (q[0] - 2.0 * p[0]).hypot(q[1] - 2.0 * p[1]);
                assert!(off < 0.01, "{radius} {mirrored} {p:?}: {q:?}");
            }
        }
    }
}
