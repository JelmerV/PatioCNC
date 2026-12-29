//! What belongs to which sheet, for what is done to one of them. Each shape goes with the sheet it lies on, whatever group it is in: *Nest*
//! over sheets leaves groups with parts on several. What lies on none is judged with what it overlaps ([`Homes`]), so that a hole in the
//! part of a plate that sticks out over an edge goes with the plate.
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use super::layout::{join, Box4};
use super::{shared, Places};
use crate::expand::{self, CellId};
use crate::i18n::tr_f;
use crate::ids::ObjectId;
use crate::model::{PartInstance, ProjectData};
use crate::nesting::reachable_from;
use crate::parts::{self, lift, regroup};
use crate::selection::Selection;
use crate::shapes::{self, linked};

/// What a shape goes with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Home {
    /// The sheet with this place in `sheets::all`.
    On(usize),
    /// No sheet: it lies beside them with everything in this box (mm).
    Beside(Box4),
}

/// Which sheet the things of a drawing go with, cut or not.
pub(crate) struct Homes {
    /// Of each shape outside groups and each of its array copies.
    loose: HashMap<(ObjectId, Option<CellId>), Home>,
    /// Of each placed group and each of its array copies: those of its shapes.
    pub groups: HashMap<(ObjectId, Option<CellId>), Vec<Home>>,
    /// The box round what goes with each sheet.
    reach: HashMap<usize, Box4>,
}

/// One shape in [`Homes::of`].
struct Item {
    bbox: Box4,
    solid: [i64; 4],
    on: Option<usize>,
    /// It is an outline that touches its own sheet and no other, so what overlaps it beside the sheets is part of it. A frame round
    /// everything, or a line through it, says nothing about what lies in it.
    holds: bool,
}

/// Which shapes beside the sheets are judged as one, and the best shape on a sheet that each overlaps: most covered, then smallest.
struct Clusters {
    root: Vec<usize>,
    best: Vec<Option<(Reverse<i128>, i128, usize)>>,
}

impl Clusters {
    fn find(&mut self, mut i: usize) -> usize {
        while self.root[i] != i {
            self.root[i] = self.root[self.root[i]];
            i = self.root[i];
        }
        i
    }

    fn tie(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.root[b] = a;
            let other = self.best[b];
            self.held(a, other);
        }
    }

    fn held(&mut self, i: usize, by: Option<(Reverse<i128>, i128, usize)>) {
        let i = self.find(i);
        self.best[i] = self.best[i].into_iter().chain(by).min();
    }

    /// From left to right over what lies beside the sheets and what may hold it, so that a drawing of thousands of shapes is quick.
    fn of(items: &[Item]) -> Self {
        let mut out = Self {
            root: (0..items.len()).collect(),
            best: vec![None; items.len()],
        };
        if items.iter().all(|i| i.on.is_some()) {
            return out;
        }
        let mut order: Vec<usize> = (0..items.len())
            .filter(|i| items[*i].on.is_none() || items[*i].holds)
            .collect();
        order.sort_by_key(|i| items[*i].solid[0]);
        let mut open: Vec<usize> = vec![];
        for i in order {
            let new = &items[i];
            open.retain(|o| items[*o].solid[2] > new.solid[0]);
            for &o in &open {
                let old = &items[o];
                if new.on.is_some() && old.on.is_some() {
                    continue;
                }
                let area = shared(&old.solid, &new.solid);
                if area <= 0 {
                    continue;
                }
                let by = |h: &Item| h.on.map(|k| (Reverse(area), shared(&h.solid, &h.solid), k));
                match (old.on, new.on) {
                    (None, None) => out.tie(o, i),
                    (None, _) => out.held(o, by(new)),
                    (_, _) => out.held(i, by(old)),
                }
            }
            open.push(i);
        }
        out
    }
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
        let (items, from): (Vec<Item>, Vec<&expand::ShapeRef>) =
            (x.data.loops.iter().zip(&x.provenance))
                .filter_map(|(l, from)| {
                    let bbox = shapes::bbox(l)?;
                    let on = places.of(bbox);
                    let holds = on.is_some() && l.closed() && places.touched(bbox) == 1;
                    let solid = Places::solid(bbox);
                    Some((
                        Item {
                            bbox,
                            solid,
                            on,
                            holds,
                        },
                        from,
                    ))
                })
                .unzip();
        let mut c = Clusters::of(&items);
        let sheet = |c: &mut Clusters, i: usize| {
            let r = c.find(i);
            items[i].on.or(c.best[r].map(|b| b.2))
        };
        // a group that lies wholly beside the sheets stays together
        let mut whole: HashMap<(ObjectId, Option<CellId>), Option<usize>> = HashMap::new();
        for (i, f) in from.iter().enumerate() {
            if let Some(g) = f.instance {
                let first = whole.entry((g, f.cell)).or_insert(Some(i));
                *first = first.filter(|_| sheet(&mut c, i).is_none());
            }
        }
        for (i, f) in from.iter().enumerate() {
            let first = f.instance.and_then(|g| *whole.get(&(g, f.cell))?);
            if let Some(first) = first {
                c.tie(first, i);
            }
        }
        let mut boxes: HashMap<usize, Box4> = HashMap::new();
        for (i, item) in items.iter().enumerate().filter(|(_, i)| i.on.is_none()) {
            let b = boxes.entry(c.find(i)).or_insert(item.bbox);
            *b = join(*b, item.bbox);
        }
        let mut out = Self {
            loose: HashMap::new(),
            groups: HashMap::new(),
            reach: HashMap::new(),
        };
        for (i, f) in from.iter().enumerate() {
            let bbox = items[i].bbox;
            let home = match sheet(&mut c, i) {
                Some(k) => {
                    let r = out.reach.entry(k).or_insert(bbox);
                    *r = join(*r, bbox);
                    Home::On(k)
                }
                None => Home::Beside(boxes.get(&c.find(i)).copied().unwrap_or(bbox)),
            };
            match f.instance {
                Some(g) => out.groups.entry((g, f.cell)).or_default().push(home),
                None => {
                    out.loose.insert((f.shape, f.cell), home);
                }
            }
        }
        out
    }

    /// Of shape `id` outside groups, or of its array copy `cell`.
    pub(crate) fn of_shape(&self, id: ObjectId, cell: Option<CellId>) -> Option<Home> {
        self.loose.get(&(id, cell)).copied()
    }

    /// Of the shapes of placed group `id`.
    pub(crate) fn of_group(&self, id: ObjectId) -> &[Home] {
        self.groups.get(&(id, None)).map_or(&[], |v| v)
    }

    /// The box (mm) round everything that goes with sheet `k`.
    pub(crate) fn reach(&self, k: usize) -> Option<Box4> {
        self.reach.get(&k).copied()
    }
}

/// The placed groups that have to be taken apart for a move that not all their shapes make (`goes`), as far as they can be: not one with
/// linked copies or in a live array, and not one with an inlay, whose plug has a place of its own (`plugs::move_in_groups`).
pub(crate) fn torn(d: &ProjectData, homes: &Homes, goes: impl Fn(&Home) -> bool) -> Selection {
    let mixed = |i: &&PartInstance| {
        let of = homes.of_group(i.id);
        of.iter().any(&goes) && !of.iter().all(&goes)
    };
    let inlay = |i: &PartInstance| {
        let mut held = reachable_from(d, [i.part]).into_iter();
        held.any(|p| (d.parts.iter()).any(|q| q.id == p && linked::has_inlay(q)))
    };
    (d.instances.iter().filter(mixed))
        .filter(|i| !inlay(i))
        .map(|i| i.id)
        .filter(|id| lift::lift(d, &Selection::from([*id])).is_ok())
        .collect()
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
    let on = |l: &crate::model::LoopData| homes.of_shape(l.id, None) == Some(Home::On(k));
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
