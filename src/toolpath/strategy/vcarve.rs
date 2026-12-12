//! Variable-depth V-carving, flat-floor clearing and rest machining.
mod arc_guard;
mod depth;
mod floor;
mod graph;
mod medial;
mod route;
mod simplify;
mod stock;

pub(in crate::toolpath) use arc_guard::{VCarveArcGuard, VCarveOpArcCtx};
use std::sync::Arc;

use super::super::geom::{clean_paths, off_raw, path_f, S};
use super::super::input::PlanEnv;
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::plan::{mk_jobs_cancel, run_jobs_checked, Job, OpCtx};
use super::super::{custom_tool, num, to_fixed, ShapeKind, ToolGeo};
use super::{
    jobs_bytes, op_header_comment, paths_bytes, prepare_cut, OpInput, Planned, Prepared,
    ResolvedTools, Strategy,
};
use crate::clip::{self, Path};
use crate::i18n::{tr, tr_f};
use crate::model::{Tool, Units};
use crate::moves::Move;
use crate::opkind::OpKind;
use floor::FloorStrategies;
use graph::MedialGraph;
use medial::Boundary;
use route::{PathRole, VPath};

pub(in crate::toolpath) struct VCarve;

struct FlatClear {
    tool: Tool,
    ctx: OpCtx,
    layers: Vec<ClearLayer>,
}

struct ClearLayer {
    depth: f64,
    area: Vec<Path>,
    jobs: Vec<Job>,
    required_clearance: f64,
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
}

/// The post arc guard's context for a prepared V-carve operation: its geometry and tools (from `prep`, cached or not) and the
/// obstacles of each tool (from the operation's current resolved [`OpInput::plan`]). `None` when the operation has no toolpath. An
/// operation prepared by another strategy, or resolved without its planning inputs, is an error rather than an unguarded operation.
pub(in crate::toolpath) fn arc_ctx_from_prepared(
    prep: &Prepared,
    input: &OpInput,
) -> Result<Option<VCarveOpArcCtx>, GenError> {
    let Some(vp) = prep.inner.downcast_ref::<VCarvePrep>() else {
        return Err(GenError::Failed(
            "internal: wrong prepared state for VCarve".into(),
        ));
    };
    let VCarvePrep::Ready(ready) = vp else {
        return Ok(None);
    };
    let env = plan_env(input)?;
    let o = &input.params;
    let flat_tool = ready.flat_clear.as_ref().map(|fc| {
        (
            fc.tool.id.clone(),
            fc.tool.dia * 0.5,
            o.vcarve_clear_pass(&fc.tool),
            o.vcarve_wall_stock(),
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
        GenError::Failed(format!(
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
    cancel: &Cancel,
) -> Vec<(Path, f64)> {
    let grown = if next.is_empty() {
        Vec::new()
    } else {
        off_raw(next, step * S)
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
        let n = off_raw(&c, -st * S);
        let q = clean_paths(&n);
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

/// The clipping engine returns each exterior followed by its holes.
fn components(region: &[Path]) -> impl Iterator<Item = &[Path]> {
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

fn floor_area(region: &[Path], inset: f64, cancel: &Cancel) -> Result<Vec<Path>, GenError> {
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
            floor.extend(off_raw(component, -inset * S));
        }
    }
    Ok(floor)
}

/// A flat cutter must fit inside the cross-section at this depth, with
/// enough room for its radius and stock to leave at the sloped wall.
fn clear_layer(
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

/// The deepest clearing layer between `top` (fits, or the stock top) and
/// `bottom` (does not fit), to 0.01 mm. A flat cutter that fits at one depth
/// fits at every shallower one, so the search can halve the interval.
#[allow(clippy::too_many_arguments)]
fn deepest_layer(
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

/// The widest flat end mill (diameter, at most `dia`, rounded down to 0.1 mm)
/// that fits on the floor of every part of the region that has one, or `None`
/// when no smaller end mill of at least 0.5 mm would.
fn floor_mill_fit(
    region: &[Path],
    inset: f64,
    wall_stock: f64,
    dia: f64,
    cancel: &Cancel,
) -> Result<Option<f64>, GenError> {
    let padding = 0.04; // as in `clear_layer`
    let mut widest = f64::INFINITY;
    for component in components(region) {
        let boundary = Boundary::new(component);
        if !boundary.may_fit_disk(inset, cancel)? {
            continue; // no floor here
        }
        // tenths of a millimetre of diameter
        let (mut fits, mut fails) = (0_i64, (dia * 10.0).ceil() as i64 + 1);
        while fails - fits > 1 {
            let mid = (fits + fails) / 2;
            let radius = mid as f64 / 20.0;
            if boundary.may_fit_disk(inset + radius + wall_stock + padding, cancel)? {
                fits = mid;
            } else {
                fails = mid;
            }
        }
        widest = widest.min(fits as f64 / 10.0);
    }
    Ok((widest.is_finite() && widest >= 0.5 && widest < dia).then_some(widest))
}

/// Conservative floor coverage of the planned end-mill rings. A closed
/// centerline sweeps its outward offset minus its inward offset. Using the
/// actual rings also accounts for regions missed by stepover and thinning.
fn remaining_floor(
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
            return Err(tr_f("Operation {n}: the V-carve floor needs more than {limit} clearing rings. Choose a flat clearing tool or a wider-angle V-bit.", &[("n", &(op_index + 1)), ("limit", &4000)]).into());
        }
        cur = next;
        out.extend(q.into_iter().map(|p| (p, z)));
        rings += 1;
    }
}

fn offset_paths(
    region: &[Path],
    geo: &ToolGeo,
    sv: f64,
    zmax: f64,
    dmax: f64,
    cancel: &Cancel,
) -> Result<Vec<(Path, f64)>, GenError> {
    let mut vr = Vec::new();
    let mut cur = region.to_vec();
    let mut d = 0.0;
    // parts of the shape that die out between a ring and the next (a thin stroke, a narrow arm) would be left with a ridge up to the
    // step wide along their middle: carve their middle with finer steps. Each ring's check only needs that ring and the next, so the
    // checks are collected here and run side by side afterwards; their results go in front of the ring they belong to, as before.
    type RingCheck = (usize, Vec<Path>, Vec<Path>, f64, f64);
    let mut checks: Vec<RingCheck> = Vec::new();
    for _ in 1..3000 {
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let step = sv.min(dmax - d);
        if step < 1e-6 {
            break;
        }
        let next = off_raw(&cur, -step * S);
        let q = clean_paths(&next);
        if q.is_empty() {
            break;
        }
        checks.push((vr.len(), cur.clone(), next.clone(), step, d));
        cur = next;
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
            .map(|(_, c, n, st, dd)| {
                if cancel.is_cancelled() {
                    Vec::new()
                } else {
                    lost_parts(c, n, *st, *dd, geo, zmax, dmax, cancel)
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
        let next = off_raw(&cur, -step * S);
        let q = clean_paths(&next);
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

impl Strategy for VCarve {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::VCarve]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let (env, o, k) = (&input.env, &input.params, input.k);
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, OpKind::VCarve, "", &mut notes)? else {
            return Ok(Prepared::new(notes, VCarvePrep::Empty, 0));
        };
        let geo = &setup.geo;
        let region = &setup.region;
        let ctx = &setup.ctx;
        let (dia, so, depth) = (setup.tool.dia, setup.tool.so, setup.depth);

        let mut flat_clear: Option<FlatClear> = None;
        if !(geo.cone || matches!(geo.shape, ShapeKind::Ball | ShapeKind::Arc)) {
            return Err(tr_f("Operation {n}: V-carve needs a V-bit, engraving, tapered, ball nose or arc profile tool (choose one in Manage…)", &[("n", &(k + 1))]).into());
        }
        let mut zmax = depth.min(geo.z_full);
        if depth > geo.z_full + 1e-6 {
            notes.push(tr_f(
                "{pre}V-carve depth limited to {v} {un} (the tool diameter is reached).",
                &[("pre", &pre), ("v", &num(fl(zmax))), ("un", &un)],
            ));
        }
        let sv = (dia * so / 100.0 * 0.25).min(0.3).max(0.05);
        // Rough from the top down, then finish the slopes and any floor the end mill could not reach.
        let boundary = Boundary::new(region);
        if let Some(fd) = o.flat.filter(|v| *v > 1e-6) {
            if fd < zmax - 1e-9 {
                zmax = fd;
            } else if fd > zmax + 1e-9 {
                notes.push(tr_f("{pre}the flat depth ({v} {un}) is deeper than the V-carve depth, so it is {v2} {un2}.", &[("pre", &pre), ("v", &num(fl(fd))), ("un", &un), ("v2", &num(fl(zmax))), ("un2", &un)]));
            }
            if o.tool2.is_some() {
                match input.tools.second.as_ref() {
                    None => notes.push(tr_f("{pre}the flat end mill is not in the tool list: the V-bit clears the floor.", &[("pre", &pre)])),
                    Some(rt) if rt.shape != "flat" || !(rt.dia > 0.0 && rt.so > 0.0 && rt.feed > 0.0 && rt.plunge > 0.0 && rt.pd > 0.0) =>
                        notes.push(tr_f("{pre}\"Clear with\" needs a flat end mill with its values set: the V-bit clears the floor.", &[("pre", &pre)])),
                    Some(rt) => {
                        // this operation's own values for the flat end mill (the V-bit's are `custom`)
                        let rt = match &o.custom2 {
                            Some(cf) => custom_tool(cf, rt, &env.limits, &mut notes, &pre, "flat end mill"),
                            None => rt.clone(),
                        };
                        let df = geo.r_at(zmax);
                        // r_at is linear for a sharp cone. Other cutter profiles
                        // can cut a shallower cross-section from a deeper tool
                        // position, so leave room for their full-depth envelope too.
                        let inset_at = |z: f64| geo.r_at(-z).max(df - geo.r_at(zmax + z));
                        let pd = o.vcarve_clear_pass(&rt);
                        let nz = (zmax / pd - 1e-9).ceil().max(1.0) as usize;
                        if nz > 5000 {
                            return Err(tr_f("Operation {n}: the flat end mill would need {passes} passes; raise its pass depth.", &[("n", &(k + 1)), ("passes", &nz)]).into());
                        }
                        let zs: Vec<f64> = (1..=nz).map(|i| -zmax * (i as f64 / nz as f64)).collect();
                        let mut rctx = OpCtx { kind: OpKind::Pocket, dia: rt.dia, so: rt.so, plunge: rt.plunge, feed: rt.feed, ramp: ctx.ramp, rev: o.dir != "conv", helix: None, adapt: false, z0: ctx.z0, sz: ctx.sz, zs: Vec::new(),
                            tabs_on: false, ztab: 0.0, tab_w: 5.0, tab_n: 4.0, lead: 0.0, slow: 0.0, troch: None, corners: None };
                        let radius = rt.dia / 2.0;
                        let wall_stock = o.vcarve_wall_stock();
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
                            notes.push(tr_f("{pre}The end mill has no room with {v} {un} of wall stock. The V-bit cuts the floor.", &[("pre", &pre), ("v", &num(fl(wall_stock))), ("un", &un)]));
                        } else if layers.is_empty() {
                            notes.push(tr_f("{pre}There is no room for the {v} {un} end mill at the clearing depths. The V-bit carves it all.", &[("pre", &pre), ("v", &num(fl(rt.dia))), ("un", &un)]));
                            if let Some(fit) = floor_mill_fit(region, inset_at(-zmax), wall_stock, rt.dia, cancel)? {
                                notes.push(tr_f("{pre}An end mill of {v} {un} or less reaches the floor of every shape.", &[("pre", &pre), ("v", &num(fl(fit))), ("un", &un)]));
                            }
                        } else {
                            if let Some(last) = layers.last().filter(|layer| layer.depth > -zmax) {
                                notes.push(tr_f("{pre}The {v} {un} end mill does not fit on the floor at the flat depth: it clears down to {v2} {un2}, and the V-bit clears the floor.", &[("pre", &pre), ("v", &num(fl(rt.dia))), ("un", &un), ("v2", &num(fl(-last.depth))), ("un2", &un)]));
                                if let Some(fit) = floor_mill_fit(region, inset_at(-zmax), wall_stock, rt.dia, cancel)? {
                                    notes.push(tr_f("{pre}An end mill of {v} {un} or less reaches the floor of every shape.", &[("pre", &pre), ("v", &num(fl(fit))), ("un", &un)]));
                                }
                            } else if wall_stock > 0.0 {
                                notes.push(tr_f("{pre}The end mill clears first, leaving {v} {un} at the floor walls for the V-bit.", &[("pre", &pre), ("v", &num(fl(wall_stock))), ("un", &un)]));
                            } else {
                                notes.push(tr_f("{pre}The flat end mill clears the reachable floor first.", &[("pre", &pre)]));
                            }
                            rctx.zs = layers.iter().map(|layer| layer.depth).collect();
                            flat_clear = Some(FlatClear { tool: rt, ctx: rctx, layers });
                        }
                    }
                }
            }
        }
        notes.push(tr_f(
            "{pre}Effective V-carve depth limit: {v} {un}.",
            &[("pre", &pre), ("v", &num(fl(zmax))), ("un", &un)],
        ));
        if o.tool2.is_some() && o.flat.is_none_or(|v| v <= 1e-6) {
            notes.push(tr_f(
                "{pre}Set a flat depth to use the clearing tool.",
                &[("pre", &pre)],
            ));
        }
        let sharp = geo.cone && geo.rt == 0.0;
        let floor_clear = flat_clear.as_ref().and_then(|fc| {
            fc.layers
                .last()
                .filter(|layer| layer.depth == -zmax)
                .map(|layer| (layer, fc.tool.dia / 2.0))
        });
        let floor = if sharp || floor_clear.is_some() {
            floor_area(region, geo.r_at(zmax), cancel)?
        } else {
            Vec::new()
        };
        let left = match floor_clear {
            Some((layer, radius)) => remaining_floor(&floor, &layer.jobs, radius, cancel)?,
            None => Vec::new(),
        };
        let perimeter = clean_paths(&floor);
        let keep_floor_connections = o.flat_mill().is_some();
        let medial_graphs_opt = if sharp {
            medial::graphs(
                region,
                &perimeter,
                geo,
                zmax,
                keep_floor_connections,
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
                    return Err(tr_f(
                        "Operation {n}: could not validate the V-carve floor path.",
                        &[("n", &(k + 1))],
                    )
                    .into());
                };
                paths.push(VPath::with_role(path, PathRole::WallPerimeter, false));
            }
            // Phase 5: geometry-derived stepover and multi-strategy interior/residual floor clearing.
            let floor_strategies = floor::prepare_floor_strategies(
                &floor,
                &left,
                floor_clear.is_some(),
                o.vcarve_floor_cusp(),
                &boundary,
                geo,
                &setup.tool,
                zmax,
                ctx.rev,
                k,
                cancel,
            )?;
            (graphs, paths, floor_strategies)
        } else {
            if sharp && !region.is_empty() {
                notes.push(tr_f(
                    "{pre}The medial axis was unavailable; using offset paths.",
                    &[("pre", &pre)],
                ));
            } else if !sharp {
                notes.push(tr_f(
                    "{pre}This cutter profile uses offset paths.",
                    &[("pre", &pre)],
                ));
            }
            let dmax = if floor_clear.is_some() {
                geo.r_at(zmax)
            } else {
                f64::INFINITY
            };
            let mut rings = offset_paths(region, geo, sv, zmax, dmax, cancel)?;
            // The absolute floor remains valid if the iterative offsets stop early.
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
            notes.push(tr_f("{pre}the V-bit clears the corners and narrow parts of the floor that the flat end mill is too big for.", &[("pre", &pre)]));
        }
        if medial_graphs.is_empty()
            && paths.is_empty()
            && floor_strategies.is_empty()
            && flat_clear.is_none()
        {
            notes.push(tr_f(
                "{pre}no toolpath (tool too large?).",
                &[("pre", &pre)],
            ));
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
            notes.push(tr_f(
                "{pre}The geometry reaches {v} {un}.",
                &[("pre", &pre), ("v", &num(fl(reached))), ("un", &un)],
            ));
        }
        let pass_depth = o
            .pass_depth
            .filter(|v| *v > 0.0)
            .unwrap_or(setup.tool.pd)
            .min(setup.tool.pd);
        if o.pass_depth.is_some_and(|p| p > pass_depth + 1e-6) && v_depth > pass_depth + 1e-6 {
            notes.push(tr_f("{pre}The V-bit uses multiple passes where needed to stay within its {v} {un} stepdown limit.", &[("pre", &pre), ("v", &num(fl(pass_depth))), ("un", &un)]));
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
            return Err(GenError::Failed(
                "internal: wrong prepared state for VCarve".into(),
            ));
        };
        let VCarvePrep::Ready(ready) = vp else {
            return Ok(Planned::empty(from));
        };
        let (o, k) = (&input.params, input.k);
        let env = plan_env(input)?;
        let obs = stock::ObstacleChecker::new(env, &ready.tool, ready.z0, ready.sz);
        if let Some(clamp) = obs.invalid_clamp() {
            return Err(tr_f(
                "Op {n}: clamp {clamp} has an invalid position or dimensions.",
                &[("n", &(k + 1)), ("clamp", &(clamp + 1))],
            )
            .into());
        }
        stickout_check(env, ready, k)?;
        let mut b = PathBuilder::new(k, from);
        let tools: ResolvedTools = [
            Some((ready.tool.clone(), None)),
            ready
                .flat_clear
                .as_ref()
                .map(|fc| (fc.tool.clone(), Some(4))),
            None,
        ];
        let cell = ready
            .flat_clear
            .as_ref()
            .map_or(ready.geo.r, |fc| (fc.tool.dia * 0.5).max(ready.geo.r))
            .clamp(4.0, 32.0);
        let mut stock = stock::StockEvidence::with_cell(cell);
        if let Some(fc) = &ready.flat_clear {
            let flat_start = b.cur;
            let flat_item_start = b.items.len();
            cut_floor(&mut b, ready, fc, input);
            stock.record_committed_flat_moves(
                &b.items[flat_item_start..],
                flat_start,
                ready.z0,
                fc.tool.dia * 0.5,
            );
            b.rapid(None, None, Some(ready.sz), MoveKind::Retract);
        }
        b.tool(0, ready.sz);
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
            &mut stock,
            cancel,
        )
        .map_err(|e| match e {
            GenError::Failed(m) => GenError::Failed(format!("Op {}: {m}", k + 1)),
            other => other,
        })?;
        b.rapid(None, None, Some(ready.sz), MoveKind::Retract);

        b.pause(o, k, ready.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        let mut notes = Vec::new();
        if let stock::MachineKnowledge::Unknown(why) = obs.knowledge() {
            let what = match why {
                stock::UnknownMachineInfo::Travel => tr("the machine's travel is not known"),
                stock::UnknownMachineInfo::Holder => {
                    tr("the holder diameter or the tool's stick-out is not known")
                }
            };
            notes.push(tr_f(
                "Op {n}: {what}, so the V-carve retracts to safe Z between cuts without checking machine travel, and uses no stay-down links.",
                &[("n", &(k + 1)), ("what", &what)],
            ));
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

/// Audit the actual operation slice, including emitter-added moves and cached paths.
pub(in crate::toolpath) fn validate_emitted_moves(
    moves: &[Move],
    tools: &ResolvedTools,
    input: &OpInput,
    prep: &Prepared,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let Some(VCarvePrep::Ready(ready)) = prep.inner.downcast_ref::<VCarvePrep>() else {
        return Ok(());
    };
    validate_emitted_move_segments(
        moves,
        tools,
        plan_env(input)?,
        ready.z0,
        ready.sz,
        input.k,
        cancel,
    )
}

fn validate_emitted_move_segments(
    moves: &[Move],
    tools: &ResolvedTools,
    env: &PlanEnv,
    z0: f64,
    sz: f64,
    k: usize,
    cancel: &Cancel,
) -> Result<(), GenError> {
    use stock::obstacles::RetractHazard;
    let checkers = tools.each_ref().map(|slot| {
        slot.as_ref()
            .map(|(tool, _)| stock::ObstacleChecker::new(env, tool, z0, sz))
    });
    for (i, movement) in moves.iter().enumerate() {
        if i.is_multiple_of(256) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let obs = checkers[movement.which()].as_ref().ok_or_else(|| {
            GenError::Failed(format!(
                "Op {}: internal V-carve movement has no resolved tool",
                k + 1
            ))
        })?;
        let (at, to) = (movement.from, movement.to);
        let depth = (-at[2].min(to[2])).max(0.0);
        if let Some(hazard) = obs.movement_hazard(at, to, depth) {
            let (clamp, part) = match hazard {
                RetractHazard::ClampCutter { clamp } => (clamp, tr("the tool or shank")),
                RetractHazard::ClampHolder { clamp } => (clamp, tr("the tool holder")),
                _ => {
                    return Err(tr_f(
                        "Op {n}: V-carve movement is unsafe: {reason}",
                        &[("n", &(k + 1)), ("reason", &hazard.to_string())],
                    )
                    .into())
                }
            };
            let stage = if movement.alt {
                tr("flat clearing")
            } else {
                tr("V-bit machining")
            };
            return Err(tr_f(
                "Op {n}: {part} would hit clamp {clamp} during {stage} between {from} and {to} (stock coordinates in mm).",
                &[
                    ("n", &(k + 1)),
                    ("part", &part),
                    ("clamp", &(clamp + 1)),
                    ("stage", &stage),
                    ("from", &format!("{at:.3?}")),
                    ("to", &format!("{to:.3?}")),
                ],
            )
            .into());
        }
    }
    Ok(())
}

/// With the machine's holder check on, refuse an operation whose V-bit or flat end mill would cut
/// deeper below the real stock top (Z = 0) than it sticks out of its holder: the holder would
/// reach the stock during the cut itself, not only between cuts.
fn stickout_check(m: &PlanEnv, ready: &VCarveReady, k: usize) -> Result<(), GenError> {
    if !(m.holder_on && m.holder.is_some_and(|d| d.is_finite() && d > 0.0)) {
        return Ok(());
    }
    let v_depth = ready
        .medial_graphs
        .iter()
        .map(MedialGraph::max_depth)
        .chain(ready.paths.iter().map(VPath::max_depth))
        .chain(std::iter::once(ready.floor_strategies.max_depth()))
        .fold(0.0_f64, f64::max);
    let flat = ready.flat_clear.as_ref().map(|fc| {
        (
            &fc.tool,
            fc.layers.iter().map(|l| -l.depth).fold(0.0_f64, f64::max),
        )
    });
    for (tool, depth) in std::iter::once((&ready.tool, v_depth)).chain(flat) {
        // planner depths are below `z0` (the air-cut lift); the stock top is at Z = 0
        let real = depth - ready.z0;
        if tool.stick.is_finite() && tool.stick > 0.0 && real > 0.0 && real + 0.015 >= tool.stick {
            return Err(GenError::Failed(tr_f(
                "Op {n}: {tool} sticks out {stick} mm below its holder but cuts {depth} mm into the stock: the holder would reach the stock.",
                &[("n", &(k + 1)), ("tool", &tool.name), ("stick", &num(to_fixed(tool.stick, 2))), ("depth", &num(to_fixed(real, 2)))],
            )));
        }
    }
    Ok(())
}

fn cut_floor(b: &mut PathBuilder, ready: &VCarveReady, fc: &FlatClear, input: &OpInput) {
    let diameter = num(to_fixed(fc.tool.dia / input.units.factor(), 4));
    let unit = input.units.name();
    b.tool(1, ready.sz);
    b.op_comment(format!(
        "Operation {}: V-carve, flat floor, tool {diameter} {unit}",
        input.k + 1
    ));
    for layer in &fc.layers {
        let mut jobs = layer.jobs.clone();
        let safe_link = |a, b| ready.boundary.permits_flat(a, b, layer.required_clearance);
        run_jobs_checked(
            b,
            &fc.ctx,
            &mut jobs,
            &layer.area,
            &[layer.depth],
            &[],
            Some(&safe_link),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toolpath::dressup::Role;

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
        let tools = [
            Some((main.clone(), None)),
            Some((flat.clone(), Some(4))),
            None,
        ];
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
                alt: true,
                det: false,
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
            alt: true,
            det: false,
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
            alt: true,
            det: false,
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
