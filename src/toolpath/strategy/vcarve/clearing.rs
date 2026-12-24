//! Flat end-mill clearing for a V-carve floor: which layers the end mill can cut, how deep it
//! fits, and which floor it leaves to the V-bit.

use super::medial::Boundary;
use crate::clip::{self, Path};
use crate::toolpath::geom::{off_raw, path_f, Kernel, S};
use crate::toolpath::note::NoteCode;
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::plan::{mk_jobs_cancel, Job, OpCtx};

pub(super) struct ClearLayer {
    pub(super) depth: f64,
    pub(super) area: Vec<Path>,
    pub(super) jobs: Vec<Job>,
    pub(super) required_clearance: f64,
}

/// The clipping engine returns each exterior followed by its holes.
pub(in crate::toolpath::strategy) fn components(region: &[Path]) -> impl Iterator<Item = &[Path]> {
    let mut starts = region
        .iter()
        .enumerate()
        .filter_map(|(i, ring)| (clip::area(ring) > 0.0).then_some(i))
        .peekable();
    std::iter::from_fn(move || {
        let start = starts.next()?;
        Some(&region[start..starts.peek().copied().unwrap_or(region.len())])
    })
}

/// The floor of `region`: each component offset inward by `inset` with the operation's own joins (`kk`), as its walls are.
pub(super) fn floor_area(
    region: &[Path],
    inset: f64,
    kk: Kernel,
    cancel: &Cancel,
) -> Result<Vec<Path>, GenError> {
    let mut floor = Vec::new();
    for component in components(region) {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let exterior = &component[0];
        let too_narrow = (0..2).any(|axis| {
            let (lo, hi) = exterior
                .iter()
                .map(|p| p[axis])
                .fold((i64::MAX, i64::MIN), |(lo, hi), val| {
                    (lo.min(val), hi.max(val))
                });
            (hi as f64 - lo as f64) <= 2.0 * inset * S
        });
        if !too_narrow && Boundary::new(component).may_fit_disk(inset, cancel)? {
            floor.extend(kk.off_raw(component, -inset * S));
        }
    }
    Ok(floor)
}

/// A flat cutter must fit inside the cross-section at this depth, with
/// enough room for its radius and stock to leave at the sloped wall.
pub(super) fn clear_layer(
    region: &[Path],
    boundary: &Boundary,
    ctx: &OpCtx,
    inset: f64,
    offset: f64,
    depth: f64,
    cancel: &Cancel,
) -> Result<ClearLayer, GenError> {
    let required_clearance = inset + offset;
    let padding = 0.04; // Thinning, arc chords and post rounding.
    let mut area = Vec::new();
    for component in components(region) {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if Boundary::new(component).may_fit_disk(required_clearance + padding, cancel)? {
            area.extend(off_raw(component, -inset * S));
        }
    }
    let mut jobs = mk_jobs_cancel(ctx, &area, &[], &[], offset + padding, cancel)?;
    jobs.retain(|job| {
        let pts = path_f(&job.p, false, true);
        boundary.contains(pts[0])
            && pts
                .windows(2)
                .all(|p| boundary.permits_flat(p[0], p[1], required_clearance))
    });
    Ok(ClearLayer {
        depth,
        area,
        jobs,
        required_clearance,
    })
}

/// Splits floor parts the end mill does not touch at all (every bit of them is
/// still `left`) from the rest: `(untouched, touched)`.
pub(super) fn split_untouched_floors(floor: &[Path], left: &[Path]) -> (Vec<Path>, Vec<Path>) {
    let area = |paths: &[Path]| paths.iter().map(|p| clip::area(p)).sum::<f64>();
    let (mut untouched, mut touched) = (Vec::new(), Vec::new());
    for part in components(floor) {
        let whole = area(part);
        let rest = area(&clip::boolean(clip::BoolKind::Intersect, part, left));
        if whole > 0.0 && rest >= whole * (1.0 - 1e-9) {
            untouched.extend_from_slice(part);
        } else {
            touched.extend_from_slice(part);
        }
    }
    (untouched, touched)
}

/// The deepest clearing layer between `top` (fits, or the stock top) and
/// `bottom` (does not fit), to 0.01 mm. A flat cutter that fits at one depth
/// fits at every shallower one, so the search can halve the interval.
#[allow(clippy::too_many_arguments)]
pub(super) fn deepest_layer(
    region: &[Path],
    boundary: &Boundary,
    ctx: &OpCtx,
    inset_at: &dyn Fn(f64) -> f64,
    offset: f64,
    top: f64,
    bottom: f64,
    cancel: &Cancel,
) -> Result<Option<ClearLayer>, GenError> {
    const RESOLUTION: f64 = 0.01;
    // depths below the stock top, in whole hundredths of a millimetre
    let (mut fits, mut fails) = (
        (-top / RESOLUTION).ceil() as i64,
        (-bottom / RESOLUTION).floor() as i64,
    );
    let mut best = None;
    while fails - fits > 1 {
        let mid = (fits + fails) / 2;
        let z = -(mid as f64) * RESOLUTION;
        let layer = clear_layer(region, boundary, ctx, inset_at(z), offset, z, cancel)?;
        if layer.jobs.is_empty() {
            fails = mid;
        } else {
            fits = mid;
            best = Some(layer);
        }
    }
    Ok(best)
}

/// Search in tenths of a millimetre. A possible disk fit alone does not
/// guarantee the padded offset survives clipping and clearance checks.
pub(super) fn floor_mill_fit(
    region: &[Path],
    inset: f64,
    wall_stock: f64,
    ctx: &OpCtx,
    depth: f64,
    kk: Kernel,
    cancel: &Cancel,
) -> Result<Option<f64>, GenError> {
    let mut floors = Vec::new();
    for component in components(region) {
        if !floor_area(component, inset, kk, cancel)?.is_empty() {
            floors.push((component, Boundary::new(component)));
        }
    }
    if floors.is_empty() {
        return Ok(None);
    }

    let mut trial = ctx.clone();
    let mut fits = 4_i64; // only suggest diameters of 0.5 mm and up
    let mut fails = (ctx.dia * 10.0).ceil() as i64;
    'search: while fails - fits > 1 {
        let mid = fits + (fails - fits) / 2;
        trial.dia = mid as f64 / 10.0;
        let offset = trial.dia / 2.0 + wall_stock;
        for (component, boundary) in &floors {
            match clear_layer(component, boundary, &trial, inset, offset, depth, cancel) {
                Ok(layer) if layer.jobs.is_empty() => {
                    fails = mid;
                    continue 'search;
                }
                Ok(_) => {}
                // a floor that takes this small a mill too many rings has room for it
                Err(e)
                    if e.note()
                        .is_some_and(|n| n.code == NoteCode::PocketTooManyRings) => {}
                Err(e) => return Err(e),
            }
        }
        fits = mid;
    }
    Ok((fits >= 5).then_some(fits as f64 / 10.0))
}

/// Conservative floor coverage of the planned end-mill rings. A closed
/// centerline sweeps its outward offset minus its inward offset. Using the
/// actual rings also accounts for regions missed by stepover and thinning.
pub(in crate::toolpath::strategy) fn remaining_floor(
    area: &[Path],
    jobs: &[Job],
    radius: f64,
    cancel: &Cancel,
) -> Result<Vec<Path>, GenError> {
    let mut swept = Vec::new();
    let radius = (radius - 0.015).max(0.0) * S;
    for job in jobs {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let ring = std::slice::from_ref(&job.p);
        let outer = off_raw(ring, radius);
        let inner = off_raw(ring, -radius);
        swept.extend(clip::boolean(clip::BoolKind::Difference, &outer, &inner));
    }
    Ok(clip::boolean(clip::BoolKind::Difference, area, &swept))
}
