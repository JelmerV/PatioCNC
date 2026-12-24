//! compat(L-PROJ-05): see docs/legacy.md. The groups of older versions, read as Parts.
//!
//! - A bare import group (a `ShapeGroup` that holds no text, linked feature or generated record) goes; its shapes stay as they are,
//!   locked when it was.
//! - A user group (`LoopData::ug`) becomes a Part with one instance, or a group inside its Part when it was in one. Its shapes keep
//!   their ids, layers, operations, names, eyes and locks, and their place in the cutting order (`cut_order`).
//!
//! The program must stay the same to the last digit, and nothing may be lost. So the shapes as they are cut are compared before and
//! after, and a group that would change them is left as it was, mark included, and named in the load report. So is one that would
//! take apart what belongs together (see [`blocked`]). The next version of this rule, or of what a Part can hold, finds it again.
use crate::cut_order;
use crate::expand;
use crate::i18n::tr_f;
use crate::ids::{Fresh, ObjectId, OperationId};
use crate::model::{Generated, LoopData, PartDef, PartInstance, ProjectData, ShapeGroup};
use crate::nesting;
use crate::opkind::OpKind;
use crate::parts::{self, Gather};
use crate::selection::Selection;
use crate::shapes::{
    self,
    linked::{self, Feature},
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Farthest a point may be (1/1000 mm) for a group to be moved: beyond it a coordinate in mm is no longer exact.
const FAR: u64 = 1_000_000_000_000;
/// Most shapes and points Parts and live arrays may add to the drawing for the comparison. A file past it is opened as it is.
const MAX_COMPARED_SHAPES: u64 = 200_000;
const MAX_COMPARED_POINTS: u64 = 5_000_000;
/// Measuring a tab goes over all points of its shape. Most points that may be gone over to measure every tab once: of one group,
/// which stays as it is beyond it, and of the project, which is then opened as it is.
const MAX_GROUP_WORK: u64 = 10_000_000;
const MAX_WORK: u64 = 50_000_000;
/// How often the groups that failed the comparison are left out and the rest is tried again.
const ROUNDS: usize = 16;

/// Applies the rule and returns the names of the user groups that were left as they were, as the object list has them.
pub(crate) fn old_groups(d: &mut ProjectData) -> Vec<String> {
    drop_import_groups(&mut d.groups, &mut d.loops);
    for p in &mut d.parts {
        drop_import_groups(&mut p.groups, &mut p.loops);
        // a group of everything in the Part is the Part
        let first = p.loops.first().and_then(|l| l.ug);
        if first.is_some() && p.children.is_empty() && p.loops.iter().all(|l| l.ug == first) {
            p.loops.iter_mut().for_each(|l| l.ug = None);
        }
    }
    let olds = find(d);
    if olds.is_empty() {
        return vec![];
    }
    let mut stay = blocked(d, &olds);
    if stay.len() < olds.len() {
        match convert(d, &olds, &mut stay, parts::SEARCH_WORK) {
            Some(new) => *d = new,
            None => return olds.into_iter().map(|o| o.name).collect(),
        }
    }
    // named as the object list shows them now: it numbers the groups that are left
    find(d).into_iter().map(|o| o.name).collect()
}

fn drop_import_groups(groups: &mut Vec<ShapeGroup>, loops: &mut [LoopData]) {
    let bare = |g: &ShapeGroup| g.text.is_none() && g.linked.is_none() && g.generated.is_none();
    if !groups.iter().any(bare) {
        return;
    }
    let kept: HashSet<i64> = (groups.iter().filter(|g| !bare(g))).map(|g| g.id).collect();
    let mut locked: HashMap<i64, bool> = HashMap::new();
    for g in groups.iter().filter(|g| bare(g)) {
        *locked.entry(g.id).or_default() |= g.locked;
    }
    groups.retain(|g| !bare(g));
    for l in loops {
        if let Some((&g, &lock)) = l.grp.and_then(|g| locked.get_key_value(&g)) {
            l.lock |= lock;
            if !kept.contains(&g) {
                l.grp = None;
            }
        }
    }
}

/// A user group, on the drawing or in a Part.
struct Old {
    /// The index of the Part it is in; none on the drawing.
    part: Option<usize>,
    ug: i64,
    /// Its shapes, in project order.
    shapes: Vec<ObjectId>,
    name: String,
    /// The live array of its shapes (of the first, when they differ: it is then left as it is).
    arr: Option<i64>,
    flags: Flags,
}

/// What becomes of the eyes and locks of a group's shapes. One that all of them have moves to the instance, whose row shows and
/// unlocks the group; were it on both, the shapes would stay hidden or locked. One that some of them have stays on those shapes.
/// One locked shape kept the whole group in place, so it locks the instance too; unlocking that leaves just the shape locked.
struct Flags {
    hide: bool,
    /// All its shapes have a lock of their own.
    own_lock: bool,
    /// One of its shapes is locked, by itself, its layer or its text.
    any_lock: bool,
}

impl Flags {
    fn move_to(&self, i: &mut PartInstance, part: &mut PartDef) {
        i.hide = self.hide;
        i.lock = self.any_lock;
        for l in &mut part.loops {
            l.hide &= !self.hide;
            l.lock &= !self.own_lock;
        }
    }
}

/// The shapes and groups of a Part (its index) or of the drawing.
fn scope(d: &ProjectData, part: Option<usize>) -> (&[LoopData], &[ShapeGroup]) {
    match part {
        Some(k) => (&d.parts[k].loops, &d.parts[k].groups),
        None => (&d.loops, &d.groups),
    }
}

fn scopes(d: &ProjectData) -> impl Iterator<Item = Option<usize>> {
    std::iter::once(None).chain((0..d.parts.len()).map(Some))
}

/// The user groups in project order, those on the drawing first.
fn find(d: &ProjectData) -> Vec<Old> {
    let mut out = Vec::new();
    let taken = crate::objects::part_names(d);
    for part in scopes(d) {
        let (loops, groups) = scope(d, part);
        let mut members: HashMap<i64, Vec<&LoopData>> = HashMap::new();
        let mut order = Vec::new();
        for l in loops {
            if let Some(ug) = l.ug {
                let v = members.entry(ug).or_default();
                if v.is_empty() {
                    order.push(ug);
                }
                v.push(l);
            }
        }
        if order.is_empty() {
            continue;
        }
        let numbers = crate::objects::group_numbers(&taken, loops, groups);
        let mut by_id: HashMap<i64, &ShapeGroup> = HashMap::new();
        for g in groups {
            by_id.entry(g.id).or_insert(g);
        }
        for ug in order {
            let v = &members[&ug];
            out.push(Old {
                part,
                ug,
                shapes: v.iter().map(|l| l.id).collect(),
                name: name(v, &by_id, numbers.get(&ug).copied().unwrap_or(1)),
                arr: v[0].arr,
                flags: Flags {
                    hide: v.iter().all(|l| l.hide),
                    own_lock: v.iter().all(|l| l.lock),
                    any_lock: v.iter().any(|l| {
                        d.shape_locked(l)
                            || l.grp.and_then(|g| by_id.get(&g)).is_some_and(|g| g.locked)
                    }),
                },
            });
        }
    }
    out
}

/// What the object list called group number `n`: the text it is, the first name one of its shapes has, or its number.
fn name(shapes: &[&LoopData], groups: &HashMap<i64, &ShapeGroup>, n: usize) -> String {
    let text = (shapes[0].grp.and_then(|g| groups.get(&g)))
        .filter(|g| g.text.is_some() && shapes.iter().all(|l| l.grp == Some(g.id)))
        .map(|g| g.name.trim());
    let own = (shapes.iter().filter(|l| !l.name.trim().is_empty()))
        .min_by_key(|l| l.id)
        .map(|l| l.name.trim());
    match own.or(text).filter(|n| !n.is_empty()) {
        Some(name) => name.to_string(),
        None => tr_f("Group {n}", &[("n", &n)]),
    }
}

/// The groups that cannot become a Part without taking apart what belongs together or changing what is refused (as indices):
/// - one with some but not all of a linked feature's results and sources, which only find each other in one place, or with an inlay
///   whose pocket also cuts shapes in a Part: refused for a group, not for loose shapes;
/// - one with some but not all shapes of a text or a generated set, or a text without the shape it follows, or that shape without
///   the text; and one with a source of a relief made from shapes, whose record stays on the drawing;
/// - one whose shapes are not all originals of the same live array;
/// - one with an inlay on a live array: refused on loose shapes and on an instance, so it stays as it was saved;
/// - one with a point too far away to move exactly, or whose tabs take too long to measure.
fn blocked(d: &ProjectData, olds: &[Old]) -> BTreeSet<usize> {
    let mut out = BTreeSet::new();
    let index: HashMap<(Option<usize>, i64), usize> = (olds.iter().enumerate())
        .map(|(k, o)| ((o.part, o.ug), k))
        .collect();
    let inlays: Vec<_> = (d.ops.iter())
        .filter(|o| matches!(o.p.kind, OpKind::Inlay | OpKind::Plug))
        .collect();
    let repeated: HashSet<i64> = (d.arrays.iter())
        .filter(|g| g.cell_count() > 1)
        .map(|g| g.id)
        .collect();
    let tabs = tab_counts(d);
    let mut work = vec![0u64; olds.len()];
    let mut scopes: Vec<Option<usize>> = olds.iter().map(|o| o.part).collect();
    scopes.dedup();
    for part in scopes {
        let (loops, groups) = scope(d, part);
        let of = |l: &LoopData| l.ug.and_then(|ug| index.get(&(part, ug)).copied());
        let by_id: HashMap<ObjectId, Option<usize>> = loops.iter().map(|l| (l.id, of(l))).collect();
        let mut members: HashMap<i64, BTreeSet<Option<usize>>> = HashMap::new();
        for l in loops {
            if let Some(g) = l.grp {
                members.entry(g).or_default().insert(of(l));
            }
            let Some(k) = of(l) else { continue };
            let inlay = || inlays.iter().any(|o| d.op_cuts(o, l));
            if l.pts.iter().any(|v| v.unsigned_abs() > FAR)
                || part.is_none() && l.arr != olds[k].arr
                || part.is_none() && l.arr.is_some_and(|a| repeated.contains(&a)) && inlay()
            {
                out.insert(k);
            }
            if part.is_none() {
                let n = tabs.get(&l.id).copied().unwrap_or(0);
                work[k] = work[k].saturating_add(n * l.pts.len() as u64 / 2);
            }
        }
        for set in linked_sets(d, part) {
            let within: BTreeSet<Option<usize>> = (set.iter())
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            if within.len() > 1 {
                out.extend(within.into_iter().flatten());
            }
        }
        for g in groups {
            // a text without letters is on the drawing
            let mut with = (members.get(&g.id).cloned()).unwrap_or_else(|| BTreeSet::from([None]));
            let named = |ids: &mut dyn Iterator<Item = ObjectId>| -> Vec<Option<usize>> {
                ids.filter_map(|id| by_id.get(&id).copied()).collect()
            };
            if let Some(Feature::InlayPlug { pocket, .. }) = &g.linked {
                let pocket = d.ops.iter().find(|o| o.id == *pocket);
                let elsewhere = scopes_but(d, part).flat_map(|s| scope(d, s).0);
                if pocket.is_some_and(|o| elsewhere.into_iter().any(|l| d.op_cuts(o, l))) {
                    out.extend(with.iter().flatten());
                }
            }
            if let Some(Generated::ReliefShapes(r)) = &g.generated {
                out.extend(
                    named(&mut r.sources.iter().map(|s| s.shape))
                        .into_iter()
                        .flatten(),
                );
            }
            if g.text.is_some() || g.generated.is_some() {
                let path = g.text.as_ref().and_then(|t| t.path_src);
                with.extend(named(&mut path.into_iter()));
                if with.len() > 1 {
                    out.extend(with.into_iter().flatten());
                }
            }
        }
    }
    out.extend((0..olds.len()).filter(|&k| work[k] > MAX_GROUP_WORK));
    out
}

/// The shapes that belong together for each linked feature of a scope ([`linked::sets`]).
fn linked_sets(d: &ProjectData, part: Option<usize>) -> Vec<Selection> {
    let (loops, groups) = scope(d, part);
    match part {
        None => linked::sets(d),
        Some(_) if groups.iter().all(|g| g.linked.is_none()) => vec![],
        Some(_) => linked::sets(&linked::view(d, loops, groups)),
    }
}

/// The scopes other than `part`.
fn scopes_but(d: &ProjectData, part: Option<usize>) -> impl Iterator<Item = Option<usize>> {
    scopes(d).filter(move |s| *s != part)
}

/// The groups in `olds` (as indices) with the result of a linked feature.
fn with_features(d: &ProjectData, olds: &[Old]) -> Vec<usize> {
    if !linked::any(d) {
        return vec![];
    }
    let results: HashSet<ObjectId> = (scopes(d).map(|s| scope(d, s)))
        .flat_map(|(loops, groups)| {
            let linked: HashSet<i64> = (groups.iter().filter(|g| g.linked.is_some()))
                .map(|g| g.id)
                .collect();
            let results = loops.iter();
            results.filter(move |l| l.grp.is_some_and(|g| linked.contains(&g)))
        })
        .map(|l| l.id)
        .collect();
    (0..olds.len())
        .filter(|&k| olds[k].shapes.iter().any(|s| results.contains(s)))
        .collect()
}

/// Whether the linked features of `new` are what they were in `d`: made again they come out the same, and they are cut or refused as
/// before.
fn features_hold(d: &ProjectData, new: &ProjectData) -> bool {
    let mut again = new.clone();
    linked::refresh(&mut again);
    again == *new && linked::check_cutting(d).is_ok() == linked::check_cutting(new).is_ok()
}

/// How many manual tabs each loose shape has.
fn tab_counts(d: &ProjectData) -> HashMap<ObjectId, u64> {
    let mut out = HashMap::new();
    for t in d.ops.iter().flat_map(|o| &o.p.tab_pts).flatten() {
        *out.entry(t.s).or_default() += 1;
    }
    out
}

/// The project with every group converted that is not in `stay`. A group that changes what is cut is added to `stay` and the rest is
/// tried again; none when that does not lead anywhere, and then every group stays. `work` is what one try may spend on searches
/// ([`parts::SEARCH_WORK`]), and all of them three times that.
fn convert(
    d: &ProjectData,
    olds: &[Old],
    stay: &mut BTreeSet<usize>,
    work: u64,
) -> Option<ProjectData> {
    let of: HashMap<ObjectId, usize> = (olds.iter().enumerate())
        .filter(|(k, _)| !stay.contains(k))
        .flat_map(|(k, o)| o.shapes.iter().map(move |&id| (id, k)))
        .collect();
    if too_large(d, &of) {
        return None;
    }
    let before = cut(d, &of);
    // each round searches again for the groups that are left, which found theirs before: few rounds cost much
    let mut search = work.saturating_mul(3);
    // [`blocked`] already leaves the groups an inlay would be refused in: this is a second safeguard
    let inlays = parts::inlay_conflicts(d).len();
    let features = with_features(d, olds);
    for _ in 0..ROUNDS {
        let mut round = work.min(search);
        search -= round;
        let (new, unordered) = converted(d, olds, stay, &mut round);
        search += round;
        let mut wrong = differing(&before, &cut(&new, &of), &of)?;
        wrong.extend(unordered);
        if nesting::check(&new).is_err() {
            wrong.extend((0..olds.len()).filter(|&k| olds[k].part.is_some()));
        }
        // `blocked` and `make_parts` see to this too: another safeguard
        if features.iter().any(|k| !stay.contains(k)) && !features_hold(d, &new) {
            wrong.extend(&features);
        }
        wrong.retain(|k| !stay.contains(k));
        if wrong.is_empty() {
            return (parts::inlay_conflicts(&new).len() == inlays).then_some(new);
        }
        stay.extend(wrong);
        if stay.len() == olds.len() {
            return None;
        }
    }
    None
}

/// Whether expanding the project, and measuring the tabs on the shapes in `of`, takes more than the comparison may cost.
fn too_large(d: &ProjectData, of: &HashMap<ObjectId, usize>) -> bool {
    let Ok(mut size) = nesting::size(&d.parts, &d.instances, &d.arrays) else {
        return true;
    };
    let cells: HashMap<i64, u64> = (d.arrays.iter())
        .map(|g| (g.id, g.cell_count() as u64 - 1))
        .collect();
    let tabs = tab_counts(d);
    let mut all_tabs: u64 = tabs.values().sum();
    let mut copies = 0u64;
    for l in &d.loops {
        let n = l.arr.and_then(|a| cells.get(&a)).copied().unwrap_or(0);
        let points = l.pts.len() as u64 / 2;
        let on = tabs.get(&l.id).copied().unwrap_or(0);
        copies = copies.saturating_add(n);
        all_tabs = all_tabs.saturating_add(on.saturating_mul(n));
        size.points = size.points.saturating_add(n.saturating_mul(points));
        if of.contains_key(&l.id) {
            let measured = on.saturating_mul(points).saturating_mul(n + 1);
            size.work = size.work.saturating_add(measured);
        }
    }
    size.shapes = size.shapes.saturating_add(copies);
    // each copy goes over the list of tabs (`arrays::add_copy`), which takes about a tenth of the time
    size.work = (size.work).saturating_add(copies.saturating_mul(all_tabs) / 10);
    size.shapes > MAX_COMPARED_SHAPES || size.points > MAX_COMPARED_POINTS || size.work > MAX_WORK
}

/// Converts the groups that are not in `stay`, with `search` as in [`parts::SEARCH_WORK`]. The second value is the groups in Parts whose shapes cannot keep their order.
fn converted(
    d: &ProjectData,
    olds: &[Old],
    stay: &BTreeSet<usize>,
    search: &mut u64,
) -> (ProjectData, Vec<usize>) {
    let mut new = d.clone();
    let mut order = cut_order::explicit(d);
    let mut unordered = Vec::new();
    let mut ids = Fresh::new(d);
    let gather = |o: &Old| Gather {
        shapes: o.shapes.clone(),
        name: o.name.clone(),
        arr: o.arr,
    };
    let go: Vec<usize> = (0..olds.len()).filter(|k| !stay.contains(k)).collect();
    let counts = nesting::placed_counts(d, |_| true);
    let mut top: HashMap<ObjectId, ObjectId> = HashMap::new();
    for i in &d.instances {
        top.entry(i.part).or_insert(i.id);
    }
    let named: HashSet<ObjectId> = order.iter().copied().collect();
    // the shapes to name before an instance
    let mut before: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    for of_part in go.chunk_by(|&a, &b| olds[a].part == olds[b].part) {
        let all: Vec<Gather> = of_part.iter().map(|&k| gather(&olds[k])).collect();
        let moved: HashMap<ObjectId, usize> = (of_part.iter().enumerate())
            .flat_map(|(n, &k)| olds[k].shapes.iter().map(move |&id| (id, n + 1)))
            .collect();
        let Some(at) = olds[of_part[0]].part else {
            for l in new.loops.iter_mut().filter(|l| moved.contains_key(&l.id)) {
                l.ug = None;
            }
            parts::make_parts(&mut new, &mut ids, all, search);
            // they are the last instances and Parts, in this order
            let instances = new.instances.iter_mut().rev();
            let parts = new.parts.iter_mut().rev();
            for ((i, p), &k) in instances.zip(parts).zip(of_part.iter().rev()) {
                olds[k].flags.move_to(i, p);
            }
            continue;
        };
        // the groups come after the Part's own shapes: when that is another order, the key has to say so, which it can for a Part
        // that is placed once
        let part = &d.parts[at];
        let place = |l: &LoopData| moved.get(&l.id).copied().unwrap_or(0);
        if !part.loops.is_sorted_by_key(place) {
            let entry = (top.get(&part.id))
                .filter(|i| counts.get(&part.id) == Some(&1) && named.contains(*i));
            let Some(entry) = entry else {
                unordered.extend(of_part);
                continue;
            };
            let rest = part.loops.iter().map(|l| l.id);
            before.insert(*entry, rest.filter(|id| !named.contains(id)).collect());
        }
        for l in new.parts[at].loops.iter_mut() {
            if moved.contains_key(&l.id) {
                l.ug = None;
            }
        }
        let made = parts::nest_parts(&mut new, &mut ids, at, all).len();
        // the first children, and the last Parts
        let (outer, inner) = new.parts.split_at_mut(at + 1);
        let first = inner.len() - made;
        let children = outer[at].children.iter_mut();
        for ((i, p), &k) in children.zip(&mut inner[first..]).zip(of_part) {
            olds[k].flags.move_to(i, p);
        }
    }
    if !before.is_empty() {
        let mut with = Vec::with_capacity(order.len());
        for id in order {
            with.extend(before.remove(&id).unwrap_or_default());
            with.push(id);
        }
        order = with;
    }
    cut_order::record(&mut new, order);
    (new, unordered)
}

/// A manual tab: its operation, its point and the direction of the outline there.
type Tab = (OperationId, [f64; 2], Option<[f64; 2]>);

/// A shape as it is cut. Start points and tabs are compared to the last bit, because an error of 1e-14 mm can decide which digit the
/// program writes (`parts::exact`): in a live array it leaves many groups that have them as they are.
#[derive(PartialEq)]
struct Cut {
    /// The shape, without what converting its group changes: ids, marks and the lock, which cuts nothing.
    shape: LoopData,
    /// Where its start point is; its fraction may differ in the last bit.
    start: Option<[f64; 2]>,
    tabs: Vec<Tab>,
}

/// Which shape it is: the original and the live-array cell.
type Which = (ObjectId, Option<expand::CellId>);

/// The shapes of `d` in the order they are cut, with those of instances that are not cut now, and the tabs of operations that have
/// theirs switched off. Only shapes in `of` can change, so only their tabs are measured.
fn cut(d: &ProjectData, of: &HashMap<ObjectId, usize>) -> Vec<(Which, Cut)> {
    let mut d = d.clone();
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    d.instances
        .iter_mut()
        .chain(nested)
        .for_each(|i| i.skip = false);
    for o in &mut d.ops {
        o.p.tabs |= o.p.tab_pts.is_some();
    }
    let e = expand::for_cutting(&d);
    let data = e.as_ref();
    let at: HashMap<ObjectId, usize> = (data.loops.iter().enumerate())
        .map(|(i, l)| (l.id, i))
        .collect();
    let mut tabs: Vec<Vec<Tab>> = vec![vec![]; data.loops.len()];
    for o in &data.ops {
        for t in o.p.tab_pts.iter().flatten() {
            if let Some(&i) = at.get(&t.s) {
                if of.contains_key(&e.provenance[i].shape) {
                    let place = parts::tab_place(&data.loops[i], o.id, t);
                    tabs[i].extend(place.map(|(p, along)| (o.id, p, along)));
                } else {
                    tabs[i].push((o.id, [t.u, t.v], None));
                }
            }
        }
    }
    (data.loops.iter().zip(&e.provenance).zip(tabs))
        .map(|((l, from), tabs)| {
            let start = l.start.and_then(|f| shapes::point_at_fraction(l, f));
            let shape = LoopData {
                id: ObjectId::NONE,
                grp: None,
                ug: None,
                arr: None,
                lock: false,
                start: l.start.filter(|_| start.is_none()),
                ..l.clone()
            };
            ((from.shape, from.cell), Cut { shape, start, tabs })
        })
        .collect()
}

/// The groups (by index; `of` tells a shape's) whose shapes are cut differently in `after`; none when a difference is no group's.
fn differing(
    before: &[(Which, Cut)],
    after: &[(Which, Cut)],
    of: &HashMap<ObjectId, usize>,
) -> Option<BTreeSet<usize>> {
    if before.len() != after.len() {
        return None;
    }
    let mut out = BTreeSet::new();
    for ((a, was), (b, is)) in before.iter().zip(after) {
        if a != b {
            // from here on the order differs: this group first
            out.insert(*of.get(&b.0).or(of.get(&a.0))?);
            break;
        }
        if was != is {
            out.insert(*of.get(&a.0)?);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{GridArray, Operation};

    /// A few long outlines whose starts cannot be kept exactly from any origin used to spend what all groups had to search with,
    /// and then no group converted. Counted in points gone over, not in time.
    #[test]
    fn long_searches_take_nothing_from_other_groups_and_end() {
        const WORK: u64 = 1_000_000;
        let mut d = shapes::blank_project().data;
        // no value of the starts of these comes out right; the light ones have one, but not at the first try
        let hopeless = [17, 24, 40].map(|k| (k, 2000));
        let light = [2, 3, 4, 9].map(|k| (k, 40));
        d.loops = (1..)
            .zip(hopeless.into_iter().chain(light))
            .map(|(ug, (k, points))| heavy(k, ug, points))
            .collect();
        crate::ids::normalize(&mut d);
        let olds = find(&d);
        let converted = |work: u64| {
            parts::exact_work(true);
            let mut stay = BTreeSet::new();
            let new = convert(&d, &olds, &mut stay, work);
            (new.map_or(0, |d| d.parts.len()), parts::exact_work(false))
        };
        assert_eq!(converted(0).0, 0, "without a search");
        for work in [WORK, parts::SEARCH_WORK] {
            let (made, spent) = converted(work);
            assert_eq!(made, light.len(), "with {work}");
            // every start has a first try from both origins in each round
            let firsts = (3 * 2000 + 4 * 40) * 2 * ROUNDS as u64;
            assert!(spent <= 3 * work + firsts, "{spent} for {work}");
        }
        assert!(converted(u64::MAX).1 > 3 * WORK + 1_000_000, "it is long");
    }

    /// An outline of `points` points with a start halfway along an edge, in group `ug`.
    fn heavy(k: u32, ug: i64, points: usize) -> LoopData {
        let at = |i: usize| {
            let a = std::f64::consts::TAU * i as f64 / points as f64;
            let r = 80.0 + (i % 2) as f64 * 0.053;
            [
                100.0 + f64::from(k) * 1.007 + r * a.cos(),
                90.0 + r * a.sin(),
            ]
        };
        let pts: Vec<[f64; 2]> = (0..points).map(at).collect();
        let mut l = shapes::new_poly(&pts, true, None).unwrap();
        l.ug = Some(ug);
        l.start = Some((f64::from(k) + 0.5) / points as f64 * 7.0);
        l
    }

    /// Without [`blocked`]: an inlay on a live array is refused on an instance as on its shapes, so converting does not free it.
    #[test]
    fn an_inlay_on_a_live_array_is_still_refused_when_its_group_converts() {
        let mut d = shapes::blank_project().data;
        let op: OperationId = OperationId::from_wire(1).unwrap();
        for x in [0.0, 30.0] {
            let mut l = shapes::new_circle([x, 0.0], 5.0, Some(op));
            (l.ug, l.arr) = (Some(1), Some(2));
            d.loops.push(l);
        }
        d.arrays = vec![GridArray {
            id: 2,
            cols: 2,
            rows: 1,
            ..GridArray::default()
        }];
        let mut o = Operation {
            id: op,
            name: String::new(),
            p: shapes::default_op_params("t1"),
        };
        for (kind, refused) in [(OpKind::Online, 0), (OpKind::Inlay, 1)] {
            o.p.kind = kind;
            d.ops = vec![o.clone()];
            crate::ids::normalize(&mut d);
            let olds = find(&d);
            assert_eq!(blocked(&d, &olds).len(), refused);
            assert_eq!(parts::inlay_conflicts(&d).len(), refused);
            let new = convert(&d, &olds, &mut BTreeSet::new(), parts::SEARCH_WORK).unwrap();
            assert_eq!(new.instances[0].arr, Some(2));
            assert_eq!(parts::inlay_conflicts(&new).len(), refused, "{kind:?}");
        }
    }
}
