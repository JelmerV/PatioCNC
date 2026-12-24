//! Making Parts out of loose shapes: Make Part ([`make_part`]), and many groups at once for the import of old ones
//! ([`make_parts`]). Where the shapes come in the cutting order is the caller's (`cut_order`).
use super::{exact, live, shape_world};
use crate::i18n::tr_f;
use crate::ids::{Fresh, ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::selection::Selection;
use crate::shapes::linked::{self, Frame};
use crate::shapes::{self, S};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Loose shapes that become one Part with one instance.
pub(crate) struct Gather {
    pub shapes: Vec<ObjectId>,
    pub name: String,
    /// The live array the instance is an original of.
    pub arr: Option<i64>,
}

/// Make Part: moves the shapes `sel` (and the text or import groups they use) into a new Part, places one instance there, and
/// returns the instance's id. The shapes keep their ids and operations; their manual tabs become the Part's tabs, and a linked
/// feature or generated set goes along with its sources. The Part's origin is the centre of the shapes' joint bounding box, rounded
/// to 1/1000 mm so the move is exact, or the drawing's origin when a curve, a start point, a tab or a feature's result cannot be kept exactly
/// from there: nothing may take it for the centre. Start points and tabs then stay where they were, nearly always to the last bit
/// (`exact`): one that is right from neither origin, or that the search has no work left for ([`exact::SEARCH_WORK`]), moves by a
/// rounding error of some 1e-14 mm, which can change the last digit the program writes. Who needs the same program compares it
/// (`persistence::compat`, `commands::groups`). Nothing happens when the selection may not be grouped (`why::make_part`).
pub fn make_part(d: &mut ProjectData, sel: &Selection, name: &str) -> Option<ObjectId> {
    make_part_noting(d, sel, name).map(|(id, _)| id)
}

/// [`make_part`], and whether it ended a live array. A Part of originals of one live array is an original in their place, so its
/// copies go on following it. Where those would be cut otherwise, or the shapes are not all of one array, the array is flattened first
/// and its copies stay as shapes of their own ([`live::flattened`]).
pub(crate) fn make_part_noting(
    d: &mut ProjectData,
    sel: &Selection,
    name: &str,
) -> Option<(ObjectId, bool)> {
    if crate::why::make_part(d, sel).is_some() {
        return None;
    }
    shapes::bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id)))?;
    let name = if name.trim().is_empty() {
        tr_f("Part {n}", &[("n", &(d.parts.len() + 1))])
    } else {
        name.trim().to_string()
    };
    let make = |d: &mut ProjectData, arr| {
        let gather = Gather {
            shapes: sel.iter().copied().collect(),
            name: name.clone(),
            arr,
        };
        let mut ids = Fresh::new(d);
        make_parts(d, &mut ids, vec![gather], &mut { exact::SEARCH_WORK }).pop()
    };
    let of: BTreeSet<Option<i64>> = (d.loops.iter())
        .filter(|l| sel.contains(&l.id))
        .map(|l| l.arr.filter(|a| live::has_copies(d, *a)))
        .collect();
    let arrays: Vec<i64> = of.iter().copied().flatten().collect();
    if arrays.is_empty() {
        return Some((make(d, None)?, false));
    }
    let mut made = None;
    let flat = |before: &ProjectData, made: &mut Option<ObjectId>| {
        let mut flat = before.clone();
        for a in arrays {
            crate::arrays::flatten(&mut flat, a);
        }
        *made = make(&mut flat, None);
        flat
    };
    // only when they are all of one array, no loose one among them
    let all_of = of.first().copied().flatten().filter(|_| of.len() == 1);
    let ended = if let Some(a) = all_of {
        let before = d.clone();
        let id = make(d, Some(a))?;
        match live::flattened(&before, d, || flat(&before, &mut made)) {
            None => return Some((id, false)),
            Some(flat) => flat,
        }
    } else {
        flat(d, &mut made)
    };
    *d = ended;
    Some((made?, true))
}

/// Where a manual tab on shape `l` sits, and the direction of the outline there. A tab that is on no outline (an open shape has
/// none that holds one) keeps the place it has in the shape's box, so it is not lost.
pub(crate) fn tab_place(
    l: &LoopData,
    op: OperationId,
    t: &TabPt,
) -> Option<([f64; 2], Option<[f64; 2]>)> {
    if let Some((p, along)) = shapes::tab_resolve(std::slice::from_ref(l), op, t) {
        return Some((p, Some(along)));
    }
    let b = shapes::bbox(l)?;
    let at = [b[0] + t.u * (b[2] - b[0]), b[1] + t.v * (b[3] - b[1])];
    Some((at, None))
}

/// The shapes and tabs of a new Part, still where they are on the drawing.
#[derive(Default)]
struct Taken {
    loops: Vec<LoopData>,
    tabs: Vec<PartTabPt>,
    /// Each tab's direction of the outline, when it is on one.
    along: Vec<Option<[f64; 2]>>,
}

/// Makes a Part of each of `all`, as [`make_part`] does but without asking whether the shapes may be changed, and returns the
/// instances' ids in the same order. `search` is what is left of [`exact::SEARCH_WORK`], for all of them. No shape may be in
/// two of them; an id that is no loose shape's is ignored.
pub(crate) fn make_parts(
    d: &mut ProjectData,
    ids: &mut Fresh,
    all: Vec<Gather>,
    search: &mut u64,
) -> Vec<ObjectId> {
    let goes: HashMap<ObjectId, usize> = (all.iter().enumerate())
        .flat_map(|(k, g)| g.shapes.iter().map(move |&id| (id, k)))
        .collect();
    let mut taken: Vec<Taken> = all.iter().map(|_| Taken::default()).collect();
    // the features that are out of date already, which no origin can put right
    let broken = linked::invalid_in(d, &Frame::Drawing);
    let at: HashMap<ObjectId, usize> = (d.loops.iter().enumerate())
        .filter(|(_, l)| goes.contains_key(&l.id))
        .map(|(i, l)| (l.id, i))
        .collect();
    // the manual tabs on the shapes go into the Part
    for o in &mut d.ops {
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        v.retain(|t| {
            let (Some(&k), Some(&i)) = (goes.get(&t.s), at.get(&t.s)) else {
                return true;
            };
            if let Some((p, along)) = tab_place(&d.loops[i], o.id, t) {
                taken[k].tabs.push(PartTabPt {
                    op: o.id,
                    s: t.s,
                    x: p[0],
                    y: p[1],
                });
                taken[k].along.push(along);
            }
            false
        });
    }
    let mut stay = Vec::with_capacity(d.loops.len().saturating_sub(goes.len()));
    for l in std::mem::take(&mut d.loops) {
        match goes.get(&l.id) {
            Some(&k) => taken[k].loops.push(l),
            None => stay.push(l),
        }
    }
    d.loops = stay;
    // a text or import group goes with its shapes; one that other shapes still use is copied
    let still: BTreeSet<i64> = d.loops.iter().filter_map(|l| l.grp).collect();
    let mut gone: BTreeSet<i64> = BTreeSet::new();
    let mut by_id: HashMap<i64, ShapeGroup> = HashMap::new();
    for g in &d.groups {
        by_id.entry(g.id).or_insert_with(|| g.clone());
    }
    let mut out = Vec::with_capacity(all.len());
    let needs: Vec<u64> = (taken.iter())
        .map(|t| exact::need(&t.loops, &t.tabs))
        .collect();
    let shares = exact::shares(&needs, *search);
    for ((gather, taken), share) in all.into_iter().zip(taken).zip(shares) {
        let used: BTreeSet<i64> = taken.loops.iter().filter_map(|l| l.grp).collect();
        let groups = (used.iter())
            .filter_map(|g| by_id.get(g).cloned())
            .collect();
        gone.extend(used.difference(&still));
        let mut left = share;
        let (mut part, mut inst) = settled(d, taken, groups, &broken, &mut left);
        *search -= share - left;
        part.name = gather.name;
        part.id = ids.next(d);
        inst.part = part.id;
        inst.arr = gather.arr;
        inst.id = ids.next(d);
        out.push(inst.id);
        d.parts.push(part);
        d.instances.push(inst);
    }
    d.groups.retain(|g| !gone.contains(&g.id));
    crate::arrays::prune(d);
    out
}

/// Makes a group inside the Part `d.parts[at]` of each of `all`, in this order, before the groups that are in it. They take their
/// shapes, tabs and text groups along unchanged, placed at the Part's own origin, so nothing is measured or rounded again. Their
/// `arr` means nothing. Returns the new children's ids.
pub(crate) fn nest_parts(
    d: &mut ProjectData,
    ids: &mut Fresh,
    at: usize,
    all: Vec<Gather>,
) -> Vec<ObjectId> {
    let Some(part) = d.parts.get_mut(at) else {
        return vec![];
    };
    let goes: HashMap<ObjectId, usize> = (all.iter().enumerate())
        .flat_map(|(k, g)| g.shapes.iter().map(move |&id| (id, k)))
        .collect();
    let mut made: Vec<PartDef> = (all.into_iter())
        .map(|g| PartDef {
            name: g.name,
            ..PartDef::default()
        })
        .collect();
    for l in std::mem::take(&mut part.loops) {
        match goes.get(&l.id) {
            Some(&k) => made[k].loops.push(l),
            None => part.loops.push(l),
        }
    }
    for t in std::mem::take(&mut part.tabs) {
        match goes.get(&t.s) {
            Some(&k) => made[k].tabs.push(t),
            None => part.tabs.push(t),
        }
    }
    let still: BTreeSet<i64> = part.loops.iter().filter_map(|l| l.grp).collect();
    let mut gone: BTreeSet<i64> = BTreeSet::new();
    let mut by_id: HashMap<i64, &ShapeGroup> = HashMap::new();
    for g in &part.groups {
        by_id.entry(g.id).or_insert(g);
    }
    for p in &mut made {
        let used: BTreeSet<i64> = p.loops.iter().filter_map(|l| l.grp).collect();
        p.groups = (used.iter())
            .filter_map(|g| by_id.get(g).copied().cloned())
            .collect();
        gone.extend(used.difference(&still));
    }
    part.groups.retain(|g| !gone.contains(&g.id));
    let mut children = Vec::with_capacity(made.len());
    for p in &mut made {
        p.id = ids.next(d);
        children.push(PartInstance {
            id: ids.next(d),
            part: p.id,
            ..PartInstance::default()
        });
    }
    let out = children.iter().map(|c| c.id).collect();
    d.parts[at].children.splice(0..0, children);
    d.parts.extend(made);
    out
}

/// The Part of `taken` and the instance that places it where it was: about the centre, or about the drawing's own origin, which adds
/// nothing to round, when not every curve, start point, tab and result of a linked feature comes out right from there. `broken` is the
/// features that were out of date before. A generated set, or a text along a shape, keeps the drawing's origin.
fn settled(
    d: &ProjectData,
    taken: Taken,
    groups: Vec<ShapeGroup>,
    broken: &HashSet<i64>,
    search: &mut u64,
) -> (PartDef, PartInstance) {
    let Taken { loops, tabs, along } = taken;
    let starts: Vec<Option<[f64; 2]>> = (loops.iter())
        .map(|l| l.start.and_then(|f| shapes::point_at_fraction(l, f)))
        .collect();
    let wanted: Vec<_> = (tabs.iter().zip(along))
        .map(|(t, along)| along.map(|a| ([t.x, t.y], a)))
        .collect();
    let mut whole = PartDef {
        loops,
        groups,
        tabs,
        ..PartDef::default()
    };
    whole.loops.iter_mut().for_each(|l| l.arr = None);
    // a set that is made again on its own is rounded to the 1/1000 mm grid where it is: there, as on the drawing
    let follows = (whole.groups.iter())
        .any(|g| g.generated.is_some() || g.text.as_ref().is_some_and(|t| t.path_src.is_some()));
    if let Some(b) = shapes::bbox_many(&whole.loops).filter(|_| !follows) {
        // on the µm grid, so the move is exact
        let mid = |a: f64, b: f64| ((a + b) / 2.0 * S).round() / S;
        let c = [mid(b[0], b[2]), mid(b[1], b[3])];
        let mut part = whole.clone();
        for l in &mut part.loops {
            // a native shape (CV2a) moves by its contour, or it would lose it
            shapes::translate(l, -c[0], -c[1]);
        }
        for t in &mut part.tabs {
            (t.x, t.y) = (t.x - c[0], t.y - c[1]);
        }
        // a text that follows a path keeps it beside its letters, in the Part's coordinates
        for q in (part.groups.iter_mut())
            .filter_map(|g| g.text.as_mut())
            .flat_map(|t| &mut t.path)
        {
            *q = [q[0] - c[0], q[1] - c[1]];
        }
        let inst = PartInstance {
            x: c[0],
            y: c[1],
            ..PartInstance::default()
        };
        linked::carry(
            &mut part.groups,
            &d.ops,
            &inst,
            false,
            &whole.loops,
            &part.loops,
        );
        let follows = || {
            let part = linked::view(d, &part.loops, &part.groups);
            linked::invalid_in(&part, &Frame::Group(Some(inst.clone()))).is_subset(broken)
        };
        let linked = part.groups.iter().any(|g| g.linked.is_some());
        // the contour of a curve is not on a grid (10.000000278 in an SVG file), so it can come back a rounding error away
        let curves = (part.loops.iter().zip(&whole.loops))
            .all(|(l, was)| was.native().is_none() || shape_world(&inst, l).cv == was.cv);
        if curves
            && (!linked || follows())
            && exact::settle(&inst, &mut part, &starts, &wanted, true, search)
        {
            return (part, inst);
        }
    }
    let inst = PartInstance::default();
    exact::settle(&inst, &mut whole, &starts, &wanted, false, search);
    (whole, inst)
}
