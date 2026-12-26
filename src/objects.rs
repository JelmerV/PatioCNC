//! The names of things as the user sees them, and the object list of the left panel.
//!
//! A shape can carry a name the user gave it ("Outer edge", "Mounting holes", "Lettering"). The object list ([`tree`]) shows one row
//! per thing a click picks as one (a shape, a placed text, a group; `selection::unit_of`), with its name, what it is and the operations
//! that cut it, and filters the rows by words typed in its search box. Hiding and locking a row sets the flags on every shape of it.
use crate::i18n::{n_, tr, tr_dyn, tr_f};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{Layer, LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::shapes::{self, DrawnAs};
use std::collections::{HashMap, HashSet};

/// The name of a stored operation kind, translated ("pocket" → "Pocket"); a string that names no kind as it is written.
/// (`OpKind::label` names a kind.)
pub fn op_kind_label(kind: &str) -> String {
    OpKind::parse(kind).map_or_else(|| kind.to_string(), OpKind::label)
}

/// What an operation is called: its own name, else its kind.
pub fn operation_name(op: &Operation) -> String {
    if op.name.trim().is_empty() {
        op.p.kind.label()
    } else {
        op.name.trim().to_string()
    }
}

/// The operation with this id, by name.
pub fn operation_name_of(d: &ProjectData, id: OperationId) -> Option<String> {
    d.ops.iter().find(|o| o.id == id).map(operation_name)
}

/// Geometry/unit kind for icon display, independent of translations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Point,
    Circle,
    Ellipse,
    Rect,
    /// A native shape that still is the polygon it was drawn as.
    Polygon,
    /// The same of a star.
    Star,
    Line,
    OpenPath,
    Shape,
    /// A native curve shape (CV2a): lines, arcs and cubics, kept exactly.
    Curve,
    Text,
    /// The outlines of a linked feature: a tile fill, an offset.
    Feature,
    /// A placed group.
    Group,
}

/// The layers of a row's shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerRef {
    /// Every shape of the row is on this layer id.
    Single(LayerId),
    /// A text or feature with shapes on several (sorted, each once), or a group (none).
    Mixed(Vec<LayerId>),
}

impl LayerRef {
    /// The single layer id when all shapes share one layer.
    pub fn single(&self) -> Option<LayerId> {
        match self {
            LayerRef::Single(id) => Some(*id),
            LayerRef::Mixed(_) => None,
        }
    }

    /// Every layer it is on.
    pub fn ids(&self) -> &[LayerId] {
        match self {
            LayerRef::Single(id) => std::slice::from_ref(id),
            LayerRef::Mixed(ids) => ids,
        }
    }
}

fn row_kind_name(rk: RowKind) -> &'static str {
    match rk {
        RowKind::Point => n_("Point"),
        RowKind::Circle => n_("Circle"),
        RowKind::Ellipse => n_("Ellipse"),
        RowKind::Rect => n_("Rectangle"),
        RowKind::Polygon => n_("Polygon"),
        RowKind::Star => n_("Star"),
        RowKind::Line => n_("Line"),
        RowKind::OpenPath => n_("Open path"),
        RowKind::Curve => n_("Curve"),
        _ => n_("Shape"),
    }
}

/// What kind of shape this is, untranslated (a key for `tr`).
pub fn shape_kind(l: &LoopData) -> &'static str {
    row_kind_name(shape_row_kind(l))
}

/// What kind of shape this is, translated, with the makeup of a plain curve: "Curve (3 lines, 1 arc, 2 curves)". One that is what it was
/// drawn as is just that ("Rectangle"), and one of straight lines alone is called as a polyline is ("Line", "Open path", "Shape").
pub fn shape_kind_text(l: &LoopData) -> String {
    let native = l.native();
    let row = shape_row_kind_with(l, native);
    let kind = tr_dyn(row_kind_name(row));
    match native.filter(|_| row == RowKind::Curve) {
        Some(n) => tr_f(
            "{kind} ({parts})",
            &[("kind", &kind), ("parts", &curve_makeup(n.contour()))],
        ),
        None => kind,
    }
}

/// The segments a curve is made of, counted by kind: "3 lines, 1 arc, 2 curves" (kinds it has none of are left out).
pub fn curve_makeup(c: &crate::curve::Contour) -> String {
    use crate::curve::Seg;
    let count = |f: fn(&Seg) -> bool| c.segs.iter().filter(|s| f(s)).count() as u64;
    let (lines, arcs, cubics) = (
        count(|s| matches!(s, Seg::Line { .. })),
        count(|s| matches!(s, Seg::Arc { .. })),
        count(|s| matches!(s, Seg::Cubic { .. })),
    );
    [
        (lines > 0).then(|| crate::i18n::tr_n(lines, "{n} line", "{n} lines")),
        (arcs > 0).then(|| crate::i18n::tr_n(arcs, "{n} arc", "{n} arcs")),
        (cubics > 0).then(|| crate::i18n::tr_n(cubics, "{n} curve", "{n} curves")),
    ]
    .into_iter()
    .flatten()
    // the separator is the language's: a list joined item by item through a translated pattern
    .reduce(|list, item| crate::i18n::tr_f("{list}, {item}", &[("list", &list), ("item", &item)]))
    .unwrap_or_default()
}

fn shape_row_kind_with(l: &LoopData, native: Option<&crate::model::native::Native>) -> RowKind {
    if let Some(n) = native {
        // one that is what it was drawn as is called that, as a legacy one is
        match shapes::drawn_as(l) {
            Some(DrawnAs::Rect { .. }) => RowKind::Rect,
            Some(DrawnAs::Circle) => RowKind::Circle,
            Some(DrawnAs::Ellipse) => RowKind::Ellipse,
            Some(DrawnAs::Polygon { ratio, .. }) => match ratio {
                None => RowKind::Polygon,
                Some(_) => RowKind::Star,
            },
            None if !n.contour().only_lines() => RowKind::Curve,
            None => lines_kind(l),
        }
    } else if l.pt.is_some() {
        RowKind::Point
    } else if l.cr.is_some() {
        RowKind::Circle
    } else if l.el.is_some() {
        RowKind::Ellipse
    } else if l.rc.is_some() {
        RowKind::Rect
    } else {
        lines_kind(l)
    }
}

/// The kind of a path of straight lines.
fn lines_kind(l: &LoopData) -> RowKind {
    match (l.closed(), l.pts.len()) {
        (true, _) => RowKind::Shape,
        (false, ..=4) => RowKind::Line,
        (false, _) => RowKind::OpenPath,
    }
}

/// Typed geometry kind of a single shape.
pub fn shape_row_kind(l: &LoopData) -> RowKind {
    shape_row_kind_with(l, l.native())
}

pub(crate) fn part_names(d: &ProjectData) -> HashSet<&str> {
    d.parts.iter().map(|p| p.name.trim()).collect()
}

/// Names the shapes of a row (the whole unit carries the name). An empty name takes it away. The text is kept as typed (a field being
/// typed in needs its spaces); the list shows it trimmed. True when something changed.
pub fn set_name(d: &mut ProjectData, shapes: &[ObjectId], name: &str) -> bool {
    let name = if name.trim().is_empty() { "" } else { name };
    let first = shapes.first().copied();
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    let inside = d.parts.iter_mut().map(|p| (&mut p.loops, &mut p.children));
    let (mut shapes, mut placed) = (vec![&mut d.loops], vec![&mut d.instances]);
    for (loops, children) in inside {
        shapes.push(loops);
        placed.push(children);
    }
    for l in shapes.into_iter().flatten() {
        if !set.contains(&l.id) {
            continue;
        }
        // the first shape holds the name; the others of the unit lose any older one, so the row shows one name
        let want = if Some(l.id) == first { name } else { "" };
        if l.name != want {
            l.name = want.to_string();
            changed = true;
        }
    }
    for i in placed.into_iter().flatten().filter(|i| set.contains(&i.id)) {
        if i.name != name {
            i.name = name.to_string();
            changed = true;
        }
    }
    changed
}

/// Renames a Part (its row in the list); an empty name is refused, since a Part is always called something. True when it changed.
pub fn rename_part(d: &mut ProjectData, part: ObjectId, name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    match d.parts.iter_mut().find(|p| p.id == part) {
        Some(p) if p.name != name => {
            p.name = name.to_string();
            true
        }
        _ => false,
    }
}

/// Hides or shows, locks or unlocks what a row stands for; what is in a group by its own id, in every copy. True when something changed.
pub fn set_hidden(d: &mut ProjectData, shapes: &[ObjectId], hidden: bool) -> bool {
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    let inside = d.parts.iter_mut().flat_map(|p| &mut p.loops);
    for l in d.loops.iter_mut().chain(inside) {
        if set.contains(&l.id) {
            changed |= l.hide != hidden;
            l.hide = hidden;
        }
    }
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in d.instances.iter_mut().chain(nested) {
        if set.contains(&i.id) {
            changed |= i.hide != hidden;
            i.hide = hidden;
        }
    }
    changed
}
pub fn set_locked(d: &mut ProjectData, shapes: &[ObjectId], locked: bool) -> bool {
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    let inside = (d.parts.iter_mut()).map(|p| (&mut p.loops, &mut p.groups));
    for (loops, groups) in std::iter::once((&mut d.loops, &mut d.groups)).chain(inside) {
        // the lock on a whole text or drawing goes with that of its shapes: what stays locked keeps a lock of its own
        let of = |g: &crate::model::ShapeGroup, l: &LoopData| l.grp == Some(g.id);
        for g in groups.iter_mut().filter(|g| g.locked && !locked) {
            if loops.iter().any(|l| of(g, l) && set.contains(&l.id)) {
                g.locked = false;
                changed = true;
                let others = loops.iter_mut().filter(|l| of(g, l));
                for l in others.filter(|l| !set.contains(&l.id)) {
                    l.lock = true;
                }
            }
        }
        for l in loops.iter_mut().filter(|l| set.contains(&l.id)) {
            changed |= l.lock != locked;
            l.lock = locked;
        }
    }
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in d.instances.iter_mut().chain(nested) {
        if set.contains(&i.id) {
            changed |= i.lock != locked;
            i.lock = locked;
        }
    }
    changed
}

mod layers;
#[cfg(test)]
mod tests;
mod tree;

pub use layers::*;
pub use tree::*;
