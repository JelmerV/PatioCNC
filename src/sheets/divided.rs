//! Groups with parts on several sheets, as *Nest* over sheets leaves them. A shape is cut from the sheet it lies on, whatever group it
//! is in, so what is done to one sheet reaches only the parts that lie there.
use std::collections::{HashMap, HashSet};

use super::Places;
use crate::expand::{self, CellId};
use crate::i18n::tr_f;
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::nesting::reachable_from;
use crate::parts::{self, lift, regroup};
use crate::selection::Selection;
use crate::shapes::{self, linked};

/// The sheets (places in `sheets::all`) each placed group and each of its array copies has cut shapes on; `None` is on no sheet. A
/// group of which nothing is cut is not in it.
pub(crate) type Spread = HashMap<(ObjectId, Option<CellId>), HashSet<Option<usize>>>;

pub(crate) fn spread(d: &ProjectData) -> Spread {
    let places = Places::new(d);
    let cut = expand::for_cutting(d);
    let mut out = Spread::new();
    for (l, from) in cut.data.loops.iter().zip(&cut.provenance) {
        let (Some(i), Some(b)) = (from.instance, shapes::bbox(l)) else {
            continue;
        };
        if !l.ops.is_empty() {
            out.entry((i, from.cell)).or_default().insert(places.of(b));
        }
    }
    out
}

/// The placed groups with parts on more than one sheet, or beside one, whose parts can be moved each on its own. One with linked copies or
/// in a live array moves as a whole, and so does one with an inlay, whose plug has a place of its own (`plugs::move_in_groups`).
pub(crate) fn movable(d: &ProjectData) -> Selection {
    let mut ids: Selection = (spread(d).into_iter())
        .filter(|(_, on)| on.len() > 1)
        .map(|((id, _), _)| id)
        .collect();
    let inlay = |i: &crate::model::PartInstance| {
        let mut held = reachable_from(d, [i.part]).into_iter();
        held.any(|p| (d.parts.iter()).any(|q| q.id == p && linked::has_inlay(q)))
    };
    ids.retain(|id| {
        parts::instance(d, *id).is_some_and(|i| !inlay(i))
            && lift::lift(d, &Selection::from([*id])).is_ok()
    });
    ids
}

/// A copy of placed group `id`, in the same place, with only the shapes that lie on sheet `k`. It is a group of its own, linked to
/// nothing. Returns what it is made of: the group, or loose shapes when they cannot go back into one.
pub(crate) fn copy_on(d: &mut ProjectData, id: ObjectId, k: usize) -> Selection {
    let Some(copy) = parts::duplicate_instance(d, id, 0.0, 0.0) else {
        return Selection::new();
    };
    let Some(part) = parts::instance(d, copy).map(|i| i.part) else {
        return Selection::new();
    };
    let own = own_definitions(d, part);
    for i in d.instances.iter_mut().filter(|i| i.id == copy) {
        i.part = own;
    }
    for p in d.parts.iter_mut().filter(|p| p.id == own) {
        p.name = tr_f("{name} (copy)", &[("name", &p.name)]);
    }
    let one = Selection::from([copy]);
    let trimmed = lift::through(
        d,
        &one,
        |d, shapes| Ok((keep_on(d, shapes, k), lift::Made::new())),
        &one,
    );
    match trimmed {
        Ok((left, _)) => left,
        Err(_) => {
            let loose = parts::break_into_shapes(d, copy).into_iter().collect();
            keep_on(d, &loose, k)
        }
    }
}

/// Copies definition `part` and everything in it, so that each group in the copy has a definition nothing else places. Returns the copy.
fn own_definitions(d: &mut ProjectData, part: ObjectId) -> ObjectId {
    let of = regroup::copy_definitions(d, &HashSet::from([part]));
    let own = of.get(&part).copied().unwrap_or(part);
    let children = |d: &ProjectData| -> Vec<ObjectId> {
        let p = d.parts.iter().find(|p| p.id == own);
        p.map_or_else(Vec::new, |p| p.children.iter().map(|c| c.part).collect())
    };
    for (n, inner) in children(d).into_iter().enumerate() {
        let inner = own_definitions(d, inner);
        let mut mine = d.parts.iter_mut().filter(|p| p.id == own);
        if let Some(c) = mine.next().and_then(|p| p.children.get_mut(n)) {
            c.part = inner;
        }
    }
    own
}

/// Takes the shapes of `shapes` that do not lie on sheet `k` out of the drawing. A linked feature that is not there whole becomes plain
/// shapes. Returns those that stay.
fn keep_on(d: &mut ProjectData, shapes: &Selection, k: usize) -> Selection {
    let places = Places::new(d);
    let on = |l: &crate::model::LoopData| shapes::bbox(l).and_then(|b| places.of(b)) == Some(k);
    let left: Selection = (d.loops.iter())
        .filter(|l| shapes.contains(&l.id) && on(l))
        .map(|l| l.id)
        .collect();
    let gone: Selection = shapes.difference(&left).copied().collect();
    let mine: HashSet<i64> = (d.loops.iter())
        .filter(|l| shapes.contains(&l.id))
        .filter_map(|l| l.grp)
        .collect();
    let whole: HashSet<i64> = (d.groups.iter().filter(|g| g.linked.is_some()))
        .zip(linked::sets(d))
        .filter(|(_, set)| set.is_disjoint(&gone))
        .map(|(g, _)| g.id)
        .collect();
    let mut plain = HashSet::new();
    for g in d.groups.iter_mut().filter(|g| mine.contains(&g.id)) {
        let special = g.generated.is_some() || g.linked.is_some();
        g.generated = None;
        g.linked.take_if(|_| !whole.contains(&g.id));
        if let Some(t) = &mut g.text {
            t.path_src.take_if(|s| gone.contains(s));
        }
        if special && g.linked.is_none() && g.text.is_none() {
            plain.insert(g.id);
        }
    }
    for l in &mut d.loops {
        l.grp.take_if(|g| plain.contains(g));
    }
    d.groups.retain(|g| !plain.contains(&g.id));
    shapes::delete_shapes(d, &gone);
    left
}
