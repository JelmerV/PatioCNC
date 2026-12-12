//! Conservative inner-approximation swept-stock clearance proofs.

use super::evidence::StockEvidence;
use super::obstacles::ObstacleChecker;
use super::{dist2_xy, XY_CLEAR_MARGIN, Z_CLEAR_MARGIN};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;

impl StockEvidence {
    /// Conservative inner-approximation check using a pre-filtered candidate sweep slice:
    /// returns `true` ONLY if the entire 2D disk `B(center, radius)` at depth `slice_h >= 0`
    /// is provably covered by the union of sweeps in `cands`.
    fn is_disk_cleared_with_cands(
        &self,
        center: [f64; 2],
        radius: f64,
        slice_h: f64,
        cands: &[u32],
    ) -> bool {
        if cands.is_empty() {
            return false;
        }
        let need_r = radius + XY_CLEAR_MARGIN;
        let need_h = slice_h + Z_CLEAR_MARGIN;
        let mut center_covered = false;
        for &id in cands {
            let s = &self.sweeps[id as usize];
            if s.covers_disk_at(center, need_r, need_h) {
                return true;
            }
            if !center_covered && s.covers_disk_at(center, XY_CLEAR_MARGIN, need_h) {
                center_covered = true;
            }
        }
        if radius <= 1e-6 || !center_covered {
            return false;
        }
        let target_delta = (self.min_flat_r.min(self.max_sweep_r) * 0.65).clamp(0.25, 0.70);
        let steps = ((2.0 * radius) / target_delta).ceil().clamp(2.0, 7.0) as usize;
        let delta = (2.0 * radius) / steps as f64;
        let eps = delta * std::f64::consts::FRAC_1_SQRT_2 + 1e-6;
        let sub_need_r = eps + XY_CLEAR_MARGIN;
        let overlap_r2 = (radius + eps) * (radius + eps);

        let r_edge = (radius - XY_CLEAR_MARGIN).max(0.0);
        if r_edge > 0.0 {
            for probe in [
                [center[0] + r_edge, center[1]],
                [center[0] - r_edge, center[1]],
                [center[0], center[1] + r_edge],
                [center[0], center[1] - r_edge],
            ] {
                if !cands.iter().any(|&id| {
                    self.sweeps[id as usize].covers_disk_at(probe, XY_CLEAR_MARGIN, need_h)
                }) {
                    return false;
                }
            }
        }

        for ix in 0..steps {
            let gx = center[0] - radius + (ix as f64 + 0.5) * delta;
            for iy in 0..steps {
                let gy = center[1] - radius + (iy as f64 + 0.5) * delta;
                if dist2_xy([gx, gy], center) > overlap_r2 {
                    continue;
                }
                let covered = cands.iter().any(|&id| {
                    self.sweeps[id as usize].covers_disk_at([gx, gy], sub_need_r, need_h)
                });
                if !covered {
                    return false;
                }
            }
        }
        true
    }

    /// Conservative continuous 3D cone-envelope clearance proof for a sharp-cone V-bit moving
    /// linearly from `(a_xy, depth=da)` to `(b_xy, depth=db)` (depths positive below `z0`).
    ///
    /// Uses half-step spatial/depth padding, single O(1)-bounded spatial query per segment,
    /// and monotonic vertical slice intervals `[h_m, h_{m+1}]` (top-of-slice cutter/shank radius
    /// checked against bottom-of-slice cleared stock).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::toolpath::strategy::vcarve) fn is_cone_segment_cleared(
        &self,
        a_xy: [f64; 2],
        da: f64,
        b_xy: [f64; 2],
        db: f64,
        geo: &ToolGeo,
        obs: &ObstacleChecker<'_>,
        scratch: &mut Vec<u32>,
    ) -> bool {
        if !(geo.cone && geo.rt == 0.0) || self.sweeps.is_empty() {
            return false;
        }
        let d_max = da.max(db);
        if d_max <= 1e-6 {
            return true;
        }
        if d_max + Z_CLEAR_MARGIN > self.max_depth {
            return false;
        }
        let seg_xy = dist2_xy(a_xy, b_xy).sqrt();
        let seg_z = (db - da).abs();
        let n_steps = ((seg_xy / 0.50).max(seg_z / 0.30).ceil().max(1.0)) as usize;
        if n_steps > 72 {
            return false;
        }
        let pad_xy = 0.5 * seg_xy / n_steps as f64;
        let pad_z = 0.5 * seg_z / n_steps as f64;

        let max_r = obs.cutter_radius_at(geo, d_max + pad_z, 0.0) + pad_xy + XY_CLEAR_MARGIN;
        let lo = [a_xy[0].min(b_xy[0]) - max_r, a_xy[1].min(b_xy[1]) - max_r];
        let hi = [a_xy[0].max(b_xy[0]) + max_r, a_xy[1].max(b_xy[1]) + max_r];
        let min_h = (da.min(db) * 0.25).max(Z_CLEAR_MARGIN);
        if !self
            .grid
            .query_aabb_candidates(&self.sweeps, self.max_depth, lo, hi, min_h, scratch)
        {
            return false;
        }

        for i in 0..=n_steps {
            let t = i as f64 / n_steps as f64;
            let p = [
                a_xy[0] + (b_xy[0] - a_xy[0]) * t,
                a_xy[1] + (b_xy[1] - a_xy[1]) * t,
            ];
            let d_eff = da + (db - da) * t + pad_z;
            if d_eff <= 1e-6 {
                continue;
            }
            let top_r = obs.cutter_radius_at(geo, d_eff, 0.0) + pad_xy;
            if self.is_disk_cleared_with_cands(p, top_r, d_eff, scratch) {
                continue;
            }
            let n_slices = (d_eff / 0.8).ceil().clamp(2.0, 5.0) as usize;
            let mut all_slices_ok = true;
            for m in 0..n_slices {
                let h_top = d_eff * (m as f64 / n_slices as f64);
                let h_bot = d_eff * ((m + 1) as f64 / n_slices as f64);
                let r_slice = obs.cutter_radius_at(geo, d_eff, h_top) + pad_xy;
                if !self.is_disk_cleared_with_cands(p, r_slice, h_bot, scratch) {
                    all_slices_ok = false;
                    break;
                }
            }
            if !all_slices_ok {
                return false;
            }
        }
        true
    }

    /// True if every segment of `points` (with depths shifted by `z0` = 0, i.e. `z <= 0`) at the
    /// given depth cap `cap_z <= 0` is 100% proven cleared by prior committed flat sweeps.
    pub(in crate::toolpath::strategy::vcarve) fn is_path_cleared(
        &self,
        points: &[[f64; 3]],
        cap_z: f64,
        geo: &ToolGeo,
        obs: &ObstacleChecker<'_>,
        cancel: &Cancel,
    ) -> Result<bool, GenError> {
        if !self.has_flat_sweeps || !(geo.cone && geo.rt == 0.0) || points.len() < 2 {
            return Ok(false);
        }
        if (-cap_z) + Z_CLEAR_MARGIN > self.max_flat_depth {
            return Ok(false);
        }
        let mut scratch = Vec::with_capacity(64);
        for (i, w) in points.windows(2).enumerate() {
            if i.is_multiple_of(256) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            // `is_cone_segment_cleared` refuses a long segment outright (a floor raster
            // line can span the whole floor), so check it in pieces of at most 24 mm.
            let pieces = (dist2_xy([w[0][0], w[0][1]], [w[1][0], w[1][1]]).sqrt() / 24.0)
                .ceil()
                .max(1.0) as usize;
            let at = |t: f64| {
                let p: [f64; 3] = std::array::from_fn(|i| w[0][i] + (w[1][i] - w[0][i]) * t);
                ([p[0], p[1]], (-p[2].max(cap_z)).max(0.0))
            };
            for piece in 0..pieces {
                let (a, da) = at(piece as f64 / pieces as f64);
                let (b, db) = at((piece + 1) as f64 / pieces as f64);
                if !self.is_cone_segment_cleared(a, da, b, db, geo, obs, &mut scratch) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
