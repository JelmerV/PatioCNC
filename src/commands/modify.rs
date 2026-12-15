//! Modify-menu commands on the selected shapes and placed Parts (Ext 2a-2): duplicate, offset, combine, mirror, mirror-copy,
//! rotate by an angle, and adding a drawn shape. Each makes one step; the ones that make new objects select them.

use crate::selection::Selection;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::{run, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::Document;
use crate::i18n::{tr, tr_f};
use crate::ids::{self, ObjectId};
use crate::model::{LoopData, Operation, ProjectData};
use crate::{parts, shapes};

/// Duplicate: copies of the selected shapes and instances in the same place; the copies become the selection.
pub fn duplicate(doc: &mut Document, sel: &Selection) -> Result<Outcome<Selection>, EditError> {
    let o = run(doc, Some(tr("Duplicate")), |d| {
        let pos = ids::positions(d, sel);
        let mut new = Vec::with_capacity(pos.len());
        let mut gc = shapes::GroupCopies::new(&d.loops);
        let mut text_copies: HashMap<i64, Option<i64>> = HashMap::new();
        for i in pos {
            let orig = d.loops[i].id;
            let mut l = d.loops[i].clone();
            gc.apply(&mut l); // a copy of a group is a group of its own (and gets id = 0)
                              // a copy of a placed text is a text of its own (listed in the panel, editable); a copy of an imported drawing's
                              // shape is loose
            l.grp = l.grp.and_then(|g| {
                *text_copies
                    .entry(g)
                    .or_insert_with(|| shapes::copy_text_group(d, g))
            });
            new.push((orig, l));
        }
        // a duplicated instance is a new placement of the same Part, in the same place, as a duplicated shape is
        let mut fresh: Selection = parts::duplicate_instances(d, sel, 0.0, 0.0)
            .into_iter()
            .collect();
        for (orig, mut l) in new {
            let to = ids::fresh(d);
            l.id = to;
            d.loops.push(l);
            shapes::tabs_copy(&mut d.ops, orig, to);
            fresh.insert(to);
        }
        fresh
    })?;
    doc.set_selection(o.value.clone());
    Ok(o)
}

/// What [`offset`] did besides its step: shapes left out because they are open, and ones too small to shrink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OffsetSkips {
    pub open: usize,
    pub vanished: usize,
}

/// Grows (or shrinks) the selected closed shapes by `dist` mm. With `keep` the originals stay and the results are added;
/// otherwise a result replaces its original. The results become the selection.
pub fn offset(
    doc: &mut Document,
    sel: &Selection,
    dist: f64,
    keep: bool,
) -> Result<Outcome<OffsetSkips>, EditError> {
    let o = run(doc, Some(tr("Offset")), |d| {
        let mut skips = OffsetSkips::default();
        let mut added: Vec<LoopData> = vec![];
        let mut replaced: Vec<ObjectId> = vec![];
        let mut removed: Vec<ObjectId> = vec![];
        for pos in ids::positions(d, sel) {
            let l = d.loops[pos].clone();
            let id = l.id;
            if !l.closed() {
                skips.open += 1;
                continue;
            }
            let mut res = shapes::offset_loop(&l, dist);
            if res.is_empty() {
                skips.vanished += 1;
                continue;
            }
            if keep {
                added.extend(res);
            } else if res.len() == 1 {
                let mut nl = res.swap_remove(0);
                nl.id = id;
                d.loops[pos] = nl;
                replaced.push(id);
            } else {
                removed.push(id);
                added.extend(res);
            }
        }
        if !removed.is_empty() {
            let rem_set: HashSet<ObjectId> = removed.iter().copied().collect();
            d.loops.retain(|l| !rem_set.contains(&l.id));
            shapes::tabs_drop(&mut d.ops, &removed);
        }
        let start = d.loops.len();
        d.loops.extend(added);
        ids::normalize(d);
        let fresh = d.loops[start..].iter().map(|l| l.id);
        (
            skips,
            replaced.iter().copied().chain(fresh).collect::<Selection>(),
        )
    })?;
    let (skips, new_sel) = o.value;
    doc.set_selection(new_sel);
    Ok(Outcome {
        value: skips,
        changed: o.changed,
        revision: o.revision,
    })
}

/// Combine: `result` (the union, difference, intersection or exclusion of the shapes `ids`) is added, and with `keep`
/// false the shapes `ids` go. The results become the selection.
pub fn combine(
    doc: &mut Document,
    ids_in: &[ObjectId],
    result: Vec<LoopData>,
    keep: bool,
) -> Result<Outcome<()>, EditError> {
    let o = run(doc, Some(tr("Combine shapes")), |d| {
        if !keep {
            let idx_set: HashSet<ObjectId> = ids_in.iter().copied().collect();
            d.loops.retain(|l| !idx_set.contains(&l.id));
            shapes::tabs_drop(&mut d.ops, ids_in);
        }
        let start = d.loops.len();
        d.loops.extend(result);
        ids::normalize(d);
        d.loops[start..].iter().map(|l| l.id).collect::<Selection>()
    })?;
    doc.set_selection(o.value);
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Mirrors the selection about its own centre, left to right or top to bottom; manual tabs follow their shapes.
pub fn mirror(
    doc: &mut Document,
    sel: &Selection,
    left_right: bool,
) -> Result<Outcome<()>, EditError> {
    let label = if left_right {
        tr("Mirror left to right")
    } else {
        tr("Mirror top to bottom")
    };
    run(doc, Some(label), |d| {
        let tabs0 = shapes::tab_positions(&d.loops, &d.ops, sel);
        shapes::mirror_selection(&mut d.loops, &mut d.ops, sel, left_right, &tabs0);
        parts::mirror_instances(d, sel, left_right);
    })
}

/// Mirror-copy: a mirrored copy of the selection beside it (left to right) or above it (top to bottom), `gap` mm away; the
/// copy becomes the selection.
pub fn mirror_copy(
    doc: &mut Document,
    sel: &Selection,
    left_right: bool,
    gap: f64,
) -> Result<Outcome<()>, EditError> {
    let label = if left_right {
        tr("Mirror-copy left to right")
    } else {
        tr("Mirror-copy top to bottom")
    };
    let o = run(doc, Some(label), |d| {
        let mut f = shapes::mirror_copy_selection(d, sel, left_right, gap);
        f.extend(parts::mirror_copy_instances(d, sel, left_right, gap));
        f
    })?;
    if !o.value.is_empty() {
        doc.set_selection(o.value.into_iter().collect());
    }
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Turns the selection by `deg` degrees (counter-clockwise is positive) about `c`; manual tabs follow their shapes.
pub fn rotate(
    doc: &mut Document,
    sel: &Selection,
    c: [f64; 2],
    deg: f64,
) -> Result<Outcome<()>, EditError> {
    let label = tr_f("Rotate {deg}°", &[("deg", &deg)]);
    run(doc, Some(&label), |d| {
        let tabs0 = shapes::tab_positions(&d.loops, &d.ops, sel);
        shapes::rotate_selection(&mut d.loops, &mut d.ops, sel, c, deg, &tabs0);
        parts::rotate_instances(d, sel, c, deg);
    })
}

/// Adds a drawn shape with a new id, which becomes the selection.
pub fn add_shape(doc: &mut Document, mut l: LoopData) -> Result<Outcome<ObjectId>, EditError> {
    let o = run(doc, None, |d| {
        l.id = ids::fresh(d);
        let id = l.id;
        d.loops.push(l);
        id
    })?;
    doc.set_selection([o.value].into_iter().collect());
    Ok(o)
}

/// The changes that turn the selected shapes (each from `orig` when it is there, else as it is now) by `deg` degrees about
/// `pivot`, with the manual tabs listed in `tabs0` (`shapes::tab_positions`, taken at the start) following them. Only the
/// selected shapes and the operations whose tabs move are replaced.
fn rotate_changes(
    d: &ProjectData,
    sel: &Selection,
    orig: &[(ObjectId, LoopData)],
    pivot: [f64; 2],
    deg: f64,
    tabs0: &[(usize, usize, [f64; 2])],
) -> Vec<Change> {
    let orig: HashMap<ObjectId, &LoopData> = orig.iter().map(|(id, l)| (*id, l)).collect();
    let cur: HashMap<ObjectId, &LoopData> = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id) || orig.contains_key(&l.id))
        .map(|l| (l.id, l))
        .collect();
    let mut loops: Vec<LoopData> = d
        .loops
        .iter()
        .filter(|l| cur.contains_key(&l.id))
        .map(|l| orig.get(&l.id).map_or_else(|| l.clone(), |o| (*o).clone()))
        .collect();
    let touched: BTreeSet<usize> = tabs0.iter().map(|t| t.0).collect();
    let mut ops: Vec<Operation> = d.ops.clone();
    shapes::rotate_selection(&mut loops, &mut ops, sel, pivot, deg, tabs0);
    let mut out: Vec<Change> = loops
        .into_iter()
        .filter(|l| cur.get(&l.id).copied() != Some(l))
        .map(|l| Change::Shape(ListEdit::Replace { id: l.id, value: l }))
        .collect();
    for i in touched {
        if let (Some(a), Some(b)) = (ops.get(i), d.ops.get(i)) {
            if a != b {
                out.push(Change::Operation(Box::new(ListEdit::Replace {
                    id: a.id,
                    value: a.clone(),
                })));
            }
        }
    }
    out
}

/// One frame of turning the selection with the angle field: by `deg` degrees about `pivot`, joining the open gesture;
/// manual tabs follow their shapes.
pub fn rotate_frame(
    doc: &mut Document,
    sel: &Selection,
    pivot: [f64; 2],
    deg: f64,
) -> Result<Outcome<()>, EditError> {
    let d = doc.data();
    let tabs0 = shapes::tab_positions(&d.loops, &d.ops, sel);
    let changes = rotate_changes(d, sel, &[], pivot, deg, &tabs0);
    super::commit(doc, None, changes, true)
}

/// One frame of a rotate-handle drag: the shapes in `orig` go back to how they were when the drag began, then the selection
/// turns `deg` degrees about `pivot` with the tabs `tabs0` taken then.
pub fn rotate_drag(
    doc: &mut Document,
    sel: &Selection,
    orig: &[(ObjectId, LoopData)],
    pivot: [f64; 2],
    deg: f64,
    tabs0: &[(usize, usize, [f64; 2])],
) -> Result<Outcome<()>, EditError> {
    let changes = rotate_changes(doc.data(), sel, orig, pivot, deg, tabs0);
    super::commit(doc, None, changes, true)
}

/// One frame of a resize-handle drag: the shapes in `orig` go back to how they were when the drag began, then the selected
/// shapes are fitted from box `old` to box `new`.
pub fn resize_drag(
    doc: &mut Document,
    sel: &Selection,
    orig: &[(ObjectId, LoopData)],
    old: [f64; 4],
    new: [f64; 4],
) -> Result<Outcome<()>, EditError> {
    let orig_map: HashMap<ObjectId, &LoopData> = orig.iter().map(|(id, l)| (*id, l)).collect();
    let ids: Selection = sel
        .iter()
        .copied()
        .chain(orig_map.keys().copied())
        .collect();
    let changes = super::update_shapes(doc.data(), &ids, |l| {
        if let Some(o) = orig_map.get(&l.id) {
            *l = (*o).clone();
        }
        if sel.contains(&l.id) {
            shapes::fit_to_bbox(&mut [l], old, new);
        }
    });
    super::commit(doc, None, changes, true)
}

/// What one frame of the selection bar changes.
#[derive(Debug, Clone, Default)]
pub struct BarEdit {
    /// Fit the selected shapes from their box (first) to a new box (second): the X, Y, width and height fields.
    pub fit: Option<([f64; 4], [f64; 4])>,
    /// A new name for the object made of these shapes.
    pub name: Option<(Vec<ObjectId>, String)>,
    /// Attach the selected shapes to an operation or detach them from it (the Used by chips).
    pub link: Option<(crate::ids::OperationId, shapes::Membership)>,
}

/// One frame of the selection bar, joining the open gesture (typing a value, dragging a number). The box and the name
/// are one typed batch on the shapes they name: the name as `objects::set_name` gives it (the first shape of the unit
/// holds it, the others lose any older one, a placed Part takes it as it is, and an empty name takes it away). A Used
/// by chip is the project panel's intent ([`super::panel::Intent::UseShapes`]).
pub fn selection_bar_frame(
    doc: &mut Document,
    sel: &Selection,
    e: BarEdit,
) -> Result<Outcome<()>, EditError> {
    let d = doc.data();
    let naming = e.name.as_ref().map(|(unit, name)| {
        let ids: Selection = unit.iter().copied().collect();
        let name = if name.trim().is_empty() { "" } else { name };
        (ids, unit.first().copied(), name)
    });
    let mut touched: Selection = if e.fit.is_some() {
        sel.clone()
    } else {
        Selection::new()
    };
    if let Some((ids, ..)) = &naming {
        touched.extend(ids.iter().copied());
    }
    let mut changes = super::update_shapes(d, &touched, |l| {
        if let Some((old, new)) = e.fit {
            if sel.contains(&l.id) {
                shapes::fit_to_bbox(&mut [l], old, new);
            }
        }
        if let Some((ids, first, name)) = &naming {
            if ids.contains(&l.id) {
                l.name = if Some(l.id) == *first { name } else { "" }.to_string();
            }
        }
    });
    if let Some((ids, _, name)) = &naming {
        changes.extend(
            d.instances
                .iter()
                .filter(|i| ids.contains(&i.id) && i.name != *name)
                .map(|i| {
                    let mut value = i.clone();
                    value.name = name.to_string();
                    Change::Instance(ListEdit::Replace {
                        id: value.id,
                        value,
                    })
                }),
        );
    }
    let mut out = super::commit(doc, None, changes, true)?;
    if let Some((op, how)) = e.link {
        let intent = super::panel::Intent::UseShapes(sel.clone(), op, how);
        let linked = super::panel::apply(doc, &intent)?;
        out.changed.drawing |= linked.changed.drawing;
        out.changed.rest |= linked.changed.rest;
        out.revision = linked.revision;
    }
    Ok(out)
}

/// One nested unit: its objects, its box before nesting, the turn it takes and where its box's lower-left corner goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    pub unit: Selection,
    pub bbox: [f64; 4],
    pub angle: f64,
    pub at: [f64; 2],
}

/// Nest shapes: each unit turns about the centre of its box and moves so its box starts at its place, as one step.
pub fn nest(doc: &mut Document, moves: &[Placement]) -> Result<Outcome<()>, EditError> {
    run(doc, Some(tr("Nest shapes")), |d| {
        for m in moves {
            let b = m.bbox;
            let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            if m.angle != 0.0 {
                let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &m.unit);
                shapes::rotate_selection(&mut d.loops, &mut d.ops, &m.unit, c, m.angle, &tabs0);
                parts::rotate_instances(d, &m.unit, c, m.angle);
            }
            let Some(nb) = parts::selection_bbox(d, &m.unit) else {
                continue;
            };
            parts::translate_selection(d, &m.unit, m.at[0] - nb[0], m.at[1] - nb[1]);
        }
    })
}
