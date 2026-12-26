//! Resolved operation settings: the effective values an operation is cut with, worked out once from its user-authored
//! [`OpParams`], its tools and the job ([`resolve`]) and handed to its strategy in `toolpath::input::OpInput::op`.
//!
//! [`OpParams`] stays the one stored and edited form (model plan, K4): it keeps what the user typed, `None` for "the default" and
//! the values of settings the kind does not use. A [`ResolvedOp`] holds what those mean for a cut: defaults filled in, limits and
//! clamps applied, the operation's custom feeds applied to its tool, every kind-exclusive value under its own [`KindSettings`]. It
//! is never stored and never written back.
//!
//! Ported so far: Draw ([`DrawSettings`]) and Drill ([`CommonCutSettings`], the values `prepare_cut` reads for every cutting kind,
//! plus [`DrillSettings`]) in Ext 7b; Profile ([`ProfileSettings`]) and Pocket ([`PocketSettings`]), which share how their walls
//! are cut ([`WallSettings`]), then V-carve ([`VCarveSettings`]), Inlay and Plug ([`InlaySettings`]), Relief
//! ([`ReliefSettings`]), Photo ([`PhotoSettings`]), Flute ([`FluteSettings`]) and Bore ([`BoreSettings`]) in Ext 7c: every
//! kind. Every strategy reads its settings and tools only through its [`ResolvedOp`]
//! (`opsettings::tests::strategies_read_only_resolved_settings`).
//!
//! [`resolve`] is a function of its three arguments only. The operation's prepare key (`toolpath::cache::prep_key`) hashes the
//! [`ResolvedOp`] in place of those arguments' operation settings and tools, so a value the kind does not use does not invalidate
//! it. It is called only by
//! `toolpath::input::resolve`, once per operation and generation (`opsettings::tests::settings_are_resolved_once`).
use crate::i18n::tr_f;
use crate::model::{CustomFeeds, Held, Limits, OpParams, Tool, Units};
use crate::modes::CutDir;
use crate::opkind::OpKind;
use crate::role::Second;
use crate::toolpath::input::{OpEnv, OpTools};
use serde::Serialize;

mod flute;
mod inlay;
mod relief;
pub use flute::FluteSettings;
pub use inlay::{InlayMill, InlaySettings, PlugSettings};
pub use relief::{
    Heights, Lines, PhotoSettings, ReliefDetail, ReliefFinish, ReliefRough, ReliefSettings,
    RoughMill, StockSize,
};

/// How far (mm) the lowest move of an air cut stays above the stock, at least.
pub const AIR_GAP: f64 = 2.0;

/// How far above the stock an air cut runs: 10 mm, or more when the operation is deeper than that, so that even its lowest move
/// stays [`AIR_GAP`] above the stock.
pub fn air_lift(depth: f64) -> f64 {
    10.0_f64.max(depth + AIR_GAP)
}

/// `tool` with an operation's custom feeds and speeds, held to the machine's limits, and what the limits held of them (the strategy
/// words the note).
pub fn custom_feeds(cf: &CustomFeeds, tool: &Tool, limits: &Limits) -> (Tool, Held) {
    let asked = cf.apply(tool);
    (limits.hold(&asked), limits.held(&asked, Units::Metric))
}

/// An operation's settings as a cut uses them. Serialized into the operation's prepare key in place of its authored settings and
/// tools.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedOp {
    pub common: CommonSettings,
    pub kind: KindSettings,
}

/// What every kind has, with the same meaning in each.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommonSettings {
    pub op_kind: OpKind,
    /// The total depth below the top of the stock (*Pen down* for Draw), mm, as entered.
    pub depth: f64,
    /// The operation runs in the air: its own air-cut flag, or the job's.
    pub air: bool,
    /// Stop the program after the operation with this message (empty: the standard one); `None`: no pause.
    pub pause: Option<String>,
}

/// The kind-exclusive settings of an operation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum KindSettings {
    Draw(Box<DrawSettings>),
    Drill(Box<CommonCutSettings>, DrillSettings),
    /// Outside, Inside and On line.
    Profile(Box<CommonCutSettings>, Box<ProfileSettings>),
    Pocket(Box<CommonCutSettings>, Box<PocketSettings>),
    VCarve(Box<CommonCutSettings>, Box<VCarveSettings>),
    /// Inlay pocket and inlay plug.
    Inlay(Box<CommonCutSettings>, Box<InlaySettings>),
    Bore(Box<CommonCutSettings>, BoreSettings),
    Chamfer(Box<CommonCutSettings>, ChamferSettings),
    Relief(Box<ReliefSettings>),
    Photo(Box<PhotoSettings>),
    Flute(Box<FluteSettings>),
}

/// What `prepare_cut` reads for every cutting kind.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CommonCutSettings {
    /// The main tool, held to the machine's limits, with the operation's custom feeds and speeds applied and held again.
    pub tool: Tool,
    /// What the machine's limits held of the custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    /// The top of the stock as the cut sees it: 0, or [`air_lift`] above it for an air cut, mm.
    pub z0: f64,
    /// The operation's safe height: the job's, above `z0`, mm.
    pub safe_z: f64,
    /// The depth per pass asked for (a drill's peck): the operation's own when positive, else the tool's, mm. A V-carve takes no
    /// more than its tool allows (`prepare_cut`).
    pub pass: f64,
    /// Ramp into the cut instead of plunging, where the path allows it.
    pub ramp: bool,
    /// Which way the cutter goes round a shape (any `dir` but `conv` climbs, [`CutDir::of`]).
    pub dir: CutDir,
}

/// How a Profile (outside or inside) or a Pocket cuts its walls. A profile on the line has none of these: every value is off.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WallSettings {
    /// The relief cut into the walls' sharp inside corners; `None`: the tool leaves them round.
    pub corners: Option<Corners>,
    /// Stock left on the walls by the depth passes and cut away by a finishing pass; `None`: the walls are cut to size at once.
    pub finish: Option<WallFinish>,
    /// Enter with a helix where there is room.
    pub helix: Option<Helix>,
    /// The feed in tight corners, as a fraction of the normal feed: the operation's percentage when between 0 and 100, else 0 (no
    /// slowing).
    pub slow: f64,
}

/// The relief in a wall's sharp inside corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Corners {
    Dogbone,
    /// Into the longer of the two walls.
    TBone,
    /// Into the shorter of the two walls: beside a tenon that is the tenon itself, so the part it goes through hides the relief.
    TBoneShort,
}

impl Corners {
    /// The project file's value; anything else is none.
    pub fn parse(s: Option<&str>) -> Option<Self> {
        match s {
            Some("dogbone") => Some(Self::Dogbone),
            Some("tbone") => Some(Self::TBone),
            Some("tbone-short") => Some(Self::TBoneShort),
            _ => None,
        }
    }
}

/// Stock left on the walls for a finishing pass.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WallFinish {
    /// How much is left, mm: the operation's (positive) value, at most 2 mm.
    pub leave: f64,
    /// The finishing pass's step down as entered: `None` follows the depth passes (one pass when the tool's cut length reaches the
    /// bottom), a positive value steps down at most that far (and no further than the tool's cut length), any other value takes
    /// the full depth at once (`toolpath::plan::finish_depths`).
    pub step: Option<f64>,
}

/// A helical entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Helix {
    /// The circle's diameter, % of the tool: the operation's when positive, else 100; 20 to 400.
    pub dia_pct: f64,
    /// The steepest descent, degrees: the operation's when positive, else 3; 0.5 to 45.
    pub angle: f64,
}

/// A Profile operation's own settings beside its [`CommonCutSettings`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProfileSettings {
    pub wall: WallSettings,
    /// Holding tabs, when asked for; whether they fit under the depth is the strategy's to say.
    pub tabs: Option<TabSettings>,
    /// The radius of the lead-in and lead-out arcs, mm, outside and inside: the operation's when positive, else 0 (none).
    pub lead: f64,
    /// How far, beyond 1.5 tool radii and 2 mm, a start point placed on a shape may be from the cut and still start it: the stock
    /// to leave as entered (not held to 2 mm, and also on the line), never negative, mm.
    pub start_slack: f64,
}

/// A profile's holding tabs. Where they go (evenly spaced, or the manual tabs resolved into `OpInput::manual_tabs`) is not here.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TabSettings {
    /// How high a tab stands above the bottom of the cut, mm (default 2).
    pub height: f64,
    /// The length of a tab along the cut, mm (default 5).
    pub width: f64,
    /// How many tabs on each shape (default 4; rounded, at least 1, fewer when the shape is short).
    pub count: f64,
}

/// A Pocket operation's own settings beside its [`CommonCutSettings`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PocketSettings {
    pub wall: WallSettings,
    pub clearing: Clearing,
    /// The cleanup tool for the corners and narrow parts (`ToolRoles`' [`crate::role::Second::Rest`]), when one is chosen.
    pub rest: Option<RestTool>,
}

/// How a pocket clears its inside.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Clearing {
    /// Offset rings with the tool's stepover.
    Rings,
    /// Rings with their corners rounded, at this stepover (% of the tool): the operation's when positive, else 12; 2 to 40.
    Adaptive { stepover: f64 },
    /// Trochoidal loops: each moves on this far, % of the tool (the operation's when positive, else 20; 3 to 60).
    Trochoidal { step_pct: f64 },
}

/// A pocket's cleanup tool, held to the machine's limits (it has no custom feeds).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum RestTool {
    /// The chosen tool is not in the tool list (a note says so).
    Missing,
    Tool(Box<Tool>),
}

/// A V-carve operation's own settings beside its [`CommonCutSettings`] (whose `pass` the V-carve holds to its tool's pass depth).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VCarveSettings {
    /// The flat depth: the V-bit carves no deeper and leaves a flat floor there, mm; `None` when not positive (the carve follows
    /// the shape down to the depth).
    pub flat: Option<f64>,
    /// The flat end mill chosen to clear the floor ("Clear with", `ToolRoles`' [`crate::role::Second::Clear`]), when one is.
    pub clear: Option<FlatClearing>,
    /// The highest cusp the V-bit may leave on a sharp V-bit's flat floor, mm: the operation's when positive; `None`: the default
    /// quality.
    pub floor_cusp: Option<f64>,
}

/// A V-carve's flat end mill and whether it can clear the floor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum FlatClearing {
    /// No flat depth is set: the end mill is chosen but the V-bit cuts everything (a note says so).
    Idle,
    /// The chosen end mill is not in the tool list: the V-bit clears the floor.
    Missing,
    /// The chosen tool is not a flat end mill, or its diameter, stepover, feeds or pass depth are not positive (checked before the
    /// operation's own feeds for it): the V-bit clears the floor.
    Unfit,
    Mill(Box<FlatMill>),
}

/// The flat end mill that clears a V-carve's floor before the V-bit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FlatMill {
    /// The end mill, held to the machine's limits, with the operation's custom feeds and speeds for it applied and held again.
    pub tool: Tool,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    /// Its depth per pass: the operation's clearing pass when positive, else its pass depth when positive, else the end mill's;
    /// never more than the end mill's, mm (`OpParams::vcarve_clear_pass`).
    pub pass: f64,
    /// Stock it leaves at the edge of the floor for the V-bit to finish, mm: the operation's when positive, else 0.
    pub wall_stock: f64,
}

/// A Draw operation's settings, effective values only (the user-authored `Option`s stay in [`OpParams`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrawSettings {
    /// The pen, held to the machine's limits (Draw has no custom feeds).
    pub pen: Tool,
    /// The paper as the pen sees it: 0, or [`air_lift`] above it for an air run, mm.
    pub z0: f64,
    /// The operation's safe height: the job's, above `z0`, mm.
    pub safe_z: f64,
    /// How far below `z0` the pen goes down (never above it), mm.
    pub pen_down: f64,
    /// How far above `z0` the pen travels between strokes: the operation's when positive, else 2 mm; never above the safe height
    /// (nor under 0.1 mm), mm.
    pub lift: f64,
    pub hatch: Option<HatchSettings>,
    /// Join the next stroke without lifting when it starts within this distance, mm (0: always lift).
    pub join: f64,
    /// How many times the drawing is gone over, 1 to 20.
    pub repeat: u32,
    /// Seconds the pen rests after going down, at most 30; `None`: no rest.
    pub dwell: Option<f64>,
}

/// How a Draw operation fills its closed shapes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HatchSettings {
    /// Direction of the lines, degrees counter-clockwise from the X axis.
    pub angle: f64,
    /// Distance between the lines: the operation's when positive, else the pen's line width; never under 0.05 mm.
    pub gap: f64,
    /// A second set of lines at right angles.
    pub cross: bool,
    /// Also draw the outline of every shape.
    pub outline: bool,
}

/// A Bore operation's own settings beside its [`CommonCutSettings`] (whose `pass` sets its depth passes).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BoreSettings {
    /// The helix's steepest descent, degrees: the operation's when positive, else 3; 0.5 to 45.
    pub angle: f64,
}

/// A Chamfer operation's own settings beside its [`CommonCutSettings`] (whose `pass` sets its depth passes).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChamferSettings {
    /// How far the chamfer reaches in from the edge on the top face, mm (the operation's depth field).
    pub width: f64,
    /// The inside of the shapes (a hole, a cut-out); else their outside.
    pub inside: bool,
    /// How much deeper than the chamfer the tip goes, mm, 0 to `opkind::MAX_OVERRUN`; `None`: automatic (`opkind::AUTO_OVERRUN`
    /// where the tool, the stock and the shape leave room).
    pub overrun: Option<f64>,
    /// The stock's thickness, mm: the tip stays inside it.
    pub stock: f64,
}

/// The height of a chamfer `width` wide cut by the flank of the cone `geo`, sharp tip: `width / tan(half angle)`, mm.
pub fn chamfer_height(geo: &crate::toolpath::ToolGeo, width: f64) -> f64 {
    if geo.tn > 0.0 {
        width / geo.tn
    } else {
        width
    }
}

/// A Drill operation's own settings beside its [`CommonCutSettings`] (whose `pass` is the peck).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DrillSettings {
    /// How far above `z0` the drill lifts to move between holes: the job's safe height, at most 1 mm.
    pub hop: f64,
}

/// Why an operation's settings cannot be cut. The strategy reports the first one, after its own checks of the shapes (an operation
/// without shapes is a note, not an error).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Diag {
    /// Draw without a pen.
    NoPen,
    /// Draw with a tool that is not a pen.
    NotAPen,
    /// A pen without a draw speed or a pen-down speed.
    PenSpeeds,
    /// A cutting operation without a tool.
    NoTool,
    /// A cutting operation with a pen.
    PenCannotCut,
    /// A cutting tool's diameter, pass depth, stepover, feed or plunge that is not a positive number (after the operation's custom
    /// feeds).
    CutValues,
    /// An operation depth that is not a positive number.
    Depth,
    /// A native shape the operation cuts needs more points than a cut may hold at the job accuracy (`toolpath::accuracy`).
    CurveTooFine,
}

impl Diag {
    /// The message, for operation index `k` (shown as `k + 1`).
    pub fn text(self, k: usize) -> String {
        let n = [("n", &(k + 1) as &dyn std::fmt::Display)];
        match self {
            Diag::NoPen => tr_f("Operation {n}: choose a pen (Manage… to create one)", &n),
            Diag::NotAPen => tr_f(
                "Operation {n}: Draw needs a pen or marker; choose one in Manage… (type: Pen / marker)",
                &n,
            ),
            Diag::PenSpeeds => tr_f(
                "Operation {n}: check the pen's draw speed and pen-down speed",
                &n,
            ),
            Diag::NoTool => tr_f("Operation {n}: choose a tool (Manage… to create one)", &n),
            Diag::PenCannotCut => tr_f(
                "Operation {n}: a pen only draws; use a Draw operation for it, or choose a cutting tool",
                &n,
            ),
            Diag::CutValues => tr_f("Operation {n}: check tool, depth and feed values", &n),
            Diag::Depth => tr_f("Operation {n}: check the depth", &n),
            Diag::CurveTooFine => tr_f(
                "Operation {n}: a curve needs too many points at the job accuracy; choose a coarser accuracy",
                &n,
            ),
        }
    }
}

/// Resolves an operation's settings for a cut: `p` as authored, `tools` already held to `env.limits`
/// (`toolpath::input::cut_tool`). Every [`Diag`] that applies, in the order the strategy reports them, when it cannot be cut.
pub fn resolve(p: &OpParams, tools: &OpTools, env: &OpEnv) -> Result<ResolvedOp, Vec<Diag>> {
    let depth = p.effective_depth(env.stock_t);
    let common = CommonSettings {
        op_kind: p.kind,
        depth,
        air: p.air,
        pause: p.pause.clone(),
    };
    // A Plug's end mill cuts the plug free through the whole stock, deeper than its V depth: lift above that.
    let deepest = match p.kind {
        OpKind::Plug => depth.max(env.stock_t),
        // a Chamfer's depth is its height, from its width and the tool's angle, and the overrun below it
        OpKind::Chamfer => tools.main.as_ref().map_or(depth, |t| {
            chamfer_height(&crate::toolpath::ToolGeo::new(t), depth) + crate::opkind::MAX_OVERRUN
        }),
        _ => depth,
    };
    let z0 = if common.air { air_lift(deepest) } else { 0.0 };
    let kind = match p.kind {
        OpKind::Draw => KindSettings::Draw(Box::new(draw(p, tools, env, z0)?)),
        OpKind::Drill => KindSettings::Drill(
            Box::new(cut(p, tools, env, depth, z0)?),
            DrillSettings {
                hop: env.safe.min(1.0),
            },
        ),
        OpKind::Outside | OpKind::Inside | OpKind::Online => KindSettings::Profile(
            Box::new(cut(p, tools, env, depth, z0)?),
            Box::new(profile(p)),
        ),
        OpKind::Pocket => {
            let c = cut(p, tools, env, depth, z0)?;
            let pocket = pocket(p, tools);
            KindSettings::Pocket(Box::new(c), Box::new(pocket))
        }
        OpKind::VCarve => {
            let c = cut(p, tools, env, depth, z0)?;
            KindSettings::VCarve(Box::new(c), Box::new(vcarve(p, tools, env)))
        }
        OpKind::Inlay | OpKind::Plug => {
            let c = cut(p, tools, env, depth, z0)?;
            let inlay = inlay::resolve(p, &c.tool, tools, env);
            KindSettings::Inlay(Box::new(c), Box::new(inlay))
        }
        OpKind::Bore => KindSettings::Bore(
            Box::new(cut(p, tools, env, depth, z0)?),
            BoreSettings {
                angle: p
                    .helix_a
                    .filter(|v| *v > 0.0)
                    .unwrap_or(3.0)
                    .clamp(0.5, 45.0),
            },
        ),
        OpKind::Chamfer => KindSettings::Chamfer(
            Box::new(cut(p, tools, env, depth, z0)?),
            ChamferSettings {
                width: p.depth,
                inside: crate::opkind::chamfer_inside(p),
                overrun: p
                    .overrun
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(0.0, crate::opkind::MAX_OVERRUN)),
                stock: env.stock_t,
            },
        ),
        OpKind::Relief => KindSettings::Relief(Box::new(relief::relief(p, tools, env, &common))),
        OpKind::Photo => KindSettings::Photo(Box::new(relief::photo(p, tools, env, &common))),
        OpKind::Flute => KindSettings::Flute(Box::new(flute::resolve(p, tools, env, &common)?)),
    };
    Ok(ResolvedOp { common, kind })
}

fn draw(p: &OpParams, tools: &OpTools, env: &OpEnv, z0: f64) -> Result<DrawSettings, Vec<Diag>> {
    let pen = tools.main.as_ref().ok_or_else(|| vec![Diag::NoPen])?;
    let mut bad = Vec::new();
    if pen.shape != "pen" {
        bad.push(Diag::NotAPen);
    }
    if !(pen.feed > 0.0 && pen.plunge > 0.0) {
        bad.push(Diag::PenSpeeds);
    }
    if !bad.is_empty() {
        return Err(bad);
    }
    Ok(DrawSettings {
        pen: pen.clone(),
        z0,
        safe_z: env.safe + z0,
        pen_down: p.depth.max(0.0),
        lift: p
            .lift
            .filter(|v| *v > 0.0)
            .unwrap_or(2.0)
            .min(env.safe.max(0.1)),
        hatch: p.hatch.as_ref().map(|h| HatchSettings {
            angle: h.angle,
            gap: h.gap.filter(|g| *g > 0.0).unwrap_or(pen.dia).max(0.05),
            cross: h.cross,
            outline: h.outline,
        }),
        join: p.join.filter(|v| *v > 0.0).unwrap_or(0.0),
        repeat: p.repeat.unwrap_or(1).clamp(1, 20),
        dwell: p.dwell.filter(|v| *v > 0.0).map(|v| v.min(30.0)),
    })
}

fn cut(
    p: &OpParams,
    tools: &OpTools,
    env: &OpEnv,
    depth: f64,
    z0: f64,
) -> Result<CommonCutSettings, Vec<Diag>> {
    let main = tools.main.as_ref().ok_or_else(|| vec![Diag::NoTool])?;
    if main.shape == "pen" {
        return Err(vec![Diag::PenCannotCut]);
    }
    let (tool, held) = match &p.custom {
        Some(cf) => custom_feeds(cf, main, &env.limits),
        None => (main.clone(), Held::default()),
    };
    let t = &tool;
    if !(depth > 0.0) {
        return Err(vec![Diag::Depth]);
    }
    if !(t.dia > 0.0 && t.pd > 0.0 && t.so > 0.0 && t.feed > 0.0 && t.plunge > 0.0) {
        return Err(vec![Diag::CutValues]);
    }
    Ok(CommonCutSettings {
        pass: p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd),
        tool,
        held,
        z0,
        safe_z: env.safe + z0,
        ramp: p.ramp,
        dir: p.cut_dir(),
    })
}

/// The walls of a Profile outside or inside, or of a Pocket (a profile on the line has none: [`WallSettings::NONE`]).
fn wall(p: &OpParams) -> WallSettings {
    WallSettings {
        corners: Corners::parse(p.corners.as_deref()),
        finish: p
            .w_leave
            .filter(|v| *v > 0.0)
            .map(|v| v.min(2.0))
            .map(|leave| WallFinish {
                leave,
                step: p.f_pass,
            }),
        helix: p.helix.then(|| Helix {
            dia_pct: p
                .helix_d
                .filter(|v| *v > 0.0)
                .unwrap_or(100.0)
                .clamp(20.0, 400.0),
            angle: p
                .helix_a
                .filter(|v| *v > 0.0)
                .unwrap_or(3.0)
                .clamp(0.5, 45.0),
        }),
        slow: p
            .cslow
            .filter(|v| *v > 0.0 && *v < 100.0)
            .map_or(0.0, |v| v / 100.0),
    }
}

impl WallSettings {
    /// Walls cut to size at once, round corners, no helix, no slowing: a profile on the line.
    pub const NONE: WallSettings = WallSettings {
        corners: None,
        finish: None,
        helix: None,
        slow: 0.0,
    };
}

fn profile(p: &OpParams) -> ProfileSettings {
    let walls = p.kind != OpKind::Online;
    ProfileSettings {
        wall: if walls { wall(p) } else { WallSettings::NONE },
        tabs: p.tabs.then(|| TabSettings {
            height: p.tab_h.unwrap_or(2.0),
            width: p.tab_w.unwrap_or(5.0),
            count: p.tab_n.unwrap_or(4.0),
        }),
        lead: if walls {
            p.lead.filter(|r| *r > 0.0).unwrap_or(0.0)
        } else {
            0.0
        },
        start_slack: p.w_leave.unwrap_or(0.0).max(0.0),
    }
}

fn pocket(p: &OpParams, tools: &OpTools) -> PocketSettings {
    PocketSettings {
        wall: wall(p),
        clearing: if p.adaptive {
            Clearing::Adaptive {
                stepover: p
                    .adaptive_so
                    .filter(|v| *v > 0.0)
                    .unwrap_or(12.0)
                    .clamp(2.0, 40.0),
            }
        } else if p.troch {
            Clearing::Trochoidal {
                step_pct: p
                    .troch_so
                    .filter(|v| *v > 0.0)
                    .unwrap_or(20.0)
                    .clamp(3.0, 60.0),
            }
        } else {
            Clearing::Rings
        },
        rest: p.roles().second.id().map(|_| match &tools.second {
            Some(t) => RestTool::Tool(Box::new(t.clone())),
            None => RestTool::Missing,
        }),
    }
}

fn vcarve(p: &OpParams, tools: &OpTools, env: &OpEnv) -> VCarveSettings {
    let flat = p.flat.filter(|v| *v > 1e-6);
    let clear = match p.roles().second {
        Second::Clear { clears: false, .. } => Some(FlatClearing::Idle),
        Second::Clear { clears: true, .. } => Some(match &tools.second {
            None => FlatClearing::Missing,
            Some(t)
                if t.shape != "flat"
                    || !(t.dia > 0.0
                        && t.so > 0.0
                        && t.feed > 0.0
                        && t.plunge > 0.0
                        && t.pd > 0.0) =>
            {
                FlatClearing::Unfit
            }
            Some(t) => {
                let (tool, held) = match &p.custom2 {
                    Some(cf) => custom_feeds(cf, t, &env.limits),
                    None => (t.clone(), Held::default()),
                };
                FlatClearing::Mill(Box::new(FlatMill {
                    pass: p.vcarve_clear_pass(&tool),
                    wall_stock: p.vcarve_wall_stock(),
                    tool,
                    held,
                }))
            }
        }),
        _ => None,
    };
    VCarveSettings {
        flat,
        clear,
        floor_cusp: p.vcarve_floor_cusp(),
    }
}

impl ResolvedOp {
    /// The common cutting settings, for every kind `prepare_cut` serves.
    pub fn cut(&self) -> Option<&CommonCutSettings> {
        match &self.kind {
            KindSettings::Drill(c, _)
            | KindSettings::Profile(c, _)
            | KindSettings::Pocket(c, _)
            | KindSettings::VCarve(c, _)
            | KindSettings::Inlay(c, _)
            | KindSettings::Bore(c, _)
            | KindSettings::Chamfer(c, _) => Some(c.as_ref()),
            KindSettings::Draw(_)
            | KindSettings::Relief(_)
            | KindSettings::Photo(_)
            | KindSettings::Flute(_) => None,
        }
    }
    pub fn profile(&self) -> Option<(&CommonCutSettings, &ProfileSettings)> {
        match &self.kind {
            KindSettings::Profile(c, s) => Some((c.as_ref(), s.as_ref())),
            _ => None,
        }
    }
    pub fn pocket(&self) -> Option<(&CommonCutSettings, &PocketSettings)> {
        match &self.kind {
            KindSettings::Pocket(c, s) => Some((c.as_ref(), s.as_ref())),
            _ => None,
        }
    }
    pub fn vcarve(&self) -> Option<(&CommonCutSettings, &VCarveSettings)> {
        match &self.kind {
            KindSettings::VCarve(c, s) => Some((c.as_ref(), s.as_ref())),
            _ => None,
        }
    }
    /// An Inlay's or a Plug's settings.
    pub fn inlay(&self) -> Option<(&CommonCutSettings, &InlaySettings)> {
        match &self.kind {
            KindSettings::Inlay(c, s) => Some((c.as_ref(), s.as_ref())),
            _ => None,
        }
    }
    pub fn relief(&self) -> Option<&ReliefSettings> {
        match &self.kind {
            KindSettings::Relief(s) => Some(s.as_ref()),
            _ => None,
        }
    }
    pub fn flute(&self) -> Option<&FluteSettings> {
        match &self.kind {
            KindSettings::Flute(s) => Some(s.as_ref()),
            _ => None,
        }
    }
    pub fn photo(&self) -> Option<&PhotoSettings> {
        match &self.kind {
            KindSettings::Photo(s) => Some(s.as_ref()),
            _ => None,
        }
    }
    /// How the walls are cut: a Profile's or a Pocket's [`WallSettings`].
    pub fn wall(&self) -> Option<&WallSettings> {
        match &self.kind {
            KindSettings::Profile(_, s) => Some(&s.wall),
            KindSettings::Pocket(_, s) => Some(&s.wall),
            _ => None,
        }
    }
    pub fn draw(&self) -> Option<&DrawSettings> {
        match &self.kind {
            KindSettings::Draw(d) => Some(d.as_ref()),
            _ => None,
        }
    }
    pub fn bore(&self) -> Option<(&CommonCutSettings, &BoreSettings)> {
        match &self.kind {
            KindSettings::Bore(c, b) => Some((c.as_ref(), b)),
            _ => None,
        }
    }
    pub fn chamfer(&self) -> Option<(&CommonCutSettings, &ChamferSettings)> {
        match &self.kind {
            KindSettings::Chamfer(c, s) => Some((c.as_ref(), s)),
            _ => None,
        }
    }
    pub fn drill(&self) -> Option<(&CommonCutSettings, &DrillSettings)> {
        match &self.kind {
            KindSettings::Drill(c, d) => Some((c.as_ref(), d)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
