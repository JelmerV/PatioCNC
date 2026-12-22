//! Profile (outside, inside, on line) and shared wall-finishing job construction and emission.
use super::super::dressup::{corner_relief, corner_slow, Role};
use super::super::geom::S;
use super::super::oppath::{Cancel, GenError, PathBuilder};
use super::super::plan::{
    apply_starts, assign_manual_tabs, finish_pass, mk_jobs_cancel, no_toolpath_reason, run_jobs,
    start_points, tabs_on_size, FinishSteps, Job, OpCtx,
};
use super::super::{num, to_fixed, ShapeKind, ToolGeo};
use super::{
    jobs_bytes, no_toolpath_note, op_header_comment, paths_bytes, prepare_cut, OpInput, Planned,
    Prepared, ResolvedTools, Strategy,
};
use crate::clip::Path;
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{CommonCutSettings, ProfileSettings, ResolvedOp, WallSettings};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Profile;

struct ProfileReady {
    kind: OpKind,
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
    /// The offset distances of the walls ([`wall_dists`]).
    walls: Vec<f64>,
}

struct NoToolpathInfo {
    kind: OpKind,
    tool: Tool,
    region: Vec<Path>,
    closed: Vec<Path>,
}

enum ProfilePrep {
    Empty,
    NoToolpath(Box<NoToolpathInfo>),
    Ready(Box<ProfileReady>),
}

/// The tool's radius at the wall: narrower than the tool when a ball or arc tool does not reach its full width.
fn wall_r(geo: &ToolGeo, rr: f64, depth: f64) -> f64 {
    if matches!(geo.shape, ShapeKind::Ball | ShapeKind::Arc) && depth < geo.z_full {
        geo.r_at(depth)
    } else {
        rr
    }
}

/// The distances (mm) a Profile or Pocket offsets its shapes by for its walls, for [`native_arcs::apply_walls`]: the tool's
/// radius at each depth when the walls follow a tapered tool pass by pass (`by_pass`; no finishing stock applies then), else
/// the wall radius and, with stock left on the walls, that plus the stock.
pub(super) fn wall_dists(
    wall: &WallSettings,
    geo: &ToolGeo,
    rr: f64,
    depth: f64,
    by_pass: bool,
    zs: &[f64],
) -> Vec<f64> {
    if by_pass {
        return zs.iter().map(|&z| geo.r_at(-z)).collect();
    }
    let rm = wall_r(geo, rr, depth);
    let mut v = vec![rm];
    v.extend(wall.finish.as_ref().map(|f| rm + f.leave));
    v
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_jobs(
    wall: &WallSettings,
    kind: OpKind,
    tool: &Tool,
    geo: &ToolGeo,
    ctx: &OpCtx,
    region: &[Path],
    closed: &[Path],
    open: &[Path],
    rr: f64,
    depth: f64,
    fz_limited: bool,
    ku: f64,
    un: &str,
    imp: bool,
    pre: &str,
    notes: &mut Vec<Note>,
    cancel: &Cancel,
) -> Result<(Vec<Job>, Vec<Job>), GenError> {
    let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
    let rm = wall_r(geo, rr, depth);
    if rm < rr - 1e-6 && kind != OpKind::Online {
        notes.push(
            Note::signed(tr_f(
                "{pre}depth is below the ball radius, so the cut is narrower than the tool ({v} {un}).",
                &[("pre", &pre), ("v", &num(fl(rm * 2.0))), ("un", &un)],
            ))
            .code(NoteCode::BallNarrowerThanTool)
            .setting(Setting::Depth)
            .tool(ToolRole::Main, Some(&tool.id))
            .value("width", rm * 2.0, Unit::Mm),
        );
    }
    let mut jobs = mk_jobs_cancel(ctx, region, closed, open, rm, cancel)?;
    let mut fin: Vec<Job> = Vec::new();
    // stock to leave: the depth passes keep `wl` away from the walls, and a finishing pass cuts them to size
    if let Some(wl) = wall.finish.as_ref().map(|f| f.leave) {
        let rough = mk_jobs_cancel(ctx, region, closed, open, rm + wl, cancel)?;
        if rough.is_empty() {
            notes.push(
                Note::signed(tr_f(
                    "{pre}too narrow to leave {v} {un} on the walls: it is cut to size in one go.",
                    &[("pre", &pre), ("v", &num(fl(wl))), ("un", &un)],
                ))
                .code(NoteCode::WallLeaveNoRoom)
                .setting(Setting::WallLeave)
                .value("leave", wl, Unit::Mm),
            );
        } else {
            fin = if kind == OpKind::Pocket {
                super::super::geom::Kernel::of(ctx.kern)
                    .off(region, -rm * S)
                    .into_iter()
                    .map(|p| Job {
                        p,
                        closed: true,
                        role: Role::Finish,
                        iv: None,
                        relief_r: 0.0,
                    })
                    .collect()
            } else {
                std::mem::take(&mut jobs)
            };
            jobs = rough;
            notes.push(
                Note::signed(tr_f("{pre}the walls are cut {v} {un} oversize in the depth passes, then to size in a finishing pass.", &[("pre", &pre), ("v", &num(fl(wl))), ("un", &un)]))
                    .code(NoteCode::WallFinishPass)
                    .setting(Setting::WallLeave)
                    .value("leave", wl, Unit::Mm),
            );
            if fz_limited {
                notes.push(
                    Note::signed(tr_f("{pre}the finishing pass goes down in steps of at most {v} {un}: the tool's cut length.", &[("pre", &pre), ("v", &num(fl(tool.flute))), ("un", &un)]))
                        .code(NoteCode::FinishStepFlute)
                        .setting(Setting::FinishPass)
                        .tool(ToolRole::Main, Some(&tool.id))
                        .value("step", tool.flute, Unit::Mm),
                );
            }
        }
    }
    if ctx.corners.is_some() {
        let wall_jobs = if !fin.is_empty() { &mut fin } else { &mut jobs };
        for j in wall_jobs.iter_mut() {
            if corner_relief::cut_side(j.role).is_some() {
                j.relief_r = rm;
            }
        }
    }
    Ok((jobs, fin))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_by_pass(
    b: &mut PathBuilder,
    ctx: &OpCtx,
    geo: &ToolGeo,
    region: &[Path],
    closed: &[Path],
    open: &[Path],
    zs: &[f64],
    cancel: &Cancel,
) -> Result<(), GenError> {
    for &z in zs {
        let r = geo.r_at(-z);
        // each pass offsets the shapes again for the tool's width at its depth
        let mut jb = mk_jobs_cancel(ctx, region, closed, open, r, cancel)?;
        if ctx.corners.is_some() {
            for j in &mut jb {
                if corner_relief::cut_side(j.role).is_some() {
                    j.relief_r = r;
                }
            }
        }
        let guard: Vec<Path> = jb
            .iter()
            .filter(|j| j.is_guard())
            .map(|j| j.p.clone())
            .collect();
        run_jobs(b, ctx, &mut jb, region, &[z], &guard, cancel)?;
    }
    Ok(())
}

impl Strategy for Profile {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Outside, OpKind::Inside, OpKind::Online]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let (kind, k) = (input.kind, input.k);
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, kind, "", &mut notes)? else {
            return Ok(Prepared::new(notes, ProfilePrep::Empty, 0));
        };
        let (_, ps) = settings(input.resolved()?)?;
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }

        let mut by_pass = false;
        let (mut jobs, mut fin) = if setup.geo.cone && kind != OpKind::Online {
            by_pass = true;
            notes.push(super::cone_walls_note(k, &pre, &setup.geo, &setup.tool));
            (Vec::new(), Vec::new())
        } else {
            prepare_jobs(
                &ps.wall,
                kind,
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

        // start points the user placed on the shapes: each profile ring begins at the one nearest to it
        let starts = start_points(&input.shapes);
        let reach = setup.rr * 1.5 + ps.start_slack + 2.0;
        apply_starts(&mut jobs, &starts, reach, setup.ctx.rev);
        apply_starts(&mut fin, &starts, reach, setup.ctx.rev);

        if !by_pass && jobs.is_empty() {
            let bytes = paths_bytes(&setup.region) + paths_bytes(&setup.closed);
            return Ok(Prepared::new(
                notes,
                ProfilePrep::NoToolpath(Box::new(NoToolpathInfo {
                    kind,
                    tool: setup.tool,
                    region: setup.region,
                    closed: setup.closed,
                })),
                bytes,
            ));
        }

        if setup.tabs_req && !setup.tabs_on {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}tabs skipped: the tab height must be smaller than the cut depth.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::TabsSkipped)
                .setting(Setting::TabHeight)
                .value("height", setup.depth + setup.ctx.ztab, Unit::Mm)
                .value("depth", setup.depth, Unit::Mm),
            );
        }
        if setup.tabs_on {
            if let Some(pts) = &input.manual_tabs {
                assign_manual_tabs(&setup.ctx, &mut jobs, pts, &mut notes, &pre);
                assign_manual_tabs(&setup.ctx, &mut fin, pts, &mut Vec::new(), &pre);
            }
        }

        let bytes = jobs_bytes(&jobs)
            + jobs_bytes(&fin)
            + paths_bytes(&setup.region)
            + paths_bytes(&setup.closed)
            + paths_bytes(&setup.open);
        Ok(Prepared::new(
            notes,
            ProfilePrep::Ready(Box::new(ProfileReady {
                walls: wall_dists(
                    &ps.wall,
                    &setup.geo,
                    setup.rr,
                    setup.depth,
                    by_pass,
                    &setup.zs,
                ),
                kind,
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
            })),
            bytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(pp) = prep.inner.downcast_ref::<ProfilePrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Profile",
            ));
        };
        let k = input.k;
        let ready = match pp {
            ProfilePrep::Empty => return Ok(Planned::empty(from)),
            ProfilePrep::NoToolpath(info) => {
                let pre = format!("Op {}: ", k + 1);
                let mut planned = Planned::empty(from);
                planned.notes.push(
                    no_toolpath_reason(
                        &input.alternatives,
                        k,
                        info.kind,
                        &info.tool,
                        &info.region,
                        &info.closed,
                        input.units.factor(),
                        input.units.name(),
                    )
                    .unwrap_or_else(|| no_toolpath_note(k, &pre, &info.tool)),
                );
                return Ok(planned);
            }
            ProfilePrep::Ready(ready) => ready,
        };
        let op = input.resolved()?;
        let (_, ps) = settings(op)?;
        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, ready.ctx.sz);
        b.op_comment(op_header_comment(
            k,
            ready.kind,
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
        } else {
            let mut jobs = ready.jobs.clone();
            let mut fin = ready.fin.clone();
            let guard: Vec<Path> = jobs
                .iter()
                .filter(|j| j.is_guard())
                .map(|j| j.p.clone())
                .collect();
            tabs_on_size(&mut b, &ready.ctx, &mut jobs, &mut fin);
            run_jobs(
                &mut b,
                &ready.ctx,
                &mut jobs,
                &ready.region,
                &ready.zs,
                &guard,
                cancel,
            )?;
            finish_pass(
                &mut b,
                &ready.ctx,
                &mut fin,
                &ready.region,
                FinishSteps {
                    depths: &ready.fz,
                    own: ps.wall.finish.as_ref().is_some_and(|f| f.step.is_some()),
                    op: k,
                },
                cancel,
            )?;
        }
        b.pause(op.common.pause.as_deref(), k, ready.ctx.sz);
        let (mut path, marks, lead_skipped, helix_skipped) = b.finish();
        corner_slow::apply(&mut path, ready.ctx.dia * 0.75, ready.ctx.slow);
        if ready.kind == OpKind::Online {
            // on the line the tool centre follows the drawing: its arcs are cut as the arcs they are (after the corner
            // slowdown, whose changed feeds end a run)
            crate::toolpath::native_arcs::apply(&mut path, from, &input.shapes, cancel)?;
        } else {
            // a compensated wall of a drawn arc is the concentric arc (CV3c)
            crate::toolpath::native_arcs::apply_walls(
                &mut path.items,
                from,
                &input.shapes,
                &ready.walls,
                ready.ctx.kern,
                cancel,
            )?;
        }
        Ok(Planned {
            path,
            tools: ResolvedTools::main(ready.tool.clone()),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}

/// The common and Profile settings of a resolved Profile operation (its cutting settings are `prepare_cut`'s).
fn settings(op: &ResolvedOp) -> Result<(&CommonCutSettings, &ProfileSettings), GenError> {
    op.profile().ok_or_else(|| {
        GenError::internal(format!(
            "internal: no Profile settings for {}",
            op.common.op_kind
        ))
    })
}
