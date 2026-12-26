//! The explicit computational inputs of one operation: everything a [`super::strategy::Strategy`] may read, resolved once from the
//! expanded project before any operation is prepared, and the only thing [`super::cache::OpKey`] is made from.
//!
//! A strategy never sees `ProjectData`, `Machine`, `LoopData` or `Relief`: it gets an [`OpInput`] made of minimal computational
//! types. [`Contour`] and [`HeightMap`] borrow a shape and the relief model but show only the values a cut depends on (a shape's
//! outline, closed flag, circle and point marks and start point; never its id, name, layer, group or lock); tools are owned copies held
//! to the machine's limits, without the library's notes, colour and unit system; the advice for a too-wide tool gets [`ToolChoice`]s,
//! a name and a diameter; a V-carve's plan and its safety proofs get a [`PlanEnv`] (raw and effective machine travel, holder, stock,
//! clamps, [`MotionEnv`]). An [`OpInput`] is a [`PrepInput`], which the prepare key hashes ([`super::cache::prep_key`]), and the
//! [`PlanEnv`], which the plan key hashes ([`super::cache::plan_key`]), so a value a strategy reads cannot be missing from its
//! stage's key and a value none reads cannot invalidate a cached operation. A typed strategy's `prepare` gets only the [`PrepInput`]
//! (`strategy::TypedStrategy`). An operation's settings and tools are resolved once into [`PrepInput::op`] (`opsettings::resolve`,
//! with `role::ToolRoles` naming the tools), which every strategy reads them from and the prepare key hashes; the authored settings
//! and the tools themselves are not handed out. The source checks `toolpath::tests::strategies_read_only_their_resolved_inputs`
//! and `opsettings::tests::strategies_read_only_resolved_settings` keep strategies from reaching back into the project.
//!
//! Machine limits are applied here, once: [`resolve`] holds every tool it hands out to [`Limits`], and [`held_tool_notes`] words what
//! was held, so the generator never clones the project to hold its library.
use super::accuracy::Budget;
use super::note::{Note, NoteCode};
pub use crate::model::Limits;
use crate::model::{
    Clamp, LoopData, Machine, OpParams, ProjectData, Relief, Stock, Strain, Tool, Units,
};
use crate::motion::{Motion, Rates};
use crate::opkind::OpKind;
use crate::opsettings::{Diag, ResolvedOp};
use serde::ser::{Serialize, SerializeStruct, Serializer};
use std::borrow::Cow;

/// The machine a project is cut on: its own copy (or the default), normalized (`machines::normalize`: no speed or time factor of zero).
pub fn machine_of(data: &ProjectData) -> Machine {
    let mut m = data.machine.clone().unwrap_or_default();
    crate::machines::normalize(&mut m);
    m
}

/// A shape as a cut reads it, and only these values can be read (and are hashed). A legacy shape is borrowed as it is. A native
/// shape (CV2a) is read at the job's motion share ([`Budget::motion`]): at the default accuracy that is the tolerance its
/// points were derived at, so it is borrowed too; at another accuracy its contour is lowered again, once, here.
#[derive(Clone)]
pub struct Contour<'a> {
    l: Cow<'a, LoopData>,
    curve: Option<Curve<'a>>,
}

/// How a native shape was read: its contour, the bound already spent on it (`ce`, mm) and the tolerance its points were lowered at
/// (mm, a Hausdorff bound before micrometre rounding).
#[derive(Clone, Copy, Debug)]
pub struct Curve<'a> {
    pub contour: &'a crate::curve::Contour,
    pub ce: f64,
    pub tol: f64,
}

impl<'a> Contour<'a> {
    /// A shape read as its points, whatever it is (tests, and consumers that need no curve).
    pub fn of(l: &'a LoopData) -> Self {
        Contour {
            l: Cow::Borrowed(l),
            curve: None,
        }
    }

    /// A shape read at `budget`: a native one at its motion share. `Err` when a native shape needs more points than a cut may
    /// hold at it, or `cancel` stopped the lowering.
    pub fn read(l: &'a LoopData, budget: Budget, cancel: &dyn Fn() -> bool) -> Result<Self, Diag> {
        use crate::model::native::{DERIVE_TOL_MM, MAX_SHAPE_POINTS};
        let Some(n) = l.native() else {
            return Ok(Contour::of(l));
        };
        let tol = budget.motion();
        let curve = Some(Curve {
            contour: n.contour(),
            ce: n.error_bound().unwrap_or(0.0),
            tol,
        });
        if tol == DERIVE_TOL_MM {
            return Ok(Contour {
                l: Cow::Borrowed(l),
                curve,
            });
        }
        let limits = crate::curve::LowerLimits {
            max_points: MAX_SHAPE_POINTS,
        };
        let pts = n
            .contour()
            .lower(tol, limits, cancel)
            .and_then(|lo| lo.to_kernel())
            // the same contour was lowered at 0.005 mm when it was derived, so only the work limit or the cancellation stops it
            // here: the share is always a valid tolerance (0.00125 to 0.025 mm), and its points pass `to_kernel` as the derived
            // ones did. A cancelled generation is reported as cancelled, never as this (`prepare_ops` checks first)
            .map_err(|_| Diag::CurveTooFine)?
            .0;
        let mut own = l.clone();
        own.pts = pts;
        Ok(Contour {
            l: Cow::Owned(own),
            curve,
        })
    }

    /// The outline: x, y pairs in µm (`clip::S` units).
    pub fn pts(&self) -> &[i64] {
        &self.l.pts
    }
    pub fn path(&self) -> crate::clip::Path {
        self.l.path()
    }
    pub fn closed(&self) -> bool {
        self.l.closed()
    }
    /// A drill point (only Drill cuts it).
    pub fn is_point(&self) -> bool {
        crate::shapes::is_point(&self.l)
    }
    /// A circle (Drill drills it at its centre without a warning): a drawn circle, or a native shape whose segments are
    /// arcs of one circle ([`circle`](Self::circle)). A native shape of cubics is not one, however round it looks.
    pub fn is_circle(&self) -> bool {
        crate::shapes::is_circle(&self.l) || self.circle().is_some()
    }
    /// A native circle's centre and radius as drawn (mm, [`crate::curve::Contour::circle`]); `None` for a legacy shape, whose circle is fitted to its points.
    pub fn circle(&self) -> Option<([f64; 2], f64)> {
        self.curve.and_then(|c| c.contour.circle())
    }
    /// Bounding box `[x0, y0, x1, y1]` in mm.
    pub fn bbox(&self) -> Option<[f64; 4]> {
        crate::shapes::bbox(&self.l)
    }
    /// The start point placed on the shape (mm), if any.
    pub fn start_point(&self) -> Option<[f64; 2]> {
        self.l
            .start
            .and_then(|f| crate::shapes::point_at_fraction(&self.l, f))
    }
    /// The native curve the points were read from, for a native shape.
    pub fn curve(&self) -> Option<Curve<'a>> {
        self.curve
    }
}

impl Serialize for Contour<'_> {
    /// Exactly what the accessors above read: `c` (closed), `pts`, `cr` (circle), `pt` (point), `start`; for a native shape also
    /// its contour `cv`, its bound `ce` and the tolerance `tol` it was read at (a legacy shape's serialization is unchanged).
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let l = &*self.l;
        let mut st = s.serialize_struct("Contour", if self.curve.is_some() { 8 } else { 5 })?;
        st.serialize_field("c", &l.c)?;
        st.serialize_field("pts", &l.pts)?;
        st.serialize_field("cr", &l.cr.is_some_and(|v| v != 0.0))?;
        st.serialize_field("pt", &l.pt.is_some())?;
        st.serialize_field("start", &l.start)?;
        if let Some(c) = &self.curve {
            st.serialize_field("cv", &crate::model::native::wire(c.contour))?;
            st.serialize_field("ce", &c.ce)?;
            st.serialize_field("tol", &c.tol)?;
        }
        st.end()
    }
}

/// The relief model as a cut reads it: its height map and placement, never its name.
#[derive(Clone, Copy)]
pub struct HeightMap<'a>(&'a Relief);

impl<'a> HeightMap<'a> {
    pub fn of(r: &'a Relief) -> Self {
        HeightMap(r)
    }
    /// Width and height on the stock, mm.
    pub fn size(&self) -> (f64, f64) {
        self.0.size()
    }
    /// Lower-left corner on the stock, mm.
    pub fn x(&self) -> f64 {
        self.0.x
    }
    pub fn y(&self) -> f64 {
        self.0.y
    }
    /// The model's height at its current size, mm.
    pub fn height(&self) -> f64 {
        self.0.zmax * self.0.scale
    }
    /// The height field for a relief cut `depth` deep with `margin_mm` around it.
    pub fn field(&self, depth: f64, margin_mm: f64) -> crate::relief::Field {
        crate::relief::Field::new(self.0, depth, margin_mm)
    }
    /// The picture's tones, for a photo V-carve.
    pub fn tones(&self) -> crate::photo::Tones {
        crate::photo::Tones::new(self.0)
    }
}

impl Serialize for HeightMap<'_> {
    /// Everything but the name (`hm` is the height map itself).
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let r = self.0;
        let mut st = s.serialize_struct("HeightMap", 9)?;
        st.serialize_field("nx", &r.nx)?;
        st.serialize_field("ny", &r.ny)?;
        st.serialize_field("res", &r.res)?;
        st.serialize_field("zmax", &r.zmax)?;
        st.serialize_field("x", &r.x)?;
        st.serialize_field("y", &r.y)?;
        st.serialize_field("scale", &r.scale)?;
        st.serialize_field("edge", &r.edge)?;
        st.serialize_field("hm", &*r.hm)?;
        st.end()
    }
}

/// A library tool the advice for a too-wide tool may name.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ToolChoice {
    pub name: String,
    pub dia: f64,
}

/// The tools an operation references: held to the machine's limits, before the operation's own custom feeds.
#[derive(Clone, Default, serde::Serialize)]
pub struct OpTools {
    pub main: Option<Tool>,
    pub second: Option<Tool>,
    pub detail: Option<Tool>,
}

/// A tool as a cut uses it: held to `limits`, without what only the library shows (its notes, colour and unit system).
pub fn cut_tool(t: &Tool, limits: &Limits) -> Tool {
    let mut h = limits.hold(t);
    h.notes.clear();
    h.color = None;
    h.sys.clear();
    h
}

/// The project and machine values every operation shares: the stock's size, the job's safe height, the machine's limits.
/// Work zero, the WCS, the rapid rate and the post are the emitter's and the post's, never a strategy's.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct OpEnv {
    /// Stock width, height and thickness, mm.
    pub stock_w: f64,
    pub stock_h: f64,
    pub stock_t: f64,
    /// The job's safe height above Z0, mm.
    pub safe: f64,
    pub limits: Limits,
}

impl OpEnv {
    pub fn new(stock: &Stock, safe: f64, machine: &Machine) -> Self {
        Self {
            stock_w: stock.w,
            stock_h: stock.h,
            stock_t: stock.t,
            safe,
            limits: machine.limits(),
        }
    }
    pub fn of(data: &ProjectData, machine: &Machine) -> Self {
        Self::new(&data.stock, data.job.safe, machine)
    }
}

/// The machine copy as the project holds it, before `machines::normalize` fills in defaults. Planning must never take a default
/// filled in by normalization for a known machine: a missing, zero or non-finite travel here makes the machine's travel unknown.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct RawMachine {
    /// X, Y and Z travel, mm, exactly as entered (zero, negative or non-finite included).
    pub travel: [f64; 3],
    pub holder_on: bool,
    pub holder: Option<f64>,
}

fn serialize_opt_motion<S: serde::Serializer>(
    motion: &Option<Motion>,
    s: S,
) -> Result<S::Ok, S::Error> {
    #[derive(serde::Serialize)]
    struct MotionWire {
        accel: [f64; 3],
        junction: f64,
    }
    serde::Serialize::serialize(
        &motion.map(|Motion { accel, junction }| MotionWire { accel, junction }),
        s,
    )
}

/// The machine's motion as a plan's time estimate reads it: the effective values of `Machine::rates` and `Machine::motion` (the same
/// motion model the emitter and `motion::retime` use), the rapid rate and the time correction factor.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct MotionEnv {
    /// Rapid rate, mm/min (normalized).
    pub rapid: f64,
    /// Time correction factor (normalized).
    pub tsc: f64,
    /// Top speed of each axis (`rate`, `rate_y`, `rate_z`), mm/min; infinite where there is none.
    rates: Rates,
    /// Acceleration per axis and junction deviation, when the machine has an acceleration set.
    #[serde(serialize_with = "serialize_opt_motion")]
    motion: Option<Motion>,
}

impl MotionEnv {
    pub fn of(m: &Machine) -> Self {
        Self {
            rapid: m.rapid,
            tsc: m.tsc,
            rates: m.rates(),
            motion: m.motion(),
        }
    }
    pub fn rates(&self) -> Rates {
        self.rates
    }
    pub fn motion(&self) -> Option<Motion> {
        self.motion
    }
}

/// What planning and its safety proofs read beyond [`OpEnv`]: the machine's travel (raw and effective), the tool holder, the stock
/// the job is mounted on, the clamps and the motion model. Resolved only for the kinds that read it ([`reads_plan_env`]: V-carve), for
/// which `Strategy::plan` and the post arc guard read it; `Strategy::prepare` never does.
///
/// It is not part of the prepare key ([`super::cache::prep_key`]): its own serialization is the plan key ([`super::cache::plan_key`]),
/// so a clamp, holder, travel or motion edit re-plans the operation while its prepared geometry stays cached.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PlanEnv {
    /// The project's own machine copy, before normalization; `None` when no machine is selected (travel then unknown, even though
    /// the effective values below hold normalization's defaults).
    pub raw: Option<RawMachine>,
    /// Effective (normalized) X, Y and Z travel, mm.
    pub travel: [f64; 3],
    /// The holder check is on.
    pub holder_on: bool,
    /// Holder diameter, mm (`None`: not known).
    pub holder: Option<f64>,
    /// Stock width, height and thickness, mm.
    pub stock: [f64; 3],
    /// Every clamp, as entered (validity is the planner's to judge).
    pub clamps: Vec<Clamp>,
    pub motion: MotionEnv,
}

impl PlanEnv {
    /// `machine` is `data`'s machine normalized ([`machine_of`]); the raw copy is read from `data.machine`.
    pub fn of(data: &ProjectData, machine: &Machine) -> Self {
        Self {
            raw: data.machine.as_ref().map(|m| RawMachine {
                travel: [m.x, m.y, m.z],
                holder_on: m.holder_on,
                holder: m.holder,
            }),
            travel: [machine.x, machine.y, machine.z],
            holder_on: machine.holder_on,
            holder: machine.holder,
            stock: [data.stock.w, data.stock.h, data.stock.t],
            clamps: data.clamps.clone(),
            motion: MotionEnv::of(machine),
        }
    }
}

/// The kinds whose plan reads a [`PlanEnv`] (and whose program the post arc guard checks).
pub fn reads_plan_env(kind: OpKind) -> bool {
    kind == OpKind::VCarve
}

/// Everything a strategy reads for one operation, built by [`resolve`]. Every value a strategy reads is in a key: `prep` in the
/// prepare key, `plan` in the plan key. The values of `prep` read as this input's own (`input.shapes`).
pub struct OpInput<'a> {
    /// What preparing the operation reads (its plan reads it too).
    pub prep: PrepInput<'a>,
    /// What the plan and its safety proofs read beyond `prep`, for the kinds that read it ([`reads_plan_env`]). The plan key hashes
    /// it on its own ([`super::cache::plan_key`]), so it never invalidates prepared geometry.
    pub plan: Option<PlanEnv>,
}

impl<'a> std::ops::Deref for OpInput<'a> {
    type Target = PrepInput<'a>;
    fn deref(&self) -> &PrepInput<'a> {
        &self.prep
    }
}

/// Everything a strategy's `prepare` may read for one operation. Its serialization, which names every field, is the
/// prepare key ([`super::cache::prep_key`]).
pub struct PrepInput<'a> {
    /// The operation's index (its notes and comments say "Op k+1").
    pub k: usize,
    /// The operation's kind: which strategy cuts it.
    pub kind: OpKind,
    /// Manual tabs, resolved to points on their shapes (mm). `None`: evenly spaced tabs; `Some(vec![])`: manual placement with no tab
    /// placed on a shape this operation cuts.
    pub manual_tabs: Option<Vec<[f64; 2]>>,
    /// The shapes this operation cuts, in project order.
    pub shapes: Vec<Contour<'a>>,
    /// For Pocket and Profile inside: the library tools of the main tool's kind (flat, ball…) with a diameter, in library order, for the
    /// "your … fits" advice when the tool is too wide. Empty for every other kind.
    pub alternatives: Vec<ToolChoice>,
    /// The relief model, for Relief and Photo operations only.
    pub relief: Option<HeightMap<'a>>,
    pub env: OpEnv,
    pub units: Units,
    /// The operation's settings and tools as the cut uses them (`opsettings::resolve` of its authored settings, the tools of its
    /// roles held to the machine's limits, and `env`), or why it cannot be cut. Read it through [`PrepInput::resolved`]. The authored
    /// settings themselves are not here: the layers and manual tabs they name are resolved into `shapes` and `manual_tabs`, and the
    /// preset link is only a name.
    pub op: Result<ResolvedOp, Vec<Diag>>,
}

impl Serialize for PrepInput<'_> {
    /// The prepare key's values ([`super::cache::prep_key`]): every field. The operation is keyed by its resolved
    /// settings `op` (or the reasons it cannot be cut), so a setting its kind does not use, or a tool none of its roles names, keeps
    /// its key.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // no `..`: a new field does not compile until it is keyed here
        let PrepInput {
            k,
            kind,
            op,
            manual_tabs,
            shapes,
            alternatives,
            relief,
            env,
            units,
        } = self;
        let mut st = s.serialize_struct("PrepInput", 9)?;
        st.serialize_field("k", k)?;
        st.serialize_field("kind", kind)?;
        st.serialize_field("op", op)?;
        st.serialize_field("manual_tabs", manual_tabs)?;
        st.serialize_field("shapes", shapes)?;
        st.serialize_field("alternatives", alternatives)?;
        st.serialize_field("relief", relief)?;
        st.serialize_field("env", env)?;
        st.serialize_field("units", &(*units == Units::Imperial))?;
        st.end()
    }
}

impl PrepInput<'_> {
    /// The resolved settings, or the first reason the operation cannot be cut, as its error.
    pub fn resolved(&self) -> Result<&ResolvedOp, super::oppath::GenError> {
        match &self.op {
            Ok(op) => Ok(op),
            Err(diags) => Err(match diags.first() {
                Some(d) => diag_note(*d, self.k).into(),
                None => super::oppath::GenError::internal(format!(
                    "internal: Op {}: unresolved settings",
                    self.k + 1
                )),
            }),
        }
    }
}

/// The diagnostic of a reason an operation's settings cannot be cut: its code, and the tool or setting the fix is made in. The
/// sentence is `Diag::text`'s, unchanged.
pub fn diag_note(d: Diag, k: usize) -> super::note::Note {
    use super::note::{Note, NoteCode};
    use crate::opkind::Setting;
    use crate::role::ToolRole;
    let code = match d {
        Diag::NoPen => NoteCode::NoPen,
        Diag::NotAPen => NoteCode::NotAPen,
        Diag::PenSpeeds => NoteCode::PenSpeeds,
        Diag::NoTool => NoteCode::NoTool,
        Diag::PenCannotCut => NoteCode::PenCannotCut,
        Diag::CutValues | Diag::Depth => NoteCode::CutValues,
        Diag::CurveTooFine => NoteCode::CurveAccuracy,
    };
    let n = Note::error(code, d.text(k)).op(k);
    match d {
        // the tool's own numbers: edited in the tool library, reached from the operation's tool
        Diag::PenSpeeds => n.tool(ToolRole::Main, None),
        // the tool's diameter, pass depth, speeds or feeds: the operation's main tool (its role and the operation name it, so no id
        // is kept: it would be in every prepare key)
        Diag::CutValues => n.tool(ToolRole::Main, None),
        // the operation's own depth, as a relief's refusal names it
        Diag::Depth => n.setting(Setting::Depth),
        // the job accuracy, not the operation, is what makes the curve too fine
        Diag::CurveTooFine => n,
        _ => n.setting(Setting::Tool),
    }
}

/// The library tools the advice for a too-wide tool may name (see [`PrepInput::alternatives`]).
fn alternatives(kind: OpKind, main: Option<&Tool>, library: &[Tool]) -> Vec<ToolChoice> {
    match main {
        Some(m) if matches!(kind, OpKind::Pocket | OpKind::Inside) => library
            .iter()
            .filter(|t| t.shape == m.shape && t.dia > 0.0)
            .map(|t| ToolChoice {
                name: t.name.clone(),
                dia: t.dia,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether `l` is a drill point of operation `id` that this one cannot cut and a Drill does: nothing is left out then.
pub(crate) fn drilled_by_another(
    data: &ProjectData,
    l: &LoopData,
    id: crate::ids::OperationId,
) -> bool {
    let drill = |o: &&crate::model::Operation| o.p.kind == OpKind::Drill && l.uses_operation(o.id);
    crate::shapes::is_point(l)
        && !data.ops.iter().filter(drill).any(|o| o.id == id)
        && data.ops.iter().any(|o| drill(&o))
}

/// Resolves operation `k` of `data` (already expanded by `expand::cutting`), holding its tools to `env.limits`; `plan` is cloned
/// into the kinds that read it. `None` when there is no operation `k`.
pub fn resolve<'a>(
    data: &'a ProjectData,
    env: OpEnv,
    plan: &PlanEnv,
    k: usize,
    units: Units,
    read: &Reading,
) -> Option<OpInput<'a>> {
    let o = data.ops.get(k)?;
    let find = |id: &str| data.tools.iter().find(|t| t.id == id);
    let held = |t: Option<&Tool>| t.map(|t| cut_tool(t, &env.limits));
    let roles = o.p.roles();
    let main = find(roles.main);
    let tools = OpTools {
        main: held(main),
        second: held(roles.second.id().and_then(find)),
        detail: held(roles.detail.and_then(find)),
    };
    let manual_tabs = o.p.tab_pts.as_ref().map(|tp| {
        tp.iter()
            .filter_map(|t| crate::shapes::tab_resolve(&data.loops, o.id, t).map(|r| r.0))
            .collect()
    });
    let mut op = crate::opsettings::resolve(&o.p, &tools, &env);
    let mut shapes = Vec::new();
    let mine = |l: &&LoopData| l.uses_operation(o.id) && !drilled_by_another(data, l, o.id);
    for l in data.loops.iter().filter(mine) {
        match Contour::read(l, read.budget, read.cancel) {
            Ok(c) => shapes.push(c),
            Err(d) => {
                // the operation cannot be cut: its other reasons, then this one, as its error
                let mut diags = op.err().unwrap_or_default();
                diags.push(d);
                op = Err(diags);
                shapes.push(Contour::of(l));
            }
        }
    }
    Some(OpInput {
        prep: PrepInput {
            k,
            kind: o.p.kind,
            manual_tabs,
            shapes,
            alternatives: alternatives(o.p.kind, main, &data.tools),
            relief: if matches!(o.p.kind, OpKind::Relief | OpKind::Photo) {
                data.relief.as_ref().map(HeightMap::of)
            } else {
                None
            },
            env,
            units,
            op,
        },
        plan: reads_plan_env(o.p.kind).then(|| plan.clone()),
    })
}

/// How the shapes of an operation are read: at the job accuracy's motion share, stopping when `cancel` says so.
pub struct Reading<'c> {
    pub budget: Budget,
    pub cancel: &'c dyn Fn() -> bool,
}

impl Reading<'static> {
    /// At `budget`, never cancelled (fingerprints and tests).
    pub fn at(budget: Budget) -> Self {
        Reading {
            budget,
            cancel: &|| false,
        }
    }
}

/// Resolves every operation of `data` once, in order (see [`resolve`]).
pub fn resolve_all<'a>(
    data: &'a ProjectData,
    env: OpEnv,
    plan: &PlanEnv,
    units: Units,
    read: &Reading,
) -> Vec<OpInput<'a>> {
    (0..data.ops.len())
        .filter_map(|k| resolve(data, env, plan, k, units, read))
        .collect()
}

/// One note for each library tool an operation uses whose spindle speed, feed or plunge `limits` hold (library order; values in
/// `units`): a warning when that is hard on the tool. Empty when the machine has no limits.
pub fn held_tool_notes(data: &ProjectData, limits: &Limits, units: Units) -> Vec<Note> {
    use crate::i18n::{tr, tr_f};
    if *limits == Limits::default() {
        return Vec::new();
    }
    let used = serde_json::to_string(&data.ops).unwrap_or_default();
    let mut notes = Vec::new();
    for t in &data.tools {
        let held = limits.held(t, units);
        if held.what.is_empty() || !used.contains(&format!("\"{}\"", t.id)) {
            continue;
        }
        let name = if t.name.is_empty() {
            tr("Tool")
        } else {
            &t.name
        };
        let args: [(&str, &dyn std::fmt::Display); 3] = [
            ("tool", &name),
            ("what", &held.what),
            (
                "advice",
                &held.strain.map(Strain::advice).unwrap_or_default(),
            ),
        ];
        let text = if held.strain.is_some() {
            tr_f(
                "⚠ {tool}: the machine's limits change it to {what}. {advice}",
                &args,
            )
        } else {
            tr_f("{tool}: the machine's limits change it to {what}.", &args)
        };
        notes.push(Note::signed(text).code(NoteCode::MachineLimits));
    }
    notes
}

/// How deep a relief operation cuts: what was typed in, or else the model's height at its current size (never more than the stock is
/// thick). For the window, which has the whole project; a strategy reads the same from its [`OpInput`].
pub fn relief_depth(data: &ProjectData, p: &OpParams) -> f64 {
    super::strategy::relief::depth_of(
        data.relief.as_ref().map(HeightMap::of),
        data.stock.t,
        p.d_man.then_some(p.depth),
        p.depth,
    )
}

#[cfg(test)]
mod motion_env_tests {
    use super::*;

    #[test]
    fn motion_env_serializes_motion_fields_stably() {
        let mut m = Machine::default();
        let none_json = serde_json::to_string(&MotionEnv::of(&m)).unwrap();
        assert!(none_json.contains("\"motion\":null"), "{none_json}");

        m.accel = Some(200.0);
        m.accel_z = Some(50.0);
        m.junction = Some(0.02);
        let some_json = serde_json::to_string(&MotionEnv::of(&m)).unwrap();
        assert!(
            some_json.contains("\"motion\":{\"accel\":[200.0,200.0,50.0],\"junction\":0.02}"),
            "{some_json}"
        );
    }
}

#[cfg(test)]
mod tests;
