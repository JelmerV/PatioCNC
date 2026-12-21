//! Offsetting a closed shape for the design tools (Offset, and Combine's helpers): a circle drawn as a curve exactly, any
//! other shape through the kernel, with the outer corners joined round, sharp (mitred) or bevelled.
use crate::clip::{BoolKind, OffsetJoin, Path};
use crate::curve::Contour;
use crate::model::LoopData;

use super::{CURVE_EDIT_TOL_MM, OFFSET_ARC_TOLERANCE, S};

/// A closed shape grown (`delta_mm` > 0) or shrunk (< 0) by a distance, with rounded outer corners.
/// May give several shapes (a shape pinched in two) or none (shrunk out of existence). Open shapes give none.
pub fn offset_loop(l: &LoopData, delta_mm: f64) -> Vec<LoopData> {
    offset_loop_with_join(l, delta_mm, OffsetJoin::Round)
}

/// Like [`offset_loop`], with the chosen outer-corner [`OffsetJoin`]. A circle drawn as a curve has no corner, so every join
/// gives the same exact concentric circle. Another curved shape gets its sharp or bevelled corners only where its curve has
/// a corner (a node where the tangent turns); along the curve between them the offset is the round one, as fine as an
/// operation's walls ([`CURVE_EDIT_TOL_MM`]), not a mitre or bevel at every chord of its derived points.
pub fn offset_loop_with_join(l: &LoopData, delta_mm: f64, join: OffsetJoin) -> Vec<LoopData> {
    if !l.closed() || l.pts.len() / 2 < 3 {
        return vec![];
    }
    if let Some(n) = l.native() {
        if let Some(c) = concentric(n.contour(), delta_mm) {
            return c
                .and_then(|c| {
                    let mut o = LoopData {
                        c: 1,
                        ops: l.ops.clone(),
                        lay: l.lay,
                        ..Default::default()
                    };
                    o.set_native(c, n.error_bound()).ok().map(|()| o)
                })
                .into_iter()
                .collect();
        }
    }
    // a curved shape's offset is as fine as an operation's walls (CV4a); a polyline's keeps its old tolerances
    let (join_tol, thin) = if l.is_native() {
        (S * CURVE_EDIT_TOL_MM, S * CURVE_EDIT_TOL_MM)
    } else {
        (OFFSET_ARC_TOLERANCE, S * 0.02)
    };
    let region = crate::clip::simplify_even_odd(&[l.path()]);
    let out = match (l.native(), join) {
        (Some(n), OffsetJoin::Miter | OffsetJoin::Bevel) => {
            curve_corners(&region, n.contour(), delta_mm * S, join, join_tol)
        }
        _ => crate::clip::offset_with_join(&region, delta_mm * S, join_tol, join),
    };
    crate::clip::thin(&out, thin)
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

/// The offset by `delta_mm` (positive outward) of a closed contour whose segments are all arcs of one circle (native
/// curves CV4a): the concentric contour, each node moved along its radius and each arc keeping its sweep, so exact.
/// `None` when the contour is not such a circle; `Some(None)` when the offset leaves nothing (inward by the radius or
/// more).
fn concentric(c: &crate::curve::Contour, delta_mm: f64) -> Option<Option<crate::curve::Contour>> {
    use crate::curve::{arc_geom, Seg};
    let arcs: Vec<_> = (c.segs.iter().enumerate())
        .map(|(i, s)| match *s {
            Seg::Arc { to, bulge } => Some(arc_geom(c.seg_from(i), to, bulge)),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let first = arcs.first()?;
    // one circle to the last bit that matters: a circle drawn as a few arcs, not arcs that only look like one
    let same = |g: &crate::curve::ArcGeom| {
        (g.center[0] - first.center[0]).abs() <= 1e-9
            && (g.center[1] - first.center[1]).abs() <= 1e-9
            && (g.radius - first.radius).abs() <= 1e-9
    };
    if !c.closed || !arcs.iter().all(same) {
        return None;
    }
    // outward grows the disc whichever way the circle runs
    let r = first.radius + delta_mm;
    if !r.is_finite() || r <= crate::curve::MIN_LEN_MM {
        return Some(None);
    }
    let k = r / first.radius;
    let m = crate::curve::Affine {
        a: k,
        b: 0.0,
        c: 0.0,
        d: k,
        e: first.center[0] * (1.0 - k),
        f: first.center[1] * (1.0 - k),
    };
    Some(c.transformed(&m, 1e-9).ok().map(|(t, _)| t.contour))
}

/// Turns below this (radians) are joined with a bevel even when a sharp corner is asked for, as the kernel does for a
/// polyline's corners (5°).
const MIN_MITER_TURN: f64 = 5.0 * std::f64::consts::PI / 180.0;
/// The sharpest corner (interior angle, radians) a sharp join reaches in full; a sharper one is cut at four times the
/// distance, as `clip::offset_with_join`'s mitre limit does.
fn min_miter_angle() -> f64 {
    2.0 * 0.25_f64.asin()
}

/// The offset by `delta` (integer units) of a curved shape's `region` with sharp or bevelled corners where its `contour` has
/// a corner. The round offset is exact along the curve to `tol`; at each node where the curve turns towards the offset (a
/// convex node outward, a concave one inward) the region near the corner is replaced:
/// - sharp: the mitre wedge built on the curve's exact tangents, added outward, taken away inward (an offset is the union
///   of its edges' strips and its corners' joins, so the wedge belongs to it whatever else is near);
/// - bevel: what lies beyond the bevel's chord within the round join is taken from the kernel's bevelled offset of the
///   same points instead of the round one, so another part of the shape that reaches the corner keeps its own offset.
fn curve_corners(
    region: &[Path],
    c: &Contour,
    delta: f64,
    join: OffsetJoin,
    tol: f64,
) -> Vec<Path> {
    use crate::clip::boolean;
    let round = crate::clip::offset(region, delta, tol);
    let corners = corners_of(c);
    if corners.is_empty() || !delta.is_finite() || delta == 0.0 {
        return round;
    }
    let (mut wedges, mut beyond) = (vec![], vec![]);
    for k in corners {
        // a turn towards the offset gets a join; one away from it is covered by the strips either side
        if k.turn * delta <= 0.0 {
            continue;
        }
        let phi = k.turn.abs();
        let mitre = join == OffsetJoin::Miter && phi >= MIN_MITER_TURN;
        let z = if mitre {
            mitre_wedge(&k, delta, phi)
        } else {
            bevel_cap(&k, delta, phi)
        };
        let z = z
            .iter()
            .map(|p| [p[0].round() as i64, p[1].round() as i64])
            .collect::<Path>();
        let z = if crate::clip::area(&z) < 0.0 {
            z.into_iter().rev().collect()
        } else {
            z
        };
        if mitre {
            wedges.push(z);
        } else {
            beyond.push(z);
        }
    }
    let mut out = round;
    if !wedges.is_empty() {
        let kind = if delta > 0.0 {
            BoolKind::Union
        } else {
            BoolKind::Difference
        };
        out = boolean(kind, &out, &wedges);
    }
    if !beyond.is_empty() {
        let bevel = crate::clip::offset_with_join(region, delta, tol, OffsetJoin::Bevel);
        let kept = boolean(BoolKind::Difference, &out, &beyond);
        let there = boolean(BoolKind::Intersect, &bevel, &beyond);
        out = boolean(BoolKind::Union, &kept, &there);
    }
    out
}

/// A node of a closed curve where the tangent turns: the node in integer units, the unit outward normals before and after
/// it, the unit tangents, and the signed turn (radians, positive towards the offset's outside).
struct Corner {
    v: [f64; 2],
    n_in: [f64; 2],
    n_out: [f64; 2],
    u_in: [f64; 2],
    u_out: [f64; 2],
    turn: f64,
}

/// The corners of a closed contour: its nodes where the tangent turns by more than a micro-radian. The turn's sign is
/// positive at a convex node, whichever way the contour runs.
fn corners_of(c: &Contour) -> Vec<Corner> {
    let n = c.segs.len();
    if !c.closed || n == 0 {
        return vec![];
    }
    let orient = if c.signed_area() < 0.0 { -1.0 } else { 1.0 };
    (0..n)
        .filter_map(|k| {
            let prev = (k + n - 1) % n;
            let u_in = c.tangent(prev, 1.0)?;
            let u_out = c.tangent(k, 0.0)?;
            let cross = u_in[0] * u_out[1] - u_in[1] * u_out[0];
            let dot = u_in[0] * u_out[0] + u_in[1] * u_out[1];
            let turn = orient * cross.atan2(dot);
            if turn.abs() <= 1e-6 {
                return None;
            }
            let v = c.seg_from(k);
            // outward: to the right of a counter-clockwise contour
            let normal = |u: [f64; 2]| [orient * u[1], -orient * u[0]];
            Some(Corner {
                v: [v[0] * S, v[1] * S],
                n_in: normal(u_in),
                n_out: normal(u_out),
                u_in,
                u_out,
                turn,
            })
        })
        .collect()
}

fn at(v: [f64; 2], n: [f64; 2], d: f64) -> [f64; 2] {
    [v[0] + n[0] * d, v[1] + n[1] * d]
}

/// The mitre wedge at a corner: the node, the two offset points and the meeting of the offset tangents, cut at four times
/// the distance for a corner sharper than [`min_miter_angle`].
fn mitre_wedge(k: &Corner, delta: f64, phi: f64) -> Vec<[f64; 2]> {
    let (a, b) = (at(k.v, k.n_in, delta), at(k.v, k.n_out, delta));
    let min = min_miter_angle();
    if std::f64::consts::PI - phi < min {
        let ext = delta.abs() * (min / 2.0).cos() / (min / 2.0).sin();
        vec![k.v, a, at(a, k.u_in, ext), at(b, k.u_out, -ext), b]
    } else {
        let cos = k.n_in[0] * k.n_out[0] + k.n_in[1] * k.n_out[1];
        let m = [
            (k.n_in[0] + k.n_out[0]) / (1.0 + cos),
            (k.n_in[1] + k.n_out[1]) / (1.0 + cos),
        ];
        vec![k.v, a, at(k.v, m, delta), b]
    }
}

/// Beyond the bevel's chord at a corner: the part of the round join's sector (a little wider than the distance) that lies
/// past the chord between the two offset points.
fn bevel_cap(k: &Corner, delta: f64, phi: f64) -> Vec<[f64; 2]> {
    let d = delta.abs();
    let s = delta.signum();
    let r = d + (S * 0.01).max(4.0);
    let (a, b) = (at(k.v, k.n_in, delta), at(k.v, k.n_out, delta));
    // the sector's arc from one offset normal to the other, its chords circumscribing the circle of radius r
    let steps = (phi / (std::f64::consts::PI / 8.0)).ceil().max(1.0);
    let h = phi / steps;
    let a0 = (s * k.n_in[1]).atan2(s * k.n_in[0]);
    let side = if (s * k.n_in[0]) * (s * k.n_out[1]) - (s * k.n_in[1]) * (s * k.n_out[0]) < 0.0 {
        -1.0
    } else {
        1.0
    };
    let mut z = vec![a, at(k.v, [s * k.n_in[0], s * k.n_in[1]], r)];
    let far = r / (h / 2.0).cos();
    for i in 0..steps as usize {
        let t = a0 + side * h * (i as f64 + 0.5);
        z.push(at(k.v, [t.cos(), t.sin()], far));
    }
    z.push(at(k.v, [s * k.n_out[0], s * k.n_out[1]], r));
    z.push(b);
    z
}
