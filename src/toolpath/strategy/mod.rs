//! Per-operation strategies: each operation kind prepares position-free geometry and plans an `OpPath`.
use super::oppath::{Cancel, GenError, OpPath};
use super::plan::{finish_depths, OpCtx};
use super::{no_shapes_note, num, to_fixed, TabMark, ToolGeo};
use crate::clip::{self, Path};
use crate::i18n::tr_f;
use crate::model::{Tool, Units};
use crate::opkind::OpKind;
use std::any::Any;
use std::sync::Arc;

pub(super) mod bore;
pub(super) mod draw;
pub(super) mod drill;
pub(super) mod flute;
pub(super) mod inlay;
pub(super) mod photo;
pub(super) mod pocket;
pub(super) mod profile;
pub(super) mod relief;
pub(super) mod vcarve;

pub use super::input::OpInput;

/// Expensive, position-free output of `Strategy::prepare` (cached per operation key).
pub struct Prepared {
    pub notes: Vec<String>,
    pub inner: Arc<dyn Any + Send + Sync>,
    /// Estimated heap size in bytes, used for the LRU cache budget.
    pub bytes: usize,
}

impl Prepared {
    pub(super) fn new<T: Any + Send + Sync>(
        notes: Vec<String>,
        inner: T,
        payload_bytes: usize,
    ) -> Self {
        let nbytes: usize = notes.iter().map(|s| s.len() + 24).sum();
        Self {
            notes,
            inner: Arc::new(inner),
            bytes: 256 + nbytes + payload_bytes,
        }
    }
}

pub(super) fn paths_bytes(ps: &[Path]) -> usize {
    ps.iter()
        .map(|p| 24 + p.len() * std::mem::size_of::<[i64; 2]>())
        .sum()
}

pub(super) fn jobs_bytes(js: &[super::plan::Job]) -> usize {
    js.iter()
        .map(|j| {
            std::mem::size_of::<super::plan::Job>() + j.p.len() * std::mem::size_of::<[i64; 2]>()
        })
        .sum()
}

/// Resolved tools (after custom feeds/speeds) for `Item::Tool { which, .. }`, paired with optional
/// fixed decimal count for the tool-change prompt diameter (`None` = output-unit default).
pub type ResolvedTools = [Option<(Tool, Option<usize>)>; 3];

/// Position-dependent output of `Strategy::plan`, ready for the emitter.
pub struct Planned {
    pub path: OpPath,
    pub tools: ResolvedTools,
    pub notes: Vec<String>,
    pub marks: Vec<TabMark>,
    pub lead_skipped: usize,
    pub helix_skipped: usize,
    /// True when the operation ran (not skipped for lacking shapes or geometry), matching `any` in `generate_with`.
    pub produced: bool,
}

impl Planned {
    pub(super) fn empty(from: [f64; 3]) -> Self {
        Self {
            path: OpPath {
                items: Vec::new(),
                end: from,
            },
            tools: [None, None, None],
            notes: Vec::new(),
            marks: Vec::new(),
            lead_skipped: 0,
            helix_skipped: 0,
            produced: false,
        }
    }

    /// Estimated heap size in bytes, used for the plan memo LRU budget.
    pub(crate) fn estimated_bytes(&self) -> usize {
        let items = self.path.items.len() * std::mem::size_of::<super::oppath::Item>()
            + self
                .path
                .items
                .iter()
                .filter(|it| matches!(it, super::oppath::Item::Arc(_)))
                .count()
                * std::mem::size_of::<super::oppath::ArcSeg>();
        let strs: usize = self
            .path
            .items
            .iter()
            .map(|it| match it {
                super::oppath::Item::Comment { text, .. } => text.len(),
                super::oppath::Item::Stop { message } => message.len(),
                _ => 0,
            })
            .sum();
        let notes: usize = self.notes.iter().map(|s| s.len() + 24).sum();
        let marks = self.marks.len() * std::mem::size_of::<TabMark>();
        256 + items + strs + notes + marks
    }
}

pub trait Strategy: Send + Sync {
    /// The `OpParams.kind` values this strategy serves.
    fn kinds(&self) -> &'static [OpKind];
    /// The settings an operation of `kind` reads: the rows its card can show (`opkind::settings`), so a strategy and its card cannot
    /// disagree.
    fn settings(&self, kind: OpKind) -> Vec<crate::opkind::Setting> {
        crate::opkind::settings(kind)
    }
    /// Checks and expensive, position-free work (offsets, rings, rasters). Pure: same input gives same result on any thread.
    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError>;
    /// From where the tool is (`from`), plans the order, start points, cuts and dressups as an `OpPath`.
    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError>;
}

/// All registered operation strategies. Every `OpKind` maps to exactly one strategy here.
pub static STRATEGIES: &[&dyn Strategy] = &[
    &profile::Profile,
    &pocket::Pocket,
    &vcarve::VCarve,
    &drill::Drill,
    &bore::Bore,
    &inlay::Inlay,
    &draw::Draw,
    &flute::Flute,
    &relief::Relief,
    &photo::Photo,
];

/// Looks up the strategy for `kind`, or refuses a kind no strategy serves with an error naming it.
pub(super) fn find(kind: OpKind, op_index: usize) -> Result<&'static dyn Strategy, String> {
    STRATEGIES
        .iter()
        .copied()
        .find(|s| s.kinds().contains(&kind))
        .ok_or_else(|| {
            tr_f(
                "Operation {n}: unknown operation kind \"{kind}\"",
                &[("n", &(op_index + 1)), ("kind", &kind)],
            )
        })
}

/// Shared preamble for cutting operations (`profile`, `pocket`, `vcarve`, `drill`, `bore`, `inlay`/`plug`):
/// shape filtering, tool validation, custom feeds, contours, depths and `OpCtx`.
pub(super) struct CutSetup<'a> {
    pub(super) mine: Vec<super::input::Contour<'a>>,
    pub(super) tool: Tool,
    pub(super) geo: ToolGeo,
    pub(super) rr: f64,
    pub(super) depth: f64,
    pub(super) z0: f64,
    pub(super) sz: f64,
    pub(super) closed: Vec<Path>,
    pub(super) open: Vec<Path>,
    pub(super) region: Vec<Path>,
    pub(super) zs: Vec<f64>,
    pub(super) fz: Vec<f64>,
    pub(super) fz_limited: bool,
    pub(super) tabs_req: bool,
    pub(super) tabs_on: bool,
    pub(super) ctx: OpCtx,
}

/// Runs the shared shape, tool, contour and depth checks for a cutting operation.
/// Returns `Ok(None)` when the operation has no shapes after filtering (the note has been pushed).
pub(super) fn prepare_cut<'a>(
    input: &OpInput<'a>,
    kind: OpKind,
    custom_which: &str,
    notes: &mut Vec<String>,
) -> Result<Option<CutSetup<'a>>, GenError> {
    let (env, o, k) = (&input.env, &input.params, input.k);
    let ku = input.units.factor();
    let un = input.units.name();
    let imp = input.units == Units::Imperial;
    let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
    let pre = format!("Op {}: ", k + 1);

    let mut mine = input.shapes.clone();
    if kind != OpKind::Drill {
        let n = mine.len();
        mine.retain(|l| !l.is_point());
        if mine.len() < n {
            notes.push(tr_f(
                "{pre}{n} drill point(s) skipped: only Drill operations use points.",
                &[("pre", &pre), ("n", &(n - mine.len()))],
            ));
        }
    }
    if mine.is_empty() {
        notes.push(no_shapes_note(k));
        return Ok(None);
    }
    // the tool, its checks and this operation's own feeds and speeds (held to the machine's limits like the tool's), resolved once
    let op = input.resolved()?;
    let cut = op.cut().ok_or_else(|| {
        GenError::Failed(format!(
            "internal: Op {}: no cutting settings for {kind}",
            k + 1
        ))
    })?;
    custom_feeds_note(&cut.held, notes, &pre, custom_which);
    let tool = cut.tool.clone();
    let (dia, so, pd, feed, plunge) = (tool.dia, tool.so, tool.pd, tool.feed, tool.plunge);
    let (depth, z0, sz) = (op.common.depth, cut.z0, cut.safe_z);
    let geo = ToolGeo::new(&tool);
    let rr = dia / 2.0;
    // In-place duplicates remain separate editable objects, but an identical closed contour must be cut once.
    // Feeding it twice to the even-odd region would cancel it (and duplicate on-line profile cuts).
    let mut seen_closed = std::collections::HashSet::new();
    let closed: Vec<Path> = mine
        .iter()
        .filter(|l| l.closed() && l.pts().len() / 2 > 2)
        .filter(|l| seen_closed.insert(l.pts()))
        .map(|l| l.path())
        .collect();
    let open: Vec<Path> = mine
        .iter()
        .filter(|l| !l.closed())
        .map(|l| l.path())
        .collect();
    if depth > env.stock_t {
        notes.push(tr_f(
            "⚠ {pre}depth exceeds stock thickness.",
            &[("pre", &pre)],
        ));
    }
    // drilling and boring go by each shape's own circle; the union of the shapes (slow when there are many) is not needed
    let region = if matches!(kind, OpKind::Drill | OpKind::Bore) {
        Vec::new()
    } else {
        clip::simplify_even_odd(&closed)
    };
    if kind != OpKind::Online && kind != OpKind::Drill && !open.is_empty() {
        notes.push(tr_f(
            "{pre}{n} open path(s) skipped.",
            &[("pre", &pre), ("n", &open.len())],
        ));
    }

    let requested_pd = cut.pass;
    let (pass_target, pd) = if kind == OpKind::VCarve {
        (
            depth
                .min(geo.z_full)
                .min(o.flat.filter(|v| *v > 1e-6).unwrap_or(depth)),
            requested_pd.min(pd),
        )
    } else {
        (depth, requested_pd)
    };
    let nz = (pass_target / pd - 1e-9).ceil() as usize;
    // a pass depth of a thousandth of the depth would write millions of passes (and run the computer out of memory)
    if nz > 5000 {
        return Err(tr_f("Operation {n}: a pass depth of {v2} {un} for a depth of {v3} {un2} would take {nz} passes; raise the pass depth.", &[("n", &(k + 1)), ("v2", &num(pd / ku)), ("un", &un), ("v3", &num(fl(pass_target))), ("un2", &un), ("nz", &nz)]).into());
    }
    let zs: Vec<f64> = (0..nz)
        .map(|i| -(pass_target / nz as f64) * (i as f64 + 1.0))
        .collect();
    // the finishing pass of the walls (when there is one) only takes a thin layer: it may go deeper per step than the passes before it
    let (fz, fz_limited) = finish_depths(&zs, tool.flute, o.f_pass);
    let tab_h = o.tab_h.unwrap_or(2.0);
    let tabs_req =
        o.tabs && (kind == OpKind::Outside || kind == OpKind::Inside || kind == OpKind::Online); // open paths on a line are cut without tabs
    let tabs_on = tabs_req && tab_h > 0.0 && tab_h < depth - 1e-6;
    let adapt = o.adaptive && kind == OpKind::Pocket;
    let so = if adapt {
        o.adaptive_so
            .filter(|v| *v > 0.0)
            .unwrap_or(12.0)
            .clamp(2.0, 40.0)
    } else {
        so
    };
    let ctx = OpCtx {
        kind,
        dia,
        so,
        adapt,
        plunge,
        feed,
        ramp: o.ramp,
        rev: (kind == OpKind::Inside || kind == OpKind::Pocket || kind == OpKind::VCarve)
            != (o.dir == "conv"),
        helix: if o.helix && matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Pocket) {
            Some((
                o.helix_d
                    .filter(|v| *v > 0.0)
                    .unwrap_or(100.0)
                    .clamp(20.0, 400.0),
                o.helix_a
                    .filter(|v| *v > 0.0)
                    .unwrap_or(3.0)
                    .clamp(0.5, 45.0),
            ))
        } else {
            None
        },
        z0,
        sz,
        zs: zs.clone(),
        tabs_on,
        ztab: -(depth - tab_h),
        tab_w: o.tab_w.unwrap_or(5.0),
        tab_n: o.tab_n.unwrap_or(4.0),
        lead: if kind == OpKind::Outside || kind == OpKind::Inside {
            o.lead.filter(|r| *r > 0.0).unwrap_or(0.0)
        } else {
            0.0
        },
        slow: if matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Pocket) {
            o.cslow
                .filter(|p| *p > 0.0 && *p < 100.0)
                .map_or(0.0, |p| p / 100.0)
        } else {
            0.0
        },
        troch: if kind == OpKind::Pocket && !adapt && o.troch {
            Some((
                dia * 0.2,
                dia * o
                    .troch_so
                    .filter(|v| *v > 0.0)
                    .unwrap_or(20.0)
                    .clamp(3.0, 60.0)
                    / 100.0,
            ))
        } else {
            None
        },
        corners: if matches!(kind, OpKind::Outside | OpKind::Inside | OpKind::Pocket) {
            match o.corners.as_deref() {
                Some("dogbone") => Some(super::dressup::CornerRelief::Dogbone),
                Some("tbone") => Some(super::dressup::CornerRelief::TBone),
                _ => None,
            }
        } else {
            None
        },
    };
    Ok(Some(CutSetup {
        mine,
        tool,
        geo,
        rr,
        depth,
        z0,
        sz,
        closed,
        open,
        region,
        zs,
        fz,
        fz_limited,
        tabs_req,
        tabs_on,
        ctx,
    }))
}

/// The note that the machine's limits held an operation's custom feeds and speeds (`what`, as words), when they held any.
pub(super) fn custom_feeds_note(what: &str, notes: &mut Vec<String>, pre: &str, which: &str) {
    if !what.is_empty() {
        let who = if which.is_empty() {
            String::new()
        } else {
            format!(" ({which})")
        };
        notes.push(tr_f(
            "⚠ {pre}Custom feeds and speeds{who} held to the machine's limits: {what}.",
            &[("pre", &pre), ("who", &who), ("what", &what)],
        )); // the sign first, like every warning note
    }
}

/// Standard operation header comment written for profile, pocket, vcarve, drill and bore operations.
pub(super) fn op_header_comment(
    k: usize,
    kind: OpKind,
    tool: &Tool,
    geo: &ToolGeo,
    units: Units,
) -> String {
    let ku = units.factor();
    let imp = units == Units::Imperial;
    let fl = |v: f64| to_fixed(v / ku, if imp { 4 } else { 3 });
    format!(
        "Operation {}: {}, tool {} {}{}",
        k + 1,
        kind,
        num(fl(tool.dia)),
        units.name(),
        if geo.cone {
            format!(
                ", {} deg",
                num(if tool.angle != 0.0 { tool.angle } else { 60.0 })
            )
        } else {
            String::new()
        }
    )
}
