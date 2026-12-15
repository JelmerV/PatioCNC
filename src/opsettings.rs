//! Resolved operation settings: the effective values an operation is cut with, worked out once from its user-authored
//! [`OpParams`], its tools and the job ([`resolve`]) and handed to its strategy in `toolpath::input::OpInput::op`.
//!
//! [`OpParams`] stays the one stored and edited form (model plan, K4): it keeps what the user typed, `None` for "the default" and
//! the values of settings the kind does not use. A [`ResolvedOp`] holds what those mean for a cut: defaults filled in, limits and
//! clamps applied, the operation's custom feeds applied to its tool, every kind-exclusive value under its own [`KindSettings`]. It
//! is never stored and never written back.
//!
//! Ported so far (Ext 7b): Draw ([`DrawSettings`]) and Drill ([`CommonCutSettings`], the values `prepare_cut` reads for every
//! cutting kind, plus [`DrillSettings`]). The other kinds are resolved to their [`CommonSettings`] (and the cutting ones to their
//! [`CommonCutSettings`]); their strategies still read the rest from `OpInput::params` until Ext 7c ports them.
//!
//! [`resolve`] is a function of its three arguments only, all of which are in the operation's prepare key
//! (`toolpath::cache::prep_key`), so the resolved settings are covered by that key without being hashed again. It is called only
//! by `toolpath::input::resolve`, once per operation and generation (`toolpath::settings_checks::settings_are_resolved_once`).
use crate::i18n::tr_f;
use crate::model::{CustomFeeds, Limits, OpParams, Tool};
use crate::opkind::OpKind;
use crate::toolpath::input::{OpEnv, OpTools};

/// How far above the stock an air cut runs: 10 mm, or more when the operation is deeper than that, so that even its lowest move
/// stays 2 mm above the stock.
pub fn air_lift(depth: f64) -> f64 {
    10.0_f64.max(depth + 2.0)
}

/// `tool` with an operation's custom feeds and speeds, held to the machine's limits, and what the limits held of them (empty when
/// nothing; the strategy words the note).
pub fn custom_feeds(cf: &CustomFeeds, tool: &Tool, limits: &Limits) -> (Tool, String) {
    let asked = cf.apply(tool);
    (limits.hold(&asked), limits.hold_text(&asked))
}

/// An operation's settings as a cut uses them.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedOp {
    pub common: CommonSettings,
    pub kind: KindSettings,
}

/// What every kind has, with the same meaning in each.
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone, PartialEq)]
pub enum KindSettings {
    Draw(Box<DrawSettings>),
    Drill(Box<CommonCutSettings>, DrillSettings),
    /// A cutting kind Ext 7c has not ported yet (Profile, Pocket, V-carve, Bore, Inlay, Plug): only what `prepare_cut` reads for
    /// every cutting kind is resolved; its strategy reads the rest from `OpInput::params`.
    Cut(Box<CommonCutSettings>),
    /// Relief, Photo and Flute, not ported yet: their strategies read `OpInput::params`.
    Unported,
}

/// What `prepare_cut` reads for every cutting kind.
#[derive(Debug, Clone, PartialEq)]
pub struct CommonCutSettings {
    /// The main tool, held to the machine's limits, with the operation's custom feeds and speeds applied and held again.
    pub tool: Tool,
    /// What the machine's limits held of the custom feeds and speeds, as words; empty when nothing was held.
    pub held: String,
    /// The top of the stock as the cut sees it: 0, or [`air_lift`] above it for an air cut, mm.
    pub z0: f64,
    /// The operation's safe height: the job's, above `z0`, mm.
    pub safe_z: f64,
    /// The depth per pass asked for (a drill's peck): the operation's own when positive, else the tool's, mm. A V-carve takes no
    /// more than its tool allows (`prepare_cut`).
    pub pass: f64,
}

/// A Draw operation's settings, effective values only (the user-authored `Option`s stay in [`OpParams`]).
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone, PartialEq)]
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

/// A Drill operation's own settings beside its [`CommonCutSettings`] (whose `pass` is the peck).
#[derive(Debug, Clone, PartialEq)]
pub struct DrillSettings {
    /// How far above `z0` the drill lifts to move between holes: the job's safe height, at most 1 mm.
    pub hop: f64,
}

/// Why an operation's settings cannot be cut. The strategy reports the first one, after its own checks of the shapes (an operation
/// without shapes is a note, not an error).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    /// A cutting tool, depth or feed that is not a positive number.
    CutValues,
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
        }
    }
}

/// Resolves an operation's settings for a cut: `p` as authored, `tools` already held to `env.limits`
/// (`toolpath::input::cut_tool`). Every [`Diag`] that applies, in the order the strategy reports them, when it cannot be cut.
pub fn resolve(p: &OpParams, tools: &OpTools, env: &OpEnv) -> Result<ResolvedOp, Vec<Diag>> {
    let common = CommonSettings {
        op_kind: p.kind,
        depth: p.depth,
        air: p.air || env.air,
        pause: p.pause.clone(),
    };
    let z0 = if common.air { air_lift(p.depth) } else { 0.0 };
    let kind = match p.kind {
        OpKind::Draw => KindSettings::Draw(Box::new(draw(p, tools, env, z0)?)),
        OpKind::Drill => KindSettings::Drill(
            Box::new(cut(p, tools, env, z0)?),
            DrillSettings {
                hop: env.safe.min(1.0),
            },
        ),
        OpKind::Outside
        | OpKind::Inside
        | OpKind::Online
        | OpKind::Pocket
        | OpKind::VCarve
        | OpKind::Bore
        | OpKind::Inlay
        | OpKind::Plug => KindSettings::Cut(Box::new(cut(p, tools, env, z0)?)),
        OpKind::Relief | OpKind::Photo | OpKind::Flute => KindSettings::Unported,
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
    z0: f64,
) -> Result<CommonCutSettings, Vec<Diag>> {
    let main = tools.main.as_ref().ok_or_else(|| vec![Diag::NoTool])?;
    if main.shape == "pen" {
        return Err(vec![Diag::PenCannotCut]);
    }
    let (tool, held) = match &p.custom {
        Some(cf) => custom_feeds(cf, main, &env.limits),
        None => (main.clone(), String::new()),
    };
    let t = &tool;
    if !(t.dia > 0.0 && p.depth > 0.0 && t.pd > 0.0 && t.so > 0.0 && t.feed > 0.0 && t.plunge > 0.0)
    {
        return Err(vec![Diag::CutValues]);
    }
    Ok(CommonCutSettings {
        pass: p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd),
        tool,
        held,
        z0,
        safe_z: env.safe + z0,
    })
}

impl ResolvedOp {
    /// The common cutting settings, for every kind `prepare_cut` serves.
    pub fn cut(&self) -> Option<&CommonCutSettings> {
        match &self.kind {
            KindSettings::Drill(c, _) | KindSettings::Cut(c) => Some(c.as_ref()),
            KindSettings::Draw(_) | KindSettings::Unported => None,
        }
    }
    pub fn draw(&self) -> Option<&DrawSettings> {
        match &self.kind {
            KindSettings::Draw(d) => Some(d.as_ref()),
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
