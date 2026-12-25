use crate::ids::OperationId;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::model::{Job, LoopData, ProjectData, ProjectFile, Stock, Tool};

use super::{loop_from, to_i};

/// Rounded rectangle outline. Returns the points and the corner radius that was actually used
/// (clamped to half the shorter side).
pub fn rounded_rect(a: [f64; 2], b: [f64; 2], r: f64) -> (Vec<[f64; 2]>, f64) {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let r = r.max(0.0).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0);
    if r < 1e-6 {
        return (vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], 0.0);
    }
    let n = ((r * FRAC_PI_2 / 0.2).ceil() as usize).clamp(4, 64);
    let mut p = Vec::new();
    for (cx, cy, s) in [
        (x1 - r, y0 + r, -FRAC_PI_2),
        (x1 - r, y1 - r, 0.0),
        (x0 + r, y1 - r, FRAC_PI_2),
        (x0 + r, y0 + r, PI),
    ] {
        for i in 0..=n {
            let t = s + FRAC_PI_2 * i as f64 / n as f64;
            p.push([cx + r * t.cos(), cy + r * t.sin()]);
        }
    }
    (p, r)
}

pub fn new_rect(a: [f64; 2], b: [f64; 2], r: f64, op: Option<OperationId>) -> LoopData {
    let (p, used) = rounded_rect(a, b, r);
    let mut l = loop_from(&p, true, op);
    l.rc = Some(used);
    l
}

/// The exact circle the Circle tool draws (native curves CV2d increment 4): a native shape of two half arcs
/// ([`crate::curve::Contour::circle_of`]) with its derived points, no `cr` mark; `None` for a radius it cannot have. The
/// preview draws it and `commands::curves::add_circle` adds the same contour.
pub fn circle_shape(c: [f64; 2], r: f64) -> Option<LoopData> {
    let mut l = LoopData::default();
    let k = crate::curve::Contour::circle_of(c, r).ok()?;
    l.set_native(k, None).ok()?;
    Some(l)
}

/// Whether the box `a`–`b` is square, so that the Ellipse tool's shape in it is a circle (as [`new_ellipse`] marks it).
pub fn box_is_square(a: [f64; 2], b: [f64; 2]) -> bool {
    let (rx, ry) = ((b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0);
    (rx - ry).abs() <= 1e-6 * rx.max(ry).max(1e-9)
}

pub fn new_ellipse(a: [f64; 2], b: [f64; 2], op: Option<OperationId>) -> LoopData {
    let (cx, cy) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
    let (rx, ry) = ((b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0);
    let per = PI * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).sqrt());
    let n = ((per / 0.2).ceil() as usize).clamp(32, 2000);
    let p: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let t = TAU * i as f64 / n as f64;
            [cx + rx * t.cos(), cy + ry * t.sin()]
        })
        .collect();
    let mut l = loop_from(&p, true, op);
    l.el = Some(1.0);
    if box_is_square(a, b) {
        l.cr = Some(1.0);
    }
    l
}

/// A regular polygon (`inner` = None) or a star (`inner` = Some(ratio of the inner to the outer radius)).
/// `c` is the centre, `r` the outer radius and `angle` the direction of the first corner in radians.
pub fn new_polygon(
    c: [f64; 2],
    r: f64,
    angle: f64,
    sides: usize,
    inner: Option<f64>,
    op: Option<OperationId>,
) -> Option<LoopData> {
    let n = sides.clamp(3, 200);
    if r < 1e-6 {
        return None;
    }
    let mut p: Vec<[f64; 2]> = Vec::new();
    for k in 0..n {
        let a = angle + 2.0 * PI * k as f64 / n as f64;
        p.push([c[0] + r * a.cos(), c[1] + r * a.sin()]);
        if let Some(q) = inner {
            let b = a + PI / n as f64;
            let ri = r * q.clamp(0.05, 0.98);
            p.push([c[0] + ri * b.cos(), c[1] + ri * b.sin()]);
        }
    }
    Some(loop_from(&p, true, op))
}

/// A drill point: a tiny octagon (0.4 mm across) flagged as a point. Moves, copies and arrays like any shape.
pub fn new_point(c: [f64; 2], op: Option<OperationId>) -> LoopData {
    let p: Vec<[f64; 2]> = (0..8)
        .map(|k| {
            let a = 2.0 * PI * k as f64 / 8.0;
            [c[0] + 0.2 * a.cos(), c[1] + 0.2 * a.sin()]
        })
        .collect();
    let mut l = loop_from(&p, true, op);
    l.pt = Some(1.0);
    l
}

/// `n` drill points evenly spaced on a circle of radius `r` around `c`; the first at `angle` (radians).
/// `sweep` is how far round the circle they go, in degrees (counter-clockwise; negative = clockwise):
/// 360 or more is the full circle, anything less puts the last hole at the end of the arc.
pub fn bolt_circle(
    c: [f64; 2],
    r: f64,
    angle: f64,
    n: usize,
    sweep: f64,
    op: Option<OperationId>,
) -> Vec<LoopData> {
    let n = n.clamp(1, 200);
    if r < 1e-6 {
        return vec![];
    }
    let full = sweep.abs() >= 360.0 - 1e-9;
    let sw = if full {
        2.0 * PI * if sweep < 0.0 { -1.0 } else { 1.0 }
    } else {
        sweep.to_radians()
    };
    let steps = if full || n < 2 {
        n as f64
    } else {
        (n - 1) as f64
    };
    (0..n)
        .map(|k| {
            let a = angle + sw * k as f64 / steps;
            new_point([c[0] + r * a.cos(), c[1] + r * a.sin()], op)
        })
        .collect()
}

/// A grid of drill points filling the box between two corners, `cols` x `rows`, edges included.
/// A single column or row sits on the first corner's line.
pub fn point_grid(
    a: [f64; 2],
    b: [f64; 2],
    cols: usize,
    rows: usize,
    op: Option<OperationId>,
) -> Vec<LoopData> {
    let (cols, rows) = (cols.clamp(1, 100), rows.clamp(1, 100));
    let step = |from: f64, to: f64, n: usize, k: usize| {
        if n < 2 {
            from
        } else {
            from + (to - from) * k as f64 / (n - 1) as f64
        }
    };
    let mut v = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            v.push(new_point(
                [step(a[0], b[0], cols, i), step(a[1], b[1], rows, j)],
                op,
            ));
        }
    }
    v
}

pub fn is_point(l: &LoopData) -> bool {
    l.pt.is_some()
}

pub fn new_circle(c: [f64; 2], r: f64, op: Option<OperationId>) -> LoopData {
    new_ellipse([c[0] - r, c[1] - r], [c[0] + r, c[1] + r], op)
}

/// Open or closed polyline. Consecutive duplicate points are dropped; returns None when
/// fewer than two distinct points remain (or fewer than three for a closed shape).
pub fn new_poly(pts: &[[f64; 2]], closed: bool, op: Option<OperationId>) -> Option<LoopData> {
    let mut v: Vec<[f64; 2]> = Vec::new();
    for p in pts {
        if v.last() != Some(p) {
            v.push(*p);
        }
    }
    if v.len() < 2 {
        return None;
    }
    let closed = closed && v.len() > 2;
    Some(loop_from(&v, closed, op))
}

/// The circle through the points of an outline (x, y pairs in µm): its centre and radius in mm, by a least-squares fit, so the
/// result does not depend on where the outline's points happen to sit. `None` when the points are not on one circle within
/// `tol` mm.
pub fn fit_circle(pts: &[i64], tol: f64) -> Option<([f64; 2], f64)> {
    let n = pts.len() / 2;
    if n < 3 {
        return None;
    }
    let p: Vec<[f64; 2]> = pts
        .chunks_exact(2)
        .map(|q| [q[0] as f64 / 1000.0, q[1] as f64 / 1000.0])
        .collect();
    // about the mean, so the sums stay small far from the origin
    let m = p.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]);
    let m = [m[0] / n as f64, m[1] / n as f64];
    let (mut suu, mut suv, mut svv, mut suuu, mut svvv, mut suvv, mut svuu) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for q in &p {
        let (u, v) = (q[0] - m[0], q[1] - m[1]);
        suu += u * u;
        suv += u * v;
        svv += v * v;
        suuu += u * u * u;
        svvv += v * v * v;
        suvv += u * v * v;
        svuu += v * u * u;
    }
    let det = suu * svv - suv * suv;
    if !(det.abs() > 1e-12) {
        return None;
    }
    let (bu, bv) = ((suuu + suvv) / 2.0, (svvv + svuu) / 2.0);
    let (uc, vc) = ((bu * svv - bv * suv) / det, (bv * suu - bu * suv) / det);
    let r = (uc * uc + vc * vc + (suu + svv) / n as f64).sqrt();
    let c = [m[0] + uc, m[1] + vc];
    let round = p
        .iter()
        .all(|q| ((q[0] - c[0]).hypot(q[1] - c[1]) - r).abs() <= tol);
    (r.is_finite() && round).then_some((c, r))
}

/// The circle an imported closed outline (points in mm) draws, if it draws one: at least 16 points that go round its
/// centre once, no two further apart than half the radius, all on one circle within half a thousandth of the radius (a
/// circle written as four Bézier curves is that round) and no less than 5 µm. A polygon with few corners is not a circle.
pub fn drawn_circle(pts: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    if pts.len() < 16 {
        return None;
    }
    let flat: Vec<i64> = pts.iter().flat_map(|p| [to_i(p[0]), to_i(p[1])]).collect();
    // a loose first fit finds the radius the tolerance depends on
    let (_, r0) = fit_circle(&flat, f64::INFINITY)?;
    let (c, r) = fit_circle(&flat, (5e-4 * r0).max(0.005))?;
    if !(r > 0.0) {
        return None;
    }
    let mut turn = 0.0;
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        if (q[0] - p[0]).hypot(q[1] - p[1]) > 0.5 * r {
            return None;
        }
        let (a, b) = ([p[0] - c[0], p[1] - c[1]], [q[0] - c[0], q[1] - c[1]]);
        turn += (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
    }
    ((turn.abs() - TAU).abs() < 0.01).then_some((c, r))
}

/// A circle: a legacy drawn circle (its `cr` mark), or a native shape whose segments are all arcs of one circle
/// ([`crate::curve::Contour::circle`]), as the Circle tool draws since native curves CV2d increment 4.
pub fn is_circle(l: &LoopData) -> bool {
    l.cr.is_some_and(|v| v != 0.0) || l.native().is_some_and(|n| n.contour().circle().is_some())
}

pub fn is_rect(l: &LoopData) -> bool {
    l.rc.is_some()
}

/// Rectangle/ellipse corners from a pointer drag. Shift makes equal axes; Alt mirrors about the start.
pub fn drag_corners(
    a: [f64; 2],
    mut b: [f64; 2],
    square: bool,
    centre: bool,
) -> ([f64; 2], [f64; 2]) {
    if square {
        let d = [b[0] - a[0], b[1] - a[1]];
        let m = d[0].abs().max(d[1].abs());
        b = [
            a[0] + if d[0] < 0.0 { -m } else { m },
            a[1] + if d[1] < 0.0 { -m } else { m },
        ];
    }
    (
        if centre {
            [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]]
        } else {
            a
        },
        b,
    )
}

pub fn seed_tools() -> Vec<Tool> {
    crate::toollib::seed_tools()
}

pub fn blank_project() -> ProjectFile {
    ProjectFile {
        app: "patio-cnc".into(),
        v: crate::persistence::CURRENT_VERSION,
        name: "Untitled".into(),
        data: ProjectData {
            stock: Stock {
                w: 200.0,
                h: 150.0,
                t: 12.0,
                mat: "wood".into(),
                cut: String::new(),
                zr: "ll".into(),
                // the bed: a wrong Z zero then leaves the tool in the air above the stock, not in it
                zm: crate::modes::ZZero::Height.wire().into(),
                zh: 0.0,
                name: String::new(),
            },
            job: Job {
                safe: 5.0,
                ..Job::default()
            },
            machine: None,
            ops: vec![],
            tools: seed_tools(),
            loops: vec![],
            groups: vec![],
            clamps: vec![],
            sheets: vec![],
            backdrop: None,
            relief: None,
            notes: String::new(),
            act: None,
            oid: 0,
            hidden_ops: vec![],
            layers: vec![],
            active_layer: crate::ids::LayerId::FIRST,
            arrays: vec![],
            parts: vec![],
            instances: vec![],
            cut_order: vec![],
            sid: 0,
            opened: None,
        },
    }
}

#[cfg(test)]
mod point_tests {
    use super::super::*;
    use super::OperationId;
    use std::collections::BTreeSet;

    fn set(v: &[usize]) -> BTreeSet<usize> {
        v.iter().copied().collect()
    }

    #[test]
    fn move_insert_delete() {
        let mut l = new_rect([0.0, 0.0], [10.0, 10.0], 0.0, OperationId::from_wire(1));
        assert_eq!(points(&l).len(), 4);
        move_points(&mut l, &set(&[2]), 3.0, -1.0);
        assert!(
            l.rc.is_none(),
            "editing a point makes the rectangle a polygon"
        );
        let p = points(&l);
        assert!((p[2][0] - 13.0).abs() < 1e-9 && (p[2][1] - 9.0).abs() < 1e-9);
        // add a point on the first edge (0,0)-(10,0)
        let i = insert_point(&mut l, [4.0, 0.2], 0.5).unwrap();
        assert_eq!(i, 1);
        let p = points(&l);
        assert_eq!(p.len(), 5);
        assert!((p[1][0] - 4.0).abs() < 1e-9 && p[1][1].abs() < 1e-9);
        assert!(
            insert_point(&mut l, [4.0, 3.0], 0.5).is_none(),
            "too far from any edge"
        );
        assert!(delete_points(&mut l, &set(&[1])));
        assert_eq!(points(&l).len(), 4);
        // a closed shape keeps at least three points
        assert!(delete_points(&mut l, &set(&[0])));
        assert!(!delete_points(&mut l, &set(&[0])));
        assert_eq!(points(&l).len(), 3);
    }

    #[test]
    fn insert_on_the_closing_edge() {
        let mut l = new_rect([0.0, 0.0], [10.0, 10.0], 0.0, OperationId::from_wire(1));
        let i = insert_point(&mut l, [0.1, 5.0], 0.5).unwrap(); // edge (0,10)-(0,0)
        assert_eq!(i, 4);
        assert_eq!(points(&l).len(), 5);
    }

    #[test]
    fn simplify_removes_collinear_points_and_keeps_corners() {
        let mut pts = vec![];
        for i in 0..=10 {
            pts.push([i as f64, 0.0]);
        }
        for i in 1..=10 {
            pts.push([10.0, i as f64]);
        }
        for i in (0..10).rev() {
            pts.push([i as f64, 10.0]);
        }
        for i in (1..10).rev() {
            pts.push([0.0, i as f64]);
        }
        let mut l = new_poly(&pts, true, OperationId::from_wire(1)).unwrap();
        let (before, after) = simplify(&mut l, 0.01);
        assert_eq!(before, 40);
        assert_eq!(after, 4);
        let b = bbox(&l).unwrap();
        assert_eq!(b, [0.0, 0.0, 10.0, 10.0]);
        // open polyline
        let mut o = new_poly(
            &[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 2.0]],
            false,
            OperationId::from_wire(1),
        )
        .unwrap();
        assert_eq!(simplify(&mut o, 0.01), (4, 3));
    }

    #[test]
    fn simplify_a_circle_keeps_its_shape() {
        let mut l = new_circle([0.0, 0.0], 20.0, OperationId::from_wire(1));
        let (before, after) = simplify(&mut l, 0.05);
        assert!(after < before && after >= 8, "{before} -> {after}");
        for p in points(&l) {
            assert!(((p[0] * p[0] + p[1] * p[1]).sqrt() - 20.0).abs() < 0.05);
        }
    }
}

#[cfg(test)]
mod drag_tests {
    use super::super::*;

    #[test]
    fn drawing_modifiers_keep_centre_and_proportions() {
        for end in [[14.0, 22.0], [6.0, 18.0], [14.0, 18.0], [6.0, 22.0]] {
            for square in [false, true] {
                let (a, b) = drag_corners([10.0, 20.0], end, square, true);
                assert_eq!([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0], [10.0, 20.0]);
                if square {
                    assert_eq!((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                }
                assert_eq!(
                    drag_corners([10.0, 20.0], end, square, false).0,
                    [10.0, 20.0]
                );
            }
        }
    }
}
