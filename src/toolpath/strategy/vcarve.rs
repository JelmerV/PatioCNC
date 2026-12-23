//! Variable-depth V-carving, flat-floor clearing and rest machining.
mod arc_guard;
mod audit;
mod clearing;
mod depth;
mod floor;
mod graph;
mod medial;
mod native;
mod route;
mod simplify;
mod sliver;
mod stock;

pub(in crate::toolpath) use arc_guard::{VCarveArcGuard, VCarveOpArcCtx};
use audit::stickout_check;
#[cfg(test)]
use audit::validate_emitted_move_segments;
pub(in crate::toolpath) use audit::validate_emitted_moves;
pub(super) use native::region as native_region;
use std::sync::Arc;

use super::super::geom::{clean_paths, off_raw, path_f, Kernel, S};
use super::super::input::PlanEnv;
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::plan::{OpCtx, PlanTool};
use super::super::runs::{run_stages, Stage};
use super::super::{num, to_fixed, ShapeKind, ToolGeo};
use super::{
    custom_feeds_note, jobs_bytes, op_header_comment, paths_bytes, prepare_cut_to, OpInput,
    Planned, Prepared, ResolvedTools, Strategy,
};
use crate::clip::{self, Path};
use crate::i18n::{tr, tr_f};
use crate::model::{Tool, Units};
use crate::modes::CutDir;
use crate::moves::Move;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::FlatClearing;
use crate::role::ToolRole;
use crate::toolpath::accuracy::Budget;
use crate::toolpath::note::{Note, NoteCode, Unit};
use clearing::{
    clear_layer, components, deepest_layer, floor_area, floor_mill_fit, remaining_floor,
    split_untouched_floors, ClearLayer,
};
use floor::FloorStrategies;
use graph::MedialGraph;
use medial::Boundary;
use route::{PathRole, VPath};

pub(in crate::toolpath) struct VCarve;

struct FlatClear {
    tool: Tool,
    /// Its depth per pass and the stock it leaves at the floor's edge ([`crate::opsettings::FlatMill`]), for the arc guard.
    pass: f64,
    wall_stock: f64,
    ctx: OpCtx,
    layers: Vec<ClearLayer>,
}

struct VCarveReady {
    tool: Tool,
    geo: ToolGeo,
    medial_graphs: Vec<MedialGraph>,
    paths: Vec<VPath>,
    floor_strategies: FloorStrategies,
    boundary: Arc<Boundary>,
    link_step: f64,
    flat_clear: Option<FlatClear>,
    z0: f64,
    sz: f64,
    pass_depth: f64,
    /// A native region's motion share (mm), which caps the path's simplification (CV4b); `None` for legacy shapes.
    motion: Option<f64>,
}

/// The post arc guard's context for a prepared V-carve operation: its geometry and tools (from `prep`, cached or not) and the
/// obstacles of each tool (from the operation's current resolved [`OpInput::plan`]). `None` when the operation has no toolpath. An
/// operation prepared by another strategy, or resolved without its planning inputs, is an error rather than an unguarded operation.
pub(in crate::toolpath) fn arc_ctx_from_prepared(
    prep: &Prepared,
    input: &OpInput,
) -> Result<Option<VCarveOpArcCtx>, GenError> {
    let Some(vp) = prep.inner.downcast_ref::<VCarvePrep>() else {
        return Err(GenError::internal(
            "internal: wrong prepared state for VCarve",
        ));
    };
    let VCarvePrep::Ready(ready) = vp else {
        return Ok(None);
    };
    let env = plan_env(input)?;
    let flat_tool = ready.flat_clear.as_ref().map(|fc| {
        (
            fc.tool.id.clone(),
            fc.tool.dia * 0.5,
            fc.pass,
            fc.wall_stock,
        )
    });
    let v_max_depth = ready
        .medial_graphs
        .iter()
        .map(MedialGraph::max_depth)
        .chain(ready.paths.iter().map(VPath::max_depth))
        .chain(std::iter::once(ready.floor_strategies.max_depth()))
        .fold(0.0_f64, f64::max);
    Ok(Some(VCarveOpArcCtx {
        boundary: Arc::clone(&ready.boundary),
        geo: ready.geo,
        v_tool_id: ready.tool.id.clone(),
        v_pass_depth: ready.pass_depth,
        v_max_depth,
        flat_tool,
        z0: ready.z0,
        obstacles: arc_guard::ArcObstacles::new(env, &ready.tool),
        flat_obstacles: ready
            .flat_clear
            .as_ref()
            .map(|fc| arc_guard::ArcObstacles::new(env, &fc.tool)),
    }))
}

/// The operation's resolved planning and safety inputs: always present for a V-carve (`input::reads_plan_env`); their absence is an
/// internal error, never a reason to plan without the checks.
fn plan_env<'a>(input: &'a OpInput) -> Result<&'a PlanEnv, GenError> {
    input.plan.as_ref().ok_or_else(|| {
        GenError::internal(format!(
            "internal: operation {} was resolved without its planning inputs",
            input.k + 1
        ))
    })
}

enum VCarvePrep {
    Empty,
    Ready(Box<VCarveReady>),
}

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
fn floor_rings_cancel(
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
fn offset_paths(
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

/// `{pre}An end mill of {v} {un} or less reaches the floor of every shape.` (`shown` is `fit` in output units, rounded).
fn fit_note(k: usize, pre: &str, fit: f64, shown: f64, un: &str, id: &str) -> Note {
    Note::of_op(
        k,
        tr_f(
            "{pre}An end mill of {v} {un} or less reaches the floor of every shape.",
            &[("pre", &pre), ("v", &num(shown)), ("un", &un)],
        ),
    )
    .code(NoteCode::VcarveFlatMillFit)
    .setting(Setting::Tool2)
    .tool(ToolRole::Second, Some(id))
    .value("fit", fit, Unit::Mm)
}

impl Strategy for VCarve {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::VCarve]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
        let mut notes = Vec::new();
        // the flat depth caps the passes; `prepare_cut_to` checks the shapes before it reports settings that cannot be cut
        let flat = input
            .resolved()
            .ok()
            .and_then(|op| op.vcarve())
            .and_then(|(_, vc)| vc.flat);
        let Some(setup) = prepare_cut_to(input, OpKind::VCarve, "", flat, &mut notes)? else {
            return Ok(Prepared::new(notes, VCarvePrep::Empty, 0));
        };
        let (cut, vc) = input.resolved()?.vcarve().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no V-carve settings", k + 1))
        })?;
        let geo = &setup.geo;
        // native shapes are read again finer, with the cone kept that reading's bound and the rounding from their walls (CV3d)
        let native = native::region(&input.shapes, cancel)?;
        // the motion/post share native shapes were read at (their tolerance). Wall paths (offset rings, a floor's perimeter)
        // are offset and thinned at the kernel share: the job's for native shapes, the default job accuracy's for legacy ones
        // (CV4b; the legacy 0.02 mm thinning left walls up to 0.022 mm away)
        let motion = native.as_ref().and(
            input
                .shapes
                .iter()
                .filter_map(|c| c.curve().map(|v| v.tol))
                .reduce(f64::min),
        );
        let post_share = motion.unwrap_or(Budget::default().post());
        let (region, margin) = match &native {
            Some((r, m)) => (
                r,
                native::margin(*m, imp, geo.cone.then_some(geo.tn), post_share),
            ),
            None => (&setup.region, medial::MARGIN),
        };
        let kern = native.as_ref().and(setup.ctx.kern);
        let kk = Kernel::of(Some(kern.unwrap_or(Budget::default().kernel())));
        let ctx = &setup.ctx;
        let (dia, so, depth) = (setup.tool.dia, setup.tool.so, setup.depth);

        let mut flat_clear: Option<FlatClear> = None;
        if !(geo.cone || matches!(geo.shape, ShapeKind::Ball | ShapeKind::Arc)) {
            return Err(Note::error(NoteCode::VcarveUnsupportedTool, tr_f("Operation {n}: V-carve needs a V-bit, engraving, tapered, ball nose or arc profile tool (choose one in Manage…)", &[("n", &(k + 1))]))
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .into());
        }
        let mut zmax = depth.min(geo.z_full);
        if depth > geo.z_full + 1e-6 {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}V-carve depth limited to {v} {un} (the tool diameter is reached).",
                        &[("pre", &pre), ("v", &num(fl(zmax))), ("un", &un)],
                    ),
                )
                .code(NoteCode::VcarveDepthLimited)
                .setting(Setting::Depth)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .value("depth", zmax, Unit::Mm),
            );
        }
        let sv = (dia * so / 100.0 * 0.25).min(0.3).max(0.05);
        // Rough from the top down, then finish the slopes and any floor the end mill could not reach.
        let boundary = Boundary::new(region).with_margin(margin);
        if let Some(fd) = vc.flat {
            if fd < zmax - 1e-9 {
                zmax = fd;
            } else if fd > zmax + 1e-9 {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the flat depth ({v} {un}) is deeper than the V-carve depth, so it is {v2} {un2}.", &[("pre", &pre), ("v", &num(fl(fd))), ("un", &un), ("v2", &num(fl(zmax))), ("un2", &un)]))
                        .code(NoteCode::VcarveFlatDepthClamped)
                        .setting(Setting::Flat)
                        .value("flat", fd, Unit::Mm)
                        .value("depth", zmax, Unit::Mm),
                );
            }
            if let Some(clearing) = &vc.clear {
                match clearing {
                    // a flat depth is set here, so the end mill is not idle
                    FlatClearing::Idle => {}
                    FlatClearing::Missing => notes.push(
                        Note::of_op(k, tr_f("{pre}the flat end mill is not in the tool list: the V-bit clears the floor.", &[("pre", &pre)])).code(NoteCode::VcarveFlatMillMissing).setting(Setting::Tool2).tool(ToolRole::Second, None)),
                    FlatClearing::Unfit => notes.push(
                        Note::of_op(k, tr_f("{pre}\"Clear with\" needs a flat end mill with its values set: the V-bit clears the floor.", &[("pre", &pre)])).code(NoteCode::VcarveFlatMillUnfit).setting(Setting::Tool2).tool(ToolRole::Second, None)),
                    FlatClearing::Mill(mill) => {
                        // this operation's own values for the flat end mill (the V-bit's are `custom`)
                        custom_feeds_note(&mill.held, &mut notes, k, "flat end mill", Some(&mill.tool.id));
                        let rt = mill.tool.clone();
                        let df = geo.r_at(zmax);
                        // r_at is linear for a sharp cone. Other cutter profiles
                        // can cut a shallower cross-section from a deeper tool
                        // position, so leave room for their full-depth envelope too.
                        let inset_at = |z: f64| geo.r_at(-z).max(df - geo.r_at(zmax + z));
                        let pd = mill.pass;
                        let nz = (zmax / pd - 1e-9).ceil().max(1.0) as usize;
                        if nz > super::MAX_PASSES {
                            return Err(Note::error(NoteCode::VcarveFlatTooManyPasses, tr_f("Operation {n}: the flat end mill would need {passes} passes; raise its pass depth.", &[("n", &(k + 1)), ("passes", &nz)]))
                                .setting(Setting::FlatPass)
                                .tool(ToolRole::Second, Some(&rt.id))
                                .value("passes", nz as f64, Unit::Count)
                                .value("pass", pd, Unit::Mm)
                                .into());
                        }
                        let zs: Vec<f64> = (1..=nz).map(|i| -zmax * (i as f64 / nz as f64)).collect();
                        let mut rctx = OpCtx { tool: PlanTool { op: k, role: ToolRole::Second, id: rt.id.clone(), setting: Setting::Tool2 }, kind: OpKind::Pocket, dia: rt.dia, so: rt.so, plunge: rt.plunge, feed: rt.feed, ramp: ctx.ramp, rev: cut.dir != CutDir::Conventional, helix: None, adapt: false, z0: ctx.z0, sz: ctx.sz, zs: Vec::new(),
                            tabs_on: false, ztab: 0.0, tab_w: 5.0, tab_n: 4.0, lead: 0.0, slow: 0.0, troch: None, corners: None, kern: None };
                        let radius = rt.dia / 2.0;
                        let wall_stock = mill.wall_stock;
                        let mut layers = Vec::new();
                        for &z in &zs {
                            let layer = clear_layer(region, &boundary, &rctx, inset_at(z), radius + wall_stock, z, cancel)?;
                            if layer.jobs.is_empty() {
                                // Deeper sections can only get smaller: clear down to the
                                // deepest level the end mill still fits, so the V-bit is left
                                // with as little as possible.
                                let top = layers.last().map_or(0.0, |layer: &ClearLayer| layer.depth);
                                if let Some(deepest) = deepest_layer(region, &boundary, &rctx, &inset_at, radius + wall_stock, top, z, cancel)? {
                                    layers.push(deepest);
                                }
                                break;
                            }
                            layers.push(layer);
                        }
                        if layers.is_empty() && wall_stock > 0.0 {
                            notes.push(
                                Note::of_op(k, tr_f("{pre}The end mill has no room with {v} {un} of wall stock. The V-bit cuts the floor.", &[("pre", &pre), ("v", &num(fl(wall_stock))), ("un", &un)]))
                                    .code(NoteCode::VcarveFlatMillNoRoomWallStock)
                                    .setting(Setting::FlatStock)
                                    .tool(ToolRole::Second, Some(&rt.id))
                                    .value("wall_stock", wall_stock, Unit::Mm),
                            );
                        } else if layers.is_empty() {
                            notes.push(
                                Note::of_op(k, tr_f("{pre}There is no room for the {v} {un} end mill at the clearing depths. The V-bit carves it all.", &[("pre", &pre), ("v", &num(fl(rt.dia))), ("un", &un)]))
                                    .code(NoteCode::VcarveFlatMillNoRoom)
                                    .setting(Setting::Tool2)
                                    .tool(ToolRole::Second, Some(&rt.id))
                                    .value("diameter", rt.dia, Unit::Mm),
                            );
                            if let Some(fit) = floor_mill_fit(region, inset_at(-zmax), wall_stock, &rctx, -zmax, kk, cancel)? {
                                notes.push(fit_note(k, &pre, fit, fl(fit), un, &rt.id));
                            }
                        } else {
                            if let Some(last) = layers.last().filter(|layer| layer.depth > -zmax) {
                                notes.push(
                                    Note::of_op(k, tr_f("{pre}The {v} {un} end mill does not fit on the floor at the flat depth: it clears down to {v2} {un2}, and the V-bit clears the floor.", &[("pre", &pre), ("v", &num(fl(rt.dia))), ("un", &un), ("v2", &num(fl(-last.depth))), ("un2", &un)]))
                                        .code(NoteCode::VcarveFlatMillPartial)
                                        .setting(Setting::Tool2)
                                        .tool(ToolRole::Second, Some(&rt.id))
                                        .value("diameter", rt.dia, Unit::Mm)
                                        .value("depth", -last.depth, Unit::Mm),
                                );
                                if let Some(fit) = floor_mill_fit(region, inset_at(-zmax), wall_stock, &rctx, -zmax, kk, cancel)? {
                                    notes.push(fit_note(k, &pre, fit, fl(fit), un, &rt.id));
                                }
                            } else if wall_stock > 0.0 {
                                notes.push(
                                    Note::of_op(k, tr_f("{pre}The end mill clears first, leaving {v} {un} at the floor walls for the V-bit.", &[("pre", &pre), ("v", &num(fl(wall_stock))), ("un", &un)]))
                                        .code(NoteCode::VcarveFlatMillClears)
                                        .setting(Setting::FlatStock)
                                        .tool(ToolRole::Second, Some(&rt.id))
                                        .value("wall_stock", wall_stock, Unit::Mm),
                                );
                            } else {
                                notes.push(
                                    Note::of_op(k, tr_f("{pre}The flat end mill clears the reachable floor first.", &[("pre", &pre)]))
                                        .code(NoteCode::VcarveFlatMillClears)
                                        .setting(Setting::Tool2)
                                        .tool(ToolRole::Second, Some(&rt.id)),
                                );
                            }
                            rctx.zs = layers.iter().map(|layer| layer.depth).collect();
                            flat_clear = Some(FlatClear { tool: rt, pass: pd, wall_stock, ctx: rctx, layers });
                        }
                    }
                }
            }
        }
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "{pre}Effective V-carve depth limit: {v} {un}.",
                    &[("pre", &pre), ("v", &num(fl(zmax))), ("un", &un)],
                ),
            )
            .code(NoteCode::VcarveEffectiveDepth)
            .setting(Setting::Depth)
            .value("depth", zmax, Unit::Mm),
        );
        if vc.clear == Some(FlatClearing::Idle) {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}Set a flat depth to use the clearing tool.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::VcarveFlatDepthUnset)
                .setting(Setting::Flat),
            );
        }
        let sharp = geo.cone && geo.rt == 0.0;
        let floor_clear = flat_clear.as_ref().and_then(|fc| {
            fc.layers
                .last()
                .filter(|layer| layer.depth == -zmax)
                .map(|layer| (layer, fc.tool.dia / 2.0))
        });
        let floor = if sharp || floor_clear.is_some() {
            floor_area(region, geo.r_at(zmax), kk, cancel)?
        } else {
            Vec::new()
        };
        let left = match floor_clear {
            Some((layer, radius)) => remaining_floor(&floor, &layer.jobs, radius, cancel)?,
            None => Vec::new(),
        };
        let perimeter = kk.clean(&floor);
        // the flat end mill is put to work (even when it is missing or unfit, as `ToolRoles::flat_mill` says)
        let keep_floor_connections = vc.flat.is_some() && vc.clear.is_some();
        let medial_graphs_opt = if sharp {
            medial::graphs(
                region,
                &perimeter,
                geo,
                zmax,
                keep_floor_connections,
                margin,
                cancel,
            )?
        } else {
            None
        };
        let (medial_graphs, paths, floor_strategies): (
            Vec<MedialGraph>,
            Vec<VPath>,
            FloorStrategies,
        ) = if let Some(graphs) = medial_graphs_opt {
            let mut paths: Vec<VPath> = Vec::with_capacity(perimeter.len());
            // Preserve required WallPerimeter contours for VFinish.
            for p in perimeter {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let points = path_f(&p, ctx.rev, true);
                let Some(path) = boundary.floor_path(&points, geo, zmax, cancel)? else {
                    return Err(GenError::failed(
                        NoteCode::VcarveFloorPathInvalid,
                        tr_f(
                            "Operation {n}: could not validate the V-carve floor path.",
                            &[("n", &(k + 1))],
                        ),
                    ));
                };
                paths.push(VPath::with_role(path, PathRole::WallPerimeter, false));
            }
            // Phase 5: geometry-derived stepover and multi-strategy interior/residual floor clearing.
            // A floor the end mill never reaches is a whole V-bit floor: it gets the
            // full-floor stepover, not the finer one that blends a leftover patch into
            // the end mill's floor beside it.
            let (untouched, touched, left) = if floor_clear.is_some() {
                let (untouched, touched) = split_untouched_floors(&floor, &left);
                let rest = clip::boolean(clip::BoolKind::Difference, &left, &untouched);
                (untouched, touched, rest)
            } else {
                (Vec::new(), floor.clone(), left.clone())
            };
            let prepare = |floor: &[Path], left: &[Path], has_flat_clear: bool| {
                floor::prepare_floor_strategies(
                    floor,
                    left,
                    &paths,
                    has_flat_clear,
                    vc.floor_cusp,
                    &boundary,
                    geo,
                    &setup.tool,
                    zmax,
                    ctx.rev,
                    k,
                    cancel,
                )
            };
            let mut floor_strategies = prepare(&touched, &left, floor_clear.is_some())?;
            if !untouched.is_empty() {
                floor_strategies = floor_strategies.merged(prepare(&untouched, &[], false)?);
            }
            (graphs, paths, floor_strategies)
        } else {
            if sharp && !region.is_empty() {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "{pre}The medial axis was unavailable; using offset paths.",
                            &[("pre", &pre)],
                        ),
                    )
                    .code(NoteCode::VcarveMedialUnavailable),
                );
            } else if !sharp {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "{pre}This cutter profile uses offset paths.",
                            &[("pre", &pre)],
                        ),
                    )
                    .code(NoteCode::VcarveOffsetPaths)
                    .setting(Setting::Tool)
                    .tool(ToolRole::Main, Some(&setup.tool.id)),
                );
            }
            let dmax = if floor_clear.is_some() {
                geo.r_at(zmax)
            } else {
                f64::INFINITY
            };
            let mut rings = offset_paths(region, geo, sv, (zmax, dmax), kk, k, cancel)?;
            if floor_clear.is_some() {
                rings.extend(perimeter.into_iter().map(|p| (p, -zmax)));
                rings.extend(floor_rings_cancel(&left, sv, -zmax, k, cancel)?);
            }
            let paths = rings
                .into_iter()
                .filter_map(|(p, z)| {
                    boundary
                        .constant_path(&path_f(&p, ctx.rev, true), geo, -z)
                        .map(|cp| VPath::with_role(cp, PathRole::OffsetFallback, false))
                })
                .collect();
            (Vec::new(), paths, FloorStrategies::empty())
        };
        if !left.is_empty() {
            notes.push(
                Note::of_op(k, tr_f("{pre}the V-bit clears the corners and narrow parts of the floor that the flat end mill is too big for.", &[("pre", &pre)]))
                    .code(NoteCode::VcarveVbitClearsFloor)
                    .setting(Setting::Tool2),
            );
        }
        if medial_graphs.is_empty()
            && paths.is_empty()
            && floor_strategies.is_empty()
            && flat_clear.is_none()
        {
            notes.push(super::no_toolpath_note(k, &pre, &setup.tool));
            return Ok(Prepared::new(notes, VCarvePrep::Empty, 0));
        }

        let v_bytes = boundary.bytes()
            + medial_graphs.iter().map(MedialGraph::bytes).sum::<usize>()
            + paths.iter().map(VPath::bytes).sum::<usize>()
            + floor_strategies.bytes();
        let fc_bytes = flat_clear.as_ref().map_or(0, |fc| {
            fc.layers
                .iter()
                .map(|layer| jobs_bytes(&layer.jobs) + paths_bytes(&layer.area))
                .sum()
        });
        let v_depth = medial_graphs
            .iter()
            .map(MedialGraph::max_depth)
            .chain(paths.iter().map(VPath::max_depth))
            .chain(std::iter::once(floor_strategies.max_depth()))
            .fold(0.0_f64, f64::max);
        let clear_depth = flat_clear
            .as_ref()
            .and_then(|fc| fc.layers.last())
            .map_or(0.0, |layer| -layer.depth);
        let reached = v_depth.max(clear_depth);
        if reached < zmax - 0.02 {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}The geometry reaches {v} {un}.",
                        &[("pre", &pre), ("v", &num(fl(reached))), ("un", &un)],
                    ),
                )
                .code(NoteCode::VcarveGeometryDepth)
                .setting(Setting::Depth)
                .value("depth", reached, Unit::Mm),
            );
        }
        // the pass depth asked for (the operation's when positive, else the V-bit's), no deeper than the V-bit allows
        let pass_depth = cut.pass.min(setup.tool.pd);
        if cut.pass > pass_depth + 1e-6 && v_depth > pass_depth + 1e-6 {
            notes.push(
                Note::of_op(k, tr_f("{pre}The V-bit uses multiple passes where needed to stay within its {v} {un} stepdown limit.", &[("pre", &pre), ("v", &num(fl(pass_depth))), ("un", &un)]))
                    .code(NoteCode::VcarvePassDepthLimited)
                    .setting(Setting::PassDepth)
                    .tool(ToolRole::Main, Some(&setup.tool.id))
                    .value("pass", pass_depth, Unit::Mm),
            );
        }
        Ok(Prepared::new(
            notes,
            VCarvePrep::Ready(Box::new(VCarveReady {
                tool: setup.tool,
                geo: setup.geo,
                medial_graphs,
                paths,
                floor_strategies,
                boundary: Arc::new(boundary),
                link_step: sv * 1.5,
                flat_clear,
                z0: setup.z0,
                sz: setup.sz,
                pass_depth,
                motion,
            })),
            v_bytes + fc_bytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(vp) = prep.inner.downcast_ref::<VCarvePrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for VCarve",
            ));
        };
        let VCarvePrep::Ready(ready) = vp else {
            return Ok(Planned::empty(from));
        };
        let k = input.k;
        let op = input.resolved()?;
        let env = plan_env(input)?;
        let obs = stock::ObstacleChecker::new(env, &ready.tool, ready.z0, ready.sz);
        if let Some(clamp) = obs.invalid_clamp() {
            return Err(Note::error(
                NoteCode::ClampInvalid,
                tr_f(
                    "Op {n}: clamp {clamp} has an invalid position or dimensions.",
                    &[("n", &(k + 1)), ("clamp", &(clamp + 1))],
                ),
            )
            .value("clamp", (clamp + 1) as f64, Unit::Count)
            .into());
        }
        stickout_check(env, ready, k)?;
        let mut b = PathBuilder::new(k, from);
        let mut tools = ResolvedTools::main(ready.tool.clone());
        if let Some(fc) = &ready.flat_clear {
            tools.set(ToolRole::Second, fc.tool.clone(), Some(4));
        }
        let cell = ready
            .flat_clear
            .as_ref()
            .map_or(ready.geo.r, |fc| (fc.tool.dia * 0.5).max(ready.geo.r))
            .clamp(4.0, 32.0);
        let mut stock = stock::StockEvidence::with_cell(cell);
        if let Some(fc) = &ready.flat_clear {
            let flat_start = b.cur;
            let flat_item_start = b.items.len();
            cut_floor(&mut b, ready, fc, input, cancel)?;
            stock.record_committed_flat_moves(
                &b.items[flat_item_start..],
                flat_start,
                ready.z0,
                fc.tool.dia * 0.5,
            );
            b.rapid(None, None, Some(ready.sz), MoveKind::Retract);
        }
        b.tool(ToolRole::Main, ready.sz);
        b.op_comment(op_header_comment(
            k,
            OpKind::VCarve,
            &ready.tool,
            &ready.geo,
            input.units,
        ));
        depth::emit_depth_plan(
            &mut b,
            &ready.medial_graphs,
            &ready.paths,
            &ready.floor_strategies,
            &ready.boundary,
            &ready.geo,
            &ready.tool,
            env,
            ready.z0,
            ready.sz,
            ready.pass_depth,
            ready.link_step,
            ready.motion,
            &mut stock,
            cancel,
        )
        .map_err(|e| match e {
            GenError::Failed(mut m) => {
                m.text = format!("Op {}: {}", k + 1, m.text);
                GenError::Failed(m)
            }
            other => other,
        })?;
        b.rapid(None, None, Some(ready.sz), MoveKind::Retract);

        b.pause(op.common.pause.as_deref(), k, ready.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        let mut notes = Vec::new();
        if let stock::MachineKnowledge::Unknown(why) = obs.knowledge() {
            let (what, code) = match why {
                stock::UnknownMachineInfo::Travel => (
                    tr("the machine's travel is not known"),
                    NoteCode::TravelUnknown,
                ),
                stock::UnknownMachineInfo::Holder => (
                    tr("the holder diameter or the tool's stick-out is not known"),
                    NoteCode::HolderUnknown,
                ),
            };
            let mut n = Note::of_op(k, tr_f(
                "Op {n}: {what}, so the V-carve retracts to safe Z between cuts without checking machine travel, and uses no stay-down links.",
                &[("n", &(k + 1)), ("what", &what)],
            ))
            .code(code);
            if code == NoteCode::HolderUnknown {
                n = n.tool(ToolRole::Main, Some(&ready.tool.id));
            }
            notes.push(n);
        }
        Ok(Planned {
            path,
            tools,
            notes,
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

fn cut_floor(
    b: &mut PathBuilder,
    ready: &VCarveReady,
    fc: &FlatClear,
    input: &OpInput,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let diameter = num(to_fixed(fc.tool.dia / input.units.factor(), 4));
    let unit = input.units.name();
    b.tool(ToolRole::Second, ready.sz);
    b.op_comment(format!(
        "Operation {}: V-carve, flat floor, tool {diameter} {unit}",
        input.k + 1
    ));
    let links: Vec<_> = fc
        .layers
        .iter()
        .map(|layer| |a, b| ready.boundary.permits_flat(a, b, layer.required_clearance))
        .collect();
    let stages = fc.layers.iter().zip(&links).map(|(layer, link)| Stage {
        link: Some(link),
        ..Stage::new(
            layer.jobs.clone(),
            std::slice::from_ref(&layer.depth),
            &layer.area,
            layer.required_clearance,
        )
    });
    run_stages(b, &fc.ctx, stages.collect(), cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::dressup::Role;
    use crate::toolpath::plan::Job;

    #[test]
    fn actual_sweeps_leave_square_corners_and_narrow_floors() {
        let square = vec![[0, 0], [10000, 0], [10000, 10000], [0, 10000]];
        let narrow = vec![[20000, 0], [40000, 0], [40000, 2000], [20000, 2000]];
        let job = |p| Job {
            p,
            closed: true,
            role: Role::Line,
            iv: None,
            relief_r: 0.0,
        };
        let walls = job(vec![[1500, 1500], [8500, 1500], [8500, 8500], [1500, 8500]]);
        let middle = job(vec![[4000, 4000], [6000, 4000], [6000, 6000], [4000, 6000]]);
        let cancel = Cancel::never();
        let leftover = remaining_floor(&[square, narrow], &[walls, middle], 1.5, &cancel).unwrap();
        let inside = |x, y| crate::toolpath::geom::inside_eo(&leftover, x, y);
        assert!(inside(0.1, 0.1) && inside(30., 1.));
        assert!(!inside(5., 5.) && !inside(1.5, 5.));

        let rings = floor_rings_cancel(&leftover, 0.13, -2.5, 0, &cancel).unwrap();
        assert!(!rings.is_empty() && rings.iter().all(|(_, z)| *z == -2.5));
    }
    #[test]
    fn emitted_secondary_tool_moves_check_cuts_plunges_and_final_retracts() {
        use crate::model::{Clamp, Machine};
        let mut data = crate::shapes::blank_project().data;
        data.stock.t = 10.0;
        data.clamps.push(Clamp {
            x: 19.5,
            y: 21.5,
            w: 1.0,
            h: 1.0,
            height: 0.1,
        });
        let machine = Machine {
            x: 100.0,
            y: 100.0,
            z: 80.0,
            ..Machine::default()
        };
        data.machine = Some(machine.clone());
        let main = Tool {
            id: "v90".into(),
            name: "V-bit".into(),
            sys: "mm".into(),
            shape: "vbit".into(),
            angle: 90.0,
            flutes: 2,
            dia: 0.5,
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
            shank: 0.5,
            stick: 10.0,
            color: None,
            number: None,
            length_offset: None,
        };
        let flat = Tool {
            id: "f4".into(),
            name: "Flat end mill".into(),
            sys: "mm".into(),
            shape: "flat".into(),
            angle: 0.0,
            flutes: 2,
            dia: 4.0,
            rpm: 16000.0,
            feed: 1500.0,
            plunge: 450.0,
            so: 45.0,
            pd: 2.0,
            notes: String::new(),
            tip: 0.0,
            arc: 0.0,
            concave: false,
            flute: 10.0,
            shank: 4.0,
            stick: 10.0,
            color: None,
            number: None,
            length_offset: None,
        };
        let tools = ResolvedTools::main(main.clone()).with(ToolRole::Second, flat.clone(), Some(4));
        let input = PlanEnv::of(&data, &machine);
        let cases = [
            ([10.0, 20.0, -1.0], [30.0, 20.0, -1.0], MoveKind::Cut),
            ([20.0, 20.0, 0.5], [20.0, 20.0, -1.0], MoveKind::Plunge),
            ([20.0, 20.0, -1.0], [20.0, 20.0, 5.0], MoveKind::Retract),
        ];
        for (from, to, kind) in cases {
            let movement = Move {
                from,
                to,
                cut: kind == MoveKind::Cut,
                dt: 0.01,
                feed: 100.0,
                stop: false,
                pass: 1,
                op: 0,
                role: ToolRole::Second,
                lap: false,
            };
            let result = validate_emitted_move_segments(
                &[movement],
                &tools,
                &input,
                0.0,
                5.0,
                0,
                &Cancel::never(),
            );
            assert!(
                matches!(&result, Err(GenError::Failed(message)) if message.contains("clamp 1")),
                "secondary-tool {kind:?} collision must be refused: {result:?}"
            );
        }

        let obs = stock::ObstacleChecker::new(&input, &flat, 0.0, 5.0);
        assert!(matches!(
            obs.movement_hazard([10.0, 10.0, 5.0], [10.0, 10.0, 71.0], 0.0),
            Some(stock::obstacles::RetractHazard::OutsideZTravel { .. })
        ));

        let travel_machine = Machine {
            x: 25.0,
            ..machine.clone()
        };
        let mut travel_data = data.clone();
        travel_data.machine = Some(travel_machine.clone());
        let travel_input = PlanEnv::of(&travel_data, &travel_machine);
        let travel_move = Move {
            from: [10.0, 20.0, -1.0],
            to: [30.0, 20.0, -1.0],
            cut: true,
            dt: 0.01,
            feed: 100.0,
            stop: false,
            pass: 1,
            op: 0,
            role: ToolRole::Second,
            lap: false,
        };
        let travel_result = validate_emitted_move_segments(
            &[travel_move],
            &tools,
            &travel_input,
            0.0,
            5.0,
            0,
            &Cancel::never(),
        );
        assert!(
            matches!(&travel_result, Err(GenError::Failed(message)) if message.contains("outside the machine's travel")),
            "secondary-tool travel violation must be refused: {travel_result:?}"
        );

        let holder_machine = Machine {
            holder_on: true,
            holder: Some(20.0),
            ..machine.clone()
        };
        let mut holder_data = data.clone();
        holder_data.machine = Some(holder_machine.clone());
        let holder_input = PlanEnv::of(&holder_data, &holder_machine);
        let holder_move = Move {
            from: [20.0, 20.0, 0.5],
            to: [20.0, 20.0, -10.0],
            cut: false,
            dt: 0.01,
            feed: 100.0,
            stop: false,
            pass: 1,
            op: 0,
            role: ToolRole::Second,
            lap: false,
        };
        let holder_result = validate_emitted_move_segments(
            &[holder_move],
            &tools,
            &holder_input,
            0.0,
            5.0,
            0,
            &Cancel::never(),
        );
        assert!(
            matches!(&holder_result, Err(GenError::Failed(message)) if message.contains("must plunge")),
            "secondary-tool holder collision must be refused: {holder_result:?}"
        );
    }
}
