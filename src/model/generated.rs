//! The saved record of a generated set (Ext 5g, [generators plan](../../docs/plans/generators.md#persisted-contract)): what
//! it takes to make the set again with the settings it was made with. It sits on the shape group of the set
//! (`ShapeGroup::generated`), is optional and skipped when absent, so a project without generated sets saves as before; an
//! older version ignores it and keeps the shapes as ordinary shapes.
//!
//! Records: a Box tool box (`Box`, Ext 5h), a relief made from shapes (`ReliefShapes`, Ext 5j) and a set whose joints were
//! fitted to the stock (`FitJoints`, fit-joints plan J4; its format is in `fit`).
//!
//! Every record is internally tagged and versioned (`{"kind": "box", "v": 1, ...}`; a fitted set's is at version 2). A record whose references no longer hold
//! (a plate deleted, a source gone, the shapes copied without their group) is dropped by [`repair`], never pointed at another
//! shape: the set is then detached and its shapes stay as they are.
//!
//! A field added to a record raises that kind's version. An older build drops a record of a later version (the set is
//! detached), but it keeps one of a version it knows and writes it back without the keys it does not know: a field added
//! under the same version would be lost there without a word, and the set made again without it.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{LoopData, ProjectData, ShapeGroup};
use crate::ids::{ObjectId, OperationId};

mod fit;
pub(crate) mod hex64;
pub use fit::{
    DrawnShape, FitChoice, FitDepth, FitGroup, FitOverride, FitRecord, FitWidth, FittedShape,
    FIT_VERSION,
};

/// The first version of every record kind.
pub const V1: u32 = 1;

fn v1() -> u32 {
    V1
}

/// A form's values as saved: field key to value. Unknown keys are ignored and missing ones take the form's default when the
/// settings are read back, so a later form can add a field without a new record version.
pub type SavedSettings = BTreeMap<String, SavedValue>;

/// One saved field value: a number (a length, an angle or a count), an on/off, a text (a choice's key, a cutter's id, a
/// text), or nothing (no cutter chosen).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum SavedValue {
    Bool(bool),
    Number(f64),
    Text(String),
    None,
}

/// What made a shape group's shapes, and with what.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Generated {
    /// A box from the Box tool: its plates are the group's shapes.
    Box(BoxRecord),
    /// A relief made from shapes: the record sits on a group of its own, with no shapes; the sources keep their groups.
    ReliefShapes(ReliefRecord),
    /// Shapes whose joints were fitted to the stock (fit-joints plan J4): its members are the group's shapes, one for each
    /// drawn shape of the record.
    FitJoints(FitRecord),
}

/// A box (Ext 5h).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct BoxRecord {
    #[serde(default = "v1")]
    pub v: u32,
    /// The Box form's values.
    pub settings: SavedSettings,
    /// Each plate: its panel and its shapes.
    pub plates: Vec<PlateRef>,
    /// The outside cut the box made, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<OperationId>,
    /// Whether the box follows the stock's thickness (default O2); off: kept as made.
    #[serde(default = "yes")]
    pub follow: bool,
    /// The thickness (mm) the plates were made for, and the diameter of the cutter their reliefs were made for: what it
    /// takes to recognise the plates where they stand now. 0: unknown (a box can then not be made again).
    #[serde(default)]
    pub t: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dia: Option<f64>,
}

fn yes() -> bool {
    true
}

/// One plate of a box: the index of its panel in `joints::box_panels`, its outline and the slots cut through it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct PlateRef {
    pub panel: usize,
    pub outline: ObjectId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<ObjectId>,
}

/// A 64-bit value as a string of 16 lower-case hex digits; reads that, or a JSON number.
mod hex_u64 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("{v:016x}"))
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Wire {
        Number(u64),
        Hex(String),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        match Wire::deserialize(d)? {
            Wire::Number(n) => Ok(n),
            Wire::Hex(h) => u64::from_str_radix(&h, 16)
                .ok()
                .filter(|_| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| serde::de::Error::custom("not 16 hex digits")),
        }
    }
}

/// A relief made from shapes (Ext 5j).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ReliefRecord {
    #[serde(default = "v1")]
    pub v: u32,
    pub sources: Vec<ReliefSource>,
    /// Background kept around the shapes, mm.
    #[serde(default)]
    pub margin: f64,
    /// A fingerprint of the inputs the relief was built from, to tell when it is out of date. Written as 16 hex digits (a
    /// reader that takes JSON numbers for doubles would change a 64-bit number); the number earlier builds wrote still reads.
    #[serde(default, with = "hex_u64")]
    pub inputs: u64,
}

/// One source shape of a relief and how it rises.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ReliefSource {
    pub shape: ObjectId,
    /// Height of its highest point, mm.
    pub height: f64,
    pub profile: ReliefProfile,
    /// Width of the rounded rim, mm (rounded profile only).
    #[serde(default)]
    pub edge: f64,
}

/// The rise of a relief source (`reliefshapes::Profile`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefProfile {
    Flat,
    Rounded,
    Dome,
    Cone,
}

impl Generated {
    /// The record's version.
    pub fn version(&self) -> u32 {
        match self {
            Generated::Box(b) => b.v,
            Generated::ReliefShapes(r) => r.v,
            Generated::FitJoints(r) => r.v,
        }
    }

    /// The latest version of the record's kind this build reads.
    fn known(&self) -> u32 {
        match self {
            Generated::Box(_) | Generated::ReliefShapes(_) => V1,
            Generated::FitJoints(_) => FIT_VERSION,
        }
    }

    /// Points every shape reference through `f` (a plan's local handles to the ids they were given).
    pub fn remap(&mut self, f: impl Fn(ObjectId) -> ObjectId) {
        match self {
            Generated::Box(b) => {
                for p in &mut b.plates {
                    p.outline = f(p.outline);
                    for h in &mut p.holes {
                        *h = f(*h);
                    }
                }
            }
            Generated::ReliefShapes(r) => {
                for s in &mut r.sources {
                    s.shape = f(s.shape);
                }
            }
            Generated::FitJoints(r) => {
                for s in &mut r.design {
                    s.id = f(s.id);
                }
                for s in &mut r.last {
                    s.id = f(s.id);
                }
            }
        }
    }

    /// The shapes the record names (a fitted set's drawn shapes; its last shapes are the same ones).
    pub fn shapes(&self) -> Vec<ObjectId> {
        match self {
            Generated::Box(b) => b
                .plates
                .iter()
                .flat_map(|p| std::iter::once(p.outline).chain(p.holes.iter().copied()))
                .collect(),
            Generated::ReliefShapes(r) => r.sources.iter().map(|s| s.shape).collect(),
            Generated::FitJoints(r) => r.design.iter().map(|s| s.id).collect(),
        }
    }

    /// Whether the record still holds in a scope with shapes `loops`, for group `group`: every shape it names is there once,
    /// and a box's plates (a fitted set's drawn shapes) are the group's own shapes, all of them.
    fn holds(&self, group: i64, loops: &[LoopData]) -> bool {
        let named = self.shapes();
        let mut seen = std::collections::HashSet::new();
        if named.iter().any(|id| !id.is_real() || !seen.insert(*id)) {
            return false;
        }
        let count = |id: &ObjectId| loops.iter().filter(|l| l.id == *id).count();
        match self {
            Generated::Box(_) | Generated::FitJoints(_) => {
                let members: std::collections::HashSet<ObjectId> = loops
                    .iter()
                    .filter(|l| l.grp == Some(group))
                    .map(|l| l.id)
                    .collect();
                members == seen && named.iter().all(|id| count(id) == 1)
            }
            Generated::ReliefShapes(_) => named.iter().all(|id| count(id) == 1),
        }
    }
}

/// Reads a record leniently: one of a kind or a version this build does not know (written by a later version) is dropped,
/// so the file still loads and the set is detached, never misread.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Generated>, D::Error> {
    let v = Option::<serde_json::Value>::deserialize(d)?;
    Ok(v.and_then(|v| serde_json::from_value::<Generated>(v).ok())
        .filter(|g| g.version() <= g.known()))
}

/// Drops the records that no longer hold in their scope (the drawing, or a Part), the outside cut of a box when that
/// operation is gone, and the source of a text along a shape when that shape is gone from the text's scope. Returns true when
/// something was dropped.
pub fn repair(d: &mut ProjectData) -> bool {
    let ops: Vec<OperationId> = d.ops.iter().map(|o| o.id).collect();
    let mut changed = drop_recipes(&mut d.groups, &d.loops);
    changed |= repair_scope(&mut d.groups, &d.loops, &ops);
    for p in &mut d.parts {
        changed |= drop_recipes(&mut p.groups, &p.loops);
        changed |= repair_scope(&mut p.groups, &p.loops, &ops);
    }
    changed
}

/// Drops what names a shape id that more than one shape of its scope has: the records, and the source of a text along a
/// shape. Run by `ids::normalize` before it renumbers the repeats: afterwards the first of them is alone with the id, and
/// [`repair`] would take it for the shape that was meant. An ambiguous reference is dropped, never pointed at one of them.
/// Returns true when something was dropped.
pub(crate) fn drop_ambiguous(d: &mut ProjectData) -> bool {
    let mut changed = forget_repeated(&mut d.groups, &d.loops);
    for p in &mut d.parts {
        changed |= forget_repeated(&mut p.groups, &p.loops);
    }
    changed
}

fn forget_repeated(groups: &mut Vec<ShapeGroup>, loops: &[LoopData]) -> bool {
    let mut seen = std::collections::HashSet::new();
    let repeated: std::collections::HashSet<ObjectId> = loops
        .iter()
        .map(|l| l.id)
        .filter(|id| !seen.insert(*id))
        .collect();
    if repeated.is_empty() {
        return false;
    }
    let before = groups.len();
    let names = |r: &Generated| r.shapes().iter().any(|id| repeated.contains(id));
    // a relief recipe's group has no shapes and is nothing without its record
    groups.retain(|g| !matches!(&g.generated, Some(r @ Generated::ReliefShapes(_)) if names(r)));
    let mut changed = groups.len() != before;
    for g in groups.iter_mut() {
        if g.generated.as_ref().is_some_and(names) {
            g.generated = None;
            changed = true;
        }
        if let Some(t) = &mut g.text {
            if t.path_src.is_some_and(|s| repeated.contains(&s)) {
                t.path_src = None;
                changed = true;
            }
        }
    }
    changed
}

/// Removes the groups of relief recipes that no longer hold: such a group has no shapes and is nothing without its record.
fn drop_recipes(groups: &mut Vec<ShapeGroup>, loops: &[LoopData]) -> bool {
    let before = groups.len();
    groups.retain(
        |g| !matches!(&g.generated, Some(r @ Generated::ReliefShapes(_)) if !r.holds(g.id, loops)),
    );
    groups.len() != before
}

fn repair_scope(groups: &mut [ShapeGroup], loops: &[LoopData], ops: &[OperationId]) -> bool {
    let mut changed = false;
    for g in groups.iter_mut() {
        if let Some(r) = &mut g.generated {
            if !r.holds(g.id, loops) {
                g.generated = None;
                changed = true;
            } else if let Generated::Box(b) = r {
                if b.cut.is_some_and(|c| !ops.contains(&c)) {
                    b.cut = None;
                    changed = true;
                }
            }
        }
        if let Some(t) = &mut g.text {
            if t.path_src
                .is_some_and(|s| loops.iter().filter(|l| l.id == s).count() != 1)
            {
                t.path_src = None;
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests;
