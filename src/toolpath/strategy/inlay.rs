//! Inlay pocket and inlay plug operations: V-bit sloped walls paired with a flat end mill clearing / cutout pass.
use super::super::geom::{component_of, group_by_component, path_f, Kernel, S};
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::order::{visit_order, Place};
use super::super::plan::{mk_jobs_cancel, reversed, Job, OpCtx, PlanTool};
use super::super::runs::run_jobs;
use super::super::{num, to_fixed, ToolGeo};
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

pub(in crate::toolpath) struct Inlay;

struct InlayReady {
    female: bool,
    vtool: Tool,
    ftool: Tool,
    rings: Vec<(Path, f64)>,
    /// The rings of each shape (indices into `rings`), in the order they were made.
    ring_groups: Vec<Vec<usize>>,
    ring_rev: bool,
    z0: f64,
    sz: f64,
    hop: f64,
    flat_ctx: OpCtx,
    flat_zs: Vec<f64>,
    flat_jobs: Vec<Job>,
}

enum InlayPrep {
    Empty,
    Ready(Box<InlayReady>),
}

/// Trace closed rings with a V-bit, each at its own depth (the tip's Z).
#[allow(clippy::too_many_arguments)] // Ring emitter taking depth and feed parameters for V-bit inlay
fn emit_rings(
    b: &mut PathBuilder,
    rings: &[&(Path, f64)],
    rev: bool,
    z0: f64,
    sz: f64,
    hop: f64,
    plunge: f64,
    feed: f64,
) {
    for (idx, (p, z)) in rings.iter().enumerate() {
        let pts = path_f(p, rev, true);
        let a = pts[0];
        b.pn = (idx + 1) as u32;
        b.rapid(
            None,
            None,
            Some(if idx > 0 { z0 + hop } else { sz }),
            MoveKind::Retract,
        );
        b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
        b.feed(None, None, Some(z0 + z), plunge, MoveKind::Plunge);
        for q in pts {
            b.feed(Some(q[0]), Some(q[1]), Some(z0 + z), feed, MoveKind::Cut);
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
        // and offset at the kernel share of the job accuracy, as a native Profile or Pocket is (CV3c); legacy shapes as always
        let kern = native.as_ref().and(setup.ctx.kern);
        let kk = Kernel::of(kern);
        let (depth, z0, sz) = (setup.depth, setup.z0, setup.sz);
        let (dia, so) = (tool.dia, tool.so);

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
        if region.is_empty() {
            notes.push(
                Note::of_op(k, tr_f("{pre}no closed shapes to cut.", &[("pre", &pre)]))
                    .code(NoteCode::InlayNoClosedShapes)
                    .setting(Setting::Shapes),
            );
            return Ok(Prepared::new(notes, InlayPrep::Empty, 0));
        }
        if geo.rt > 1e-9 {
            notes.push(
                Note::of_op(k, tr_f("{pre}the inlay assumes a sharp V-bit tip; with a tip radius the plug will not fit exactly.", &[("pre", &pre)]))
                    .code(NoteCode::InlayTipRadius)
                    .setting(Setting::Tool)
                    .tool(ToolRole::Main, Some(&tool.id)),
            );
        }
        let tn = geo.tn;
        let pdepth = depth.min(geo.z_full);
        if depth > geo.z_full + 1e-6 {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}depth limited to {v} {un} (the V-bit diameter is reached).",
                        &[("pre", &pre), ("v", &num(fl(pdepth))), ("un", &un)],
                    ),
                )
                .code(NoteCode::InlayDepthLimited)
                .setting(Setting::Depth)
                .tool(ToolRole::Main, Some(&tool.id))
                .value("depth", pdepth, Unit::Mm),
            );
        }
        // how far the walls slope sideways over the whole depth
        let total = pdepth * tn;
        // a plug's glue gap and cut-out depth (an inlay pocket has neither)
        let (fit, through) = inlay
            .plug
            .as_ref()
            .map_or((0.0, 0.0), |p| (p.fit, p.through));
        let rf = ft.dia / 2.0;
        let hop = inlay.hop;
        let sv = (dia * so / 100.0 * 0.25).min(0.3).max(0.05);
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
        // the V-bit goes down along the wall from ring to ring, and each takes a strip on the side away from it: a pocket's rings
        // on their inside, a plug's on their outside
        let ring_rev = reversed(cut.dir, female);

        // V-bit rings: tip depth and the sideways position of the tool go together along the slope
        let mut rings: Vec<(Path, f64)> = Vec::new();
        if female {
            // the tool at offset d inside the outline has its tip d / tn deep, so the wall slopes at the cone's angle
            let mut cur = region.to_vec();
            let mut d = 0.0;
            loop {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let next = (d + sv).min(total);
                if next - d < 1e-9 {
                    break;
                }
                cur = kk.off_raw(&cur, -(next - d) * S);
                d = next;
                let q = kk.clean(&cur);
                if q.is_empty() {
                    break;
                }
                let z = (d / tn).min(pdepth);
                for p in q {
                    rings.push((p, -z));
                }
                if d >= total - 1e-9 {
                    break;
                }
            }
        } else {
            // plug: the V-bit runs along the wall of the boss, deepest at the base of the boss
            let base = if fit > 0.0 {
                kk.off(region, -fit * S)
            } else {
                region.to_vec()
            };
            let mut cur = base;
            let mut d = 0.0;
            loop {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let z = pdepth - d / tn;
                if z < 0.02 || cur.is_empty() {
                    break;
                }
                let q = kk.clean(&cur);
                if q.is_empty() {
                    break;
                }
                for p in q {
                    rings.push((p, -z));
                }
                let step = sv.min(total - d);
                if step < 1e-6 {
                    break;
                }
                cur = kk.off_raw(&cur, -step * S);
                d += step;
            }
            // shallow rings first
            rings.reverse();
        }
        if rings.is_empty() {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "{pre}no V-bit toolpath: the shapes are too thin for this depth.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::InlayNoVbitPath)
                .setting(Setting::Depth)
                .value("depth", pdepth, Unit::Mm),
            );
        }

        let (flat_ctx, flat_zs, flat_jobs) = if female {
            let floor = kk.off(region, -total * S);
            let zsf = mkzs(pdepth)?;
            let c = fctx(OpKind::Pocket, zsf.clone(), reversed(cut.dir, false));
            let jobs = mk_jobs_cancel(&c, &floor, &[], &[], rf, cancel)?;
            if jobs.is_empty() {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the floor is too narrow for the flat end mill; the V-bit cuts all of it.", &[("pre", &pre)]))
                        .code(NoteCode::InlayFloorTooNarrow)
                        .setting(Setting::Tool2)
                        .tool(ToolRole::Second, Some(&ft.id))
                        .value("diameter", ft.dia, Unit::Mm),
                );
            }
            (c, zsf, jobs)
        } else {
            let base = if fit > 0.0 {
                kk.off(region, -fit * S)
            } else {
                region.to_vec()
            };
            let zso = mkzs(through)?;
            let c = fctx(OpKind::Outside, zso.clone(), reversed(cut.dir, true));
            let jobs = mk_jobs_cancel(&c, &base, &[], &[], rf, cancel)?;
            if jobs.is_empty() {
                notes.push(
                    Note::of_op(k, tr_f("{pre}nothing to cut out.", &[("pre", &pre)]))
                        .code(NoteCode::InlayNothingToCutOut)
                        .setting(Setting::Tool2)
                        .tool(ToolRole::Second, Some(&ft.id)),
                );
            } else {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the plug is cut free of the stock: hold it down, and it is sanded flush after gluing.", &[("pre", &pre)]))
                        .code(NoteCode::InlayPlugCutFree)
                        .setting(Setting::Piece)
                        .tool(ToolRole::Second, Some(&ft.id)),
                );
            }
            (c, zso, jobs)
        };

        // which shape each ring belongs to; a hair wider, as the first ring can run on the outline itself
        let ring_starts: Vec<[f64; 2]> = rings
            .iter()
            .map(|(p, _)| path_f(p, false, true)[0])
            .collect();
        let ring_groups =
            group_by_component(&component_of(&kk.off_raw(region, 0.01 * S), &ring_starts));
        let ring_bytes: usize = rings
            .iter()
            .map(|(p, _)| 32 + p.len() * std::mem::size_of::<[i64; 2]>())
            .sum();
        let bytes = ring_bytes + jobs_bytes(&flat_jobs);
        Ok(Prepared::new(
            notes,
            InlayPrep::Ready(Box::new(InlayReady {
                female,
                vtool: setup.tool,
                ftool: ft,
                rings,
                ring_groups,
                ring_rev,
                z0,
                sz,
                hop,
                flat_ctx,
                flat_zs,
                flat_jobs,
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
        // the rings of one shape after each other, each shape in the depth order they were made in
        let ring_route = |at: [f64; 3]| -> Result<Vec<&(Path, f64)>, GenError> {
            let places: Vec<Place> = ready
                .ring_groups
                .iter()
                .filter_map(|g| g.first())
                .map(|&i| {
                    let p = &ready.rings[i].0;
                    Place::contour(p, true, path_f(p, ready.ring_rev, true)[0])
                })
                .collect();
            Ok(visit_order(&places, [at[0], at[1]], cancel)?
                .into_iter()
                .flat_map(|g| ready.ring_groups[g].iter().map(|&i| &ready.rings[i]))
                .collect())
        };
        if ready.female {
            // 1. flat end mill clears the floor, up to where the walls begin
            if !ready.flat_jobs.is_empty() {
                let jobs = ready.flat_jobs.clone();
                b.tool(ToolRole::Second, ready.sz);
                b.op_comment(format!(
                    "Operation {}: {}, clear the floor, {}",
                    k + 1,
                    label,
                    ftxt
                ));
                run_jobs(&mut b, &ready.flat_ctx, jobs, &[], &ready.flat_zs, cancel)?;
            }
            // 2. V-bit cuts the sloped walls
            b.tool(ToolRole::Main, ready.sz);
            b.op_comment(format!(
                "Operation {}: {}, sloped walls, {}",
                k + 1,
                label,
                vtxt
            ));
            let rings = ring_route(b.cur)?;
            emit_rings(
                &mut b,
                &rings,
                ready.ring_rev,
                ready.z0,
                ready.sz,
                ready.hop,
                ready.vtool.plunge,
                ready.vtool.feed,
            );
        } else {
            // 1. V-bit carves the sloped sides of the plug
            b.tool(ToolRole::Main, ready.sz);
            b.op_comment(format!(
                "Operation {}: {}, sloped sides, {}",
                k + 1,
                label,
                vtxt
            ));
            let rings = ring_route(b.cur)?;
            emit_rings(
                &mut b,
                &rings,
                ready.ring_rev,
                ready.z0,
                ready.sz,
                ready.hop,
                ready.vtool.plunge,
                ready.vtool.feed,
            );
            // 2. flat end mill cuts the plug out, through the stock
            if !ready.flat_jobs.is_empty() {
                let jobs = ready.flat_jobs.clone();
                b.tool(ToolRole::Second, ready.sz);
                b.op_comment(format!(
                    "Operation {}: {}, cut out through the stock, {}",
                    k + 1,
                    label,
                    ftxt
                ));
                run_jobs(&mut b, &ready.flat_ctx, jobs, &[], &ready.flat_zs, cancel)?;
            }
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
