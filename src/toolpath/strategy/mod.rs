//! Per-operation strategies: each operation kind prepares position-free geometry and plans an `OpPath`.
use super::dressup::Loops;
use super::note::{Note, NoteCode, Unit};
use super::oppath::{Cancel, GenError, OpPath};
use super::plan::{finish_depths, reversed, OpCtx, PlanTool};
use super::{no_shapes_note, num, to_fixed, ShapeKind, TabMark, ToolGeo};
use crate::clip::{self, Path};
use crate::i18n::{tr, tr_f, tr_nf};
use crate::model::{Held, Strain, Tool, Units};
use crate::modes::CutDir;
use crate::opkind::{OpKind, Setting};
use crate::opsettings::{Clearing, KindSettings, WallSettings};
use crate::role::ToolRole;
use std::any::Any;
use std::marker::PhantomData;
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

pub use super::input::{OpInput, PrepInput};

/// The most passes a depth is cut in. A pass depth that needs more is refused.
pub(super) const MAX_PASSES: usize = 5000;

/// Expensive, position-free output of `Strategy::prepare` (cached per operation key).
pub struct Prepared {
    pub notes: Vec<Note>,
    pub inner: Arc<dyn Any + Send + Sync>,
    /// Estimated heap size in bytes, used for the LRU cache budget.
    pub bytes: usize,
}

impl Prepared {
    /// For the strategies not yet a [`TypedStrategy`]; those go through [`Prepared::of`].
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

    /// The stored form of what the strategy `S` prepared: its state is marked as `S`'s.
    fn of<S: TypedStrategy>(p: PreparedState<S::Prepared>) -> Self {
        let owned = OwnedState::<S> {
            state: p.state,
            strategy: PhantomData,
        };
        Self::new(p.notes, owned, p.bytes)
    }

    /// The state `S` prepared, or `None` when this was not prepared by `S`, even when its state has the same type.
    fn state_of<S: TypedStrategy>(&self) -> Option<&S::Prepared> {
        self.inner.downcast_ref::<OwnedState<S>>().map(|o| &o.state)
    }
}

/// What a [`TypedStrategy`] prepared.
struct PreparedState<T> {
    notes: Vec<Note>,
    state: T,
    /// Estimated heap size of `state` in bytes, for the cache budget (the notes are counted by [`Prepared::new`]).
    bytes: usize,
}

impl<T> PreparedState<T> {
    fn new(notes: Vec<Note>, state: T, bytes: usize) -> Self {
        Self {
            notes,
            state,
            bytes,
        }
    }
}

/// A prepared state as it is stored: its type names the strategy that made it.
struct OwnedState<S: TypedStrategy> {
    state: S::Prepared,
    strategy: PhantomData<fn() -> S>,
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

/// A [`Strategy`] whose prepared state has a type of its own. Every one is a [`Strategy`] through the adapter below, which stores the
/// state and hands it back to the strategy that made it, so neither `prepare` nor `plan` sees an erased value.
///
/// `prepare` gets only the [`PrepInput`], which the prepare key is made of: a planning value ([`OpInput::plan`]) is out of its reach.
trait TypedStrategy: Send + Sync + 'static {
    /// The expensive, position-free output of `prepare`, shared by every plan made from it.
    type Prepared: Send + Sync + 'static;
    /// See [`Strategy::kinds`].
    fn kinds(&self) -> &'static [OpKind];
    /// See [`Strategy::prepare`].
    fn prepare(
        &self,
        input: &PrepInput,
        cancel: &Cancel,
    ) -> Result<PreparedState<Self::Prepared>, GenError>;
    /// See [`Strategy::plan`].
    fn plan(
        &self,
        prepared: &Self::Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError>;
}

/// The adapter between typed strategies and the registry and cache: the only place a prepared state is erased and recovered.
impl<S: TypedStrategy> Strategy for S {
    fn kinds(&self) -> &'static [OpKind] {
        TypedStrategy::kinds(self)
    }

    fn prepare(&self, input: &OpInput, cancel: &Cancel) -> Result<Prepared, GenError> {
        TypedStrategy::prepare(self, &input.prep, cancel).map(Prepared::of::<S>)
    }

    fn plan(
        &self,
        prep: &Prepared,
        input: &OpInput,
        from: [f64; 3],
        cancel: &Cancel,
    ) -> Result<Planned, GenError> {
        let state = prep.state_of::<S>().ok_or_else(|| {
            GenError::internal(format!(
                "internal: Op {}: the prepared state is not from the {} strategy",
                input.k + 1,
                input.kind
            ))
        })?;
        TypedStrategy::plan(self, state, input, from, cancel)
    }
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
    /// The cut goes through the stock.
    pub(super) through: bool,
    pub(super) tabs_on: bool,
    pub(super) ctx: OpCtx,
}

/// The radius of the loops that open a slot (trochoidal and adaptive clearing), a share of the tool's diameter.
const LOOP: f64 = 0.2;
/// The most a loop steps on where adaptive clearing opens a wall, % of the tool's diameter.
const OPENING_STEP: f64 = 15.0;

/// Runs the shared shape, tool, contour and depth checks for a cutting operation.
/// Returns `Ok(None)` when the operation has no shapes after filtering (the note has been pushed).
///
/// Reads the operation's settings only from its resolved settings (`PrepInput::resolved`): the common cutting settings of every
/// kind, and the walls, tabs and clearing of a Profile or a Pocket.
pub(super) fn prepare_cut<'a>(
    input: &PrepInput<'a>,
    kind: OpKind,
    custom_which: &str,
    notes: &mut Vec<Note>,
) -> Result<Option<CutSetup<'a>>, GenError> {
    prepare_cut_to(input, kind, custom_which, None, notes)
}

/// [`prepare_cut`] whose passes go no deeper than `cap` when it is a positive depth (a V-carve's flat depth, which its own
/// strategy reads), mm.
pub(super) fn prepare_cut_to<'a>(
    input: &PrepInput<'a>,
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
    if !matches!(kind, OpKind::Drill | OpKind::Bore) {
        notes.extend(flat_point_note(k, &pre, &geo, &tool, ku));
    }
    let rr = dia / 2.0;
    // In-place duplicates remain separate editable objects, but an identical closed contour must be cut once.
    // Feeding it twice to the even-odd region would cancel it (and duplicate on-line profile cuts).
    let mut seen_closed = std::collections::HashSet::new();
    let mut doubles = 0;
    let closed: Vec<Path> = mine
        .iter()
        .filter(|l| l.closed() && l.pts().len() / 2 > 2)
        .filter(|l| {
            let new = seen_closed.insert(crate::outlines::key(l.pts()));
            doubles += usize::from(!new);
            new
        })
        .map(|l| l.path())
        .collect();
    // Drill and Bore go by each circle's centre and say so themselves
    if !matches!(kind, OpKind::Drill | OpKind::Bore) {
        if doubles > 0 {
            notes.push(
                Note::of_op(
                    k,
                    tr_nf(
                        doubles as u64,
                        "{pre}{n} outline is drawn twice in the same place: it is cut once.",
                        "{pre}{n} outlines are drawn twice in the same place: they are cut once.",
                        &[("pre", &pre)],
                    ),
                )
                .code(NoteCode::DoubleOutline)
                .setting(Setting::Shapes)
                .value("count", doubles as f64, Unit::Count),
            );
        }
        let near = crate::outlines::near_doubles(&closed);
        if let Some(at) = near.first() {
            let args: [(&str, &dyn std::fmt::Display); 4] = [
                ("pre", &pre),
                ("x", &num(fl(at[0]))),
                ("y", &num(fl(at[1]))),
                ("un", &un),
            ];
            // On the line follows each of them; anything else takes what lies between them for the shape
            let text = if kind == OpKind::Online {
                tr_nf(
                    near.len() as u64,
                    "⚠ {pre}{n} outline lies almost on top of another one near {x}, {y} {un}: both are cut. Delete one of them.",
                    "⚠ {pre}{n} outlines lie almost on top of another one, first near {x}, {y} {un}: all are cut. Delete one of each pair.",
                    &args,
                )
            } else {
                tr_nf(
                    near.len() as u64,
                    "⚠ {pre}{n} outline lies almost on top of another one near {x}, {y} {un}: the tool can cut into the part. Delete one of them.",
                    "⚠ {pre}{n} outlines lie almost on top of another one, first near {x}, {y} {un}: the tool can cut into the part. Delete one of each pair.",
                    &args,
                )
            };
            notes.push(
                Note::of_op(k, text)
                    .code(NoteCode::NearDoubleOutline)
                    .setting(Setting::Shapes)
                    .at([at[0], at[1], 0.0])
                    .value("count", near.len() as f64, Unit::Count),
            );
        }
    }
    let open: Vec<Path> = mine
        .iter()
        .filter(|l| !l.closed())
        .map(|l| l.path())
        .collect();
    notes.extend(depth_exceeds_note(k, depth, env.stock_t, input.units));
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
    if nz > MAX_PASSES {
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
    if fz.len() > MAX_PASSES {
        let step = depth / fz.len() as f64;
        return Err(
            passes_refused(k, input.units, Setting::FinishPass, step, depth, fz.len()).into(),
        );
    }
    let tabs_req = tabs.is_some(); // open paths on a line are cut without tabs
    let tab_h = tabs.map_or(0.0, |t| t.height);
    let tabs_on = tabs_req && tab_h > 0.0 && tab_h < depth - 1e-6;
    let (adapt, so) = match clearing {
        Some(Clearing::Adaptive { stepover }) => (true, *stepover),
        _ => (false, so),
    };
    let loops = |step: f64| {
        Some(Loops {
            r: dia * LOOP,
            adv: dia * step / 100.0,
            ccw: cut.dir != CutDir::Conventional,
        })
    };
    let ctx = OpCtx {
        tool: PlanTool {
            op: k,
            role: ToolRole::Main,
            id: tool.id.clone(),
            setting: Setting::Tool,
        },
        kind,
        dia,
        so,
        adapt,
        plunge,
        feed,
        ramp: cut.ramp,
        // on the line the part is taken to be inside the shape, as for a cut round its outside
        rev: reversed(
            cut.dir,
            !matches!(kind, OpKind::Inside | OpKind::Pocket | OpKind::VCarve),
        ),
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
            Some(Clearing::Trochoidal { step_pct }) => loops(*step_pct),
            // the slot along the wall is opened with loops, each a light stepover further on: with a larger one the cutter would be in the
            // wood over most of its front again
            Some(Clearing::Adaptive { stepover }) => loops(stepover.min(OPENING_STEP)),
            _ => None,
        },
        corners: wall.corners.map(Into::into),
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
        through: depth >= env.stock_t - 0.01,
        tabs_on,
        ctx,
    }))
}

/// The note that the machine's limits held an operation's custom feeds and speeds (`what`, as words), when they held any. `which`
/// names the tool in the sentence: empty or `V-bit`/`finishing` for the main tool, `flat end mill`/`roughing` for the second; the
/// note names that tool's role and `id`, and the custom feeds row (`Custom2` for a relief's roughing tool).
pub(super) fn custom_feeds_note(
    held: &Held,
    notes: &mut Vec<Note>,
    k: usize,
    which: &str,
    id: Option<&str>,
) {
    if !held.what.is_empty() {
        let pre = format!("Op {}: ", k + 1);
        let name = match which {
            "V-bit" => tr("V-bit"),
            "flat end mill" => tr("flat end mill"),
            "finishing" => tr("finishing"),
            "roughing" => tr("roughing"),
            other => other,
        };
        let who = if name.is_empty() {
            String::new()
        } else {
            format!(" ({name})")
        };
        let (role, setting) = match which {
            // the Custom row also holds the flat end mill's feeds (`custom2` of a two-tool kind)
            "flat end mill" => (ToolRole::Second, Setting::Custom),
            "roughing" => (ToolRole::Second, Setting::Custom2),
            _ => (ToolRole::Main, Setting::Custom),
        };
        let args: [(&str, &dyn std::fmt::Display); 4] = [
            ("pre", &pre),
            ("who", &who),
            ("what", &held.what),
            (
                "advice",
                &held.strain.map(Strain::advice).unwrap_or_default(),
            ),
        ];
        let text = if held.strain.is_some() {
            tr_f(
                "⚠ {pre}the machine's limits change the custom feeds and speeds{who}: {what}. {advice}",
                &args,
            )
        } else {
            tr_f(
                "{pre}the machine's limits change the custom feeds and speeds{who}: {what}.",
                &args,
            )
        };
        let n = Note::of_op(k, text)
            .code(NoteCode::CustomFeedsHeld)
            .tool(role, id)
            .setting(setting);
        notes.push(n);
    }
}

/// Drill points that an operation other than a Drill leaves out.
pub(super) fn points_skipped_note(k: usize, pre: &str, n: usize) -> Note {
    Note::of_op(
        k,
        tr_nf(
            n as u64,
            "⚠ {pre}{n} drill point is left out: only a Drill operation uses points.",
            "⚠ {pre}{n} drill points are left out: only a Drill operation uses points.",
            &[("pre", &pre)],
        ),
    )
    .code(NoteCode::PointsSkipped)
    .setting(Setting::Shapes)
    .value("points", n as f64, Unit::Count)
}

/// Holding tabs `height` mm high that a cut `depth` mm deep leaves out altogether, and why. Whether that lets something come loose
/// (`needed`) only the whole job tells: `left_out` asks it once every operation is known.
pub(super) fn tabs_skipped_note(
    k: usize,
    height: f64,
    depth: f64,
    through: bool,
    needed: bool,
) -> Note {
    let args: [(&str, &dyn std::fmt::Display); 1] = [("pre", &format!("Op {}: ", k + 1))];
    let text = match (needed, height > 0.0) {
        (true, true) => tr_f("⚠ {pre}the holding tabs are left out, because they are as high as the cut is deep, or higher. Make them lower.", &args),
        (true, false) => tr_f("⚠ {pre}the holding tabs are left out, because they have no height. Make them higher.", &args),
        (false, _) if through => tr_f("{pre}the holding tabs are left out: nothing that needs them comes loose.", &args),
        (false, true) => tr_f("{pre}the holding tabs are left out: the cut is not deep enough for them, and does not go through the stock.", &args),
        (false, false) => tr_f("{pre}the holding tabs are left out, because they have no height.", &args),
    };
    Note::of_op(k, text)
        .code(NoteCode::TabsSkipped)
        .setting(Setting::TabHeight)
        .value("height", height, Unit::Mm)
        .value("depth", depth, Unit::Mm)
}

/// Open shapes in an operation that needs closed ones, in the words the drawing's check has for them.
pub(super) fn open_skipped_note(k: usize, pre: &str, n: usize) -> Note {
    Note::of_op(
        k,
        tr_nf(
            n as u64,
            "⚠ {pre}{n} open shape is left out: only closed shapes are cut here. Close it, or cut it with Profile on the line.",
            "⚠ {pre}{n} open shapes are left out: only closed shapes are cut here. Close them, or cut them with Profile on the line.",
            &[("pre", &pre)],
        ),
    )
    .code(NoteCode::OpenPathsSkipped)
    .setting(Setting::Shapes)
    .value("paths", n as f64, Unit::Count)
}

/// The note of an operation set so deep that it can cut into the table under a stock of `stock` mm. The depth of a V-carve or a
/// relief is only its limit, so the note does not say that it does.
pub(super) fn depth_exceeds_note(k: usize, depth: f64, stock: f64, units: Units) -> Option<Note> {
    if !crate::checks::into_table(depth, stock) {
        return None;
    }
    let dec = if units == Units::Imperial { 4 } else { 2 };
    let fl = |v: f64| num(to_fixed(v / units.factor(), dec));
    let text = tr_f(
        "⚠ {pre}the depth ({d} {un}) is more than the stock is thick ({t} {un}): the tool can cut into the table. Reduce the depth.",
        &[
            ("pre", &format!("Op {}: ", k + 1)),
            ("d", &fl(depth)),
            ("t", &fl(stock)),
            ("un", &units.name()),
        ],
    );
    let note = Note::of_op(k, text)
        .code(NoteCode::DepthExceedsStock)
        .setting(Setting::Depth)
        .value("depth", depth, Unit::Mm)
        .value("stock", stock, Unit::Mm);
    Some(note)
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

/// The number of equal passes of at most `pass` mm that reach `depth` mm with the second tool `tool`, or the too-many-passes refusal.
/// A cut in fewer, deeper passes than asked would overload that tool, and millions of passes run the computer out of memory.
pub(super) fn second_tool_passes(
    k: usize,
    units: Units,
    tool: &Tool,
    setting: Setting,
    pass: f64,
    depth: f64,
) -> Result<usize, GenError> {
    let n = (depth / pass - 1e-9).ceil().max(1.0) as usize;
    if n <= MAX_PASSES {
        return Ok(n);
    }
    Err(passes_refused(k, units, setting, pass, depth, n)
        .tool(ToolRole::Second, Some(&tool.id))
        .into())
}

/// The refusal of `n` passes of `pass` mm for a depth of `depth` mm; `setting` is where the pass depth is set.
fn passes_refused(
    k: usize,
    units: Units,
    setting: Setting,
    pass: f64,
    depth: f64,
    n: usize,
) -> Note {
    let (ku, un) = (units.factor(), units.name());
    let v2 = num(to_fixed(pass / ku, 6));
    let v3 = num(to_fixed(depth / ku, 4));
    Note::error(NoteCode::TooManyPasses, tr_f("Operation {n}: a pass depth of {v2} {un} for a depth of {v3} {un2} would take {nz} passes; raise the pass depth.", &[("n", &(k + 1)), ("v2", &v2), ("un", &un), ("v3", &v3), ("un2", &un), ("nz", &n)]))
        .setting(setting)
        .value("pass", pass, Unit::Mm)
        .value("depth", depth, Unit::Mm)
        .value("passes", n as f64, Unit::Count)
}

/// The diameter of `tool` in `units`, for a sentence.
pub(super) fn tool_width(tool: &Tool, units: Units) -> String {
    let dec = if units == Units::Imperial { 4 } else { 2 };
    num(to_fixed(tool.dia / units.factor(), dec))
}

/// Whether the closed shapes of an operation cancel each other.
pub(super) fn no_area(closed: &[Path], region: &[Path]) -> bool {
    region.is_empty() && !closed.is_empty()
}

/// An operation that cuts nothing because its closed shapes cancel each other ([`no_area`]).
pub(super) fn no_area_note(k: usize, pre: &str) -> Note {
    Note::of_op(
        k,
        tr_f(
            "⚠ {pre}nothing is cut, because its closed shapes enclose no area. Look for two outlines on top of each other.",
            &[("pre", &pre)],
        ),
    )
    .code(NoteCode::OpNoToolpath)
    .setting(Setting::Shapes)
}

/// An operation that cuts nothing, when nothing better is known about why.
pub(super) fn no_toolpath_note(k: usize, pre: &str, tool: &Tool, units: Units) -> Note {
    Note::of_op(
        k,
        tr_f(
            "⚠ {pre}nothing is cut. The {v} {un} tool may be too large for its shapes.",
            &[
                ("pre", &pre),
                ("v", &tool_width(tool, units)),
                ("un", &units.name()),
            ],
        ),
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

/// The note of a V-bit or engraving bit with a tip radius: the tip counts as round, but such bits are also sold with a flat point of
/// that half width, which cuts wider. `None` for a sharp tip and for a tapered ball nose, whose tip is a ball.
fn flat_point_note(k: usize, pre: &str, geo: &ToolGeo, tool: &Tool, ku: f64) -> Option<Note> {
    if geo.rt <= 0.0 || !matches!(geo.shape, ShapeKind::VBit | ShapeKind::Engrave) {
        return None;
    }
    // the flank of the flat point is this far outside the one that touches the ball
    let wider = geo.rt * (1.0 + geo.tn - geo.tn.hypot(1.0));
    // an engraving bit's fine tip makes no difference that shows
    if geo.rt < 0.1 {
        return None;
    }
    let (un, dec) = if ku == 1.0 { ("mm", 2) } else { ("in", 3) };
    let fl = |v: f64| num(to_fixed(v / ku, dec));
    Some(
        Note::of_op(
            k,
            tr_f(
                "{pre}the tip of this bit counts as round. If it has a flat point, the walls come out {v} {un} wider on each side, and thin lines up to {r} {un}.",
                &[("pre", &pre), ("v", &fl(wider)), ("r", &fl(geo.rt)), ("un", &un)],
            ),
        )
        .code(NoteCode::FlatPointWider)
        .setting(Setting::Tool)
        .tool(ToolRole::Main, Some(&tool.id))
        .value("wider", wider, Unit::Mm)
        .value("tip", geo.rt, Unit::Mm),
    )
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

    /// Two strategies whose prepared states have the same type.
    struct One;
    struct Two;
    macro_rules! counts {
        ($s:ty) => {
            impl TypedStrategy for $s {
                type Prepared = usize;
                fn kinds(&self) -> &'static [OpKind] {
                    &[]
                }
                fn prepare(
                    &self,
                    input: &PrepInput,
                    _: &Cancel,
                ) -> Result<PreparedState<usize>, GenError> {
                    let notes = vec![Note::of_op(input.k, "four".into())];
                    Ok(PreparedState::new(notes, input.shapes.len(), 1000))
                }
                fn plan(
                    &self,
                    prepared: &usize,
                    _: &OpInput,
                    from: [f64; 3],
                    _: &Cancel,
                ) -> Result<Planned, GenError> {
                    assert_eq!(*prepared, 1);
                    Ok(Planned::empty(from))
                }
            }
        };
    }
    counts!(One);
    counts!(Two);

    /// A drill operation (0) and a pocket with a Corners tool (1), each on a square of its own.
    fn drill_and_pocket() -> crate::model::ProjectData {
        let mut d = crate::shapes::blank_project().data;
        let flats: Vec<_> = d.tools.iter().filter(|t| t.shape == "flat").collect();
        let (wide, narrow) = (
            flats.iter().max_by(|a, b| a.dia.total_cmp(&b.dia)).unwrap(),
            flats.iter().min_by(|a, b| a.dia.total_cmp(&b.dia)).unwrap(),
        );
        assert!(narrow.dia < wide.dia);
        let mut drill = crate::shapes::default_op_params(&wide.id);
        drill.kind = OpKind::Drill;
        let mut pocket = crate::shapes::default_op_params(&wide.id);
        pocket.kind = OpKind::Pocket;
        pocket.rest = Some(narrow.id.clone());
        for (n, p) in [(1, drill), (2, pocket)] {
            let id = crate::ids::OperationId::from_wire(n);
            d.ops.push(crate::model::Operation {
                name: String::new(),
                id: id.unwrap(),
                p,
            });
            let x = 50.0 * n as f64;
            let mut l = crate::shapes::new_rect([x, 10.0], [x + 40.0, 50.0], 0.0, id);
            l.id = crate::ids::ObjectId::from_wire(n as u64);
            d.loops.push(l);
        }
        d
    }

    fn inputs(d: &crate::model::ProjectData) -> Vec<OpInput<'_>> {
        use crate::toolpath::input::{machine_of, resolve_all, OpEnv, PlanEnv, Reading};
        let m = machine_of(d);
        resolve_all(
            d,
            OpEnv::of(d, &m),
            &PlanEnv::of(d, &m),
            Units::Metric,
            &Reading::at(Default::default()),
        )
    }

    /// A prepared state goes only to the strategy that made it: another one's is an internal error naming the operation, also when
    /// both states have the same type, and never an empty or wrong toolpath.
    #[test]
    fn a_prepared_state_of_another_strategy_is_refused() {
        let d = drill_and_pocket();
        let inputs = inputs(&d);
        let (never, from) = (Cancel::never(), [0.0, 0.0, 5.0]);
        let refused = |s: &dyn Strategy, prep: &Prepared, input: &OpInput| {
            let e = s.plan(prep, input, from, &never).err().expect("refused");
            let n = e.note().expect("a failure");
            assert_eq!(n.code, NoteCode::Internal, "{}", n.text);
            let op = format!("Op {}: ", input.k + 1);
            assert!(n.text.contains(&op), "{}", n.text);
        };
        let (one, two): (&dyn Strategy, &dyn Strategy) = (&One, &Two);
        let prep = one.prepare(&inputs[0], &never).unwrap();
        assert!(one.plan(&prep, &inputs[0], from, &never).is_ok());
        refused(two, &prep, &inputs[0]);

        let of = |kind| find(kind, 0).unwrap();
        for (k, own, other) in [
            (0, OpKind::Drill, OpKind::Pocket),
            (1, OpKind::Pocket, OpKind::Drill),
        ] {
            let prep = of(own).prepare(&inputs[k], &never).unwrap();
            let planned = of(own).plan(&prep, &inputs[k], from, &never).unwrap();
            assert!(planned.produced, "{own}");
            refused(of(other), &prep, &inputs[k]);
            // the state of a strategy without the adapter
            let untyped = Prepared::new(Vec::new(), 1usize, 0);
            refused(of(own), &untyped, &inputs[k]);
        }
    }

    /// The cache budget counts a typed state as it does any other: its own bytes, the notes and a fixed part.
    #[test]
    fn a_typed_state_is_counted_with_its_notes() {
        let d = drill_and_pocket();
        let prep = Strategy::prepare(&One, &inputs(&d)[0], &Cancel::never()).unwrap();
        assert_eq!(prep.bytes, 256 + ("four".len() + 24) + 1000);
        assert_eq!(
            prep.bytes,
            Prepared::new(prep.notes.clone(), 1usize, 1000).bytes
        );
    }
}
