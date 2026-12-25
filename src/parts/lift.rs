//! Design tools on the shapes of groups (contract 7 of the groups plan). The tools read and write the loose shapes of a drawing. So
//! the shapes of the selected groups are [`lift`]ed: a copy of the project has them loose, where they are on the stock, with their
//! ids, layers, operations, tabs and curves. The tool runs on that copy as on any drawing, and [`Lifted::lower`] puts the shapes back
//! into their groups.
//!
//! What the tool left alone gets back the exact values it had: nothing is measured or rounded there and back. A shape it made goes
//! into the group of the shapes it was made from; from several groups, into the nearest group around all of them, or on the drawing.
//! The cutting order is the one the tool left on the copy, so a tool changes the program as it does on loose shapes.
//!
//! A group with linked copies (outside an opened group too), or one a live array repeats, is refused: the change would reach every copy.
use super::regroup::{self, at_origin, repeats};
use super::{set_along, shape_local, shape_world, tab_on, tab_place, to_local, to_world};
use crate::i18n::n_;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::nesting::Defs;
use crate::selection::Selection;
use crate::shapes::{self, linked};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub const LINKED: &str = n_("This group has linked copies, and the change would reach every copy: double-click the group to open and change them all, or use Unlink on it first.");
const ARRAYED: &str =
    n_("A live array repeats this group: flatten or remove the array first, then try again.");
const FEATURE: &str = n_("A linked feature lies in one group with everything it follows, and these shapes are in different groups: put them in one group first.");
const SET: &str = n_("A text or a set of shapes that were made together stays in one group, and this would divide it over several: put the shapes in one group first.");
const NOT_CUT: &str = n_("One of the groups is set not to be cut, but the result would be cut: set that group to be cut first, or select only shapes of that group.");

/// A place shapes can go back to: a group's definition.
struct Place {
    /// Where it is on the stock, hidden, locked and not cut as the groups around it are.
    at: PartInstance,
    /// The instances around its shapes, the outermost first, with the definition each places.
    path: Vec<(ObjectId, ObjectId)>,
}

/// A project with the shapes of the selected groups loose.
pub struct Lifted {
    /// The project a tool works on. The groups are still there, without the shapes that were lifted.
    pub data: ProjectData,
    /// The shapes of the selection, all loose there.
    pub selection: Selection,
    /// The definition each lifted shape is from.
    homes: HashMap<ObjectId, ObjectId>,
    /// The definitions shapes were lifted from, in the order of the drawing.
    from: Vec<ObjectId>,
    /// Those, and the ones around them.
    places: HashMap<ObjectId, Place>,
    /// The number each text or feature group of a definition has on the copy.
    groups: Vec<(ObjectId, i64, i64)>,
}

/// The shapes each new shape was made from. One that is not here was made from the whole selection.
pub(crate) type Made = HashMap<ObjectId, Vec<ObjectId>>;

/// What [`Lifted::lower`] made.
pub(crate) struct Lowered {
    pub data: ProjectData,
    /// The definition each shape that is in a group now lies in.
    homes: HashMap<ObjectId, ObjectId>,
    /// The groups that are gone, because nothing is left in them, by name.
    pub gone: Vec<String>,
}

/// Whether `sel` holds a group, or a shape of one, so that a tool needs [`lift`].
pub fn needs(d: &ProjectData, sel: &Selection) -> bool {
    !sel.is_empty() && !d.parts.is_empty() && {
        let loose = d.loops.iter().filter(|l| sel.contains(&l.id)).count();
        loose < sel.len() && {
            let nested = d.parts.iter().flat_map(|p| &p.children);
            (d.instances.iter().chain(nested)).any(|i| sel.contains(&i.id))
                || (d.parts.iter()).any(|p| p.loops.iter().any(|l| sel.contains(&l.id)))
        }
    }
}

/// The project with the shapes of the groups in `sel` loose, and those of the groups that shapes in `sel` are in. An error is why a
/// group cannot be changed.
pub fn lift(d: &ProjectData, sel: &Selection) -> Result<Lifted, &'static str> {
    let mut out = laid_out(d, sel)?;
    #[cfg(test)]
    ORDERED.set(ORDERED.get() + 1);
    crate::cut_order::keep(d, &mut out.data, &Default::default(), None);
    Ok(out)
}

#[cfg(test)]
thread_local! {
    /// How many lifts got their cutting order, which is most of the work of one, for tests that count work.
    pub(crate) static ORDERED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Why the shapes of the groups in `sel` cannot be [`lift`]ed; none when they can.
pub(crate) fn refused(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    laid_out(d, sel).err()
}

/// [`lift`] without the cutting order: enough to say whether a tool can run, not to run it.
fn laid_out(d: &ProjectData, sel: &Selection) -> Result<Lifted, &'static str> {
    let direct: HashSet<ObjectId> = (d.parts.iter())
        .filter(|p| p.loops.iter().any(|l| sel.contains(&l.id)))
        .map(|p| p.id)
        .collect();
    let defs = Defs::new(d);
    let mut chosen: HashSet<ObjectId> = HashSet::new();
    let mut count: HashMap<ObjectId, usize> = HashMap::new();
    let mut from = vec![];
    let mut arrayed = HashSet::new();
    let mut places: HashMap<ObjectId, Place> = HashMap::new();
    for top in &d.instances {
        let levels = defs.levels(top);
        let mut whole = vec![false; levels.len()];
        let mut wanted = vec![false; levels.len()];
        for (k, l) in levels.iter().enumerate() {
            whole[k] = sel.contains(&l.place.id) || l.parent.is_some_and(|p| whole[p]);
            *count.entry(l.part.id).or_default() += 1;
            wanted[k] = whole[k] || direct.contains(&l.part.id);
            if whole[k] {
                chosen.insert(l.part.id);
            }
            if wanted[k] && !from.contains(&l.part.id) {
                from.push(l.part.id);
                if repeats(d, top.arr) {
                    arrayed.insert(l.part.id);
                }
            }
        }
        for k in (0..levels.len()).filter(|&k| wanted[k]) {
            // itself and what is around it
            for at in std::iter::successors(Some(k), |&k| levels[k].parent) {
                let mut path: Vec<_> = std::iter::successors(Some(at), |&k| levels[k].parent)
                    .map(|k| (levels[k].place.id, levels[k].part.id))
                    .collect();
                path.reverse();
                places.entry(levels[at].part.id).or_insert_with(|| Place {
                    at: levels[at].place.clone().into_owned(),
                    path,
                });
            }
        }
    }
    // in the drawing of an opened group: also placed outside it
    let outside = crate::nesting::elsewhere(d);
    let linked = |p: &ObjectId| count.get(p) != Some(&1) || outside.contains(p);
    if from.iter().any(linked) {
        return Err(LINKED);
    }
    if !arrayed.is_empty() {
        return Err(ARRAYED);
    }
    let mut out = Lifted {
        data: d.clone(),
        selection: Selection::new(),
        homes: HashMap::new(),
        from,
        places,
        groups: vec![],
    };
    for id in out.from.clone() {
        out.place_shapes(d, id);
    }
    out.selection = (out.data.loops.iter())
        .filter(|l| sel.contains(&l.id) || out.homes.get(&l.id).is_some_and(|p| chosen.contains(p)))
        .map(|l| l.id)
        .collect();
    Ok(out)
}

impl Lifted {
    /// Takes the shapes of definition `id` out of it and lays them on the drawing.
    fn place_shapes(&mut self, d: &ProjectData, id: ObjectId) {
        let (Some(place), Some(k)) = (
            self.places.get(&id),
            self.data.parts.iter().position(|p| p.id == id),
        ) else {
            return;
        };
        let at = &place.at;
        let w = &mut self.data;
        let part = PartDef {
            loops: std::mem::take(&mut w.parts[k].loops),
            groups: std::mem::take(&mut w.parts[k].groups),
            tabs: std::mem::take(&mut w.parts[k].tabs),
            ..PartDef::default()
        };
        let straight = at_origin(at);
        let mut loops: Vec<LoopData> = (part.loops.iter())
            .map(|l| match straight {
                true => l.clone(),
                false => shape_world(at, l),
            })
            .collect();
        let mut groups = part.groups.clone();
        if !straight {
            for q in (groups.iter_mut())
                .filter_map(|g| g.text.as_mut())
                .flat_map(|t| &mut t.path)
            {
                *q = to_world(at, *q);
            }
            set_along(&mut groups, &part, &loops);
            linked::carry(&mut groups, &d.ops, at, true, &part.loops, &loops);
        }
        let mut next = w.groups.iter().map(|g| g.id).fold(0, i64::max);
        let mut numbers = HashMap::new();
        for g in &mut groups {
            next += 1;
            numbers.insert(g.id, next);
            self.groups.push((id, next, g.id));
            g.id = next;
        }
        for l in &mut loops {
            l.grp = l.grp.and_then(|g| numbers.get(&g).copied());
            l.hide |= at.hide;
            l.lock |= at.lock;
            self.homes.insert(l.id, id);
        }
        let there: HashMap<ObjectId, &LoopData> = loops.iter().map(|l| (l.id, l)).collect();
        for t in &part.tabs {
            let list = (w.ops.iter_mut().find(|o| o.id == t.op)).and_then(|o| o.p.tab_pts.as_mut());
            if let (Some(list), Some(l)) = (list, there.get(&t.s)) {
                list.extend(tab_on(at, t, l));
            }
        }
        w.loops.append(&mut loops);
        w.groups.append(&mut groups);
    }

    /// The definition a shape made from `sources` goes into: the nearest around all of them. None for the drawing.
    fn common(&self, sources: &[ObjectId]) -> Option<ObjectId> {
        let path = |s: &ObjectId| {
            let place = self.homes.get(s).and_then(|p| self.places.get(p));
            place.map_or(&[][..], |p| &p.path)
        };
        let mut all = sources.iter().map(path);
        let mut near = all.next()?;
        for p in all {
            let same = near.iter().zip(p).take_while(|(a, b)| a == b).count();
            near = &near[..same];
        }
        near.last().map(|(_, part)| *part)
    }

    /// Whether what is in `scope` is not cut because of a group around it.
    fn skipped(&self, scope: Option<ObjectId>) -> bool {
        (scope.and_then(|p| self.places.get(&p))).is_some_and(|p| p.at.skip)
    }

    /// Puts the shapes back into their groups: `after` is [`Lifted::data`] as the tool left it, `made` says what its new shapes were
    /// made from, and `before` is the project that was lifted. An error is why the result has no place.
    pub(crate) fn lower(
        &self,
        before: &ProjectData,
        after: ProjectData,
        made: &Made,
    ) -> Result<Lowered, &'static str> {
        // a shape that went can be the one another group was cut after: the order of the copy is put right first, as every step does for
        // loose shapes, because it is the order wanted below. Where it cannot be, the step says so (`cut_order::in_order`)
        let mut after = after;
        let _ = crate::cut_order::keep_rest(&self.data, &mut after);
        let homes = self.targets(&after, made)?;
        let scope_of_group = self.group_places(&after, &homes)?;
        let mut out = after.clone();
        let is_loose = |l: &LoopData| !homes.contains_key(&l.id);
        out.loops.retain(is_loose);
        out.groups
            .retain(|g| scope_of_group.get(&g.id).copied().flatten().is_none());
        for v in out.ops.iter_mut().filter_map(|o| o.p.tab_pts.as_mut()) {
            v.retain(|t| !homes.contains_key(&t.s));
        }
        // a copy keeps the number of the text or feature its source is in, which is not where the copy goes
        let went = |g: &i64| scope_of_group.get(g).is_some_and(Option::is_some);
        for l in &mut out.loops {
            l.grp = l.grp.filter(|g| !went(g));
        }
        let mut work = super::SEARCH_WORK;
        let mut targets = self.from.clone();
        for l in &after.loops {
            if let Some(p) = homes.get(&l.id).filter(|p| !targets.contains(p)) {
                targets.push(*p);
            }
        }
        for id in targets {
            let Some(own) = before.parts.iter().find(|p| p.id == id) else {
                continue;
            };
            let (part, changed) = self.lowered(own, &after, &homes, &scope_of_group);
            match out.parts.iter_mut().find(|p| p.id == id) {
                Some(p) => {
                    (p.loops, p.groups, p.tabs) = (part.loops, part.groups, part.tabs);
                }
                None => out.parts.push(part),
            }
            if !changed.is_empty() {
                let points = regroup::points(&after, None, &changed);
                regroup::settle(&mut out, Some(id), &changed, &points, &mut work);
            }
        }
        let gone = self.drop_empty(before, &mut out);
        crate::cut_order::keep_lowered(before, &self.data, &after, &mut out);
        Ok(Lowered {
            data: out,
            homes,
            gone,
        })
    }

    /// The definition each shape of `after` goes into, for those that go into one.
    fn targets(
        &self,
        after: &ProjectData,
        made: &Made,
    ) -> Result<HashMap<ObjectId, ObjectId>, &'static str> {
        let known: HashSet<ObjectId> = self.data.loops.iter().map(|l| l.id).collect();
        let all: Vec<ObjectId> = self.selection.iter().copied().collect();
        let there: HashSet<ObjectId> = after.loops.iter().map(|l| l.id).collect();
        let gone: Vec<&LoopData> = (self.data.loops.iter())
            .filter(|l| !there.contains(&l.id))
            .collect();
        let mut out = HashMap::new();
        for l in &after.loops {
            let joined;
            let sources = if known.contains(&l.id) {
                joined = self.joined(l, &gone);
                if joined.is_empty() {
                    out.extend(self.homes.get(&l.id).map(|p| (l.id, *p)));
                    continue;
                }
                &joined
            } else {
                made.get(&l.id).filter(|s| !s.is_empty()).unwrap_or(&all)
            };
            let to = self.common(sources);
            let not_cut = |s: &ObjectId| self.skipped(self.homes.get(s).copied());
            if !self.skipped(to)
                && sources.iter().any(not_cut)
                && after.ops.iter().any(|o| after.op_cuts(o, l))
            {
                return Err(NOT_CUT);
            }
            out.extend(to.map(|p| (l.id, p)));
        }
        Ok(out)
    }

    /// Shape `l`, which was there before, and those of `gone` from other places that a tool joined to it: none when it is still where
    /// it was, or smaller.
    fn joined(&self, l: &LoopData, gone: &[&LoopData]) -> Vec<ObjectId> {
        let home = self.homes.get(&l.id);
        let others: Vec<&LoopData> = (gone.iter())
            .filter(|g| self.homes.get(&g.id) != home)
            .copied()
            .collect();
        let own = self.data.loops.iter().find(|w| w.id == l.id);
        let Some(own) = own.filter(|w| !others.is_empty() && !same_outline(w, l)) else {
            return vec![];
        };
        if points_mm(l).all(|p| shapes::dist_to_loop(own, p) <= NEAR) {
            return vec![];
        }
        let mut from = along(l, &others);
        if !from.is_empty() {
            from.push(l.id);
        }
        from
    }

    /// The definition, and the number there, of the text or feature group that has number `n` on the copy.
    pub(crate) fn own_group(&self, n: i64) -> Option<(ObjectId, i64)> {
        let g = self.groups.iter().find(|(_, there, _)| *there == n)?;
        Some((g.0, g.2))
    }

    /// The place of each text and feature group of `after`: that of its shapes, which is one place for all of them and for what a
    /// linked feature follows.
    fn group_places(
        &self,
        after: &ProjectData,
        homes: &HashMap<ObjectId, ObjectId>,
    ) -> Result<HashMap<i64, Option<ObjectId>>, &'static str> {
        let was: HashMap<i64, &ShapeGroup> = self.data.groups.iter().map(|g| (g.id, g)).collect();
        let there: HashSet<ObjectId> = after.loops.iter().map(|l| l.id).collect();
        let mut members: HashMap<i64, Vec<&LoopData>> = HashMap::new();
        for l in &after.loops {
            if let Some(g) = l.grp {
                members.entry(g).or_default().push(l);
            }
        }
        let mut out = HashMap::new();
        for g in &after.groups {
            let own = (self.groups.iter().find(|(_, there, _)| *there == g.id)).map(|(p, _, _)| *p);
            let of = |l: &&LoopData| homes.get(&l.id).copied();
            let shapes = members.get(&g.id).map_or(&[][..], Vec::as_slice);
            let place = match was.contains_key(&g.id) {
                true => own,
                false => shapes.first().and_then(of),
            };
            let whole = g.text.is_some() || g.linked.is_some() || g.generated.is_some();
            // a copy of a member, or one that was joined to a shape elsewhere, may go there: it is no member any more
            let stays = |l: &&LoopData| of(l) == place || !whole;
            if !shapes.iter().all(stays) {
                return Err(if g.linked.is_some() { FEATURE } else { SET });
            }
            if let Some(f) = g.linked.as_ref().filter(|_| was.get(&g.id) != Some(&g)) {
                let mut sources = f.sources().filter(|s| there.contains(s));
                if sources.any(|s| homes.get(&s).copied() != place) {
                    return Err(FEATURE);
                }
            }
            out.insert(g.id, place);
        }
        Ok(out)
    }

    /// The shapes, groups and tabs that definition `own` has after the tool, and the shapes whose place or tabs are new.
    fn lowered(
        &self,
        own: &PartDef,
        after: &ProjectData,
        homes: &HashMap<ObjectId, ObjectId>,
        places: &HashMap<i64, Option<ObjectId>>,
    ) -> (PartDef, Selection) {
        let id = own.id;
        let mut out = own.clone();
        let mut changed = Selection::new();
        let default = PartInstance::default();
        let at = self.places.get(&id).map_or(&default, |p| &p.at);
        let straight = at_origin(at);
        // the numbers of its groups: their own, and free ones for those that are new
        let mut next = own.groups.iter().map(|g| g.id).fold(0, i64::max);
        let mut number: HashMap<i64, i64> = HashMap::new();
        for g in (after.groups.iter()).filter(|g| places.get(&g.id) == Some(&Some(id))) {
            let was = (self.groups.iter()).find(|(p, there, _)| *p == id && *there == g.id);
            let own = was.map_or_else(
                || {
                    next += 1;
                    next
                },
                |(_, _, own)| *own,
            );
            number.insert(g.id, own);
        }
        let mine: Vec<&LoopData> = (after.loops.iter())
            .filter(|l| homes.get(&l.id) == Some(&id))
            .collect();
        let now: HashMap<ObjectId, &LoopData> = mine.iter().map(|l| (l.id, *l)).collect();
        let was: HashMap<ObjectId, &LoopData> = (self.data.loops.iter())
            .filter(|l| self.homes.get(&l.id) == Some(&id))
            .map(|l| (l.id, l))
            .collect();
        let mut one = |l: &LoopData, kept: Option<(&LoopData, &LoopData)>| -> LoopData {
            let grp = l.grp.and_then(|g| number.get(&g).copied());
            let mut o = match kept {
                // where it was: only what it says of itself can be new
                Some((lifted, own)) if same_outline(lifted, l) => LoopData {
                    ops: l.ops.clone(),
                    lay: l.lay,
                    name: l.name.clone(),
                    ..own.clone()
                },
                _ => {
                    changed.insert(l.id);
                    LoopData {
                        arr: None,
                        ..if straight {
                            l.clone()
                        } else {
                            shape_local(at, l)
                        }
                    }
                }
            };
            o.grp = grp;
            // hidden or locked by the group is not hidden or locked by itself
            let flag = |now: bool, around: bool, kept: Option<(bool, bool)>| match kept {
                Some((lifted, own)) if lifted == now => own,
                _ => now && !around,
            };
            o.hide = flag(l.hide, at.hide, kept.map(|(l, own)| (l.hide, own.hide)));
            o.lock = flag(l.lock, at.lock, kept.map(|(l, own)| (l.lock, own.lock)));
            o
        };
        let mut loops: Vec<LoopData> = (own.loops.iter())
            .filter_map(|l| {
                let now = now.get(&l.id)?;
                Some(one(now, was.get(&l.id).map(|w| (*w, l))))
            })
            .collect();
        loops.extend(
            (mine.iter())
                .filter(|l| !was.contains_key(&l.id))
                .map(|l| one(l, None)),
        );
        out.loops = loops;
        out.groups = self.lowered_groups(own, after, &number, (at, &mine, &out.loops));
        out.tabs = self.lowered_tabs(own, after, &now, &mut changed);
        if !self.from.contains(&id) {
            // a group around those that were lifted: what it holds itself never left it
            out.loops.splice(0..0, own.loops.iter().cloned());
            out.groups.splice(0..0, own.groups.iter().cloned());
            out.tabs.splice(0..0, own.tabs.iter().cloned());
        }
        (out, changed)
    }

    /// The text and feature groups of `own` after the tool. `number` has theirs, by the number on the drawing; `mine` are the shapes on
    /// the drawing and as they are in the group placed by `at`.
    fn lowered_groups(
        &self,
        own: &PartDef,
        after: &ProjectData,
        number: &HashMap<i64, i64>,
        (at, mine, loops): (&PartInstance, &[&LoopData], &[LoopData]),
    ) -> Vec<ShapeGroup> {
        let lifted: HashMap<i64, &ShapeGroup> =
            self.data.groups.iter().map(|g| (g.id, g)).collect();
        let mut out = vec![];
        let mut fresh = vec![];
        for g in &after.groups {
            let Some(&n) = number.get(&g.id) else {
                continue;
            };
            let kept = own.groups.iter().find(|o| o.id == n);
            match kept.filter(|_| lifted.get(&g.id) == Some(&g)) {
                Some(own) => out.push(own.clone()),
                None => fresh.push(ShapeGroup { id: n, ..g.clone() }),
            }
        }
        if !at_origin(at) && !fresh.is_empty() {
            for q in (fresh.iter_mut())
                .filter_map(|g| g.text.as_mut())
                .flat_map(|t| &mut t.path)
            {
                *q = to_local(at, *q);
            }
            let from: Vec<LoopData> = mine.iter().map(|l| (*l).clone()).collect();
            linked::carry(&mut fresh, &after.ops, at, false, &from, loops);
        }
        out.extend(fresh);
        let place = |g: &ShapeGroup| own.groups.iter().position(|o| o.id == g.id);
        out.sort_by_key(|g| place(g).unwrap_or(usize::MAX));
        out
    }

    /// The manual tabs of `own` after the tool, on its shapes `now`. Adds the shapes with other tabs to `changed`.
    fn lowered_tabs(
        &self,
        own: &PartDef,
        after: &ProjectData,
        now: &HashMap<ObjectId, &LoopData>,
        changed: &mut Selection,
    ) -> Vec<PartTabPt> {
        let at = self.places.get(&own.id).map(|p| &p.at);
        type On<'a> = HashMap<(OperationId, ObjectId), Vec<&'a TabPt>>;
        fn on<'a>(d: &'a ProjectData, now: &HashMap<ObjectId, &LoopData>) -> On<'a> {
            let mut out: On = HashMap::new();
            for o in &d.ops {
                for t in (o.p.tab_pts.iter().flatten()).filter(|t| now.contains_key(&t.s)) {
                    out.entry((o.id, t.s)).or_default().push(t);
                }
            }
            out
        }
        let (was, is) = (on(&self.data, now), on(after, now));
        let listed = |d: &ProjectData, op| {
            (d.ops.iter().find(|o| o.id == op)).map(|o| o.p.tab_pts.is_some())
        };
        let same = |op, s| !changed.contains(&s) && was.get(&(op, s)) == is.get(&(op, s));
        let mut tabs: Vec<PartTabPt> = (own.tabs.iter())
            .filter(|t| now.contains_key(&t.s))
            .filter(|t| match (listed(&self.data, t.op), listed(after, t.op)) {
                // an operation without a list has none on the drawing either: they wait for it
                (_, None) => false,
                (Some(false), Some(false)) => true,
                _ => same(t.op, t.s),
            })
            .copied()
            .collect();
        let mut new = Selection::new();
        for o in &after.ops {
            for t in o.p.tab_pts.iter().flatten() {
                let Some(l) = now.get(&t.s).filter(|_| !same(o.id, t.s)) else {
                    continue;
                };
                if let Some((p, _)) = tab_place(l, o.id, t) {
                    let [x, y] = at.map_or(p, |at| to_local(at, p));
                    tabs.push(PartTabPt {
                        op: o.id,
                        s: t.s,
                        x,
                        y,
                    });
                    new.insert(t.s);
                }
            }
        }
        changed.extend(new);
        tabs
    }

    /// Takes away the groups that the tool left empty, and those around them that held nothing else. Returns their names.
    fn drop_empty(&self, before: &ProjectData, out: &mut ProjectData) -> Vec<String> {
        let empty = |p: &PartDef| p.loops.is_empty() && p.children.is_empty();
        let mut gone = vec![];
        for id in &self.from {
            let path = self.places.get(id).map_or(&[][..], |p| &p.path);
            for (inst, part) in path.iter().rev() {
                let is = |d: &ProjectData| d.parts.iter().any(|p| p.id == *part && empty(p));
                if !is(out) || is(before) {
                    break;
                }
                out.instances.retain(|i| i.id != *inst);
                for p in &mut out.parts {
                    p.children.retain(|c| c.id != *inst);
                }
                let name = out.parts.iter().find(|p| p.id == *part);
                gone.extend(name.map(|p| p.name.clone()));
                out.parts.retain(|p| p.id != *part);
            }
        }
        if !gone.is_empty() {
            super::cleanup_orphans(out);
            crate::arrays::prune(out);
        }
        gone
    }
}

impl Lowered {
    /// The selection that stands for the shapes `ids` when `sel` was selected: a group of `sel` for the shapes in it, else the shape.
    pub fn selection(&self, lifted: &Lifted, ids: &Selection, sel: &Selection) -> Selection {
        let group = |id: &ObjectId| {
            let place = lifted.places.get(self.homes.get(id)?)?;
            let mut around = place.path.iter().map(|(inst, _)| *inst);
            around.find(|i| sel.contains(i))
        };
        ids.iter().map(|id| group(id).unwrap_or(*id)).collect()
    }
}

/// Whether `a` and `b` are the same outline, start and all, whatever else they say.
fn same_outline(a: &LoopData, b: &LoopData) -> bool {
    a.pts == b.pts && {
        let bare = |l: &LoopData| LoopData {
            id: ObjectId::NONE,
            ops: vec![],
            lay: None,
            name: String::new(),
            grp: None,
            hide: false,
            lock: false,
            ..l.clone()
        };
        bare(a) == bare(b)
    }
}

/// How near a point of a result lies to the outline it was made from, mm.
const NEAR: f64 = 0.003;

fn points_mm(l: &LoopData) -> impl Iterator<Item = [f64; 2]> + '_ {
    (l.pts.as_chunks::<2>().0.iter()).map(|p| p.map(|v| v as f64 / shapes::S))
}

/// Those of `among` that `made` runs along: a point of `made` lies on their outline.
fn along(made: &LoopData, among: &[&LoopData]) -> Vec<ObjectId> {
    let Some(b) = shapes::bbox(made) else {
        return vec![];
    };
    let along = |l: &&&LoopData| {
        let apart = shapes::bbox(l).is_none_or(|a| {
            a[0] > b[2] + NEAR || b[0] > a[2] + NEAR || a[1] > b[3] + NEAR || b[1] > a[3] + NEAR
        });
        !apart && points_mm(made).any(|p| shapes::dist_to_loop(l, p) <= NEAR)
    };
    among.iter().filter(along).map(|l| l.id).collect()
}

/// The shapes of `among` that `made` was made from: those it runs along, or all when it runs along none.
pub(crate) fn made_from(made: &LoopData, among: &[&LoopData]) -> Vec<ObjectId> {
    let found = match among.len() {
        0 | 1 => vec![],
        _ => along(made, among),
    };
    match found.is_empty() {
        true => among.iter().map(|l| l.id).collect(),
        false => found,
    }
}

/// The whole drawing for a tool that works on everything when nothing is selected: the loose shapes and those of every group that is
/// in one place only. Also how many shapes of groups with linked copies or in a live array are left out.
pub(crate) fn everything(d: &ProjectData) -> (Selection, usize) {
    let counts = crate::nesting::placed_counts(d, |_| true);
    let tops = d.instances.iter().filter(|i| repeats(d, i.arr));
    let arrayed = crate::nesting::reachable_from(d, tops.map(|i| i.part));
    let outside = crate::nesting::elsewhere(d);
    let alone = |id| !arrayed.contains(&id) && !outside.contains(&id);
    let mut sel: Selection = d.loops.iter().map(|l| l.id).collect();
    let mut left = 0;
    for p in &d.parts {
        match counts.get(&p.id) {
            Some(1) if alone(p.id) => sel.extend(p.loops.iter().map(|l| l.id)),
            Some(n) if *n > 0 => left += p.loops.len(),
            _ => {}
        }
    }
    (sel, left)
}

/// The shapes `ids` where they are on the stock, those of groups at the first place of the group.
pub fn placed_shapes(d: &ProjectData, ids: &HashSet<ObjectId>) -> Vec<LoopData> {
    let mine = |l: &&LoopData| ids.contains(&l.id);
    let mut out: Vec<LoopData> = d.loops.iter().filter(mine).cloned().collect();
    if out.len() == ids.len() || d.parts.is_empty() {
        return out;
    }
    let holds = |p: &&PartDef| p.loops.iter().any(|l| ids.contains(&l.id));
    let parts: Vec<&PartDef> = d.parts.iter().filter(holds).collect();
    let places = regroup::first_places(d, &parts.iter().map(|p| p.id).collect());
    for p in parts {
        let Some(at) = places.get(&p.id) else {
            continue;
        };
        out.extend(p.loops.iter().filter(mine).map(|l| match at_origin(at) {
            true => l.clone(),
            false => shape_world(at, l),
        }));
    }
    out
}

/// Runs `tool` on `d` with the shapes that `sel` holds, those of groups lifted, and puts the result back into the groups. `tool` gets
/// the selection to work on and returns the shapes to select and what the new ones were made from. An error leaves `d` as it was.
pub(crate) fn through(
    d: &mut ProjectData,
    sel: &Selection,
    tool: impl FnOnce(&mut ProjectData, &Selection) -> Result<(Selection, Made), &'static str>,
    select: &Selection,
) -> Result<(Selection, Vec<String>), &'static str> {
    if !needs(d, sel) {
        return tool(d, sel).map(|(ids, _)| (ids, vec![]));
    }
    let lifted = lift(d, sel)?;
    let mut after = lifted.data.clone();
    let (ids, made) = tool(&mut after, &lifted.selection)?;
    let low = lifted.lower(d, after, &made)?;
    let ids = low.selection(&lifted, &ids, select);
    *d = low.data;
    Ok((ids, low.gone))
}

/// What a document keeps of its present edit, so that looking whether a tool can run, or what Trim would do under the pointer, does not
/// go through every group again on every frame: the last two [`lift`]s (the selection's and that of the shape under the pointer), and
/// the shapes of the groups where they are.
#[derive(Default)]
pub struct Memo {
    lifts: Mutex<Vec<(u64, Selection, Answer)>>,
    laid_out: Mutex<Option<(u64, Selection, Answer)>>,
    view: Mutex<Option<(u64, Arc<Vec<LoopData>>)>>,
}

type Answer = Result<Arc<Lifted>, &'static str>;

impl Memo {
    /// [`lift`] of `d`, whose edit version is `version`.
    pub(crate) fn lift(&self, d: &ProjectData, version: u64, sel: &Selection) -> Answer {
        let Ok(mut last) = self.lifts.lock() else {
            return lift(d, sel).map(Arc::new);
        };
        last.retain(|(v, ..)| *v == version);
        if let Some((_, _, made)) = last.iter().find(|(_, s, _)| s == sel) {
            return made.clone();
        }
        let made = lift(d, sel).map(Arc::new);
        last.truncate(1);
        last.insert(0, (version, sel.clone(), made.clone()));
        made
    }

    /// The answer of [`Memo::lift`] for a question that does not depend on the cutting order: while there is no lift yet, one without
    /// that order, which is most of the work.
    pub(crate) fn laid_out(&self, d: &ProjectData, version: u64, sel: &Selection) -> Answer {
        let same = |(v, s, _): &&(u64, Selection, Answer)| *v == version && s == sel;
        if let Some((_, _, made)) =
            (self.lifts.lock().ok()).and_then(|l| l.iter().find(same).cloned())
        {
            return made;
        }
        let Ok(mut last) = self.laid_out.lock() else {
            return laid_out(d, sel).map(Arc::new);
        };
        if let Some((_, _, made)) = last.as_ref().filter(same) {
            return made.clone();
        }
        let made = laid_out(d, sel).map(Arc::new);
        *last = Some((version, sel.clone(), made.clone()));
        made
    }

    /// What `make` gives for the edit version `version`.
    pub(crate) fn view(
        &self,
        version: u64,
        make: impl FnOnce() -> Vec<LoopData>,
    ) -> Arc<Vec<LoopData>> {
        let Ok(mut last) = self.view.lock() else {
            return Arc::new(make());
        };
        if let Some((_, view)) = last.as_ref().filter(|(v, _)| *v == version) {
            return view.clone();
        }
        let view = Arc::new(make());
        *last = Some((version, view.clone()));
        view
    }
}
