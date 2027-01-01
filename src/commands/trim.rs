//! The Trim and Extend commands (Ext 2a-2): a trimmed shape is replaced by its pieces, which join the open ends they meet.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::reshape::reshape;
use super::{run, run_selecting, Outcome};
use crate::curve::{dist, Moves};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::model::{LoopData, ProjectData};
use crate::parts::lift;
use crate::shapes::keep::{Became, Succession};
use crate::shapes::places;
use crate::trim::{TrimPlan, MEET_MM};
use crate::why;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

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

/// Trim: shape `id`, which `plan` was made for, is replaced by the pieces that stay (none: it goes, with its manual tabs); pieces whose
/// ends meet other open shapes' ends join them. A manual tab goes along with its segment, and one on the part that was cut away goes. The
/// result becomes the selection.
pub fn trim(doc: &mut Document, id: ObjectId, plan: TrimPlan) -> Result<Outcome<()>, EditError> {
    let one = Selection::from([id]);
    if !there(doc.data(), id) || lift_refusal(doc.data(), &one).is_some() {
        return run(doc, None, |_| ());
    }
    // a piece only joins what lies where the shape does: on the drawing, or in the same group
    let loose: HashSet<ObjectId> = doc.data().loops.iter().map(|l| l.id).collect();
    let o = run_selecting(
        doc,
        None,
        |d| through(d, &one, |d| trimmed(d, id, plan, &loose)),
        |sel| Some(sel.clone()),
    )?;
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
) -> Selection {
    let Some(t) = d.loops.iter().position(|l| l.id == id) else {
        return Selection::new();
    };
    if plan.pieces.is_empty() {
        let mut became = Succession::default();
        became.say(d.loops.remove(t), Became::Gone);
        became.carry(d);
        return Selection::new();
    }
    // first the same outline with a node at each cut, on which every place stays; then its segments go to the pieces
    let whole = LoopData {
        id,
        ..plan.whole.clone()
    };
    let mut became = Succession::default();
    became.replace(&mut d.loops[t], plan.whole);
    became.carry(d);
    let start = start_on(&d.loops[t], &plan.moves);
    let made = super::curves::nodes::put_pieces(d, whole, plan.pieces, plan.moves);
    let here = loose.contains(&id);
    let now = join_after_trim(d, &made, |l| loose.contains(&l.id) == here);
    // an open path has no start; a piece that the join closed again keeps the one on it
    if let Some((piece, p)) = start {
        let closed = |l: &&mut LoopData| now.get(piece) == Some(&l.id) && l.closed();
        if let Some(l) = d.loops.iter_mut().find(closed) {
            l.start = l.start.or_else(|| places::nearest(l, p));
        }
    }
    now.into_iter().collect()
}

/// The piece that the chosen start of `whole` is on, and where.
fn start_on(whole: &LoopData, moves: &Moves) -> Option<(usize, [f64; 2])> {
    let start = whole.start?;
    let c = whole.native()?.contour();
    let seg = c.numbers().find(start.node, c.node_count())?;
    let (piece, ..) = moves.place(seg, start.at)?;
    Some((piece, places::point_at(whole, &start)?.0))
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

/// After a trim, the pieces whose ends meet (the cut points of two shapes trimmed against each other) become one path, closed when it
/// comes round. The tabs of all of them go to the path. Returns what each piece of `made` is now.
///
/// A shape next to the cut that may not be changed, or that `beside` says lies elsewhere, stays as it is. A polyline that joins becomes
/// a curve of lines first, so that the pieces stay curves.
fn join_after_trim(
    d: &mut ProjectData,
    made: &[ObjectId],
    beside: impl Fn(&LoopData) -> bool,
) -> Vec<ObjectId> {
    let ends = |l: &LoopData| -> Option<[[f64; 2]; 2]> {
        let c = l.outline().filter(|c| !c.closed && !l.closed())?;
        Some([c.start, c.end()])
    };
    let is_made: Vec<bool> = d.loops.iter().map(|l| made.contains(&l.id)).collect();
    let slot = |id: &ObjectId| d.loops.iter().position(|l| l.id == *id);
    let slots: Vec<usize> = made.iter().filter_map(slot).collect();
    let pieces = d.loops.iter().zip(&is_made).filter(|x| *x.1);
    let mine: Vec<[f64; 2]> = pieces.filter_map(|(l, _)| ends(l)).flatten().collect();
    let meets = |l: &LoopData| {
        let near = |e: &[f64; 2]| mine.iter().any(|m| dist(*m, *e) <= MEET_MM);
        ends(l).is_some_and(|e| e.iter().any(near))
    };
    // the shapes as they join: all of them curves
    let mut all = d.loops.clone();
    let mut scope = BTreeSet::new();
    for (j, l) in d.loops.iter().enumerate() {
        if !is_made[j] {
            let kept = crate::locks::shape(d, l) || d.shape_hidden(l) || !beside(l);
            if kept || !meets(l) || why::reshape(d, l).is_some() {
                continue;
            }
            let Ok(curve) = l.lifted() else { continue };
            all[j] = curve;
        }
        scope.insert(j);
    }
    let opts = crate::cleanup::Options {
        join: true,
        duplicates: false,
        tiny: false,
        tol: MEET_MM,
    };
    let alike = d.cut_alike(&d.loops);
    let (res, removed, rep) = crate::cleanup::clean_alike(&all, &alike, &[], Some(&scope), opts);
    let remap = |i: usize| i - removed.iter().filter(|&&r| r < i).count();
    let into: HashMap<usize, usize> = rep.into.iter().copied().collect();
    let joined: BTreeSet<usize> = (into.values().copied())
        .chain((0..all.len()).filter(|i| !removed.contains(i) && res[remap(*i)] != all[*i]))
        .collect();
    let stays_curve = joined.iter().all(|&i| res[remap(i)].is_native());
    if joined.is_empty() || !stays_curve {
        return made.to_vec();
    }
    let mut became = Succession::default();
    let mut res = res;
    for (i, old) in std::mem::take(&mut d.loops).into_iter().enumerate() {
        match into.get(&i) {
            Some(&j) => became.say(old, Became::Into(res[remap(j)].id)),
            None if removed.contains(&i) => became.say(old, Became::Gone),
            None if joined.contains(&i) => became.say(old, Became::Itself),
            // (one that was not joined after all is still the polyline it was)
            None => res[remap(i)] = old,
        }
    }
    d.loops = res;
    became.carry(d);
    let of = |i: usize| d.loops[remap(into.get(&i).copied().unwrap_or(i))].id;
    slots.into_iter().map(of).collect()
}
