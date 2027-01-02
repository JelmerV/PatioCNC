//! Offsetting a closed shape for the design tools (Offset, and Combine's helpers): a circle drawn as a curve exactly, any
//! other shape through the kernel, with the outer corners joined round, sharp (mitred) or bevelled.
use crate::clip::{BoolKind, OffsetJoin, Path};
use crate::curve::beside::{beside_of, min_miter_angle, FIT_TOL_MM, MIN_MITER_TURN};
use crate::curve::recover::{Pieces, Source, Why};
use crate::curve::{Contour, QUANT_ERR_MM};
use crate::model::native::DERIVE_TOL_MM;
use crate::model::{LoopData, Points};
use std::borrow::Cow;

use super::{CURVE_EDIT_TOL_MM, OFFSET_ARC_TOLERANCE, S};

/// What an offset gives: the shapes, without operations, and why they are polylines when no curve could be made.
#[derive(Clone, Debug, Default)]
pub struct Beside {
    pub shapes: Vec<LoopData>,
    /// For each shape, for each segment of its curve, the part of the source it lies beside ([`Source`], of the contour of
    /// [`exact`]). Empty for polylines.
    pub of: Vec<Vec<Source>>,
    /// Why the shapes are polylines. `None` when they are curves, or when there are none.
    pub why: Option<Why>,
}

/// A new shape without operations, grown (`delta_mm` > 0) or shrunk (< 0) by a distance, with rounded outer corners.
/// May give several shapes (a shape pinched in two) or none (shrunk out of existence). Open shapes give none.
pub fn offset_loop(l: &LoopData, delta_mm: f64) -> Vec<LoopData> {
    offset_loop_with_join(l, delta_mm, OffsetJoin::Round)
}

/// The shapes of [`offset_beside`].
pub fn offset_loop_with_join(l: &LoopData, delta_mm: f64, join: OffsetJoin) -> Vec<LoopData> {
    offset_beside(l, delta_mm, join).shapes
}

/// Like [`offset_loop`], with the chosen outer-corner [`OffsetJoin`]. The result is a curve shape whatever the shape is: beside a line a
/// line, beside an arc an arc about the same centre, about a round corner an arc, and beside a cubic cubics within
/// [`crate::curve::beside::FIT_TOL_MM`]. The polygon kernel says which parts there are, and each outline is checked against it
/// ([`crate::curve::recover`]). Where that fails, all of them are the kernel's polylines and [`Beside::why`] says so.
///
/// A circle drawn as a curve has no corner, so every join gives the same exact concentric circle. Another curved shape gets its
/// sharp or bevelled corners only where its curve has a corner (a node where the tangent turns).
pub fn offset_beside(l: &LoopData, delta_mm: f64, join: OffsetJoin) -> Beside {
    if !l.closed() || l.pts.len() / 2 < 3 {
        return Beside::default();
    }
    let drawn = !l.is_native() && (l.rc.is_some() || l.el.is_some() || l.cr.is_some());
    if let Some(c) = drawn
        .then(|| l.lifted().ok())
        .flatten()
        .filter(|c| c.primitive().is_some())
    {
        // drawn as a rectangle, an ellipse or a circle, and that still: beside that, not beside the chords it was saved as
        let made = offset_beside(&c, delta_mm, join);
        if made.why.is_none() {
            return made;
        }
    }
    if let Some(n) = l.native() {
        if let Some(c) = concentric(n.contour(), delta_mm) {
            let made = c.and_then(|c| {
                let of = (0..c.segs.len()).map(|seg| Source::Side {
                    contour: 0,
                    seg,
                    at: [0.0, 1.0],
                });
                let of = of.collect();
                Some((curve_shape(l, c, n.error_bound())?, of))
            });
            let (shapes, of) = made.into_iter().unzip();
            return Beside {
                shapes,
                of,
                why: None,
            };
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
    if out.is_empty() {
        return Beside::default();
    }
    let why = match curves(l, &region, &out, delta_mm, join) {
        Ok((shapes, of)) => {
            return Beside {
                shapes,
                of,
                why: None,
            }
        }
        Err(why) => Some(why),
    };
    let shapes = crate::clip::thin(&out, thin).into_iter().map(|p| LoopData {
        c: 1,
        lay: l.lay,
        pts: Points::new(p.iter().flat_map(|q| [q[0], q[1]]).collect()),
        ..Default::default()
    });
    Beside {
        shapes: shapes.collect(),
        of: vec![],
        why,
    }
}

/// A new curve shape of `c` on the layer of `l`.
fn curve_shape(l: &LoopData, c: Contour, bound: Option<f64>) -> Option<LoopData> {
    let mut o = LoopData {
        c: 1,
        lay: l.lay,
        ..Default::default()
    };
    o.set_native(c, bound).ok().map(|()| o)
}

/// The outline of a closed shape as the exact curve its offsets lie beside: that of a curve shape, or the lines through the points of a
/// polyline, with the numbers of their nodes.
pub(crate) fn exact(l: &LoopData) -> Option<Cow<'_, Contour>> {
    if let Some(n) = l.native() {
        return Some(Cow::Borrowed(n.contour()));
    }
    super::lift::lines_of(l).map(Cow::Owned)
}

/// The rings `out` that the kernel made of `region`, the area of `l`, as exact curves.
fn curves(
    l: &LoopData,
    region: &[Path],
    out: &[Path],
    delta_mm: f64,
    join: OffsetJoin,
) -> Result<(Vec<LoopData>, Vec<Vec<Source>>), Why> {
    let c = exact(l).ok_or(Why::Source)?;
    let (ce, arcs) = match l.native() {
        Some(n) => (n.error_bound(), DERIVE_TOL_MM + CURVE_EDIT_TOL_MM),
        None => (None, OFFSET_ARC_TOLERANCE / S),
    };
    // what the ring was approximated by, its rounding twice, and what the pieces are off by themselves
    let tol = arcs + 2.0 * QUANT_ERR_MM + 2.0 * FIT_TOL_MM;
    let mut made = Err(Why::Source);
    for both in [false, true] {
        let Some(pieces) = pieces_beside(&c, region, delta_mm, join, both) else {
            continue;
        };
        made = out
            .iter()
            .map(|ring| pieces.recover(ring, tol))
            .collect::<Result<Vec<_>, _>>();
        if made.is_ok() {
            break;
        }
    }
    let mut shapes = (vec![], vec![]);
    for made in made? {
        let bound = ce.unwrap_or(0.0) + made.off;
        let bound = (bound > 1e-9).then_some(bound);
        shapes
            .0
            .push(curve_shape(l, made.contour, bound).ok_or(Why::Source)?);
        shapes.1.push(made.of);
    }
    Ok(shapes)
}

/// Everything the offset of the contour `c` by `delta_mm` outward can be made of. `region` is its area by the even-odd rule (integer
/// 1/1000 mm): a contour that goes round it once has its outside on one side, and then these are the pieces on that side. With `both`
/// they are those on either side, for a contour that crosses itself. `None` when there is nothing to try.
pub(crate) fn pieces_beside(
    c: &Contour,
    region: &[Path],
    delta_mm: f64,
    join: OffsetJoin,
    both: bool,
) -> Option<Pieces> {
    if both {
        let other = beside_of(0, c, delta_mm, join, true)?;
        return Some(beside_of(0, c, delta_mm, join, false)?.and(other));
    }
    let (area, l) = (c.signed_area(), c.length(0.1).ok()?);
    let once = matches!(region, [one] if (area.abs() - crate::clip::area(one) / (S * S)).abs() <= 0.02 * l);
    once.then(|| beside_of(0, c, delta_mm, join, area < 0.0))?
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
            && g.sweep * first.sweep > 0.0
    };
    let turn: f64 = arcs.iter().map(|g| g.sweep).sum();
    if !c.closed || !arcs.iter().all(same) || (turn.abs() - std::f64::consts::TAU).abs() >= 1e-3 {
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

/// The offset by `delta` (integer units) of a curved shape's `region` with sharp or bevelled corners where its `contour` has
/// a corner. The round offset is exact along the curve to `tol`; at each node where the curve turns towards the offset (a
/// convex node outward, a concave one inward) the region near the corner is replaced:
/// - sharp: the mitre wedge built on the curve's exact tangents, added outward, taken away inward (an offset is the union
///   of its edges' strips and its corners' joins, so the wedge belongs to it whatever else is near);
/// - bevel: the round join beyond the bevel's exact chord (the cap) is cut away and the cap keeps only what the bevelled
///   offset holds there: outward, the shape itself, the strips of its segments and the joins of its other corners;
///   inward, the shape less those. A strip is the band swept by a segment's exact normals (outward on the shape's
///   outside, read at each segment; inward on both sides), so another part of the shape that reaches the cap keeps its
///   offset and the corner's own join is the exact chord. The
///   kernel's bevelled offset of the derived points is not used: its chord follows the derived chords' normals and,
///   beside an arc or a cubic, missed the exact chord and left a sliver shape of its own (#266 review).
fn curve_corners(
    region: &[Path],
    c: &Contour,
    delta: f64,
    join: OffsetJoin,
    tol: f64,
) -> Vec<Path> {
    use crate::clip::boolean;
    let round = crate::clip::offset(region, delta, tol);
    let corners = corners_of(c, region);
    if corners.is_empty() || !delta.is_finite() || delta == 0.0 {
        return round;
    }
    let (mut wedges, mut beyond, mut triangles) = (vec![], vec![], vec![]);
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
            // the bevel's own triangle: short of its own chord, but it may reach another corner's cap
            let t = [k.v, at(k.v, k.n_in, delta), at(k.v, k.n_out, delta)];
            let t: Path = t
                .iter()
                .map(|p| [p[0].round() as i64, p[1].round() as i64])
                .collect();
            triangles.push(if crate::clip::area(&t) < 0.0 {
                t.into_iter().rev().collect()
            } else {
                t
            });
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
        let mut q = strips(c, region, delta, tol, &beyond);
        q.extend(wedges);
        q.extend(triangles);
        let there = if delta > 0.0 {
            boolean(
                BoolKind::Intersect,
                &boolean(BoolKind::Union, region, &q),
                &beyond,
            )
        } else {
            boolean(
                BoolKind::Difference,
                &boolean(BoolKind::Intersect, region, &beyond),
                &q,
            )
        };
        let kept = boolean(BoolKind::Difference, &out, &beyond);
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
/// positive at a convex node. Convex or concave is read at each node from `region` (the contour's even-odd area, in
/// integer units), not from the whole contour's winding: the lobes of a self-crossing curve wind opposite ways.
fn corners_of(c: &Contour, region: &[Path]) -> Vec<Corner> {
    let n = c.segs.len();
    if !c.closed || n == 0 {
        return vec![];
    }
    (0..n)
        .filter_map(|k| {
            let prev = (k + n - 1) % n;
            let u_in = c.tangent(prev, 1.0)?;
            let u_out = c.tangent(k, 0.0)?;
            let cross = u_in[0] * u_out[1] - u_in[1] * u_out[0];
            let dot = u_in[0] * u_out[0] + u_in[1] * u_out[1];
            let left_turn = cross.atan2(dot);
            if left_turn.abs() <= 1e-6 {
                return None;
            }
            let v_mm = c.seg_from(k);
            let p_in = c.seg_from(prev);
            let p_out = c.segs[k].to();
            let v = [v_mm[0] * S, v_mm[1] * S];
            let adj_len = (v_mm[0] - p_in[0])
                .hypot(v_mm[1] - p_in[1])
                .min((p_out[0] - v_mm[0]).hypot(p_out[1] - v_mm[1]))
                * S;
            // a direction into the left side of the node: the bisector of the two left normals, or for a turn near a
            // reversal (where they cancel) the direction from the incoming tangent to the outgoing one, turned left
            let lefts = [-u_in[1] - u_out[1], u_in[0] + u_out[0]];
            let w = if lefts[0].hypot(lefts[1]) > 0.5 {
                lefts
            } else {
                let g = left_turn.signum();
                [g * (u_out[0] - u_in[0]), g * (u_out[1] - u_in[1])]
            };
            let len = w[0].hypot(w[1]);
            // on the narrow side of a sharp turn the probe goes far enough that the wedge is a few units wide there,
            // clear of the node's rounding and of the derived chords' departure from the exact tangents, while staying
            // within half of the shorter adjacent segment so thin features do not overshoot their far wall
            let max_reach = (adj_len * 0.5).max(1.0);
            let reach = if left_turn > 0.0 {
                (3.0 / ((std::f64::consts::PI - left_turn) / 2.0).tan())
                    .clamp(PROBE, 50.0 * PROBE)
                    .min(max_reach)
            } else {
                PROBE.min(max_reach)
            };
            let probe = [v[0] + w[0] / len * reach, v[1] + w[1] / len * reach];
            // +1 where the shape lies left of the curve here (counter-clockwise locally)
            let orient = if even_odd_contains(region, probe) {
                1.0
            } else {
                -1.0
            };
            // outward: to the right of a locally counter-clockwise curve
            let normal = |u: [f64; 2]| [orient * u[1], -orient * u[0]];
            Some(Corner {
                v,
                n_in: normal(u_in),
                n_out: normal(u_out),
                u_in,
                u_out,
                turn: orient * left_turn,
            })
        })
        .collect()
}

/// How near a node (integer units, 0.005 mm) [`corners_of`] looks for the shape's side, at the least.
const PROBE: f64 = 5.0;

/// Whether `p` (integer units) lies inside `paths` by the even-odd rule.
fn even_odd_contains(paths: &[Path], p: [f64; 2]) -> bool {
    let mut inside = false;
    for path in paths {
        let m = path.len();
        for i in 0..m {
            let (a, b) = (path[i], path[(i + 1) % m]);
            let (ay, by) = (a[1] as f64, b[1] as f64);
            if (ay > p[1]) != (by > p[1]) {
                let x = a[0] as f64 + (p[1] - ay) / (by - ay) * (b[0] - a[0]) as f64;
                if x > p[0] {
                    inside = !inside;
                }
            }
        }
    }
    inside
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
    let cross = (s * k.n_in[0]) * (s * k.n_out[1]) - (s * k.n_in[1]) * (s * k.n_out[0]);
    let side = if cross.abs() > 1e-12 {
        cross.signum()
    } else {
        k.turn.signum()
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

/// The strips of `c`'s segments that reach any of `caps`: for each pair of neighbouring points along a segment, the
/// quadrilateral swept by its exact normals over the distance `|delta|` (integer units), or, where the normals cross (a
/// curve tighter than the distance), the two triangles either side of the crossing. Outward only the side away from
/// `region` (read beside the segment's middle): the inner side could leave the shape through a thin part and add what is
/// only the round join's; inward both sides, the outer one lying outside the shape. Points are close enough that the
/// band's outer edge is within `tol` of the true offset curve (half for the source curve's chords, half for the turn of
/// the normals).
fn strips(c: &Contour, region: &[Path], delta: f64, tol: f64, caps: &[Path]) -> Vec<Path> {
    let tol = tol / 2.0;
    let boxes: Vec<[f64; 4]> = caps
        .iter()
        .map(|z| bbox(z.iter().map(|p| [p[0] as f64, p[1] as f64])))
        .collect();
    let d = delta.abs();
    // the turn between neighbouring normals that keeps the offset edge's chords within tol of its arc
    let max_turn = if d > tol {
        2.0 * (1.0 - tol / d).acos()
    } else {
        std::f64::consts::PI / 4.0
    }
    .clamp(1e-3, std::f64::consts::PI / 4.0);
    let tol_mm = tol / S;
    let mut out = vec![];
    for (i, seg) in c.segs.iter().enumerate() {
        let from = c.seg_from(i);
        let n = match *seg {
            crate::curve::Seg::Line { .. } => 1,
            crate::curve::Seg::Arc { to, bulge } => {
                let sweep = 4.0 * bulge.atan();
                let chord = ((to[0] - from[0]).powi(2) + (to[1] - from[1]).powi(2)).sqrt();
                // the offset edge's radius, the larger of the two arcs the chords stand for
                let r = chord / (2.0 * (sweep.abs() / 2.0).sin()).max(1e-12) + d / S;
                let sag = 2.0 * (1.0 - (tol_mm / r).min(1.0)).acos();
                ((sweep.abs() / sag.max(1e-6)).max(sweep.abs() / max_turn)).ceil() as usize
            }
            crate::curve::Seg::Cubic { c1, c2, to } => {
                let dd = |a: [f64; 2], b: [f64; 2], e: [f64; 2]| {
                    (a[0] - 2.0 * b[0] + e[0]).hypot(a[1] - 2.0 * b[1] + e[1])
                };
                let m = dd(from, c1, c2).max(dd(c1, c2, to));
                let by_sag = (0.75 * m / tol_mm).sqrt().ceil() as usize;
                // the cubic's turning, read from its tangents at 32 points
                let mut turn = 0.0;
                let mut last = c.tangent(i, 0.0);
                for j in 1..=32 {
                    let t = c.tangent(i, j as f64 / 32.0);
                    if let (Some(a), Some(b)) = (last, t) {
                        turn += (a[0] * b[1] - a[1] * b[0])
                            .atan2(a[0] * b[0] + a[1] * b[1])
                            .abs();
                    }
                    last = t;
                }
                by_sag.max((turn / max_turn).ceil() as usize)
            }
        }
        .clamp(1, 4096);
        let samples: Vec<([f64; 2], Option<[f64; 2]>)> = (0..=n)
            .filter_map(|j| {
                let t = j as f64 / n as f64;
                let p = c.eval(i, t)?;
                Some(([p[0] * S, p[1] * S], c.tangent(i, t)))
            })
            .collect();
        let sides: &[f64] = if delta > 0.0 {
            let mid = samples.get(samples.len() / 2);
            let k = samples.len() / 2;
            let (p, u) = match (mid, k.checked_sub(1).and_then(|j| samples.get(j))) {
                // the middle of the middle chord, and the chord's left normal
                (Some(&(b, _)), Some(&(a, _))) => (
                    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                    [b[0] - a[0], b[1] - a[1]],
                ),
                _ => continue,
            };
            let l = u[0].hypot(u[1]);
            if l == 0.0 {
                continue;
            }
            let probe = [p[0] - u[1] / l * PROBE, p[1] + u[0] / l * PROBE];
            // the shape on the left: its outside, and the outward strip, on the right (side 1)
            if even_odd_contains(region, probe) {
                &[1.0]
            } else {
                &[-1.0]
            }
        } else {
            &[1.0, -1.0]
        };
        for w in samples.windows(2) {
            let ((a, ta), (b, tb)) = (w[0], w[1]);
            // a cusp has no tangent: the chord's own direction stands in
            let chord = [b[0] - a[0], b[1] - a[1]];
            let cl = chord[0].hypot(chord[1]);
            if cl == 0.0 {
                continue;
            }
            let fallback = [chord[0] / cl, chord[1] / cl];
            let (ua, ub) = (ta.unwrap_or(fallback), tb.unwrap_or(fallback));
            let (na, nb) = ([ua[1] * d, -ua[0] * d], [ub[1] * d, -ub[0] * d]);
            for &side in sides {
                let (a2, b2) = (
                    [a[0] + side * na[0], a[1] + side * na[1]],
                    [b[0] + side * nb[0], b[1] + side * nb[1]],
                );
                let qb = bbox([a, b, b2, a2].into_iter());
                if !boxes
                    .iter()
                    .any(|z| qb[0] <= z[2] && z[0] <= qb[2] && qb[1] <= z[3] && z[1] <= qb[3])
                {
                    continue;
                }
                // where the curve is tighter than the distance on this side its two normals cross: the band they
                // sweep is the two triangles either side of the crossing, not a twisted quadrilateral (whose
                // negative lobe would cancel other strips and joins under the non-zero rule)
                let pieces: Vec<Vec<[f64; 2]>> = match crossing(a, a2, b, b2) {
                    Some(x) => vec![vec![a, b, x], vec![x, b2, a2]],
                    None => vec![vec![a, b, b2, a2]],
                };
                for piece in pieces {
                    let piece: Path = piece
                        .iter()
                        .map(|p| [p[0].round() as i64, p[1].round() as i64])
                        .collect();
                    out.push(if crate::clip::area(&piece) < 0.0 {
                        piece.into_iter().rev().collect()
                    } else {
                        piece
                    });
                }
            }
        }
    }
    out
}

/// Where the segments `p0`–`p1` and `q0`–`q1` cross, strictly inside both.
fn crossing(p0: [f64; 2], p1: [f64; 2], q0: [f64; 2], q1: [f64; 2]) -> Option<[f64; 2]> {
    let (r, w) = (
        [p1[0] - p0[0], p1[1] - p0[1]],
        [q1[0] - q0[0], q1[1] - q0[1]],
    );
    let den = r[0] * w[1] - r[1] * w[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let e = [q0[0] - p0[0], q0[1] - p0[1]];
    let t = (e[0] * w[1] - e[1] * w[0]) / den;
    let u = (e[0] * r[1] - e[1] * r[0]) / den;
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then(|| [p0[0] + r[0] * t, p0[1] + r[1] * t])
}

fn bbox(pts: impl Iterator<Item = [f64; 2]>) -> [f64; 4] {
    pts.fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        },
    )
}
