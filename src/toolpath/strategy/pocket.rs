//! Pocket operation: ring clearing, finishing pass and rest machining with a smaller flat cutter.
use super::super::dressup::corner_slow;
use super::super::geom::narrowest_width;
use super::super::oppath::{Cancel, GenError, PathBuilder};
use super::super::plan::{finish_pass, mk_jobs_cancel, no_toolpath_reason, run_jobs, Job, OpCtx};
use super::super::{num, to_fixed, tool_label, ToolGeo};
use super::profile::{emit_by_pass, prepare_jobs};
use super::{
    jobs_bytes, op_header_comment, paths_bytes, prepare_cut, OpInput, Planned, Prepared,
    ResolvedTools, Strategy,
};
use crate::clip::Path;
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::OpKind;
use crate::opsettings::{CommonCutSettings, PocketSettings, ResolvedOp, RestTool};

pub(in crate::toolpath) struct Pocket;

struct RestPlan {
    tool: Tool,
    area: Vec<Path>,
    ctx: OpCtx,
    jobs: Vec<Job>,
    zs: Vec<f64>,
}

struct PocketReady {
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
}

struct PocketNoToolpath {
    tool: Tool,
    region: Vec<Path>,
    closed: Vec<Path>,
}

enum PocketPrep {
    Empty,
    NoToolpath(Box<PocketNoToolpath>),
    /// Main tool was too wide; the whole pocket is cut with the Corners (rest) tool alone.
    RestOnly(Box<(RestPlan, f64)>),
    Ready(Box<PocketReady>),
}

/// Prepares the rest-machining cleanup pass for a pocket, pushing any skip notes into `notes`.
#[allow(clippy::too_many_arguments)]
fn prepare_rest(
    input: &OpInput,
    cut: &CommonCutSettings,
    depth: f64,
    rest: &RestTool,
    main: &OpCtx,
    region: &[Path],
    notes: &mut Vec<String>,
    cancel: &Cancel,
) -> Result<Option<RestPlan>, GenError> {
    let k = input.k;
    let tool = &cut.tool;
    let pre = format!("Op {}: ", k + 1);
    let ku = input.units.factor();
    let un = input.units.name();
    let RestTool::Tool(rt) = rest else {
        notes.push(tr_f(
            "{pre}rest machining skipped: its tool is not in the tool list.",
            &[("pre", &pre)],
        ));
        return Ok(None);
    };
    if rt.shape != "flat" || tool.shape != "flat" {
        notes.push(tr_f(
            "{pre}rest machining needs flat end mills (the main tool and the cleanup tool).",
            &[("pre", &pre)],
        ));
        return Ok(None);
    }
    if rt.dia >= tool.dia - 1e-9 {
        notes.push(tr_f("{pre}rest machining skipped: the cleanup tool ({v} {un}) must be smaller than the main tool ({v2} {un2}).", &[("pre", &pre), ("v", &num(to_fixed(rt.dia / ku, 4))), ("un", &un), ("v2", &num(to_fixed(tool.dia / ku, 4))), ("un2", &un)]));
        return Ok(None);
    }
    if !(rt.dia > 0.0 && rt.so > 0.0 && rt.feed > 0.0 && rt.plunge > 0.0 && rt.pd > 0.0) {
        notes.push(tr_f(
            "{pre}rest machining skipped: check the cleanup tool's values.",
            &[("pre", &pre)],
        ));
        return Ok(None);
    }
    if cancel.is_cancelled() {
        return Err(GenError::Cancelled);
    }
    let area = crate::rest::cleanup_region(region, tool.dia / 2.0, rt.dia / 2.0);
    if area.is_empty() {
        notes.push(tr_f(
            "{pre}rest machining: nothing is left for the {v} {un} tool to clear.",
            &[
                ("pre", &pre),
                ("v", &num(to_fixed(rt.dia / ku, 4))),
                ("un", &un),
            ],
        ));
        return Ok(None);
    }
    let pd = cut.pass.min(rt.pd);
    let nz = (depth / pd - 1e-9).ceil().clamp(1.0, 5000.0) as usize;
    let zs: Vec<f64> = (0..nz)
        .map(|i| -(depth / nz as f64) * (i as f64 + 1.0))
        .collect();
    let rctx = OpCtx {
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
        corners: None,
    };
    let jobs = mk_jobs_cancel(&rctx, &area, &[], &[], rt.dia / 2.0, cancel)?;
    if jobs.is_empty() {
        notes.push(tr_f(
            "{pre}rest machining: what is left is too narrow for the {v} {un} tool.",
            &[
                ("pre", &pre),
                ("v", &num(to_fixed(rt.dia / ku, 4))),
                ("un", &un),
            ],
        ));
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
) {
    let ku = units.factor();
    let un = units.name();
    let dia_txt = num(to_fixed(rp.tool.dia / ku, 4));
    tools[1] = Some((rp.tool.clone(), Some(4)));
    b.tool(1, sz);
    b.op_comment(format!(
        "Operation {}: pocket, corners and narrow parts, tool {} {}",
        k + 1,
        dia_txt,
        un
    ));
    let mut jobs = rp.jobs.clone();
    run_jobs(b, &rp.ctx, &mut jobs, &rp.area, &rp.zs, &[]);
}

impl Strategy for Pocket {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Pocket]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, OpKind::Pocket, "", &mut notes)? else {
            return Ok(Prepared::new(notes, PocketPrep::Empty, 0));
        };
        let op = input.resolved()?;
        let (cut, ps) = settings(op)?;
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }

        let mut by_pass = false;
        let (jobs, fin) = if setup.geo.cone {
            by_pass = true;
            notes.push(tr_f(
                "{pre}{label}: walls are sloped, with the top edge on the line.",
                &[
                    ("pre", &pre),
                    ("label", &crate::i18n::tr_dyn(setup.geo.shape.label())),
                ],
            ));
            notes.push(tr_f("{pre}a pocket cut with a cone tool has a ridged floor (try V-carve or a flat tool).", &[("pre", &pre)]));
            (Vec::new(), Vec::new())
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

        if !by_pass && jobs.is_empty() {
            // a pocket the main tool is too wide for is cut whole by its Corners tool, when it has one
            if let Some(rest) = &ps.rest {
                if let Some(rp) = prepare_rest(
                    input,
                    cut,
                    op.common.depth,
                    rest,
                    &setup.ctx,
                    &setup.region,
                    &mut notes,
                    cancel,
                )? {
                    let rn = tool_label(&rp.tool.name);
                    notes.push(tr_f("{pre}the {tool} is wider than the shape (about {w} {un}), so the whole pocket is cut with the Corners tool, the {corners}.",
                        &[("pre", &pre), ("tool", &tool_label(&setup.tool.name)), ("w", &num(to_fixed(narrowest_width(&setup.region, setup.tool.dia) / ku, 2))), ("un", &un), ("corners", &rn)]));
                    let bytes = jobs_bytes(&rp.jobs) + paths_bytes(&rp.area);
                    return Ok(Prepared::new(
                        notes,
                        PocketPrep::RestOnly(Box::new((rp, setup.sz))),
                        bytes,
                    ));
                }
            }
            let bytes = paths_bytes(&setup.region) + paths_bytes(&setup.closed);
            return Ok(Prepared::new(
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
                    cut,
                    op.common.depth,
                    rest,
                    &setup.ctx,
                    &setup.region,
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
        Ok(Prepared::new(
            notes,
            PocketPrep::Ready(Box::new(PocketReady {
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
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        _cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(pp) = prep.inner.downcast_ref::<PocketPrep>() else {
            return Err(GenError::Failed(
                "internal: wrong prepared state for Pocket".into(),
            ));
        };
        let k = input.k;
        // the pause, and whether the finishing pass has its own step; read only where the operation produced a toolpath
        let tail = || -> Result<(Option<&str>, bool), GenError> {
            let op = input.resolved()?;
            let (_, ps) = settings(op)?;
            Ok((
                op.common.pause.as_deref(),
                ps.wall.finish.as_ref().is_some_and(|f| f.step.is_some()),
            ))
        };
        match pp {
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
                    .unwrap_or_else(|| {
                        tr_f("{pre}no toolpath (tool too large?).", &[("pre", &pre)])
                    }),
                );
                Ok(planned)
            }
            PocketPrep::RestOnly(boxed) => {
                let (rp, sz) = &**boxed;
                let mut b = PathBuilder::new(k, from);
                let mut tools: ResolvedTools = [None, None, None];
                emit_rest(&mut b, k, rp, *sz, input.units, &mut tools);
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
                let (pause, own_step) = tail()?;
                let mut b = PathBuilder::new(k, from);
                let mut tools: ResolvedTools = [Some((ready.tool.clone(), None)), None, None];
                b.tool(0, ready.ctx.sz);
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
                    );
                    corner_slow::apply_items(&mut b.items, ready.ctx.dia * 0.75, ready.ctx.slow);
                } else {
                    let mut jobs = ready.jobs.clone();
                    let mut fin = ready.fin.clone();
                    run_jobs(&mut b, &ready.ctx, &mut jobs, &ready.region, &ready.zs, &[]);
                    finish_pass(
                        &mut b,
                        &ready.ctx,
                        &mut fin,
                        &ready.region,
                        &ready.fz,
                        own_step,
                        k,
                    );
                    corner_slow::apply_items(&mut b.items, ready.ctx.dia * 0.75, ready.ctx.slow);
                    if let Some(rp) = &ready.rest {
                        emit_rest(&mut b, k, rp, ready.ctx.sz, input.units, &mut tools);
                    }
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
        GenError::Failed(format!(
            "internal: no Pocket settings for {}",
            op.common.op_kind
        ))
    })
}
