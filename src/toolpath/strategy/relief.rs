//! 3D relief operation: roughing layers, finishing lines (X, Y or both) and detail rest machining.
use super::super::input::HeightMap;
use super::super::oppath::{Cancel, GenError, MoveKind, PathBuilder};
use super::super::plan::descent_feed;
use super::super::{num, to_fixed, ToolGeo};
use super::{
    custom_feeds_note, second_tool_passes, OpInput, Planned, Prepared, ResolvedTools, Strategy,
};
use crate::i18n::tr_f;
use crate::model::*;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::Lines;
use crate::role::ToolRole;
use crate::toolpath::note::{Note, NoteCode, Unit};

mod steps;
use steps::{Bit, Stock};

/// How deep a relief operation cuts: `manual` (the depth typed in, when it is set by hand), or else the model's height at its
/// current size (never more than the stock is thick, `stock_t`). `toolpath::relief_depth` is the same for a whole project.
pub(in crate::toolpath) fn depth_of(
    relief: Option<HeightMap>,
    stock_t: f64,
    manual: Option<f64>,
    depth: f64,
) -> f64 {
    match (relief, manual) {
        (_, Some(d)) => d,
        (Some(r), None) => (r.height().max(0.1)).min(stock_t),
        (None, None) => depth,
    }
}

pub(in crate::toolpath) struct Relief;

struct RoughLayer {
    z: f64,
    /// `(start, end, linked, drop)` for each segment in this layer.
    moves: Vec<([f64; 2], [f64; 2], bool, f64)>,
}

struct RoughPlan {
    tool: Tool,
    shape_label: &'static str,
    leave: f64,
    layers: Vec<RoughLayer>,
}

/// A line of the finishing or detail tool, or the part of one that a run follows, in the direction it is cut.
struct Line {
    /// Cuts before it, where more stock stands in its way than the tool may take at once.
    steps: Vec<Vec<[f64; 3]>>,
    pts: Vec<[f64; 3]>,
}

impl Line {
    fn bytes(&self) -> usize {
        let pts = self.pts.len() + self.steps.iter().map(Vec::len).sum::<usize>();
        56 + 24 * self.steps.len() + pts * std::mem::size_of::<[f64; 3]>()
    }
}

/// The finishing lines of one direction: how many there are, and the runs that cut (`relief::cut_runs`), each part of a run with the
/// number of its line, counted from 0.
struct FinishSet {
    lines: usize,
    runs: Vec<Vec<(usize, Line)>>,
}

struct FinishPlan {
    tool: Tool,
    shape_label: &'static str,
    step_mm: f64,
    sets: Vec<FinishSet>,
}

struct DetailPlan {
    tool: Tool,
    shape_label: &'static str,
    step_mm: f64,
    rows: Vec<Vec<Line>>,
}

struct ReliefPrep {
    z0: f64,
    sz: f64,
    hop: f64,
    rough: Option<RoughPlan>,
    finish: Option<FinishPlan>,
    detail: Option<DetailPlan>,
}

/// A cut over the surface from where the tool is to `p` (z below the stock's top, at `z0`): a move down is held to the plunge feed
/// along Z.
fn follow(b: &mut PathBuilder, z0: f64, p: [f64; 3], tool: &Tool, kind: MoveKind) {
    let to = [p[0], p[1], z0 + p[2]];
    let drop = b.cur[2] - to[2];
    let len = (to[0] - b.cur[0]).hypot(to[1] - b.cur[1]).hypot(drop);
    let fd = descent_feed(tool.feed, tool.plunge, len, drop);
    b.feed(Some(to[0]), Some(to[1]), Some(to[2]), fd, kind);
}

/// The cuts before a line (`Line::steps`): there and back along it, each one down from where the last one ended.
fn step_down(b: &mut PathBuilder, line: &Line, z0: f64, up: f64, tool: &Tool) {
    let mut at: Option<[f64; 3]> = None;
    for step in &line.steps {
        let (Some(&first), Some(&last)) = (step.first(), step.last()) else {
            continue;
        };
        let near = |p: [f64; 3]| at.is_some_and(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-6);
        let back = near(last) && !near(first);
        let start = if back { last } else { first };
        if near(start) {
            follow(b, z0, start, tool, MoveKind::Plunge);
        } else {
            b.rapid(None, None, Some(up), MoveKind::Retract);
            b.rapid(Some(start[0]), Some(start[1]), None, MoveKind::Approach);
            b.feed(
                None,
                None,
                Some(z0 + start[2]),
                tool.plunge,
                MoveKind::Plunge,
            );
        }
        let mut cut = |p: &[f64; 3]| follow(b, z0, *p, tool, MoveKind::Relief);
        if back {
            step.iter().rev().skip(1).for_each(&mut cut);
        } else {
            step.iter().skip(1).for_each(&mut cut);
        }
        at = Some(if back { first } else { last });
    }
}

impl Strategy for Relief {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Relief]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        use crate::relief::{
            cut_runs, detail_lines_cancel, dilate, finish_lines_cancel, leftover_mask_cancel,
            Cleared, Footprint, Piece, Rough,
        };
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let un = input.units.name();
        let ku = input.units.factor();
        let imp = input.units == Units::Imperial;
        let dec = if imp { 4 } else { 3 };
        let fnum = move |v: f64| num(to_fixed(v / ku, dec));
        let mut notes = Vec::new();
        let Some(rel) = input.relief else {
            return Err(GenError::failed(
                NoteCode::ReliefNoModel,
                tr_f(
                    "Operation {n}: import a 3D model first (File menu, Import 3D Model)",
                    &[("n", &(k + 1))],
                ),
            ));
        };
        let op = input.resolved()?;
        let rs = op.relief().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no relief settings", k + 1))
        })?;
        let (f_off, r_off) = (rs.finish.is_none(), rs.rough.is_none());
        let depth = depth_of(Some(rel), rs.stock.t, rs.manual_depth, op.common.depth);
        let tool_opt = rs.main.as_ref();
        // the roughing end mill, with its own custom feeds (`custom2`) applied
        let rough_mill = rs.rough.as_ref().and_then(|r| r.mill.as_ref());
        let rough = rough_mill.map(|m| &m.tool);
        if r_off && f_off {
            return Err(Note::error(NoteCode::ReliefNothingOn, tr_f("Operation {n}: roughing and finishing are both switched off, so there is nothing to cut", &[("n", &(k + 1))]))
                .setting(Setting::Finish)
                .into());
        }
        if !(depth > 0.0) {
            return Err(Note::error(
                NoteCode::CutValues,
                tr_f("Operation {n}: check the depth", &[("n", &(k + 1))]),
            )
            .setting(Setting::Depth)
            .value("depth", depth, Unit::Mm)
            .into());
        }
        // the finishing tool is only needed when finishing; without it the roughing tool sets the margins
        let tool = match (tool_opt, f_off) {
            (Some(t), _) => t,
            (None, true) => rough.ok_or_else(|| {
                GenError::from(
                    Note::error(
                        NoteCode::NoTool,
                        tr_f("Operation {n}: choose a roughing tool", &[("n", &(k + 1))]),
                    )
                    .setting(Setting::Tool2)
                    .tool(ToolRole::Second, None),
                )
            })?,
            (None, false) => {
                return Err(Note::error(
                    NoteCode::NoTool,
                    tr_f(
                        "Operation {n}: choose a finishing tool (Manage… to create one)",
                        &[("n", &(k + 1))],
                    ),
                )
                .setting(Setting::Tool)
                .tool(ToolRole::Main, None)
                .into())
            }
        };
        // the finishing tool's own values, before its custom feeds
        if rs.finish.as_ref().is_some_and(|f| !f.usable) {
            return Err(Note::error(
                NoteCode::ToolValues,
                tr_f(
                    "Operation {n}: check the finishing tool's values",
                    &[("n", &(k + 1))],
                ),
            )
            .setting(Setting::Tool)
            .tool(ToolRole::Main, Some(&tool.id))
            .into());
        }
        // custom feeds and speeds (already applied): the finishing tool's are `custom`, the roughing tool's `custom2` (the stepovers
        // have their own fields)
        custom_feeds_note(&rs.held, &mut notes, k, "finishing", Some(&tool.id));
        if let Some(m) = rough_mill {
            custom_feeds_note(&m.held, &mut notes, k, "roughing", Some(&m.tool.id));
        }
        let leave = rs.leave;
        // With manual depth off the cut follows the model's height, which can be deeper than the entered depth. Preserve
        // any higher existing lift and raise the retract by the same amount as the cutting plane.
        let z0 = if op.common.air {
            rs.heights.z0.max(crate::opsettings::air_lift(depth))
        } else {
            rs.heights.z0
        };
        let sz = rs.heights.safe_z + (z0 - rs.heights.z0);
        let hop = rs.heights.hop;

        if depth > rs.stock.t + 1e-6 {
            notes.push(super::depth_exceeds_note(
                k,
                tr_f("⚠ {pre}depth exceeds stock thickness.", &[("pre", &pre)]),
                depth,
                rs.stock.t,
            ));
        }
        let (mw, mh) = rel.size();
        if rel.x() < -1e-6
            || rel.y() < -1e-6
            || rel.x() + mw > rs.stock.w + 1e-6
            || rel.y() + mh > rs.stock.h + 1e-6
        {
            notes.push(
                Note::of_op(
                    k,
                    tr_f(
                        "⚠ {pre}the model ({mw} x {mh} mm) extends beyond the stock.",
                        &[
                            ("pre", &pre),
                            ("mw", &format!("{:.0}", mw)),
                            ("mh", &format!("{:.0}", mh)),
                        ],
                    ),
                )
                .code(NoteCode::ReliefOutsideStock)
                .at([rel.x(), rel.y(), 0.0])
                .value("width", mw, Unit::Mm)
                .value("height", mh, Unit::Mm),
            );
        }
        let fgeo = ToolGeo::new(tool);
        let rmax = tool.dia / 2.0 + 0.2;
        let rmax = rough.map_or(rmax, |r| rmax.max(r.dia / 2.0 + 0.2));
        // (the roughing plan's footprint is a little wider than its cutter, to cover the rounding of its coarse grid)
        let f = rel.field(depth, rmax + 1.0 + rough.map_or(0.0, |r| 0.8 * r.dia / 6.0));
        let g = f.g;

        // 1. roughing with the second tool
        let mut rough_plan: Option<RoughPlan> = None;
        // how far out from the model the roughing cutter's edge reaches (mm): the finishing lines must reach as far, or a ledge is left around the pocket
        let mut rough_reach = 0.0f64;
        // what stands of the stock, for the steps down of the finishing and detail lines
        let fine = rs.detail.as_ref().map(|d| d.tool.dia).filter(|d| *d > 0.0);
        let mut stock = (!f_off).then(|| {
            Stock::new(
                &f,
                tool.dia / 2.0,
                fine.unwrap_or(tool.dia).min(tool.dia) / 2.0,
            )
        });
        // the most the roughing leaves in the way of a line above the model: a layer and what it keeps off the surface
        let mut ledge = 0.0f64;
        if let Some(rm) = rough_mill {
            let rt = &rm.tool;
            if !(rt.dia > 0.0 && rt.so > 0.0 && rt.feed > 0.0 && rt.plunge > 0.0 && rt.pd > 0.0) {
                return Err(Note::error(
                    NoteCode::ToolValues,
                    tr_f(
                        "Operation {n}: check the roughing tool's values",
                        &[("n", &(k + 1))],
                    ),
                )
                .setting(Setting::Tool2)
                .tool(ToolRole::Second, Some(&rt.id))
                .into());
            }
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let rg = ToolGeo::new(rt);
            let kc = ((rt.dia / 6.0 / g).round() as usize).max(1);
            // the plan reaches as far out as the cutter, plus the extra width of its footprint, so a cell at its edge is not blocked by the model's rim
            let margin =
                (((rt.dia / 2.0 + 0.2 + 0.7 * kc as f64 * g) / g).ceil() as usize).min(f.pad);
            // no further out than the finishing tool cleans (its edge at the end of its lines), so the roughing does not cut more than is finished
            let margin = if f_off {
                margin
            } else {
                let allowed = (tool.dia + 0.2 - rt.dia / 2.0).max(0.0) + 0.2 + 0.7 * kc as f64 * g;
                margin.min((allowed / g).ceil() as usize)
            };
            rough_reach = margin as f64 * g + rt.dia / 2.0;
            let rp = Rough::new_cancel(
                &f,
                kc,
                rt.dia / 2.0,
                leave as f32,
                |rho| rg.rise(rho),
                margin,
                cancel.flag(),
            )
            .ok_or(GenError::Cancelled)?;
            let range = -(rp.min_t as f64);
            if range > 1e-6 {
                let pdr = rm.pass;
                let n = second_tool_passes(k, input.units, rt, Setting::PassDepth, pdr, range)?;
                let dz = range / n as f64;
                let rstep = ((rt.dia * rm.stepover / 100.0 / rp.gc).round() as usize).max(1);
                let (rr, rise) = (rt.dia / 2.0, |rho: f64| rg.rise(rho));
                let mut cleared = Cleared::new(&rp);
                let mut layers = Vec::with_capacity(n);
                for li in 0..n {
                    if cancel.is_cancelled() {
                        return Err(GenError::Cancelled);
                    }
                    let z = -dz * (li as f64 + 1.0);
                    // rows, zigzag: left to right, then right to left
                    let mut segs: Vec<([f64; 2], [f64; 2])> = Vec::new();
                    let mut ltr = true;
                    let mut cj = 0;
                    while cj < rp.ny {
                        let runs = rp.runs(cj, z as f32);
                        let y = rp.y(cj);
                        let mut row: Vec<([f64; 2], [f64; 2])> = runs
                            .iter()
                            .map(|&(a, b)| ([rp.x(a), y], [rp.x(b), y]))
                            .collect();
                        if !ltr {
                            row.reverse();
                            row = row.into_iter().map(|(a, b)| (b, a)).collect();
                        }
                        if !row.is_empty() {
                            ltr = !ltr;
                        }
                        segs.extend(row);
                        cj += rstep;
                    }
                    // The rows leave scallops where the cleared area ends along them (the round cutter's end between two rows), so the
                    // ends of the runs of every row are followed once more, row after row, which cuts those walls straight.
                    for left in [true, false] {
                        let mut before: Vec<[f64; 2]> = Vec::new();
                        for cj in 0..rp.ny {
                            let y = rp.y(cj);
                            let runs = rp.runs(cj, z as f32);
                            // only the outer wall: the first start and the last end of the row
                            let now: Vec<[f64; 2]> = if left {
                                runs.first().map(|&(a, _)| [rp.x(a), y])
                            } else {
                                runs.last().map(|&(_, b)| [rp.x(b), y])
                            }
                            .into_iter()
                            .collect();
                            for pt in &now {
                                let near = before
                                    .iter()
                                    .filter(|q| (q[0] - pt[0]).abs() <= 2.0 * rp.gc + 1e-6)
                                    .min_by(|p, q| {
                                        (p[0] - pt[0]).abs().total_cmp(&(q[0] - pt[0]).abs())
                                    });
                                if let Some(q) = near {
                                    if rp.open_line(*q, *pt, z as f32) {
                                        segs.push((*q, *pt));
                                    }
                                }
                            }
                            before = now;
                        }
                    }
                    let mut prev: Option<[f64; 2]> = None;
                    let mut moves = Vec::with_capacity(segs.len());
                    for (si, (a, b)) in segs.into_iter().enumerate() {
                        if si % 256 == 0 && cancel.is_cancelled() {
                            return Err(GenError::Cancelled);
                        }
                        let linked = prev.is_some_and(|p| {
                            (p[0] - a[0]).hypot(p[1] - a[1]) < 3.0 * rt.dia
                                && rp.open_line(p, a, z as f32)
                        });
                        let drop = if linked {
                            if let Some(p) = prev {
                                cleared.cut(p, a, z, rr, &rise);
                            }
                            0.0
                        } else {
                            // down in a rapid move only to just above the highest stock under the cutter: the layers above leave ledges
                            // beside the high parts of the model, and a start next to one is under the cutter's edge
                            (cleared.tip_height(a, rr, &rise).max(z) + 0.3).min(hop)
                        };
                        cleared.cut(a, b, z, rr, &rise);
                        moves.push((a, b, linked, drop));
                        prev = Some(b);
                    }
                    layers.push(RoughLayer { z, moves });
                }
                ledge = dz + leave;
                if let Some(stock) = &mut stock {
                    let bit = Bit { r: rr, rise: &rise };
                    for l in &layers {
                        if cancel.is_cancelled() {
                            return Err(GenError::Cancelled);
                        }
                        let mut prev = None;
                        for &(a, b, linked, _) in &l.moves {
                            let [a, b] = [a, b].map(|p| [p[0], p[1], l.z]);
                            if let Some(p) = prev.filter(|_| linked) {
                                stock.cut(p, a, &bit);
                            }
                            stock.cut(a, b, &bit);
                            prev = Some(b);
                        }
                    }
                }
                rough_plan = Some(RoughPlan {
                    tool: rt.clone(),
                    shape_label: rg.shape.label(),
                    leave,
                    layers,
                });
            } else {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "{pre}nothing to rough: the model is flat.",
                            &[("pre", &pre)],
                        ),
                    )
                    .code(NoteCode::ReliefNothingToRough)
                    .setting(Setting::Rough)
                    .tool(ToolRole::Second, Some(&rt.id)),
                );
            }
        } else if !r_off {
            notes.push(
                Note::of_op(k, tr_f("{pre}no roughing tool chosen: the finishing tool cuts everything (slow, and hard on the tool). Pick a flat end mill as the roughing tool.", &[("pre", &pre)]))
                    .code(NoteCode::ReliefNoRoughingTool)
                    .setting(Setting::Tool2)
                    .tool(ToolRole::Second, None),
            );
        }

        // 2. finishing with the main tool, lines along X following the surface
        let mut finish_plan: Option<FinishPlan> = None;
        if let Some(fin) = &rs.finish {
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            let fp = Footprint::new(g, tool.dia / 2.0, |rho| fgeo.rise(rho));
            let fso = fin.stepover;
            let step = ((tool.dia * fso / 100.0 / g).round() as usize).max(1);
            if step as f64 * g > tool.dia * fso / 100.0 * 1.6 {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the model's resolution ({v} {un}) limits the finishing line spacing; re-import it finer for a smoother surface.", &[("pre", &pre), ("v", &fnum(g)), ("un", &un)]))
                        .code(NoteCode::ReliefResolution)
                        .setting(Setting::FinishStepover)
                        .value("resolution", g, Unit::Mm),
                );
            }
            let margin = (((tool.dia / 2.0 + 0.2) / g).ceil() as usize)
                .max(
                    ((rough_reach
                        - (2.0 * (tool.dia / 2.0) * leave - leave * leave)
                            .max(0.0)
                            .sqrt()
                            .min(tool.dia / 2.0))
                        / g)
                        .ceil()
                        .max(0.0) as usize,
                )
                .min(f.pad);
            // the lines along X, along Y (the surface turned, and the lines turned back), or both, X first
            let lines = fin.lines;
            let mut sets: Vec<Vec<Vec<[f64; 3]>>> = Vec::new();
            if lines != Lines::Y {
                sets.push(
                    finish_lines_cancel(&f, &fp, margin, step, 0.01, cancel.flag())
                        .ok_or(GenError::Cancelled)?,
                );
            }
            if cancel.is_cancelled() {
                return Err(GenError::Cancelled);
            }
            if matches!(lines, Lines::Y | Lines::Both) {
                let ft = f.transposed();
                let mut ls = finish_lines_cancel(&ft, &fp, margin, step, 0.01, cancel.flag())
                    .ok_or(GenError::Cancelled)?;
                for l in ls.iter_mut() {
                    for p in l.iter_mut() {
                        *p = [p[1], p[0], p[2]];
                    }
                }
                sets.push(ls);
            }
            // a lift costs at least the plunge back down from `hop`: a shorter way along the top is quicker crossed at the cutting feed
            let gap = hop * tool.feed / tool.plunge;
            let rise = |rho: f64| fgeo.rise(rho);
            let bit = Bit {
                r: tool.dia / 2.0,
                rise: &rise,
            };
            let most = tool.pd.max(ledge) + 0.05;
            let mut line = |p: Piece| -> Result<(usize, Line), GenError> {
                cancel.check_every(p.line, 16)?;
                let steps = stock
                    .as_mut()
                    .map_or(vec![], |s| s.steps(&p.pts, &bit, tool.pd, most));
                Ok((p.line, Line { steps, pts: p.pts }))
            };
            let sets = sets
                .iter()
                .map(|lines| {
                    let runs = cut_runs(lines, gap)
                        .into_iter()
                        .map(|run| run.into_iter().map(&mut line).collect())
                        .collect::<Result<_, GenError>>()?;
                    Ok(FinishSet {
                        lines: lines.len(),
                        runs,
                    })
                })
                .collect::<Result<Vec<FinishSet>, GenError>>()?;
            let cuts = sets.iter().any(|s| !s.runs.is_empty());
            if cuts {
                finish_plan = Some(FinishPlan {
                    tool: tool.clone(),
                    shape_label: fgeo.shape.label(),
                    step_mm: step as f64 * g,
                    sets,
                });
            } else {
                notes.push(
                    Note::of_op(
                        k,
                        tr_f(
                            "{pre}nothing to finish: the finishing tool does not reach below the top of the stock.",
                            &[("pre", &pre)],
                        ),
                    )
                    .code(NoteCode::ReliefNothingToFinish)
                    .setting(Setting::Finish)
                    .tool(ToolRole::Main, Some(&tool.id)),
                );
            }
            if cuts && lines == Lines::Both {
                notes.push(
                    Note::of_op(k, tr_f("{pre}finishing in both directions takes twice as long; the second pass evens out the ridges the first one leaves between its lines.", &[("pre", &pre)]))
                        .code(NoteCode::ReliefBothDirections)
                        .setting(Setting::FinishLines),
                );
            }
            if cuts && tool.shape == "flat" {
                notes.push(
                    Note::of_op(k, tr_f("{pre}a flat end mill as the finishing tool leaves a stepped surface; use a ball nose.", &[("pre", &pre)]))
                        .code(NoteCode::ReliefFlatFinishing)
                        .setting(Setting::Tool)
                        .tool(ToolRole::Main, Some(&tool.id)),
                );
            }
        }

        // 3. detail: a smaller ball finishes only what the finishing ball could not reach
        let mut detail_plan: Option<DetailPlan> = None;
        // only while finishing (`ReliefSettings::detail`)
        if let Some(detail) = &rs.detail {
            let dt = &detail.tool;
            if !(dt.dia > 0.0 && dt.so > 0.0 && dt.feed > 0.0 && dt.plunge > 0.0) {
                return Err(Note::error(
                    NoteCode::ToolValues,
                    tr_f(
                        "Operation {n}: check the detail tool's values",
                        &[("n", &(k + 1))],
                    ),
                )
                .setting(Setting::Rest)
                .tool(ToolRole::Detail, Some(&dt.id))
                .into());
            }
            let dgeo = ToolGeo::new(dt);
            if dt.dia >= tool.dia {
                notes.push(
                    Note::of_op(k, tr_f("{pre}the detail tool ({v} {un}) is not smaller than the finishing tool ({v2} {un2}): choose a smaller ball nose.", &[("pre", &pre), ("v", &fnum(dt.dia)), ("un", &un), ("v2", &fnum(tool.dia)), ("un2", &un)]))
                        .code(NoteCode::ReliefDetailNotSmaller)
                        .setting(Setting::Rest)
                        .tool(ToolRole::Detail, Some(&dt.id))
                        .value("diameter", dt.dia, Unit::Mm)
                        .value("finishing", tool.dia, Unit::Mm),
                );
            } else {
                if cancel.is_cancelled() {
                    return Err(GenError::Cancelled);
                }
                let big = Footprint::new(g, tool.dia / 2.0, |rho| fgeo.rise(rho));
                let bm = (((tool.dia / 2.0 + 0.2) / g).ceil() as usize).min(f.pad);
                let mask = leftover_mask_cancel(&f, &big, bm, 0.05, cancel.flag())
                    .ok_or(GenError::Cancelled)?;
                let total = ((f.nx - 2 * f.pad) * (f.ny - 2 * f.pad)).max(1);
                let left = mask.iter().filter(|v| **v).count();
                if left == 0 {
                    notes.push(
                        Note::of_op(k, tr_f("{pre}the finishing tool reaches the whole surface: the detail tool is not needed.", &[("pre", &pre)]))
                            .code(NoteCode::ReliefDetailNotNeeded)
                            .setting(Setting::Rest)
                            .tool(ToolRole::Detail, Some(&dt.id)),
                    );
                } else {
                    if cancel.is_cancelled() {
                        return Err(GenError::Cancelled);
                    }
                    let rc = ((dt.dia / 2.0 / g).ceil() as usize).max(1);
                    let need = dilate(&mask, f.nx, f.ny, rc);
                    let small = Footprint::new(g, dt.dia / 2.0, |rho| dgeo.rise(rho));
                    let dso = detail.stepover;
                    let step = ((dt.dia * dso / 100.0 / g).round() as usize).max(1);
                    let rows =
                        detail_lines_cancel(&f, &small, &need, step, 2 * rc, 0.01, cancel.flag())
                            .ok_or(GenError::Cancelled)?;
                    let rise = |rho: f64| dgeo.rise(rho);
                    let bit = Bit {
                        r: dt.dia / 2.0,
                        rise: &rise,
                    };
                    let mut lines = Vec::with_capacity(rows.len());
                    for (ri, mut row) in rows.into_iter().enumerate() {
                        cancel.check_every(ri, 16)?;
                        if ri % 2 == 1 {
                            row.reverse();
                            row.iter_mut().for_each(|seg| seg.reverse());
                        }
                        lines.push(
                            row.into_iter()
                                .map(|pts| Line {
                                    steps: stock.as_mut().map_or(vec![], |s| {
                                        s.steps(&pts, &bit, dt.pd, dt.pd + 0.05)
                                    }),
                                    pts,
                                })
                                .collect(),
                        );
                    }
                    let rows = lines;
                    detail_plan = Some(DetailPlan {
                        tool: dt.clone(),
                        shape_label: dgeo.shape.label(),
                        step_mm: step as f64 * g,
                        rows,
                    });
                    notes.push(
                        Note::of_op(k, tr_f("{pre}the detail tool finishes the {pct}% of the surface the finishing tool could not reach.", &[("pre", &pre), ("pct", &format!("{:.0}", 100.0 * left as f64 / total as f64))]))
                            .code(NoteCode::ReliefDetailCoverage)
                            .setting(Setting::Rest)
                            .tool(ToolRole::Detail, Some(&dt.id)),
                    );
                }
            }
        }

        let rbytes: usize = rough_plan.as_ref().map_or(0, |r| {
            r.layers
                .iter()
                .map(|l| {
                    32 + l.moves.len() * std::mem::size_of::<([f64; 2], [f64; 2], bool, f64)>()
                })
                .sum()
        });
        let fbytes: usize = finish_plan.as_ref().map_or(0, |fp| {
            fp.sets
                .iter()
                .flat_map(|s| s.runs.iter())
                .flat_map(|run| run.iter())
                .map(|(_, l)| l.bytes())
                .sum()
        });
        let dbytes: usize = detail_plan.as_ref().map_or(0, |dp| {
            dp.rows.iter().flat_map(|r| r.iter()).map(Line::bytes).sum()
        });
        Ok(Prepared::new(
            notes,
            ReliefPrep {
                z0,
                sz,
                hop,
                rough: rough_plan,
                finish: finish_plan,
                detail: detail_plan,
            },
            rbytes + fbytes + dbytes,
        ))
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let Some(rp) = prep.inner.downcast_ref::<ReliefPrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Relief",
            ));
        };
        if rp.rough.is_none() && rp.finish.is_none() && rp.detail.is_none() {
            // the notes of `prepare` say why
            return Ok(Planned::empty(from));
        }
        let k = input.k;
        let ku = input.units.factor();
        let imp = input.units == Units::Imperial;
        let un = input.units.name();
        let dec = if imp { 4 } else { 3 };
        let fnum = move |v: f64| num(to_fixed(v / ku, dec));
        let (z0, sz, hop) = (rp.z0, rp.sz, rp.hop);
        let mut b = PathBuilder::new(k, from);
        let mut tools = ResolvedTools::default();

        let mut layers = 0u32;
        if let Some(rough) = &rp.rough {
            let rt = &rough.tool;
            tools.set(ToolRole::Second, rt.clone(), None);
            b.tool(ToolRole::Second, sz);
            b.op_comment(format!(
                "Operation {}: relief, roughing in {} layers, {} {} {}, leaving {} {}",
                k + 1,
                rough.layers.len(),
                rough.shape_label,
                fnum(rt.dia),
                un,
                fnum(rough.leave),
                un
            ));
            let mut first = true;
            for (li, layer) in rough.layers.iter().enumerate() {
                cancel.check()?;
                let z = layer.z;
                b.pn = (li + 1) as u32;
                for &(a, bpt, linked, drop) in &layer.moves {
                    if linked {
                        b.feed(
                            Some(a[0]),
                            Some(a[1]),
                            Some(z0 + z),
                            rt.feed,
                            MoveKind::Link,
                        );
                    } else {
                        b.rapid(
                            None,
                            None,
                            Some(if first { sz } else { z0 + hop }),
                            MoveKind::Retract,
                        );
                        b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
                        b.rapid(None, None, Some(z0 + drop), MoveKind::Approach);
                        b.feed(None, None, Some(z0 + z), rt.plunge, MoveKind::Plunge);
                    }
                    first = false;
                    b.feed(
                        Some(bpt[0]),
                        Some(bpt[1]),
                        Some(z0 + z),
                        rt.feed,
                        MoveKind::Relief,
                    );
                }
            }
            b.rapid(None, None, Some(sz), MoveKind::Retract);
            layers = rough.layers.len() as u32;
        }

        let mut nlines = 0u32;
        if let Some(fin) = &rp.finish {
            let tool = &fin.tool;
            tools.set(ToolRole::Main, tool.clone(), None);
            let est: usize = (fin.sets.iter().flat_map(|s| s.runs.iter()))
                .flat_map(|run| run.iter())
                .map(|(_, l)| l.pts.len())
                .sum();
            b.items.reserve(est + 8);
            b.tool(ToolRole::Main, sz);
            b.op_comment(format!(
                "Operation {}: relief, finishing, {} {} {}, lines {} {} apart",
                k + 1,
                fin.shape_label,
                fnum(tool.dia),
                un,
                fnum(fin.step_mm),
                un
            ));
            let mut first = true;
            for (si, set) in fin.sets.iter().enumerate() {
                if si == 1 {
                    b.op_comment(format!(
                        "Operation {}: relief, finishing, second direction",
                        k + 1
                    ));
                }
                for run in &set.runs {
                    for (pi, (li, piece)) in run.iter().enumerate() {
                        cancel.check_every(*li, 64)?;
                        b.pn = layers + nlines + *li as u32 + 1;
                        let a = piece.pts[0];
                        let up = if first { sz } else { z0 + hop };
                        step_down(&mut b, piece, z0, up, tool);
                        if pi == 0 || !piece.steps.is_empty() {
                            // the start of a run, or back to the start of a line after the cuts before it: up, across to it, down
                            b.rapid(None, None, Some(up), MoveKind::Retract);
                            b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
                            b.rapid(None, None, Some(z0 + hop), MoveKind::Approach);
                            b.feed(None, None, Some(z0 + a[2]), tool.plunge, MoveKind::Plunge);
                            first = false;
                        } else {
                            // on to the next line, or straight across the top, without lifting
                            follow(&mut b, z0, a, tool, MoveKind::Link);
                        }
                        for &p in &piece.pts[1..] {
                            follow(&mut b, z0, p, tool, MoveKind::Relief);
                        }
                    }
                }
                nlines += set.lines as u32;
            }
            b.rapid(None, None, Some(sz), MoveKind::Retract);
        }

        if let Some(det) = &rp.detail {
            #[allow(clippy::too_many_arguments)]
            fn emit_det(
                b: &mut PathBuilder,
                line: &Line,
                first: &mut bool,
                z0: f64,
                sz: f64,
                hop: f64,
                dt: &Tool,
            ) {
                step_down(b, line, z0, if *first { sz } else { z0 + hop }, dt);
                let mut iter = line.pts.iter().copied();
                if let Some(a) = iter.next() {
                    b.rapid(
                        None,
                        None,
                        Some(if *first { sz } else { z0 + hop }),
                        MoveKind::Retract,
                    );
                    b.rapid(Some(a[0]), Some(a[1]), None, MoveKind::Approach);
                    b.feed(None, None, Some(z0 + a[2]), dt.plunge, MoveKind::Plunge);
                    *first = false;
                    for p in iter {
                        follow(b, z0, p, dt, MoveKind::Relief);
                    }
                }
            }
            let dt = &det.tool;
            tools.set(ToolRole::Detail, dt.clone(), None);
            b.tool(ToolRole::Detail, sz);
            b.op_comment(format!(
                "Operation {}: relief, detail, {} {} {}, lines {} {} apart",
                k + 1,
                det.shape_label,
                fnum(dt.dia),
                un,
                fnum(det.step_mm),
                un
            ));
            let mut n = 0u32;
            let mut first = true;
            for (ri, row) in det.rows.iter().enumerate() {
                cancel.check_every(ri, 64)?;
                for line in row {
                    n += 1;
                    b.pn = layers + nlines + n;
                    emit_det(&mut b, line, &mut first, z0, sz, hop, dt);
                }
            }
            b.rapid(None, None, Some(sz), MoveKind::Retract);
        }

        b.pause(input.resolved()?.common.pause.as_deref(), k, sz);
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
