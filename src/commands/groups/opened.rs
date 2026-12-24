//! The groups of a file that is opened (`persistence::compat::groups`): many at once. The project is read once and written once, and
//! each group is made in a project of its own that holds only its shapes, so the work grows with the file and not with its square.
use super::sound;
use super::structure::{gather, name, New};
use crate::cut_order::{self, Was};
use crate::ids::{Fresh, ObjectId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::parts::regroup::{self, Scope};
use crate::parts::same::{same_cut, Differs};
use crate::parts::SEARCH_WORK;
use crate::selection::{Selection, Units};
use crate::shapes::linked;
use crate::why::groups as reasons;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Makes a group of each of `all`, shapes of a file that belong together, as [`super::group`] does; those of one place follow each
/// other. One that cannot be in one group stays loose, and so does one whose shapes went into another with a text they share. So do
/// all of them when the project would then cut another shape, or could not be cut: they are looked at once, together. Returns how many
/// stayed loose.
pub(crate) fn group_opened(d: &mut ProjectData, all: &[(Scope, Selection)]) -> usize {
    let mut w = d.clone();
    let at: HashMap<ObjectId, usize> = (w.parts.iter().enumerate())
        .map(|(k, p)| (p.id, k))
        .collect();
    let mut making = Making::new(&w, all);
    let mut loose = 0;
    for of in all.chunk_by(|a, b| a.0 == b.0) {
        let Some(id) = of[0].0 else {
            loose += making.place(&mut w, None, of);
            continue;
        };
        let Some(&k) = at.get(&id) else {
            loose += of.len();
            continue;
        };
        let mut one = making.holding(std::mem::take(&mut w.parts[k]));
        one.sid = w.sid;
        loose += making.place(&mut one, Some(id), of);
        w.sid = one.sid;
        w.parts[k] = one.parts.swap_remove(0);
    }
    w.parts.append(&mut making.made);
    crate::arrays::prune(&mut w);
    cut_order::keep(d, &mut w, &Was::new(), None);
    let cut = sound(d, &w).is_ok() && !matches!(same_cut(d, &w), Err(Differs::Shape));
    if !cut {
        return all.len();
    }
    *d = w;
    loose
}

/// What making the groups needs of the whole project, read once, and what was made.
struct Making {
    ids: Fresh,
    /// The names there are, and the number of the last one given.
    names: HashSet<String>,
    named: usize,
    /// The project without shapes, but with everything else that says how they are cut.
    empty: ProjectData,
    /// Where each Part is on the stock.
    places: HashMap<ObjectId, PartInstance>,
    work: u64,
    /// The definitions of the new groups.
    made: Vec<PartDef>,
}

/// The shapes of one place by what is asked of them, so that no group goes through all of them.
struct Place {
    scope: Scope,
    loops: Vec<LoopData>,
    at: HashMap<ObjectId, usize>,
    texts: HashMap<i64, Vec<ShapeGroup>>,
    /// The numbers of the texts along each shape.
    along: HashMap<ObjectId, Vec<i64>>,
    /// The manual tabs on each shape with their place in the list: on the drawing that of the operation with this index, in a Part its own.
    tabs: HashMap<ObjectId, Vec<(usize, usize, TabPt)>>,
    own_tabs: HashMap<ObjectId, Vec<(usize, PartTabPt)>>,
}

impl Place {
    fn new(d: &ProjectData, scope: Scope) -> Self {
        let mut out = Self {
            scope,
            loops: regroup::loops(d, scope).to_vec(),
            at: HashMap::new(),
            texts: HashMap::new(),
            along: HashMap::new(),
            tabs: HashMap::new(),
            own_tabs: HashMap::new(),
        };
        out.at = (out.loops.iter().enumerate())
            .map(|(k, l)| (l.id, k))
            .collect();
        for g in regroup::groups(d, scope) {
            if let Some(source) = path_source(g) {
                out.along.entry(source).or_default().push(g.id);
            }
            out.texts.entry(g.id).or_default().push(g.clone());
        }
        match scope {
            None => {
                for (k, o) in d.ops.iter().enumerate() {
                    for (n, t) in o.p.tab_pts.iter().flatten().enumerate() {
                        out.tabs.entry(t.s).or_default().push((k, n, *t));
                    }
                }
            }
            Some(_) => {
                for (n, t) in d.parts.iter().flat_map(|p| p.tabs.iter().enumerate()) {
                    out.own_tabs.entry(t.s).or_default().push((n, *t));
                }
            }
        }
        out
    }

    fn groups<'a>(&'a self, ids: &'a [i64]) -> impl Iterator<Item = &'a ShapeGroup> {
        ids.iter().filter_map(|id| self.texts.get(id)).flatten()
    }
}

/// The shape a text runs along.
fn path_source(g: &ShapeGroup) -> Option<ObjectId> {
    g.text.as_ref()?.path_src
}

fn sorted(mut ids: Vec<i64>) -> Vec<i64> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl Making {
    fn new(d: &ProjectData, all: &[(Scope, Selection)]) -> Self {
        let mut empty = linked::view(d, &[], &[]);
        empty.arrays.clone_from(&d.arrays);
        for o in &mut empty.ops {
            o.p.tab_pts.iter_mut().for_each(Vec::clear);
        }
        let parts: HashSet<ObjectId> = all.iter().filter_map(|(scope, _)| *scope).collect();
        let names = crate::objects::part_names(d).into_iter();
        Self {
            ids: Fresh::new(d),
            names: names.map(Into::into).collect(),
            named: 0,
            empty,
            places: regroup::first_places(d, &parts),
            work: SEARCH_WORK,
            made: vec![],
        }
    }

    fn name(&mut self) -> String {
        loop {
            self.named += 1;
            let name = name(self.named);
            if !self.names.contains(&name) {
                return name;
            }
        }
    }

    /// A project with only the Part `p`, where it is.
    fn holding(&self, p: PartDef) -> ProjectData {
        let mut d = self.empty.clone();
        d.instances = self.places.get(&p.id).cloned().into_iter().collect();
        d.parts = vec![p];
        d
    }

    /// The project with only the shapes `ids` of `from`, and the tabs and texts on them.
    fn only(&self, from: &Place, ids: &Selection) -> ProjectData {
        let mut at: Vec<usize> = (ids.iter())
            .filter_map(|id| from.at.get(id).copied())
            .collect();
        at.sort_unstable();
        let loops: Vec<LoopData> = at.iter().map(|&k| from.loops[k].clone()).collect();
        let used = sorted(loops.iter().filter_map(|l| l.grp).collect());
        let groups = from.groups(&used).cloned().collect();
        if let Some(id) = from.scope {
            let own = ids.iter().filter_map(|id| from.own_tabs.get(id));
            let mut tabs: Vec<(usize, PartTabPt)> = own.flatten().copied().collect();
            tabs.sort_by_key(|(n, _)| *n);
            return self.holding(PartDef {
                id,
                loops,
                groups,
                tabs: tabs.into_iter().map(|(_, t)| t).collect(),
                ..PartDef::default()
            });
        }
        let mut d = self.empty.clone();
        (d.loops, d.groups) = (loops, groups);
        let mut tabs: Vec<_> = (ids.iter())
            .filter_map(|id| from.tabs.get(id))
            .flatten()
            .collect();
        tabs.sort_by_key(|(op, n, _)| (*op, *n));
        for (op, _, t) in tabs {
            d.ops[*op].p.tab_pts.get_or_insert_default().push(*t);
        }
        d
    }

    /// Makes the groups `all` of the place `scope` of `w`, but for their definitions. Returns how many stay loose.
    fn place(&mut self, w: &mut ProjectData, scope: Scope, all: &[(Scope, Selection)]) -> usize {
        let from = Place::new(w, scope);
        let units = Units::new(&reasons::view(w, scope));
        let mut gone = Selection::new();
        let mut placed = vec![];
        let mut loose = 0;
        for (_, sel) in all {
            if (sel.iter()).any(|id| gone.contains(id) || !from.at.contains_key(id)) {
                loose += 1;
                continue;
            }
            let seed: Vec<ObjectId> = sel.iter().copied().collect();
            let sel: Selection = units.resolve(&seed).into_iter().collect();
            let mut own = self.only(&from, &sel);
            if reasons::units(&own, scope, &sel) < 2 {
                continue; // one text is one thing already
            }
            if reasons::apart(&with_paths(&own, &from, &sel), scope, &sel).is_some() {
                loose += 1;
                continue;
            }
            // the lock of a layer is one to unlock already
            let locked = reasons::own_lock(&own, scope, &sel);
            let new = New {
                name: self.name(),
                whole: true,
                part: self.ids.next(w),
                placed: self.ids.next(w),
            };
            let made = gather(&mut own, scope, &sel, [0.0; 2], new, &mut self.work);
            let inst = made.and_then(|(id, _)| regroup::placed(&own, id).cloned());
            let (Some(mut inst), Some(part)) = (inst, own.parts.pop()) else {
                loose += 1;
                continue;
            };
            inst.lock = locked;
            placed.push(inst);
            self.made.push(part);
            gone.extend(sel);
        }
        regroup::drop_shapes(w, scope, &gone);
        regroup::place_all(w, scope, placed);
        loose
    }
}

/// `own`, the project with only the shapes `sel` of `from`, with what else says whether they may be in one group: the texts along one of
/// them, and the shapes their texts run along.
fn with_paths<'a>(own: &'a ProjectData, from: &Place, sel: &Selection) -> Cow<'a, ProjectData> {
    let used = sorted(
        regroup::groups(own, from.scope)
            .iter()
            .map(|g| g.id)
            .collect(),
    );
    let texts = (sel.iter().filter_map(|id| from.along.get(id)).flatten()).copied();
    let mut texts = sorted(texts.collect());
    texts.retain(|id| used.binary_search(id).is_err());
    let sources: Selection = (from.groups(&used).filter_map(path_source))
        .filter(|id| !sel.contains(id))
        .collect();
    if texts.is_empty() && sources.is_empty() {
        return Cow::Borrowed(own);
    }
    let mut d = own.clone();
    let shapes = sources.iter().filter_map(|id| from.at.get(id));
    let shapes = shapes.map(|&k| from.loops[k].clone());
    let texts = from.groups(&texts).cloned();
    match from.scope {
        None => {
            d.loops.extend(shapes);
            d.groups.extend(texts);
        }
        Some(_) => {
            // it holds one Part
            if let Some(p) = d.parts.first_mut() {
                p.loops.extend(shapes);
                p.groups.extend(texts);
            }
        }
    }
    Cow::Owned(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::regroup::LOOKED_AT;
    use crate::shapes::{blank_project, new_rect};

    /// `parts` Parts of `groups` pairs of rectangles and one more, or a drawing of them.
    fn pairs(parts: usize, groups: usize) -> (ProjectData, Vec<(Scope, Selection)>) {
        let row = |y: f64| {
            let one = move |k: usize| {
                new_rect(
                    [k as f64 * 3.0, y],
                    [k as f64 * 3.0 + 2.0, y + 2.0],
                    0.0,
                    None,
                )
            };
            (0..2 * groups + 1).map(one).collect::<Vec<_>>()
        };
        let mut d = blank_project().data;
        if parts == 0 {
            d.loops = row(0.0);
        }
        for k in 0..parts {
            let id = ObjectId::from_wire(1_000_000 + 2 * k as u64);
            d.parts.push(PartDef {
                id,
                name: format!("Part {k}"),
                loops: row(k as f64 * 5.0),
                ..PartDef::default()
            });
            d.instances.push(PartInstance {
                id: ObjectId::from_wire(id.get() + 1),
                part: id,
                ..PartInstance::default()
            });
        }
        crate::ids::normalize(&mut d);
        let mut all = vec![];
        let places = (d.parts.iter()).map(|p| (Some(p.id), &p.loops));
        for (scope, loops) in [(None, &d.loops)].into_iter().chain(places) {
            let pair = |two: &[LoopData]| (scope, two.iter().map(|l| l.id).collect());
            all.extend(loops.chunks_exact(2).map(pair));
        }
        (d, all)
    }

    fn work(parts: usize, groups: usize) -> usize {
        let (mut d, all) = pairs(parts, groups);
        LOOKED_AT.set(0);
        assert_eq!(group_opened(&mut d, &all), 0);
        assert_eq!(d.parts.len(), parts + parts.max(1) * groups);
        LOOKED_AT.get()
    }

    /// Twice the groups are twice the work, in a drawing as over many Parts: no group goes through the shapes of the others.
    #[test]
    fn the_work_of_opening_groups_grows_with_the_file() {
        for (small, large) in [(work(0, 100), work(0, 200)), (work(60, 3), work(120, 3))] {
            assert!(small > 0);
            assert!(large <= 2 * small + 20, "{small} {large}");
        }
        // a few looks at each shape
        let per_shape = work(0, 200) / 401;
        assert!(per_shape < 40, "{per_shape}");
    }
}
