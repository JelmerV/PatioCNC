//! Linked Parts: a reusable design (`PartDef`, in local coordinates) placed as instances (`PartInstance`). The instances are cut
//! as copies of the Part's shapes (`expand::for_cutting`), so a change to the Part reaches every instance, and a duplicated,
//! arrayed or mirrored instance carries its operations, tabs and start points along.
//!
//! The placement rules (one encoding per placement, winding, start points, shape metadata) live here, and so do the edits that
//! make, copy, mirror, detach and break Parts; a Part can hold others (`nesting`). What the Operations step does with a Part's shapes
//! is in `features`. Every edit is a pure function of the project, run through `Document::edit`.
use crate::curve::Affine;
use crate::i18n::tr_f;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup, TabPt};
use crate::nesting::{self, Defs};
use crate::opkind::OpKind;
pub use crate::pick::{pick_feature, pick_instance};
use crate::selection::Selection;
use crate::shapes::{self, S};
use std::collections::{BTreeSet, HashMap, HashSet};

mod exact;
mod features;
mod make;
mod together;
#[cfg(test)]
pub(crate) use exact::exact_work;
pub(crate) use exact::SEARCH_WORK;
pub use features::*;
pub use make::make_part;
pub(crate) use make::{make_parts, nest_parts, tab_place, Gather};
pub(crate) use together::{arrayed_inlay, split};

fn to_i(v: f64) -> i64 {
    (v * S).round() as i64
}

/// A rotation brought into `[0°, 360°)`.
pub fn canonical_rot(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    let r = deg.rem_euclid(360.0);
    if r >= 360.0 - 1e-9 || r.abs() < 1e-9 {
        0.0
    } else {
        r
    }
}

/// Where the local point `p` (mm) of an instance's Part lands on the stock: mirrored left to right first (when `mirror`), then
/// turned counter-clockwise by `rot_deg` about the local origin, then moved to `(x, y)`.
pub fn to_world(inst: &PartInstance, p: [f64; 2]) -> [f64; 2] {
    let x = if inst.mirror { -p[0] } else { p[0] };
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    [inst.x + x * c - p[1] * s, inst.y + x * s + p[1] * c]
}

/// The inverse of [`to_world`]: the local point of the instance's Part that lands on world point `w`.
pub fn to_local(inst: &PartInstance, w: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (w[0] - inst.x, w[1] - inst.y);
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let x = dx * c + dy * s;
    let y = -dx * s + dy * c;
    [if inst.mirror { -x } else { x }, y]
}

/// The rotation is a whole number of quarter turns (within 1e-6°): rectangles and ellipses stay what they are.
fn quarter_turn(deg: f64) -> bool {
    let q = deg / 90.0;
    ((q - q.round()) * 90.0).abs() < 1e-6
}

/// Mirrors an instance's placement on the stock: left to right about the vertical line `x = c`, or top to bottom about the
/// horizontal line `y = c`. The flip toggles `mirror` and the rotation becomes `−rot` (left to right) or `180° − rot` (top to
/// bottom), so the placement keeps one encoding; the origin is mirrored about the line.
pub fn mirror_placement(inst: &mut PartInstance, left_right: bool, c: f64) {
    inst.mirror = !inst.mirror;
    if left_right {
        inst.rot_deg = canonical_rot(-inst.rot_deg);
        inst.x = 2.0 * c - inst.x;
    } else {
        inst.rot_deg = canonical_rot(180.0 - inst.rot_deg);
        inst.y = 2.0 * c - inst.y;
    }
}

#[inline]
fn reverse_pairs_in_place(pts: &mut Vec<i64>) {
    let n = pts.len() / 2;
    pts.truncate(n * 2);
    pts.as_chunks_mut::<2>().0.reverse();
}

/// A shape of a Part as the instance places it on the stock; a native shape keeps its contour (CV2a). A mirrored instance reverses the point order of every closed shape
/// (as `shapes::mirror_x` does), so climb and conventional milling stay physically right; open paths keep their order. The start
/// point is measured again on the placed shape. Circles and drill points stay what they are; rectangles and ellipses only under a
/// whole number of quarter turns. The id, groups and live array are the caller's to set.
pub fn shape_world(inst: &PartInstance, l: &LoopData) -> LoopData {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let to_w = |p: [f64; 2]| {
        let x = if inst.mirror { -p[0] } else { p[0] };
        [inst.x + x * c - p[1] * s, inst.y + x * s + p[1] * c]
    };
    let start = l
        .start
        .and_then(|f| shapes::point_at_fraction(l, f))
        .map(to_w);
    let mut o = l.clone();
    // a native shape (CV2a) places its contour and derives its points again
    if !o.transform_native(&placement(inst), true) {
        for pt in o.pts.chunks_exact_mut(2) {
            let w = to_w([pt[0] as f64 / S, pt[1] as f64 / S]);
            pt[0] = to_i(w[0]);
            pt[1] = to_i(w[1]);
        }
        if inst.mirror && o.closed() && o.pts.len() / 2 > 2 {
            reverse_pairs_in_place(&mut o.pts);
        }
    }
    if let Some(p) = start {
        o.start = shapes::fraction_at(&o, p).map(|(f, _)| f).or(o.start);
    }
    if !quarter_turn(inst.rot_deg) {
        o.rc = None;
        o.el = None;
    }
    o
}

/// The map that places a Part's shapes for an instance: mirror in x first, then the turn, then the move.
fn placement(inst: &PartInstance) -> Affine {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let mx = if inst.mirror { -1.0 } else { 1.0 };
    Affine {
        a: mx * c,
        b: mx * s,
        c: -s,
        d: c,
        e: inst.x,
        f: inst.y,
    }
}

/// The Part an instance places.
pub fn part_of<'a>(d: &'a ProjectData, inst: &PartInstance) -> Option<&'a PartDef> {
    d.parts.iter().find(|p| p.id == inst.part)
}

/// The Part a shape belongs to, by the shape's id.
pub fn part_of_shape(d: &ProjectData, shape: ObjectId) -> Option<&PartDef> {
    d.parts
        .iter()
        .find(|p| p.loops.iter().any(|l| l.id == shape))
}

/// The instance with this id.
pub fn instance(d: &ProjectData, id: ObjectId) -> Option<&PartInstance> {
    d.instances.iter().find(|i| i.id == id)
}

/// The bounding box (mm) of an instance's shapes on the stock, those of the groups nested in it included.
pub fn part_bbox(d: &ProjectData, inst: &PartInstance) -> Option<[f64; 4]> {
    let p = part_of(d, inst)?;
    if p.children.is_empty() {
        return level_bbox(p, inst);
    }
    part_bbox_in(&Defs::new(d), inst)
}

/// [`part_bbox`] with the project's definitions at hand, for a pass over many instances.
pub(crate) fn part_bbox_in(defs: &Defs, inst: &PartInstance) -> Option<[f64; 4]> {
    defs.levels(inst)
        .iter()
        .filter_map(|l| level_bbox(l.part, &l.place))
        .reduce(join)
}

fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// The bounding box of a Part's own shapes as `inst` places them.
fn level_bbox(p: &PartDef, inst: &PartInstance) -> Option<[f64; 4]> {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let mut any = false;
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for l in &p.loops {
        for pt in l.pts.chunks_exact(2) {
            let lx = pt[0] as f64 / S;
            let ly = pt[1] as f64 / S;
            let x = if inst.mirror { -lx } else { lx };
            let wx = to_i(inst.x + x * c - ly * s);
            let wy = to_i(inst.y + x * s + ly * c);
            x0 = x0.min(wx);
            x1 = x1.max(wx);
            y0 = y0.min(wy);
            y1 = y1.max(wy);
            any = true;
        }
    }
    let mut b = [x0 as f64 / S, y0 as f64 / S, x1 as f64 / S, y1 as f64 / S];
    // a native shape's box is its placed curve's, as `shapes::bbox` reads a shape's (#258 review): the points can miss an
    // extreme between two of them, and an array's pitch mixes both boxes. A turn keeps arcs arcs, so nothing is lowered.
    for n in p.loops.iter().filter_map(|l| l.native()) {
        if let Ok((t, _)) = n.contour().transformed(&placement(inst), 1.0) {
            let e = t.contour.bounds();
            b = [
                b[0].min(e[0]),
                b[1].min(e[1]),
                b[2].max(e[2]),
                b[3].max(e[3]),
            ];
        }
    }
    any.then_some(b)
}

fn bbox_of_instances(d: &ProjectData, ids: &Selection) -> Option<[f64; 4]> {
    let defs = Defs::new(d);
    d.instances
        .iter()
        .filter(|i| ids.contains(&i.id))
        .filter_map(|i| part_bbox_in(&defs, i))
        .reduce(join)
}

/// How many times each Part is cut: its instances that are not skipped, nested ones once per place they appear.
fn cut_counts(d: &ProjectData) -> HashMap<ObjectId, usize> {
    nesting::placed_counts(d, |i| !i.skip)
}

/// The Parts of which at least one placement is cut.
pub fn cut_parts(d: &ProjectData) -> HashSet<ObjectId> {
    cut_counts(d).into_keys().collect()
}

/// A new instance of the same Part as instance `id`, moved by `(dx, dy)` mm; returns its id. Not an original of a live array, not
/// locked.
pub fn duplicate_instance(d: &mut ProjectData, id: ObjectId, dx: f64, dy: f64) -> Option<ObjectId> {
    let mut i = instance(d, id)?.clone();
    i.x += dx;
    i.y += dy;
    i.arr = None;
    i.lock = false;
    i.id = ObjectId::NONE;
    d.instances.push(i);
    let n = crate::ids::fresh(d);
    if let Some(i) = d.instances.last_mut() {
        i.id = n;
    }
    Some(n)
}

/// Mirrors the instances `ids` in place about the centre of their joint bounding box (rule 3 of the placement rules). Locked
/// instances stay. True when something changed.
pub fn mirror_instances(d: &mut ProjectData, ids: &Selection, left_right: bool) -> bool {
    let Some(b) = bbox_of_instances(d, ids) else {
        return false;
    };
    let c = if left_right {
        (b[0] + b[2]) / 2.0
    } else {
        (b[1] + b[3]) / 2.0
    };
    let mut changed = false;
    for i in d
        .instances
        .iter_mut()
        .filter(|i| ids.contains(&i.id) && !i.lock)
    {
        mirror_placement(i, left_right, c);
        changed = true;
    }
    changed
}

/// Mirror-copy of instances: new instances of the same Parts, mirrored about a line `gap / 2` beyond the instances' right edge (left
/// to right) or top edge (top to bottom), as `shapes::mirror_copy_selection` does for plain shapes. Returns the new ids.
pub fn mirror_copy_instances(
    d: &mut ProjectData,
    ids: &Selection,
    left_right: bool,
    gap: f64,
) -> Vec<ObjectId> {
    let Some(b) = bbox_of_instances(d, ids) else {
        return vec![];
    };
    let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
    let axis = if left_right {
        b[2] + gap / 2.0
    } else {
        b[3] + gap / 2.0
    };
    let copies: Vec<PartInstance> = d
        .instances
        .iter()
        .filter(|i| ids.contains(&i.id))
        .cloned()
        .collect();
    let mut out = Vec::with_capacity(copies.len());
    for mut i in copies {
        mirror_placement(&mut i, left_right, axis);
        i.arr = None;
        i.lock = false;
        i.id = ObjectId::NONE;
        d.instances.push(i);
        let n = crate::ids::fresh(d);
        if let Some(i) = d.instances.last_mut() {
            i.id = n;
        }
        out.push(n);
    }
    out
}

/// Make unique: a copy of the Part of the instances `ids` (new ids for it and its shapes, named "<name> (copy)"), which those
/// instances then place. Groups nested in it stay linked copies of theirs. Operations and the cutting order stay. Returns the new Part's id; nothing happens when the instances place different
/// Parts or none.
pub fn make_unique(d: &mut ProjectData, ids: &Selection) -> Option<ObjectId> {
    let parts: BTreeSet<ObjectId> = d
        .instances
        .iter()
        .filter(|i| ids.contains(&i.id))
        .map(|i| i.part)
        .collect();
    if parts.len() != 1 {
        return None;
    }
    let old = *parts.iter().next()?;
    // the cutting order names what the oldest placement cuts: when that one gets the copy, the names go along
    let named = !d.cut_order.is_empty()
        && crate::cut_order::oldest_placement(d, old).is_some_and(|i| ids.contains(&i));
    let mut p = d.parts.iter().find(|p| p.id == old)?.clone();
    p.name = tr_f("{name} (copy)", &[("name", &p.name)]);
    p.id = ObjectId::NONE;
    let old_ids: Vec<ObjectId> = p.loops.iter().map(|l| l.id).collect();
    for l in p.loops.iter_mut() {
        l.id = ObjectId::NONE;
    }
    d.parts.push(p);
    let id = crate::ids::fresh(d);
    if let Some(p) = d.parts.last_mut() {
        p.id = id;
    }
    let mut map = HashMap::new();
    for (k, old_shape) in old_ids.into_iter().enumerate() {
        let new = crate::ids::fresh(d);
        if let Some(p) = d.parts.last_mut() {
            p.loops[k].id = new;
        }
        map.insert(old_shape, new);
    }
    if let Some(p) = d.parts.last_mut() {
        for t in p.tabs.iter_mut() {
            if let Some(&s) = map.get(&t.s) {
                t.s = s;
            }
        }
        renumber(&mut p.groups, &map);
    }
    if named {
        for entry in &mut d.cut_order {
            if let Some(new) = map.get(entry) {
                *entry = *new;
            }
        }
    }
    // the nested instances get ids of their own in the copy, or in the old Part when the copy keeps the cutting order's names
    let renew = if named { old } else { id };
    for k in 0..d.parts.len() {
        if d.parts[k].id != renew {
            continue;
        }
        for c in 0..d.parts[k].children.len() {
            d.parts[k].children[c].id = ObjectId::NONE;
            let new = crate::ids::fresh(d);
            d.parts[k].children[c].id = new;
        }
    }
    for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
        i.part = id;
    }
    Some(id)
}

/// A text that was set along its source as it is in `from` is so along the source in `to`, the same shapes placed somewhere else: the
/// rounding of a turned outline is no change for the text to follow.
fn set_along(groups: &mut [ShapeGroup], from: &PartDef, to: &[LoopData]) {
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

/// Points what the groups of copied shapes say of shapes at the copies: the sources of linked features, the shape a text follows and
/// the records of generated sets. So a copy is a feature or a set of its own.
fn renumber(groups: &mut [ShapeGroup], map: &HashMap<ObjectId, ObjectId>) {
    let to = |id: ObjectId| map.get(&id).copied().unwrap_or(id);
    for g in groups {
        if let Some(f) = &mut g.linked {
            f.remap(to);
        }
        if let Some(r) = &mut g.generated {
            r.remap(to);
        }
        if let Some(t) = &mut g.text {
            t.path_src = t.path_src.map(to);
        }
    }
}

/// Break into shapes: replaces instance `id` with its placed shapes, those of the groups nested in it included, as top-level shapes
/// of their own (fresh ids), turns the active manual tabs into tabs on them, and copies the groups with fresh ids (a text on a
/// mirrored instance becomes plain outlines, since its letters read backwards; on an unmirrored one its path moves with it). The
/// shapes take the instance's place in the cutting order. A nested group that is not cut (`skip`) stays one, placed on its own: a
/// loose shape cannot be left out of the cut. A linked feature or a generated set goes on following its sources, which come out with
/// it; one that a turned or mirrored placement leaves with outlines its settings no longer make becomes plain shapes. A Part left
/// without instances goes. Returns the new shapes' ids; nothing happens when `why::break_shapes` has a reason.
pub fn break_into_shapes(d: &mut ProjectData, id: ObjectId) -> Vec<ObjectId> {
    let Some(top) = instance(d, id) else {
        return vec![];
    };
    if shapes::linked::inlay_elsewhere(d, top) {
        return vec![];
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
    // for each level inside a group that is kept, that group's new instance
    let mut kept: Vec<Option<ObjectId>> = Vec::with_capacity(levels.len());
    for (k, (inst, part, parent)) in levels.iter().enumerate() {
        let mut keep = parent.and_then(|p| kept[p]);
        if keep.is_none() && inst.skip {
            d.instances.push(PartInstance {
                id: ObjectId::NONE,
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
        let new = break_level(d, inst, part);
        made.extend(new.iter().enumerate().map(|(i, n)| ((k, i), *n)));
        out.extend(new);
    }
    d.instances.retain(|i| i.id != id);
    cleanup_orphans(d);
    crate::arrays::prune(d);
    if let Some(order) = order {
        order.apply(d, &made);
    }
    out
}

/// The Part's own shapes as `inst` places them, added to the drawing with its groups and active tabs. Returns their ids, in order.
fn break_level(d: &mut ProjectData, inst: &PartInstance, part: &PartDef) -> Vec<ObjectId> {
    let mut gmap: HashMap<i64, i64> = HashMap::new();
    let mut groups = part.groups.clone();
    let linked = groups.iter().any(|g| g.linked.is_some());
    let mut broken = HashSet::new();
    let placed: Vec<_> = part.loops.iter().map(|l| shape_world(inst, l)).collect();
    if linked {
        shapes::linked::carry(&mut groups, &d.ops, inst, true, &part.loops, &placed);
        let there = shapes::linked::view(d, &part.loops, &part.groups);
        let frame = shapes::linked::Frame::Group(Some(inst.clone()));
        broken = shapes::linked::invalid_in(&there, &frame);
    }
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
    for (pl, mut l) in part.loops.iter().zip(placed) {
        gc.apply(&mut l);
        l.grp = pl.grp.and_then(|g| gmap.get(&g).copied());
        l.hide |= inst.hide;
        l.lock |= inst.lock;
        d.loops.push(l);
        let n = crate::ids::fresh(d);
        if let Some(l) = d.loops.last_mut() {
            l.id = n;
        }
        map.insert(pl.id, n);
        out.push(n);
    }
    let made: HashSet<i64> = gmap.values().copied().collect();
    renumber(&mut d.groups[first..], &map);
    if linked {
        let broken = broken.iter().filter_map(|g| gmap.get(g).copied());
        shapes::linked::unlink_moved(d, &made, &broken.collect());
    }
    for o in d.ops.iter_mut() {
        if !o.p.tabs {
            continue;
        }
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

/// Removes the Parts the drawing does not use: no instance places them, nor a Part that one places.
pub fn cleanup_orphans(d: &mut ProjectData) {
    let used = nesting::used(d);
    d.parts.retain(|p| used.contains(&p.id));
}

/// Makes the Part references point at something that exists (after undo, redo or a deleted operation): instances of a Part that
/// is gone go, nested ones too, and so does what puts a Part inside itself (`nesting::repair`), a Part's shapes lose operations that are gone (`ops` are the project's operation ids), its tabs on shapes or
/// operations that are gone (or no longer linked) go, and Parts without instances go.
pub fn repair_refs(d: &mut ProjectData, ops: &[OperationId]) {
    let parts: HashSet<ObjectId> = d.parts.iter().map(|p| p.id).collect();
    d.instances.retain(|i| parts.contains(&i.part));
    nesting::repair(d);
    for p in d.parts.iter_mut() {
        for l in p.loops.iter_mut() {
            l.ops.retain(|id| id.get() != 0 && ops.contains(id));
            l.ops.sort_unstable();
            l.ops.dedup();
        }
        let live: HashMap<ObjectId, &LoopData> = p.loops.iter().map(|l| (l.id, l)).collect();
        p.tabs
            .retain(|t| live.get(&t.s).is_some_and(|l| l.uses_operation(t.op)));
    }
    cleanup_orphans(d);
}

/// The inlay operations that cannot be cut because their shapes are repeated: an Inlay pocket or plug on a shape of a Part with
/// more than one instance that is cut, or on an original of a live array with more than one cell. A plug is made for one placement
/// of the pocket, so the copies must be made shapes of their own first. One note per operation, naming it and the Part or array.
pub fn inlay_conflicts(d: &ProjectData) -> Vec<String> {
    let mut out = Vec::new();
    let cut = cut_counts(d);
    let times = |p: &PartDef| cut.get(&p.id).copied().unwrap_or(0);
    for o in d
        .ops
        .iter()
        .filter(|o| matches!(o.p.kind, OpKind::Inlay | OpKind::Plug))
    {
        let op = crate::objects::operation_name(o);
        if let Some(p) = d
            .parts
            .iter()
            .find(|p| p.loops.iter().any(|l| d.op_cuts(o, l)) && times(p) > 1)
        {
            let plug = |g: &ShapeGroup| matches!(&g.linked, Some(shapes::linked::Feature::InlayPlug { pocket, plug, .. }) if o.id == *pocket || o.id == *plug);
            if p.groups.iter().any(plug) {
                out.push(tr_f("{op}: linked inlay in group '{part}', which is cut {n} times, but its plug follows one pocket: delete the other copies or set them not to be cut.",
                    &[("op", &op), ("part", &p.name), ("n", &times(p))]));
                continue;
            }
            out.push(tr_f("{op}: inlay on part '{part}' ({n} instances): break the instances into shapes first (right-click → Break into shapes).",
                &[("op", &op), ("part", &p.name), ("n", &times(p))]));
            continue;
        }
        let arrays: BTreeSet<i64> = d
            .loops
            .iter()
            .filter(|l| d.op_cuts(o, l))
            .filter_map(|l| l.arr)
            .collect();
        if let Some(g) = d
            .arrays
            .iter()
            .find(|g| arrays.contains(&g.id) && g.cell_count() > 1)
        {
            out.push(tr_f("{op}: inlay on a live array ({n} copies): flatten the array first (Array → Flatten).", &[("op", &op), ("n", &g.cell_count())]));
        }
    }
    out
}

/// Why an inlay cannot be made on the selection `sel` (ids of shapes or Part shapes): a shape of it is repeated by a Part with more
/// than one cut instance or by a live array with more than one cell.
pub fn inlay_refused(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    let cut = cut_counts(d);
    let in_part = d.parts.iter().any(|p| {
        p.loops.iter().any(|l| sel.contains(&l.id)) && cut.get(&p.id).is_some_and(|&n| n > 1)
    });
    if in_part {
        return Some(crate::i18n::n_(
            "An inlay needs one placement: break the part's instances into shapes first",
        ));
    }
    let in_array = d
        .loops
        .iter()
        .filter(|l| sel.contains(&l.id))
        .filter_map(|l| l.arr)
        .any(|a| d.arrays.iter().any(|g| g.id == a && g.cell_count() > 1));
    in_array.then_some(crate::i18n::n_(
        "An inlay needs one placement: flatten the live array first",
    ))
}

/// The manual tab of a Part as an ordinary tab on an expanded shape `l` (whose id it takes) of instance `inst`.
pub fn tab_on(inst: &PartInstance, t: &PartTabPt, l: &LoopData) -> Option<TabPt> {
    shapes::tab_anchor(std::slice::from_ref(l), l.id, to_world(inst, [t.x, t.y]))
}

// ---------- instances in the Design step ----------

/// The joint bounding box (mm) of the selection: its top-level shapes and its instances.
pub fn selection_bbox(d: &ProjectData, sel: &Selection) -> Option<[f64; 4]> {
    let shapes = shapes::bbox_many(d.loops.iter().filter(|l| sel.contains(&l.id)));
    let insts = bbox_of_instances(d, sel);
    match (shapes, insts) {
        (Some(a), Some(b)) => Some(join(a, b)),
        (a, b) => a.or(b),
    }
}

/// The instances of the selection, by id, in project order.
pub fn selected_instances(d: &ProjectData, sel: &Selection) -> Selection {
    d.instances
        .iter()
        .filter(|i| sel.contains(&i.id))
        .map(|i| i.id)
        .collect()
}

/// Moves the selection by `(dx, dy)` mm: its shapes and its unlocked instances (a whole instance moves, its Part stays as it is).
pub fn translate_selection(d: &mut ProjectData, sel: &Selection, dx: f64, dy: f64) {
    for l in d.loops.iter_mut().filter(|l| sel.contains(&l.id)) {
        shapes::translate(l, dx, dy);
    }
    for i in d
        .instances
        .iter_mut()
        .filter(|i| sel.contains(&i.id) && !i.lock)
    {
        i.x += dx;
        i.y += dy;
    }
}

/// Turns the unlocked instances `ids` by `deg` degrees (counter-clockwise) about `c`: the origin goes round, the rotation adds up.
pub fn rotate_instances(d: &mut ProjectData, ids: &Selection, c: [f64; 2], deg: f64) -> bool {
    let (s, k) = deg.to_radians().sin_cos();
    let mut changed = false;
    for i in d
        .instances
        .iter_mut()
        .filter(|i| ids.contains(&i.id) && !i.lock)
    {
        let (x, y) = (i.x - c[0], i.y - c[1]);
        i.x = c[0] + x * k - y * s;
        i.y = c[1] + x * s + y * k;
        i.rot_deg = canonical_rot(i.rot_deg + deg);
        changed = true;
    }
    changed
}

/// Deletes the instances `ids` (locked ones too: the caller asks first); a Part left without instances goes with them.
pub fn delete_instances(d: &mut ProjectData, ids: &Selection) -> bool {
    let before = d.instances.len();
    d.instances.retain(|i| !ids.contains(&i.id));
    if d.instances.len() == before {
        return false;
    }
    cleanup_orphans(d);
    crate::arrays::prune(d);
    true
}

/// Duplicates of the instances `ids`, moved by `(dx, dy)` mm; returns their ids.
pub fn duplicate_instances(
    d: &mut ProjectData,
    ids: &Selection,
    dx: f64,
    dy: f64,
) -> Vec<ObjectId> {
    let ids: Vec<ObjectId> = d
        .instances
        .iter()
        .filter(|i| ids.contains(&i.id))
        .map(|i| i.id)
        .collect();
    ids.into_iter()
        .filter_map(|id| duplicate_instance(d, id, dx, dy))
        .collect()
}

/// Sets `skip` (not cut) on the instances `ids`. True when something changed.
pub fn set_skip(d: &mut ProjectData, ids: &Selection, skip: bool) -> bool {
    let mut changed = false;
    for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
        changed |= i.skip != skip;
        i.skip = skip;
    }
    changed
}

/// The shapes of the shown instances `keep` accepts, as they are placed, with the id of the top-level instance; those of hidden
/// groups in them are left out.
pub fn placed_shapes(
    d: &ProjectData,
    keep: impl Fn(&PartInstance) -> bool,
) -> Vec<(ObjectId, LoopData)> {
    let defs = Defs::new(d);
    let mut out = Vec::new();
    for i in d.instances.iter().filter(|i| !i.hide && keep(i)) {
        for level in defs.levels(i).iter().filter(|l| !l.place.hide) {
            out.extend((level.part.loops.iter()).map(|l| (i.id, shape_world(&level.place, l))));
        }
    }
    out
}

/// The instances inside (or, with `touch`, touching) the box `r` (mm), hidden and locked ones left out.
pub fn instances_in_box(d: &ProjectData, r: [f64; 4], touch: bool) -> Vec<ObjectId> {
    placed_shapes(d, |i| !i.lock)
        .chunk_by(|a, b| a.0 == b.0)
        .filter(|placed| {
            if touch {
                placed.iter().any(|(_, l)| shapes::touches_box(l, r))
            } else {
                placed.iter().all(|(_, l)| shapes::inside_box(l, r))
            }
        })
        .filter_map(|placed| placed.first().map(|(id, _)| *id))
        .collect()
}

/// The inverse of [`shape_world`]: a shape placed by `inst` brought back into the Part's own coordinates.
pub fn shape_local(inst: &PartInstance, l: &LoopData) -> LoopData {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let to_l = |w: [f64; 2]| {
        let (dx, dy) = (w[0] - inst.x, w[1] - inst.y);
        let x = dx * c + dy * s;
        let y = -dx * s + dy * c;
        [if inst.mirror { -x } else { x }, y]
    };
    let start = l
        .start
        .and_then(|f| shapes::point_at_fraction(l, f))
        .map(to_l);
    let mut o = l.clone();
    let mx = if inst.mirror { -1.0 } else { 1.0 };
    let m = Affine {
        a: mx * c,
        b: -s,
        c: mx * s,
        d: c,
        e: mx * (-c * inst.x - s * inst.y),
        f: s * inst.x - c * inst.y,
    };
    if !o.transform_native(&m, true) {
        for pt in o.pts.chunks_exact_mut(2) {
            let w = to_l([pt[0] as f64 / S, pt[1] as f64 / S]);
            pt[0] = to_i(w[0]);
            pt[1] = to_i(w[1]);
        }
        if inst.mirror && o.closed() && o.pts.len() / 2 > 2 {
            reverse_pairs_in_place(&mut o.pts);
        }
    }
    if let Some(p) = start {
        o.start = shapes::fraction_at(&o, p).map(|(f, _)| f).or(o.start);
    }
    if !quarter_turn(inst.rot_deg) {
        o.rc = None;
        o.el = None;
    }
    o.arr = None;
    o
}

/// In-place Part editing: the project the editor works on while instance `inst` is opened. Its shapes are the Part's, placed as
/// the instance places them and keeping their ids, its groups the Part's, and its manual tabs the Part's tabs on them; the rest of
/// the drawing, the other Parts, the groups nested in this one and the arrays are left out, while the operations, tools, stock and layers stay. Every tool works on
/// it as on a drawing of its own; [`commit_session`] writes it back into the Part.
pub fn edit_session(d: &ProjectData, inst: ObjectId) -> Option<ProjectData> {
    let i = instance(d, inst)?.clone();
    let p = part_of(d, &i)?.clone();
    let mut s = d.clone();
    s.loops = p.loops.iter().map(|l| shape_world(&i, l)).collect();
    s.groups = p.groups.clone();
    for g in s.groups.iter_mut() {
        if let Some(t) = g.text.as_mut() {
            for q in t.path.iter_mut() {
                *q = to_world(&i, *q);
            }
        }
    }
    set_along(&mut s.groups, &p, &s.loops);
    shapes::linked::carry(&mut s.groups, &d.ops, &i, true, &p.loops, &s.loops);
    for o in s.ops.iter_mut() {
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        v.clear();
        for t in p.tabs.iter().filter(|t| t.op == o.id) {
            if let Some(l) = s.loops.iter().find(|l| l.id == t.s) {
                if let Some(a) = tab_on(&i, t, l) {
                    v.push(a);
                }
            }
        }
    }
    s.parts.clear();
    s.instances.clear();
    s.arrays.clear();
    s.cut_order.clear();
    Some(s)
}

/// Writes the edited project `sub` (from [`edit_session`] for instance `inst`) back: the Part's shapes, groups and tabs, in its own
/// coordinates, then the operations and layers (the project's own manual tabs kept). The groups
/// nested in the Part stay as they are. A Part left with no shape and no nested group goes with its instances. False when the instance is gone.
pub fn commit_session(d: &mut ProjectData, inst: ObjectId, sub: &ProjectData) -> bool {
    let Some(i) = instance(d, inst).cloned() else {
        return false;
    };
    let Some(k) = d.parts.iter().position(|p| p.id == i.part) else {
        return false;
    };
    // what the session left as it was opened keeps its values in the Part: taken there and back, a turned shape could end up
    // 1/1000 mm away, and no longer be what a feature or a text makes of its source
    let opened = edit_session(d, inst).unwrap_or_else(|| sub.clone());
    let was: HashMap<ObjectId, (&LoopData, &LoopData)> = (opened.loops.iter())
        .zip(&d.parts[k].loops)
        .map(|(placed, own)| (own.id, (placed, own)))
        .collect();
    let loops: Vec<LoopData> = sub
        .loops
        .iter()
        .map(|l| {
            if let Some((_, own)) = was.get(&l.id).filter(|(placed, _)| *placed == l) {
                return (*own).clone();
            }
            let mut o = shape_local(&i, l);
            o.grp = l.grp;
            o
        })
        .collect();
    let used: BTreeSet<i64> = loops.iter().filter_map(|l| l.grp).collect();
    let mut groups: Vec<_> = sub
        .groups
        .iter()
        .filter(|g| used.contains(&g.id))
        .cloned()
        .collect();
    for g in groups.iter_mut() {
        if let Some(t) = g.text.as_mut() {
            for q in t.path.iter_mut() {
                *q = to_local(&i, *q);
            }
        }
    }
    shapes::linked::carry(&mut groups, &sub.ops, &i, false, &sub.loops, &loops);
    for g in groups.iter_mut() {
        let own = opened.groups.iter().position(|was| was.id == g.id);
        let own = own.map(|k| (&opened.groups[k], k));
        if own.is_some_and(|(was, _)| sub.groups.iter().any(|now| now == was)) {
            if let Some((_, at)) = own {
                g.clone_from(&d.parts[k].groups[at]);
            }
        }
    }
    let mut tabs = Vec::new();
    for o in &sub.ops {
        for t in o.p.tab_pts.iter().flatten() {
            if let Some((w, _)) = shapes::tab_resolve(&sub.loops, o.id, t) {
                let q = to_local(&i, w);
                tabs.push(PartTabPt {
                    op: o.id,
                    s: t.s,
                    x: q[0],
                    y: q[1],
                });
            }
        }
    }
    let part = &mut d.parts[k];
    part.loops = loops;
    part.groups = groups;
    part.tabs = tabs;
    // the operations as the editor left them, each keeping the project's own manual tabs (on shapes outside the Part)
    let mut ops = sub.ops.clone();
    for o in ops.iter_mut() {
        let own = d
            .ops
            .iter()
            .find(|x| x.id == o.id)
            .and_then(|x| x.p.tab_pts.clone());
        o.p.tab_pts = match (o.p.tab_pts.is_some(), own) {
            (true, Some(v)) => Some(v),
            (true, None) => Some(vec![]),
            (false, _) => None,
        };
    }
    d.ops = ops;
    d.oid = d.oid.max(sub.oid);
    d.layers = sub.layers.clone();
    d.active_layer = sub.active_layer;
    d.sid = d.sid.max(sub.sid);
    if d.parts[k].loops.is_empty() && d.parts[k].children.is_empty() {
        let id = d.parts[k].id;
        nesting::remove_definition(d, id);
        crate::arrays::prune(d);
    }
    true
}

/// What the canvas shows around an open Part while instance `inst` is edited as `sub`: the rest of the drawing (the top-level
/// shapes of `main`) and every other placement, of this Part (live, from `sub`) and of the others. What the edited instance
/// places itself is `sub`'s own shapes, so it is left out; the groups nested in it are shown.
pub fn session_ghosts(main: &ProjectData, inst: ObjectId, sub: &ProjectData) -> Vec<LoopData> {
    let mut now = main.clone();
    commit_session(&mut now, inst, sub);
    let shown = crate::expand::for_display(&now);
    let mut out: Vec<LoopData> = now
        .loops
        .iter()
        .filter(|l| !now.shape_hidden(l))
        .cloned()
        .collect();
    out.extend(
        shown
            .shapes
            .into_iter()
            .filter(|s| !(s.source.within == Some(inst) && s.source.cell.is_none()))
            .map(|s| s.geometry),
    );
    out
}

#[cfg(test)]
mod tests;
