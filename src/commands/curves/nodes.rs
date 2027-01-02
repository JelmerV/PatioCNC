//! Commands on the nodes of curve shapes (curves everywhere AC1b): the type of nodes, deleting nodes with or without a refit,
//! deleting a segment, breaking at a node and joining two ends. The geometry is `curve::nodes`' work; here a shape's
//! operations, layer, name, tabs and place in the list go along. Each is one undo step or nothing, refused with its reason.
//!
//! - **Two shapes from one:** the first piece keeps the shape's id and place, the second is a copy of the shape with a new id at
//!   the end of the list, as Trim's pieces are.
//! - **One shape from two:** the first shape keeps its id, place, layer, name and direction, and is cut by the operations of
//!   both. A flute on it runs the way it did on the first: the join takes the first curve's flip, not the second's. Shapes that
//!   are not copied by the same live array are refused, as Join paths refuses them.
//! - **Manual tabs** keep their place on the outline, on the piece that place went to; where a refit changed the outline, the
//!   nearest place. A tab on a deleted segment goes with it.
//!   Tabs on an open path do nothing, and are there again when it is closed.
//! - **The chosen start** keeps its place on the outline too. Opening a curve drops it: it is for a closed outline.
use super::{
    contour_to_edit, nodes_editable, put_contour, set_contour, shape_to_edit, CurveCommandError,
};
use crate::commands::{outcome, run_selecting, Outcome};
use crate::curve::{Contour, CurveError, Edited, JoinEnds, Moves, NodeType};
use crate::document::{Changed, Document};
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData};
use crate::selection::Selection;
use crate::shapes::keep::{Became, Carried, Succession};
use crate::{i18n, shapes, why};
use std::collections::BTreeSet;

/// What [`set_node_types`] did.
#[derive(Clone, Debug, PartialEq)]
pub struct TypesSet {
    /// How many of the nodes have the type now.
    pub set: usize,
    /// The nodes that could not take it, with why ([`why::curve_edit`] says it).
    pub refused: Vec<(usize, CurveError)>,
}

/// Gives the nodes `nodes` of the curve `id` the type `t` ([`Contour::with_node_types`]), as one step: each that can take it, in
/// order; the others stay as they are and are listed. Refused when none can. A primitive whose nodes are all of the type they have
/// already keeps its record: that is no edit.
pub fn set_node_types(
    doc: &mut Document,
    id: ObjectId,
    nodes: &BTreeSet<usize>,
    t: NodeType,
) -> Result<Outcome<TypesSet>, CurveCommandError> {
    let c = curve_to_edit(doc, id)?;
    let (m, refused) = c.with_node_types(nodes, t);
    let set = nodes.len() - refused.len();
    if let (0, Some((_, e))) = (set, refused.first()) {
        return Err(CurveCommandError::Curve(*e));
    }
    let drawn = doc.data().loops.iter().find(|l| l.id == id);
    let drawn = drawn.is_some_and(|l| l.primitive().is_some());
    let as_it_was = (m.start, &m.segs) == (c.start, &c.segs)
        && (0..c.node_count()).all(|k| m.node_type(k) == c.node_type(k));
    let changed = if m == c || drawn && as_it_was {
        Changed::default()
    } else {
        set_contour(doc, id, m, false)?.changed
    };
    Ok(outcome(doc, TypesSet { set, refused }, changed))
}

/// Deletes the nodes `nodes` of the curve `id`, as one step: with `refit` the segments between the nodes that stay are fitted to
/// the removed shape ([`Contour::without_nodes_refit`]), without it they are as [`Contour::without_nodes`] says.
pub fn delete_nodes(
    doc: &mut Document,
    id: ObjectId,
    nodes: &BTreeSet<usize>,
    refit: bool,
) -> Result<Outcome<()>, CurveCommandError> {
    let c = curve_to_edit(doc, id)?;
    let c = if refit {
        c.without_nodes_refit(nodes)
    } else {
        c.without_nodes(nodes)
    };
    let c = c.map_err(CurveCommandError::Curve)?;
    put_contour(doc, id, c, i18n::tr("Delete nodes"), None)
}

/// Deletes segment `seg` of the curve `id` ([`Contour::without_seg`]): a closed curve opens there, an open one becomes the pieces
/// beside it. The value, and the new selection, are the pieces.
pub fn delete_segment(
    doc: &mut Document,
    id: ObjectId,
    seg: usize,
) -> Result<Outcome<Vec<ObjectId>>, CurveCommandError> {
    let e = curve_to_edit(doc, id)?.without_seg(seg);
    take_apart(doc, id, e, i18n::tr("Delete segment"))
}

/// Breaks the curve `id` at node `node` ([`Contour::broken_at`]): a closed curve opens there, an open one becomes two. The value,
/// and the new selection, are the pieces.
pub fn break_at_node(
    doc: &mut Document,
    id: ObjectId,
    node: usize,
) -> Result<Outcome<Vec<ObjectId>>, CurveCommandError> {
    let e = curve_to_edit(doc, id)?.broken_at(node);
    take_apart(doc, id, e, i18n::tr("Break curve"))
}

/// Joins two ends of open curves, each a shape and its node, as `how` says. Two ends of one curve close it
/// ([`Contour::with_ends_joined`]); ends of two curves make them one ([`Contour::joined_to`]), in the first one's place. The
/// value, and the new selection, is the joined shape.
pub fn join_nodes(
    doc: &mut Document,
    first: (ObjectId, usize),
    second: (ObjectId, usize),
    how: JoinEnds,
) -> Result<Outcome<ObjectId>, CurveCommandError> {
    let a = curve_to_edit(doc, first.0)?;
    let b = curve_to_edit(doc, second.0)?;
    let label = i18n::tr("Join nodes");
    if first.0 == second.0 {
        let ends = BTreeSet::from([first.1, second.1]);
        if a.closed || ends != BTreeSet::from([0, a.segs.len()]) {
            return Err(CurveCommandError::Curve(CurveError::NotAnEnd));
        }
        let o = take_apart(doc, first.0, a.with_ends_joined(how), label)?;
        return Ok(outcome(doc, first.0, o.changed));
    }
    let (sa, sb) = (
        &shape_to_edit(doc, first.0)?,
        &shape_to_edit(doc, second.0)?,
    );
    if sa.arr != sb.arr {
        return Err(CurveCommandError::NotEditable(why::ONE_ARRAY));
    }
    let j = (a.joined_to(first.1, &b, second.1, how)).map_err(CurveCommandError::Curve)?;
    let bounds = [sa, sb].map(|l| l.native().and_then(|n| n.error_bound()));
    let mut new = sa.clone();
    new.set_native(
        j.contour,
        bounds[0].into_iter().chain(bounds[1]).reduce(f64::max),
    )?;
    let d = doc.data();
    let already = d.cut_by(sa);
    let more = d.cut_by(sb).into_iter().filter(|o| !already.contains(o));
    new.ops.extend(more);
    new.ops.sort_unstable();
    let mut became = Succession::default();
    for (id, moves) in [(first.0, j.first), (second.0, j.second)] {
        // as it is in the project, whose tabs are on it: an older shape is a curve only from now on
        let old = d.loops.iter().find(|l| l.id == id);
        if let Some(old) = old {
            became.say(old.clone(), Became::Moved(vec![first.0], moves));
        }
    }
    let join = |doc: &mut Document| {
        run_selecting(
            doc,
            Some(label),
            |d| {
                if let Some(l) = d.loops.iter_mut().find(|l| l.id == first.0) {
                    *l = new;
                }
                became.carry(d);
                shapes::delete_shapes(d, &Selection::from([second.0]));
            },
            |()| Some(Selection::from([first.0])),
        )
    };
    let o = doc.on_purpose(join)?;
    Ok(outcome(doc, first.0, o.changed))
}

/// The contour of the loose shape `id`, which may be edited; else why not.
fn curve_to_edit(doc: &Document, id: ObjectId) -> Result<Contour, CurveCommandError> {
    nodes_editable(doc, id)?;
    contour_to_edit(doc, id)
}

/// Puts the pieces of `edited`, made from the curve `id`, in its place as one step called `label`, and selects them.
fn take_apart(
    doc: &mut Document,
    id: ObjectId,
    edited: Result<Edited, CurveError>,
    label: &str,
) -> Result<Outcome<Vec<ObjectId>>, CurveCommandError> {
    let Edited { pieces, moves } = edited.map_err(CurveCommandError::Curve)?;
    let old = shape_to_edit(doc, id)?;
    let ce = old.native().and_then(|n| n.error_bound());
    let mut made = Vec::with_capacity(pieces.len());
    for c in pieces {
        let mut l = old.clone();
        l.set_native(c, ce)?;
        made.push(l);
    }
    let put = |doc: &mut Document| {
        run_selecting(
            doc,
            Some(label),
            |d| put_pieces(d, old, made, moves).0,
            |ids| Some(ids.iter().copied().collect()),
        )
    };
    Ok(doc.on_purpose(put)?)
}

/// [`take_apart`] on the project: the ids of the pieces, and what became of the tabs.
pub(in crate::commands) fn put_pieces(
    d: &mut ProjectData,
    old: LoopData,
    made: Vec<LoopData>,
    moves: Moves,
) -> (Vec<ObjectId>, Carried) {
    let Some(at) = d.loops.iter().position(|l| l.id == old.id) else {
        return Default::default();
    };
    // the pieces after the first share its id until they get their own, so that a flute's flip is copied to them
    let places: Vec<usize> = std::iter::once(at)
        .chain(d.loops.len()..d.loops.len() + made.len() - 1)
        .collect();
    // a box or a fitted set has the shapes its record names: it goes on with the first piece, which it finds changed by hand
    let set = (d.groups.iter()).position(|g| Some(g.id) == old.grp && g.generated.is_some());
    // (put away meanwhile: a record that names a shape twice is dropped)
    let record = set.and_then(|g| d.groups[g].generated.take());
    d.loops
        .extend(made.iter().skip(1).cloned().map(|l| LoopData {
            grp: l.grp.filter(|_| set.is_none()),
            ..l
        }));
    let was = std::mem::replace(&mut d.loops[at], made[0].clone());
    crate::flute::normalize_ids(d);
    if let Some(g) = set {
        d.groups[g].generated = record;
    }
    let ids: Vec<ObjectId> = places.iter().map(|&i| d.loops[i].id).collect();
    let mut became = Succession::default();
    became.say(was, Became::Moved(ids.clone(), moves));
    let carried = became.carry(d);
    (ids, carried)
}
