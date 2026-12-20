//! Offsetting a closed shape for the design tools (Offset, and Combine's helpers): a circle drawn as a curve exactly, any
//! other shape through the kernel.
use crate::model::LoopData;

use super::{CURVE_EDIT_TOL_MM, OFFSET_ARC_TOLERANCE, S};

/// A closed shape grown (`delta_mm` > 0) or shrunk (< 0) by a distance, with rounded outer corners.
/// May give several shapes (a shape pinched in two) or none (shrunk out of existence). Open shapes give none.
pub fn offset_loop(l: &LoopData, delta_mm: f64) -> Vec<LoopData> {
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
    let (join, thin) = if l.is_native() {
        (S * CURVE_EDIT_TOL_MM, S * CURVE_EDIT_TOL_MM)
    } else {
        (OFFSET_ARC_TOLERANCE, S * 0.02)
    };
    let region = crate::clip::simplify_even_odd(&[l.path()]);
    let out = crate::clip::offset(&region, delta_mm * S, join);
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
