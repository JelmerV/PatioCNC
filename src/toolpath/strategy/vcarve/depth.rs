//! Depth-aware roughing and complete variable-depth finishing planner (Phase 2 + Stage A).
//!
//! Replaces whole-path capped pass repetition with explicit machining stages:
//! 1. Optional flat-end-mill clearing (`FlatRough`, emitted by `vcarve.rs` on tool slot 1).
//! 2. `VRough` levels `j = 1..=L`: rough only where `d_f(s) > j * P`, splitting segments at
//!    exact `d_f = k * P` crossings with `rough_depth_j(s) = min(max(0, d_f(s) - P), j * P)`.
//! 3. `FloorFinish`: finish interior/residual V-bit floor rings at target depth once before
//!    the final engraving pass (never repeated in `VFinish`).
//! 4. `VFinish`: complete variable-depth traversal of all medial engraving paths at exact
//!    `d_f(s)`, plus capped wall perimeters and offset-fallback contours at target depth.
//!
//! Shallow paths (`max d_f <= P`) emit zero roughing tasks and are cut once on their final pass.
use super::floor::FloorStrategies;
use super::medial::{Boundary, CutPath};
use super::route::{
    emit_best_multipass_candidate, emit_stage_tasks, PathRole, SegmentKind, Stage, StageTask, VPath,
};
use super::simplify::{simplify_stage_tasks, simplify_vpath, SimplifyConfig};
use super::stock::{ObstacleChecker, StockEvidence};
use crate::model::Tool;
use crate::opkind::Setting;
use crate::toolpath::input::PlanEnv;
use crate::toolpath::note::{Note, NoteCode, Unit};
use crate::toolpath::oppath::{Cancel, GenError, PathBuilder};
use crate::toolpath::ToolGeo;

const EPS: f64 = 1e-6;
/// Explicit cap on V-bit depth roughing levels (matches flat clearing's 5,000-pass guard).
const MAX_ROUGH_LEVELS: usize = 5_000;
/// Explicit cap on total interpolated points produced by threshold splitting on a single polyline.
const MAX_SPLIT_POINTS: usize = 500_000;

/// Stage-partitioned tasks ready for ordered emission (preserving provenance and optional DFS baselines).
#[derive(Debug)]
pub(super) struct DepthPlan {
    /// `rough_levels[j - 1]` holds all active V-bit roughing tasks for rough level `j >= 1`.
    pub(super) rough_levels: Vec<Vec<StageTask>>,
    /// Interior/residual V-bit floor rings finished at target depth before `v_finish`.
    pub(super) floor_finish: Vec<StageTask>,
    /// Complete final variable-depth medial engraving, wall perimeter, and offset-fallback tasks.
    pub(super) v_finish: Vec<StageTask>,
}

/// Split a polyline at every exact crossing `d_f(s) = k * pass_depth` (`k >= 1`) so that
/// every resulting subsegment lies wholly within one band `[(k - 1) * P, k * P]` and
/// `rough_depth_j(s) = min(max(0, d_f(s) - P), j * P)` is exact linear on every subsegment.
/// Returns `Ok(None)` if splitting would exceed the explicit point/level budget.
pub(super) fn split_at_thresholds(
    points: &[[f64; 3]],
    pass_depth: f64,
    cancel: &Cancel,
) -> Result<Option<CutPath>, GenError> {
    if points.len() < 2 || pass_depth <= 0.0 {
        return Ok(Some(points.to_vec()));
    }
    let mut out = Vec::with_capacity(points.len() + 8);
    out.push(points[0]);
    for (seg_idx, seg) in points.windows(2).enumerate() {
        if seg_idx.is_multiple_of(1024) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let a = seg[0];
        let b = seg[1];
        let da = -a[2];
        let db = -b[2];
        let diff = db - da;
        if diff.abs() > 1e-9 {
            let lo = da.min(db);
            let hi = da.max(db);
            let k_start = ((lo / pass_depth).floor() as i64 + 1).max(1);
            let k_end = ((hi / pass_depth).ceil() as i64 - 1).max(0);
            if k_start <= k_end {
                if (k_end - k_start) as usize > MAX_ROUGH_LEVELS {
                    return Ok(None);
                }
                let iter: Box<dyn Iterator<Item = i64>> = if diff > 0.0 {
                    Box::new(k_start..=k_end)
                } else {
                    Box::new((k_start..=k_end).rev())
                };
                for k in iter {
                    let target_d = k as f64 * pass_depth;
                    if target_d > lo + 1e-9 && target_d < hi - 1e-9 {
                        let t = ((target_d - da) / diff).clamp(0.0, 1.0);
                        let p = [
                            a[0] + (b[0] - a[0]) * t,
                            a[1] + (b[1] - a[1]) * t,
                            -target_d,
                        ];
                        if out.last().is_none_or(|prev| !same_pt(*prev, p)) {
                            out.push(p);
                            if out.len() > MAX_SPLIT_POINTS {
                                return Ok(None);
                            }
                        }
                    }
                }
            }
        }
        if out.last().is_none_or(|prev| !same_pt(*prev, b)) {
            out.push(b);
            if out.len() > MAX_SPLIT_POINTS {
                return Ok(None);
            }
        }
    }
    Ok(Some(out))
}

#[inline]
fn same_pt(a: [f64; 3], b: [f64; 3]) -> bool {
    (a[0] - b[0]).abs() <= 1e-9 && (a[1] - b[1]).abs() <= 1e-9 && (a[2] - b[2]).abs() <= 1e-9
}

#[inline]
pub(super) fn rough_depth(df: f64, level: usize, pass_depth: f64) -> f64 {
    let cap = level as f64 * pass_depth;
    (df - pass_depth).max(0.0).min(cap)
}

/// Extract depth-restricted roughing runs for a variable-depth sharp-cone medial path across
/// levels `1..=levels`. Returns `Ok(None)` if any split subsegment fails either the swept-cone
/// boundary revalidation, budget limit, or constructive same-centerline axial-increment proof,
/// signaling conservative fallback.
fn extract_variable_rough_levels(
    vp: &VPath,
    levels: usize,
    pass_depth: f64,
    boundary: &Boundary,
    geo: &ToolGeo,
    cancel: &Cancel,
) -> Result<Option<Vec<Vec<VPath>>>, GenError> {
    let Some(split) = split_at_thresholds(&vp.points, pass_depth, cancel)? else {
        return Ok(None);
    };
    if split.len() < 2 {
        return Ok(Some(vec![Vec::new(); levels]));
    }
    let is_closed = vp.is_closed();
    let mut per_level: Vec<Vec<VPath>> = Vec::with_capacity(levels);

    for level in 1..=levels {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let threshold = level as f64 * pass_depth;
        let mut runs: Vec<(bool, bool, CutPath)> = Vec::new();
        let mut cur: Option<(bool, CutPath)> = None;
        let seg_count = split.len() - 1;

        for (seg_idx, seg) in split.windows(2).enumerate() {
            if seg_idx.is_multiple_of(1024) && cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let u = seg[0];
            let v = seg[1];
            let du = -u[2];
            let dv = -v[2];
            let active = du.max(dv) > threshold + EPS;
            if active {
                let ru = rough_depth(du, level, pass_depth);
                let rv = rough_depth(dv, level, pass_depth);
                let prev_u = if level == 1 {
                    0.0
                } else {
                    rough_depth(du, level - 1, pass_depth)
                };
                let prev_v = if level == 1 {
                    0.0
                } else {
                    rough_depth(dv, level - 1, pass_depth)
                };
                if ru > prev_u + pass_depth + EPS || rv > prev_v + pass_depth + EPS {
                    return Ok(None);
                }
                if !boundary.permits_cone([u[0], u[1]], [v[0], v[1]], geo.r_at(ru), geo.r_at(rv)) {
                    return Ok(None);
                }
                let pu = [u[0], u[1], -ru];
                let pv = [v[0], v[1], -rv];
                match &mut cur {
                    Some((_, pts)) => {
                        if pts.last().is_none_or(|p| !same_pt(*p, pv)) {
                            pts.push(pv);
                        }
                    }
                    None => {
                        cur = Some((seg_idx == 0, vec![pu, pv]));
                    }
                }
                if seg_idx + 1 == seg_count {
                    if let Some((touches_start, pts)) = cur.take() {
                        runs.push((touches_start, true, pts));
                    }
                }
            } else if let Some((touches_start, pts)) = cur.take() {
                runs.push((touches_start, false, pts));
            }
        }
        if let Some((touches_start, pts)) = cur.take() {
            runs.push((touches_start, false, pts));
        }

        if is_closed && runs.len() >= 2 && runs[0].0 && runs.last().unwrap().1 {
            let (_, _, first_pts) = runs.remove(0);
            let (_, _, mut last_pts) = runs.pop().unwrap();
            if first_pts.len() >= 2 {
                last_pts.extend_from_slice(&first_pts[1..]);
            }
            runs.push((false, false, last_pts));
        }

        let mut seen_edges: std::collections::HashSet<([i64; 3], [i64; 3])> =
            std::collections::HashSet::new();
        let edge_key = |a: [f64; 3], b: [f64; 3]| -> ([i64; 3], [i64; 3]) {
            let qa = [
                (a[0] * 1e5).round() as i64,
                (a[1] * 1e5).round() as i64,
                (a[2] * 1e5).round() as i64,
            ];
            let qb = [
                (b[0] * 1e5).round() as i64,
                (b[1] * 1e5).round() as i64,
                (b[2] * 1e5).round() as i64,
            ];
            if qa <= qb {
                (qa, qb)
            } else {
                (qb, qa)
            }
        };

        let mut level_paths = Vec::with_capacity(runs.len());
        for (_, _, pts) in runs {
            if pts.len() < 2 {
                continue;
            }
            let closed_run = is_closed && same_pt(pts[0], *pts.last().unwrap());
            let slice = if closed_run {
                if pts
                    .windows(2)
                    .all(|w| seen_edges.contains(&edge_key(w[0], w[1])))
                {
                    continue;
                }
                &pts[..]
            } else {
                let mut start = 0usize;
                let mut end = pts.len();
                while end - start >= 2 && seen_edges.contains(&edge_key(pts[start], pts[start + 1]))
                {
                    start += 1;
                }
                while end - start >= 2 && seen_edges.contains(&edge_key(pts[end - 2], pts[end - 1]))
                {
                    end -= 1;
                }
                if end - start < 2 {
                    continue;
                }
                let s = &pts[start..end];
                if s.windows(2)
                    .all(|w| seen_edges.contains(&edge_key(w[0], w[1])))
                {
                    continue;
                }
                s
            };
            for w in slice.windows(2) {
                seen_edges.insert(edge_key(w[0], w[1]));
            }
            let final_pts = slice.to_vec();
            let is_closed_final = is_closed && same_pt(final_pts[0], *final_pts.last().unwrap());
            let rev = !is_closed_final;
            let seg_kinds = vec![SegmentKind::Roughing; final_pts.len().saturating_sub(1)];
            level_paths.push(VPath::with_provenance(
                final_pts,
                seg_kinds,
                vp.role,
                Stage::VRough(level),
                rev,
            ));
        }
        per_level.push(level_paths);
    }

    for seg in split.windows(2) {
        let du = -seg[0][2];
        let dv = -seg[1][2];
        let prior_u = rough_depth(du, levels, pass_depth);
        let prior_v = rough_depth(dv, levels, pass_depth);
        if du > prior_u + pass_depth + EPS || dv > prior_v + pass_depth + EPS {
            return Ok(None);
        }
    }

    Ok(Some(per_level))
}

/// Conservative fallback: emit complete depth-capped copies of `vp` for `1..=levels`
/// (matching Phase 0/1 capped depth spacing) before the full final pass.
fn conservative_capped_rough_levels(vp: &VPath, levels: usize) -> Vec<VPath> {
    let total_passes = levels + 1;
    let d_max = vp.max_depth();
    (1..=levels)
        .map(|level| {
            let cap_z = -d_max * level as f64 / total_passes as f64;
            let pts: CutPath = vp
                .points
                .iter()
                .map(|&[x, y, z]| [x, y, z.max(cap_z)])
                .collect();
            let seg_kinds: Vec<SegmentKind> = vp
                .seg_kinds
                .iter()
                .map(|&k| match k {
                    SegmentKind::RepeatedTraversal | SegmentKind::OptionalTransit => k,
                    _ => SegmentKind::Roughing,
                })
                .collect();
            VPath::with_provenance(pts, seg_kinds, vp.role, Stage::VRough(level), vp.reversible)
        })
        .collect()
}

fn checked_rough_levels(d_max: f64, pass_depth: f64) -> Result<usize, GenError> {
    if d_max <= pass_depth + EPS {
        return Ok(0);
    }
    if !(pass_depth.is_finite() && pass_depth > 0.0) {
        return Err(Note::error(
            NoteCode::VcarvePassDepthInvalid,
            "V-carve pass depth must be positive and finite.",
        )
        .setting(Setting::PassDepth)
        .value("pass", pass_depth, Unit::Mm)
        .into());
    }
    let levels = ((d_max - pass_depth) / pass_depth - 1e-9).ceil().max(1.0) as usize;
    if levels > MAX_ROUGH_LEVELS {
        return Err(Note::error(
            NoteCode::VcarveTooManyRoughLevels,
            format!(
                "V-carve depth planning would require {levels} roughing levels (limit {MAX_ROUGH_LEVELS}); raise the pass depth."
            ),
        )
        .setting(Setting::PassDepth)
        .value("levels", levels as f64, Unit::Count)
        .value("pass", pass_depth, Unit::Mm)
        .into());
    }
    Ok(levels)
}

/// Build the complete stage-ordered `DepthPlan` from prepared contour V-carve paths.
pub(super) fn build_depth_plan(
    paths: &[VPath],
    boundary: &Boundary,
    geo: &ToolGeo,
    pass_depth: f64,
    cancel: &Cancel,
) -> Result<DepthPlan, GenError> {
    let mut max_levels = 0usize;
    for vp in paths {
        let levels = checked_rough_levels(vp.max_depth(), pass_depth)?;
        max_levels = max_levels.max(levels);
    }

    let mut rough_levels: Vec<Vec<StageTask>> = vec![Vec::new(); max_levels];
    let mut floor_finish: Vec<StageTask> = Vec::new();
    let mut v_finish: Vec<StageTask> = Vec::new();
    let sharp = geo.cone && geo.rt == 0.0;

    for (idx, vp) in paths.iter().enumerate() {
        if idx.is_multiple_of(128) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        if vp.role == PathRole::FloorInterior {
            floor_finish.push(StageTask::single(vp.clone()));
            continue;
        }
        let levels = checked_rough_levels(vp.max_depth(), pass_depth)?;
        if levels > 0 {
            if vp.role == PathRole::Medial && sharp {
                if let Some(extracted) =
                    extract_variable_rough_levels(vp, levels, pass_depth, boundary, geo, cancel)?
                {
                    for (lvl_idx, lvl_paths) in extracted.into_iter().enumerate() {
                        rough_levels[lvl_idx].extend(lvl_paths.into_iter().map(StageTask::single));
                    }
                } else {
                    for (lvl_idx, capped) in conservative_capped_rough_levels(vp, levels)
                        .into_iter()
                        .enumerate()
                    {
                        rough_levels[lvl_idx].push(StageTask::single(capped));
                    }
                }
            } else {
                for level in 1..=levels {
                    let pts: CutPath = vp
                        .points
                        .iter()
                        .map(|&[x, y, z]| {
                            let d = rough_depth(-z, level, pass_depth);
                            [x, y, -d]
                        })
                        .collect();
                    if pts.iter().any(|p| p[2] < -EPS) {
                        let seg_kinds = vec![SegmentKind::Roughing; pts.len().saturating_sub(1)];
                        rough_levels[level - 1].push(StageTask::single(VPath::with_provenance(
                            pts,
                            seg_kinds,
                            vp.role,
                            Stage::VRough(level),
                            vp.reversible,
                        )));
                    }
                }
            }
        }

        // Complete final pass at exact target depth in VFinish.
        v_finish.push(StageTask::single(vp.clone()));
    }

    Ok(DepthPlan {
        rough_levels,
        floor_finish,
        v_finish,
    })
}

/// Emit all V-bit stages in normative Phase 2/3 order:
/// `VRough (level 1..=L) -> FloorFinish -> VFinish`.
///
/// Streams depth-restricted roughing subgraphs one level at a time so all intermediate
/// roughing graphs are never retained simultaneously, and passes bounded `(opt, dfs)`
/// candidates into complete-plan stage routing (`route::emit_stage_tasks`).
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_depth_plan(
    b: &mut PathBuilder,
    medial_graphs: &[super::graph::MedialGraph],
    contour_paths: &[VPath],
    floor_strategies: &FloorStrategies,
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    env: &PlanEnv,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    link_step: f64,
    motion: Option<f64>,
    stock: &mut StockEvidence,
    cancel: &Cancel,
) -> Result<(), GenError> {
    if medial_graphs.is_empty() && contour_paths.is_empty() && floor_strategies.is_empty() {
        return Ok(());
    }
    let simp_cfg = SimplifyConfig::for_operation(geo, floor_strategies.simp_xy_tol_mm, motion);
    // Phase 6: simplify constant-Z contour paths (WallPerimeter / OffsetFallback / FloorInterior)
    // ONCE at their full target depth so every derived VRough level and VFinish pass walks
    // bit-for-bit identical XY vertices (zero pass-to-pass lateral mismatch).
    let mut simplified_contours: Vec<VPath> = Vec::with_capacity(contour_paths.len());
    for vp in contour_paths {
        simplified_contours.push(simplify_vpath(
            vp, boundary, geo, pass_depth, &simp_cfg, cancel,
        )?);
    }
    let mut plan = build_depth_plan(&simplified_contours, boundary, geo, pass_depth, cancel)?;
    let sharp = geo.cone && geo.rt == 0.0;

    // Plan preserved medial graphs directly (streaming roughing subgraphs level-by-level + full finish graph).
    for g in medial_graphs {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let finish_tasks = g.plan_stage_tasks(Stage::VFinish, cancel)?;
        let levels = checked_rough_levels(g.max_depth(), pass_depth)?;
        if levels > 0 {
            if plan.rough_levels.len() < levels {
                plan.rough_levels.resize_with(levels, Vec::new);
            }
            let saved_lens: Vec<usize> = plan.rough_levels[..levels].iter().map(Vec::len).collect();
            let mut graph_rough_ok =
                sharp && g.verify_final_axial_proof(levels, pass_depth, cancel)?;
            if graph_rough_ok {
                for level in 1..=levels {
                    // Build, plan, and immediately drop each level's roughing subgraph (no multi-level retention).
                    let Some(sub) =
                        g.roughing_subgraph(level, pass_depth, boundary, geo, cancel)?
                    else {
                        graph_rough_ok = false;
                        break;
                    };
                    let lvl_tasks = sub.plan_stage_tasks(Stage::VRough(level), cancel)?;
                    plan.rough_levels[level - 1].extend(lvl_tasks);
                }
            }
            if !graph_rough_ok {
                // Roll back any partial roughing levels from this graph and fall back conservatively.
                for (lvl_idx, &saved) in saved_lens.iter().enumerate() {
                    plan.rough_levels[lvl_idx].truncate(saved);
                }
                for task in &finish_tasks {
                    let opt_caps = conservative_capped_rough_levels(&task.primary, levels);
                    let alt_caps = task
                        .alt
                        .as_ref()
                        .map(|a| conservative_capped_rough_levels(a, levels));
                    for lvl_idx in 0..levels {
                        let st = match &alt_caps {
                            Some(ac) => StageTask::with_baseline(
                                opt_caps[lvl_idx].clone(),
                                ac[lvl_idx].clone(),
                            ),
                            None => StageTask::single(opt_caps[lvl_idx].clone()),
                        };
                        plan.rough_levels[lvl_idx].push(st);
                    }
                }
            }
        }
        plan.v_finish.extend(finish_tasks);
    }
    plan.rough_levels.retain(|lvl| !lvl.is_empty());

    let obs = ObstacleChecker::new(env, tool, z0, sz);
    let machine = &env.motion;
    let mut pass_counter = 0u32;
    let mut had_prior_v_cut = false;

    for lvl_tasks in &plan.rough_levels {
        // Phase 4: omit/clip V-bit roughing intervals whose full cone envelope is already
        // proven cleared by committed prior sweeps (e.g. flat-end-mill clearance).
        let mut active_tasks = stock.filter_rough_tasks(lvl_tasks, geo, &obs, cancel)?;
        if active_tasks.is_empty() {
            continue;
        }
        // Phase 6: bounded deterministic XYZ simplification on medial roughing tasks
        // (contour tasks were already simplified once at full target depth).
        simplify_stage_tasks(
            &mut active_tasks,
            boundary,
            geo,
            pass_depth,
            &simp_cfg,
            true,
            cancel,
        )?;
        emit_stage_tasks(
            b,
            &active_tasks,
            boundary,
            geo,
            tool,
            machine,
            z0,
            sz,
            pass_depth,
            link_step,
            &mut pass_counter,
            had_prior_v_cut,
            &obs,
            stock,
            cancel,
        )?;
        had_prior_v_cut = true;
    }

    let mut floor_cands = floor_strategies.as_stage_task_candidates();
    if !plan.floor_finish.is_empty() {
        if floor_cands.is_empty() {
            floor_cands.push(plan.floor_finish);
        } else {
            for cand in &mut floor_cands {
                cand.extend(plan.floor_finish.iter().cloned());
            }
        }
    }
    if !floor_cands.is_empty() {
        for cand in &mut floor_cands {
            simplify_stage_tasks(cand, boundary, geo, pass_depth, &simp_cfg, false, cancel)?;
        }
        emit_best_multipass_candidate(
            b,
            &floor_cands,
            boundary,
            geo,
            tool,
            machine,
            z0,
            sz,
            pass_depth,
            link_step,
            &mut pass_counter,
            had_prior_v_cut,
            &obs,
            stock,
            cancel,
        )?;
        had_prior_v_cut = true;
    }

    // Complete final variable-depth engraving and wall finish is NEVER omitted based on stock.
    if !plan.v_finish.is_empty() {
        simplify_stage_tasks(
            &mut plan.v_finish,
            boundary,
            geo,
            pass_depth,
            &simp_cfg,
            true,
            cancel,
        )?;
        emit_stage_tasks(
            b,
            &plan.v_finish,
            boundary,
            geo,
            tool,
            machine,
            z0,
            sz,
            pass_depth,
            link_step,
            &mut pass_counter,
            had_prior_v_cut,
            &obs,
            stock,
            cancel,
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::Path;
    use crate::model::Tool;
    use crate::toolpath::geom::S;

    fn sharp_90_geo() -> ToolGeo {
        let t = Tool {
            id: "v90".into(),
            name: "90 deg".into(),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle: 90.0,
            flutes: 2,
            dia: 16.0,
            rpm: 16000.0,
            feed: 1200.0,
            plunge: 400.0,
            so: 40.0,
            pd: 2.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 0.0,
            shank: 0.0,
            stick: 0.0,
            color: None,
            number: None,
            length_offset: None,
        };
        ToolGeo::new(&t)
    }

    fn big_safe_boundary() -> Boundary {
        let s = S as i64;
        let rect: Path = vec![
            [-100 * s, -100 * s],
            [300 * s, -100 * s],
            [300 * s, 300 * s],
            [-100 * s, 300 * s],
        ];
        Boundary::new(&[rect])
    }

    #[test]
    fn threshold_split_and_rough_levels_on_0_to_6_profile() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![
                [0.0, 0.0, 0.0],
                [60.0, 0.0, -6.0],
                [80.0, 0.0, -6.0],
                [140.0, 0.0, 0.0],
            ],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert_eq!(
            plan.rough_levels.len(),
            2,
            "6 mm depth with 2 mm stepdown needs 2 rough levels"
        );
        assert!(plan.floor_finish.is_empty());
        assert_eq!(plan.v_finish.len(), 1);
        assert_eq!(plan.rough_levels[0].len(), 1);
        let r1 = &plan.rough_levels[0][0].primary.points;
        assert!(
            (r1[0][0] - 20.0).abs() < 1e-6 && r1[0][2].abs() < 1e-6,
            "r1 start: {:?}",
            r1[0]
        );
        assert!((r1.last().unwrap()[0] - 120.0).abs() < 1e-6 && r1.last().unwrap()[2].abs() < 1e-6);
        assert!(r1.iter().all(|p| p[2] >= -2.0 - 1e-9 && p[2] <= 1e-9));
        assert!(r1.iter().any(|p| (p[2] + 2.0).abs() < 1e-6));
        assert_eq!(plan.rough_levels[0][0].primary.stage, Stage::VRough(1));
        assert!(plan.rough_levels[0][0]
            .primary
            .seg_kinds
            .iter()
            .all(|&k| k == SegmentKind::Roughing));

        assert_eq!(plan.rough_levels[1].len(), 1);
        let r2 = &plan.rough_levels[1][0].primary.points;
        assert!(
            (r2[0][0] - 40.0).abs() < 1e-6 && (r2[0][2] + 2.0).abs() < 1e-6,
            "r2 start: {:?}",
            r2[0]
        );
        assert!(
            (r2.last().unwrap()[0] - 100.0).abs() < 1e-6
                && (r2.last().unwrap()[2] + 2.0).abs() < 1e-6
        );
        assert!(r2
            .iter()
            .all(|p| p[2] >= -4.0 - 1e-9 && p[2] <= -2.0 + 1e-9));
        assert!(r2.iter().any(|p| (p[2] + 4.0).abs() < 1e-6));

        assert_eq!(plan.v_finish[0].primary.points.first().unwrap()[0], 0.0);
        assert_eq!(plan.v_finish[0].primary.points.last().unwrap()[0], 140.0);
        assert_eq!(plan.v_finish[0].primary.stage, Stage::VFinish);
    }

    #[test]
    fn threshold_exactly_on_vertex_and_flat_plateau_at_3mm() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![
                [0.0, 0.0, 0.0],
                [20.0, 0.0, -2.0],
                [30.0, 0.0, -3.0],
                [70.0, 0.0, -3.0],
                [80.0, 0.0, -2.0],
                [100.0, 0.0, 0.0],
            ],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert_eq!(plan.rough_levels.len(), 1);
        let r1 = &plan.rough_levels[0][0].primary.points;
        assert!((r1[0][0] - 20.0).abs() < 1e-6 && r1[0][2].abs() < 1e-6);
        assert!((r1.last().unwrap()[0] - 80.0).abs() < 1e-6 && r1.last().unwrap()[2].abs() < 1e-6);
        assert!(r1
            .iter()
            .any(|p| (p[0] - 30.0).abs() < 1e-6 && (p[2] + 1.0).abs() < 1e-6));
        assert!(r1
            .iter()
            .any(|p| (p[0] - 70.0).abs() < 1e-6 && (p[2] + 1.0).abs() < 1e-6));
    }

    #[test]
    fn disconnected_deep_lobes_split_roughing_but_finish_is_single_continuous_path() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, -5.0],
                [20.0, 0.0, -1.5],
                [80.0, 0.0, -1.5],
                [90.0, 0.0, -5.0],
                [100.0, 0.0, 0.0],
            ],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert_eq!(plan.rough_levels.len(), 2);
        assert_eq!(
            plan.rough_levels[0].len(),
            2,
            "level 1 must split into two separate lobe runs"
        );
        assert_eq!(
            plan.rough_levels[1].len(),
            2,
            "level 2 must split into two separate core runs"
        );
        assert_eq!(
            plan.v_finish.len(),
            1,
            "finish stays one continuous traversal including the shallow bridge"
        );
    }

    #[test]
    fn closed_variable_depth_loop_merges_deep_interval_across_seam() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![
                [0.0, 0.0, -5.0],
                [20.0, 0.0, -1.0],
                [20.0, 20.0, -1.0],
                [0.0, 20.0, -5.0],
                [0.0, 0.0, -5.0],
            ],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert_eq!(plan.rough_levels.len(), 2);
        assert_eq!(
            plan.rough_levels[0].len(),
            1,
            "seam wrap-around must merge into 1 continuous roughing arc"
        );
        assert_eq!(
            plan.rough_levels[1].len(),
            1,
            "level 2 seam wrap-around must merge into 1 arc"
        );
    }

    #[test]
    fn single_pass_job_has_no_roughing_and_no_duplication() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![[0.0, 0.0, 0.0], [50.0, 0.0, -1.9], [100.0, 0.0, 0.0]],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert!(
            plan.rough_levels.is_empty(),
            "single-pass path must not generate roughing tasks"
        );
        assert_eq!(plan.v_finish.len(), 1);
    }

    #[test]
    fn unsafe_boundary_triggers_conservative_capped_fallback() {
        let geo = sharp_90_geo();
        let s = S as i64;
        let tiny: Path = vec![[0, 0], [2 * s, 0], [2 * s, 2 * s], [0, 2 * s]];
        let boundary = Boundary::new(&[tiny]);
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![[0.0, 1.0, 0.0], [1.0, 1.0, -6.0], [2.0, 1.0, 0.0]],
            PathRole::Medial,
            true,
        );
        let plan = build_depth_plan(&[vp], &boundary, &geo, 2.0, &cancel).unwrap();
        assert_eq!(plan.rough_levels.len(), 2);
        assert_eq!(
            plan.rough_levels[0][0].primary.points.first().unwrap()[0],
            0.0
        );
        assert_eq!(
            plan.rough_levels[0][0].primary.points.last().unwrap()[0],
            2.0
        );
    }

    #[test]
    fn excessive_roughing_levels_returns_actionable_error() {
        let geo = sharp_90_geo();
        let boundary = big_safe_boundary();
        let cancel = Cancel::never();
        let vp = VPath::with_role(
            vec![[0.0, 0.0, 0.0], [10.0, 0.0, -10.0]],
            PathRole::Medial,
            true,
        );
        let err = build_depth_plan(&[vp], &boundary, &geo, 0.0005, &cancel).unwrap_err();
        assert!(matches!(err, GenError::Failed(msg) if msg.contains("roughing levels")));
    }
}
