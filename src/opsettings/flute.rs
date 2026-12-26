//! Flute settings ([`FluteSettings`]): a path the tool follows on the line, at a depth that changes along it. Ported in Ext 7c.
//! Flute has no [`super::CommonCutSettings`]: its cut is as deep as its profile's deepest point, which its heights and passes go by,
//! and its tool needs no stepover.
use super::{air_lift, custom_feeds, CommonSettings, Diag, OpEnv, OpTools};
use crate::flute::{max_depth, Flute};
use crate::model::{Held, OpParams, Tool};
use serde::Serialize;

/// A Flute operation's settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FluteSettings {
    /// The tool, held to the machine's limits, with the operation's custom feeds and speeds applied and held again.
    pub tool: Tool,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    /// The profile and pattern (the default flute when none is set), without the ids of its flipped paths.
    pub flute: Flute,
    /// The flipped paths ([`Flute::flip`]) as places among the shapes the operation cuts, rising; empty when both ends of its profile
    /// are the same.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flipped: Vec<usize>,
    /// The deepest point of the profile: the depth, or a ramp's start when that is deeper, mm.
    pub deepest: f64,
    /// The depth per pass asked for: the operation's when positive, else the tool's, mm.
    pub pass: f64,
    /// The top of the stock as the cut sees it: 0, or [`air_lift`] of the deepest point above it for an air cut, mm.
    pub z0: f64,
    /// The operation's safe height: the job's, above `z0`, mm.
    pub safe_z: f64,
    /// The stock's thickness, which the deepest point is checked against, mm.
    pub stock_t: f64,
}

/// The settings of a Flute: `p` as authored, `tools` held to `env.limits`. The refusals are a cutting kind's (no tool, a pen), and
/// [`Diag::Depth`] when the depth is not positive, [`Diag::CutValues`] when the tool's diameter, pass depth, feed or plunge (after its
/// custom feeds) is not: a flute needs no stepover.
pub(super) fn resolve(
    p: &OpParams,
    tools: &OpTools,
    env: &OpEnv,
    common: &CommonSettings,
) -> Result<FluteSettings, Vec<Diag>> {
    let main = tools.main.as_ref().ok_or_else(|| vec![Diag::NoTool])?;
    if main.shape == "pen" {
        return Err(vec![Diag::PenCannotCut]);
    }
    let (tool, held) = match &p.custom {
        Some(cf) => custom_feeds(cf, main, &env.limits),
        None => (main.clone(), Held::default()),
    };
    let t = &tool;
    if !(common.depth > 0.0) {
        return Err(vec![Diag::Depth]);
    }
    if !(t.dia > 0.0 && t.pd > 0.0 && t.feed > 0.0 && t.plunge > 0.0) {
        return Err(vec![Diag::CutValues]);
    }
    let mut flute = p.flute.clone().unwrap_or_default();
    // places, never ids: giving a shape another id must not make a cached operation out of date
    let mut flipped = std::mem::take(&mut flute.turned);
    flute.flip.clear();
    if !flute.has_ends() {
        flipped.clear();
    }
    let deepest = max_depth(&flute, common.depth);
    let z0 = if common.air { air_lift(deepest) } else { 0.0 };
    Ok(FluteSettings {
        pass: p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd),
        tool,
        held,
        flute,
        flipped,
        deepest,
        z0,
        safe_z: env.safe + z0,
        stock_t: env.stock_t,
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{env, new_op, tool};
    use super::super::*;
    use crate::flute::{Flute, Profile};
    use crate::model::CustomFeeds;

    fn flute_of(p: &OpParams, e: &OpEnv) -> FluteSettings {
        let tools = OpTools {
            main: Some(tool("ball")),
            ..Default::default()
        };
        let op = resolve(p, &tools, e).unwrap();
        assert!(op.cut().is_none() && op.relief().is_none());
        op.flute().unwrap().clone()
    }

    #[test]
    fn flute_settings_hold_their_effective_values() {
        let e = env(5.0);
        let mut p = new_op(OpKind::Flute);
        assert_eq!(
            flute_of(&p, &e),
            FluteSettings {
                tool: tool("ball"),
                held: Held::default(),
                flute: Flute::default(),
                flipped: vec![],
                deepest: 3.0,
                pass: 1.5,
                z0: 0.0,
                safe_z: 5.0,
                stock_t: 18.0,
            },
            "a new flute"
        );
        // a ramp that starts deeper than the depth: the heights and passes go by its start
        p.flute = Some(Flute {
            profile: Profile::Ramp {
                start: 12.0,
                curve: Default::default(),
            },
            ..Flute::default()
        });
        // flips: the places the cutting projection found, and none of the ids
        let f = p.flute.as_mut().unwrap();
        (f.flip, f.turned) = (vec![crate::ids::ObjectId::from_wire(7)], vec![1, 3]);
        let s = flute_of(&p, &e);
        assert_eq!((&s.flute.flip, &s.flute.turned), (&vec![], &vec![]));
        assert_eq!(s.flipped, [1, 3]);
        let mut same_ends = p.clone();
        same_ends.flute.as_mut().unwrap().profile = Profile::Constant;
        assert!(flute_of(&same_ends, &e).flipped.is_empty());
        p.air = true;
        p.pass_depth = Some(0.4);
        let s = flute_of(&p, &env(2.0));
        assert_eq!((s.deepest, s.z0, s.safe_z, s.pass), (12.0, 14.0, 16.0, 0.4));
        p.custom = Some(CustomFeeds {
            feed: Some(4000.0),
            ..Default::default()
        });
        let mut limited = env(5.0);
        limited.limits.feed_max = Some(2500.0);
        let s = flute_of(&p, &limited);
        assert_eq!(s.tool.feed, 2500.0);
        assert!(s.held.what.contains("feed"), "{}", s.held.what);
    }
}
