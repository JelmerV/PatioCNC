//! The Trim and Extend commands (Ext 2a-2): a trimmed shape is replaced by its pieces, which join the open ends they meet.

use crate::ids::ObjectId;
use crate::selection::Selection;

use super::reshape::reshape;
use super::{run, run_selecting, Outcome};
use crate::document::edit::EditError;
use crate::document::Document;
use crate::model::{LoopData, ProjectData, TabPt};
use crate::parts::lift;
use crate::shapes::keep::{start_after, tabs_across, tabs_after, Kept};
use crate::{shapes, why};
use std::collections::HashMap;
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

/// The shapes and manual tabs before an edit that takes shapes apart and joins them.
struct Was {
    loops: Vec<LoopData>,
    tabs: Vec<Option<Vec<TabPt>>>,
}

impl Was {
    fn of(d: &ProjectData) -> Self {
        Self {
            loops: d.loops.clone(),
            tabs: d.ops.iter().map(|o| o.p.tab_pts.clone()).collect(),
        }
    }

    /// Puts the tabs of the shapes that changed on what became of them. The operations are the ones there were.
    fn put_back(self, d: &mut ProjectData) {
        let was: HashMap<ObjectId, &LoopData> = self.loops.iter().map(|l| (l.id, l)).collect();
        let mut news = vec![];
        for l in &mut d.loops {
            let old = was.get(&l.id);
            if old.is_none_or(|old| *old != l) {
                l.start = old.and_then(|old| start_after(old, l, Kept::Nearest));
                news.push(l.id);
            }
        }
        let there: HashMap<ObjectId, &LoopData> = d.loops.iter().map(|l| (l.id, l)).collect();
        let changed = |l: &&LoopData| there.get(&l.id).is_none_or(|new| *new != *l);
        let olds: Vec<LoopData> = self.loops.iter().filter(changed).cloned().collect();
        for (o, tabs) in d.ops.iter_mut().zip(self.tabs) {
            o.p.tab_pts = tabs;
        }
        let news: Vec<&LoopData> = news
            .iter()
            .filter_map(|id| there.get(id).copied())
            .collect();
        tabs_across(&mut d.ops, &olds, &news, true);
    }
}

/// Trim: shape `id` is replaced by `pieces` (none: it goes, with its manual tabs); pieces whose ends meet other open shapes'
/// ends join them. A manual tab goes to the piece with its place, and one on a part that was cut away goes. The result becomes
/// the selection.
pub fn trim(
    doc: &mut Document,
    id: ObjectId,
    pieces: Vec<LoopData>,
) -> Result<Outcome<()>, EditError> {
    let one = Selection::from([id]);
    if !there(doc.data(), id) || lift_refusal(doc.data(), &one).is_some() {
        return run(doc, None, |_| ());
    }
    let consumed = if pieces.is_empty() {
        vec![]
    } else {
        doc.consumed_curves(&[id])
    };
    let o = run_selecting(
        doc,
        None,
        |d| {
            through(d, &one, |d| {
                let Some(t) = d.loops.iter().position(|l| l.id == id) else {
                    return Selection::new();
                };
                let was = Was::of(d);
                let n_before = d.loops.len();
                let mut it = pieces.into_iter();
                match it.next() {
                    // the first piece takes the shape's place, so every other shape keeps its position
                    Some(first) => {
                        d.loops[t] = first;
                        d.loops.extend(it);
                    }
                    None => {
                        let gone = d.loops[t].id;
                        d.loops.remove(t);
                        shapes::tabs_drop(&mut d.ops, &[gone]);
                    }
                }
                let sel = join_after_trim(d, t, n_before);
                was.put_back(d);
                sel
            })
        },
        |sel| Some(sel.clone()),
    )?;
    doc.note_consumed_curves(consumed);
    Ok(Outcome {
        value: (),
        changed: o.changed,
        revision: o.revision,
    })
}

/// Extend: shape `id` is replaced by its extended version `r`; the selection is cleared. Its manual tabs, which wait for the
/// shape to be closed, keep their places.
pub fn extend(doc: &mut Document, id: ObjectId, r: LoopData) -> Result<Outcome<()>, EditError> {
    let one = Selection::from([id]);
    let o = if lift::needs(doc.data(), &one) {
        run(doc, None, |d| {
            through(d, &one, |d| {
                if let Some(l) = d.loops.iter_mut().find(|l| l.id == id) {
                    let old = std::mem::replace(l, LoopData { id, ..r });
                    for tabs in d.ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut()) {
                        *tabs = tabs_after(tabs, &old, l, Kept::Nearest);
                    }
                }
                Selection::new()
            });
        })?
    } else {
        reshape(doc, None, vec![LoopData { id, ..r }], Kept::Nearest, false)?
    };
    doc.sel_mut().clear();
    Ok(o)
}

/// After a trim, the pieces whose ends meet (the cut points of two shapes trimmed against each other)
/// become one path, closed when it comes round, and the result is selected, so what you see is what you get.
fn join_after_trim(d: &mut crate::model::ProjectData, t: usize, n_before: usize) -> Selection {
    let n = d.loops.len();
    // the pieces made now: the one in the shape's place (if the shape is still there) and the appended ones
    let mut made: std::collections::BTreeSet<usize> = (n_before..n).collect();
    if n >= n_before {
        made.insert(t);
    }
    made.retain(|&i| i < n);
    let tol = 0.01;
    let loops = &d.loops;
    let ends = |l: &crate::model::LoopData| -> Vec<[f64; 2]> {
        if l.closed() || l.pts.len() < 4 || l.pt.is_some() {
            return Vec::new();
        }
        let k = l.pts.len();
        vec![
            [l.pts[0] as f64 / shapes::S, l.pts[1] as f64 / shapes::S],
            [
                l.pts[k - 2] as f64 / shapes::S,
                l.pts[k - 1] as f64 / shapes::S,
            ],
        ]
    };
    let mine: Vec<[f64; 2]> = made.iter().flat_map(|&i| ends(&loops[i])).collect();
    let mut scope = made.clone();
    for (j, l) in loops.iter().enumerate() {
        if made.contains(&j) {
            continue;
        }
        if ends(l)
            .iter()
            .any(|e| mine.iter().any(|m| (m[0] - e[0]).hypot(m[1] - e[1]) <= tol))
        {
            scope.insert(j);
        }
    }
    // a curve shape next to the cut keeps its curve: Clean up's Join would make a polyline of it with the pieces, and
    // nothing here names it (Trim's own pieces are polylines, native curves CV4a)
    scope.retain(|&j| !d.loops[j].is_native());
    let opts = crate::cleanup::Options {
        join: true,
        duplicates: false,
        tiny: false,
        tol,
    };
    let (res, removed, _) =
        crate::cleanup::clean_alike(&d.loops, &d.cut_alike(&d.loops), Some(&scope), opts);
    let remap = |i: usize| i - removed.iter().filter(|&&r| r < i).count();
    // the pieces that are new get their ids when the edit normalizes them; the selection is worked out after that by position
    let sel_pos: Vec<usize> = made
        .iter()
        .filter(|i| !removed.contains(i))
        .map(|&i| remap(i))
        .collect();
    if res != d.loops {
        let gone: Vec<ObjectId> = removed
            .iter()
            .filter_map(|&i| d.loops.get(i).map(|l| l.id))
            .collect();
        shapes::tabs_drop(&mut d.ops, &gone);
        d.loops = res;
    }
    crate::flute::normalize_ids(d);
    sel_pos
        .iter()
        .filter_map(|&i| d.loops.get(i).map(|l| l.id))
        .collect()
}
