//! What the group commands (`commands::groups`) are made of. Shapes and groups move between the drawing and the definitions of
//! groups: [`take`] lifts them out of one place, [`out`] and [`into`] bring them into the coordinates around a group or inside it, and
//! [`put`] lays them down in another. A group is made where it lies, at the drawing's own origin, so what goes into it and comes out
//! again is not measured or rounded at all.
//!
//! In a group that was moved or turned since, coordinates have to be rounded once more. [`rebase`] first gives such a group the
//! drawing's coordinates, which changes nothing that is cut, and then everything moves as it is. The commands compare what is cut
//! before and after ([`super::same`]), so a place where this does not work out is refused, never cut differently.
use super::breaking::{on_drawing, set_along, stale};
use super::{part_of, renumber, shape_local, shape_world};
use super::{to_local, to_world};
use crate::ids::{Fresh, ObjectId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::nesting::{self, compose, Defs};
use crate::selection::Selection;
use crate::shapes::{self, places::follow};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Where a shape or group is: on the drawing (none), or in a group, by its definition.
pub(crate) type Scope = Option<ObjectId>;

/// The place of a shape, or of an instance (top-level or nested), by id.
pub(crate) fn scope_of(d: &ProjectData, id: ObjectId) -> Option<Scope> {
    if d.loops.iter().any(|l| l.id == id) || d.instances.iter().any(|i| i.id == id) {
        return Some(None);
    }
    let has =
        |p: &&PartDef| p.loops.iter().any(|l| l.id == id) || p.children.iter().any(|c| c.id == id);
    d.parts.iter().find(has).map(|p| Some(p.id))
}

#[cfg(test)]
thread_local! {
    /// The shapes and definitions of the places the functions here went to, for tests that count work.
    pub(crate) static LOOKED_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts a look at `scope`, as going through all its shapes.
fn looked(d: &ProjectData, scope: Scope) {
    #[cfg(test)]
    LOOKED_AT.set(
        LOOKED_AT.get()
            + match scope {
                None => d.loops.len(),
                Some(id) => {
                    let p = d.parts.iter().find(|p| p.id == id);
                    d.parts.len() + p.map_or(0, |p| p.loops.len())
                }
            },
    );
    let _ = (d, scope);
}

pub(crate) fn loops(d: &ProjectData, scope: Scope) -> &[LoopData] {
    looked(d, scope);
    match scope {
        None => &d.loops,
        Some(id) => (d.parts.iter().find(|p| p.id == id)).map_or(&[], |p| &p.loops),
    }
}

pub(crate) fn groups(d: &ProjectData, scope: Scope) -> &[ShapeGroup] {
    match scope {
        None => &d.groups,
        Some(id) => (d.parts.iter().find(|p| p.id == id)).map_or(&[], |p| &p.groups),
    }
}

pub(crate) fn instances(d: &ProjectData, scope: Scope) -> &[PartInstance] {
    match scope {
        None => &d.instances,
        Some(id) => (d.parts.iter().find(|p| p.id == id)).map_or(&[], |p| &p.children),
    }
}

/// The lists of shapes, shape groups and instances of a place.
type Lists<'a> = (
    &'a mut Vec<LoopData>,
    &'a mut Vec<ShapeGroup>,
    &'a mut Vec<PartInstance>,
);

fn lists(d: &mut ProjectData, scope: Scope) -> Option<Lists<'_>> {
    looked(d, scope);
    match scope {
        None => Some((&mut d.loops, &mut d.groups, &mut d.instances)),
        Some(id) => (d.parts.iter_mut().find(|p| p.id == id))
            .map(|p| (&mut p.loops, &mut p.groups, &mut p.children)),
    }
}

/// The instance with this id, top-level or nested.
pub(crate) fn placed(d: &ProjectData, id: ObjectId) -> Option<&PartInstance> {
    (d.instances.iter())
        .chain(d.parts.iter().flat_map(|p| &p.children))
        .find(|i| i.id == id)
}

pub(crate) fn placed_mut(d: &mut ProjectData, id: ObjectId) -> Option<&mut PartInstance> {
    (d.instances.iter_mut())
        .chain(d.parts.iter_mut().flat_map(|p| &mut p.children))
        .find(|i| i.id == id)
}

/// Why a group is not in one place only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Repeated {
    /// It, or a group around it, has a linked copy.
    Linked,
    /// A live array repeats it.
    Array,
}

/// The instances through which the definition `scope` is placed, the outermost first: none for the drawing. An error when there is
/// more than one such way.
pub(crate) fn path(d: &ProjectData, scope: Scope) -> Result<Vec<ObjectId>, Repeated> {
    Paths::new(d).of(scope)
}

/// [`path`] for several places: what it takes from the whole project is worked out once.
pub(crate) struct Paths<'a> {
    d: &'a ProjectData,
    counts: HashMap<ObjectId, usize>,
    elsewhere: HashSet<ObjectId>,
    used: HashSet<ObjectId>,
}

impl<'a> Paths<'a> {
    pub fn new(d: &'a ProjectData) -> Self {
        Self {
            d,
            counts: nesting::placed_counts(d, |_| true),
            elsewhere: nesting::elsewhere(d),
            used: nesting::used(d),
        }
    }

    pub fn of(&self, scope: Scope) -> Result<Vec<ObjectId>, Repeated> {
        let (d, used) = (self.d, &self.used);
        let mut out = vec![];
        let mut at = scope;
        if self
            .counts
            .get(&scope.unwrap_or_default())
            .is_some_and(|&n| n > 1)
            || scope.is_some_and(|part| self.elsewhere.contains(&part))
        {
            return Err(Repeated::Linked);
        }
        while let Some(part) = at {
            if let Some(i) = d.instances.iter().find(|i| i.part == part) {
                out.push(i.id);
                if repeats(d, i.arr) {
                    return Err(Repeated::Array);
                }
                break;
            }
            let holder = (d.parts.iter().filter(|p| used.contains(&p.id)))
                .find_map(|p| Some((p, p.children.iter().find(|c| c.part == part)?)));
            let Some((p, child)) = holder.filter(|_| out.len() <= nesting::MAX_GROUP_DEPTH) else {
                break;
            };
            out.push(child.id);
            at = Some(p.id);
        }
        out.reverse();
        Ok(out)
    }
}

/// Whether live array `arr` makes copies.
pub(crate) fn repeats(d: &ProjectData, arr: Option<i64>) -> bool {
    arr.is_some_and(|a| d.arrays.iter().any(|g| g.id == a && g.cell_count() > 1))
}

pub(super) fn at_origin(i: &PartInstance) -> bool {
    i.x == 0.0 && i.y == 0.0 && i.rot_deg == 0.0 && !i.mirror
}

/// The place on the stock that [`first_place`] finds, for each of `parts` that has one.
pub(crate) fn first_places(
    d: &ProjectData,
    parts: &HashSet<ObjectId>,
) -> HashMap<ObjectId, PartInstance> {
    let mut out = HashMap::new();
    if parts.is_empty() {
        return out;
    }
    let defs = Defs::new(d);
    for l in d.instances.iter().flat_map(|i| defs.levels(i)) {
        let part = l.part.id;
        if parts.contains(&part) {
            // as an instance of the Part itself, also when that is in another
            out.entry(part).or_insert_with(|| PartInstance {
                part,
                ..l.place.into_owned()
            });
        }
    }
    out
}

/// The place `scope` has on the stock: its first, when it has several.
fn first_place(d: &ProjectData, scope: Scope) -> PartInstance {
    let Some(part) = scope else {
        return PartInstance::default();
    };
    let defs = Defs::new(d);
    (d.instances.iter())
        .flat_map(|i| defs.levels(i))
        .find(|l| l.part.id == part)
        .map(|l| l.place.into_owned())
        .unwrap_or_default()
}

/// Shapes and groups on their way from one place to another, with the tabs on the shapes and the text and feature groups they use, all
/// in the coordinates of one place.
#[derive(Default, Clone)]
pub(crate) struct Load {
    pub loops: Vec<LoopData>,
    pub groups: Vec<ShapeGroup>,
    pub tabs: Vec<PartTabPt>,
    pub instances: Vec<PartInstance>,
}

impl Load {
    /// Something in it is made again from its settings, where it lies.
    fn follows(&self) -> bool {
        let follows = |g: &ShapeGroup| {
            g.linked.is_some()
                || g.generated.is_some()
                || g.text.as_ref().is_some_and(|t| t.path_src.is_some())
        };
        self.groups.iter().any(follows)
    }

    /// The ids of its shapes and groups.
    pub fn ids(&self) -> Selection {
        let shapes = self.loops.iter().map(|l| l.id);
        shapes.chain(self.instances.iter().map(|i| i.id)).collect()
    }
}

/// Takes the shapes and instances `ids` out of `scope`, with their tabs, and with the text and feature groups nothing else there uses
/// (a copy of one that is still used).
pub(crate) fn take(d: &mut ProjectData, scope: Scope, ids: &Selection) -> Load {
    let mut out = Load::default();
    match scope {
        None => {
            for o in &mut d.ops {
                let Some(v) = &mut o.p.tab_pts else { continue };
                v.retain(|t| {
                    let goes = ids.contains(&t.s);
                    if goes {
                        out.tabs.push(PartTabPt {
                            op: o.id,
                            s: t.s,
                            place: t.place,
                        });
                    }
                    !goes
                });
            }
        }
        Some(part) => {
            if let Some(p) = d.parts.iter_mut().find(|p| p.id == part) {
                let (go, stay) = p.tabs.iter().partition(|t| ids.contains(&t.s));
                (out.tabs, p.tabs) = (go, stay);
            }
        }
    }
    let Some((loops, groups, instances)) = lists(d, scope) else {
        return out;
    };
    (out.loops, *loops) = (std::mem::take(loops).into_iter()).partition(|l| ids.contains(&l.id));
    (out.instances, *instances) =
        (std::mem::take(instances).into_iter()).partition(|i| ids.contains(&i.id));
    let used: HashSet<i64> = out.loops.iter().filter_map(|l| l.grp).collect();
    let still: HashSet<i64> = loops.iter().filter_map(|l| l.grp).collect();
    out.groups = (groups.iter().filter(|g| used.contains(&g.id)))
        .cloned()
        .collect();
    groups.retain(|g| !used.contains(&g.id) || still.contains(&g.id));
    out
}

/// Takes the shapes `gone` out of `scope`, with their tabs and the text and feature groups nothing else there uses.
pub(crate) fn drop_shapes(d: &mut ProjectData, scope: Scope, gone: &Selection) {
    match scope {
        None => {
            for v in d.ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut()) {
                v.retain(|t| !gone.contains(&t.s));
            }
        }
        Some(id) => {
            if let Some(p) = d.parts.iter_mut().find(|p| p.id == id) {
                p.tabs.retain(|t| !gone.contains(&t.s));
            }
        }
    }
    let Some((loops, groups, _)) = lists(d, scope) else {
        return;
    };
    let (mut used, mut still) = (HashSet::new(), HashSet::new());
    loops.retain(|l| {
        let goes = gone.contains(&l.id);
        let set = if goes { &mut used } else { &mut still };
        set.extend(l.grp);
        !goes
    });
    groups.retain(|g| !used.contains(&g.id) || still.contains(&g.id));
}

/// Adds the instances `new` to `scope`, at their places by id as [`put`] does.
pub(crate) fn place_all(d: &mut ProjectData, scope: Scope, new: Vec<PartInstance>) {
    let Some((_, _, instances)) = lists(d, scope) else {
        return;
    };
    let sorted = instances.is_sorted_by_key(|i| i.id);
    instances.extend(new);
    if sorted {
        instances.sort_by_key(|i| i.id);
    }
}

/// Adds `v` to `list` at its place by `id`, when the list is in that order, and else at the end: what goes and comes back is then
/// where it was.
fn insert_by<T, K: Ord>(list: &mut Vec<T>, v: T, id: impl Fn(&T) -> K) {
    let k = match list.is_sorted_by_key(&id) {
        true => list.partition_point(|x| id(x) < id(&v)),
        false => list.len(),
    };
    list.insert(k, v);
}

/// The shapes of `a` and `b`, the ones drawn first in front (ids go up as shapes are drawn), and otherwise in the order they have in
/// each: Subtract takes the first shape as its base, and Clean up keeps the first of two that are the same.
pub(super) fn by_age(a: Vec<LoopData>, b: Vec<LoopData>) -> Vec<LoopData> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let mut b = b.into_iter().peekable();
    for l in a {
        while let Some(older) = b.next_if(|o| o.id < l.id) {
            out.push(older);
        }
        out.push(l);
    }
    out.extend(b);
    out
}

/// Lays `load` down in `scope`, whose coordinates it has. Its shapes go among the others in the order they were drawn, so group and
/// ungroup give the drawing back. Its text and feature groups get another number when theirs is taken there.
pub(crate) fn put(d: &mut ProjectData, scope: Scope, mut load: Load) {
    let Some((loops, groups, instances)) = lists(d, scope) else {
        return;
    };
    for mut g in load.groups {
        if groups.iter().any(|x| x.id == g.id) {
            let other = load.loops.iter().filter_map(|l| l.grp).max().unwrap_or(0);
            let new = (groups.iter().map(|x| x.id)).fold(other, i64::max) + 1;
            for l in load.loops.iter_mut().filter(|l| l.grp == Some(g.id)) {
                l.grp = Some(new);
            }
            g.id = new;
        }
        insert_by(groups, g, |g| g.id);
    }
    for i in load.instances {
        insert_by(instances, i, |i| i.id);
    }
    *loops = by_age(std::mem::take(loops), load.loops);
    match scope {
        None => {
            for t in &load.tabs {
                let op = d.ops.iter_mut().find(|o| o.id == t.op);
                if let Some(v) = op.and_then(|o| o.p.tab_pts.as_mut()) {
                    v.push(TabPt {
                        s: t.s,
                        place: t.place,
                    });
                }
            }
        }
        Some(part) => {
            if let Some(p) = d.parts.iter_mut().find(|p| p.id == part) {
                p.tabs.append(&mut load.tabs);
            }
        }
    }
}

/// Text and linked features that came out of a group as plain shapes: name, and whether it is an inlay.
pub(crate) type Lost = Vec<(String, bool)>;

/// Brings `load` from the coordinates of the group `inst` places into those around it. It is hidden, locked and not cut as the group
/// was. `d` has the operations; `old` is the features that were out of date before.
pub(crate) fn out(
    d: &ProjectData,
    load: &mut Load,
    inst: &PartInstance,
    old: &HashSet<i64>,
) -> Lost {
    let mut lost = vec![];
    if !at_origin(inst) {
        let part = PartDef {
            id: inst.part,
            loops: std::mem::take(&mut load.loops),
            groups: std::mem::take(&mut load.groups),
            ..PartDef::default()
        };
        let there = on_drawing(d, inst, &part, &[(inst.part, old.clone())].into());
        (load.loops, load.groups, lost) = (there.shapes, there.groups, there.lost);
        for g in &mut load.groups {
            if inst.mirror {
                // one along a shape is in `lost` already
                if g.text.take().is_some_and(|t| t.path_src.is_none()) {
                    lost.push((g.name.clone(), false));
                }
            } else if let Some(t) = &mut g.text {
                t.path.iter_mut().for_each(|q| *q = to_world(inst, *q));
            }
        }
        set_along(&mut load.groups, &part, &load.loops);
        tabs_along(&mut load.tabs, &part.loops, &load.loops);
    }
    for l in &mut load.loops {
        l.hide |= inst.hide;
        l.lock |= inst.lock;
    }
    for i in &mut load.instances {
        *i = compose(inst, i);
    }
    lost
}

/// Has `tabs`, on the shapes `was`, stay where they are on the same shapes in other coordinates, `now`.
fn tabs_along(tabs: &mut [PartTabPt], was: &[LoopData], now: &[LoopData]) {
    for t in tabs {
        let find = |v: &'_ [LoopData]| v.iter().position(|l| l.id == t.s);
        if let Some((a, b)) = find(was).zip(find(now)) {
            t.place = shapes::places::moved(&was[a], &now[b], t.place);
        }
    }
}

/// Brings `load` from the coordinates around the group `inst` places into its own. False, with `load` as it was, when that would
/// make something again that follows its settings: it is rounded where it lies.
pub(crate) fn into(load: &mut Load, inst: &PartInstance) -> bool {
    if at_origin(inst) {
        return true;
    }
    if load.follows() {
        return false;
    }
    let own: Vec<LoopData> = load.loops.iter().map(|l| shape_local(inst, l)).collect();
    tabs_along(&mut load.tabs, &load.loops, &own);
    load.loops = own;
    for i in &mut load.instances {
        *i = relative(inst, i);
    }
    true
}

/// The placement that [`compose`] with `parent` makes `i` of.
fn relative(parent: &PartInstance, i: &PartInstance) -> PartInstance {
    let [x, y] = to_local(parent, [i.x, i.y]);
    PartInstance {
        x,
        y,
        rot_deg: super::canonical_rot(if parent.mirror {
            parent.rot_deg - i.rot_deg
        } else {
            i.rot_deg - parent.rot_deg
        }),
        mirror: parent.mirror != i.mirror,
        ..i.clone()
    }
}

/// Gives each group of `path` (from [`path`], the outermost first) the coordinates of the drawing, so its shapes are in it as they are
/// cut. Nothing that is cut changes. Returns what no longer follows its settings.
pub(crate) fn rebase(d: &mut ProjectData, path: &[ObjectId]) -> Lost {
    let mut lost = vec![];
    for &id in path {
        let Some(inst) = placed(d, id).filter(|i| !at_origin(i)).cloned() else {
            continue;
        };
        let scope = Some(inst.part);
        let all: Selection = (loops(d, scope).iter().map(|l| l.id))
            .chain(instances(d, scope).iter().map(|i| i.id))
            .collect();
        let old = old_features(d, inst.part);
        let mut load = take(d, scope, &all);
        let place = PartInstance {
            hide: false,
            skip: false,
            lock: false,
            ..inst
        };
        lost.extend(out(d, &mut load, &place, &old));
        put(d, scope, load);
        if let Some(i) = placed_mut(d, id) {
            (i.x, i.y, i.rot_deg, i.mirror) = (0.0, 0.0, 0.0, false);
        }
    }
    lost
}

/// The linked features of `part` that are out of date.
pub(crate) fn old_features(d: &ProjectData, part: ObjectId) -> HashSet<i64> {
    let ids: Vec<ObjectId> = (d.instances.iter().map(|i| i.id)).collect();
    let mut all = match d
        .parts
        .iter()
        .any(|p| p.groups.iter().any(|g| g.linked.is_some()))
    {
        true => stale(d, &ids),
        false => HashMap::new(),
    };
    all.remove(&part).unwrap_or_default()
}

/// Copies of the definitions `parts`, with new ids for them, their shapes and the instances in them; those that hold each other hold the
/// copies. Returns each copy's id by its original's.
pub(crate) fn copy_definitions(
    d: &mut ProjectData,
    parts: &HashSet<ObjectId>,
) -> HashMap<ObjectId, ObjectId> {
    let mut ids = Fresh::new(d);
    let mut new: Vec<PartDef> = (d.parts.iter())
        .filter(|p| parts.contains(&p.id))
        .cloned()
        .collect();
    let of: HashMap<ObjectId, ObjectId> = new.iter().map(|p| (p.id, ids.next(d))).collect();
    let mut copies = HashMap::new();
    for p in &mut new {
        p.id = of[&p.id];
        let mut map = HashMap::new();
        for l in &mut p.loops {
            let id = ids.next(d);
            map.insert(l.id, id);
            l.id = id;
        }
        for c in &mut p.children {
            c.id = ids.next(d);
            c.part = of.get(&c.part).copied().unwrap_or(c.part);
        }
        for t in &mut p.tabs {
            t.s = map.get(&t.s).copied().unwrap_or(t.s);
        }
        renumber(&mut p.groups, &map);
        copies.extend(map);
    }
    crate::flute::copied_by(&mut d.ops, &copies);
    d.parts.extend(new);
    of
}

/// Gives `load` new ids, with everything in it that names its shapes, and its groups copies of their definitions. The
/// settings of what is not in it whole are the caller's to drop.
pub(crate) fn copy_load(d: &mut ProjectData, load: &mut Load, linked: bool) {
    if !linked {
        let held = nesting::reachable_from(d, load.instances.iter().map(|i| i.part));
        let of = copy_definitions(d, &held);
        for i in &mut load.instances {
            i.part = of.get(&i.part).copied().unwrap_or(i.part);
        }
    }
    let mut ids = Fresh::new(d);
    let mut map = HashMap::new();
    for l in &mut load.loops {
        let id = ids.next(d);
        map.insert(l.id, id);
        l.id = id;
    }
    for i in &mut load.instances {
        i.id = ids.next(d);
    }
    for t in &mut load.tabs {
        t.s = map.get(&t.s).copied().unwrap_or(t.s);
    }
    renumber(&mut load.groups, &map);
    crate::flute::copied_by(&mut d.ops, &map);
}

/// Everything in the groups `tops` place, at any depth: the instances, those `tops` themselves included.
pub(crate) fn inside(d: &ProjectData, tops: &Selection) -> Vec<ObjectId> {
    let mut out = vec![];
    let mut todo: Vec<ObjectId> = tops.iter().copied().collect();
    let mut seen = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(p) = placed(d, id).and_then(|i| part_of(d, i)) else {
            continue;
        };
        out.push(id);
        todo.extend(p.children.iter().map(|c| c.id));
    }
    out
}

/// The move `by` (mm on the stock) in the coordinates of `scope`.
pub(crate) fn step_in(d: &ProjectData, scope: Scope, by: [f64; 2]) -> [f64; 2] {
    let place = first_place(d, scope);
    if place.rot_deg == 0.0 && !place.mirror {
        return by;
    }
    to_local(&place, [place.x + by[0], place.y + by[1]])
}

/// The bounding box (mm on the stock) of the shapes and groups `sel`, on the drawing or in a group.
pub(crate) fn bbox(d: &ProjectData, sel: &Selection) -> Option<[f64; 4]> {
    let scope = scope_of(d, *sel.iter().next()?)?;
    if scope.is_none() {
        return super::selection_bbox(d, sel);
    }
    let place = first_place(d, scope);
    let defs = Defs::new(d);
    let own = (loops(d, scope).iter().filter(|l| sel.contains(&l.id)))
        .filter_map(|l| shapes::bbox(&shape_world(&place, l)));
    let nested = (instances(d, scope).iter().filter(|i| sel.contains(&i.id)))
        .filter_map(|i| super::part_bbox_in(&defs, &compose(&place, i)));
    own.chain(nested).reduce(super::join)
}

/// Resizes the shapes `ids` in `scope`, which has the drawing's coordinates ([`rebase`]), from box `old` to box `new`, as loose shapes
/// are resized; their tabs and starts stay where they are on them.
pub(crate) fn fit(
    d: &mut ProjectData,
    scope: Scope,
    ids: &Selection,
    old: [f64; 4],
    new: [f64; 4],
) {
    let Some(part) = scope else {
        let mut all: Vec<&mut LoopData> = (d.loops.iter_mut())
            .filter(|l| ids.contains(&l.id))
            .collect();
        return shapes::fit_to_bbox(&mut all, old, new);
    };
    let Some(p) = d.parts.iter_mut().find(|p| p.id == part) else {
        return;
    };
    for l in p.loops.iter_mut().filter(|l| ids.contains(&l.id)) {
        let was = l.clone();
        shapes::fit_to_bbox(&mut [&mut *l], old, new);
        if shapes::places::same_edges(&was, l) {
            continue;
        }
        l.start = was.start.and_then(|s| follow(&was, l, s).place());
        p.tabs.retain_mut(|t| {
            let now = if t.s == l.id {
                follow(&was, l, t.place).place()
            } else {
                Some(t.place)
            };
            now.map(|p| t.place = p).is_some()
        });
    }
}
