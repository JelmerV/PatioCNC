//! Chamfer operation: breaks the edge of a shape with the flank of a cone tool (V-bit, engraving bit, tapered ball nose).
//!
//! With the chamfer `w` wide on the top face and the tip `e` deeper than the chamfer's lower edge (the overrun), the tool surface
//! must pass through the shape's edge at the chamfer's height `h` and reach the top face `w` inside the edge:
//! - the tip runs on the edge offset away from the material by `p = r(e)`, where `r(y)` is the tool's radius `y` above its tip
//!   (`ToolGeo::r_at`), so the flank meets the edge at height `e` above the tip;
//! - the tip goes `D = h + e` deep, with `h` the height for which `r(e + h) − r(e) = w` (`w / tan α` for a sharp cone);
//! - at the top face the tool reaches `p + r(D) = 2p + w` beyond the edge, away from the material.
//!
//! A tip radius is part of `r` (a cone ending in a sphere), so a round-tipped bit is corrected as V-carve does. With `e = 0` the tip
//! itself forms the chamfer's lower edge, where a V-bit cuts worst: the automatic overrun goes `opkind::AUTO_OVERRUN` deeper where
//! the operation's own input leaves room, and less where the cone, the cutting length, the stock or (on the inside) the shape does
//! not. The overrun lands on the side away from the material, which the cut that clears that side (a profile, a pocket or a bore)
//! removes anyway: `checks` says when no earlier operation clears it, or when the Chamfer runs after the cut that frees its part.
//! The strategy reads only its `OpInput`, so it does not look at clamps or other shapes (decision C1 of the CAM plan).
use super::super::dressup::corner_slow;
use super::super::oppath::{Cancel, GenError, PathBuilder};
use super::super::plan::{apply_starts, mk_jobs_cancel, reversed, start_points, Job, OpCtx};
use super::super::runs::run_jobs;
use super::super::{num, to_fixed, ToolGeo};
use super::{
    jobs_bytes, no_toolpath_note, op_header_comment, paths_bytes, prepare_cut, OpInput, Planned,
    Prepared, ResolvedTools, Strategy,
};
use crate::clip::{self, Path};
use crate::i18n::tr_f;
use crate::model::{Tool, Units};
use crate::opkind::{OpKind, Setting, AUTO_OVERRUN};
use crate::role::ToolRole;
use crate::toolpath::geom::S;
use crate::toolpath::note::{Note, NoteCode, Unit};

pub(in crate::toolpath) struct Chamfer;

/// The overrun is lowered in steps of this much (mm) until everything that limits it allows it.
const OVERRUN_STEP: f64 = 0.05;

/// Where a Chamfer's tip runs and how deep, for a chamfer `width` wide with the tip `overrun` deeper than its lower edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChamferCut {
    /// The chamfer's height below the top face, mm.
    pub height: f64,
    /// How much deeper than the chamfer the tip goes, mm.
    pub overrun: f64,
    /// How far the tip runs from the edge, away from the material, mm.
    pub offset: f64,
    /// How deep the tip goes, mm (`height + overrun`).
    pub depth: f64,
    /// How far beyond the edge, away from the material, the tool reaches at the top face, mm.
    pub reach: f64,
}

/// The cut of a chamfer `width` wide with the tool `geo`, its tip `overrun` deeper than the chamfer: `None` when the cone is not
/// wide enough above that overrun (or `geo` is not a cone).
pub fn chamfer_cut(geo: &ToolGeo, width: f64, overrun: f64) -> Option<ChamferCut> {
    if !geo.cone || !(width > 0.0) || !(overrun >= 0.0) {
        return None;
    }
    let offset = geo.r_at(overrun);
    // the cone is no wider than the tool: above `z_full` the radius stops growing
    let top = geo.z_full - overrun;
    if top <= 0.0 || geo.r_at(geo.z_full) - offset < width - 1e-9 {
        return None;
    }
    // the radius grows with the height, so the height whose growth is `width` is found by halving
    let (mut lo, mut hi) = (0.0_f64, top);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if geo.r_at(overrun + mid) - offset < width {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let height = hi;
    let depth = height + overrun;
    Some(ChamferCut {
        height,
        overrun,
        offset,
        depth,
        reach: offset + geo.r_at(depth),
    })
}

/// The cut a Chamfer `width` wide with `tool` makes on a stock `stock_t` thick, with its overrun (`None`: automatic) lowered as
/// the cone and the cutting length need: what the operation card shows. The inside of a narrow shape can lower it further (the
/// generator's notes say so). `None` when `tool` is not a cone or the chamfer is wider than it can cut.
pub fn chamfer_preview(
    tool: &Tool,
    width: f64,
    overrun: Option<f64>,
    stock_t: f64,
) -> Option<ChamferCut> {
    let geo = ToolGeo::new(tool);
    let want = overrun
        .filter(|v| v.is_finite())
        .map_or(AUTO_OVERRUN, |v| v.clamp(0.0, crate::opkind::MAX_OVERRUN));
    chamfer_cut(&geo, width, 0.0)?;
    fit_overrun(
        &geo,
        width,
        want,
        tool.flute,
        stock_t,
        None,
        &Cancel::never(),
    )
    .ok()
    .flatten()
    .map(|(c, _)| c)
}

/// What keeps a Chamfer's tip from going as deep as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    /// The cone ends: the tool is no wider than its diameter.
    Cone,
    /// The tool's cutting length.
    Flutes,
    /// The stock's thickness.
    Stock,
    /// On the inside: the shape is too narrow for the tool to reach that far.
    Shape,
}

/// The first of the limits the cut `c` breaks: the cone has room by construction, so the cutting length (`flute`, 0 = unknown),
/// the stock (`stock_t`) and, on the inside, whether the region shrunk by the tip's offset and the width still has room.
fn broken(c: &ChamferCut, flute: f64, stock_t: f64, inside: Option<&[Path]>) -> Option<Limit> {
    if flute > 0.0 && c.depth > flute + 1e-9 {
        return Some(Limit::Flutes);
    }
    if stock_t > 0.0 && c.depth > stock_t + 1e-9 {
        return Some(Limit::Stock);
    }
    if let Some(region) = inside {
        // the tip runs `offset` inside the edge: a shape narrower than twice that has no path for it. Every point of the path is at
        // least `offset` from every edge, so the flank cuts no edge past its own chamfer, and the chamfers on opposite sides lie
        // in the material away from each other: the width plays no part here.
        if clip::offset(region, -c.offset * S, S * 0.01).is_empty() {
            return Some(Limit::Shape);
        }
    }
    None
}

/// The deepest overrun up to `want` (mm) that every limit allows, in steps of [`OVERRUN_STEP`], with the limit that lowered it.
fn fit_overrun(
    geo: &ToolGeo,
    width: f64,
    want: f64,
    flute: f64,
    stock_t: f64,
    inside: Option<&[Path]>,
    cancel: &Cancel,
) -> Result<Option<(ChamferCut, Option<Limit>)>, GenError> {
    let mut first: Option<Limit> = None;
    let steps = (want / OVERRUN_STEP).ceil() as usize;
    for i in 0..=steps {
        cancel.check()?;
        let e = (want - i as f64 * OVERRUN_STEP).max(0.0);
        let Some(c) = chamfer_cut(geo, width, e) else {
            first.get_or_insert(Limit::Cone);
            continue;
        };
        match broken(&c, flute, stock_t, inside) {
            None => return Ok(Some((c, first))),
            Some(l) => {
                first.get_or_insert(l);
                if e <= 0.0 {
                    // nothing allows it: cut without overrun all the same, the checks and the notes say why
                    return Ok(Some((c, first)));
                }
            }
        }
    }
    Ok(None)
}

struct ChamferReady {
    tool: Tool,
    geo: ToolGeo,
    ctx: OpCtx,
    jobs: Vec<Job>,
    region: Vec<Path>,
    zs: Vec<f64>,
    offset: f64,
}

enum ChamferPrep {
    Empty,
    NoToolpath(Box<Tool>),
    Ready(Box<ChamferReady>),
}

impl Strategy for Chamfer {
    fn kinds(&self) -> &'static [OpKind] {
        &[OpKind::Chamfer]
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        let k = input.k;
        let pre = format!("Op {}: ", k + 1);
        let ku = input.units.factor();
        let un = input.units.name();
        let imp = input.units == Units::Imperial;
        let fl = |v: f64| num(to_fixed(v / ku, if imp { 4 } else { 3 }));
        let mut notes = Vec::new();
        let Some(setup) = prepare_cut(input, OpKind::Chamfer, "", &mut notes)? else {
            return Ok(Prepared::new(notes, ChamferPrep::Empty, 0));
        };
        if !setup.geo.cone {
            return Err(Note::error(NoteCode::ChamferNeedsCone, tr_f("Operation {n}: Chamfer needs a V-bit, an engraving bit or a tapered ball nose: only the flank of a cone cuts a chamfer. Choose one in Tool", &[("n", &(k + 1))]))
                .setting(Setting::Tool)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .into());
        }
        let (cut, ch) = input.resolved()?.chamfer().ok_or_else(|| {
            GenError::internal(format!("internal: Op {}: no chamfer settings", k + 1))
        })?;
        let geo = setup.geo;
        let width = ch.width;
        let widest = geo.r_at(geo.z_full) - geo.r_at(0.0);
        if chamfer_cut(&geo, width, 0.0).is_none() {
            return Err(Note::error(NoteCode::ChamferTooWide, tr_f("Operation {n}: a chamfer {w} {un} wide is wider than the {tool} can cut ({max} {un2} at most); choose a wider bit or a narrower chamfer", &[("n", &(k + 1)), ("w", &fl(width)), ("un", &un), ("tool", &if setup.tool.name.is_empty() { crate::i18n::tr("tool").to_string() } else { setup.tool.name.clone() }), ("max", &fl(widest.max(0.0))), ("un2", &un)]))
                .setting(Setting::Depth)
                .tool(ToolRole::Main, Some(&setup.tool.id))
                .value("width", width, Unit::Mm)
                .value("max", widest.max(0.0), Unit::Mm)
                .into());
        }
        let want = ch.overrun.unwrap_or(AUTO_OVERRUN);
        let inside = ch.inside.then_some(&setup.region[..]);
        let Some((c, limit)) = fit_overrun(
            &geo,
            width,
            want,
            setup.tool.flute,
            ch.stock,
            inside,
            cancel,
        )?
        else {
            return Err(GenError::internal(format!(
                "internal: Op {}: no chamfer cut without overrun",
                k + 1
            )));
        };
        if c.overrun <= 1e-9 && want > 1e-9 || want <= 1e-9 {
            notes.push(
                Note::of_op(k, tr_f("{pre}the tip runs on the chamfer's lower edge, where a V-bit cuts worst: the edge may come out rough. A deeper overrun gives a cleaner edge where the tool and the shape leave room.", &[("pre", &pre)]))
                    .code(NoteCode::ChamferTipEdge)
                    .setting(Setting::Overrun),
            );
        } else if c.overrun < want - 1e-9 {
            let why = match limit {
                Some(Limit::Cone) => tr_f(
                    "the cone of the {tool} is not wider",
                    &[(
                        "tool",
                        &if setup.tool.name.is_empty() {
                            crate::i18n::tr("tool").to_string()
                        } else {
                            setup.tool.name.clone()
                        },
                    )],
                ),
                Some(Limit::Flutes) => tr_f(
                    "the tool's cutting length is {f} {un}",
                    &[("f", &fl(setup.tool.flute)), ("un", &un)],
                ),
                Some(Limit::Stock) => tr_f(
                    "the stock is {t} {un} thick",
                    &[("t", &fl(ch.stock)), ("un", &un)],
                ),
                Some(Limit::Shape) | None => {
                    crate::i18n::tr("the shape is too narrow for the tool to reach further")
                        .to_string()
                }
            };
            notes.push(
                Note::of_op(k, tr_f("{pre}the tip goes {e} {un} deeper than the chamfer instead of {want} {un2}: {why}.", &[("pre", &pre), ("e", &fl(c.overrun)), ("un", &un), ("want", &fl(want)), ("un2", &un), ("why", &why)]))
                    .code(NoteCode::ChamferOverrunReduced)
                    .setting(Setting::Overrun)
                    .value("overrun", c.overrun, Unit::Mm)
                    .value("asked", want, Unit::Mm),
            );
        }
        notes.push(
            Note::of_op(k, tr_f("{pre}the tip runs {p} {un} from the edge, {d} {un2} deep; the tool reaches {r} {un3} beyond the edge.", &[("pre", &pre), ("p", &fl(c.offset)), ("un", &un), ("d", &fl(c.depth)), ("un2", &un), ("r", &fl(c.reach)), ("un3", &un)]))
                .code(NoteCode::ChamferReach)
                .setting(Setting::Overrun)
                .value("offset", c.offset, Unit::Mm)
                .value("depth", c.depth, Unit::Mm)
                .value("reach", c.reach, Unit::Mm),
        );
        if cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }

        // the depth passes all run on the same path: each goes deeper along the flank, the last one to the full depth
        let n = ((c.depth / cut.pass - 1e-9).ceil() as usize).max(1);
        let zs: Vec<f64> = (1..=n).map(|i| -c.depth * i as f64 / n as f64).collect();
        let mut ctx = setup.ctx.clone();
        ctx.kind = if ch.inside {
            OpKind::Inside
        } else {
            OpKind::Outside
        };
        ctx.rev = reversed(cut.dir, !ch.inside);
        ctx.zs = zs.clone();
        ctx.tabs_on = false;
        let mut jobs = mk_jobs_cancel(&ctx, &setup.region, &setup.closed, &[], c.offset, cancel)?;
        let starts = start_points(&input.shapes);
        apply_starts(&mut jobs, &starts, c.reach + 2.0);
        if jobs.is_empty() {
            if super::no_area(&setup.closed, &setup.region) {
                notes.push(super::no_area_note(k, &format!("Op {}: ", k + 1)));
                return Ok(Prepared::new(notes, ChamferPrep::Empty, 0));
            }
            let tool = setup.tool;
            return Ok(Prepared::new(
                notes,
                ChamferPrep::NoToolpath(Box::new(tool)),
                0,
            ));
        }
        let bytes = jobs_bytes(&jobs) + paths_bytes(&setup.region);
        Ok(Prepared::new(
            notes,
            ChamferPrep::Ready(Box::new(ChamferReady {
                tool: setup.tool,
                geo,
                ctx,
                jobs,
                region: setup.region,
                zs,
                offset: c.offset,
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
        let Some(pp) = prep.inner.downcast_ref::<ChamferPrep>() else {
            return Err(GenError::internal(
                "internal: wrong prepared state for Chamfer",
            ));
        };
        let k = input.k;
        let ready = match pp {
            ChamferPrep::Empty => return Ok(Planned::empty(from)),
            ChamferPrep::NoToolpath(tool) => {
                let pre = format!("Op {}: ", k + 1);
                let mut planned = Planned::empty(from);
                planned
                    .notes
                    .push(no_toolpath_note(k, &pre, tool, input.units));
                return Ok(planned);
            }
            ChamferPrep::Ready(r) => r,
        };
        let op = input.resolved()?;
        let mut b = PathBuilder::new(k, from);
        b.tool(ToolRole::Main, ready.ctx.sz);
        b.op_comment(op_header_comment(
            k,
            OpKind::Chamfer,
            &ready.tool,
            &ready.geo,
            input.units,
        ));
        run_jobs(
            &mut b,
            &ready.ctx,
            ready.jobs.clone(),
            &ready.region,
            &ready.zs,
            cancel,
        )?;
        b.pause(op.common.pause.as_deref(), k, ready.ctx.sz);
        let (mut path, marks, lead_skipped, helix_skipped) = b.finish();
        corner_slow::apply(&mut path, ready.ctx.dia * 0.75, ready.ctx.slow);
        crate::toolpath::native_arcs::apply_walls(
            &mut path.items,
            from,
            &input.shapes,
            &[ready.offset],
            ready.ctx.kern,
            cancel,
        )?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cone(shape: &str, dia: f64, angle: f64, tip: f64) -> ToolGeo {
        let mut t = crate::shapes::blank_project().data.tools[0].clone();
        t.shape = shape.into();
        t.dia = dia;
        t.angle = angle;
        t.tip = tip;
        ToolGeo::new(&t)
    }

    /// A sharp 90° V-bit: the height is the width, the tip runs the overrun beyond the edge and as much deeper, and the tool
    /// reaches `w + 2e` beyond the edge at the top face.
    #[test]
    fn a_sharp_ninety_degree_bit_cuts_height_equal_to_width() {
        let g = cone("vbit", 12.0, 90.0, 0.0);
        let c = chamfer_cut(&g, 2.0, 1.0).unwrap();
        assert!((c.height - 2.0).abs() < 1e-6, "{c:?}");
        assert!((c.offset - 1.0).abs() < 1e-6, "{c:?}");
        assert!((c.depth - 3.0).abs() < 1e-6, "{c:?}");
        assert!((c.reach - 4.0).abs() < 1e-6, "{c:?}");
        // no overrun: the sharp tip is on the edge, at the chamfer's depth
        let c0 = chamfer_cut(&g, 2.0, 0.0).unwrap();
        assert!(c0.offset.abs() < 1e-9 && (c0.depth - 2.0).abs() < 1e-6);
    }

    /// A 60° bit: the height is `w / tan 30°`; the tip runs `e tan 30°` from the edge.
    #[test]
    fn a_sixty_degree_bit_cuts_a_steeper_chamfer() {
        let g = cone("vbit", 12.0, 60.0, 0.0);
        let t = (30f64).to_radians().tan();
        let c = chamfer_cut(&g, 1.0, 1.0).unwrap();
        assert!((c.height - 1.0 / t).abs() < 1e-6, "{c:?}");
        assert!((c.offset - t).abs() < 1e-6, "{c:?}");
        assert!((c.reach - (1.0 + 2.0 * t)).abs() < 1e-6, "{c:?}");
    }

    /// A round tip (an engraving bit's flat or a tapered ball nose): the flank still passes through the edge at the chamfer's
    /// height and reaches the width at the top face.
    #[test]
    fn a_round_tip_is_corrected() {
        let g = cone("engrave", 6.0, 90.0, 0.2);
        let c = chamfer_cut(&g, 1.0, 1.0).unwrap();
        // the edge: the tool's radius at the overrun's height above its tip is the offset
        assert!((g.r_at(c.depth - c.height) - c.offset).abs() < 1e-9);
        // the top face: the flank is `width` inside the edge
        assert!((g.r_at(c.depth) - c.offset - 1.0).abs() < 1e-6, "{c:?}");
        // the round tip takes the place of part of the cone: further out than a sharp tip, as deep
        let sharp = chamfer_cut(&cone("vbit", 6.0, 90.0, 0.0), 1.0, 1.0).unwrap();
        assert!(c.offset > sharp.offset, "{c:?} {sharp:?}");
        assert!((c.height - sharp.height).abs() < 1e-6);
    }

    /// The cone ends at the tool's diameter: a chamfer wider than it can cut is refused, not narrowed.
    #[test]
    fn a_chamfer_wider_than_the_cone_has_no_cut() {
        let g = cone("vbit", 6.0, 90.0, 0.0);
        assert!(chamfer_cut(&g, 3.0, 0.0).is_some());
        assert!(chamfer_cut(&g, 3.1, 0.0).is_none());
        // with an overrun less of the cone is left for the chamfer
        assert!(chamfer_cut(&g, 2.5, 0.5).is_some());
        assert!(chamfer_cut(&g, 2.5, 0.6).is_none());
        assert!(chamfer_cut(&cone("flat", 6.0, 0.0, 0.0), 1.0, 0.0).is_none());
    }

    fn fit(
        g: &ToolGeo,
        w: f64,
        want: f64,
        flute: f64,
        stock: f64,
        inside: Option<&[Path]>,
    ) -> (ChamferCut, Option<Limit>) {
        fit_overrun(g, w, want, flute, stock, inside, &Cancel::default())
            .unwrap()
            .unwrap()
    }

    /// Each cause lowers the automatic overrun, and says which it was.
    #[test]
    fn the_overrun_is_lowered_by_what_limits_it() {
        let g = cone("vbit", 6.0, 90.0, 0.0);
        let (c, l) = fit(&g, 1.0, 1.0, 0.0, 19.0, None);
        assert!((c.overrun - 1.0).abs() < 1e-9 && l.is_none());
        // the cone: 3 mm of radius, 1 for the chamfer and 1.5 for the overrun is too much
        let (c, l) = fit(&g, 2.0, 1.5, 0.0, 19.0, None);
        assert!((c.overrun - 1.0).abs() < 1e-6, "{c:?}");
        assert_eq!(l, Some(Limit::Cone));
        // the cutting length
        let (c, l) = fit(&g, 1.0, 1.0, 1.5, 19.0, None);
        assert!(
            (c.depth - 1.5).abs() < OVERRUN_STEP + 1e-9 && c.depth <= 1.5 + 1e-9,
            "{c:?}"
        );
        assert_eq!(l, Some(Limit::Flutes));
        // the stock
        let (c, l) = fit(&g, 1.0, 1.0, 0.0, 1.6, None);
        assert!(c.depth <= 1.6 + 1e-9 && c.overrun > 0.5, "{c:?}");
        assert_eq!(l, Some(Limit::Stock));
        // the inside of a slot: the tip's path needs the offset to fit in the half-width, whatever the chamfer's width
        let slot = |w: f64| {
            vec![vec![
                [0, 0],
                [(40.0 * S) as i64, 0],
                [(40.0 * S) as i64, (w * S) as i64],
                [0, (w * S) as i64],
            ]]
        };
        // 4 mm wide: a 1 mm offset fits, even for a 1.5 mm chamfer
        let (c, l) = fit(&g, 1.5, 1.0, 0.0, 19.0, Some(&slot(4.0)));
        assert!((c.overrun - 1.0).abs() < 1e-9 && l.is_none(), "{c:?}");
        // 1.6 mm wide: the offset (the overrun, for a 90° bit) is lowered below the 0.8 mm half-width
        let (c, l) = fit(&g, 1.5, 1.0, 0.0, 19.0, Some(&slot(1.6)));
        assert!(c.offset < 0.8 && c.overrun > 0.6, "{c:?}");
        assert_eq!(l, Some(Limit::Shape));
        // nothing fits: no overrun at all, and the limit is named
        let (c, l) = fit(&g, 1.0, 1.0, 0.0, 0.9, None);
        assert!(c.overrun == 0.0, "{c:?}");
        assert_eq!(l, Some(Limit::Stock));
    }
}
