//! Groups inside groups: a group's definition (`PartDef`) can place other definitions (`PartDef::children`), so the definitions
//! form a graph. This module owns that graph:
//! - [`compose`]: one placement inside another. Placements are composed exactly (f64) from the outermost group in, and a shape's
//!   points are rounded to the 1/1000 mm grid once, by the composed placement. Cutting, drawing, picking and breaking up a group all
//!   place shapes this way ([`Defs::levels`], then `parts::shape_world`), so they agree to the last digit.
//! - [`check`]: whether the graph can be expanded: every reference exists, nothing contains itself, and depth and size stay below
//!   the limits. Depth alone does not bound the work: 64 levels that each place the next one twice are 2^64 shapes. A file that
//!   fails is refused on load, an edit that would fail is refused by the document, and generation refuses what got past both.
//! - [`repair`]: takes out references that go nowhere or back into their own group (a damaged or hand-edited file).
//!
//! Everything here ends on any data, also before repair: a graph that contains itself or passes a limit is expanded without its
//! children, never followed.
use crate::i18n::{n_, tr_dyn};
use crate::ids::ObjectId;
use crate::model::{GridArray, PartDef, PartInstance, ProjectData};
use crate::parts::{canonical_rot, to_world};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Most groups inside each other, the outermost included.
pub const MAX_GROUP_DEPTH: usize = 64;
/// Most groups a project with nested groups may place, counted as drawn: each nested group once per place it appears, live-array
/// copies included.
pub const MAX_PLACED_GROUPS: u64 = 200_000;
/// Most shapes those groups may place.
pub const MAX_PLACED_SHAPES: u64 = 500_000;
/// Most points those shapes may have together.
pub const MAX_PLACED_POINTS: u64 = 25_000_000;
/// Most manual tabs those groups may place.
pub const MAX_PLACED_TABS: u64 = 500_000;
/// Farthest (mm) a nested group may be placed from its parent's origin. Beyond it the sums could leave the 1/1000 mm grid.
pub const MAX_OFFSET_MM: f64 = 1e9;

/// Why a project's nested groups cannot be expanded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NestError {
    /// A group places one that is not there.
    Missing,
    /// A group contains itself, directly or through others.
    Cycle,
    /// More than [`MAX_GROUP_DEPTH`] groups inside each other.
    TooDeep,
    /// More groups, shapes, points or tabs than the limits allow.
    TooMany,
    /// A nested group placed farther than [`MAX_OFFSET_MM`], or at no number.
    OutOfRange,
}

impl std::fmt::Display for NestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Missing => n_("A group holds a group that does not exist."),
            Self::Cycle => n_("A group cannot contain itself."),
            Self::TooDeep => n_("Groups are nested too deeply: at most 64 levels."),
            Self::TooMany => {
                n_("The groups inside groups place more shapes than PatioCNC can handle.")
            }
            Self::OutOfRange => n_("A group inside a group is placed too far away."),
        };
        f.write_str(&tr_dyn(text))
    }
}

impl std::error::Error for NestError {}

/// Whether any group holds another.
pub fn is_nested(d: &ProjectData) -> bool {
    any_children(&d.parts)
}

fn any_children(parts: &[PartDef]) -> bool {
    parts.iter().any(|p| !p.children.is_empty())
}

/// `child`, placed in the coordinates of a group that `parent` places, as one placement on the stock. It keeps its own id and what
/// it places; it is skipped, hidden or locked when either is, and never an original of a live array.
pub fn compose(parent: &PartInstance, child: &PartInstance) -> PartInstance {
    let [x, y] = to_world(parent, [child.x, child.y]);
    PartInstance {
        x,
        y,
        rot_deg: canonical_rot(if parent.mirror {
            parent.rot_deg - child.rot_deg
        } else {
            parent.rot_deg + child.rot_deg
        }),
        mirror: parent.mirror != child.mirror,
        arr: None,
        hide: parent.hide || child.hide,
        skip: parent.skip || child.skip,
        lock: parent.lock || child.lock,
        ..child.clone()
    }
}

/// The definitions of a project by id, to expand its instances with. Build it once for a pass over many instances.
pub struct Defs<'a> {
    by_id: HashMap<ObjectId, &'a PartDef>,
    /// Children are followed only when that surely ends and stays within the limits.
    descend: bool,
}

/// One definition as an instance places it: the instance's own, or that of a group nested in it.
pub struct Level<'a, 'i> {
    /// Its placement on the stock. The id is that of the instance that places it: the top one's, or the nested one's.
    pub place: Cow<'i, PartInstance>,
    pub part: &'a PartDef,
    /// Stands for the instances it is reached through, so the same nested group in two places has two. For a top-level instance it
    /// is that instance's id.
    pub key: u64,
    /// The level it is nested in, as an index into the list [`Defs::levels`] returned; none for the top one.
    pub parent: Option<usize>,
}

impl<'a> Defs<'a> {
    pub fn new(d: &'a ProjectData) -> Self {
        let mut by_id = HashMap::with_capacity(d.parts.len());
        for p in &d.parts {
            by_id.entry(p.id).or_insert(p);
        }
        let descend = is_nested(d) && measure(&d.parts, &d.instances, &d.arrays).is_ok();
        Self { by_id, descend }
    }

    pub fn get(&self, id: ObjectId) -> Option<&'a PartDef> {
        self.by_id.get(&id).copied()
    }

    /// The definitions `top` places: its own, then those nested in it, each group before the ones inside it. Empty when its
    /// definition is not there.
    pub fn levels<'i>(&self, top: &'i PartInstance) -> Vec<Level<'a, 'i>> {
        let Some(part) = self.get(top.part) else {
            return vec![];
        };
        let first = Level {
            place: Cow::Borrowed(top),
            part,
            key: top.id.get(),
            parent: None,
        };
        if !self.descend || part.children.is_empty() {
            return vec![first];
        }
        let mut out = Vec::new();
        let mut todo = vec![first];
        while let Some(level) = todo.pop() {
            for child in level.part.children.iter().rev() {
                let Some(part) = self.get(child.part) else {
                    continue;
                };
                todo.push(Level {
                    place: Cow::Owned(compose(&level.place, child)),
                    part,
                    key: crate::expand::expanded_id(level.key, 0, 0, 0, child.id.get()).get(),
                    parent: Some(out.len()),
                });
            }
            out.push(level);
        }
        out
    }
}

/// Each definition's index by its id (the first, when two share one).
fn index(parts: &[PartDef]) -> HashMap<ObjectId, usize> {
    let mut out = HashMap::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        out.entry(p.id).or_insert(i);
    }
    out
}

/// The definitions (as indices), each before every one it holds; `None` when one contains itself.
fn outer_first(parts: &[PartDef], index: &HashMap<ObjectId, usize>) -> Option<Vec<usize>> {
    let children = |i: usize| {
        parts[i]
            .children
            .iter()
            .filter_map(|c| index.get(&c.part).copied())
    };
    let mut held = vec![0usize; parts.len()];
    for i in 0..parts.len() {
        for c in children(i) {
            held[c] += 1;
        }
    }
    let mut out: Vec<usize> = (0..parts.len()).filter(|&i| held[i] == 0).collect();
    let mut at = 0;
    while at < out.len() {
        for c in children(out[at]) {
            held[c] -= 1;
            if held[c] == 0 {
                out.push(c);
            }
        }
        at += 1;
    }
    (out.len() == parts.len()).then_some(out)
}

/// How much something places, counted as drawn (see [`MAX_PLACED_GROUPS`]).
#[derive(Clone, Copy, Default)]
pub(crate) struct Size {
    depth: usize,
    groups: u64,
    pub shapes: u64,
    pub points: u64,
    pub tabs: u64,
    /// The points gone over to measure every tab once.
    pub work: u64,
}

impl Size {
    fn of(p: &PartDef) -> Self {
        let loops = &p.loops;
        let mut work = 0u64;
        if !p.tabs.is_empty() {
            let points: HashMap<ObjectId, u64> = (loops.iter())
                .map(|l| (l.id, l.pts.len() as u64 / 2))
                .collect();
            for t in &p.tabs {
                work = work.saturating_add(points.get(&t.s).copied().unwrap_or(0));
            }
        }
        Size {
            work,
            shapes: loops.len() as u64,
            points: loops.iter().map(|l| l.pts.len() as u64 / 2).sum(),
            tabs: p.tabs.len() as u64,
            ..Size::default()
        }
    }

    fn add(&mut self, o: Size, times: u64) {
        self.groups = self.groups.saturating_add(o.groups.saturating_mul(times));
        self.shapes = self.shapes.saturating_add(o.shapes.saturating_mul(times));
        self.points = self.points.saturating_add(o.points.saturating_mul(times));
        self.tabs = self.tabs.saturating_add(o.tabs.saturating_mul(times));
        self.work = self.work.saturating_add(o.work.saturating_mul(times));
    }
}

/// The rules of [`check`] that decide whether expanding ends and how much it makes.
fn measure(
    parts: &[PartDef],
    instances: &[PartInstance],
    arrays: &[GridArray],
) -> Result<(), NestError> {
    let total = size(parts, instances, arrays)?;
    if total.groups > MAX_PLACED_GROUPS
        || total.shapes > MAX_PLACED_SHAPES
        || total.points > MAX_PLACED_POINTS
        || total.tabs > MAX_PLACED_TABS
    {
        return Err(NestError::TooMany);
    }
    Ok(())
}

/// What the instances place, live-array copies included. References to nothing count nothing.
pub(crate) fn size(
    parts: &[PartDef],
    instances: &[PartInstance],
    arrays: &[GridArray],
) -> Result<Size, NestError> {
    let index = index(parts);
    let order = outer_first(parts, &index).ok_or(NestError::Cycle)?;
    let mut sizes = vec![Size::default(); parts.len()];
    for &i in order.iter().rev() {
        let p = &parts[i];
        let mut size = Size {
            depth: 1,
            groups: 1,
            ..Size::of(p)
        };
        for c in &p.children {
            let near = |v: f64| v.is_finite() && v.abs() <= MAX_OFFSET_MM;
            if !(near(c.x) && near(c.y) && c.rot_deg.is_finite()) {
                return Err(NestError::OutOfRange);
            }
            if let Some(&k) = index.get(&c.part) {
                size.depth = size.depth.max(sizes[k].depth + 1);
                size.add(sizes[k], 1);
            }
        }
        if size.depth > MAX_GROUP_DEPTH {
            return Err(NestError::TooDeep);
        }
        sizes[i] = size;
    }
    let cells: HashMap<i64, u64> = arrays
        .iter()
        .map(|g| (g.id, g.cell_count() as u64))
        .collect();
    let mut total = Size::default();
    for i in instances {
        if let Some(&k) = index.get(&i.part) {
            let times = i.arr.and_then(|a| cells.get(&a).copied()).unwrap_or(1);
            total.add(sizes[k], times.max(1));
        }
    }
    Ok(total)
}

/// Whether the project's nested groups can be expanded (see the module notes). A project without nested groups always passes: it
/// has no limits but the ones it always had. Commands that nest, copy or array groups ask this of the result; the document refuses
/// a batch that fails it.
pub fn check(d: &ProjectData) -> Result<(), NestError> {
    check_parts(&d.parts, &d.instances, &d.arrays)
}

/// [`check`] on the lists it reads.
pub(crate) fn check_parts(
    parts: &[PartDef],
    instances: &[PartInstance],
    arrays: &[GridArray],
) -> Result<(), NestError> {
    if !any_children(parts) {
        return Ok(());
    }
    let index = index(parts);
    if (parts.iter().flat_map(|p| &p.children)).any(|c| !index.contains_key(&c.part)) {
        return Err(NestError::Missing);
    }
    measure(parts, instances, arrays)
}

/// Whether the definition `inner` is `outer` or is held by it at any depth: then `outer` cannot be put into `inner`.
pub fn holds(d: &ProjectData, outer: ObjectId, inner: ObjectId) -> bool {
    reachable(&d.parts, [outer]).contains(&inner)
}

/// The definitions `from` and everything they hold.
pub fn reachable_from(
    d: &ProjectData,
    from: impl IntoIterator<Item = ObjectId>,
) -> HashSet<ObjectId> {
    reachable(&d.parts, from)
}

#[cfg(test)]
thread_local! {
    /// How many definitions the calls of [`reachable`] went through, for tests that bound it.
    pub(crate) static REACHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// [`reachable_from`] on the definitions alone.
pub(crate) fn reachable(
    parts: &[PartDef],
    from: impl IntoIterator<Item = ObjectId>,
) -> HashSet<ObjectId> {
    let mut todo: Vec<ObjectId> = from.into_iter().collect();
    #[cfg(test)]
    REACHED.set(REACHED.get() + todo.len() + parts.len());
    if !any_children(parts) {
        return todo.into_iter().collect();
    }
    let index = index(parts);
    let mut out = HashSet::new();
    while let Some(id) = todo.pop() {
        if out.insert(id) {
            if let Some(&i) = index.get(&id) {
                todo.extend(parts[i].children.iter().map(|c| c.part));
            }
        }
    }
    out
}

/// The definitions of the group editor's drawing that are also placed outside the opened group.
pub(crate) fn outside(d: &ProjectData) -> impl Iterator<Item = ObjectId> + '_ {
    d.opened.iter().flat_map(|o| o.outside.iter().copied())
}

/// The definitions in which something shows: a shape that is not hidden, itself or by its layer, also in a group in it.
pub fn shown(d: &ProjectData) -> HashSet<ObjectId> {
    shown_where(d, |_| true)
}

/// Visible placements of at least one shape accepted by the caller.
pub(crate) fn shown_where(
    d: &ProjectData,
    accepts: impl Fn(&crate::model::LoopData) -> bool,
) -> HashSet<ObjectId> {
    let order = outer_first(&d.parts, &index(&d.parts)).unwrap_or_default();
    let mut out = HashSet::new();
    for i in order.into_iter().rev() {
        let p = &d.parts[i];
        if p.loops.iter().any(|l| !d.shape_hidden(l) && accepts(l))
            || (p.children.iter()).any(|c| !c.hide && out.contains(&c.part))
        {
            out.insert(p.id);
        }
    }
    out
}

/// The definitions the drawing uses: placed by an instance, or held by one that is. In the group editor also those with copies
/// outside the opened group, which an edit there reaches.
pub fn used(d: &ProjectData) -> HashSet<ObjectId> {
    reachable_from(d, d.instances.iter().map(|i| i.part).chain(outside(d)))
}

/// In the drawing of the group editor: the definitions that are also placed outside the opened group, with all they hold now.
pub fn elsewhere(d: &ProjectData) -> HashSet<ObjectId> {
    reachable_from(d, outside(d))
}

/// For each definition, `own` of it joined with that of everything it holds.
pub(crate) fn gathered<T: Clone>(
    d: &ProjectData,
    own: impl Fn(&PartDef) -> T,
    join: impl Fn(&mut T, &T),
) -> HashMap<ObjectId, T> {
    let mut out: HashMap<ObjectId, T> = d.parts.iter().map(|p| (p.id, own(p))).collect();
    if is_nested(d) {
        let order = outer_first(&d.parts, &index(&d.parts)).unwrap_or_default();
        for i in order.into_iter().rev() {
            let p = &d.parts[i];
            for c in &p.children {
                if let Some(inner) = out.get(&c.part).cloned() {
                    if let Some(all) = out.get_mut(&p.id) {
                        join(all, &inner);
                    }
                }
            }
        }
    }
    out
}

/// How many times each definition is placed in the drawing, nested places included and live-array copies not, following only the
/// instances `keep` accepts.
pub fn placed_counts(
    d: &ProjectData,
    keep: impl Fn(&PartInstance) -> bool,
) -> HashMap<ObjectId, usize> {
    placed_counts_from(d, &d.instances, keep)
}

/// [`placed_counts`] of what the instances `tops` of the drawing place.
pub(crate) fn placed_counts_from<'a>(
    d: &ProjectData,
    tops: impl IntoIterator<Item = &'a PartInstance>,
    keep: impl Fn(&PartInstance) -> bool,
) -> HashMap<ObjectId, usize> {
    let mut out: HashMap<ObjectId, usize> = HashMap::new();
    for i in tops.into_iter().filter(|i| keep(i)) {
        *out.entry(i.part).or_default() += 1;
    }
    if is_nested(d) {
        for i in outer_first(&d.parts, &index(&d.parts)).unwrap_or_default() {
            let p = &d.parts[i];
            let Some(&n) = out.get(&p.id) else { continue };
            for c in p.children.iter().filter(|c| keep(c)) {
                let e = out.entry(c.part).or_default();
                *e = e.saturating_add(n);
            }
        }
    }
    out
}

/// Takes out the nested groups that place nothing or lead back into the group they are in, and returns how many. Of the references
/// that make a circle the one that closes it goes, walking from the drawing's instances in order, so every definition the drawing
/// reached is still reached.
pub fn repair(d: &mut ProjectData) -> usize {
    if !is_nested(d) {
        return 0;
    }
    let index = index(&d.parts);
    let mut cut = 0;
    for p in &mut d.parts {
        let n = p.children.len();
        p.children.retain(|c| index.contains_key(&c.part));
        cut += n - p.children.len();
        // only a top-level instance is an original of a live array
        p.children.iter_mut().for_each(|c| c.arr = None);
    }
    if outer_first(&d.parts, &index).is_some() {
        return cut;
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        No,
        Open,
        Done,
    }
    let mut seen = vec![Seen::No; d.parts.len()];
    let mut closing: HashSet<(usize, usize)> = HashSet::new();
    let held: HashSet<ObjectId> = d
        .parts
        .iter()
        .flat_map(|p| p.children.iter().map(|c| c.part))
        .collect();
    let roots: Vec<usize> = d
        .instances
        .iter()
        .filter_map(|i| index.get(&i.part).copied())
        .chain((0..d.parts.len()).filter(|&i| !held.contains(&d.parts[i].id)))
        .chain(0..d.parts.len())
        .collect();
    for root in roots {
        if seen[root] != Seen::No {
            continue;
        }
        seen[root] = Seen::Open;
        let mut path = vec![(root, 0)];
        while let Some((i, next)) = path.last_mut() {
            let (i, k) = (*i, *next);
            let Some(child) = d.parts[i].children.get(k) else {
                seen[i] = Seen::Done;
                path.pop();
                continue;
            };
            *next += 1;
            let Some(&c) = index.get(&child.part) else {
                continue;
            };
            match seen[c] {
                Seen::Open => {
                    closing.insert((i, k));
                }
                Seen::No => {
                    seen[c] = Seen::Open;
                    path.push((c, 0));
                }
                Seen::Done => {}
            }
        }
    }
    for (i, p) in d.parts.iter_mut().enumerate() {
        let mut k = 0;
        p.children.retain(|_| {
            k += 1;
            !closing.contains(&(i, k - 1))
        });
    }
    cut + closing.len()
}

/// After [`repair`] took references out of a loaded file: places every group that nothing places, so its shapes are not dropped
/// with it. Such a group stands in the middle of the stock and is not cut (`skip`), since nobody asked for it to be.
/// Returns their names. The new instances have no id yet: `ids::normalize` gives them one.
pub fn place_lost(d: &mut ProjectData) -> Vec<String> {
    let used = used(d);
    let index = index(&d.parts);
    let order = outer_first(&d.parts, &index).unwrap_or_default();
    // whether a definition, or one it holds, has shapes; and whether another holds it
    let mut full: Vec<bool> = d.parts.iter().map(|p| !p.loops.is_empty()).collect();
    let mut held = vec![false; d.parts.len()];
    for &i in order.iter().rev() {
        for c in &d.parts[i].children {
            if let Some(&k) = index.get(&c.part) {
                full[i] |= full[k];
                held[k] = true;
            }
        }
    }
    let mid = |v: f64| Some((v / 2.0 * 1000.0).round() / 1000.0).filter(|m| m.is_finite());
    let (x, y) = (mid(d.stock.w).unwrap_or(0.0), mid(d.stock.h).unwrap_or(0.0));
    let mut names = Vec::new();
    for (i, p) in d.parts.iter().enumerate() {
        if full[i] && !held[i] && !used.contains(&p.id) {
            names.push(p.name.clone());
            d.instances.push(PartInstance {
                part: p.id,
                x,
                y,
                skip: true,
                ..PartInstance::default()
            });
        }
    }
    names
}

/// Removes definition `id` with every instance of it, nested ones included, and the groups that are left with nothing in them.
pub fn remove_definition(d: &mut ProjectData, id: ObjectId) {
    let mut gone = vec![id];
    while let Some(id) = gone.pop() {
        d.instances.retain(|i| i.part != id);
        d.parts.retain(|p| p.id != id);
        for p in &mut d.parts {
            let n = p.children.len();
            p.children.retain(|c| c.part != id);
            if p.children.len() < n && p.children.is_empty() && p.loops.is_empty() {
                gone.push(p.id);
            }
        }
    }
    crate::parts::cleanup_orphans(d);
}

#[cfg(test)]
mod tests;
