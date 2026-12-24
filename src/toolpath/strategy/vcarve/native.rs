//! CV3d: a V-carve of native shapes. A legacy shape's points are all the V-carve knows of it, so the cone keeps a fixed
//! [`MARGIN`](super::medial::MARGIN) from them, which also covers the post's rounding. A native shape is read again, finer than
//! its motion share ([`READ_MM`]), and the cone keeps that reading's own bound from it plus the rounding of the final text
//! ([`margin`]): the region then stands within about a micrometre and a half of the drawn curves, and the rounding of a sampled
//! point cannot push the bit into a wall. An inlay reads its native shapes the same way, so its pocket and plug follow the drawn
//! curves rather than their coarser points.
use super::super::super::input::Contour;
use super::super::super::oppath::{Cancel, GenError};
use crate::clip::{self, Path};
use crate::curve::{LowerError, LowerLimits};
use crate::model::native::MAX_SHAPE_POINTS;

/// How finely a V-carve reads a native shape (mm): the kernel grid's own rounding. Building the medial axis is most of a
/// V-carve's time and grows with the points read, so a finer reading costs time the grid does not give back in accuracy.
pub(super) const READ_MM: f64 = 0.0007;

/// The half-step of the coarsest standard-or-coarser decimal post that `post_share` (mm) allows (3 decimals in mm, 4 in
/// inches at default accuracy, stepping up by 10x if a coarser job accuracy admits a 2-decimal mm or 3-decimal inch post).
fn half_step(imperial: bool, post_share: f64) -> f64 {
    let mut q = if imperial {
        0.5 * 0.0001 * 25.4
    } else {
        0.5 * 0.001
    };
    while q * 10.0 * std::f64::consts::SQRT_2 <= post_share + 1e-12 {
        q *= 10.0;
    }
    q
}

/// The margin a V-carve cone keeps from the walls of a native region (mm): the reading's `bound`, plus the rounding of the
/// final text, so that the post's X and Y rounding and its Z rounding (which moves a cone's edge by `tn` times as much) cannot
/// push the bit into a wall at a sampled point (CV3d, the maintainer's rounding margin). Moves between samples are checked
/// against the walls without it, so the path's chords and simplification can spend part of it. A strategy does not see the
/// post: the rounding is that of the coarsest decimal post `post_share` admits (at default accuracy, 3-dec mm / 4-dec inch).
/// A tipped cone takes the cone's slope too, though near its tip sphere a step of Z moves its edge further. A bit that is not
/// a cone keeps the fixed [`MARGIN`](super::medial::MARGIN), as its wall's slope is not one number. For a wide bit in inch the
/// rounding alone is more than the post's share (0.0065 mm at 150°), so a native region's path is simplified within the motion
/// share (CV4b).
pub(super) fn margin(bound: f64, imperial: bool, cone_tn: Option<f64>, post_share: f64) -> f64 {
    let q = half_step(imperial, post_share);
    match cone_tn {
        Some(tn) => bound + q * std::f64::consts::SQRT_2 + q * tn,
        None => bound + super::medial::MARGIN,
    }
}

/// The region a V-carve of `shapes` cuts, read again from their curves, and the margin its cone keeps from its walls (mm): the
/// largest bound of that reading, rounding to the kernel grid included. `None` (cut the shapes' own points, with the fixed
/// margin) when a closed shape is not native, or one would need more points than a shape may hold at [`READ_MM`].
pub(in crate::toolpath::strategy) fn region(
    shapes: &[Contour],
    cancel: &Cancel,
) -> Result<Option<(Vec<Path>, f64)>, GenError> {
    // the closed shapes `prepare_cut_to` cuts: no points, more than two corners, an identical outline once
    let mut seen = std::collections::HashSet::new();
    let mut closed = Vec::new();
    let mut margin = 0.0_f64;
    for s in shapes {
        if s.is_point()
            || !s.closed()
            || s.pts().len() / 2 <= 2
            || !seen.insert(crate::outlines::key(s.pts()))
        {
            continue;
        }
        let Some(c) = s.curve() else { return Ok(None) };
        let limits = LowerLimits {
            max_points: MAX_SHAPE_POINTS,
        };
        let read = c
            .contour
            .lower_sparse(READ_MM, limits, &|| cancel.is_cancelled())
            .and_then(|lo| lo.to_kernel());
        let (pts, bound) = match read {
            Ok(v) => v,
            Err(LowerError::Cancelled) => return Err(GenError::Cancelled),
            Err(_) => return Ok(None),
        };
        margin = margin.max(bound);
        closed.push(pts.chunks_exact(2).map(|p| [p[0], p[1]]).collect::<Path>());
    }
    if closed.is_empty() {
        return Ok(None);
    }
    Ok(Some((clip::simplify_even_odd(&closed), margin)))
}

#[cfg(test)]
mod tests {
    // CV3d: the region a V-carve or an inlay reads from native shapes, and the margin that goes with it.
    use super::*;
    use crate::curve::{Contour as Curve0, QUANT_ERR_MM};
    use crate::model::LoopData;
    use crate::toolpath::accuracy::Budget;

    fn native_circle(c: [f64; 2], r: f64) -> LoopData {
        let k = Curve0::new([c[0] + r, c[1]])
            .arc([c[0] - r, c[1]], 1.0)
            .arc([c[0] + r, c[1]], 1.0)
            .close()
            .expect("a circle");
        let mut l = crate::shapes::new_poly(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], true, None)
            .expect("a shape");
        l.set_native(k, None).expect("native");
        l
    }

    fn read(loops: &[LoopData]) -> Vec<Contour<'_>> {
        loops
            .iter()
            .map(|l| Contour::read(l, Budget::default(), &|| false).expect("read"))
            .collect()
    }

    #[test]
    fn native_shapes_are_read_finer_and_keep_only_that_bound() {
        let loops = [native_circle([50.0, 50.0], 12.0)];
        let shapes = read(&loops);
        let (region, margin) = region(&shapes, &Cancel::never())
            .expect("not cancelled")
            .expect("native");
        // the bound of a reading at READ_MM, rounded to the grid: well under the fixed margin legacy points keep
        assert!(margin <= READ_MM + QUANT_ERR_MM + 1e-9, "{margin}");
        assert!(margin < super::super::medial::MARGIN);
        // every corner of the region lies on the drawn circle within that bound, and there are more of them than the shape holds
        let ring = &region[0];
        assert!(ring.len() > shapes[0].pts().len() / 2);
        for p in ring {
            let d = (p[0] as f64 / 1000.0 - 50.0).hypot(p[1] as f64 / 1000.0 - 50.0);
            assert!((d - 12.0).abs() <= margin, "{d}");
        }
    }

    #[test]
    fn a_legacy_or_mixed_region_keeps_its_points_and_the_fixed_margin() {
        let legacy = crate::shapes::new_poly(
            &[[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            true,
            None,
        )
        .expect("a square");
        let loops = [legacy.clone()];
        assert!(region(&read(&loops), &Cancel::never())
            .expect("ok")
            .is_none());
        let loops = [native_circle([10.0, 10.0], 5.0), legacy];
        assert!(region(&read(&loops), &Cancel::never())
            .expect("ok")
            .is_none());
    }

    #[test]
    fn a_cancelled_reading_is_reported_as_cancelled() {
        let loops = [native_circle([50.0, 50.0], 400.0)];
        let shapes = read(&loops);
        let cancel = Cancel::new();
        cancel.cancel();
        assert!(matches!(region(&shapes, &cancel), Err(GenError::Cancelled)));
    }

    #[test]
    fn the_cone_keeps_the_bound_and_the_rounding_from_a_native_wall() {
        let b = 0.0012;
        let def = crate::toolpath::accuracy::Budget::default().post();
        // a 90-degree cone in mm: half a thousandth in X and Y, and half a thousandth of Z moving its edge as far again
        let mm = margin(b, false, Some(1.0), def);
        assert!(
            (mm - (b + 0.0005 * std::f64::consts::SQRT_2 + 0.0005)).abs() < 1e-12,
            "{mm}"
        );
        // inches round at half a ten-thousandth of an inch
        let inch = margin(b, true, Some(1.0), def);
        assert!(
            (inch - (b + 0.00127 * (std::f64::consts::SQRT_2 + 1.0))).abs() < 1e-12,
            "{inch}"
        );
        // a steeper Z term for a wider cone, and the fixed guard for a bit that is not a cone
        assert!(margin(b, false, Some(1.7), def) > mm);
        assert_eq!(
            margin(b, false, None, def),
            b + super::super::medial::MARGIN
        );
        // a 90-degree cone in mm keeps less than the fixed legacy guard
        assert!(mm < super::super::medial::MARGIN);
        // a coarser job accuracy (0.04 mm -> post share 0.01 mm) admits a 2-decimal mm post (half-step 0.005 mm)
        let coarse = margin(b, false, Some(1.0), 0.01);
        assert!(
            (coarse - (b + 0.005 * std::f64::consts::SQRT_2 + 0.005)).abs() < 1e-12,
            "{coarse}"
        );
    }
}
