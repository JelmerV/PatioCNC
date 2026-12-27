//! 3D relief and photo V-carve settings ([`ReliefSettings`], [`PhotoSettings`]): the kinds that cut a height map along lines
//! instead of shapes, with their own tools and checks. Ported in Ext 7c. Neither has a [`super::CommonCutSettings`]: the strategy
//! words its own refusals (the model comes first), so these hold what was chosen, and the strategy says what is missing.
use super::{custom_feeds, CommonSettings, OpEnv, OpTools};
use crate::model::{Held, OpParams, Tool};
use serde::Serialize;

/// The directions of a finishing pass's (or a photo's) parallel lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Lines {
    /// Along X (`x`).
    X,
    /// Along Y (`y`).
    Y,
    /// Along X, then along Y (`xy`).
    Both,
}

/// The values the beyond-the-stock and depth checks of a relief and a photo compare with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct StockSize {
    pub w: f64,
    pub h: f64,
    /// The thickness, which also caps a relief's depth taken from its model, mm.
    pub t: f64,
}

/// Where a relief or photo stands: the top of the stock and the heights it moves at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Heights {
    /// The top of the stock as the cut sees it: 0, or [`super::air_lift`] of the depth as entered above it for an air cut, mm.
    /// A relief with manual depth off cuts to the model's height instead: its strategy raises `z0` and `safe_z` to the
    /// lift of that depth when it is higher. A photo uses these heights as they are.
    pub z0: f64,
    /// The operation's safe height: the job's, above `z0`, mm.
    pub safe_z: f64,
    /// How far above `z0` the tool lifts between lines: the job's safe height, at most 1 mm.
    pub hop: f64,
}

/// A Relief operation's settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReliefSettings {
    /// The depth as entered when it is set by hand (`d_man`); `None`: the model's height at its current size.
    pub manual_depth: Option<f64>,
    pub stock: StockSize,
    pub heights: Heights,
    /// Stock the roughing leaves for the finishing, mm (default 0.3, 0 to 5). The finishing reaches out by it even without roughing.
    pub leave: f64,
    /// The finishing tool (`tool`), held to the machine's limits, with the operation's custom feeds and speeds (`custom`, the
    /// finishing tool's) applied and held again while finishing is on; `None`: not in the tool list. With finishing off it still
    /// sets how far out the cut reaches.
    pub main: Option<Tool>,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held or finishing is off.
    pub held: Held,
    /// The finishing lines; `None`: finishing is off.
    pub finish: Option<ReliefFinish>,
    /// The roughing; `None`: roughing is off.
    pub rough: Option<ReliefRough>,
    /// The small ball nose that finishes what the finishing tool cannot reach (`rest`, `ToolRoles`' detail tool); `None` when
    /// finishing is off, or none is chosen or it is not in the tool list.
    pub detail: Option<ReliefDetail>,
}

/// A relief's finishing lines.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReliefFinish {
    /// The finishing tool's own diameter, stepover, feed and plunge (before the custom feeds) are positive numbers.
    pub usable: bool,
    /// Distance between the lines, % of the tool: the operation's when positive, else the tool's (0 without a tool).
    pub stepover: f64,
    /// Any value but `y` and `xy` runs along X.
    pub lines: Lines,
}

/// A relief's roughing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReliefRough {
    /// The flat end mill that roughs (`tool2`, `ToolRoles`' [`crate::role::Second::Rough`]); `None` when none is chosen or it is not
    /// in the tool list (the finishing tool then cuts everything, and a note says so).
    pub mill: Option<RoughMill>,
}

/// The roughing end mill of a relief.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoughMill {
    /// Held to the machine's limits, with the operation's custom feeds and speeds for it (`custom2`) applied and held again.
    pub tool: Tool,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    /// Its depth per layer: the operation's pass depth when positive, else the end mill's, mm.
    pub pass: f64,
    /// Distance between its rows, % of the tool: the operation's roughing stepover when positive, else the end mill's.
    pub stepover: f64,
}

/// A relief's detail tool.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReliefDetail {
    /// Held to the machine's limits (it has no custom feeds).
    pub tool: Tool,
    /// Distance between its lines, % of the tool: the operation's detail stepover when positive, else the tool's.
    pub stepover: f64,
}

/// A Photo V-carve operation's settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhotoSettings {
    /// The V-bit or engraving bit, held to the machine's limits, with the operation's custom feeds and speeds applied and held
    /// again; `None`: none chosen or not in the tool list. Whether it is a V-bit, and its values, are the strategy's to check.
    pub tool: Option<Tool>,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    pub stock: StockSize,
    pub heights: Heights,
    /// Distance between the lines, % of the groove's width at full depth: the operation's when positive, else 100; 20 to 400.
    pub spacing_pct: f64,
    /// `None` for a value this version does not know: no lines are cut.
    pub lines: Option<Lines>,
}

fn stock(env: &OpEnv) -> StockSize {
    StockSize {
        w: env.stock_w,
        h: env.stock_h,
        t: env.stock_t,
    }
}

fn heights(common: &CommonSettings, env: &OpEnv) -> Heights {
    let z0 = if common.air {
        super::air_lift(common.depth)
    } else {
        0.0
    };
    Heights {
        z0,
        safe_z: env.safe + z0,
        hop: env.safe.min(1.0),
    }
}

/// A tool with the custom feeds `cf` applied and held, and what was held.
fn own(cf: Option<&crate::model::CustomFeeds>, t: &Tool, env: &OpEnv) -> (Tool, Held) {
    match cf {
        Some(cf) => custom_feeds(cf, t, &env.limits),
        None => (t.clone(), Held::default()),
    }
}

/// The settings of a Relief: `p` as authored, `tools` held to `env.limits`.
pub(super) fn relief(
    p: &OpParams,
    tools: &OpTools,
    env: &OpEnv,
    common: &CommonSettings,
) -> ReliefSettings {
    let finishing = !p.f_off;
    let (main, held) = match &tools.main {
        Some(t) if finishing => {
            let (t, held) = own(p.custom.as_ref(), t, env);
            (Some(t), held)
        }
        t => (t.clone(), Held::default()),
    };
    let raw = tools.main.as_ref();
    ReliefSettings {
        manual_depth: p.d_man.then_some(p.depth),
        stock: stock(env),
        heights: heights(common, env),
        leave: p.r_leave.unwrap_or(RELIEF_LEAVE).clamp(0.0, 5.0),
        finish: finishing.then(|| ReliefFinish {
            usable: raw
                .is_some_and(|t| t.dia > 0.0 && t.so > 0.0 && t.feed > 0.0 && t.plunge > 0.0),
            stepover: p
                .f_so
                .filter(|v| *v > 0.0)
                .or(main.as_ref().map(|t| t.so))
                .unwrap_or(0.0),
            lines: match p.f_dir.as_deref() {
                Some("y") => Lines::Y,
                Some("xy") => Lines::Both,
                _ => Lines::X,
            },
        }),
        main,
        held,
        rough: (!p.r_off).then(|| ReliefRough {
            mill: tools.second.as_ref().map(|t| {
                let (tool, held) = own(p.custom2.as_ref(), t, env);
                RoughMill {
                    pass: p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd),
                    stepover: p.r_so.filter(|v| *v > 0.0).unwrap_or(tool.so),
                    tool,
                    held,
                }
            }),
        }),
        detail: tools
            .detail
            .as_ref()
            .filter(|_| finishing)
            .map(|t| ReliefDetail {
                stepover: p.d_so.filter(|v| *v > 0.0).unwrap_or(t.so),
                tool: t.clone(),
            }),
    }
}

/// Stock left for the finishing pass after roughing a relief, mm.
const RELIEF_LEAVE: f64 = 0.3;

/// The settings of a Photo V-carve: `p` as authored, `tools` held to `env.limits`.
pub(super) fn photo(
    p: &OpParams,
    tools: &OpTools,
    env: &OpEnv,
    common: &CommonSettings,
) -> PhotoSettings {
    let (tool, held) = match &tools.main {
        Some(t) => {
            let (t, held) = own(p.custom.as_ref(), t, env);
            (Some(t), held)
        }
        None => (None, Held::default()),
    };
    PhotoSettings {
        tool,
        held,
        stock: stock(env),
        heights: heights(common, env),
        spacing_pct: p
            .f_so
            .filter(|v| *v > 0.0)
            .unwrap_or(100.0)
            .clamp(20.0, 400.0),
        lines: match p.f_dir.as_deref().unwrap_or("x") {
            "x" => Some(Lines::X),
            "y" => Some(Lines::Y),
            "xy" => Some(Lines::Both),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests;
