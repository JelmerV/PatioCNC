//! The tools a project brings along that the tool library does not have, and which of the library's tools can take their place. The
//! app asks about them when a project opens (`gui/src/toolask.rs`); the answer is `commands::project::replace_tools`.
//!
//! A tool is known by its id, so the same cutter saved in another library is a foreign one too. What is suggested, first match wins: the
//! same cutter in the machine's tool rack, the nearest one in the rack, the same cutter in the library, the nearest one there. Nothing is
//! suggested where no tool comes near: the project's own tool stays.
use crate::i18n::n_;
use crate::model::{OpParams, ProjectData, Tool, ToolSlot};
use crate::opkind::{edit::pick_tool, OpKind, Setting};
use crate::toollib::has_angle;

/// A tool of the project that the library does not have.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub tool: Tool,
    /// How many operations cut with it.
    pub ops: usize,
    /// The library's tool that takes its place; `None`: the project's tool stays.
    pub pick: Option<String>,
}

/// The tools the operations of `d` cut with that are not in `library`, in the order of the operations, with no replacement chosen.
pub fn foreign(d: &ProjectData, library: &[Tool]) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for o in &d.ops {
        let ids: Vec<&str> = o.p.roles().ids().collect();
        for (i, &id) in ids.iter().enumerate() {
            // a tool in two roles is still one operation
            if ids[..i].contains(&id) {
                continue;
            }
            if library.iter().any(|t| t.id == id) {
                continue;
            }
            if let Some(r) = rows.iter_mut().find(|r| r.tool.id == id) {
                r.ops += 1;
            } else if let Some(t) = d.tools.iter().find(|t| t.id == id) {
                rows.push(Row {
                    tool: t.clone(),
                    ops: 1,
                    pick: None,
                });
            }
        }
    }
    rows
}

/// Whether `new` can do everything the operations do with `old`: an operation's own tool as its kind allows, a second or detail tool
/// only by one of the same shape.
pub fn fits(d: &ProjectData, old: &Tool, new: &Tool) -> bool {
    d.ops.iter().all(|o| {
        let r = o.p.roles();
        (r.main != old.id || o.p.kind.tool_fits(new))
            && (new.shape == old.shape || !r.ids().skip(1).any(|id| id == old.id))
    })
}

/// The same form: shape, angle, tip and arc, whatever the diameter.
fn same_form(a: &Tool, b: &Tool) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= 0.02;
    a.shape == b.shape
        && (!has_angle(&a.shape) || (a.angle - b.angle).abs() <= 0.1)
        && near(a.tip, b.tip)
        && near(a.arc, b.arc)
        && a.concave == b.concave
}

/// The same cutter as far as the cut goes. Speeds, flutes and names can differ.
fn same_cutter(a: &Tool, b: &Tool) -> bool {
    same_form(a, b) && (a.dia - b.dia).abs() <= 0.02
}

fn cuts(d: &ProjectData, id: &str, kind: OpKind) -> bool {
    let mut ops = d.ops.iter();
    ops.any(|o| o.p.kind == kind && o.p.tool == id)
}

/// Whether grooves on the line get the diameter of `old` as their width. That of a V-shaped one follows the depth.
fn grooves(d: &ProjectData, old: &Tool) -> bool {
    !has_angle(&old.shape) && cuts(d, &old.id, OpKind::Online)
}

/// Whether `new` is near enough to `old` to suggest it: the same form, and a diameter within a quarter. A drilled hole and a groove on the
/// line get the size of their tool, so there it must be the same.
fn near(d: &ProjectData, old: &Tool, new: &Tool) -> bool {
    same_cutter(old, new)
        || !(cuts(d, &old.id, OpKind::Drill) || grooves(d, old))
            && same_form(old, new)
            && (old.dia - new.dia).abs() <= 0.25 * old.dia + 1e-9
}

/// Chooses a replacement for each of `rows`, from the tools of `library` in the rack `rack` and then from the rest of the library.
pub fn suggest(d: &ProjectData, rows: &mut [Row], library: &[Tool], rack: &[ToolSlot]) {
    let own: Vec<String> = rows.iter().map(|r| r.tool.id.clone()).collect();
    let library: Vec<&Tool> = library.iter().filter(|t| !own.contains(&t.id)).collect();
    let mut slots: Vec<&ToolSlot> = rack.iter().collect();
    slots.sort_by_key(|s| s.number);
    let racked: Vec<&Tool> = slots
        .iter()
        .filter_map(|s| library.iter().find(|t| t.id == s.tool_id).copied())
        .collect();
    for r in rows.iter_mut() {
        let best = |tools: &[&Tool]| {
            let off = |t: &Tool| (t.dia - r.tool.dia).abs();
            tools
                .iter()
                .filter(|t| near(d, &r.tool, t) && fits(d, &r.tool, t))
                // of two as near, the smaller one: it gets everywhere the project's tool does
                .min_by(|a, b| {
                    let same = |t: &Tool| !same_cutter(&r.tool, t);
                    (same(a).cmp(&same(b)))
                        .then(off(a).total_cmp(&off(b)))
                        .then(a.dia.total_cmp(&b.dia))
                })
                .map(|t| t.id.clone())
        };
        r.pick = best(&racked).or_else(|| best(&library));
    }
    // a corner or detail tool that would no longer be smaller than the tool before it has nothing to do
    for i in 0..rows.len() {
        if rows[i].pick.is_some() && clears_nothing(d, rows, i, &library) {
            rows[i].pick = None;
        }
    }
}

/// Whether row `i` is the corner or detail tool of an operation and is, with the replacements chosen, not smaller than the main tool.
fn clears_nothing(d: &ProjectData, rows: &[Row], i: usize, library: &[&Tool]) -> bool {
    let dia = |id: &str| {
        let own = rows.iter().find(|r| r.tool.id == id);
        let id = own.and_then(|r| r.pick.as_deref()).unwrap_or(id);
        (library.iter().copied().find(|t| t.id == id))
            .or(own.map(|r| &r.tool))
            .map(|t| t.dia)
    };
    let id = rows[i].tool.id.as_str();
    d.ops.iter().any(|o| {
        let r = o.p.roles();
        let small = match r.second {
            crate::role::Second::Rest(s) => Some(s),
            _ => r.detail,
        };
        small == Some(id) && matches!((dia(id), dia(r.main)), (Some(s), Some(m)) if s >= m - 1e-9)
    })
}

/// What to know about the replacement chosen in row `i` (a message key), or `None` when it is the same cutter or none is chosen.
pub fn note(d: &ProjectData, rows: &[Row], i: usize, library: &[Tool]) -> Option<&'static str> {
    let old = &rows[i].tool;
    let new = library
        .iter()
        .find(|t| Some(&t.id) == rows[i].pick.as_ref())?;
    let library: Vec<&Tool> = library.iter().collect();
    if clears_nothing(d, rows, i, &library) {
        Some(n_(
            "Not smaller than the main tool: the corners stay uncut.",
        ))
    } else if same_cutter(old, new) {
        None
    } else if cuts(d, &old.id, OpKind::Drill) && (old.dia - new.dia).abs() > 0.02 {
        Some(n_("Another size: drilled holes get the size of this tool."))
    } else if grooves(d, old) && (old.dia - new.dia).abs() > 0.02 {
        Some(n_(
            "Another size: grooves on the line get the width of this tool.",
        ))
    } else if same_form(old, new) && new.dia > old.dia {
        Some(n_(
            "Wider: narrow places and inside corners can stay uncut.",
        ))
    } else if same_form(old, new) {
        Some(n_("Smaller: the cut can take longer."))
    } else {
        Some(n_("Another shape: the cut will look different."))
    }
}

/// The replacements chosen in `rows`: (the project's tool, the library's).
pub fn swaps(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter()
        .filter_map(|r| Some((r.tool.id.clone(), r.pick.clone()?)))
        .collect()
}

/// Gives an operation the replacements of `swaps`, in every place it names a tool, as if each was picked on its card (`pick_tool`: custom
/// feeds made for the old tool go, and a pass deeper than the new tool takes).
pub fn replace(p: &mut OpParams, swaps: &[(String, String)], tools: &[Tool]) {
    let new = |id: Option<&str>| {
        let s = swaps.iter().find(|(old, _)| Some(old.as_str()) == id);
        s.map(|(_, new)| new.clone())
    };
    if let Some(id) = new(Some(&p.tool)) {
        pick_tool(p, Setting::Tool, Some(id), tools);
    }
    if let Some(id) = new(p.tool2.as_deref()) {
        pick_tool(p, Setting::Tool2, Some(id), tools);
    }
    if let Some(id) = new(p.rest.as_deref()) {
        p.rest = Some(id);
    }
}

#[cfg(test)]
mod tests;
