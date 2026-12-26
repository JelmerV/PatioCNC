//! Pocket operation: ring clearing, finishing pass and rest machining with a smaller flat cutter.
use super::super::dressup::{corner_relief, corner_slow, CornerRelief};
use super::super::geom::{separate, widest_fit, S};
use super::super::oppath::{Cancel, GenError, PathBuilder};
use super::super::plan::{mk_jobs_cancel, no_toolpath_reason, Job, OpCtx, PlanTool};
use super::super::runs::{run_jobs, run_with_finish, Finish};
use super::super::{num, to_fixed, tool_label, ToolGeo};
use super::profile::{emit_by_pass, prepare_jobs, relief_notes, relieve, wall_dists, WallJobs};
use super::{
    jobs_bytes, op_header_comment, paths_bytes, prepare_cut, second_tool_passes, OpInput, Planned,
    PrepInput, PreparedState, ResolvedTools, TypedStrategy,
};
use crate::clip::{self, Path};
use crate::i18n::{tr_f, tr_nf};
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{CommonCutSettings, PocketSettings, ResolvedOp, RestTool};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};
use std::sync::Arc;

pub(in crate::toolpath) struct Pocket;

pub(super) struct RestPlan {
    tool: Tool,
    area: Vec<Path>,
    ctx: OpCtx,
    jobs: Vec<Job>,
    zs: Vec<f64>,
}

pub(super) struct PocketReady {
    tool: Tool,
    geo: ToolGeo,
    ctx: OpCtx,
    by_pass: bool,
    jobs: Vec<Job>,
    fin: Vec<Job>,
    region: Vec<Path>,
    closed: Vec<Path>,
    open: Vec<Path>,
    zs: Vec<f64>,
    fz: Vec<f64>,
    rest: Option<RestPlan>,
    /// The offset distances of the walls (`profile::wall_dists`).
    walls: Vec<f64>,
}

pub(super) struct PocketNoToolpath {
    tool: Tool,
    region: Vec<Path>,
    closed: Vec<Path>,
}

pub(super) enum PocketPrep {
    Empty,
    NoToolpath(Box<PocketNoToolpath>),
    /// Main tool was too wide; the whole pocket is cut with the Corners (rest) tool alone.
    RestOnly(Box<(RestPlan, f64)>),
    Ready(Box<PocketReady>),
}

/// Prepares the rest-machining cleanup pass for a pocket, pushing any skip notes into `notes`. `corners`: the corner relief it cuts in
/// place of the main tool.
#[allow(clippy::too_many_arguments)]
fn prepare_rest(
    input: &PrepInput,
    op: &ResolvedOp,
    rest: &RestTool,
    main: &OpCtx,
    region: &[Path],
    corners: Option<CornerRelief>,
    notes: &mut Vec<Note>,
    cancel: &Cancel,
) -> Result<Option<RestPlan>, GenError> {
    let k = input.k;
    let (cut, _) = settings(op)?;
    let (tool, depth) = (&cut.tool, op.common.depth);
    let pre = format!("Op {}: ", k + 1);
    let ku = input.units.factor();
    let un = input.units.name();
    let RestTool::Tool(rt) = rest else {
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "⚠ {pre}the corners are not cleared: the Corners tool is not in the tool list. Choose another one.",
                    &[("pre", &pre)],
                ),
            )
            .code(NoteCode::PocketRestMissing)
            .setting(Setting::Rest)
            .tool(ToolRole::Second, None),
        );
        return Ok(None);
    };
    if rt.shape != "flat" || tool.shape != "flat" {
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "⚠ {pre}the corners are not cleared: the main tool and the Corners tool must both be flat end mills.",
                    &[("pre", &pre)],
                ),
            )
            .code(NoteCode::PocketRestNeedsFlat)
            .setting(Setting::Rest)
            .tool(ToolRole::Second, Some(&rt.id)),
        );
        return Ok(None);
    }
    if rt.dia >= tool.dia - 1e-9 {
        notes.push(
            Note::of_op(k, tr_f("⚠ {pre}the corners are not cleared: the Corners tool ({v} {un}) must be smaller than the main tool ({v2} {un2}).", &[("pre", &pre), ("v", &num(to_fixed(rt.dia / ku, 4))), ("un", &un), ("v2", &num(to_fixed(tool.dia / ku, 4))), ("un2", &un)]))
                .code(NoteCode::PocketRestNotSmaller)
                .setting(Setting::Rest)
                .tool(ToolRole::Second, Some(&rt.id))
                .value("diameter", rt.dia, Unit::Mm)
                .value("main", tool.dia, Unit::Mm),
        );
        return Ok(None);
    }
    if !(rt.dia > 0.0 && rt.so > 0.0 && rt.feed > 0.0 && rt.plunge > 0.0 && rt.pd > 0.0) {
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "⚠ {pre}the corners are not cleared: a value of the Corners tool is missing. Fill it in under Tools.",
                    &[("pre", &pre)],
                ),
            )
            .code(NoteCode::PocketRestValues)
            .setting(Setting::Rest)
            .tool(ToolRole::Second, Some(&rt.id)),
        );
        return Ok(None);
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let rs = rt.dia / 2.0;
    let sharp = corners.map(|style| Arc::new(corner_relief::relieved(region, true, style, rs)));
    if let Some(style) = corners {
        notes.extend(relief_notes(&pre, region, true, style, rs));
    }
    // the tool starts a relief a radius from both walls: the area has to reach that far, and a little on
    let visit: Vec<([f64; 2], f64)> = (sharp.iter().flat_map(|s| s.iter()))
        .map(|c| (c.p, corner_relief::dogbone_len(c.theta, rs) + 0.2 * rs))
        .collect();
    let area = crate::rest::cleanup_region(region, tool.dia / 2.0, rs, &visit);
    if area.is_empty() {
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "{pre}the main tool leaves nothing for the {v} {un} Corners tool to clear.",
                    &[
                        ("pre", &pre),
                        ("v", &num(to_fixed(rt.dia / ku, 4))),
                        ("un", &un),
                    ],
                ),
            )
            .code(NoteCode::PocketRestNothingLeft)
            .setting(Setting::Rest)
            .tool(ToolRole::Second, Some(&rt.id))
            .value("diameter", rt.dia, Unit::Mm),
        );
        return Ok(None);
    }
    let pd = cut.pass.min(rt.pd);
    let nz = second_tool_passes(k, input.units, rt, Setting::Rest, pd, depth)?;
    let zs: Vec<f64> = (0..nz)
        .map(|i| -(depth / nz as f64) * (i as f64 + 1.0))
        .collect();
    let rctx = OpCtx {
        tool: PlanTool {
            op: k,
            role: ToolRole::Second,
            id: rt.id.clone(),
            setting: Setting::Rest,
        },
        kind: OpKind::Pocket,
        dia: rt.dia,
        so: rt.so,
        plunge: rt.plunge,
        feed: rt.feed,
        ramp: main.ramp,
        rev: main.rev,
        helix: None,
        adapt: false,
        z0: main.z0,
        sz: main.sz,
        zs: zs.clone(),
        tabs_on: false,
        ztab: 0.0,
        tab_w: 5.0,
        tab_n: 4.0,
        lead: 0.0,
        slow: 0.0,
        troch: None,
        corners,
        // where the leftover meets the pocket's wall, the rest tool's ring is that wall: offset as finely as the main tool's
        kern: main.kern,
    };
    let mut jobs = mk_jobs_cancel(&rctx, &area, &[], &[], rs, cancel)?;
    if sharp.is_some() {
        relieve(&mut jobs, rs);
        for r in jobs.iter_mut().filter_map(|j| j.relief.as_mut()) {
            r.only = sharp.clone();
        }
    }
    if jobs.is_empty() {
        notes.push(
            Note::of_op(
                k,
                tr_f(
                    "⚠ {pre}the corners are not cleared: they are too narrow for the {v} {un} Corners tool. Choose a smaller one.",
                    &[
                        ("pre", &pre),
                        ("v", &num(to_fixed(rt.dia / ku, 4))),
                        ("un", &un),
                    ],
                ),
            )
            .code(NoteCode::PocketRestTooNarrow)
            .setting(Setting::Rest)
            .tool(ToolRole::Second, Some(&rt.id))
            .value("diameter", rt.dia, Unit::Mm),
        );
        return Ok(None);
    }
    Ok(Some(RestPlan {
        tool: rt.as_ref().clone(),
        area,
        ctx: rctx,
        jobs,
        zs,
    }))
}

fn emit_rest(
    b: &mut PathBuilder,
    k: usize,
    rp: &RestPlan,
    sz: f64,
    units: Units,
    tools: &mut ResolvedTools,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let ku = units.factor();
    let un = units.name();
    let dia_txt = num(to_fixed(rp.tool.dia / ku, 4));
    tools.set(ToolRole::Second, rp.tool.clone(), Some(4));
    b.tool(ToolRole::Second, sz);
    b.op_comment(format!(
        "Operation {}: pocket, corners and narrow parts, tool {} {}",
        k + 1,
        dia_txt,
        un
    ));
    run_jobs(b, &rp.ctx, rp.jobs.clone(), &rp.area, &rp.zs, cancel)
}

/// The warning that part of an adaptive pocket is too narrow for the loops that open it: a plain ring cuts it in the tool's full
/// width.
fn narrow_note(
    k: usize,
    pre: &str,
    c: &OpCtx,
    region: &[Path],
    r: f64,
    ku: f64,
    un: &str,
) -> Option<Note> {
    let rl = c.troch?.r;
    // where the middle of the tool goes, and what of that the loops reach
    let all = clip::offset(region, -r * S, S * 0.01);
    let open = clip::offset(&all, -rl * S, S * 0.01);
    let open = clip::offset(&open, rl * S, S * 0.01);
    let left = clip::boolean(clip::BoolKind::Difference, &all, &open);
    // less the hair the round joins leave along a curved wall
    let left = clip::offset(&left, -0.02 * S, S * 0.01);
    // the corners of an open place are short: what counts is as long as the tool is wide, or has no circles beside it at all
    let long = |p: &&Path| {
        let span = |a: usize| {
            let v = p.iter().map(|q| q[a]);
            v.clone().max().unwrap_or(0) - v.min().unwrap_or(0)
        };
        span(0).max(span(1)) as f64 > c.dia * S
    };
    let alone = |p: &&Path| {
        let round = clip::offset(std::slice::from_ref(*p), 0.1 * S, S * 0.01);
        clip::boolean(clip::BoolKind::Intersect, &round, &open).is_empty()
    };
    let counts = |p: &&Path| clip::area(p) > 0.0 && (long(p) || alone(p));
    let at = left.iter().find(counts)?.first()?.map(|v| v as f64 / S);
    let fl = |v: f64| num(to_fixed(v / ku, if ku == 1.0 { 1 } else { 3 }));
    let wide = 2.0 * (r + rl);
    Some(
        Note::of_op(
            k,
            tr_f(
                "⚠ {pre}part of the pocket is narrower than {w} {un}, near {x}, {y} {un}: the opening circles do not fit there, so the tool cuts in its full width. Use a smaller tool, or lower the pass depth.",
                &[
                    ("pre", &pre),
                    ("w", &fl(wide)),
                    ("x", &fl(at[0])),
                    ("y", &fl(at[1])),
                    ("un", &un),
                ],
            ),
        )
        .code(NoteCode::AdaptiveNarrow)
        .setting(Setting::Adaptive)
        .at([at[0], at[1], 0.0])
        .value("width", wide, Unit::Mm),
    )
}

impl TypedStrategy for Pocket {
    type Prepared = PocketPrep;

    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Pocket]
    }

    fn prepare(
        &self,
        input: &PrepInput,
        cancel: &Cancel,
    ) -> Result<PreparedState<PocketPrep>, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let mut notes = Vec::new();
        let Some(mut setup) = prepare_cut(input, OpKind::Pocket, "", &mut notes)? else {
            return Ok(PreparedState::new(notes, PocketPrep::Empty, 0));
        };
        let op = input.resolved()?;
        let (_, ps) = settings(op)?;
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }

        // a Corners tool cuts the corner reliefs, to its own size: the main tool then only clears the pocket
        let small_corners = match &ps.rest {
            Some(RestTool::Tool(rt)) if crate::rest::usable(&setup.tool, rt) => {
                setup.ctx.corners.take()
            }
            _ => None,
        };

        let mut by_pass = false;
        let WallJobs { jobs, fin, .. } = if setup.geo.cone {
            by_pass = true;
            notes.push(super::cone_walls_note(k, &pre, &setup.geo, &setup.tool));
            notes.push(
                Note::of_op(k, tr_f("{pre}a pocket cut with a cone tool has a ridged floor (try V-carve or a flat tool).", &[("pre", &pre)]))
                    .code(NoteCode::PocketConeFloor)
                    .setting(Setting::Tool)
                    .tool(ToolRole::Main, Some(&setup.tool.id)),
            );
            WallJobs::default()
        } else {
            prepare_jobs(
                &ps.wall,
                OpKind::Pocket,
                &setup.tool,
                &setup.geo,
                &setup.ctx,
                &setup.region,
                &setup.closed,
                &setup.open,
                setup.rr,
                setup.depth,
                setup.fz_limited,
                ku,
                un,
                imp,
                &pre,
                &mut notes,
                cancel,
            )?
        };

        if setup.ctx.adapt && !by_pass && !jobs.is_empty() {
            let r = setup.rr + ps.wall.finish.as_ref().map_or(0.0, |f| f.leave);
            notes.extend(narrow_note(k, &pre, &setup.ctx, &setup.region, r, ku, un));
        }

        if !by_pass && jobs.is_empty() {
            // where the main tool fits in none of the shapes, its Corners tool cuts what it fits in itself
            if let Some(rest) = &ps.rest {
                if let Some(rp) = prepare_rest(
                    input,
                    op,
                    rest,
                    &setup.ctx,
                    &setup.region,
                    small_corners,
                    &mut notes,
                    cancel,
                )? {
                    let rn = tool_label(&rp.tool.name);
                    let w = widest_fit(&setup.region, setup.tool.dia);
                    let n = separate(&setup.region).len() as u64;
                    notes.push(
                        Note::of_op(k, tr_nf(n,
                            "⚠ {pre}the {tool} does not fit in the shape (at most {w} {un} wide), so only the Corners tool, the {corners}, cuts here. Choose a smaller main tool.",
                            "⚠ {pre}the {tool} fits in none of the {n} shapes (at most {w} {un} wide), so only the Corners tool, the {corners}, cuts here. Choose a smaller main tool.",
                            &[("pre", &pre), ("tool", &tool_label(&setup.tool.name)), ("w", &num(to_fixed(w / ku, 2))), ("un", &un), ("corners", &rn)]))
                            .code(NoteCode::PocketRestWholePocket)
                            .setting(Setting::Tool)
                            .tool(ToolRole::Main, Some(&setup.tool.id))
                            .value("width", w, Unit::Mm),
                    );
                    let bytes = jobs_bytes(&rp.jobs) + paths_bytes(&rp.area);
                    return Ok(PreparedState::new(
                        notes,
                        PocketPrep::RestOnly(Box::new((rp, setup.sz))),
                        bytes,
                    ));
                }
            }
            let bytes = paths_bytes(&setup.region) + paths_bytes(&setup.closed);
            return Ok(PreparedState::new(
                notes,
                PocketPrep::NoToolpath(Box::new(PocketNoToolpath {
                    tool: setup.tool,
                    region: setup.region,
                    closed: setup.closed,
                })),
                bytes,
            ));
        }

        let rest = match &ps.rest {
            Some(rest) if !by_pass => {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                prepare_rest(
                    input,
                    op,
                    rest,
                    &setup.ctx,
                    &setup.region,
                    small_corners,
                    &mut notes,
                    cancel,
                )?
            }
            _ => None,
        };

        let rest_bytes = rest
            .as_ref()
            .map_or(0, |r| jobs_bytes(&r.jobs) + paths_bytes(&r.area));
        let bytes = jobs_bytes(&jobs)
            + jobs_bytes(&fin)
            + rest_bytes
            + paths_bytes(&setup.region)
            + paths_bytes(&setup.closed)
            + paths_bytes(&setup.open);
        Ok(PreparedState::new(
            notes,
            PocketPrep::Ready(Box::new(PocketReady {
                walls: wall_dists(
                    &ps.wall,
                    &setup.geo,
                    setup.rr,
                    setup.depth,
                    by_pass,
                    &setup.zs,
                ),
                tool: setup.tool,
                geo: setup.geo,
                ctx: setup.ctx,
                by_pass,
                jobs,
                fin,
                region: setup.region,
                closed: setup.closed,
                open: setup.open,
                zs: setup.zs,
                fz: setup.fz,
                rest,
            })),
            bytes,
        ))
    }

    fn plan(
        &self,
        prepared: &PocketPrep,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let k = input.k;
        // the pause, the stock left for the finishing pass and whether that has its own step; read only where the operation
        // produced a toolpath
        let tail = || -> Result<(Option<&str>, f64, bool), GenError> {
            let op = input.resolved()?;
            let (_, ps) = settings(op)?;
            Ok((
                op.common.pause.as_deref(),
                ps.wall.finish.as_ref().map_or(0.0, |f| f.leave),
                ps.wall.finish.as_ref().is_some_and(|f| f.step.is_some()),
            ))
        };
        match prepared {
            PocketPrep::Empty => Ok(Planned::empty(from)),
            PocketPrep::NoToolpath(info) => {
                let pre = format!("Op {}: ", k + 1);
                let mut planned = Planned::empty(from);
                planned.notes.push(
                    no_toolpath_reason(
                        &input.alternatives,
                        k,
                        OpKind::Pocket,
                        &info.tool,
                        &info.region,
                        &info.closed,
                        input.units.factor(),
                        input.units.name(),
                    )
                    .unwrap_or_else(|| super::no_toolpath_note(k, &pre, &info.tool, input.units)),
                );
                Ok(planned)
            }
            PocketPrep::RestOnly(boxed) => {
                let (rp, sz) = &**boxed;
                let mut b = PathBuilder::new(k, from);
                let mut tools = ResolvedTools::default();
                emit_rest(&mut b, k, rp, *sz, input.units, &mut tools, cancel)?;
                crate::toolpath::native_arcs::apply_walls(
                    &mut b.items,
                    from,
                    &input.shapes,
                    &[rp.tool.dia / 2.0],
                    rp.ctx.kern,
                    cancel,
                )?;
                b.pause(tail()?.0, k, *sz);
                let (path, marks, lead_skipped, helix_skipped) = b.finish();
                Ok(Planned {
                    path,
                    tools,
                    notes: vec![],
                    marks,
                    lead_skipped,
                    helix_skipped,
                    produced: true,
                })
            }
            PocketPrep::Ready(ready) => {
                let (pause, leave, own_step) = tail()?;
                let mut b = PathBuilder::new(k, from);
                let mut tools = ResolvedTools::main(ready.tool.clone());
                b.tool(ToolRole::Main, ready.ctx.sz);
                b.op_comment(op_header_comment(
                    k,
                    OpKind::Pocket,
                    &ready.tool,
                    &ready.geo,
                    input.units,
                ));
                if ready.by_pass {
                    emit_by_pass(
                        &mut b,
                        &ready.ctx,
                        &ready.geo,
                        &ready.region,
                        &ready.closed,
                        &ready.open,
                        &ready.zs,
                        cancel,
                    )?;
                    corner_slow::apply_items(&mut b.items, ready.ctx.dia * 0.75, ready.ctx.slow);
                    // a wall of a drawn arc is the concentric arc (CV3c)
                    crate::toolpath::native_arcs::apply_walls(
                        &mut b.items,
                        from,
                        &input.shapes,
                        &ready.walls,
                        ready.ctx.kern,
                        cancel,
                    )?;
                } else {
                    run_with_finish(
                        &mut b,
                        &ready.ctx,
                        ready.jobs.clone(),
                        &ready.zs,
                        &ready.region,
                        Finish {
                            jobs: ready.fin.clone(),
                            whole: &[],
                            leave,
                            depths: &ready.fz,
                            own: own_step,
                            op: k,
                        },
                        cancel,
                    )?;
                    corner_slow::apply_items(&mut b.items, ready.ctx.dia * 0.75, ready.ctx.slow);
                    let mut walls = ready.walls.clone();
                    if let Some(rp) = &ready.rest {
                        emit_rest(&mut b, k, rp, ready.ctx.sz, input.units, &mut tools, cancel)?;
                        walls.push(rp.tool.dia / 2.0);
                    }
                    crate::toolpath::native_arcs::apply_walls(
                        &mut b.items,
                        from,
                        &input.shapes,
                        &walls,
                        ready.ctx.kern,
                        cancel,
                    )?;
                }
                b.pause(pause, k, ready.ctx.sz);
                let (path, marks, lead_skipped, helix_skipped) = b.finish();
                Ok(Planned {
                    path,
                    tools,
                    notes: vec![],
                    marks,
                    lead_skipped,
                    helix_skipped,
                    produced: true,
                })
            }
        }
    }
}

/// The common and Pocket settings of a resolved Pocket operation (its cutting settings are `prepare_cut`'s).
fn settings(op: &ResolvedOp) -> Result<(&CommonCutSettings, &PocketSettings), GenError> {
    op.pocket().ok_or_else(|| {
        GenError::internal(format!(
            "internal: no Pocket settings for {}",
            op.common.op_kind
        ))
    })
}
