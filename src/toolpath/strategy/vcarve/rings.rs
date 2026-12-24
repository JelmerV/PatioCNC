//! The rings a V-carve is cut with where it does not follow the middle line: offsets down the walls, and over a flat floor.

use super::floor;
use crate::clip::{self, Path};
use crate::i18n::tr_f;
use crate::toolpath::geom::{clean_paths, off_raw, Kernel, S};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;

/// The parts of `cur` (a V-carve ring region at offset `d`) that are gone from `next` (the region `step` further in): thin parts of the shape that
/// died out between the two rings. Their middle is carved with finer steps, as rings at the depth that goes with their distance from the edge
/// (never deeper than the true distance, so it cannot cut too far). Parts too small for a 0.04 mm step are left to the V-bit's own width.
#[allow(clippy::too_many_arguments)]
fn lost_parts(
    cur: &[Path],
    next: &[Path],
    step: f64,
    d: f64,
    geo: &ToolGeo,
    zmax: f64,
    dmax: f64,
    kk: Kernel,
    cancel: &Cancel,
) -> Vec<(Path, f64)> {
    let grown = if next.is_empty() {
        Vec::new()
    } else {
        kk.off_raw(next, step * S)
    };
    let mut c = clip::boolean(
        clip::BoolKind::Difference,
        &clip::simplify_even_odd(cur),
        &grown,
    );
    let mut out = Vec::new();
    let (mut s, mut st) = (0.0, step / 2.0);
    for _ in 0..40 {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if st < 0.04 || d + s + st > dmax {
            break;
        }
        let n = kk.off_raw(&c, -st * S);
        let q = kk.clean(&n);
        if q.is_empty() {
            st /= 2.0;
            continue;
        }
        c = n;
        s += st;
        let z = -geo.rise(d + s).min(zmax);
        for p in q {
            out.push((p, z));
        }
    }
    out
}

/// Contours that fill a flat patch at the requested cusp spacing.
pub(super) fn floor_rings_cancel(
    piece: &[Path],
    step: f64,
    z: f64,
    op_index: usize,
    cancel: &Cancel,
) -> Result<Vec<(Path, f64)>, GenError> {
    let mut out: Vec<(Path, f64)> = clean_paths(piece).into_iter().map(|p| (p, z)).collect();
    let (mut cur, mut st) = (piece.to_vec(), step);
    let mut rings = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let next = off_raw(&cur, -st * S);
        let q = clean_paths(&next);
        if q.is_empty() {
            st /= 2.0;
            if st < 0.02 {
                return Ok(out);
            }
            continue;
        }
        // The skeleton does not clear a broad flat floor. Exhausting this
        // budget must refuse generation rather than export a partial floor.
        if rings == 4000 {
            return Err(floor::too_many_rings(
                tr_f("Operation {n}: the V-carve floor needs more than {limit} clearing rings. Choose a flat clearing tool or a wider-angle V-bit.", &[("n", &(op_index + 1)), ("limit", &4000)]),
                4000,
            ));
        }
        cur = next;
        out.extend(q.into_iter().map(|p| (p, z)));
        rings += 1;
    }
}

/// The most rings [`offset_paths`] carves from the wall to the middle of a shape.
const MAX_OFFSET_RINGS: usize = 4000;

/// Rings of the region `kk` offsets and thins: a ring's cone meets the wall at the stock top, so their error is the wall's.
/// They go no deeper than `zmax` and no further in than `dmax`, mm.
pub(super) fn offset_paths(
    region: &[Path],
    geo: &ToolGeo,
    sv: f64,
    (zmax, dmax): (f64, f64),
    kk: Kernel,
    op_index: usize,
    cancel: &Cancel,
) -> Result<Vec<(Path, f64)>, GenError> {
    let mut vr = Vec::new();
    // every ring region once, the shape itself first; check `i` reads ring `i` and the next
    let mut regions = vec![region.to_vec()];
    let mut d = 0.0;
    // parts of the shape that die out between a ring and the next (a thin stroke, a narrow arm) would be left with a ridge up to the
    // step wide along their middle: carve their middle with finer steps. Each ring's check only needs that ring and the next, so the
    // checks are collected here and run side by side afterwards; their results go in front of the ring they belong to, as before.
    let mut checks: Vec<(usize, f64, f64)> = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let step = sv.min(dmax - d);
        if step < 1e-6 {
            break;
        }
        let next = kk.off_raw(&regions[checks.len()], -step * S);
        let q = kk.clean(&next);
        if q.is_empty() {
            break;
        }
        // as for the floor's rings: refuse, never leave the middle of a wide shape uncut
        if checks.len() == MAX_OFFSET_RINGS {
            return Err(floor::too_many_rings(
                tr_f("Operation {n}: the V-carve needs more than {limit} rings to reach the middle of a shape. Set a flat depth, or raise the tool's stepover.", &[("n", &(op_index + 1)), ("limit", &MAX_OFFSET_RINGS)]),
                MAX_OFFSET_RINGS,
            ));
        }
        checks.push((vr.len(), step, d));
        regions.push(next);
        d += step;
        let z = -geo.rise(d).min(zmax);
        if d < dmax - 1e-6 {
            for p in q {
                vr.push((p, z));
            }
        }
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    {
        use rayon::prelude::*;
        let found: Vec<Vec<(Path, f64)>> = checks
            .par_iter()
            .zip(regions.par_windows(2))
            .map(|((_, st, dd), pair)| {
                if cancel.is_cancelled() {
                    Vec::new()
                } else {
                    lost_parts(&pair[0], &pair[1], *st, *dd, geo, zmax, dmax, kk, cancel)
                }
            })
            .collect();
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        // from the back, so the insert positions of the earlier rings stay right
        for ((at, ..), parts) in checks.iter().zip(found).rev() {
            vr.splice(*at..*at, parts);
        }
    }
    // the last full step overshoots the centre line: finish with smaller steps so that narrow parts
    // are carved right to their middle, not left with a ridge
    let mut cur = regions.pop().unwrap_or_default();
    drop(regions);
    let mut step = sv;
    for _ in 0..40 {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if d >= dmax - 1e-6 {
            break;
        }
        step /= 2.0;
        if step < 0.01 {
            break;
        }
        let next = kk.off_raw(&cur, -step * S);
        let q = kk.clean(&next);
        if q.is_empty() {
            continue;
        }
        cur = next;
        d += step;
        let z = -geo.rise(d).min(zmax);
        for p in q {
            vr.push((p, z));
        }
        step *= 2.0; // it fitted: try the same step again
    }
    Ok(vr)
}
