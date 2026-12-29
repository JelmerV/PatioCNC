//! What belongs to which sheet, for what is done to one of them. Each shape goes with the sheet it lies on, whatever group it is in: *Nest*
//! over sheets leaves groups with parts on several. What lies on none, such as a hole in the part of a plate that sticks out over an
//! edge, goes with what it lies in or on ([`Homes`]).
use std::collections::{BTreeMap, HashMap, HashSet};

use super::{shared, Places};
use crate::expand::{self, CellId};
use crate::i18n::tr_f;
use crate::ids::ObjectId;
use crate::model::{PartInstance, ProjectData};
use crate::nesting::{reachable_from, Defs};
use crate::parts::{self, lift, regroup};
use crate::selection::Selection;
use crate::shapes::{self, linked};

/// The sheets (places in `sheets::all`) each placed group and each of its array copies has shapes on, cut or not; `None` is on no sheet
/// and in nothing that is on one.
type Spread = HashMap<(ObjectId, Option<CellId>), HashSet<Option<usize>>>;

/// Which sheet the things of a drawing go with.
pub(crate) struct Homes {
    places: Places,
    /// The shapes that lie on a sheet: their boxes, and which sheet.
    on: Vec<([i64; 4], usize)>,
    pub spread: Spread,
}

impl Homes {
    pub(crate) fn of(d: &ProjectData) -> Self {
        let places = Places::new(d);
        // what is not cut has its place too
        let mut all = d.clone();
        let nested = all.parts.iter_mut().flat_map(|p| &mut p.children);
        for i in all.instances.iter_mut().chain(nested) {
            i.skip = false;
        }
        let x = expand::for_cutting(&all);
        let boxes: Vec<_> = (x.data.loops.iter().zip(&x.provenance))
            .filter_map(|(l, from)| Some((shapes::bbox(l)?, from)))
            .collect();
        let mut out = Self {
            on: (boxes.iter())
                .filter_map(|(b, _)| Some((Places::solid(*b), places.of(*b)?)))
                .collect(),
            places,
            spread: Spread::new(),
        };
        for (b, from) in boxes {
            if let Some(i) = from.instance {
                let home = out.at(b);
                let on = out.spread.entry((i, from.cell)).or_default();
                on.insert(home);
            }
        }
        out
    }

    /// The sheet a thing with this box (mm) goes with: the one it lies on, or else that of the shape that covers most of it, the
    /// smallest of equals.
    pub(crate) fn at(&self, bbox: [f64; 4]) -> Option<usize> {
        self.places.of(bbox).or_else(|| {
            let b = Places::solid(bbox);
            let over = (self.on.iter()).map(|(o, k)| (shared(o, &b), shared(o, o), *k));
            over.filter(|o| o.0 > 0)
                .min_by_key(|(covers, size, _)| (std::cmp::Reverse(*covers), *size))
                .map(|(.., k)| k)
        })
    }

    /// The sheets that placed group `id` has shapes on.
    pub(crate) fn sheets(&self, id: ObjectId) -> HashSet<usize> {
        let on = self.spread.get(&(id, None));
        on.into_iter().flatten().filter_map(|k| *k).collect()
    }
}

/// How many shapes placed group `id` has on each sheet, hidden ones too.
pub(crate) fn shapes_on(d: &ProjectData, i: &PartInstance) -> BTreeMap<usize, usize> {
    let places = Places::new(d);
    let defs = Defs::new(d);
    let mut out = BTreeMap::new();
    for level in defs.levels(i) {
        let placed = (level.part.loops.iter()).map(|l| parts::shape_world(&level.place, l));
        for k in placed.filter_map(|l| places.of(shapes::bbox(&l)?)) {
            *out.entry(k).or_default() += 1;
        }
    }
    out
}

/// The placed groups with shapes on more than one sheet: those of which each shape can be moved on its own, and those that move as a
/// whole because they have linked copies or are in a live array. A group with an inlay is in neither: its plug has a place of its own
/// (`plugs::move_in_groups`).
pub(crate) fn over_sheets(d: &ProjectData) -> (Selection, Selection) {
    if d.instances.is_empty() {
        return Default::default();
    }
    let homes = Homes::of(d);
    let inlay = |i: &PartInstance| {
        let mut held = reachable_from(d, [i.part]).into_iter();
        held.any(|p| (d.parts.iter()).any(|q| q.id == p && linked::has_inlay(q)))
    };
    (d.instances.iter())
        .filter(|i| homes.sheets(i.id).len() > 1 && !inlay(i))
        .map(|i| i.id)
        .partition(|id| lift::lift(d, &Selection::from([*id])).is_ok())
}

/// A copy of placed group `id`, in the same place, with only the shapes that go with sheet `k`. It is a group of its own, linked to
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

/// Takes the shapes of `shapes` that do not go with sheet `k` out of the drawing. A linked feature that is not there whole becomes plain
/// shapes. Returns those that stay.
fn keep_on(d: &mut ProjectData, shapes: &Selection, k: usize) -> Selection {
    let homes = Homes::of(d);
    let on = |l: &crate::model::LoopData| shapes::bbox(l).and_then(|b| homes.at(b)) == Some(k);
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
