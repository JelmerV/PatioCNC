//! Inlay pocket and inlay plug settings ([`InlaySettings`]): the flat end mill that clears the pocket's floor or cuts the plug
//! out, and the room under the plug and its cut-out depth. Ported in Ext 7c.
use super::{custom_feeds, OpEnv, OpTools};
use crate::model::{Held, OpParams, Tool};
use crate::opkind::OpKind;
use serde::Serialize;

/// An Inlay or Plug operation's own settings beside its [`super::CommonCutSettings`] (the V-bit's).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InlaySettings {
    /// The flat end mill (`ToolRoles`' [`crate::role::Second::Flat`]); `None` when none is chosen or it is not in the tool list
    /// (the strategy refuses the operation). Whether it is a flat end mill with usable values is the strategy's to say.
    pub mill: Option<InlayMill>,
    /// The most the V-bit goes down in one pass, mm: the operation's own value, at most the bit's pass depth.
    pub vbit_pass: f64,
    /// How far above `z0` the V-bit lifts between its rings: the job's safe height, at most 1 mm.
    pub hop: f64,
    /// A plug's own settings; `None` for an inlay pocket.
    pub plug: Option<PlugSettings>,
}

/// The flat end mill of an inlay or a plug.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InlayMill {
    /// The end mill, held to the machine's limits, with the operation's custom feeds and speeds for it (`custom2`) applied and held
    /// again.
    pub tool: Tool,
    /// What the machine's limits held of those custom feeds and speeds, as words; empty when nothing was held.
    pub held: Held,
    /// Its depth per pass: the operation's pass depth when positive, else the end mill's, mm.
    pub pass: f64,
}

/// What only a plug has.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlugSettings {
    /// The room under the plug: how far its top stays above the pocket's floor when the walls meet, mm (default 0.3,
    /// never negative).
    pub fit: f64,
    /// How deep the end mill cuts the plug free: the stock's thickness, mm.
    pub through: f64,
}

/// The settings of an Inlay or a Plug: `p` as authored, `vbit` as the operation uses it, `tools` held to `env.limits`.
pub(super) fn resolve(p: &OpParams, vbit: &Tool, tools: &OpTools, env: &OpEnv) -> InlaySettings {
    InlaySettings {
        vbit_pass: p.inlay_vbit_pass(vbit),
        mill: p.roles().second.id().and(tools.second.as_ref()).map(|t| {
            let (tool, held) = match &p.custom2 {
                Some(cf) => custom_feeds(cf, t, &env.limits),
                None => (t.clone(), Held::default()),
            };
            InlayMill {
                pass: p.pass_depth.filter(|v| *v > 0.0).unwrap_or(tool.pd),
                tool,
                held,
            }
        }),
        hop: env.safe.min(1.0),
        plug: (p.kind == OpKind::Plug).then(|| PlugSettings {
            fit: p.fit.unwrap_or(0.3).max(0.0),
            through: env.stock_t,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{env, new_op, tool};
    use super::super::*;
    use crate::model::{CustomFeeds, Tool};

    fn inlay_of(p: &OpParams, second: Option<Tool>, e: &OpEnv) -> InlaySettings {
        let tools = OpTools {
            main: Some(tool("vbit")),
            second,
            detail: None,
        };
        let op = resolve(p, &tools, e).unwrap();
        assert_eq!(op.cut(), op.inlay().map(|(c, _)| c));
        assert!(op.wall().is_none() && op.vcarve().is_none());
        op.inlay().unwrap().1.clone()
    }

    /// An inlay's and a plug's flat end mill, with its own feeds and pass depth; the room under it and the cut-out depth only for a plug.
    #[test]
    fn inlay_and_plug_settings_hold_their_effective_values() {
        let e = env(5.0);
        let mut p = new_op(OpKind::Inlay);
        assert_eq!(
            inlay_of(&p, None, &e),
            InlaySettings {
                mill: None,
                vbit_pass: tool("vbit").pd,
                hop: 1.0,
                plug: None
            },
            "a new inlay pocket"
        );
        // a resolved tool the roles do not name (no `tool2`) is not the end mill
        assert_eq!(inlay_of(&p, Some(tool("flat")), &e).mill, None);
        p.tool2 = Some("t".into());
        p.fit = Some(0.5);
        let s = inlay_of(&p, Some(tool("flat")), &env(0.4));
        assert_eq!(
            s,
            InlaySettings {
                mill: Some(InlayMill {
                    tool: tool("flat"),
                    held: Held::default(),
                    pass: 1.5,
                }),
                vbit_pass: tool("vbit").pd,
                hop: 0.4,
                plug: None
            },
            "the end mill's own pass depth; no room under a plug in a pocket"
        );
        // not a flat end mill: the strategy says so
        assert_eq!(
            inlay_of(&p, Some(tool("vbit")), &e).mill.unwrap().tool,
            tool("vbit")
        );
        // the V-bit's pass depth: the operation's own up to the bit's, whatever the end mill's is
        let pd = tool("vbit").pd;
        for (own, want) in [(0.4, 0.4), (pd + 5.0, pd), (0.0, pd)] {
            p.v_pass = Some(own);
            assert_eq!(inlay_of(&p, Some(tool("flat")), &e).vbit_pass, want);
        }
        p.v_pass = None;
        p.pass_depth = Some(0.7);
        assert_eq!(inlay_of(&p, Some(tool("flat")), &e).vbit_pass, pd);
        assert_eq!(inlay_of(&p, Some(tool("flat")), &e).mill.unwrap().pass, 0.7);
        p.pass_depth = Some(0.0);
        assert_eq!(inlay_of(&p, Some(tool("flat")), &e).mill.unwrap().pass, 1.5);

        p.kind = OpKind::Plug;
        assert_eq!(
            inlay_of(&p, Some(tool("flat")), &e).plug,
            Some(PlugSettings {
                fit: 0.5,
                through: 18.0
            })
        );
        p.fit = None;
        assert_eq!(inlay_of(&p, None, &e).plug.unwrap().fit, 0.3, "default");
        p.fit = Some(-1.0);
        assert_eq!(inlay_of(&p, None, &e).plug.unwrap().fit, 0.0);

        // the operation's own feeds for the end mill, held to the machine's limits; the V-bit's are `custom`
        p.custom2 = Some(CustomFeeds {
            feed: Some(4000.0),
            ..Default::default()
        });
        let mut limited = env(5.0);
        limited.limits.feed_max = Some(2500.0);
        let m = inlay_of(&p, Some(tool("flat")), &limited).mill.unwrap();
        assert_eq!(m.tool.feed, 2500.0);
        assert!(m.held.what.contains("feed"), "{}", m.held.what);
        let tools = OpTools {
            main: Some(tool("vbit")),
            second: Some(tool("flat")),
            detail: None,
        };
        let op = resolve(&p, &tools, &limited).unwrap();
        assert_eq!(op.cut().unwrap().tool.feed, 1500.0);
    }
}
