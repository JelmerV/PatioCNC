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
use crate::model::{Generated, LoopData, PartInstance, ProjectData, ShapeGroup};
use crate::nesting;
use crate::opkind::OpKind;
use crate::parts::{self, Gather};
use crate::shapes::{self, linked::Feature};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Farthest a point may be (1/1000 mm) for a group to be moved: beyond it a coordinate in mm is no longer exact.
const FAR: u64 = 1_000_000_000_000;
/// Most shapes and points Parts and live arrays may add to the drawing for the comparison. A file past it is opened as it is.
const MAX_COMPARED_SHAPES: u64 = 200_000;
const MAX_COMPARED_POINTS: u64 = 5_000_000;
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
        match convert(d, &olds, &mut stay) {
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
    /// Hidden when all its shapes are. A shape's own eye and lock stay as they are.
    hide: bool,
    /// Locked when one of its shapes cannot be changed, by its own lock, its layer's or its text's: the group could not either.
    lock: bool,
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
    for part in scopes(d) {
        let (loops, groups) = scope(d, part);
        let mut members: HashMap<i64, Vec<&LoopData>> = HashMap::new();
        let mut order = Vec::new();
        // numbered as in the object list, by the first shape that is not of a text
        let texts: HashSet<i64> = (groups.iter().filter(|g| g.text.is_some()))
            .map(|g| g.id)
            .collect();
        let mut numbers: HashMap<i64, usize> = HashMap::new();
        for l in loops {
            if let Some(ug) = l.ug {
                if !l.grp.is_some_and(|g| texts.contains(&g)) {
                    let next = numbers.len() + 1;
                    numbers.entry(ug).or_insert(next);
                }
                let v = members.entry(ug).or_default();
                if v.is_empty() {
                    order.push(ug);
                }
                v.push(l);
            }
        }
        for ug in order {
            let v = &members[&ug];
            out.push(Old {
                part,
                ug,
                shapes: v.iter().map(|l| l.id).collect(),
                name: name(v, groups, numbers.get(&ug).copied().unwrap_or(1)),
                arr: v[0].arr,
                hide: v.iter().all(|l| l.hide),
                lock: v.iter().any(|l| {
                    d.shape_locked(l) || groups.iter().any(|g| Some(g.id) == l.grp && g.locked)
                }),
            });
        }
    }
    out
}

/// What the object list called group number `n`: the text it is, the first name one of its shapes has, or its number.
fn name(shapes: &[&LoopData], groups: &[ShapeGroup], n: usize) -> String {
    let text = (groups.iter())
        .find(|g| g.text.is_some() && shapes.iter().all(|l| l.grp == Some(g.id)))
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
/// - one with a result or a source of a linked feature: generation refuses a linked feature in a Part, and a feature on the drawing
///   does not find a source that is in one;
/// - one with some but not all shapes of a text or a generated set, or a text without the shape it follows, or that shape without
///   the text; and one with a source of a relief made from shapes, whose record stays on the drawing;
/// - one whose shapes are not all originals of the same live array;
/// - one with an inlay on a live array: refused on loose shapes, but not on an instance;
/// - one with a point too far away to move exactly.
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
        }
        for g in groups {
            let mut with = members.get(&g.id).cloned().unwrap_or_default();
            let named = |ids: &mut dyn Iterator<Item = ObjectId>| -> Vec<Option<usize>> {
                ids.filter_map(|id| by_id.get(&id).copied()).collect()
            };
            if let Some(f) = &g.linked {
                out.extend(with.iter().flatten());
                out.extend(named(&mut f.sources()).into_iter().flatten());
                // an inlay's sources are whatever its pocket cuts now
                if let Feature::InlayPlug { pocket, .. } = f {
                    let cut =
                        |l: &&LoopData| (d.ops.iter()).any(|o| o.id == *pocket && d.op_cuts(o, l));
                    out.extend(loops.iter().filter(cut).filter_map(of));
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
    out
}

/// The project with every group converted that is not in `stay`. A group that changes what is cut is added to `stay` and the rest is
/// tried again; none when that does not lead anywhere, and then every group stays.
fn convert(d: &ProjectData, olds: &[Old], stay: &mut BTreeSet<usize>) -> Option<ProjectData> {
    if too_large(d) {
        return None;
    }
    let of: HashMap<ObjectId, usize> = (olds.iter().enumerate())
        .flat_map(|(k, o)| o.shapes.iter().map(move |&id| (id, k)))
        .collect();
    let before = cut(d);
    let inlays = parts::inlay_conflicts(d).len();
    for _ in 0..ROUNDS {
        let (new, unordered) = converted(d, olds, stay);
        let mut wrong = differing(&before, &cut(&new), &of)?;
        wrong.extend(unordered);
        if nesting::check(&new).is_err() {
            wrong.extend((0..olds.len()).filter(|&k| olds[k].part.is_some()));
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

/// Whether expanding the project makes more than the comparison may cost.
fn too_large(d: &ProjectData) -> bool {
    let Ok(mut size) = nesting::size(&d.parts, &d.instances, &d.arrays) else {
        return true;
    };
    let cells: HashMap<i64, u64> = (d.arrays.iter())
        .map(|g| (g.id, g.cell_count() as u64 - 1))
        .collect();
    for l in &d.loops {
        if let Some(n) = l.arr.and_then(|a| cells.get(&a)) {
            size.shapes = size.shapes.saturating_add(*n);
            size.points = size.points.saturating_add(n * (l.pts.len() as u64 / 2));
        }
    }
    size.shapes > MAX_COMPARED_SHAPES || size.points > MAX_COMPARED_POINTS
}

/// Converts the groups that are not in `stay`. The second value is the groups in Parts whose shapes cannot keep their order.
fn converted(d: &ProjectData, olds: &[Old], stay: &BTreeSet<usize>) -> (ProjectData, Vec<usize>) {
    let mut new = d.clone();
    let mut order = cut_order::explicit(d);
    let mut unordered = Vec::new();
    let mut ids = Fresh::new(d);
    let gather = |o: &Old| Gather {
        shapes: o.shapes.clone(),
        name: o.name.clone(),
        arr: o.arr,
    };
    let mark = |i: &mut PartInstance, o: &Old| (i.hide, i.lock) = (o.hide, o.lock);
    let go: Vec<usize> = (0..olds.len()).filter(|k| !stay.contains(k)).collect();
    let counts = nesting::placed_counts(d, |_| true);
    for of_part in go.chunk_by(|&a, &b| olds[a].part == olds[b].part) {
        let all: Vec<Gather> = of_part.iter().map(|&k| gather(&olds[k])).collect();
        let moved: HashMap<ObjectId, usize> = (of_part.iter().enumerate())
            .flat_map(|(n, &k)| olds[k].shapes.iter().map(move |&id| (id, n + 1)))
            .collect();
        let Some(at) = olds[of_part[0]].part else {
            for l in new.loops.iter_mut().filter(|l| moved.contains_key(&l.id)) {
                l.ug = None;
            }
            let made = parts::make_parts(&mut new, &mut ids, all);
            // they are the last instances, in this order
            let first = new.instances.len() - made.len();
            for (i, &k) in new.instances[first..].iter_mut().zip(of_part) {
                mark(i, &olds[k]);
            }
            continue;
        };
        // the groups come after the Part's own shapes: when that is another order, the key has to say so, which it can for a Part
        // that is placed once
        let part = &d.parts[at];
        let place = |l: &LoopData| moved.get(&l.id).copied().unwrap_or(0);
        if !part.loops.is_sorted_by_key(place) {
            let top = d.instances.iter().find(|i| i.part == part.id);
            let entry = top
                .filter(|_| counts.get(&part.id) == Some(&1))
                .and_then(|i| order.iter().position(|id| *id == i.id));
            let Some(entry) = entry else {
                unordered.extend(of_part);
                continue;
            };
            let named: HashSet<ObjectId> = order.iter().copied().collect();
            let rest = part.loops.iter().map(|l| l.id);
            order.splice(entry..entry, rest.filter(|id| !named.contains(id)));
        }
        for l in new.parts[at].loops.iter_mut() {
            if moved.contains_key(&l.id) {
                l.ug = None;
            }
        }
        let made = parts::nest_parts(&mut new, &mut ids, at, all).len();
        for (i, &k) in new.parts[at].children[..made].iter_mut().zip(of_part) {
            mark(i, &olds[k]);
        }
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
    /// The shape, without what converting its group changes: ids and marks.
    shape: LoopData,
    /// Where its start point is; its fraction may differ in the last bit.
    start: Option<[f64; 2]>,
    tabs: Vec<Tab>,
}

/// Which shape it is: the original and the live-array cell.
type Which = (ObjectId, Option<expand::CellId>);

/// The shapes of `d` in the order they are cut, with those of instances that are not cut now, and the tabs of operations that have
/// theirs switched off.
fn cut(d: &ProjectData) -> Vec<(Which, Cut)> {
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
                let place = parts::tab_place(&data.loops[i], o.id, t);
                tabs[i].extend(place.map(|(p, along)| (o.id, p, along)));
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
