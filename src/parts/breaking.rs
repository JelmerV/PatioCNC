//! Break into shapes: what a group holds goes back on the drawing, where it was, and goes on following what it followed.
use super::{cleanup_orphans, instance, renumber, shape_world, to_world};
use crate::i18n::n_;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, ProjectData, ShapeGroup};
use crate::nesting::{self, Defs};
use crate::shapes::{self, linked, linked::Feature};
use std::collections::{BTreeSet, HashMap, HashSet};

/// A text that was set along its source as it is in `from` is so along the source in `to`, the same shapes placed somewhere else: the
/// rounding of a turned outline is no change for the text to follow.
pub(super) fn set_along(groups: &mut [ShapeGroup], from: &PartDef, to: &[LoopData]) {
    let path = |loops: &[LoopData], g: &[ShapeGroup], id| crate::text::shape_path(loops, g, id);
    for k in 0..groups.len() {
        let was = from.groups[k].text.as_ref();
        let Some(source) = was.and_then(|t| t.path_src) else {
            continue;
        };
        let near = |a: &[f64; 2], b: &[f64; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-6);
        let was = was.map_or(&[][..], |t| &t.path);
        let fresh = path(&from.loops, &from.groups, source)
            .is_some_and(|p| p.len() == was.len() && p.iter().zip(was).all(|(a, b)| near(a, b)));
        if let (true, Some(p)) = (fresh, path(to, &from.groups, source)) {
            if let Some(t) = &mut groups[k].text {
                t.path = p;
            }
        }
    }
}

/// Break into shapes: replaces instance `id` with its placed shapes, those of the groups nested in it included, as top-level shapes
/// of their own (fresh ids), turns the manual tabs into tabs on them, and copies the groups with fresh ids (a text on a
/// mirrored instance becomes plain outlines, since its letters read backwards; on an unmirrored one its path moves with it). The
/// shapes take the instance's place in the cutting order. A nested group that is not cut (`skip`) stays one, placed on its own: a
/// loose shape cannot be left out of the cut. A linked feature or a generated set goes on following its sources, which come out with
/// it. In a turned or mirrored group a feature may have outlines its settings do not make on the drawing: it then becomes plain
/// shapes ([`break_apart`] names it), but an inlay is never taken from its pocket ([`break_refused`]). The copies in a live array stay
/// ([`break_all`]). A Part left without instances
/// goes. Returns the new shapes' ids; nothing happens when `why::break_shapes` has a reason.
pub fn break_into_shapes(d: &mut ProjectData, id: ObjectId) -> Vec<ObjectId> {
    break_all(d, &[id]).shapes
}

/// What [`break_all`] did.
#[derive(Default)]
pub(crate) struct Broken {
    /// The new shapes.
    pub shapes: Vec<ObjectId>,
    /// The linked features and texts that no longer follow their sources, by name.
    pub lost: Vec<String>,
    /// A live array was ended: its copies are shapes and groups of their own.
    pub ended: bool,
}

/// [`break_into_shapes`] for the instances `ids`, one after the other. The shapes of an original of a live array are originals of it
/// in its place, so its copies go on following them. Where those would be cut otherwise, by the rounding of a mirrored or turned copy
/// or in the order, the array is flattened first and the copies are broken up too.
pub(crate) fn break_all(d: &mut ProjectData, ids: &[ObjectId]) -> Broken {
    let each = |d: &mut ProjectData, ids: &[ObjectId]| {
        let stale = stale(d, ids);
        let mut out = Broken::default();
        for &id in ids {
            let (shapes, lost) = break_apart(d, id, &stale);
            out.shapes.extend(shapes);
            out.lost.extend(lost);
        }
        out
    };
    let chosen = |i: &&PartInstance| ids.contains(&i.id);
    let live = |a: &i64| (d.arrays.iter()).any(|g| g.id == *a && g.cell_count() > 1);
    let arrays: BTreeSet<i64> = (d.instances.iter().filter(chosen))
        .filter_map(|i| i.arr)
        .filter(live)
        .collect();
    if arrays.is_empty() {
        return each(d, ids);
    }
    let mut flat = d.clone();
    // its shapes are cut, also when it was not
    for i in flat.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
        i.skip = false;
    }
    let mut was = cuts(&flat);
    let conflicts = super::inlay_conflicts(&flat).len();
    let live = each(d, ids);
    let mut now = cuts(d);
    // a loose inlay in a live array makes no program
    let fine = super::inlay_conflicts(d).len() <= conflicts;
    if fine && now == was {
        return live;
    }
    let mut all = ids.to_vec();
    for a in arrays {
        let first = flat.instances.len();
        let originals: Vec<ObjectId> = (flat.instances.iter())
            .filter(|i| i.arr == Some(a))
            .map(|i| i.id)
            .collect();
        crate::arrays::flatten(&mut flat, a);
        // each cell has a copy of each original, in their order
        let copies = flat.instances[first..].iter();
        all.extend(
            (originals.iter().cycle().zip(copies))
                .filter(|(from, _)| ids.contains(from))
                .map(|(_, copy)| copy.id),
        );
    }
    let mut ended = each(&mut flat, &all);
    let mut named = HashSet::new();
    ended.lost.retain(|name| named.insert(name.clone()));
    let order = cuts(&flat) == was;
    now.sort();
    was.sort();
    // the order of the shapes can change with neither: then the array is worth more
    if fine && !order && now == was {
        return live;
    }
    *d = flat;
    Broken {
        ended: true,
        ..ended
    }
}

/// What is cut, in order: the outlines, by which operations, and where they start.
fn cuts(d: &ProjectData) -> Vec<(Vec<i64>, Vec<OperationId>, Option<u64>)> {
    (crate::expand::cutting(d).loops.iter())
        .map(|l| (l.pts.clone(), l.ops.clone(), l.start.map(f64::to_bits)))
        .collect()
}

/// The features that are out of date, by the definition that holds them.
pub(crate) type Stale = HashMap<ObjectId, HashSet<i64>>;

/// [`linked::stale`] for the definitions that the instances `ids` place. Taken before the first of them is broken.
pub(crate) fn stale(d: &ProjectData, ids: &[ObjectId]) -> Stale {
    let defs = Defs::new(d);
    let parts = (d.instances.iter().filter(|i| ids.contains(&i.id)))
        .flat_map(|i| defs.levels(i))
        .map(|l| l.part.id)
        .collect();
    linked::stale(d, &parts)
}

/// [`break_into_shapes`], with the names of the linked features that no longer follow their sources.
pub(crate) fn break_apart(
    d: &mut ProjectData,
    id: ObjectId,
    stale: &Stale,
) -> (Vec<ObjectId>, Vec<String>) {
    let Some(top) = instance(d, id) else {
        return Default::default();
    };
    if break_refused(d, top, stale).is_some() {
        return Default::default();
    }
    // a hidden or locked group leaves hidden or locked shapes, those of the groups in it included, as Ungroup does
    let top = PartInstance {
        skip: false,
        ..top.clone()
    };
    let order = crate::cut_order::Breaking::before(d, id);
    let levels: Vec<(PartInstance, PartDef, Option<usize>)> = Defs::new(d)
        .levels(&top)
        .into_iter()
        .map(|l| (l.place.into_owned(), l.part.clone(), l.parent))
        .collect();
    let mut made: HashMap<(usize, usize), ObjectId> = HashMap::new();
    let mut out = Vec::new();
    let mut lost = Vec::new();
    // for each level inside a group that is kept, that group's new instance
    let mut kept: Vec<Option<ObjectId>> = Vec::with_capacity(levels.len());
    for (k, (inst, part, parent)) in levels.iter().enumerate() {
        let mut keep = parent.and_then(|p| kept[p]);
        if keep.is_none() && inst.skip {
            d.instances.push(PartInstance {
                id: ObjectId::NONE,
                arr: top.arr,
                ..inst.clone()
            });
            let n = crate::ids::fresh(d);
            if let Some(i) = d.instances.last_mut() {
                i.id = n;
            }
            keep = Some(n);
        }
        kept.push(keep);
        if let Some(n) = keep {
            made.extend((0..part.loops.len()).map(|i| ((k, i), n)));
            continue;
        }
        let new = break_level(d, (inst, top.arr), part, stale, &mut lost);
        made.extend(new.iter().enumerate().map(|(i, n)| ((k, i), *n)));
        out.extend(new);
    }
    d.instances.retain(|i| i.id != id);
    cleanup_orphans(d);
    crate::arrays::prune(d);
    if let Some(order) = order {
        order.apply(d, &made);
    }
    (out, lost)
}

/// Why the instances `all` cannot be broken into shapes, one after the other: [`break_refused`] of each, with those before it broken.
pub(crate) fn break_all_refused(d: &ProjectData, all: &[&PartInstance]) -> Option<&'static str> {
    if !linked::inlays(d) {
        return None;
    }
    let stale = stale(d, &all.iter().map(|i| i.id).collect::<Vec<_>>());
    let one = all.iter().find_map(|i| break_refused(d, i, &stale));
    if one.is_some() || all.len() < 2 {
        return one;
    }
    let mut d = d.clone();
    all.iter().find_map(|i| {
        let why = break_refused(&d, i, &stale);
        break_apart(&mut d, i.id, &stale);
        why
    })
}

/// Why instance `top` cannot be broken into shapes: it holds a linked inlay whose pocket is cut somewhere else too, or whose plug has
/// no place on the drawing where it both stays as it is and follows its pocket.
fn break_refused(d: &ProjectData, top: &PartInstance, stale: &Stale) -> Option<&'static str> {
    if !linked::inlays(d) {
        return None;
    }
    if linked::joins_inlay(d, top) {
        return Some(linked::JOINS);
    }
    if linked::inlay_elsewhere(d, top) {
        return Some(linked::ONE_COPY);
    }
    let skipped = top.skip;
    let top = PartInstance {
        skip: false,
        ..top.clone()
    };
    let levels = Defs::new(d).levels(&top);
    let lost = |l: &nesting::Level| {
        let there = on_drawing(d, &l.place, l.part, stale);
        there.lost.iter().any(|(_, inlay)| *inlay)
    };
    let (mut turned, mut another) = (false, false);
    for l in (levels.iter()).filter(|l| !l.place.skip && linked::has_inlay(l.part)) {
        let on_grid = |v: f64| (v * shapes::S).fract() == 0.0;
        let at = &l.place;
        if at.mirror || at.rot_deg != 0.0 || !on_grid(at.x) || !on_grid(at.y) {
            turned |= lost(l);
        } else if skipped && !stale_inlay(l.part, stale) {
            // one that is only moved, by whole steps of the grid, comes out as it is, when it was made for this copy
            another |= lost(l);
        }
    }
    if turned {
        return Some(n_("The plug of a linked inlay is made as the mirror image of its pocket where that lies on the stock. Broken into shapes, this group would get another plug than it has now, because it is turned, mirrored or moved by part of 1/1000 mm. Turn, mirror or move it back first."));
    }
    another.then_some(n_("The plug of a linked inlay in this group is not cut now, and it lies where another copy of the group has it. Set this group to be cut first: that places the plug for it."))
}

/// Whether a linked inlay in `part` is out of date.
fn stale_inlay(part: &PartDef, stale: &Stale) -> bool {
    let ids = stale.get(&part.id);
    let inlay = |g: &&ShapeGroup| matches!(g.linked, Some(Feature::InlayPlug { .. }));
    (part.groups.iter().filter(inlay)).any(|g| ids.is_some_and(|s| s.contains(&g.id)))
}

/// The shapes and groups of a Part as an instance places them, before they get ids of their own.
struct OnDrawing {
    shapes: Vec<LoopData>,
    groups: Vec<ShapeGroup>,
    /// The features that are linked no more: name, and whether it is an inlay.
    lost: Vec<(String, bool)>,
}

fn on_drawing(d: &ProjectData, inst: &PartInstance, part: &PartDef, stale: &Stale) -> OnDrawing {
    let mut shapes: Vec<_> = part.loops.iter().map(|l| shape_world(inst, l)).collect();
    let mut groups = part.groups.clone();
    let mut lost = vec![];
    if groups.iter().any(|g| g.linked.is_some()) {
        linked::carry(&mut groups, &d.ops, inst, true, &part.loops, &shapes);
        let none = HashSet::new();
        let broken = stale.get(&part.id).unwrap_or(&none);
        lost = linked::settle(d, &mut shapes, &mut groups, broken);
    }
    if inst.mirror {
        // its letters read backwards, so it is a text no more
        let follows = |g: &&ShapeGroup| g.text.as_ref().is_some_and(|t| t.path_src.is_some());
        lost.extend(
            groups
                .iter()
                .filter(follows)
                .map(|g| (g.name.clone(), false)),
        );
    }
    OnDrawing {
        shapes,
        groups,
        lost,
    }
}

/// The Part's own shapes as `inst` places them, added to the drawing with its groups and tabs, as originals of the live array `arr`.
/// Returns their ids, in order.
fn break_level(
    d: &mut ProjectData,
    (inst, arr): (&PartInstance, Option<i64>),
    part: &PartDef,
    stale: &Stale,
    lost: &mut Vec<String>,
) -> Vec<ObjectId> {
    let mut gmap: HashMap<i64, i64> = HashMap::new();
    let there = on_drawing(d, inst, part, stale);
    let (placed, groups) = (there.shapes, there.groups);
    lost.extend(there.lost.into_iter().map(|(name, _)| name));
    for mut g in groups {
        let nid = d.groups.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        gmap.insert(g.id, nid);
        g.id = nid;
        g.locked = false;
        if inst.mirror {
            g.text = None;
        } else if let Some(t) = g.text.as_mut() {
            for q in t.path.iter_mut() {
                *q = to_world(inst, *q);
            }
        }
        d.groups.push(g);
    }
    let first = d.groups.len() - part.groups.len();
    set_along(&mut d.groups[first..], part, &placed);
    let mut gc = shapes::GroupCopies::new(&d.loops);
    let mut map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut out = Vec::with_capacity(part.loops.len());
    for mut l in placed {
        // a plug's shapes can be in another order than in the Part
        let own = l.id;
        gc.apply(&mut l);
        l.arr = arr;
        l.grp = l.grp.and_then(|g| gmap.get(&g).copied());
        l.hide |= inst.hide;
        l.lock |= inst.lock;
        d.loops.push(l);
        let n = crate::ids::fresh(d);
        if let Some(l) = d.loops.last_mut() {
            l.id = n;
        }
        map.insert(own, n);
        out.push(n);
    }
    renumber(&mut d.groups[first..], &map);
    crate::flute::copied_by(&mut d.ops, &map);
    for o in d.ops.iter_mut() {
        // also when its tabs are switched off now; one that spaces them evenly has no list
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        for t in part.tabs.iter().filter(|t| t.op == o.id) {
            let Some(&s) = map.get(&t.s) else { continue };
            if let Some(a) = shapes::tab_anchor(&d.loops, s, to_world(inst, [t.x, t.y])) {
                v.push(a);
            }
        }
    }
    out
}
