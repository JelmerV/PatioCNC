//! Commands on the nodes of curve shapes (curves everywhere AC1b): the type of nodes, deleting nodes with or without a refit,
//! deleting a segment, breaking at a node and joining two ends. The geometry is `curve::nodes`' work; here a shape's
//! operations, layer, name, tabs and place in the list go along. Each is one undo step or nothing, refused with its reason.
//!
//! - **Two shapes from one:** the first piece keeps the shape's id and place, the second is a copy of the shape with a new id at
//!   the end of the list, as Trim's pieces are. Neither has a chosen start: that is for a closed outline.
//! - **One shape from two:** the first shape keeps its id, place, layer, name and direction, and is cut by the operations of
//!   both. Shapes that are not copied by the same live array are refused, as Join paths refuses them.
//! - **Manual tabs** keep their place on the outline, on the piece that place went to; where a refit changed the outline, the
//!   nearest place. A tab on a deleted segment goes with it.
//!   Tabs on an open path do nothing, and are there again when it is closed.
use super::{contour_of, editable, set_contour, with_contour, CurveCommandError};
use crate::commands::{outcome, run, run_selecting, Outcome};
use crate::curve::{Contour, CurveError, Edited, JoinEnds, Moves, NodeType, Pt};
use crate::document::{Changed, Document};
use crate::ids::ObjectId;
use crate::model::{LoopData, Operation, ProjectData, TabPt};
use crate::selection::Selection;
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

/// Gives the nodes `nodes` of the curve `id` the type `t` ([`Contour::with_node_type`]), as one step: each that can take it, in
/// order; the others stay as they are and are listed. Refused when none can.
pub fn set_node_types(
    doc: &mut Document,
    id: ObjectId,
    nodes: &BTreeSet<usize>,
    t: NodeType,
) -> Result<Outcome<TypesSet>, CurveCommandError> {
    let c = curve_to_edit(doc, id)?;
    let (mut m, mut done) = (c.clone(), (0, vec![]));
    for &n in nodes {
        match m.with_node_type(n, t) {
            Ok(next) => {
                m = next;
                done.0 += 1;
            }
            Err(e) => done.1.push((n, e)),
        }
    }
    let (set, refused) = done;
    if let (0, Some((_, e))) = (set, refused.first()) {
        return Err(CurveCommandError::Curve(*e));
    }
    let changed = if m == *c {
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
    let old = shape(doc, id)?.clone();
    let new = with_contour(&old, c.map_err(CurveCommandError::Curve)?)?;
    Ok(run(doc, Some(i18n::tr("Delete nodes")), |d| {
        carry_tabs(&mut d.ops, &old, |p| {
            let near = new.native()?.contour().nearest(p)?;
            shapes::tab_anchor(std::slice::from_ref(&new), id, near.point)
        });
        if let Some(l) = d.loops.iter_mut().find(|l| l.id == id) {
            *l = new;
        }
    })?)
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
    let (sa, sb) = (shape(doc, first.0)?, shape(doc, second.0)?);
    if sa.arr != sb.arr {
        return Err(CurveCommandError::NotEditable(why::ONE_ARRAY));
    }
    let j = (a.joined_to(first.1, b, second.1, how)).map_err(CurveCommandError::Curve)?;
    let bounds = [sa, sb].map(|l| l.native().and_then(|n| n.error_bound()));
    let mut new = sa.clone();
    new.set_native(
        j.contour,
        bounds[0].into_iter().chain(bounds[1]).reduce(f64::max),
    )?;
    new.start = None;
    let d = doc.data();
    let already = d.cut_by(sa);
    let more = d.cut_by(sb).into_iter().filter(|o| !already.contains(o));
    new.ops.extend(more);
    new.ops.sort_unstable();
    let olds = [(sa.clone(), j.first), (sb.clone(), j.second)];
    let o = run_selecting(
        doc,
        Some(label),
        |d| {
            let made = std::slice::from_ref(&new);
            for (old, moves) in &olds {
                carry_tabs(&mut d.ops, old, |p| moved_tab(old, moves, made, p));
            }
            if let Some(l) = d.loops.iter_mut().find(|l| l.id == first.0) {
                *l = new.clone();
            }
            shapes::delete_shapes(d, &Selection::from([second.0]));
        },
        |()| Some(Selection::from([first.0])),
    )?;
    Ok(outcome(doc, first.0, o.changed))
}

/// The contour of the loose curve `id`, which may be edited; else why not.
fn curve_to_edit(doc: &Document, id: ObjectId) -> Result<&Contour, CurveCommandError> {
    let sel = Selection::from([id]);
    editable(doc, &sel)?;
    if let Some(why) = why::reshape_selection(doc.data(), &sel) {
        return Err(CurveCommandError::NotEditable(why));
    }
    contour_of(doc, id).ok_or(CurveCommandError::NotCurved)
}

fn shape(doc: &Document, id: ObjectId) -> Result<&LoopData, CurveCommandError> {
    let l = doc.data().loops.iter().find(|l| l.id == id);
    l.ok_or(CurveCommandError::NotCurved)
}

/// Puts the pieces of `edited`, made from the curve `id`, in its place as one step called `label`, and selects them.
fn take_apart(
    doc: &mut Document,
    id: ObjectId,
    edited: Result<Edited, CurveError>,
    label: &str,
) -> Result<Outcome<Vec<ObjectId>>, CurveCommandError> {
    let Edited { pieces, moves } = edited.map_err(CurveCommandError::Curve)?;
    let old = shape(doc, id)?.clone();
    let ce = old.native().and_then(|n| n.error_bound());
    let mut made = Vec::with_capacity(pieces.len());
    for c in pieces {
        let mut l = old.clone();
        l.set_native(c, ce)?;
        l.start = None;
        made.push(l);
    }
    let o = run_selecting(
        doc,
        Some(label),
        |d| put_pieces(d, &old, made, &moves),
        |ids| Some(ids.iter().copied().collect()),
    )?;
    Ok(o)
}

/// [`take_apart`] on the project: the ids of the pieces.
fn put_pieces(
    d: &mut ProjectData,
    old: &LoopData,
    mut made: Vec<LoopData>,
    moves: &Moves,
) -> Vec<ObjectId> {
    let Some(at) = d.loops.iter().position(|l| l.id == old.id) else {
        return vec![];
    };
    // the pieces after the first share its id until they get their own, so that a flute's flip is copied to them
    let places: Vec<usize> = std::iter::once(at)
        .chain(d.loops.len()..d.loops.len() + made.len() - 1)
        .collect();
    d.loops.extend(made.iter().skip(1).cloned());
    d.loops[at] = made[0].clone();
    crate::flute::normalize_ids(d);
    let ids: Vec<ObjectId> = places.iter().map(|&i| d.loops[i].id).collect();
    for (l, id) in made.iter_mut().zip(&ids) {
        l.id = *id;
    }
    carry_tabs(&mut d.ops, old, |p| moved_tab(old, moves, &made, p));
    ids
}

/// The tab at the place of `p`, a point on the curve `old`, on what became of it: `made` holds the pieces `moves` speaks of.
fn moved_tab(old: &LoopData, moves: &Moves, made: &[LoopData], p: Pt) -> Option<TabPt> {
    let was = old.native()?.contour().nearest(p)?;
    let (piece, seg, t) = moves.place(was.seg, was.t)?;
    let l = made.get(piece)?;
    shapes::tab_anchor(made, l.id, l.native()?.contour().eval(seg, t)?)
}

/// Every manual tab on the shape `old` put where `place` says for its point; one it gives no place is gone.
fn carry_tabs(ops: &mut [Operation], old: &LoopData, place: impl Fn(Pt) -> Option<TabPt>) {
    let Some(b) = shapes::bbox(old) else { return };
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    for tabs in ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut()) {
        *tabs = (tabs.iter())
            .filter_map(|t| match t.s == old.id {
                true => place([b[0] + t.u * w, b[1] + t.v * h]),
                false => Some(*t),
            })
            .collect();
    }
}
