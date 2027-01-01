//! Typed reads and writes of one operation setting (model plan R2.3, Ext 7d): [`get`] gives a [`Setting`]'s value as a
//! [`FieldValue`] and [`set`] checks a new one against the setting's [`Setting::field_kind`] for the operation's kind, writes it
//! and makes the same follow-up changes the card makes ([`super::on_change`]). The multi-operation card writes through them;
//! the CLI and scripting (R6) can too.
//!
//! Only the settings in [`SETTABLE`] are read and written here: one value of the shared vocabulary each, stored in one key. The
//! others are a structure, a value that follows a tool's own (a relief's stepovers), or a value whose absence means something of
//! its own (an automatic finishing step, round corners, along X, no slowing in corners), which the card still writes itself.
use crate::model::OpParams;
use crate::settings::{check_value, FieldContext, FieldError, FieldValue};

use super::{default, label, on_change, Setting};

/// The settings [`get`] reads and [`set`] writes.
pub const SETTABLE: [Setting; 28] = [
    Setting::Tool,
    Setting::Tool2,
    Setting::Rest,
    Setting::Dir,
    Setting::Ramp,
    Setting::Tabs,
    Setting::Helix,
    Setting::Air,
    Setting::CutThrough,
    Setting::ThroughOffset,
    Setting::Depth,
    Setting::PassDepth,
    Setting::BoreAngle,
    Setting::HelixAngle,
    Setting::TabCount,
    Setting::TabWidth,
    Setting::TabHeight,
    Setting::Lift,
    Setting::Repeat,
    Setting::Fit,
    Setting::WallLeave,
    Setting::Join,
    Setting::Flat,
    Setting::RoughLeave,
    Setting::Dwell,
    Setting::HelixCircle,
    Setting::Adaptive,
    Setting::Trochoidal,
];

/// What a [`set`] changed: the keys of the project file it wrote, its own and those [`super::on_change`] wrote after it, in
/// alphabetical order. Empty when the value was already there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub keys: Vec<String>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// The value of setting `s` of an operation with settings `p`, as the card shows it: a value left unset reads as the one the cut
/// uses (the default, or for the pass depth that of the tool it follows, in `ctx.tools`: the second tool of a relief or an
/// inlay). `None` for a setting outside [`SETTABLE`], and for one whose absence is what turns it off (no finishing pass, no
/// joined gaps, no flat depth). A value that belongs to a mode switched on by a setting of its own (the helix's circle and angle,
/// the tabs' count and size, the adaptive and trochoidal stepovers) reads the same whether its mode is on or off: the card keeps
/// it for when the mode is switched on again.
pub fn get(p: &OpParams, s: Setting, ctx: &FieldContext) -> Option<FieldValue> {
    use Setting as S;
    let k = p.kind;
    let or_default = |v: Option<f64>| v.or_else(|| default(k, s));
    let len = |v: Option<f64>| v.map(FieldValue::Length);
    let tool =
        |id: Option<&str>| FieldValue::Tool(id.filter(|t| !t.is_empty()).map(str::to_string));
    Some(match s {
        S::Tool => tool(Some(p.tool.as_str())),
        S::Tool2 => tool(p.tool2.as_deref()),
        S::Rest => tool(p.rest.as_deref()),
        S::Dir => FieldValue::Choice(p.cut_dir().wire()),
        S::Ramp => FieldValue::Bool(p.ramp),
        S::Tabs => FieldValue::Bool(p.tabs),
        S::Helix => FieldValue::Bool(p.helix),
        S::Air => FieldValue::Bool(p.air),
        S::CutThrough => FieldValue::Bool(p.through),
        S::ThroughOffset => len(or_default(p.through_offset))?,
        S::Depth => FieldValue::Length(p.depth),
        S::PassDepth => {
            let tool_pd = followed_pass_depth(p, ctx);
            FieldValue::Length(p.pass_depth.or(tool_pd).or_else(|| default(k, s))?)
        }
        S::BoreAngle | S::HelixAngle => FieldValue::Angle(or_default(p.helix_a)?),
        S::TabCount => FieldValue::Count(or_default(p.tab_n)? as i64),
        S::TabWidth => len(or_default(p.tab_w))?,
        S::TabHeight => len(or_default(p.tab_h))?,
        S::Lift => len(or_default(p.lift))?,
        S::Repeat => FieldValue::Count(or_default(p.repeat.map(f64::from))? as i64),
        S::Fit => len(or_default(p.fit))?,
        S::RoughLeave => len(or_default(p.r_leave))?,
        S::WallLeave => len(p.w_leave)?,
        S::Join => len(p.join)?,
        S::Flat => len(p.flat)?,
        S::Dwell => FieldValue::Seconds(or_default(p.dwell)?),
        S::HelixCircle => FieldValue::Percent(or_default(p.helix_d)?),
        S::Adaptive => FieldValue::Percent(or_default(p.adaptive_so)?),
        S::Trochoidal => FieldValue::Percent(or_default(p.troch_so)?),
        _ => return None,
    })
}

/// The pass depth of the tool the operation follows while its own is unset: a relief roughs with its second tool, an inlay
/// clears and cuts out with it (its own tool when there is none), every other kind cuts with its tool. `None` when that tool is
/// not in `ctx.tools`.
fn followed_pass_depth(p: &OpParams, ctx: &FieldContext) -> Option<f64> {
    let pd = |id: &str| ctx.tools.iter().find(|t| t.id == id).map(|t| t.pd);
    let second = p.tool2.as_deref().and_then(pd);
    match p.kind {
        super::OpKind::Relief => second,
        k if k.pass_from_tool2() => second.or_else(|| pd(&p.tool)),
        _ => pd(&p.tool),
    }
}

/// Sets setting `s` of an operation with settings `p` to `v`: refused, with `p` unchanged, when `s` is outside [`SETTABLE`] or
/// `v` is not a value of its [`Setting::field_kind`] for the operation's kind (another kind of value, not finite, out of the
/// setting's [`super::range`], or a tool not in `ctx.tools`). Turns an off setting on (a finishing pass, joined gaps, a flat
/// depth) and runs [`super::on_change`] for it, as the card does. A value of a mode with a switch of its own (see [`get`]) is
/// written with its mode left as it is: switching the mode is a change of that setting ([`Setting::Helix`], [`Setting::Tabs`])
/// or of the clearing. A pass depth equal to that of the tool the operation follows
/// is stored as "not set", as the card stores it, so the operation keeps following the tool; a relief keeps the typed value
/// (its card always does).
pub fn set(
    p: &mut OpParams,
    s: Setting,
    v: FieldValue,
    ctx: &FieldContext,
) -> Result<Change, FieldError> {
    use Setting as S;
    let k = p.kind;
    if !SETTABLE.contains(&s) {
        return Err(FieldError::UnknownField(s.name()));
    }
    let field = label(k, s).unwrap_or(super::fields::fixed_label(s, k));
    let kind = s
        .field_kind(k)
        .map_err(|_| FieldError::UnknownField(s.name()))?;
    let v = check_value(kind, field, v, ctx)?;
    let before = p.clone();
    match (s, v) {
        (S::Tool | S::Tool2, FieldValue::Tool(id)) => pick_tool(p, s, id, ctx.tools),
        (S::Rest, FieldValue::Tool(id)) => p.rest = id,
        (S::Dir, FieldValue::Choice(c)) => p.dir = c.to_string(),
        (S::Ramp, FieldValue::Bool(b)) => p.ramp = b,
        (S::Tabs, FieldValue::Bool(b)) => p.tabs = b,
        (S::Helix, FieldValue::Bool(b)) => p.helix = b,
        (S::Air, FieldValue::Bool(b)) => p.air = b,
        (S::CutThrough, FieldValue::Bool(b)) => p.through = b,
        (S::ThroughOffset, FieldValue::Length(x)) => p.through_offset = Some(x),
        (S::Depth, FieldValue::Length(x)) => p.depth = x,
        (S::PassDepth, FieldValue::Length(x)) => {
            let follows = k != super::OpKind::Relief
                && followed_pass_depth(p, ctx).is_some_and(|t| (t - x).abs() < 1e-9);
            p.pass_depth = (!follows).then_some(x);
        }
        (S::BoreAngle | S::HelixAngle, FieldValue::Angle(x)) => p.helix_a = Some(x),
        (S::TabCount, FieldValue::Count(n)) => p.tab_n = Some(n as f64),
        (S::TabWidth, FieldValue::Length(x)) => p.tab_w = Some(x),
        (S::TabHeight, FieldValue::Length(x)) => p.tab_h = Some(x),
        (S::Lift, FieldValue::Length(x)) => p.lift = Some(x),
        (S::Repeat, FieldValue::Count(n)) => p.repeat = u32::try_from(n).ok(),
        (S::Fit, FieldValue::Length(x)) => p.fit = Some(x),
        (S::RoughLeave, FieldValue::Length(x)) => p.r_leave = Some(x),
        (S::WallLeave, FieldValue::Length(x)) => p.w_leave = Some(x),
        (S::Join, FieldValue::Length(x)) => p.join = Some(x),
        (S::Flat, FieldValue::Length(x)) => p.flat = Some(x),
        (S::Dwell, FieldValue::Seconds(x)) => p.dwell = Some(x),
        (S::HelixCircle, FieldValue::Percent(x)) => p.helix_d = Some(x),
        (S::Adaptive, FieldValue::Percent(x)) => p.adaptive_so = Some(x),
        (S::Trochoidal, FieldValue::Percent(x)) => p.troch_so = Some(x),
        // check_value matched the value to the setting's field kind, and every settable setting is handled above
        _ => return Err(FieldError::WrongKind { field }),
    }
    on_change(k, s, p);
    Ok(Change {
        keys: changed_keys(&before, p),
    })
}

/// Takes out of a new operation `p`, a copy of `last` for another kind, what was set for a tool it does not have: each tool's custom
/// feeds and passes go when that tool is another one, and the depth per pass when another tool cuts with it now or it was, or becomes, a
/// drill's peck. (A relief's pass has just been set for its roughing mill.)
pub fn drop_tool_values(p: &mut OpParams, last: &OpParams) {
    use super::OpKind as K;
    if p.tool != last.tool {
        (p.custom, p.v_pass) = (None, None);
    }
    if p.tool2 != last.tool2 {
        (p.custom2, p.flat_pass) = (None, None);
    }
    fn cuts(p: &OpParams) -> (bool, Option<&str>) {
        let tool = if p.kind.pass_from_tool2() {
            p.tool2.as_deref()
        } else {
            Some(p.tool.as_str())
        };
        (p.kind == K::Drill, tool)
    }
    if p.kind != K::Relief && cuts(p) != cuts(last) {
        p.pass_depth = None;
    }
}

/// Gives an operation another tool ([`Setting::Tool`] or [`Setting::Tool2`]), without what was made for the one before: that tool's custom
/// feeds follow the new tool, and so does a depth per pass deeper than the new tool's own Max pass (a pass set for a 20 mm cutter
/// breaks a 1 mm one). A shallower pass stays, and so does a drill's peck. Nothing happens when it is the same tool.
pub fn pick_tool(p: &mut OpParams, s: Setting, id: Option<String>, tools: &[crate::model::Tool]) {
    let main = s == Setting::Tool;
    let now = if main {
        Some(&p.tool)
    } else {
        p.tool2.as_ref()
    };
    if now.map(String::as_str).unwrap_or("") == id.as_deref().unwrap_or("") {
        return;
    }
    let most = tools
        .iter()
        .find(|t| Some(&t.id) == id.as_ref())
        .map_or(f64::MAX, |t| t.pd);
    let hold = |v: &mut Option<f64>| *v = v.filter(|v| *v <= most + 1e-9);
    if main != p.kind.pass_from_tool2() && p.kind != super::OpKind::Drill {
        hold(&mut p.pass_depth);
    }
    let feeds = if main {
        p.tool = id.unwrap_or_default();
        hold(&mut p.v_pass);
        &mut p.custom
    } else {
        p.tool2 = id;
        hold(&mut p.flat_pass);
        &mut p.custom2
    };
    if feeds.is_some() {
        *feeds = Some(Default::default());
    }
}

/// Whether `tool` may be chosen for tool setting `s` ([`Setting::Tool`], [`Setting::Tool2`] or [`Setting::Rest`]) of an operation
/// with settings `p`: the main tool by its kind, the second a flat end mill, the one for what is left a smaller cutter of the
/// main tool's shape (flat, or a ball nose for a relief).
pub fn tool_fits(
    p: &OpParams,
    s: Setting,
    tool: &crate::model::Tool,
    tools: &[crate::model::Tool],
) -> bool {
    match s {
        Setting::Tool => p.kind.tool_fits(tool),
        Setting::Tool2 => tool.shape == "flat",
        Setting::Rest => {
            let shape = if p.kind.is_relief() { "ball" } else { "flat" };
            tool.shape == shape
                && (tools.iter().find(|t| t.id == p.tool))
                    .is_some_and(|main| main.shape == shape && tool.dia < main.dia - 1e-9)
        }
        _ => false,
    }
}

/// The keys of the project file whose values differ between `a` and `b`.
fn changed_keys(a: &OpParams, b: &OpParams) -> Vec<String> {
    let obj = |p: &OpParams| match serde_json::to_value(p) {
        Ok(serde_json::Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    let (a, b) = (obj(a), obj(b));
    let mut keys: Vec<String> = a
        .keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

#[cfg(test)]
mod tests;
