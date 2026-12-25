//! Linked Parts: a reusable design (`PartDef`, in local coordinates) placed as instances (`PartInstance`). The instances are cut
//! as copies of the Part's shapes (`expand::for_cutting`), so a change to the Part reaches every instance, and a duplicated,
//! arrayed or mirrored instance carries its operations, tabs and start points along.
//!
//! The placement rules (one encoding per placement, winding, start points, shape metadata) live here, and so do the edits that
//! make, copy, mirror, detach and break Parts; a Part can hold others (`nesting`). What the Operations step does with a Part's shapes
//! is in `features`. Every edit is a pure function of the project, run through `Document::edit`.
use crate::curve::Affine;
use crate::cut_order::Origin;
use crate::i18n::tr_f;
use crate::ids::{ObjectId, OperationId};
use crate::model::{
    GridArray, LoopData, Operation, PartDef, PartInstance, PartTabPt, ProjectData, ShapeGroup,
    TabPt,
};
use crate::nesting::{self, Defs};
use crate::opkind::OpKind;
pub use crate::pick::{pick_feature, pick_instance};
use crate::selection::Selection;
use crate::shapes::{self, S};
use crate::toolpath::Cancel;
use even_tabs::Tabs;
use std::collections::{BTreeSet, HashMap, HashSet};

mod breaking;
pub mod even_tabs;
mod exact;
mod features;
pub mod lift;
mod live;
mod make;
pub(crate) mod regroup;
pub(crate) mod same;
mod session;
mod together;
pub use breaking::break_into_shapes;
use breaking::set_along;
pub(crate) use breaking::{break_all, break_all_refused};
pub(crate) use exact::SEARCH_WORK;
pub use features::*;
pub use make::make_part;
pub(crate) use make::{make_part_noting, tab_place};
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

/// The Parts the live array `g` repeats: those its original instances place, nested ones included, as far as they are cut. None when
/// it has one cell.
fn repeated_by(d: &ProjectData, g: &GridArray) -> HashSet<ObjectId> {
    if g.cell_count() <= 1 {
        return HashSet::new();
    }
    let originals = d.instances.iter().filter(|i| i.arr == Some(g.id));
    nesting::placed_counts_from(d, originals, |i| !i.skip)
        .into_keys()
        .collect()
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
    let c = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    mirror_instances_about(d, ids, left_right, c)
}

/// [`mirror_instances`] about `c`, for instances that are mirrored together with loose shapes.
pub fn mirror_instances_about(
    d: &mut ProjectData,
    ids: &Selection,
    left_right: bool,
    c: [f64; 2],
) -> bool {
    let at = if left_right { c[0] } else { c[1] };
    change_unlocked(d, ids, |i| mirror_placement(i, left_right, at))
}

/// Changes the instances `ids`, leaving the locked ones. True when there was one to change.
fn change_unlocked(
    d: &mut ProjectData,
    ids: &Selection,
    mut f: impl FnMut(&mut PartInstance),
) -> bool {
    let locked = crate::locks::instances(d, ids);
    let free = |i: &&mut PartInstance| ids.contains(&i.id) && !locked.contains(&i.id);
    let mut changed = false;
    for i in d.instances.iter_mut().filter(free) {
        f(i);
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
    mirror_copy_instances_at(
        d,
        ids,
        left_right,
        shapes::mirror_copy_axis(b, left_right, gap),
    )
}

/// [`mirror_copy_instances`] about the line `axis`, for instances that are copied together with loose shapes.
pub fn mirror_copy_instances_at(
    d: &mut ProjectData,
    ids: &Selection,
    left_right: bool,
    axis: f64,
) -> Vec<ObjectId> {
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

/// A copy of the Part of the instances `ids` (new ids for it and its shapes, named "<name> (copy)"), which those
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
    let before = (!d.cut_order.is_empty()).then(|| d.clone());
    let mut was = crate::cut_order::Was::new();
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
        was.insert(new, Origin::of(old_shape));
    }
    if let Some(p) = d.parts.last_mut() {
        for t in p.tabs.iter_mut() {
            if let Some(&s) = map.get(&t.s) {
                t.s = s;
            }
        }
        renumber(&mut p.groups, &map);
    }
    // the nested instances get ids of their own in the copy, or in the old Part when the oldest placement gets the copy: the cutting
    // order can name what is in the oldest one only
    let nested = d.parts.iter().flat_map(|p| &p.children);
    let all = d.instances.iter().chain(nested);
    let oldest = all.filter(|i| i.part == old).map(|i| i.id).min();
    let renew = match oldest.is_some_and(|i| ids.contains(&i)) {
        true => old,
        false => id,
    };
    for k in (0..d.parts.len())
        .filter(|&k| d.parts[k].id == renew)
        .collect::<Vec<_>>()
    {
        for c in 0..d.parts[k].children.len() {
            let was_id = std::mem::replace(&mut d.parts[k].children[c].id, ObjectId::NONE);
            let new = crate::ids::fresh(d);
            d.parts[k].children[c].id = new;
            was.insert(new, Origin::of(was_id));
        }
    }
    crate::flute::copied_by(&mut d.ops, &map);
    for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
        i.part = id;
    }
    if let Some(before) = before {
        crate::cut_order::keep(&before, d, &was, None);
    }
    Some(id)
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

/// The groups that hold a shape for which `f` is true, themselves or in a group inside them.
pub(crate) fn holding(d: &ProjectData, f: impl Fn(&LoopData) -> bool) -> HashSet<ObjectId> {
    let mut out: HashSet<ObjectId> = (d.parts.iter())
        .filter(|p| p.loops.iter().any(&f))
        .map(|p| p.id)
        .collect();
    // from the inside outwards, until a round finds no more
    let mut before = 0;
    while !out.is_empty() && out.len() != before {
        before = out.len();
        let more: Vec<ObjectId> = (d.parts.iter())
            .filter(|p| p.children.iter().any(|c| out.contains(&c.part)))
            .map(|p| p.id)
            .collect();
        out.extend(more);
    }
    out
}

/// The inlay operations that cannot be cut because their shapes are repeated: an Inlay pocket or plug on a shape of a Part with
/// more than one instance that is cut, or on an original of a live array with more than one cell (a shape, or an instance that places
/// it at any depth). A plug is made for one placement
/// of the pocket, so the copies must be made shapes of their own first. One note per operation, naming it and the Part or array.
pub fn inlay_conflicts(d: &ProjectData) -> Vec<String> {
    let mut out = Vec::new();
    let cut = cut_counts(d);
    let times = |p: &PartDef| cut.get(&p.id).copied().unwrap_or(0);
    let repeated: Vec<_> = d.arrays.iter().map(|g| (g, repeated_by(d, g))).collect();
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
            out.push(tr_f("{op}: inlay in group '{part}', which is there {n} times, but its plug follows one pocket: ungroup the copies first.",
                &[("op", &op), ("part", &p.name), ("n", &times(p))]));
            continue;
        }
        let arrays: BTreeSet<i64> = d
            .loops
            .iter()
            .filter(|l| d.op_cuts(o, l))
            .filter_map(|l| l.arr)
            .collect();
        let in_parts = |parts: &HashSet<ObjectId>| {
            let mut held = d.parts.iter().filter(|p| parts.contains(&p.id));
            held.any(|p| p.loops.iter().any(|l| d.op_cuts(o, l)))
        };
        if let Some((g, _)) = repeated
            .iter()
            .find(|(g, parts)| g.cell_count() > 1 && (arrays.contains(&g.id) || in_parts(parts)))
        {
            out.push(tr_f("{op}: inlay on a live array ({n} copies): flatten the array first (Array → Flatten).", &[("op", &op), ("n", &g.cell_count())]));
        }
    }
    out
}

/// Why an inlay cannot be made on the selection `sel` (ids of shapes, Part shapes or instances): a shape of it is repeated by a Part
/// with more than one cut instance or by a live array with more than one cell.
pub fn inlay_refused(d: &ProjectData, sel: &Selection) -> Option<&'static str> {
    let cut = cut_counts(d);
    let features = feature_ids(d, sel);
    let in_part = d.parts.iter().any(|p| {
        p.loops.iter().any(|l| features.contains(&l.id)) && cut.get(&p.id).is_some_and(|&n| n > 1)
    });
    if in_part {
        return Some(crate::i18n::n_(
            "An inlay needs one place: this group is there more than once. Ungroup the copies first.",
        ));
    }
    let in_array = d.arrays.iter().filter(|g| g.cell_count() > 1).any(|g| {
        let mut loose = d.loops.iter().filter(|l| l.arr == Some(g.id));
        let parts = repeated_by(d, g);
        let held = d.parts.iter().filter(|p| parts.contains(&p.id));
        loose.any(|l| sel.contains(&l.id))
            || held
                .flat_map(|p| &p.loops)
                .any(|l| features.contains(&l.id))
    });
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
    change_unlocked(d, sel, |i| {
        i.x += dx;
        i.y += dy;
    });
}

/// Turns one placement by `deg` degrees (counter-clockwise) about `c`: the origin goes round, the rotation adds up.
pub fn turn(i: &mut PartInstance, c: [f64; 2], deg: f64) {
    let (s, k) = deg.to_radians().sin_cos();
    let (x, y) = (i.x - c[0], i.y - c[1]);
    i.x = c[0] + x * k - y * s;
    i.y = c[1] + x * s + y * k;
    i.rot_deg = canonical_rot(i.rot_deg + deg);
}

/// [`turn`]s the unlocked instances `ids` about `c`. True when there was one.
pub fn rotate_instances(d: &mut ProjectData, ids: &Selection, c: [f64; 2], deg: f64) -> bool {
    change_unlocked(d, ids, |i| turn(i, c, deg))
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
/// the instance places them and keeping their ids, its groups the Part's, and its manual tabs the Part's tabs on them. The groups in
/// it are placed groups there, with their definitions and in their cutting order. The rest of
/// the drawing, the other Parts and the arrays are left out, while the operations, tools, stock and layers stay. Every tool works on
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
    s.arrays.clear();
    s.cut_order.clear();
    session::place_children(&mut s, d, &i, &p);
    Some(s)
}

/// Writes the edited project `sub` (from [`edit_session`] for instance `inst`) back: the Part's shapes, groups and tabs, in its own
/// coordinates, the groups in it and their definitions, then the operations and layers (the project's own manual tabs kept) and the sheets. The copies of a live array made there become shapes and
/// groups of the Part. What else the editor changed of the project is changed. A Part left with no shape and no nested group goes with its instances. False when the instance is gone.
pub fn commit_session(d: &mut ProjectData, inst: ObjectId, sub: &ProjectData) -> bool {
    if instance(d, inst).is_none() {
        return false;
    }
    crate::sheets::plugs::boards_from_session(d, sub);
    write_back(d, inst, sub, Tabs::Find(&Cancel::never())).is_some()
}

/// [`commit_session`] without the stock of the sheets (`sheets::plugs::boards_from_session`), with whether the shapes are cut in the order they were, none when the instance is gone. `tabs`: those of what is outside the group.
pub(crate) fn write_back(
    d: &mut ProjectData,
    inst: ObjectId,
    sub: &ProjectData,
    tabs: Tabs,
) -> Option<bool> {
    let i = instance(d, inst)?.clone();
    let k = d.parts.iter().position(|p| p.id == i.part)?;
    // what the session left as it was opened keeps its values in the Part: taken there and back, a turned shape could end up
    // 1/1000 mm away, and no longer be what a feature or a text makes of its source
    let opened = edit_session(d, inst).unwrap_or_else(|| sub.clone());
    let mut sub = shapes::linked::as_opened(&opened, sub);
    if !sub.arrays.is_empty() {
        session::without_arrays(sub.to_mut());
    }
    let sub = sub.as_ref();
    let switched = even_tabs::switched(d, &i, sub, tabs);
    // groups made, changed or taken apart there give the shapes of the Part another order
    let before =
        crate::cut_order::regrouped(&opened, sub, !d.cut_order.is_empty()).then(|| d.clone());
    session::carry_over(d, &opened, sub);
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
    let left_alone = |op, t: &TabPt| {
        let of = |l: &&LoopData| l.id == t.s;
        opened.loops.iter().find(of) == sub.loops.iter().find(of)
            && (opened.ops.iter().filter(|o| o.id == op))
                .any(|o| o.p.tab_pts.iter().flatten().any(|p| p == t))
    };
    let mut tabs = Vec::new();
    for o in &sub.ops {
        for t in o.p.tab_pts.iter().flatten() {
            if let Some((w, _)) = shapes::tab_resolve(&sub.loops, o.id, t) {
                let q = to_local(&i, w);
                let made = PartTabPt {
                    op: o.id,
                    s: t.s,
                    x: q[0],
                    y: q[1],
                };
                // one left as it was keeps its values too: the nearest to where it came back
                let far = |p: &&PartTabPt| (p.x - made.x).hypot(p.y - made.y);
                let own = (d.parts[k].tabs.iter())
                    .filter(|p| p.op == o.id && p.s == t.s && left_alone(o.id, t))
                    .min_by(|a, b| far(a).total_cmp(&far(b)));
                tabs.push(own.cloned().unwrap_or(made));
            }
        }
    }
    // tabs of an operation without a list of them are not in the session: they stay, and go on holding what they are on
    let unlisted = |ops: &[Operation], id| ops.iter().any(|o| o.id == id && o.p.tab_pts.is_none());
    let part = &mut d.parts[k];
    tabs.extend(part.tabs.iter().filter(|t| {
        unlisted(&opened.ops, t.op) && unlisted(&sub.ops, t.op) && loops.iter().any(|l| l.id == t.s)
    }));
    part.loops = loops;
    part.groups = groups;
    part.tabs = tabs;
    session::take_children(d, k, &i, &opened, sub);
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
    for (op, tabs) in &switched {
        let own = |id| id == i.part || sub.parts.iter().any(|p| p.id == id);
        even_tabs::place(d, *op, tabs, own);
    }
    d.oid = d.oid.max(sub.oid);
    d.layers = sub.layers.clone();
    d.active_layer = sub.active_layer;
    d.sid = d.sid.max(sub.sid);
    crate::sheets::plugs::from_session(d, sub, i.part, &i);
    // found by its id: definitions before it can be gone by now
    let empty = |p: &PartDef| p.id == i.part && p.loops.is_empty() && p.children.is_empty();
    if d.parts.iter().any(empty) {
        nesting::remove_definition(d, i.part);
        crate::arrays::prune(d);
    }
    Some(match before {
        Some(before) => {
            let kept = crate::cut_order::keep_edited(&before, d, i.part, &opened, sub);
            // what the key cannot say need not have changed anything; an order that changed in the editor was told of there
            let same = crate::cut_order::same_order;
            same(&before, d) || (kept && !same(&opened, sub))
        }
        None => true,
    })
}

/// What the canvas shows around an open Part while instance `inst` is edited as `sub`: the rest of the drawing (the top-level
/// shapes of `main`) and every other placement, of this Part (live, from `sub`) and of the others. What the edited instance
/// places itself is `sub`'s own shapes and groups, so it is left out.
pub fn session_ghosts(main: &ProjectData, inst: ObjectId, sub: &ProjectData) -> Vec<LoopData> {
    let mut now = main.clone();
    let _ = crate::sheets::plugs::boards_from_session(&mut now, sub);
    let _ = write_back(&mut now, inst, sub, Tabs::Leave);
    let shown = crate::expand::for_display(&now);
    // the opened instance and the groups made in the editor, which it shows itself
    let children = sub.parts.iter().flat_map(|p| &p.children);
    let own: HashSet<ObjectId> = (sub.instances.iter().chain(children))
        .map(|i| i.id)
        .chain([inst])
        .collect();
    let edited = |s: &crate::expand::ShapeRef| {
        s.instance == Some(inst) && s.cell.is_none() && s.within.is_some_and(|w| own.contains(&w))
    };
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
            .filter(|s| !edited(&s.source))
            .map(|s| s.geometry),
    );
    out
}

#[cfg(test)]
mod tests;
