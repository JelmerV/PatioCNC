//! Modify-menu commands on the selected shapes and placed Parts (Ext 2a-2): duplicate, offset, combine, mirror, mirror-copy,
//! rotate by an angle, and adding a drawn shape. Each makes one step; the ones that make new objects select them.

use crate::selection::Selection;
use std::collections::{BTreeSet, HashMap};

use super::reshape::put_back;
use super::{did_nothing, plug_lost, run, run_selecting, Outcome};
use crate::document::edit::{Change, EditError, ListEdit};
use crate::document::{Document, FrameOf};
use crate::i18n::{tr, tr_f};
use crate::ids::{self, ObjectId};
use crate::model::{LoopData, Operation, PartInstance, ProjectData, ShapeGroup};
use crate::shapes::numbers;
use crate::{flute, parts, shapes, why};

/// What [`copy_things`] made.
pub(super) struct Copies {
    /// Each copied shape or instance with its copy.
    pub pairs: Vec<(ObjectId, ObjectId)>,
    /// The placed texts made for copied letters.
    pub texts: Vec<i64>,
}

/// Copies the shapes and instances `sel` in the same place. A copy is not an original of its original's live array.
pub(super) fn copy_things(d: &mut ProjectData, sel: &Selection) -> Copies {
    let pos = ids::positions(d, sel);
    let mut new = Vec::with_capacity(pos.len());
    let mut text_copies: HashMap<i64, Option<i64>> = HashMap::new();
    for i in pos {
        let orig = d.loops[i].id;
        let mut l = d.loops[i].clone();
        shapes::as_copy(&mut l);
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
    let placed: Vec<ObjectId> = (d.instances.iter().map(|i| i.id))
        .filter(|id| sel.contains(id))
        .collect();
    let mut instances = Vec::with_capacity(placed.len());
    for id in placed {
        instances.extend(parts::duplicate_instance(d, id, 0.0, 0.0).map(|to| (id, to)));
    }
    let mut pairs = Vec::with_capacity(new.len() + instances.len());
    for (orig, mut l) in new {
        let to = ids::fresh(d);
        l.id = to;
        d.loops.push(l);
        shapes::tabs_copy(&mut d.ops, orig, to);
        pairs.push((orig, to));
    }
    flute::copied(&mut d.ops, &pairs);
    pairs.extend(instances);
    let mut texts: Vec<i64> = text_copies.into_values().flatten().collect();
    texts.sort_unstable();
    Copies { pairs, texts }
}

/// Duplicate: copies of the selected shapes and instances in the same place; the copies become the selection. None when a selected shape
/// belongs to a Part that is not selected (`why::group_shape`).
pub fn duplicate(doc: &mut Document, sel: &Selection) -> Result<Outcome<Selection>, EditError> {
    if let Some(why) = why::second_plug(doc.data(), sel) {
        return Ok(did_nothing(doc, tr("Duplicate"), why));
    }
    run_selecting(
        doc,
        Some(tr("Duplicate")),
        |d| match why::group_shape(d, sel) {
            Some(_) => Selection::new(),
            None => copy_things(d, sel).pairs.into_iter().map(|p| p.1).collect(),
        },
        |fresh| (!fresh.is_empty()).then(|| fresh.clone()),
    )
}

/// What [`offset`] did besides its step: shapes left out because they are open, and ones too small to shrink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OffsetSkips {
    pub open: usize,
    pub vanished: usize,
}

/// Grows (or shrinks) the selected closed shapes by `dist` mm. With `keep` the originals stay and the results are added;
/// otherwise a result replaces its original. The results become the selection. The registered Offset tool
/// (`tools::offset`) plans the same edits and commits them through `commands::tools::commit`.
pub fn offset(
    doc: &mut Document,
    sel: &Selection,
    dist: f64,
    keep: bool,
) -> Result<Outcome<OffsetSkips>, EditError> {
    let ctx = crate::tools::ToolContext {
        selection: sel,
        lifts: None,
        ..crate::tools::ToolContext::of(doc)
    };
    let lifted = parts::lift::needs(doc.data(), sel).then(|| parts::lift::lift(doc.data(), sel));
    let (edits, skips, kept_native) = match &lifted {
        Some(Err(_)) => Default::default(),
        Some(Ok(l)) => {
            let ctx = crate::tools::ToolContext {
                data: &l.data,
                selection: &l.selection,
                ..ctx
            };
            crate::tools::offset::plan_dist(&ctx, dist, keep)
        }
        None => crate::tools::offset::plan_dist(&ctx, dist, keep),
    };
    let plan = crate::tools::ToolPlan {
        key: ctx.key(
            crate::tools::offset::ID,
            &crate::settings::Values::defaults(crate::tools::offset::DESCRIPTOR.fields),
        ),
        label: crate::tools::offset::DESCRIPTOR.title,
        edits,
        notes: vec![],
        select: crate::tools::AfterSelect::Results,
        to_polyline: vec![],
        kept_native,
        lifted: lifted.and_then(Result::ok).map(|_| sel.clone()),
    };
    let consumed = super::tools::consumed(doc, &plan);
    let o = run_selecting(
        doc,
        Some(tr(plan.label)),
        |d| plan.apply_to(d),
        |sel| Some(sel.clone()),
    )?;
    doc.note_consumed_curves(consumed);
    Ok(Outcome {
        value: skips,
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
        let Some(b) = parts::selection_bbox(d, sel).filter(|_| why::stays(d, sel).is_none()) else {
            return;
        };
        // one centre for the loose shapes and the placed groups: the selection is mirrored as one piece
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let all = &numbers::with_results(d, sel);
        let tabs0 = shapes::tab_positions(&d.loops, &d.ops, all);
        let (loops, ops) = (&mut d.loops, &mut d.ops);
        if shapes::mirror_selection_about(loops, ops, all, left_right, c, &tabs0) {
            for l in d.loops.iter().filter(|l| all.contains(&l.id)) {
                numbers::mirrored(&mut d.groups, l);
            }
        }
        parts::mirror_instances_about(d, sel, left_right, c);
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
    if let Some(why) = why::second_plug(doc.data(), sel) {
        return Ok(did_nothing(doc, label, why));
    }
    let copy = |d: &mut ProjectData| {
        let whole = parts::selection_bbox(d, sel);
        let Some(b) = whole.filter(|_| why::editable(d, sel).is_none()) else {
            return vec![];
        };
        // one line for the loose shapes and the placed groups: the copy is the mirror image of the whole selection
        let axis = shapes::mirror_copy_axis(b, left_right, gap);
        let from: Vec<ObjectId> = ids::positions(d, sel)
            .into_iter()
            .map(|i| d.loops[i].id)
            .collect();
        let mut f = shapes::mirror_copy_selection_at(d, sel, left_right, axis);
        let copies: Vec<_> = from.into_iter().zip(f.iter().copied()).collect();
        flute::copied(&mut d.ops, &copies);
        f.extend(parts::mirror_copy_instances_at(d, sel, left_right, axis));
        f
    };
    if let Some(why) = plug_lost(doc.data(), copy) {
        return Ok(did_nothing(doc, label, why));
    }
    let o = run_selecting(doc, Some(label), copy, |made| {
        (!made.is_empty()).then(|| made.iter().copied().collect())
    })?;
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
        if why::stays(d, sel).is_some() {
            return;
        }
        rotate_all(d, sel, c, deg);
    })
}

/// Turns the shapes and placed groups in `sel`, and the results that go along ([`numbers::with_results`]).
fn rotate_all(d: &mut ProjectData, sel: &Selection, c: [f64; 2], deg: f64) {
    let all = &numbers::with_results(d, sel);
    let tabs0 = shapes::tab_positions(&d.loops, &d.ops, all);
    shapes::rotate_selection(&mut d.loops, &mut d.ops, all, c, deg, &tabs0);
    parts::rotate_instances(d, sel, c, deg);
}

/// Adds a drawn shape with a new id, which becomes the selection.
pub fn add_shape(doc: &mut Document, mut l: LoopData) -> Result<Outcome<ObjectId>, EditError> {
    let o = run_selecting(
        doc,
        None,
        |d| {
            l.id = ids::fresh(d);
            let id = l.id;
            d.loops.push(l);
            id
        },
        |id| Some([*id].into_iter().collect()),
    )?;
    Ok(o)
}

/// The selection as it is when a turn begins: every frame of a handle drag starts from it again.
#[derive(Debug, Clone, Default)]
pub struct TurnStart {
    shapes: Vec<LoopData>,
    /// The linked fillets of picked corners of `shapes`: their numbers are those of the points `shapes` had.
    fillets: Vec<ShapeGroup>,
    instances: Vec<PartInstance>,
    /// `shapes::tab_positions` of the selected shapes.
    tabs: Vec<(usize, usize, [f64; 2])>,
}

impl TurnStart {
    pub fn of(d: &ProjectData, sel: &Selection) -> Self {
        let all = &numbers::with_results(d, sel);
        let shapes = d.loops.iter().filter(|l| all.contains(&l.id));
        let fillets = (d.groups.iter()).filter(|g| numbers::reads(g, |id| all.contains(&id)));
        let instances = d.instances.iter().filter(|i| sel.contains(&i.id));
        Self {
            shapes: shapes.cloned().collect(),
            fillets: fillets.cloned().collect(),
            instances: instances.cloned().collect(),
            tabs: shapes::tab_positions(&d.loops, &d.ops, all),
        }
    }
}

/// The changes that turn the selection by `deg` degrees about `pivot` from how it was in `start`, loose shapes and placed groups as
/// one piece, with the manual tabs of the shapes following them. Only the selected shapes and groups and the operations whose tabs
/// move are replaced. Nothing turns when something in the selection stays where it is (`why::stays`).
fn rotate_changes(
    d: &ProjectData,
    sel: &Selection,
    start: &TurnStart,
    pivot: [f64; 2],
    deg: f64,
) -> Vec<Change> {
    if why::stays(d, sel).is_some() {
        return vec![];
    }
    let tabs0 = &start.tabs;
    let all: Selection = (sel.iter().copied())
        .chain(start.shapes.iter().map(|l| l.id))
        .collect();
    let orig: HashMap<ObjectId, &LoopData> = start.shapes.iter().map(|l| (l.id, l)).collect();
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
    shapes::rotate_selection(&mut loops, &mut ops, &all, pivot, deg, tabs0);
    let mut out: Vec<Change> = loops
        .into_iter()
        .filter(|l| cur.get(&l.id).copied() != Some(l))
        .map(|l| Change::Shape(ListEdit::Replace { id: l.id, value: l }))
        .collect();
    out.extend(put_back(&start.fillets, d));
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
    let was: HashMap<ObjectId, &PartInstance> = start.instances.iter().map(|i| (i.id, i)).collect();
    out.extend(d.instances.iter().filter_map(|now| {
        let mut value = (*was.get(&now.id)?).clone();
        if sel.contains(&now.id) {
            parts::turn(&mut value, pivot, deg);
        }
        let id = now.id;
        (value != *now).then_some(Change::Instance(ListEdit::Replace { id, value }))
    }));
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
    let start = TurnStart::of(doc.data(), sel);
    let changes = rotate_changes(doc.data(), sel, &start, pivot, deg);
    super::commit(doc, None, changes, true)
}

/// One frame of a rotate-handle drag: the selection goes back to `start`, how it was when the drag began, then turns `deg` degrees
/// about `pivot`.
pub fn rotate_drag(
    doc: &mut Document,
    sel: &Selection,
    start: &TurnStart,
    pivot: [f64; 2],
    deg: f64,
) -> Result<Outcome<()>, EditError> {
    let changes = rotate_changes(doc.data(), sel, start, pivot, deg);
    super::commit(doc, None, changes, true)
}

/// One frame of a resize-handle drag: the shapes in `orig` go back to how they were when the drag began, then the selected
/// shapes are fitted from box `old` to box `new`. Nothing is resized when something in the selection keeps its size (`why::keeps_size`).
pub fn resize_drag(
    doc: &mut Document,
    sel: &Selection,
    orig: &[(ObjectId, LoopData)],
    old: [f64; 4],
    new: [f64; 4],
) -> Result<Outcome<()>, EditError> {
    if why::keeps_size(doc.data(), sel) {
        return super::commit(doc, None, vec![], true);
    }
    let orig_map: HashMap<ObjectId, &LoopData> = orig.iter().map(|(id, l)| (*id, l)).collect();
    let ids: Selection = sel
        .iter()
        .copied()
        .chain(orig_map.keys().copied())
        .collect();
    let mut changes = super::update_shapes(doc.data(), &ids, |l| {
        if let Some(o) = orig_map.get(&l.id) {
            *l = (*o).clone();
        }
        if sel.contains(&l.id) {
            shapes::fit_to_bbox(&mut [l], old, new);
        }
    });
    // the corners picked on them have the numbers of then, too
    doc.frame(FrameOf::Size(sel.clone()), |doc, began| {
        let fillets = (began.groups.iter()).filter(|g| numbers::reads(g, |id| ids.contains(&id)));
        changes.extend(put_back(&fillets.cloned().collect::<Vec<_>>(), doc.data()));
        super::commit(doc, None, changes, true)
    })
}

/// What one frame of the selection bar changes.
#[derive(Debug, Clone, Default)]
pub struct BarEdit {
    /// Fit the selected shapes from their box (first) to a new box (second): the X, Y, width and height fields. Left out when
    /// something in the selection keeps its size.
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
    let fit = e.fit.filter(|_| !why::keeps_size(d, sel));
    let mut touched: Selection = if fit.is_some() {
        sel.clone()
    } else {
        Selection::new()
    };
    if let Some((ids, ..)) = &naming {
        touched.extend(ids.iter().copied());
    }
    let mut changes = super::update_shapes(d, &touched, |l| {
        if let Some((old, new)) = fit {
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
    run(doc, Some(tr("Nest shapes")), |d| place(d, moves))
}

/// The placements of [`nest`], on a working copy (shared with the Nest tool's plan, `crate::tools::nest`).
pub(crate) fn place(d: &mut ProjectData, moves: &[Placement]) {
    for m in moves {
        let b = m.bbox;
        let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        if m.angle != 0.0 {
            rotate_all(d, &m.unit, c, m.angle);
        }
        let Some(nb) = parts::selection_bbox(d, &m.unit) else {
            continue;
        };
        parts::translate_selection(d, &m.unit, m.at[0] - nb[0], m.at[1] - nb[1]);
    }
}
