//! The Trim and Extend commands (Ext 2a-2): a trimmed shape is replaced by its pieces, which join the open ends they meet.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::reshape::reshape;
use super::{run, run_carrying, Outcome};
use crate::curve::Moves;
use crate::document::edit::EditError;
use crate::document::Document;
use crate::model::Place;
use crate::model::{LoopData, ProjectData};
use crate::parts::lift;
use crate::shapes::keep::{Became, Carried, Succession};
use crate::trim::TrimPlan;
use crate::why;
use std::collections::HashSet;
use std::sync::Arc;

mod join;

/// Whether shape `id` is on the drawing or in a group.
fn there(d: &ProjectData, id: ObjectId) -> bool {
    let mut all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
    all.any(|l| l.id == id)
}

/// Why the group shape `one` is in cannot be changed from outside.
fn lift_refusal(d: &ProjectData, one: &Selection) -> Option<&'static str> {
    lift::needs(d, one).then(|| lift::lift(d, one).err())?
}

/// Runs `f` with the shapes of the group that shape `one` is in loose. What it makes was made from that shape.
fn through(
    d: &mut ProjectData,
    one: &Selection,
    f: impl FnOnce(&mut ProjectData) -> Selection,
) -> Selection {
    let tool = |d: &mut ProjectData, one: &Selection| {
        let known = crate::ids::all_ids(d);
        let ids = f(d);
        let from: Vec<ObjectId> = one.iter().copied().collect();
        let new = d.loops.iter().filter(|l| !known.contains(&l.id));
        let made = new.map(|l| (l.id, from.clone())).collect();
        Ok((ids, made))
    };
    // a piece of the shape goes where the shape was, so the result has a place
    lift::through(d, one, tool, one).map_or_else(|_| one.clone(), |(ids, _)| ids)
}

/// The shapes a click of Trim or Extend looks at ([`in_view`]).
pub enum InView<'a> {
    Loose(&'a [LoopData]),
    Placed(Arc<Vec<LoopData>>),
}

impl std::ops::Deref for InView<'_> {
    type Target = [LoopData];
    fn deref(&self) -> &[LoopData] {
        match self {
            InView::Loose(all) => all,
            InView::Placed(all) => all,
        }
    }
}

/// The shapes a click of Trim or Extend looks at: the loose ones as they are listed, then those of the groups where they are on the
/// stock, with their own ids. A linked group's shapes come once for each copy. Kept until the next edit, for the pointer that moves over
/// a large drawing.
pub fn in_view(doc: &Document) -> InView<'_> {
    let d = doc.data();
    if d.instances.is_empty() {
        return InView::Loose(&d.loops);
    }
    InView::Placed(doc.lifts().view(doc.edit_ver(), || {
        let shown = crate::expand::for_display(d).shapes.into_iter();
        let placed = shown.filter(|s| s.source.instance.is_some() && s.source.cell.is_none());
        let mut all = d.loops.clone();
        all.extend(placed.map(|s| LoopData {
            id: s.source.shape,
            ..s.geometry
        }));
        all
    }))
}

/// Shape `id` of a group as a click changes it: loose, where it is on the stock. An error is why it cannot. `None` for a shape that is
/// in no group.
pub fn from_group(doc: &Document, id: ObjectId) -> Option<Result<LoopData, &'static str>> {
    let one = Selection::from([id]);
    let ctx = crate::tools::ToolContext {
        selection: &one,
        ..crate::tools::ToolContext::of(doc)
    };
    let l = match ctx.lifted()? {
        Ok(l) => l,
        Err(why) => return Some(Err(why)),
    };
    let shape = l.data.loops.iter().find(|l| l.id == id)?;
    let why = why::editable(&l.data, &l.selection).or_else(|| why::reshape(&l.data, shape));
    Some(why.map_or_else(|| Ok(shape.clone()), Err))
}

/// Trim: shape `id`, which `plan` was made for, is replaced by the pieces that stay (none: it goes, with its manual tabs); a piece joins
/// what ends where it was cut (`join`). A manual tab goes along with its segment, and one on the part that was cut away goes: where each is,
/// is never looked for, as an outline can pass one spot more than once. The result becomes the selection.
pub fn trim(doc: &mut Document, id: ObjectId, plan: TrimPlan) -> Result<Outcome<()>, EditError> {
    let one = Selection::from([id]);
    if !there(doc.data(), id) || lift_refusal(doc.data(), &one).is_some() {
        return run(doc, None, |_| ());
    }
    // a piece only joins what lies where the shape does: on the drawing, or in the same group
    let loose: HashSet<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
    let o = run_carrying(doc, None, |d| {
        let mut carried = Carried::default();
        let sel = through(d, &one, |d| trimmed(d, id, plan, &loose, &mut carried));
        (sel, carried)
    })?;
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// [`trim`] on the project, with the shape loose: what is made of it.
fn trimmed(
    d: &mut ProjectData,
    id: ObjectId,
    plan: TrimPlan,
    loose: &HashSet<ObjectId>,
    carried: &mut Carried,
) -> Selection {
    let Some(t) = d.loops.iter().position(|l| l.id == id) else {
        return Selection::new();
    };
    if plan.pieces.is_empty() {
        let mut became = Succession::default();
        became.say(d.loops.remove(t), Became::Gone);
        // (the tabs of a shape that is deleted go without a word)
        became.carry(d);
        return Selection::new();
    }
    // first the same outline with a node at each cut; then its segments go to the pieces
    let mut became = Succession::default();
    let whole = LoopData { id, ..plan.whole };
    let old = std::mem::replace(&mut d.loops[t], whole.clone());
    became.say(old, Became::Cut(plan.cuts));
    *carried += became.carry(d);
    let start = start_on(&d.loops[t], &plan.moves);
    let nodes = plan.moves.nodes.clone();
    let (made, more) = super::curves::nodes::put_pieces(d, whole.clone(), plan.pieces, plan.moves);
    *carried += more;
    let here = loose.contains(&id);
    let made: Vec<_> = made.into_iter().zip(plan.cut).collect();
    let (now, more) = join::at_the_cut(d, &made, (&whole, &nodes), |l| {
        loose.contains(&l.id) == here
    });
    *carried += more;
    // an open path has no start; a piece that the join closed again keeps the one on it
    let start = start.and_then(|(piece, seg, at)| match now.get(piece)? {
        (id, Some(moves)) => moves.place(seg, at).map(|(_, seg, at)| (*id, seg, at)),
        (id, None) => Some((*id, seg, at)),
    });
    if let Some((id, seg, at)) = start {
        let closed = |l: &&mut LoopData| l.id == id && l.closed();
        if let Some(l) = d.loops.iter_mut().find(closed) {
            l.start = l.start.or(Some(Place::new(l.numbers().at(seg), at)));
        }
    }
    now.into_iter().map(|n| n.0).collect()
}

/// The piece that the chosen start of `whole` is on, on which segment of it, and at which share of that.
fn start_on(whole: &LoopData, moves: &Moves) -> Option<(usize, usize, f64)> {
    let start = whole.start?;
    let c = whole.native()?.contour();
    let seg = c.numbers().find(start.node, c.node_count())?;
    moves.place(seg, start.at)
}

/// Extend: shape `id` is replaced by its extended version `r`; the selection is cleared. Its manual tabs, which wait for the
/// shape to be closed, keep their places.
pub fn extend(doc: &mut Document, id: ObjectId, r: LoopData) -> Result<Outcome<()>, EditError> {
    let one = Selection::from([id]);
    let o = if lift::needs(doc.data(), &one) {
        run(doc, None, |d| {
            through(d, &one, |d| {
                let mut became = Succession::default();
                if let Some(l) = d.loops.iter_mut().find(|l| l.id == id) {
                    became.replace(l, r);
                }
                became.carry(d);
                Selection::new()
            });
        })?
    } else {
        reshape(doc, None, vec![LoopData { id, ..r }], false)?
    };
    doc.sel_mut().clear();
    Ok(o)
}
