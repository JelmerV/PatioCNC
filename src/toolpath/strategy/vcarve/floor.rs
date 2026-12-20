//! Flat-floor and residual-floor clearing optimization (Phase 5).
//!
//! Derives V-bit floor stepover directly from actual sharp-cone geometry and cusp tolerance
//! (`s = 2 * h_eff * tan(theta/2)`), refuses infeasible tolerances or budgets with actionable
//! diagnostics rather than silently coarsening, and compares three validated strategies at
//! equivalent floor quality by actual estimated machine time:
//! 1. Connected contour-parallel (inward-chained concentric rings with validated bridges).
//! 2. Clipped boustrophedon raster (principal-axis / X / Y orientations) + perimeter cleanup.
//! 3. Existing concentric ring baseline (`floor_rings_cancel`).

use super::medial::{Boundary, CutPath};
use super::route::{PathRole, SegmentKind, Stage, StageTask, VPath};
use super::sliver;
use crate::clip::{self, Path};
use crate::i18n::tr_f;
use crate::model::Tool;
use crate::opkind::Setting;
use crate::role::ToolRole;
use crate::toolpath::geom::{clean_paths, dist2, inside_eo, off_raw, path_f, S};
use crate::toolpath::note::{Note, NoteCode, Unit};
use crate::toolpath::oppath::{Cancel, GenError};
use crate::toolpath::ToolGeo;

/// Default nominal cusp height (mm) for full V-bit-only flat floors (matches legacy `0.24 * tn`).
pub(super) const DEFAULT_FULL_CUSP_MM: f64 = 0.12;
/// Default nominal cusp height (mm) for residual V-bit floor patches beside a flat end mill
/// (matches legacy `0.13 * tn`).
pub(super) const DEFAULT_RESIDUAL_CUSP_MM: f64 = 0.065;
/// Conservative postprocessor XY/Z coordinate rounding allowance (mm; covers imperial 4-dec 0.00254 mm).
const POST_ROUND_ALLOWANCE_MM: f64 = 0.003;
/// Smallest numerically/practically valid floor stepover (mm); narrower targets fail with advice
/// rather than silently coarsening.
const MIN_STEP_MM: f64 = 0.008;
/// Ring budget matching existing V-carve floor safety limit.
const MAX_FLOOR_RINGS: usize = 4_000;
/// Equivalent scanline budget for clipped raster floor clearing.
const MAX_RASTER_LINES: usize = 4_000;
/// Maximum raster segments per floor patch to bound CPU and memory.
const MAX_RASTER_SEGMENTS: usize = 40_000;

/// Single source of truth for end-to-end floor quality budgeting shared between floor clearing
/// and trajectory simplification.
#[derive(Clone, Copy, Debug)]
pub(super) struct FloorToleranceBudget {
    /// Target nominal cusp height (mm).
    #[allow(dead_code)]
    pub(super) target_cusp_mm: f64,
    /// Derived V-bit floor stepover (mm), accounting for simplification + post rounding.
    pub(super) step_mm: f64,
    /// Maximum allowed XY simplification deviation (mm) on floor contours (scales with cusp and `geo.tn`).
    pub(super) simp_xy_tol_mm: f64,
    /// Legal half-width (mm) inside `WallPerimeter` already proven covered within floor tolerance
    /// (replaces legacy hardcoded `0.075 * geo.tn` exclusion).
    pub(super) interior_inset_mm: f64,
}

/// Validated, coverage-complete candidate strategies for the interior/residual floor (`FloorFinish`),
/// evaluated by exact machine time in `plan()`.
pub(super) struct FloorStrategies {
    pub(super) candidates: Vec<Vec<VPath>>,
    /// Simplification XY tolerance budget (mm) required to preserve this floor's cusp contract.
    pub(super) simp_xy_tol_mm: f64,
}

impl FloorStrategies {
    pub(super) fn empty() -> Self {
        Self {
            candidates: Vec::new(),
            simp_xy_tol_mm: 0.012,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.candidates.is_empty() || self.candidates.iter().all(Vec::is_empty)
    }

    pub(super) fn max_depth(&self) -> f64 {
        self.candidates
            .iter()
            .flat_map(|c| c.iter())
            .map(VPath::max_depth)
            .fold(0.0_f64, f64::max)
    }

    pub(super) fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self
                .candidates
                .iter()
                .map(|c| 24 + c.iter().map(VPath::bytes).sum::<usize>())
                .sum::<usize>()
    }

    /// Clears the floors of `self` and of `other` together: candidate `i` of
    /// the result runs candidate `i` of both (the last one of a list that is shorter).
    pub(super) fn merged(self, other: Self) -> Self {
        if other.is_empty() {
            return self;
        }
        if self.is_empty() {
            return other;
        }
        let n = self.candidates.len().max(other.candidates.len());
        let pick = |c: &[Vec<VPath>], i: usize| c[i.min(c.len() - 1)].clone();
        Self {
            candidates: (0..n)
                .map(|i| {
                    let mut cand = pick(&self.candidates, i);
                    cand.extend(pick(&other.candidates, i));
                    cand
                })
                .collect(),
            simp_xy_tol_mm: self.simp_xy_tol_mm.min(other.simp_xy_tol_mm),
        }
    }

    /// Convert each non-empty candidate strategy into `StageTask`s for machine-time selection.
    pub(super) fn as_stage_task_candidates(&self) -> Vec<Vec<StageTask>> {
        self.candidates
            .iter()
            .filter(|c| !c.is_empty())
            .map(|c| c.iter().cloned().map(StageTask::single).collect())
            .collect()
    }
}

/// The failure of a V-carve floor that needs more than `limit` clearing rings (`text` is its sentence): a flat clearing tool
/// (`Tool2`) or a wider V-bit clears it.
pub(super) fn too_many_rings(text: String, limit: usize) -> GenError {
    Note::error(NoteCode::VcarveFloorTooManyRings, text)
        .setting(Setting::Tool2)
        .value("limit", limit as f64, Unit::Count)
        .into()
}

/// Derive the end-to-end sharp-cone floor tolerance budget (stepover, simplification XY limit,
/// and legal residual perimeter inset) from cutter geometry (`geo.tn`), accounting explicitly
/// for simplification deviation and metric/imperial postprocessor rounding.
///
/// Never silently clamps a strict requested tolerance up to a coarser stepover; returns an
/// actionable generation error when the requested tolerance + tool angle cannot be satisfied
/// above `MIN_STEP_MM`.
pub(super) fn derive_floor_budget(
    geo: &ToolGeo,
    tool: &Tool,
    zmax: f64,
    has_flat_clear: bool,
    requested_cusp: Option<f64>,
    op_index: usize,
) -> Result<FloorToleranceBudget, GenError> {
    let tool_cap = (tool.dia * tool.so / 100.0).min((geo.r_at(zmax) * 1.8).max(0.05));
    if let Some(cusp) = requested_cusp {
        if !(cusp.is_finite() && cusp > 0.0) {
            return Err(Note::error(
                NoteCode::VcarveFloorCuspInvalid,
                tr_f(
                    "Operation {n}: floor cusp tolerance must be greater than zero.",
                    &[("n", &(op_index + 1))],
                ),
            )
            .setting(Setting::FlatCusp)
            .value("cusp", cusp, Unit::Mm)
            .into());
        }
        // Budget XY simplification strictly proportional to both requested cusp and tan(theta/2)
        // so simplification + postprocessor rounding never eat the cusp margin even on narrow V-bits.
        let simp_xy_tol_mm = (0.12 * cusp * geo.tn).clamp(0.001, 0.012);
        let xy_err_budget = POST_ROUND_ALLOWANCE_MM + simp_xy_tol_mm;
        let z_err_budget = POST_ROUND_ALLOWANCE_MM;
        // Worst-case cusp between parallel passes spaced `s`: (s / 2 + xy_err_budget) / tn + z_err_budget <= cusp.
        let raw_step = 2.0 * ((cusp - z_err_budget) * geo.tn - xy_err_budget);
        if raw_step < MIN_STEP_MM {
            return Err(Note::error(NoteCode::VcarveFloorCuspStep, tr_f(
                "Operation {n}: a {cusp} mm floor cusp with this V-bit needs a {step} mm stepover (below the {min} mm limit). Choose a flat clearing tool, a wider-angle V-bit, or a larger floor cusp.",
                &[
                    ("n", &(op_index + 1)),
                    ("cusp", &format!("{cusp:.3}")),
                    ("step", &format!("{:.4}", raw_step.max(0.0))),
                    ("min", &format!("{MIN_STEP_MM:.3}")),
                ],
            ))
            .setting(Setting::FlatCusp)
            .tool(ToolRole::Main, Some(&tool.id))
            .value("cusp", cusp, Unit::Mm)
            .value("step", raw_step.max(0.0), Unit::Mm)
            .value("min", MIN_STEP_MM, Unit::Mm)
            .into());
        }
        let step_mm = raw_step.min(tool_cap.max(MIN_STEP_MM));
        let interior_inset_mm = (0.5 * step_mm - xy_err_budget).max(0.0);
        return Ok(FloorToleranceBudget {
            target_cusp_mm: cusp,
            step_mm,
            simp_xy_tol_mm,
            interior_inset_mm,
        });
    }
    let h_nom = if has_flat_clear {
        DEFAULT_RESIDUAL_CUSP_MM
    } else {
        DEFAULT_FULL_CUSP_MM
    };
    let raw_step = 2.0 * h_nom * geo.tn;
    if raw_step < MIN_STEP_MM {
        return Err(Note::error(NoteCode::VcarveNarrowVbitStep, tr_f(
            "Operation {n}: this narrow-angle V-bit needs a {step} mm floor stepover (below the {min} mm limit). Choose a flat clearing tool or a wider-angle V-bit.",
            &[
                ("n", &(op_index + 1)),
                ("step", &format!("{raw_step:.4}")),
                ("min", &format!("{MIN_STEP_MM:.3}")),
            ],
        ))
        .setting(Setting::Tool)
        .tool(ToolRole::Main, Some(&tool.id))
        .value("step", raw_step, Unit::Mm)
        .value("min", MIN_STEP_MM, Unit::Mm)
        .into());
    }
    let step_mm = raw_step.min(tool_cap.max(MIN_STEP_MM));
    let simp_xy_tol_mm = (0.012 * geo.tn.min(1.0)).clamp(0.001, 0.012);
    // Preserve backward-compatible default residual quality while never exceeding half the stepover.
    let interior_inset_mm = (0.5 * step_mm).min(0.065 * geo.tn);
    Ok(FloorToleranceBudget {
        target_cusp_mm: h_nom,
        step_mm,
        simp_xy_tol_mm,
        interior_inset_mm,
    })
}

#[cfg(test)]
pub(super) fn derive_floor_step(
    geo: &ToolGeo,
    tool: &Tool,
    zmax: f64,
    has_flat_clear: bool,
    requested_cusp: Option<f64>,
    op_index: usize,
) -> Result<f64, GenError> {
    derive_floor_budget(geo, tool, zmax, has_flat_clear, requested_cusp, op_index)
        .map(|b| b.step_mm)
}

/// Split a simplified even-odd region into components (each exterior followed by its holes).
fn region_components(region: &[Path]) -> Vec<&[Path]> {
    let starts: Vec<usize> = region
        .iter()
        .enumerate()
        .filter_map(|(i, r)| (clip::area(r) > 0.0).then_some(i))
        .collect();
    let mut out = Vec::with_capacity(starts.len());
    for (idx, &start) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).copied().unwrap_or(region.len());
        out.push(&region[start..end]);
    }
    out
}

/// Generate inward offset ring generations for `piece` at spacing `step`, processing each
/// connected component independently so disjoint letters/patches never interfere with each
/// other's step-halving or pinch-off detection, while honoring the `MAX_FLOOR_RINGS` budget.
fn ring_generations(
    piece: &[Path],
    step: f64,
    skip_first: bool,
    op_index: usize,
    cancel: &Cancel,
) -> Result<Vec<Vec<Path>>, GenError> {
    let comps = region_components(piece);
    if comps.is_empty() {
        return Ok(Vec::new());
    }
    let mut gens: Vec<Vec<Path>> = Vec::new();
    let mut total_rings = 0usize;

    for comp in comps {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let first = clean_paths(comp);
        if first.is_empty() {
            continue;
        }
        let mut comp_gens: Vec<Vec<Path>> = Vec::new();
        if !skip_first {
            comp_gens.push(first);
        }
        let has_hole = comp.len() > 1;
        let mut cur = comp.to_vec();
        let mut st = step;
        let mut comp_rings = 0usize;
        loop {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let next = off_raw(&cur, -st * S);
            let q = clean_paths(&next);
            if q.is_empty() {
                st *= 0.5;
                if st < (step * 0.25).min(0.02).max(0.002) {
                    break;
                }
                continue;
            }
            if total_rings == MAX_FLOOR_RINGS {
                return Err(too_many_rings(
                    tr_f(
                        "Operation {n}: the V-carve floor needs more than {limit} clearing rings. Choose a flat clearing tool or a wider-angle V-bit.",
                        &[("n", &(op_index + 1)), ("limit", &MAX_FLOOR_RINGS)],
                    ),
                    MAX_FLOOR_RINGS,
                ));
            }
            // Fill vanished corridor/arm midlines on islands, splits, or pinched-off non-convex arms
            // so ridges never exceed the requested floor cusp tolerance. Using `1.65 * st` (> sqrt(2)*st)
            // avoids spurious slivers on 90-degree corners and smooth curves while catching every
            // genuinely vanished arm/corridor wider than `1.1 * st`.
            let mut gen_rings = q;
            let need_pinch_check = comp_rings < 300
                && (has_hole || cur.len() > 1 || next.len() != cur.len() || comp[0].len() > 4);
            if need_pinch_check {
                let grown = off_raw(&next, st * 1.65 * S);
                let lost = clip::boolean(clip::BoolKind::Difference, &cur, &grown);
                if !lost.is_empty() {
                    let mid = clean_paths(&off_raw(&lost, -st * 0.55 * S));
                    if !mid.is_empty() {
                        gen_rings.extend(mid);
                    }
                }
            }
            cur = next;
            comp_gens.push(gen_rings);
            comp_rings += 1;
            total_rings += 1;
        }
        for (gi, rings) in comp_gens.into_iter().enumerate() {
            if gi >= gens.len() {
                gens.resize_with(gi + 1, Vec::new);
            }
            gens[gi].extend(rings);
        }
    }
    Ok(gens)
}

/// Simple 2D even-odd point-in-polygon check against a single closed `CutPath` ring.
fn point_in_cut_ring(pt: [f64; 2], ring: &[[f64; 3]]) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        let (ax, ay) = (w[0][0], w[0][1]);
        let (bx, by) = (w[1][0], w[1][1]);
        if (ay > pt[1]) != (by > pt[1]) {
            let x_cross = ax + (bx - ax) * (pt[1] - ay) / (by - ay);
            if pt[0] < x_cross {
                inside = !inside;
            }
        }
    }
    inside
}

/// Rotate a closed `CutPath` (`pts.first() == pts.last()`) to start & end at vertex `start_idx`,
/// preserving exact winding and closure.
fn rotate_closed_vertex(pts: &[[f64; 3]], start_idx: usize) -> CutPath {
    let n = pts.len().saturating_sub(1);
    if n < 2 || start_idx.is_multiple_of(n) {
        return pts.to_vec();
    }
    let s = start_idx % n;
    let mut out = Vec::with_capacity(pts.len());
    out.extend_from_slice(&pts[s..n]);
    out.extend_from_slice(&pts[..=s]);
    out
}

/// Find the closest vertex index on `ring` to `target_xy` with deterministic tie-breaking.
fn closest_vertex(ring: &[[f64; 3]], target_xy: [f64; 2]) -> (usize, f64) {
    let n = ring.len().saturating_sub(1).max(1);
    let mut best_i = 0usize;
    let mut best_d2 = f64::INFINITY;
    for (i, p) in ring.iter().enumerate().take(n) {
        let d2 = dist2([p[0], p[1]], target_xy);
        if d2 < best_d2 - 1e-12 {
            best_d2 = d2;
            best_i = i;
        }
    }
    (best_i, best_d2.sqrt())
}

/// Check that a straight bridge `a -> b` stays strictly inside `mask` and passes `Boundary::permits_flat`.
fn bridge_is_safe(
    a: [f64; 2],
    b: [f64; 2],
    mask: &[Path],
    boundary: &Boundary,
    cone_r: f64,
) -> bool {
    if !boundary.permits_flat(a, b, cone_r) {
        return false;
    }
    for t in [0.25, 0.5, 0.75] {
        let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        if !inside_eo(mask, q[0], q[1]) {
            return false;
        }
    }
    true
}

/// Strategy 2: Build connected contour-parallel polylines from ring generations by chaining
/// nested outer-to-inner rings across validated bridges (eliminating per-ring retracts and
/// repeated seam stops while preserving exact ring coverage).
fn build_connected_contours(
    val_gens: &[Vec<CutPath>],
    mask: &[Path],
    step: f64,
    boundary: &Boundary,
    cone_r: f64,
    cancel: &Cancel,
) -> Result<Vec<VPath>, GenError> {
    if val_gens.is_empty() {
        return Ok(Vec::new());
    }
    // Flatten rings with (gen, local_idx) -> global_id and build parent -> children tree.
    let mut rings: Vec<&CutPath> = Vec::new();
    let mut gen_ranges: Vec<(usize, usize)> = Vec::with_capacity(val_gens.len());
    for g in val_gens {
        let start = rings.len();
        for r in g {
            rings.push(r);
        }
        gen_ranges.push((start, rings.len()));
    }
    let total = rings.len();
    if total == 0 {
        return Ok(Vec::new());
    }
    // Compute 2D bboxes for fast parent lookup.
    let bboxes: Vec<([f64; 2], [f64; 2])> = rings
        .iter()
        .map(|r| {
            let mut lo = [f64::INFINITY; 2];
            let mut hi = [f64::NEG_INFINITY; 2];
            for p in r.iter() {
                lo[0] = lo[0].min(p[0]);
                lo[1] = lo[1].min(p[1]);
                hi[0] = hi[0].max(p[0]);
                hi[1] = hi[1].max(p[1]);
            }
            (lo, hi)
        })
        .collect();

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); total];
    let mut has_parent = vec![false; total];
    for g in 0..val_gens.len().saturating_sub(1) {
        if g.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let (p_lo, p_hi) = gen_ranges[g];
        let (c_lo, c_hi) = gen_ranges[g + 1];
        for c_id in c_lo..c_hi {
            let probe = [rings[c_id][0][0], rings[c_id][0][1]];
            for p_id in p_lo..p_hi {
                let (blo, bhi) = bboxes[p_id];
                if probe[0] < blo[0] - 1e-6
                    || probe[0] > bhi[0] + 1e-6
                    || probe[1] < blo[1] - 1e-6
                    || probe[1] > bhi[1] + 1e-6
                {
                    continue;
                }
                if point_in_cut_ring(probe, rings[p_id]) {
                    children[p_id].push(c_id);
                    has_parent[c_id] = true;
                    break;
                }
            }
        }
    }

    let max_bridge = (step * 3.5).max(0.45);
    let mut out: Vec<VPath> = Vec::new();
    let mut roots: Vec<usize> = (0..total).filter(|&id| !has_parent[id]).collect();
    let mut visited = vec![false; total];

    while let Some(root) = roots.pop() {
        if visited[root] {
            continue;
        }
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        // Greedily chain root -> first legal child -> ...; push remaining children as new roots.
        let mut cur_id = root;
        let mut chain_pts: CutPath = Vec::new();
        let mut chain_kinds: Vec<SegmentKind> = Vec::new();
        let mut start_vtx = 0usize;

        loop {
            visited[cur_id] = true;
            let ring = rings[cur_id];
            // If this ring has a chainable child, prefer starting/ending at the vertex closest
            // to that child so the bridge is as short and direct as possible (on the root ring).
            let mut next_chain: Option<(usize, usize)> = None;
            let mut deferred_siblings: Vec<usize> = Vec::new();

            if chain_pts.is_empty() && !children[cur_id].is_empty() {
                let first_child = children[cur_id][0];
                let c_pt = [rings[first_child][0][0], rings[first_child][0][1]];
                let (v_out, _) = closest_vertex(ring, c_pt);
                start_vtx = v_out;
            }
            let rot = rotate_closed_vertex(ring, start_vtx);
            if chain_pts.is_empty() {
                chain_pts.extend_from_slice(&rot);
                chain_kinds.resize(rot.len().saturating_sub(1), SegmentKind::RequiredFinish);
            } else {
                // Append bridge + full rotated child ring.
                chain_pts.push(rot[0]);
                chain_kinds.push(SegmentKind::ConnectingLink);
                for &pt in &rot[1..] {
                    chain_pts.push(pt);
                    chain_kinds.push(SegmentKind::RequiredFinish);
                }
            }

            let exit_xy = [chain_pts.last().unwrap()[0], chain_pts.last().unwrap()[1]];
            for &ch in &children[cur_id] {
                if visited[ch] {
                    continue;
                }
                if next_chain.is_none() {
                    let (v_in, dist) = closest_vertex(rings[ch], exit_xy);
                    let target_xy = [rings[ch][v_in][0], rings[ch][v_in][1]];
                    if dist <= max_bridge
                        && bridge_is_safe(exit_xy, target_xy, mask, boundary, cone_r)
                    {
                        next_chain = Some((ch, v_in));
                        continue;
                    }
                }
                deferred_siblings.push(ch);
            }
            for sib in deferred_siblings.into_iter().rev() {
                roots.push(sib);
            }
            if let Some((next_id, next_vtx)) = next_chain {
                cur_id = next_id;
                start_vtx = next_vtx;
            } else {
                break;
            }
        }

        if chain_pts.len() >= 2 {
            // Connected multi-ring chains are open interior floor-clearing paths; single closed
            // rings keep closed semantics.
            let is_single_closed = chain_pts.first() == chain_pts.last();
            out.push(VPath::with_provenance(
                chain_pts,
                chain_kinds,
                PathRole::FloorInterior,
                Stage::FloorFinish,
                !is_single_closed,
            ));
        }
    }
    // Reverse roots pop order so deterministic order matches outer component order.
    out.reverse();
    Ok(out)
}

/// Principal axis angle (radians in `[0, pi)`) of a polygon exterior, used to align raster
/// scanlines with elongated/angled floor strips.
fn principal_angle(exterior: &Path) -> f64 {
    if exterior.len() < 2 {
        return 0.0;
    }
    // Use the longest edge direction if it accounts for significant perimeter, else covariance axis.
    let mut best_len2 = 0.0_f64;
    let mut best_ang = 0.0_f64;
    let n = exterior.len();
    for i in 0..n {
        let a = exterior[i];
        let b = exterior[(i + 1) % n];
        let dx = (b[0] - a[0]) as f64 / S;
        let dy = (b[1] - a[1]) as f64 / S;
        let l2 = dx * dx + dy * dy;
        if l2 > best_len2 {
            best_len2 = l2;
            best_ang = dy.atan2(dx).rem_euclid(std::f64::consts::PI);
        }
    }
    best_ang
}

/// Build clipped boustrophedon raster polylines for one component `comp` at scanline angle `theta`
/// and spacing `step`. Returns `Ok(None)` if line/segment budget or boundary safety fails.
#[allow(clippy::too_many_arguments)]
fn raster_component_at_angle(
    comp: &[Path],
    mask: &[Path],
    theta: f64,
    step: f64,
    z: f64,
    boundary: &Boundary,
    cone_r: f64,
    cancel: &Cancel,
) -> Result<Option<(Vec<VPath>, f64)>, GenError> {
    let (sin_t, cos_t) = theta.sin_cos();
    let to_uv =
        |p: [f64; 2]| -> [f64; 2] { [p[0] * cos_t + p[1] * sin_t, -p[0] * sin_t + p[1] * cos_t] };
    let to_xy = |u: f64, v: f64| -> [f64; 2] { [u * cos_t - v * sin_t, u * sin_t + v * cos_t] };

    // Collect edges in (u, v) frame.
    let mut edges: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut v_min = f64::INFINITY;
    let mut v_max = f64::NEG_INFINITY;
    for ring in comp {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let a = to_uv([ring[i][0] as f64 / S, ring[i][1] as f64 / S]);
            let b = to_uv([
                ring[(i + 1) % n][0] as f64 / S,
                ring[(i + 1) % n][1] as f64 / S,
            ]);
            v_min = v_min.min(a[1]).min(b[1]);
            v_max = v_max.max(a[1]).max(b[1]);
            edges.push((a, b));
        }
    }
    if !(v_min.is_finite() && v_max.is_finite()) || v_max - v_min <= 1e-4 {
        return Ok(Some((Vec::new(), 0.0)));
    }
    let n_lines = ((v_max - v_min) / step).ceil() as usize;
    if n_lines > MAX_RASTER_LINES {
        return Ok(None);
    }

    // Generate clipped scanline spans per line (including a final coverage line if needed
    // so the gap to v_max never exceeds step).
    let mut line_vs: Vec<f64> = Vec::with_capacity(n_lines + 1);
    for line_idx in 0..n_lines {
        let v = v_min + (line_idx as f64 + 0.5) * step;
        if v >= v_max {
            break;
        }
        line_vs.push(v);
    }
    if let Some(&last_v) = line_vs.last() {
        if v_max - last_v > 0.5 * step + 1e-4 {
            line_vs.push(v_max - 0.25 * step);
        }
    }
    if line_vs.len() > MAX_RASTER_LINES {
        return Ok(None);
    }

    let mut scanlines: Vec<Vec<([f64; 2], [f64; 2])>> = Vec::with_capacity(line_vs.len());
    let mut total_segs = 0usize;
    let mut xs: Vec<f64> = Vec::with_capacity(16);
    for (line_idx, v) in line_vs.into_iter().enumerate() {
        if line_idx.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        xs.clear();
        for &(a, b) in &edges {
            if (a[1] <= v && b[1] > v) || (b[1] <= v && a[1] > v) {
                let u = a[0] + (b[0] - a[0]) * (v - a[1]) / (b[1] - a[1]);
                xs.push(u);
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        let mut spans = Vec::new();
        let mut i = 0;
        while i + 1 < xs.len() {
            let u0 = xs[i];
            let u1 = xs[i + 1];
            i += 2;
            if u1 - u0 < 0.02 {
                continue;
            }
            let p0 = to_xy(u0, v);
            let p1 = to_xy(u1, v);
            if !boundary.permits_flat(p0, p1, cone_r) {
                return Ok(None);
            }
            spans.push((p0, p1));
            total_segs += 1;
            if total_segs > MAX_RASTER_SEGMENTS {
                return Ok(None);
            }
        }
        scanlines.push(spans);
    }

    // Chain spans across consecutive scanlines into boustrophedon zig-zag polylines with
    // strictly validated in-region bridges.
    let max_link = (step * 3.0).max(0.45);
    let mut active: Vec<(CutPath, Vec<SegmentKind>)> = Vec::new();
    let mut finished: Vec<(CutPath, Vec<SegmentKind>)> = Vec::new();
    let mut total_len = 0.0_f64;
    let mut turn_count = 0usize;

    for (line_idx, spans) in scanlines.into_iter().enumerate() {
        if line_idx.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let mut next_active: Vec<(CutPath, Vec<SegmentKind>)> = Vec::new();
        let mut used_prev = vec![false; active.len()];
        let flip_default = line_idx % 2 == 1;

        for (p0, p1) in spans {
            let span_len = dist2(p0, p1).sqrt();
            total_len += span_len;
            // Find closest unused active chain from previous scanline with a legal bridge.
            let mut best: Option<(usize, bool, f64)> = None;
            for (ai, (pts, _)) in active.iter().enumerate() {
                if used_prev[ai] {
                    continue;
                }
                let end = pts.last().unwrap();
                let end_xy = [end[0], end[1]];
                for &(rev, start_xy) in &[(false, p0), (true, p1)] {
                    let d = dist2(end_xy, start_xy).sqrt();
                    if d <= max_link
                        && best.is_none_or(|(_, _, bd)| d < bd - 1e-9)
                        && bridge_is_safe(end_xy, start_xy, mask, boundary, cone_r)
                    {
                        best = Some((ai, rev, d));
                    }
                }
            }
            if let Some((ai, rev, link_d)) = best {
                used_prev[ai] = true;
                total_len += link_d;
                turn_count += 2;
                let (mut pts, mut kinds) = std::mem::take(&mut active[ai]);
                let (s, e) = if rev { (p1, p0) } else { (p0, p1) };
                pts.push([s[0], s[1], z]);
                kinds.push(SegmentKind::ConnectingLink);
                pts.push([e[0], e[1], z]);
                kinds.push(SegmentKind::RequiredFinish);
                next_active.push((pts, kinds));
            } else {
                let (s, e) = if flip_default { (p1, p0) } else { (p0, p1) };
                next_active.push((
                    vec![[s[0], s[1], z], [e[0], e[1], z]],
                    vec![SegmentKind::RequiredFinish],
                ));
            }
        }
        for (ai, chain) in active.into_iter().enumerate() {
            if !used_prev[ai] && chain.0.len() >= 2 {
                finished.push(chain);
            }
        }
        active = next_active;
    }
    for chain in active {
        if chain.0.len() >= 2 {
            finished.push(chain);
        }
    }

    let n_chains = finished.len();
    let proxy_score = total_len + turn_count as f64 * 0.4 + n_chains as f64 * 12.0;
    let paths = finished
        .into_iter()
        .map(|(pts, kinds)| {
            VPath::with_provenance(
                pts,
                kinds,
                PathRole::FloorInterior,
                Stage::FloorFinish,
                true,
            )
        })
        .collect();
    Ok(Some((paths, proxy_score)))
}

/// Strategy 3: Clipped boustrophedon raster across all components of `patch`, comparing
/// `0°`, `90°`, and each component's principal axis, plus verified perimeter cleanup contours
/// so acute corners, islands, and curved boundaries are 100% covered.
#[allow(clippy::too_many_arguments)]
fn build_raster_strategy(
    patch: &[Path],
    mask: &[Path],
    step: f64,
    zmax: f64,
    rev: bool,
    boundary: &Boundary,
    geo: &ToolGeo,
    cancel: &Cancel,
) -> Result<Option<Vec<VPath>>, GenError> {
    let comps = region_components(patch);
    if comps.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let cone_r = geo.r_at(zmax);
    let mut out: Vec<VPath> = Vec::new();
    let mut total_raster_paths = 0usize;

    for comp in comps {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        // Always include the component's own perimeter rings as boundary/corner cleanup.
        for ring in clean_paths(comp) {
            let pts = path_f(&ring, rev, true);
            let Some(cp) = boundary.floor_path(&pts, geo, zmax, cancel)? else {
                return Ok(None);
            };
            out.push(VPath::with_provenance(
                cp,
                Vec::new(),
                PathRole::FloorInterior,
                Stage::FloorFinish,
                false,
            ));
        }

        // Rasterize `comp` directly (no extra inward shrink!) so scanlines reach the perimeter
        // cleanup contour with max half-spacing <= 0.5 * step even at acute corners and islands.
        let p_ang = principal_angle(&comp[0]);
        let mut angles = vec![0.0_f64, std::f64::consts::FRAC_PI_2];
        if p_ang
            .min((p_ang - std::f64::consts::FRAC_PI_2).abs())
            .min((std::f64::consts::PI - p_ang).abs())
            > 5.0_f64.to_radians()
        {
            angles.push(p_ang);
        }
        let mut best: Option<(Vec<VPath>, f64)> = None;
        for ang in angles {
            if let Some((paths, score)) =
                raster_component_at_angle(comp, mask, ang, step, -zmax, boundary, cone_r, cancel)?
            {
                if best.as_ref().is_none_or(|(_, bs)| score < *bs - 1e-9) {
                    best = Some((paths, score));
                }
            }
        }
        let Some((chosen, _)) = best else {
            return Ok(None);
        };
        total_raster_paths += chosen.len();
        if total_raster_paths > MAX_RASTER_SEGMENTS {
            return Ok(None);
        }
        out.extend(chosen);
    }

    Ok(Some(out))
}

/// Distance squared from point `p` to 2D segment `a -> b`.
#[inline]
fn pt_seg_dist2(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-12 {
        return dist2(p, a);
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    dist2(p, [a[0] + dx * t, a[1] + dy * t])
}

/// Verify that a faster floor strategy candidate (`ConnectedContour` or `Raster`) satisfies
/// equivalent geometric coverage to the validated `baseline` rings and passes boundary clearance
/// on every segment before it is allowed to compete on machine time.
fn candidate_matches_baseline_coverage(
    cand: &[VPath],
    baseline: &[VPath],
    step: f64,
    boundary: &Boundary,
    cone_r: f64,
    cancel: &Cancel,
) -> Result<bool, GenError> {
    if cand.is_empty() {
        return Ok(baseline.is_empty());
    }
    // 1. Validate every segment in `cand` against the continuous boundary clearance proof.
    let cell = (step * 4.0).clamp(1.0, 16.0);
    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let mut grid: std::collections::HashMap<(i32, i32), Vec<usize>> =
        std::collections::HashMap::new();
    for (pi, vp) in cand.iter().enumerate() {
        if pi.is_multiple_of(64) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        for w in vp.points.windows(2) {
            let a = [w[0][0], w[0][1]];
            let b = [w[1][0], w[1][1]];
            if !boundary.permits_flat(a, b, cone_r) {
                return Ok(false);
            }
            let id = segs.len();
            segs.push((a, b));
            let ix0 = (a[0].min(b[0]) / cell).floor() as i32;
            let ix1 = (a[0].max(b[0]) / cell).floor() as i32;
            let iy0 = (a[1].min(b[1]) / cell).floor() as i32;
            let iy1 = (a[1].max(b[1]) / cell).floor() as i32;
            // Cap per-segment cell fan-out to avoid pathological allocations.
            if ((ix1 - ix0 + 1).max(0) as i64 * (iy1 - iy0 + 1).max(0) as i64) > 256 {
                return Ok(false);
            }
            for ix in ix0..=ix1 {
                for iy in iy0..=iy1 {
                    grid.entry((ix, iy)).or_default().push(id);
                }
            }
        }
    }

    // 2. Verify deterministic witness points sampled along every baseline ring lie within
    //    `max_dist = 0.55 * step + 0.02 mm` of at least one candidate segment (equivalent coverage
    //    across wide interiors, narrow components, islands, acute corners, and residual strips).
    let max_dist = 0.55 * step + 0.02;
    let max_d2 = max_dist * max_dist;
    let r_cells = (max_dist / cell).ceil() as i32;
    let sample_spacing = (step * 1.5).clamp(0.4, 4.0);
    let mut witnesses_checked = 0usize;

    for vp in baseline {
        for w in vp.points.windows(2) {
            let a = [w[0][0], w[0][1]];
            let b = [w[1][0], w[1][1]];
            let len = dist2(a, b).sqrt();
            let pieces = (len / sample_spacing).ceil().clamp(1.0, 32.0) as usize;
            for k in 0..=pieces {
                witnesses_checked += 1;
                if witnesses_checked.is_multiple_of(512) && cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                if witnesses_checked > 80_000 {
                    // Too large to exhaustively verify; keep baseline conservatively.
                    return Ok(false);
                }
                let t = k as f64 / pieces as f64;
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let cx = (p[0] / cell).floor() as i32;
                let cy = (p[1] / cell).floor() as i32;
                let mut covered = false;
                'search: for dx in -r_cells..=r_cells {
                    for dy in -r_cells..=r_cells {
                        if let Some(ids) = grid.get(&(cx + dx, cy + dy)) {
                            for &id in ids {
                                let (sa, sb) = segs[id];
                                if pt_seg_dist2(p, sa, sb) <= max_d2 {
                                    covered = true;
                                    break 'search;
                                }
                            }
                        }
                    }
                }
                if !covered {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// Build a coverage-complete raster candidate across ALL components of `floor` / `rest`:
/// - For wide components (`off_raw(comp, -step)` non-empty), rasterizes the inward patch AND
///   adds validated midline cleanup rings for any narrow arms/acute corners pinched off by `-step`.
/// - For narrow components (`off_raw(comp, -step)` empty), includes their validated inward midline
///   rings so no narrow component is ever silently dropped by the raster strategy.
#[allow(clippy::too_many_arguments)]
fn build_complete_raster_candidate(
    floor: &[Path],
    rest_patch: Option<&[Path]>,
    mask: &[Path],
    step: f64,
    zmax: f64,
    rev: bool,
    boundary: &Boundary,
    geo: &ToolGeo,
    op_index: usize,
    cancel: &Cancel,
) -> Result<Option<Vec<VPath>>, GenError> {
    if let Some(rest) = rest_patch {
        if rest.is_empty() {
            return Ok(None);
        }
        return build_raster_strategy(rest, mask, step, zmax, rev, boundary, geo, cancel);
    }

    let comps = region_components(floor);
    if comps.is_empty() {
        return Ok(None);
    }
    let mut out = Vec::new();
    let mut used_raster = false;

    for comp in comps {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let inner = off_raw(comp, -step * S);
        let inner_clean = clean_paths(&inner);
        if inner_clean.is_empty() {
            // Narrow component (< 2 * step wide): include its step-halved midline rings directly!
            let narrow_gens = ring_generations(comp, step, true, op_index, cancel)?;
            for g in narrow_gens {
                for ring in g {
                    let pts = path_f(&ring, rev, true);
                    let Some(cp) = boundary.floor_path(&pts, geo, zmax, cancel)? else {
                        return Ok(None);
                    };
                    out.push(VPath::with_provenance(
                        cp,
                        Vec::new(),
                        PathRole::FloorInterior,
                        Stage::FloorFinish,
                        false,
                    ));
                }
            }
            continue;
        }
        let Some(r_paths) =
            build_raster_strategy(&inner, mask, step, zmax, rev, boundary, geo, cancel)?
        else {
            return Ok(None);
        };
        if !r_paths.is_empty() {
            used_raster = true;
            out.extend(r_paths);
        }
        // Recover any pinched-off narrow arms or acute corner pockets lost when offsetting by `-step`.
        let grown = off_raw(&inner, step * 1.15 * S);
        let lost = clip::boolean(clip::BoolKind::Difference, comp, &grown);
        if !lost.is_empty() {
            let mid_rings = clean_paths(&off_raw(&lost, -step * 0.5 * S));
            for ring in mid_rings {
                let pts = path_f(&ring, rev, true);
                let Some(cp) = boundary.floor_path(&pts, geo, zmax, cancel)? else {
                    return Ok(None);
                };
                out.push(VPath::with_provenance(
                    cp,
                    Vec::new(),
                    PathRole::FloorInterior,
                    Stage::FloorFinish,
                    false,
                ));
            }
        }
    }

    if used_raster && !out.is_empty() {
        Ok(Some(out))
    } else {
        Ok(None)
    }
}

/// Prepare validated interior/residual floor-clearing candidates (`ConnectedContour`, `Raster`,
/// and `Rings` baseline) for `FloorFinish`.
///
/// - When `has_flat_clear == true`, operates strictly on `rest` (never re-clearing flat-mill-cleared
///   floor) with an interior inset derived strictly from `FloorToleranceBudget` (no hardcoded `0.075 * tn`).
/// - When `has_flat_clear == false`, operates per component across `floor` (preserving narrow
///   components, islands, and pinched-off arms; `WallPerimeter` stays separately in `VFinish`).
/// - Every faster candidate (`ConnectedContour`, `Raster`) must pass `candidate_matches_baseline_coverage`
///   before it is admitted to machine-time selection.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_floor_strategies(
    floor: &[Path],
    left: &[Path],
    walls: &[VPath],
    has_flat_clear: bool,
    requested_cusp: Option<f64>,
    boundary: &Boundary,
    geo: &ToolGeo,
    tool: &Tool,
    zmax: f64,
    rev: bool,
    op_index: usize,
    cancel: &Cancel,
) -> Result<FloorStrategies, GenError> {
    if floor.is_empty() {
        return Ok(FloorStrategies::empty());
    }
    let budget = derive_floor_budget(geo, tool, zmax, has_flat_clear, requested_cusp, op_index)?;
    let step = budget.step_mm;
    let (gens, rest_patch): (Vec<Vec<Path>>, Option<Vec<Path>>) = if has_flat_clear {
        // Only exclude the strip beside `WallPerimeter` that is PROVABLY covered within the
        // requested (or default) cusp budget after accounting for simplification & post rounding.
        let rest = if budget.interior_inset_mm > 1e-4 {
            let interior = off_raw(floor, -budget.interior_inset_mm * S);
            clip::boolean(clip::BoolKind::Intersect, left, &interior)
        } else {
            left.to_vec()
        };
        if rest.is_empty() {
            return Ok(FloorStrategies {
                candidates: Vec::new(),
                simp_xy_tol_mm: budget.simp_xy_tol_mm,
            });
        }
        let gens = ring_generations(&rest, step, false, op_index, cancel)?;
        (gens, Some(rest))
    } else {
        (ring_generations(floor, step, true, op_index, cancel)?, None)
    };
    let mask = rest_patch.as_deref().unwrap_or(floor);
    // where the rings leave a sliver of the floor (or the whole floor) uncut, passes along it (`sliver`)
    let sl = sliver::Ctx {
        reach: step / 2.0,
        boundary,
        geo,
        zmax,
        rev,
        op_index,
        cancel,
    };
    let slivers =
        |rings: &[VPath]| sliver::passes(mask, walls.iter().chain(rings).map(|p| &p.points), &sl);
    let cone_r = geo.r_at(zmax);
    if gens.is_empty() {
        let mut only = Vec::new();
        sliver::splice(&mut only, &slivers(&[])?, &sl)?;
        return Ok(FloorStrategies {
            candidates: if only.is_empty() {
                Vec::new()
            } else {
                vec![only]
            },
            simp_xy_tol_mm: budget.simp_xy_tol_mm,
        });
    }

    // Validate all baseline rings once via `boundary.floor_path`.
    let mut val_gens: Vec<Vec<CutPath>> = Vec::with_capacity(gens.len());
    let mut flat_rings: Vec<VPath> = Vec::new();
    for g in &gens {
        let mut vg = Vec::with_capacity(g.len());
        for ring in g {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let pts = path_f(ring, rev, true);
            let Some(cp) = boundary.floor_path(&pts, geo, zmax, cancel)? else {
                return Err(GenError::failed(
                    NoteCode::VcarveFloorPathInvalid,
                    tr_f(
                        "Operation {n}: could not validate the V-carve floor path.",
                        &[("n", &(op_index + 1))],
                    ),
                ));
            };
            flat_rings.push(VPath::with_provenance(
                cp.clone(),
                Vec::new(),
                PathRole::FloorInterior,
                Stage::FloorFinish,
                false,
            ));
            vg.push(cp);
        }
        val_gens.push(vg);
    }

    let slivers = slivers(&flat_rings)?;

    // 2. Build connected contour-parallel candidate and verify equivalent coverage.
    let connected = build_connected_contours(&val_gens, mask, step, boundary, cone_r, cancel)?;
    let connected_ok = !connected.is_empty()
        && candidate_matches_baseline_coverage(
            &connected,
            &flat_rings,
            step,
            boundary,
            cone_r,
            cancel,
        )?;

    // 3. Build coverage-complete clipped boustrophedon raster candidate and verify equivalent coverage.
    let raster = build_complete_raster_candidate(
        floor,
        rest_patch.as_deref(),
        mask,
        step,
        zmax,
        rev,
        boundary,
        geo,
        op_index,
        cancel,
    )?;
    let raster_ok = match &raster {
        Some(r_paths) if !r_paths.is_empty() => candidate_matches_baseline_coverage(
            r_paths,
            &flat_rings,
            step,
            boundary,
            cone_r,
            cancel,
        )?,
        _ => false,
    };

    let mut candidates: Vec<Vec<VPath>> = Vec::with_capacity(3);
    if connected_ok {
        candidates.push(connected);
    }
    if raster_ok {
        if let Some(r_paths) = raster {
            candidates.push(r_paths);
        }
    }
    let connected_same_count = candidates
        .first()
        .is_some_and(|c| c.len() == flat_rings.len());
    if !connected_same_count || candidates.is_empty() {
        candidates.push(flat_rings);
    }
    for c in &mut candidates {
        sliver::splice(c, &slivers, &sl)?;
    }

    Ok(FloorStrategies {
        candidates,
        simp_xy_tol_mm: budget.simp_xy_tol_mm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tool;

    fn sharp_vbit(angle: f64, dia: f64) -> (Tool, ToolGeo) {
        let t = Tool {
            id: "v".into(),
            name: format!("{angle} deg V-bit"),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle,
            flutes: 2,
            dia,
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
        let g = ToolGeo::new(&t);
        (t, g)
    }

    #[test]
    fn stepover_derived_from_cutter_geometry_and_rejects_infeasible_strict_cusp() {
        // 90 deg (tn = 1.0): default full = 0.24 mm, residual = 0.13 mm.
        let (t90, g90) = sharp_vbit(90.0, 16.0);
        let s_full_90 = derive_floor_step(&g90, &t90, 2.0, false, None, 0).unwrap();
        let s_res_90 = derive_floor_step(&g90, &t90, 2.0, true, None, 0).unwrap();
        assert!((s_full_90 - 0.24).abs() < 1e-6);
        assert!((s_res_90 - 0.13).abs() < 1e-6);

        // 120 deg (tn = sqrt(3) = 1.732): default full = 2 * 0.12 * 1.732 = 0.4157 mm (not throttled to 0.30!).
        let (t120, g120) = sharp_vbit(120.0, 24.0);
        let s_full_120 = derive_floor_step(&g120, &t120, 2.0, false, None, 0).unwrap();
        assert!(
            s_full_120 > 0.41 && s_full_120 < 0.42,
            "120 deg full stepover: {s_full_120}"
        );

        // 10 deg (tn = 0.0875): default full = 0.021 mm; strict requested cusp 0.02 mm needs 0.00297 mm -> MUST refuse!
        let (t10, g10) = sharp_vbit(10.0, 6.0);
        let s_full_10 = derive_floor_step(&g10, &t10, 2.0, false, None, 0).unwrap();
        assert!((s_full_10 - 2.0 * 0.12 * g10.tn).abs() < 1e-6);
        let err = derive_floor_step(&g10, &t10, 2.0, false, Some(0.02), 0).unwrap_err();
        let GenError::Failed(msg) = err else {
            panic!("expected actionable GenError::Failed")
        };
        assert!(
            msg.contains("stepover") && msg.contains("flat clearing tool"),
            "{msg}"
        );
    }

    #[test]
    fn connected_contours_and_raster_handle_island_safely() {
        let s = S as i64;
        // 40x24 outer with 10x8 central island.
        let outer: Path = vec![[0, 0], [40 * s, 0], [40 * s, 24 * s], [0, 24 * s]];
        let island: Path = vec![
            [15 * s, 8 * s],
            [15 * s, 16 * s],
            [25 * s, 16 * s],
            [25 * s, 8 * s],
        ];
        let region = vec![outer, island];
        let (tool, geo) = sharp_vbit(90.0, 16.0);
        let zmax = 1.5;
        let boundary = Boundary::new(&region);
        let floor = off_raw(&region, -geo.r_at(zmax) * S);
        let cancel = Cancel::never();
        // the floor's perimeter, as `prepare` cuts it
        let walls: Vec<VPath> = floor
            .iter()
            .filter_map(|p| {
                let cp = boundary
                    .floor_path(&path_f(p, false, true), &geo, zmax, &cancel)
                    .unwrap()?;
                Some(VPath::with_role(cp, PathRole::WallPerimeter, false))
            })
            .collect();
        let strats = prepare_floor_strategies(
            &floor,
            &[],
            &walls,
            false,
            None,
            &boundary,
            &geo,
            &tool,
            zmax,
            false,
            0,
            &cancel,
        )
        .unwrap();
        assert!(
            strats.candidates.len() >= 2,
            "must produce both connected contour and raster candidates"
        );
        for cand in &strats.candidates {
            for vp in cand {
                for w in vp.points.windows(2) {
                    assert!(
                        boundary.permits_flat(
                            [w[0][0], w[0][1]],
                            [w[1][0], w[1][1]],
                            geo.r_at(zmax)
                        ),
                        "floor candidate segment must never violate island boundary"
                    );
                }
            }
        }
    }
}
