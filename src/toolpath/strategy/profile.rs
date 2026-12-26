//! Profile (outside, inside, on line) and shared wall-finishing job construction and emission.
use super::super::dressup::{corner_relief, corner_slow, CornerRelief, Role};
use super::super::geom::{component_of, Kernel, S};
use super::super::oppath::{Cancel, GenError, PathBuilder};
use super::super::plan::{
    apply_starts, assign_manual_tabs, mk_jobs_cancel, no_toolpath_reason, start_points,
    tabs_on_size, Job, OpCtx,
};
use super::super::runs::{run_stages, run_with_finish, Finish, Stage};
use super::super::{num, to_fixed, ShapeKind, ToolGeo};
use super::{
    jobs_bytes, no_toolpath_note, op_header_comment, paths_bytes, prepare_cut, OpInput, Planned,
    Prepared, ResolvedTools, Strategy,
};
use crate::clip::{self, BoolKind, Path};
use crate::i18n::{tr_f, tr_nf};
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{CommonCutSettings, ProfileSettings, ResolvedOp, WallSettings};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};
use std::sync::Arc;

pub(in crate::toolpath) struct Profile;

struct ProfileReady {
    kind: OpKind,
    tool: Tool,
    geo: ToolGeo,
    ctx: OpCtx,
    by_pass: bool,
    jobs: Vec<Job>,
    /// How many of `jobs`, the first ones, cut to size themselves.
    sized: usize,
    fin: Vec<Job>,
    /// Every contour of the walls, where `fin` leaves some out: a lead has to know the hole it is in from the part beside it.
    whole: Vec<Path>,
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

/// The parts of an operation that are too narrow for the depth passes to stay `leave` mm off the walls: a slot, a neck or a deep
/// notch only the finishing pass would enter, at its full depth and in solid material. What lies in such a part is cut to size in
/// the depth passes instead.
struct Narrow {
    /// The separate parts of the area the cutter's axis may go in, or, for an outside profile, what it goes round and the holes in that.
    parts: Vec<Path>,
    /// Of each of them, whether it is too narrow somewhere.
    narrow: Vec<bool>,
}

impl Narrow {
    /// `rm`: the cutter's radius at the wall.
    fn find(ctx: &OpCtx, region: &[Path], outside: bool, rm: f64, leave: f64) -> Self {
        let kern = Kernel::of(ctx.kern);
        // the depth passes open what is within `near` of their path: the corners of a wall lie somewhat further off than `leave`,
        // and there the finishing pass takes little more than the stock left for it
        let near = leave + leave.max(ctx.dia / 5.0);
        let (parts, shut) = if outside {
            let sized = kern.off_raw(region, rm * S);
            let far = kern.off_raw(region, (rm + leave) * S);
            let shut = clip::boolean(BoolKind::Difference, &kern.off_raw(&far, -near * S), &sized);
            // each hole by itself, with what stands in it: the way round the outside does not depend on it
            let mut parts = kern.off_raw(&far, 0.05 * S);
            parts.retain(|p| clip::area(p) > 0.0);
            let mut holes = kern.off_raw(&sized, -0.05 * S);
            holes.retain(|p| clip::area(p) < 0.0);
            parts.append(&mut holes);
            (parts, shut)
        } else {
            let axis = kern.off_raw(region, -rm * S);
            let far = kern.off_raw(region, -(rm + leave) * S);
            let shut = clip::boolean(BoolKind::Difference, &axis, &kern.off_raw(&far, near * S));
            (kern.off_raw(&axis, 0.05 * S), shut)
        };
        let shut: Vec<[f64; 2]> = shut
            .iter()
            .filter(|p| clip::area(p).abs() > 0.002 * S * S)
            .filter_map(|p| p.first())
            .map(|q| [q[0] as f64 / S, q[1] as f64 / S])
            .collect();
        let mut narrow = vec![false; parts.len()];
        for c in component_of(&parts, &shut) {
            if let Some(n) = narrow.get_mut(c) {
                *n = true;
            }
        }
        Narrow { parts, narrow }
    }
    fn any(&self) -> bool {
        self.narrow.contains(&true)
    }
    /// Also too narrow: a part one of `jobs` lies in, but none of `rough` (a hole hardly wider than the cutter).
    fn shut(&mut self, jobs: &[Job], rough: &[Job]) {
        let open: std::collections::HashSet<usize> = self.part_of(rough).into_iter().collect();
        for c in self.part_of(jobs) {
            if let Some(n) = self.narrow.get_mut(c).filter(|_| !open.contains(&c)) {
                *n = true;
            }
        }
    }
    /// Whether each of `jobs` lies in a part that is too narrow.
    fn hold(&self, jobs: &[Job]) -> Vec<bool> {
        (self.part_of(jobs).into_iter())
            .map(|c| self.narrow.get(c).copied().unwrap_or(false))
            .collect()
    }
    /// The part each of `jobs` lies in.
    fn part_of(&self, jobs: &[Job]) -> Vec<usize> {
        let at: Vec<[f64; 2]> = jobs
            .iter()
            .map(|j| {
                j.p.first()
                    .map_or([f64::NAN; 2], |q| [q[0] as f64 / S, q[1] as f64 / S])
            })
            .collect();
        component_of(&self.parts, &at)
    }
}

/// What to say about the corners of `region` that go without the relief they were to get from a cutter of radius `r`.
pub(super) fn relief_notes(
    pre: &str,
    region: &[Path],
    cut_inside: bool,
    style: CornerRelief,
    r: f64,
) -> Vec<Note> {
    let sharp = corner_relief::too_sharp(region, cut_inside);
    let tight = corner_relief::no_room(region, cut_inside, style, r);
    let sharp = (sharp > 0).then(|| sharp_corners_note(pre, sharp));
    let tight = (tight > 0).then(|| no_room_note(pre, tight));
    sharp.into_iter().chain(tight).collect()
}

/// The note that `n` corners have no room for a T-bone in their shorter wall and stay round.
fn no_room_note(pre: &str, n: usize) -> Note {
    Note::signed(tr_nf(
        n as u64,
        "⚠ {pre}{n} corner stays round: its shorter wall has no room for a T-bone of this tool. Use a thinner tool, or another corner relief.",
        "⚠ {pre}{n} corners stay round: their shorter wall has no room for a T-bone of this tool. Use a thinner tool, or another corner relief.",
        &[("pre", &pre)],
    ))
    .code(NoteCode::CornerReliefNoRoom)
    .setting(Setting::Corners)
    .value("count", n as f64, Unit::Count)
}

/// The note that `n` corners are too sharp for a corner relief and go without one.
fn sharp_corners_note(pre: &str, n: usize) -> Note {
    Note::signed(tr_nf(
        n as u64,
        "{pre}{n} corner is sharper than {deg}° and gets no corner relief: it would cut far into the walls beside it.",
        "{pre}{n} corners are sharper than {deg}° and get no corner relief: it would cut far into the walls beside them.",
        &[("pre", &pre), ("deg", &num(corner_relief::MIN_ANGLE).as_str())],
    ))
    .code(NoteCode::CornerReliefTooSharp)
    .setting(Setting::Corners)
    .value("count", n as f64, Unit::Count)
}

/// Corner reliefs for the contours along a wall that cut it to size.
pub(super) fn relieve(jobs: &mut [Job], r: f64) {
    relieve_for(jobs, r, 0.0, corner_relief::Finishing::default());
}

/// Corner reliefs for the contours along a wall that leave `leave` mm for the finishing pass `fin`.
fn relieve_for(jobs: &mut [Job], r: f64, leave: f64, fin: corner_relief::Finishing) {
    let fin = Arc::new(fin);
    for j in jobs
        .iter_mut()
        .filter(|j| corner_relief::cut_side(j.role).is_some())
    {
        j.relief = Some(corner_relief::Relief {
            r,
            leave,
            fin: fin.clone(),
            only: None,
        });
    }
}

/// The closed contours along a wall of `jobs`.
fn walls_of(jobs: &[Job]) -> Vec<&Path> {
    jobs.iter()
        .filter(|j| j.closed && corner_relief::cut_side(j.role).is_some())
        .map(|j| &j.p)
        .collect()
}

/// The jobs that do not lie in a narrow part (`narrow`: a flag for each).
fn wide(jobs: Vec<Job>, narrow: &[bool]) -> Vec<Job> {
    jobs.into_iter()
        .zip(narrow)
        .filter(|(_, n)| !**n)
        .map(|(j, _)| j)
        .collect()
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

/// The contours and rings of a Profile or Pocket ([`prepare_jobs`]).
#[derive(Default)]
pub(super) struct WallJobs {
    pub(super) jobs: Vec<Job>,
    /// How many of `jobs`, the first ones, cut to size themselves.
    sized: usize,
    /// The finishing pass of the walls.
    pub(super) fin: Vec<Job>,
    /// Every contour of the walls, where `fin` leaves some out; else empty.
    whole: Vec<Path>,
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
) -> Result<WallJobs, GenError> {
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
    if let (Some(style), true) = (ctx.corners, kind != OpKind::Online) {
        notes.extend(relief_notes(
            pre,
            region,
            kind != OpKind::Outside,
            style,
            rm,
        ));
    }
    let mut jobs = mk_jobs_cancel(ctx, region, closed, open, rm, cancel)?;
    let mut fin: Vec<Job> = Vec::new();
    let mut sized = jobs.len();
    let mut whole = Vec::new();
    // stock to leave: the depth passes keep `wl` away from the walls, and a finishing pass cuts them to size
    if let Some(wl) = wall.finish.as_ref().map(|f| f.leave) {
        let mut rough = mk_jobs_cancel(ctx, region, closed, open, rm + wl, cancel)?;
        let mut walls = if kind == OpKind::Pocket {
            Kernel::of(ctx.kern)
                .off(region, -rm * S)
                .into_iter()
                .map(|p| Job {
                    p,
                    closed: true,
                    role: Role::Finish,
                    iv: None,
                    relief: None,
                })
                .collect()
        } else {
            jobs.clone()
        };
        let mut narrow = Narrow::find(ctx, region, kind == OpKind::Outside, rm, wl);
        cancel.check()?;
        narrow.shut(&jobs, &rough);
        if rough.is_empty() || narrow.any() {
            notes.push(
                Note::signed(tr_f(
                    "{pre}where there is no room to leave {v} {un} on the walls, the shape is cut to size in one go.",
                    &[("pre", &pre), ("v", &num(fl(wl))), ("un", &un)],
                ))
                .code(NoteCode::WallLeaveNoRoom)
                .setting(Setting::WallLeave)
                .value("leave", wl, Unit::Mm),
            );
        }
        if narrow.any() {
            let (s, r, w) = (narrow.hold(&jobs), narrow.hold(&rough), narrow.hold(&walls));
            rough = wide(rough, &r);
            whole = walls.iter().map(|j| j.p.clone()).collect();
            walls = wide(walls, &w);
            if !rough.is_empty() {
                let mut flags = s.into_iter();
                jobs.retain(|_| flags.next().unwrap_or(false));
            }
        } else if !rough.is_empty() {
            jobs.clear();
        }
        // `jobs` are now the contours the depth passes cut to size, `rough` those that leave the stock for `walls`
        if ctx.corners.is_some() {
            relieve(&mut jobs, rm);
        }
        if !rough.is_empty() {
            fin = walls;
            sized = jobs.len();
            jobs.append(&mut rough);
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
        if fin.is_empty() {
            relieve(&mut jobs, rm);
        } else {
            // the depth passes open the reliefs too, less the stock they leave: the finishing pass would cut them at full depth
            let leave = wall.finish.as_ref().map_or(0.0, |f| f.leave);
            let (narrow, rough) = jobs.split_at(sized);
            let finishing =
                corner_relief::Finishing::new(&walls_of(&fin), &walls_of(rough), &walls_of(narrow));
            relieve_for(&mut jobs[sized..], rm, leave, finishing);
            relieve(&mut fin, rm);
        }
    }
    Ok(WallJobs {
        jobs,
        sized,
        fin,
        whole,
    })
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
    let mut stages = Vec::with_capacity(zs.len());
    for z in zs {
        let r = geo.r_at(-z);
        // each pass offsets the shapes again for the tool's width at its depth
        let mut jb = mk_jobs_cancel(ctx, region, closed, open, r, cancel)?;
        if ctx.corners.is_some() {
            relieve(&mut jb, r);
        }
        stages.push(Stage::new(jb, std::slice::from_ref(z), region, r));
    }
    run_stages(b, ctx, stages, cancel)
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
        let WallJobs {
            mut jobs,
            sized,
            mut fin,
            whole,
        } = if setup.geo.cone && kind != OpKind::Online {
            by_pass = true;
            notes.push(super::cone_walls_note(k, &pre, &setup.geo, &setup.tool));
            WallJobs::default()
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
        apply_starts(&mut jobs, &starts, reach);
        apply_starts(&mut fin, &starts, reach);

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

        // open lines are cut without tabs
        if setup.tabs_req && !setup.tabs_on && !setup.closed.is_empty() {
            let height = setup.depth + setup.ctx.ztab;
            let r = match setup.geo.shape {
                ShapeKind::Flat | ShapeKind::Bull => setup.geo.r,
                _ => setup.geo.r_at(setup.depth),
            };
            let loose = || crate::checks::cuts_loose(kind, &setup.region, &setup.closed, r);
            let args: [(&str, &dyn std::fmt::Display); 1] = [("pre", &pre)];
            let text = match (setup.through && loose(), height > 0.0) {
                (true, true) => tr_f("⚠ {pre}the holding tabs are left out, because they are as high as the cut is deep, or higher. Make them lower.", &args),
                (true, false) => tr_f("⚠ {pre}the holding tabs are left out, because they have no height. Make them higher.", &args),
                (false, _) if setup.through => tr_f("{pre}the holding tabs are left out: nothing that needs them comes loose.", &args),
                (false, true) => tr_f("{pre}the holding tabs are left out: the cut is not deep enough for them, and does not go through the stock.", &args),
                (false, false) => tr_f("{pre}the holding tabs are left out, because they have no height.", &args),
            };
            notes.push(
                Note::of_op(k, text)
                    .code(NoteCode::TabsSkipped)
                    .setting(Setting::TabHeight)
                    .value("height", height, Unit::Mm)
                    .value("depth", setup.depth, Unit::Mm),
            );
        }
        if setup.tabs_on {
            if let Some(pts) = &input.manual_tabs {
                let leave = ps.wall.finish.as_ref().map_or(0.0, |f| f.leave);
                let off = |i: usize| if i < sized { 0.0 } else { leave };
                assign_manual_tabs(&setup.ctx, &mut jobs, off, pts, &mut notes, &pre);
                assign_manual_tabs(&setup.ctx, &mut fin, |_| 0.0, pts, &mut Vec::new(), &pre);
            }
        }

        let bytes = jobs_bytes(&jobs)
            + jobs_bytes(&fin)
            + paths_bytes(&whole)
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
                sized,
                fin,
                whole,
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
                    .unwrap_or_else(|| no_toolpath_note(k, &pre, &info.tool, input.units)),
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
            tabs_on_size(
                &mut b,
                &ready.ctx,
                &ready.region,
                &mut jobs,
                ready.sized,
                &mut fin,
            );
            let finish = ps.wall.finish.as_ref();
            run_with_finish(
                &mut b,
                &ready.ctx,
                jobs,
                &ready.zs,
                &ready.region,
                Finish {
                    jobs: fin,
                    whole: &ready.whole,
                    leave: finish.map_or(0.0, |f| f.leave),
                    depths: &ready.fz,
                    own: finish.is_some_and(|f| f.step.is_some()),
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
