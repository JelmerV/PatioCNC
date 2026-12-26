//! Inlay pocket and inlay plug operations: a V-bit cuts the same sloped wall on both, so the plug wedges on its walls with
//! room under it; a flat end mill clears the pocket's floor, the plug's holes and cuts the plug out. The geometry is worked
//! out in docs/engineering/inlay-fit.md.
mod axis;
mod passes;

use super::super::geom::{component_of, dist2, group_by_component};
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::order::{visit_order, Place};
use super::super::plan::{mk_jobs_cancel, reversed, Job, OpCtx, PlanTool};
use super::super::runs::run_jobs;
use super::super::{num, to_fixed, ToolGeo};
use super::vcarve::remaining_floor;
use super::{
    custom_feeds_note, jobs_bytes, prepare_cut, second_tool_passes, OpInput, Planned, Prepared,
    ResolvedTools, Strategy,
};
use crate::clip::Path;
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};
use passes::{Cone, From, Kind, Pass, Refused};

/// The highest ridge the V-bit leaves between its rings on a pocket's floor (mm): that high where the floor narrows to a
/// point or the rings close, half of it where they run side by side. The room under the plug has to hold it.
pub(crate) const FLOOR_RIDGE: f64 = 0.2;
/// How far a plug's slope goes on above the pocket's surface (mm of height): what a pocket cut a little too wide, or a plug
/// a little too small, may sink before the walls stop meeting. It is sanded off with the back of the plug.
const ABOVE: f64 = 1.0;
/// The V-bit's rings over a floor are never closer than this (mm): a bit of 10 degrees still keeps to [`FLOOR_RIDGE`].
const LEAST_STEP: f64 = 0.02;
/// The least of a plug that must go into the pocket (mm).
const LEAST_PLUG: f64 = 0.2;
/// A plug the tools cannot seat closer than this is said so: the gap at the surface and how far it stays up (mm).
pub(crate) const GAP_TARGET: f64 = 0.05;
pub(crate) const PROUD_TARGET: f64 = 0.1;

pub(in crate::toolpath) struct Inlay;

/// One job of the flat end mill, with what the program says before it.
struct Flat {
    what: &'static str,
    ctx: OpCtx,
    zs: Vec<f64>,
    jobs: Vec<Job>,
}

struct InlayReady {
    female: bool,
    vtool: Tool,
    ftool: Tool,
    passes: Vec<Pass>,
    /// The passes of each shape (indices into `passes`): walls, then floor, then creases.
    groups: Vec<Vec<usize>>,
    /// The outline round each shape, for the order they are visited in.
    outlines: Vec<Path>,
    /// Whether a ring is cut backwards: along a wall, and over the floor.
    ring_rev: [bool; 2],
    z0: f64,
    sz: f64,
    hop: f64,
    flats: Vec<Flat>,
}

enum InlayPrep {
    Empty,
    Ready(Box<InlayReady>),
}

/// The passes of one shape in the order to cut them, from where the tool is (`at`, left where it ends): walls, then floor,
/// then creases, as they come, and of each kind the nearest line next. A line is cut to its full depth before the next one,
/// so its passes stay together ([`From`]).
fn in_reach<'a>(
    shape: &[&'a Pass],
    at: &mut [f64; 2],
    cancel: &Cancel,
) -> Result<Vec<&'a Pass>, GenError> {
    let end = |p: Option<&[f64; 3]>| p.map_or([0.0; 2], |q| [q[0], q[1]]);
    let mut out = Vec::with_capacity(shape.len());
    for kind in shape.chunk_by(|a, b| a.kind == b.kind) {
        let mut lines: Vec<&[&Pass]> = kind.chunk_by(|_, b| b.from != From::Anywhere).collect();
        while !lines.is_empty() {
            cancel.check()?;
            let mut next = (f64::MAX, 0);
            for (i, line) in lines.iter().enumerate() {
                let far = dist2(end(line[0].pts.first()), *at);
                if far < next.0 {
                    next = (far, i);
                }
            }
            let line = lines.remove(next.1);
            *at = end(line[line.len() - 1].pts.last());
            out.extend_from_slice(line);
        }
    }
    Ok(out)
}

/// A rapid down stops this far above the wood (mm).
const NEAR: f64 = 0.5;

/// Cut the V-bit's passes, each at its own depths. A pass that starts where the tool is goes straight down from there, one
/// beside it ([`From::Across`]) is reached at its depth, and any other over the surface, at rapid down to just above the wood. A move that goes down is slowed so that it drops no faster than the plunge rate.
#[allow(clippy::too_many_arguments)] // the heights and feeds of one V-bit
fn emit(
    b: &mut PathBuilder,
    passes: &[&Pass],
    rev: [bool; 2],
    z0: f64,
    sz: f64,
    hop: f64,
    plunge: f64,
    feed: f64,
) {
    for (idx, pass) in passes.iter().enumerate() {
        let mut pts = pass.pts.clone();
        if pass.ring && rev[usize::from(pass.kind == Kind::Floor)] {
            pts.reverse();
        }
        let Some(&a) = pts.first() else { continue };
        b.pn = (idx + 1) as u32;
        let here = (b.cur[0] - a[0]).hypot(b.cur[1] - a[1]) < 1e-6 && b.cur[2] <= z0 + 1e-9;
        if !here && pass.from == From::Across {
            b.feed(Some(a[0]), Some(a[1]), None, feed, MoveKind::Cut);
        } else if !here {
            b.rapid(
                None,
                None,
                Some(if idx > 0 { z0 + hop } else { sz }),
                MoveKind::Retract,
            );
            b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
            let cut = if let From::Over(depth) = pass.from {
                depth
            } else {
                0.0
            };
            let near = z0 + NEAR - cut;
            if near < b.cur[2] - 1e-9 {
                b.rapid(None, None, Some(near), MoveKind::Approach);
            }
        }
        if (b.cur[2] - (z0 - a[2])).abs() > 1e-9 {
            b.feed(None, None, Some(z0 - a[2]), plunge, MoveKind::Plunge);
        }
        let mut at = a;
        for q in pts.into_iter().skip(1) {
            let len = (q[0] - at[0]).hypot(q[1] - at[1]);
            let drop = q[2] - at[2];
            if len < 1e-9 && drop.abs() < 1e-9 {
                continue;
            }
            // (the program's numbers are rounded to a thousandth: a short move may come out that much steeper)
            let f = if drop > 1e-9 {
                feed.min((plunge * (len.hypot(drop) - 0.0015) / (drop + 0.001)).max(plunge))
            } else {
                feed
            };
            b.feed(Some(q[0]), Some(q[1]), Some(z0 - q[2]), f, MoveKind::Cut);
            at = q;
        }
    }
    b.rapid(None, None, Some(sz), MoveKind::Retract);
}

impl Strategy for Inlay {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Inlay, OpKind::Plug]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let (k, kind) = (input.k, input.kind);
        let female = kind == OpKind::Inlay;
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, kind, "V-bit", &mut notes)? else {
            return Ok(Prepared::new(notes, InlayPrep::Empty, 0));
        };
        let (cut, inlay) = input.resolved()?.inlay().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no inlay settings", k + 1))
        })?;
        let tool = &setup.tool;
        let geo = &setup.geo;
        // native shapes are read again finer, as a V-carve reads them (CV3d): the pocket and the plug follow the drawn curves
        let native = super::vcarve::native_region(&input.shapes, cancel)?;
        let region = native.as_ref().map_or(&setup.region, |(r, _)| r);
        // the end mill's paths are offset at the kernel share of the job accuracy, as a native Profile or Pocket is (CV3c)
        let kern = native.as_ref().and(setup.ctx.kern);
        let (depth, z0, sz) = (setup.depth, setup.z0, setup.sz);

        if !geo.cone {
            return Err(Note::error(NoteCode::InlayNeedsVbit, tr_f("Operation {n}: an inlay needs a V-bit, engraving or tapered tool; choose one in Manage…", &[("n", &(k + 1))]))
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&tool.id))
                .into());
        }
        let Some(mill) = inlay.mill.as_ref() else {
            return Err(Note::error(NoteCode::InlayNoFlatMill, tr_f("Operation {n}: choose the flat end mill that clears the pocket and cuts the plug out", &[("n", &(k + 1))]))
                .setting(Setting::Tool2)
                .tool(ToolRole::Second, None)
                .into());
        };
        // the operation's own feeds do not change the tool's shape: checked on the resolved tool, as on the library's
        if ToolGeo::new(&mill.tool).cone {
            return Err(Note::error(
                NoteCode::InlayMillNotFlat,
                tr_f(
                    "Operation {n}: the clearing tool of an inlay must be a flat end mill",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool2)
            .tool(ToolRole::Second, Some(&mill.tool.id))
            .into());
        }
        // this operation's own values for the flat end mill (the V-bit's are `custom`)
        custom_feeds_note(
            &mill.held,
            &mut notes,
            k,
            "flat end mill",
            Some(&mill.tool.id),
        );
        let ft = mill.tool.clone();
        if !(ft.dia > 0.0 && ft.pd > 0.0 && ft.so > 0.0 && ft.feed > 0.0 && ft.plunge > 0.0) {
            return Err(Note::error(
                NoteCode::ToolValues,
                tr_f(
                    "Operation {n}: check the clearing tool's values",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool2)
            .tool(ToolRole::Second, Some(&ft.id))
            .into());
        }
        if super::no_area(&setup.closed, region) {
            notes.push(super::no_area_note(k, &pre));
            return Ok(Prepared::new(notes, InlayPrep::Empty, 0));
        }
        if region.is_empty() {
            notes.push(
                Note::of_op(k, tr_f("⚠ {pre}nothing is cut, because an inlay needs closed shapes. Close the lines.", &[("pre", &pre)]))
                    .code(NoteCode::InlayNoClosedShapes)
                    .setting(Setting::Shapes),
            );
            return Ok(Prepared::new(notes, InlayPrep::Empty, 0));
        }
        let cone = Cone::of(geo);
        let tn = geo.tn;
        let pdepth = depth.min(geo.z_full);
        if depth > geo.z_full + 1e-6 {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}the cut is {v} {un} deep, not {v2} {un}: the V-bit is not wide enough for more. Choose a wider one, or make the inlay shallower.",
                        &[("pre", &pre), ("v", &num(fl(pdepth))), ("v2", &num(fl(depth))), ("un", &un)],
                    ),
                )
                .code(NoteCode::InlayDepthLimited)
                .setting(Setting::Depth)
                .tool(ToolRole::Main, Some(&tool.id))
                .value("depth", pdepth, Unit::Mm),
            );
        }
        let rf = ft.dia / 2.0;
        let hop = inlay.hop;
        let fpd = mill.pass;
        let mkzs = |d: f64| -> Result<Vec<f64>, GenError> {
            let n = second_tool_passes(k, input.units, &ft, Setting::PassDepth, fpd, d)?;
            Ok((0..n).map(|i| -(d / n as f64) * (i as f64 + 1.0)).collect())
        };
        let fctx = |kind: OpKind, zs: Vec<f64>, rev: bool| OpCtx {
            tool: PlanTool {
                op: k,
                role: ToolRole::Second,
                id: ft.id.clone(),
                setting: Setting::Tool2,
            },
            kind,
            dia: ft.dia,
            so: ft.so,
            plunge: ft.plunge,
            feed: ft.feed,
            ramp: cut.ramp,
            rev,
            helix: None,
            adapt: false,
            z0,
            sz,
            zs,
            tabs_on: false,
            ztab: 0.0,
            tab_w: 0.0,
            tab_n: 0.0,
            lead: 0.0,
            slow: 0.0,
            troch: None,
            corners: None,
            kern,
        };
        // along a wall the wood is outside the ring in a pocket and inside it round a plug; a ring over the floor takes what
        // is inside it
        let ring_rev = [reversed(cut.dir, !female), reversed(cut.dir, true)];
        // the V-bit's own depth per pass (the operation's pass depth is the end mill's)
        let vpass = inlay.vbit_pass;
        // what a rounded tip leaves in a crease holds the plug `up`, near `at`: said when it is more than the targets
        let tip_note = |up: f64, at: [f64; 2]| -> Option<Note> {
            let gap = up * tn;
            if gap <= GAP_TARGET && up <= PROUD_TARGET {
                return None;
            }
            let most = cone.tip * (GAP_TARGET / gap).min(PROUD_TARGET / up);
            Some(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}the round tip of the V-bit leaves the plug {up} {un} high near {x}, {y} {un}, with a gap of {gap} {un}. A tip radius of {most} {un} or less closes it.",
                        &[
                            ("pre", &pre),
                            ("x", &num(fl(at[0]))),
                            ("y", &num(fl(at[1]))),
                            ("up", &num(fl(up))),
                            ("gap", &num(fl(gap))),
                            ("most", &num(fl(most))),
                            ("un", &un),
                        ],
                    ),
                )
                .code(NoteCode::InlayTipRadius)
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&tool.id))
                .at([at[0], at[1], z0])
                .value("proud", up, Unit::Mm)
                .value("gap", gap, Unit::Mm)
                .value("tip", most, Unit::Mm),
            )
        };
        let refused = |why: Refused| -> GenError {
            let text = match why {
                Refused::Axis => tr_f(
                    "Operation {n}: the corners of these shapes could not be worked out for the V-bit; simplify the outline (Modify > Clean up drawing) and try again",
                    &[("n", &(k + 1))],
                ),
                Refused::Rings => tr_f(
                    "Operation {n}: the V-bit would need too many passes to clear what the flat end mill cannot reach; choose a thinner end mill",
                    &[("n", &(k + 1))],
                ),
            };
            Note::error(NoteCode::InlayShapeRefused, text)
                .setting(Setting::Shapes)
                .into()
        };

        let mut flats: Vec<Flat> = Vec::new();
        let (passes, group_region) = if female {
            // the end mill clears the floor up to where the wall begins; the V-bit takes what it leaves
            let floor = passes::grow(region, -pdepth * tn);
            let zsf = mkzs(pdepth)?;
            let c = fctx(OpKind::Pocket, zsf.clone(), reversed(cut.dir, false));
            let jobs = mk_jobs_cancel(&c, &floor, &[], &[], rf, cancel)?;
            let left = remaining_floor(&floor, &jobs, rf, cancel)?;
            if jobs.is_empty() && !floor.is_empty() {
                notes.push(
                    Note::of_op(k, tr_f("⚠ {pre}the pocket is too narrow for the flat end mill: the V-bit clears it, which takes longer. Choose a thinner end mill.", &[("pre", &pre)]))
                        .code(NoteCode::InlayFloorTooNarrow)
                        .setting(Setting::Tool2)
                        .tool(ToolRole::Second, Some(&ft.id))
                        .value("diameter", ft.dia, Unit::Mm),
                );
            }
            // rings no further apart than leaves the ridge, nor than lets a ring's flank take more than a pass (a rounded
            // tip is wider at the ridge's height than its flank's slope says)
            let step = geo
                .r_at(FLOOR_RIDGE.min(vpass))
                .min(vpass * tn)
                .max(LEAST_STEP);
            let job = passes::Job {
                cone,
                pass: vpass,
                step,
                cancel,
            };
            let (passes, flattest) = match passes::pocket(&job, region, pdepth, &left)? {
                Ok(v) => v,
                Err(why) => return Err(refused(why)),
            };
            // a rounded tip cannot cut a crease to its bottom: the plug's sharp edge rides on what is left
            if let Some((slope, at)) = flattest.filter(|_| cone.tip > 1e-9) {
                notes.extend(tip_note(cone.held_up(slope), at));
            }
            if !jobs.is_empty() {
                flats.push(Flat {
                    what: "clear the floor",
                    ctx: c,
                    zs: zsf,
                    jobs,
                });
            }
            (passes, passes::grow(region, 0.01))
        } else {
            let room = inlay.plug.as_ref().map_or(0.0, |p| p.fit);
            let through = inlay.plug.as_ref().map_or(0.0, |p| p.through);
            // how deep under the top of the blank the plug is as large as the drawing: what goes into the pocket
            let start = pdepth - room;
            if start < LEAST_PLUG {
                return Err(Note::error(
                    NoteCode::InlayRoom,
                    tr_f(
                        "Operation {n}: the room under the plug ({room} {un}) leaves no plug at a depth of {v} {un}; make the room smaller or the inlay deeper",
                        &[("n", &(k + 1)), ("room", &num(fl(room))), ("v", &num(fl(pdepth))), ("un", &un)],
                    ),
                )
                .setting(Setting::Fit)
                .value("room", room, Unit::Mm)
                .value("depth", pdepth, Unit::Mm)
                .into());
            }
            if room < FLOOR_RIDGE - 1e-9 {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "⚠ {pre}the room under the plug ({room} {un}) is less than the ridges on the pocket's floor: the plug can stay {up} {un} high. Give it {v} {un} or more.",
                            &[
                                ("pre", &pre),
                                ("room", &num(fl(room))),
                                ("up", &num(fl(FLOOR_RIDGE - room))),
                                ("v", &num(fl(FLOOR_RIDGE))),
                                ("un", &un),
                            ],
                        ),
                    )
                    .code(NoteCode::InlayRoom)
                    .setting(Setting::Fit)
                    .value("room", room, Unit::Mm)
                    .value("proud", FLOOR_RIDGE - room, Unit::Mm)
                    .value("gap", (FLOOR_RIDGE - room) * tn, Unit::Mm),
                );
            }
            // a rounded tip leaves a fillet at the foot of the pocket's wall, which the plug's top edge must stay clear of
            if cone.round > room + 1e-9 {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "⚠ {pre}the round tip of the V-bit fills the foot of the pocket's wall, so the plug stays {up} {un} high. Give it {v} {un} of room or more.",
                            &[
                                ("pre", &pre),
                                ("v", &num(fl(cone.round))),
                                ("up", &num(fl(cone.round - room))),
                                ("un", &un),
                            ],
                        ),
                    )
                    .code(NoteCode::InlayTipRadius)
                    .setting(Setting::Fit)
                    .tool(ToolRole::Main, Some(&tool.id))
                    .value("room", cone.round, Unit::Mm)
                    .value("proud", cone.round - room, Unit::Mm)
                    .value("gap", (cone.round - room) * tn, Unit::Mm),
                );
            }
            // the slope goes on above the pocket's surface, as far as the bit is wide enough for
            let above = ABOVE
                .max(cone.under + cone.round + 0.3)
                .min(geo.z_full - start + cone.under);
            let deep = start + above - cone.under;
            if crate::checks::into_table(deep, through) {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "⚠ {pre}the V-bit cuts {v} {un} deep in a blank of {t} {un}, into the table. Use a thicker blank or a shallower inlay.",
                            &[("pre", &pre), ("v", &num(fl(deep))), ("t", &num(fl(through))), ("un", &un)],
                        ),
                    )
                    .code(NoteCode::InlayPlugTooTall)
                    .setting(Setting::Depth)
                    .value("depth", deep, Unit::Mm)
                    .value("thickness", through, Unit::Mm),
                );
            }
            let shape = passes::plug_shape(region, &cone, above, rf);
            // the holes of the plug, and what is between its parts: cleared to the foot of the wall, so nothing comes loose
            let zsw = mkzs(deep)?;
            let cw = fctx(OpKind::Pocket, zsw.clone(), reversed(cut.dir, false));
            let holes = mk_jobs_cancel(&cw, &shape.waste, &[], &[], rf, cancel)?;
            let left = remaining_floor(&shape.waste, &holes, rf, cancel)?;
            let ridge = ((above - cone.under) / 2.0).max(0.05).min(vpass);
            let job = passes::Job {
                cone,
                pass: vpass,
                step: geo.r_at(ridge).min(vpass * tn).max(LEAST_STEP),
                cancel,
            };
            let (passes, worst) = match passes::plug(&job, region, &shape, start, above, &left)? {
                Ok(v) => v,
                Err(why) => return Err(refused(why)),
            };
            // a rounded tip leaves wood between the plug's own walls, which sits on the pocket's sharp top there
            if let Some((up, at)) = worst {
                notes.extend(tip_note(up, at));
            }
            if !holes.is_empty() {
                flats.push(Flat {
                    what: "clear the holes",
                    ctx: cw,
                    zs: zsw,
                    jobs: holes,
                });
            }
            let zso = mkzs(through)?;
            let c = fctx(OpKind::Outside, zso.clone(), reversed(cut.dir, true));
            let jobs = mk_jobs_cancel(&c, &shape.outer, &[], &[], rf, cancel)?;
            if jobs.is_empty() {
                notes.push(
                    Note::of_op(k, tr_f("⚠ {pre}the plug is not cut out: the end mill finds no way round it. Choose a thinner end mill, or make the shape bigger.", &[("pre", &pre)]))
                        .code(NoteCode::InlayNothingToCutOut)
                        .setting(Setting::Tool2)
                        .tool(ToolRole::Second, Some(&ft.id)),
                );
            } else {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the plug comes loose when it is cut out: hold it down, for example with double-sided tape. Glue it in upside down, tap it home until its walls bind, and plane or sand its back flush when the glue is dry.", &[("pre", &pre)]))
                        .code(NoteCode::InlayPlugCutFree)
                        .setting(Setting::Piece)
                        .tool(ToolRole::Second, Some(&ft.id)),
                );
                flats.push(Flat {
                    what: "cut out through the stock",
                    ctx: c,
                    zs: zso,
                    jobs,
                });
            }
            // the waste in a bay of the plug belongs to it: its rings follow each other, the levelled one first
            (passes, passes::grow(&shape.body, 0.1))
        };
        // every pass is cut in steps of the V-bit's own pass depth; refuse a depth that needs more steps than a program may hold
        let deepest = passes
            .iter()
            .flat_map(|p| &p.pts)
            .map(|q| q[2])
            .fold(0.0, f64::max);
        second_tool_passes(k, input.units, tool, Setting::VbitPass, vpass, deepest)?;
        if passes.is_empty() {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}the V-bit cuts nothing: the shapes are too thin for this depth. Make the inlay shallower.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::InlayNoVbitPath)
                .setting(Setting::Depth)
                .value("depth", pdepth, Unit::Mm),
            );
        }

        // which shape each pass belongs to; walls first, then the floor, then the creases
        let starts: Vec<[f64; 2]> = passes.iter().map(|p| [p.pts[0][0], p.pts[0][1]]).collect();
        let shape_of = component_of(&group_region, &starts);
        let mut groups = group_by_component(&shape_of);
        let outlines = groups
            .iter()
            .map(|g| {
                group_region
                    .get(shape_of[g[0]])
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        for g in &mut groups {
            g.sort_by_key(|&i| passes[i].kind);
        }
        let bytes = passes.iter().map(Pass::bytes).sum::<usize>()
            + flats.iter().map(|f| jobs_bytes(&f.jobs)).sum::<usize>();
        Ok(Prepared::new(
            notes,
            InlayPrep::Ready(Box::new(InlayReady {
                female,
                vtool: setup.tool,
                ftool: ft,
                passes,
                groups,
                outlines,
                ring_rev,
                z0,
                sz,
                hop,
                flats,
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
        let Some(ip) = prep.inner.downcast_ref::<InlayPrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Inlay",
            ));
        };
        let InlayPrep::Ready(ready) = ip else {
            return Ok(Planned::empty(from));
        };
        let k = input.k;
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
        let label = if ready.female {
            "inlay pocket"
        } else {
            "inlay plug"
        };
        let fdia = num(fl(ready.ftool.dia));
        let vtxt = format!(
            "{} deg V-bit {} {}",
            num(if ready.vtool.angle != 0.0 {
                ready.vtool.angle
            } else {
                60.0
            }),
            num(fl(ready.vtool.dia)),
            un
        );
        let ftxt = format!("flat {} {}", fdia, un);

        let mut b = PathBuilder::new(k, from);
        let mill = |b: &mut PathBuilder| -> Result<(), GenError> {
            for (i, flat) in ready.flats.iter().enumerate() {
                if i == 0 {
                    b.tool(ToolRole::Second, ready.sz);
                }
                b.op_comment(format!(
                    "Operation {}: {}, {}, {}",
                    k + 1,
                    label,
                    flat.what,
                    ftxt
                ));
                run_jobs(b, &flat.ctx, flat.jobs.clone(), &[], &flat.zs, cancel)?;
            }
            Ok(())
        };
        let vbit = |b: &mut PathBuilder, what: &str| -> Result<(), GenError> {
            if ready.passes.is_empty() {
                return Ok(());
            }
            b.tool(ToolRole::Main, ready.sz);
            b.op_comment(format!(
                "Operation {}: {}, {}, {}",
                k + 1,
                label,
                what,
                vtxt
            ));
            // the passes of one shape after each other, the shapes in the order of the end mill's pockets
            let places: Vec<Place> = ready
                .groups
                .iter()
                .zip(&ready.outlines)
                .map(|(g, outline)| {
                    let p = ready.passes[g[0]].pts[0];
                    Place::contour(outline, true, [p[0], p[1]])
                })
                .collect();
            let mut at = [b.cur[0], b.cur[1]];
            let mut route: Vec<&Pass> = Vec::with_capacity(ready.passes.len());
            for g in visit_order(&places, at, cancel)? {
                let shape: Vec<&Pass> = ready.groups[g].iter().map(|&i| &ready.passes[i]).collect();
                route.extend(in_reach(&shape, &mut at, cancel)?);
            }
            emit(
                b,
                &route,
                ready.ring_rev,
                ready.z0,
                ready.sz,
                ready.hop,
                ready.vtool.plunge,
                ready.vtool.feed,
            );
            Ok(())
        };
        if ready.female {
            // the end mill clears the floor, then the V-bit cuts the walls, the corners and what the end mill left
            mill(&mut b)?;
            vbit(&mut b, "sloped walls")?;
        } else {
            // the V-bit cuts the sloped sides, then the end mill clears the holes and cuts the plug out
            vbit(&mut b, "sloped sides")?;
            mill(&mut b)?;
        }
        b.pause(input.resolved()?.common.pause.as_deref(), k, ready.sz);
        let (path, marks, lead_skipped, helix_skipped) = b.finish();
        Ok(Planned {
            path,
            tools: ResolvedTools::main(ready.vtool.clone()).with(
                ToolRole::Second,
                ready.ftool.clone(),
                None,
            ),
            notes: vec![],
            marks,
            lead_skipped,
            helix_skipped,
            produced: true,
        })
    }
}
