//! Per-operation strategies: each operation kind prepares position-free geometry and plans an `OpPath`.
use super::note::{Note, NoteCode, Unit};
use super::oppath::{Cancel, GenError, OpPath};
use super::plan::{finish_depths, OpCtx};
use super::{no_shapes_note, num, to_fixed, TabMark, ToolGeo};
use crate::clip::{self, Path};
use crate::i18n::tr_f;
use crate::model::{Tool, Units};
use crate::modes::CutDir;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{Clearing, Corners, KindSettings, WallSettings};
use crate::role::ToolRole;
use std::any::Any;
use std::sync::Arc;

pub(super) mod bore;
pub(super) mod chamfer;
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
    pub notes: Vec<Note>,
    pub inner: Arc<dyn Any + Send + Sync>,
    /// Estimated heap size in bytes, used for the LRU cache budget.
    pub bytes: usize,
}

impl Prepared {
    pub(super) fn new<T: Any + Send + Sync>(
        notes: Vec<Note>,
        inner: T,
        payload_bytes: usize,
    ) -> Self {
        let nbytes: usize = notes.iter().map(|n| n.text.len() + 24).sum();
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

/// The tools an operation's path names by role (`Item::Tool { role, .. }`), after its custom feeds and speeds, each paired with
/// an optional fixed decimal count for the tool-change prompt's diameter (`None`: the output unit's default).
#[derive(Clone, Debug, Default)]
pub struct ResolvedTools([Option<(Tool, Option<usize>)>; 3]);

impl ResolvedTools {
    /// Only the operation's tool, with the output unit's decimals.
    pub fn main(tool: Tool) -> Self {
        Self::default().with(ToolRole::Main, tool, None)
    }
    /// These tools with `tool` in `role` (and `dec` decimals for its diameter in the tool-change prompt).
    pub fn with(mut self, role: ToolRole, tool: Tool, dec: Option<usize>) -> Self {
        self.set(role, tool, dec);
        self
    }
    pub fn set(&mut self, role: ToolRole, tool: Tool, dec: Option<usize>) {
        self.0[role.index()] = Some((tool, dec));
    }
    /// The tool in `role`, if the path names one there.
    pub fn get(&self, role: ToolRole) -> Option<&(Tool, Option<usize>)> {
        self.0[role.index()].as_ref()
    }
    /// `f` of the tool in each role, in role order ([`ToolRole::index`]).
    pub fn map<T>(&self, mut f: impl FnMut(&Tool) -> T) -> [Option<T>; 3] {
        ToolRole::ALL.map(|role| self.get(role).map(|(t, _)| f(t)))
    }
}

/// Position-dependent output of `Strategy::plan`, ready for the emitter.
pub struct Planned {
    pub path: OpPath,
    pub tools: ResolvedTools,
    pub notes: Vec<Note>,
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
            tools: ResolvedTools::default(),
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
        let notes: usize = self.notes.iter().map(|n| n.text.len() + 24).sum();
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
    &chamfer::Chamfer,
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
///
/// Reads the operation's settings only from its resolved settings (`OpInput::resolved`): the common cutting settings of every
/// kind, and the walls, tabs and clearing of a Profile or a Pocket.
pub(super) fn prepare_cut<'a>(
    input: &OpInput<'a>,
    kind: OpKind,
    custom_which: &str,
    notes: &mut Vec<Note>,
) -> Result<Option<CutSetup<'a>>, GenError> {
    prepare_cut_to(input, kind, custom_which, None, notes)
}

/// [`prepare_cut`] whose passes go no deeper than `cap` when it is a positive depth (a V-carve's flat depth, which its own
/// strategy reads), mm.
pub(super) fn prepare_cut_to<'a>(
    input: &OpInput<'a>,
    kind: OpKind,
    custom_which: &str,
    cap: Option<f64>,
    notes: &mut Vec<Note>,
) -> Result<Option<CutSetup<'a>>, GenError> {
    let (env, k) = (&input.env, input.k);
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
            notes.push(points_skipped_note(k, &pre, n - mine.len()));
        }
    }
    if mine.is_empty() {
        notes.push(
            Note::of_op(k, no_shapes_note(k))
                .code(NoteCode::NoShapes)
                .setting(Setting::Shapes),
        );
        return Ok(None);
    }
    // the tool, its checks and this operation's own feeds and speeds (held to the machine's limits like the tool's), resolved once
    let op = input.resolved()?;
    let cut = op.cut().ok_or_else(|| {
        GenError::internal(format!(
            "internal: Op {}: no cutting settings for {kind}",
            k + 1
        ))
    })?;
    custom_feeds_note(&cut.held, notes, k, custom_which, Some(&cut.tool.id));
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
        notes.push(depth_exceeds_note(
            k,
            tr_f("⚠ {pre}depth exceeds stock thickness.", &[("pre", &pre)]),
            depth,
            env.stock_t,
        ));
    }
    // drilling and boring go by each shape's own circle; the union of the shapes (slow when there are many) is not needed
    let region = if matches!(kind, OpKind::Drill | OpKind::Bore) {
        Vec::new()
    } else {
        clip::simplify_even_odd(&closed)
    };
    if kind != OpKind::Online && kind != OpKind::Drill && !open.is_empty() {
        notes.push(open_skipped_note(k, &pre, open.len()));
    }

    let requested_pd = cut.pass;
    let (pass_target, pd) = if kind == OpKind::VCarve {
        (
            depth
                .min(geo.z_full)
                .min(cap.filter(|v| *v > 1e-6).unwrap_or(depth)),
            requested_pd.min(pd),
        )
    } else {
        (depth, requested_pd)
    };
    let nz = (pass_target / pd - 1e-9).ceil() as usize;
    // a pass depth of a thousandth of the depth would write millions of passes (and run the computer out of memory)
    if nz > 5000 {
        return Err(too_many_passes(tr_f("Operation {n}: a pass depth of {v2} {un} for a depth of {v3} {un2} would take {nz} passes; raise the pass depth.", &[("n", &(k + 1)), ("v2", &num(pd / ku)), ("un", &un), ("v3", &num(fl(pass_target))), ("un2", &un), ("nz", &nz)]), pd, pass_target, nz));
    }
    let zs: Vec<f64> = (0..nz)
        .map(|i| -(pass_target / nz as f64) * (i as f64 + 1.0))
        .collect();
    // a Profile's and a Pocket's own settings; every other cutting kind has none of them
    let (wall, tabs, lead, clearing) = match &op.kind {
        KindSettings::Profile(_, s) => (Some(&s.wall), s.tabs.as_ref(), s.lead, None),
        KindSettings::Pocket(_, s) => (Some(&s.wall), None, 0.0, Some(&s.clearing)),
        _ => (None, None, 0.0, None),
    };
    let wall = wall.unwrap_or(&WallSettings::NONE);
    // the finishing pass of the walls (when there is one) only takes a thin layer: it may go deeper per step than the passes before it
    let (fz, fz_limited) =
        finish_depths(&zs, tool.flute, wall.finish.as_ref().and_then(|f| f.step));
    let tabs_req = tabs.is_some(); // open paths on a line are cut without tabs
    let tab_h = tabs.map_or(0.0, |t| t.height);
    let tabs_on = tabs_req && tab_h > 0.0 && tab_h < depth - 1e-6;
    let (adapt, so) = match clearing {
        Some(Clearing::Adaptive { stepover }) => (true, *stepover),
        _ => (false, so),
    };
    let ctx = OpCtx {
        kind,
        dia,
        so,
        adapt,
        plunge,
        feed,
        ramp: cut.ramp,
        rev: (kind == OpKind::Inside || kind == OpKind::Pocket || kind == OpKind::VCarve)
            != (cut.dir == CutDir::Conventional),
        helix: wall.helix.as_ref().map(|h| (h.dia_pct, h.angle)),
        z0,
        sz,
        zs: zs.clone(),
        tabs_on,
        ztab: -(depth - tab_h),
        tab_w: tabs.map_or(5.0, |t| t.width),
        tab_n: tabs.map_or(4.0, |t| t.count),
        lead,
        slow: wall.slow,
        troch: match clearing {
            Some(Clearing::Trochoidal { step_pct }) => Some((dia * 0.2, dia * step_pct / 100.0)),
            _ => None,
        },
        corners: wall.corners.map(|c| match c {
            Corners::Dogbone => super::dressup::CornerRelief::Dogbone,
            Corners::TBone => super::dressup::CornerRelief::TBone,
        }),
        // the shares of the job accuracy are equal (CV0), so the tolerance native shapes were read at is the kernel share too
        kern: mine
            .iter()
            .filter_map(|c| c.curve().map(|v| v.tol))
            .reduce(f64::min),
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

/// The note that the machine's limits held an operation's custom feeds and speeds (`what`, as words), when they held any. `which`
/// names the tool in the sentence: empty or `V-bit`/`finishing` for the main tool, `flat end mill`/`roughing` for the second; the
/// note names that tool's role and `id`, and the custom feeds row (`Custom2` for a relief's roughing tool).
pub(super) fn custom_feeds_note(
    what: &str,
    notes: &mut Vec<Note>,
    k: usize,
    which: &str,
    id: Option<&str>,
) {
    if !what.is_empty() {
        let pre = format!("Op {}: ", k + 1);
        let who = if which.is_empty() {
            String::new()
        } else {
            format!(" ({which})")
        };
        let (role, setting) = match which {
            // the Custom row also holds the flat end mill's feeds (`custom2` of a two-tool kind)
            "flat end mill" => (ToolRole::Second, Setting::Custom),
            "roughing" => (ToolRole::Second, Setting::Custom2),
            _ => (ToolRole::Main, Setting::Custom),
        };
        let n = Note::of_op(
            k,
            tr_f(
                "⚠ {pre}Custom feeds and speeds{who} held to the machine's limits: {what}.",
                &[("pre", &pre), ("who", &who), ("what", &what)],
            ), // the sign first, like every warning note
        )
        .code(NoteCode::CustomFeedsHeld)
        .tool(role, id)
        .setting(setting);
        notes.push(n);
    }
}

/// `{pre}{n} drill point(s) skipped: only Drill operations use points.`
pub(super) fn points_skipped_note(k: usize, pre: &str, n: usize) -> Note {
    Note::of_op(
        k,
        tr_f(
            "{pre}{n} drill point(s) skipped: only Drill operations use points.",
            &[("pre", &pre), ("n", &n)],
        ),
    )
    .code(NoteCode::PointsSkipped)
    .setting(Setting::Shapes)
    .value("points", n as f64, Unit::Count)
}

/// `{pre}{n} open path(s) skipped.`
pub(super) fn open_skipped_note(k: usize, pre: &str, n: usize) -> Note {
    Note::of_op(
        k,
        tr_f(
            "{pre}{n} open path(s) skipped.",
            &[("pre", &pre), ("n", &n)],
        ),
    )
    .code(NoteCode::OpenPathsSkipped)
    .setting(Setting::Shapes)
    .value("paths", n as f64, Unit::Count)
}

/// The depth-exceeds-stock note (`text` is that sentence), with the depth and the stock thickness, mm.
pub(super) fn depth_exceeds_note(k: usize, text: String, depth: f64, stock: f64) -> Note {
    Note::of_op(k, text)
        .code(NoteCode::DepthExceedsStock)
        .setting(Setting::Depth)
        .value("depth", depth, Unit::Mm)
        .value("stock", stock, Unit::Mm)
}

/// The too-many-passes failure (`text` is its sentence): the pass depth and depth, mm, and the passes.
pub(super) fn too_many_passes(text: String, pass: f64, depth: f64, passes: usize) -> GenError {
    Note::error(NoteCode::TooManyPasses, text)
        .setting(Setting::PassDepth)
        .value("pass", pass, Unit::Mm)
        .value("depth", depth, Unit::Mm)
        .value("passes", passes as f64, Unit::Count)
        .into()
}

/// `{pre}no toolpath (tool too large?).`
pub(super) fn no_toolpath_note(k: usize, pre: &str, tool: &Tool) -> Note {
    Note::of_op(
        k,
        tr_f("{pre}no toolpath (tool too large?).", &[("pre", &pre)]),
    )
    .code(NoteCode::OpNoToolpath)
    .setting(Setting::Tool)
    .tool(ToolRole::Main, Some(&tool.id))
    .value("diameter", tool.dia, Unit::Mm)
}

/// `{pre}{label}: walls are sloped, with the top edge on the line.` (a cone tool on a Profile or a Pocket).
pub(super) fn cone_walls_note(k: usize, pre: &str, geo: &ToolGeo, tool: &Tool) -> Note {
    Note::of_op(
        k,
        tr_f(
            "{pre}{label}: walls are sloped, with the top edge on the line.",
            &[
                ("pre", &pre),
                ("label", &crate::i18n::tr_dyn(geo.shape.label())),
            ],
        ),
    )
    .code(NoteCode::ConeSlopedWalls)
    .setting(Setting::Tool)
    .tool(ToolRole::Main, Some(&tool.id))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A path names its tools by role: each role holds its own tool, and an empty role none.
    #[test]
    fn resolved_tools_are_found_by_role() {
        let tool = |dia: f64| Tool {
            dia,
            ..crate::shapes::blank_project().data.tools[0].clone()
        };
        let none = ResolvedTools::default();
        assert!(ToolRole::ALL.iter().all(|r| none.get(*r).is_none()));
        let mut t = ResolvedTools::main(tool(1.0)).with(ToolRole::Detail, tool(3.0), Some(4));
        assert_eq!(
            t.get(ToolRole::Main).map(|(t, d)| (t.dia, *d)),
            Some((1.0, None))
        );
        assert!(t.get(ToolRole::Second).is_none());
        assert_eq!(
            t.get(ToolRole::Detail).map(|(t, d)| (t.dia, *d)),
            Some((3.0, Some(4)))
        );
        t.set(ToolRole::Second, tool(2.0), None);
        assert_eq!(t.map(|t| t.dia), [Some(1.0), Some(2.0), Some(3.0)]);
    }
}
