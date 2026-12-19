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
mod tests;
