//! CV3d: a V-carve of native shapes. A legacy shape's points are all the V-carve knows of it, so the cone keeps a fixed
//! [`MARGIN`](super::medial::MARGIN) from them, which also covers the post's rounding. A native shape is read again, finer than
//! its motion share ([`READ_MM`]), and the cone keeps only that reading's own bound from it: the region then stands within
//! about a micrometre and a half of the drawn curves, and the rounding of the final text is the post's share of the job
//! accuracy, as everywhere else (CV0). An inlay reads its native shapes the same way, so its pocket and plug follow the drawn
//! curves rather than their coarser points.
use super::super::super::input::Contour;
use super::super::super::oppath::{Cancel, GenError};
use crate::clip::{self, Path};
use crate::curve::{LowerError, LowerLimits};
use crate::model::native::MAX_SHAPE_POINTS;

/// How finely a V-carve reads a native shape (mm): below the kernel grid's own rounding.
pub(super) const READ_MM: f64 = 0.0005;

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
        if s.is_point() || !s.closed() || s.pts().len() / 2 <= 2 || !seen.insert(s.pts()) {
            continue;
        }
        let Some(c) = s.curve() else { return Ok(None) };
        let limits = LowerLimits {
            max_points: MAX_SHAPE_POINTS,
        };
        let read = c
            .contour
            .lower(READ_MM, limits, &|| cancel.is_cancelled())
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
}
