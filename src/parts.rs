//! Linked Parts: a reusable design (`PartDef`, in local coordinates) placed as instances (`PartInstance`). The instances are cut
//! as copies of the Part's shapes (`expand::for_cutting`), so a change to the Part reaches every instance, and a duplicated,
//! arrayed or mirrored instance carries its operations, tabs and start points along.
//!
//! The placement rules (one encoding per placement, winding, start points, shape metadata) live here, and so do the edits that
//! make, copy, mirror, detach and break Parts. Every edit is a pure function of the project, run through `Document::edit`.
use crate::curve::Affine;
use crate::i18n::tr_f;
use crate::ids::{ObjectId, OperationId};
use crate::model::{LoopData, PartDef, PartInstance, PartTabPt, ProjectData, TabPt};
use crate::opkind::OpKind;
use crate::selection::Selection;
use crate::shapes::{self, S};
use std::collections::{BTreeSet, HashMap, HashSet};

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

/// The bounding box (mm) of an instance's shapes on the stock.
pub fn part_bbox(d: &ProjectData, inst: &PartInstance) -> Option<[f64; 4]> {
    let p = part_of(d, inst)?;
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
    d.instances
        .iter()
        .filter(|i| ids.contains(&i.id))
        .filter_map(|i| part_bbox(d, i))
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
}

/// The instances of each Part that are cut (not skipped).
fn cut_instances(d: &ProjectData, part: ObjectId) -> usize {
    d.instances
        .iter()
        .filter(|i| i.part == part && !i.skip)
        .count()
}

/// Make Part: moves the shapes `sel` (and the text or import groups they use) into a new Part centred at their joint bounding box
/// centre (rounded to 1/1000 mm, so the move is exact), places one instance there, and returns the instance's id. The shapes keep
/// their ids and operations; their manual tabs become the Part's tabs. Nothing happens when the selection is empty or locked.
pub fn make_part(d: &mut ProjectData, sel: &Selection, name: &str) -> Option<ObjectId> {
    if crate::why::make_part(d, sel).is_some() {
        return None;
    }
    let pos = crate::ids::positions(d, sel);
    let b = shapes::bbox_many(pos.iter().map(|&i| &d.loops[i]))?;
    let c = [
        ((b[0] + b[2]) / 2.0 * S).round() / S,
        ((b[1] + b[3]) / 2.0 * S).round() / S,
    ];
    let ci = [to_i(c[0]), to_i(c[1])];
    let moved: BTreeSet<ObjectId> = pos.iter().map(|&i| d.loops[i].id).collect();
    // the manual tabs on the shapes go into the Part, at their place relative to its origin
    let mut tabs = Vec::new();
    for o in d.ops.iter_mut() {
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        for t in v.iter().filter(|t| moved.contains(&t.s)) {
            if let Some((p, _)) = shapes::tab_resolve(&d.loops, o.id, t) {
                tabs.push(PartTabPt {
                    op: o.id,
                    s: t.s,
                    x: p[0] - c[0],
                    y: p[1] - c[1],
                });
            }
        }
        v.retain(|t| !moved.contains(&t.s));
    }
    let mut loops = Vec::with_capacity(pos.len());
    for &i in pos.iter().rev() {
        loops.push(d.loops.remove(i));
    }
    loops.reverse();
    for l in loops.iter_mut() {
        l.arr = None;
        // a native shape (CV2a) moves by its contour, or it would lose it (`ci` is on the µm grid, so this is exact)
        shapes::translate(l, -(ci[0] as f64) / S, -(ci[1] as f64) / S);
    }
    // a text or import group goes with its shapes; one that other shapes still use is copied
    let mut groups = Vec::new();
    let used: BTreeSet<i64> = loops.iter().filter_map(|l| l.grp).collect();
    for g in used {
        let Some(k) = d.groups.iter().position(|x| x.id == g) else {
            continue;
        };
        let mut grp = if d.loops.iter().any(|l| l.grp == Some(g)) {
            d.groups[k].clone()
        } else {
            d.groups.remove(k)
        };
        // a text that follows a path keeps it beside its letters, in the Part's coordinates
        if let Some(t) = grp.text.as_mut() {
            for q in t.path.iter_mut() {
                *q = [q[0] - c[0], q[1] - c[1]];
            }
        }
        groups.push(grp);
    }
    let name = if name.trim().is_empty() {
        tr_f("Part {n}", &[("n", &(d.parts.len() + 1))])
    } else {
        name.trim().to_string()
    };
    d.parts.push(PartDef {
        id: ObjectId::NONE,
        name,
        loops,
        groups,
        tabs,
    });
    let part = crate::ids::fresh(d);
    if let Some(p) = d.parts.last_mut() {
        p.id = part;
    }
    d.instances.push(PartInstance {
        id: ObjectId::NONE,
        part,
        x: c[0],
        y: c[1],
        ..PartInstance::default()
    });
    let inst = crate::ids::fresh(d);
    if let Some(i) = d.instances.last_mut() {
        i.id = inst;
    }
    crate::arrays::prune(d);
    Some(inst)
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
/// instances then place. Operations stay attached. Returns the new Part's id; nothing happens when the instances place different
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
    }
    crate::flute::copied_by(&mut d.ops, &map);
    for i in d.instances.iter_mut().filter(|i| ids.contains(&i.id)) {
        i.part = id;
    }
    Some(id)
}

/// Break into shapes: replaces instance `id` with its placed shapes as top-level shapes of their own (fresh ids), turns its Part's
/// active manual tabs into tabs on them, and copies the Part's groups with fresh ids (a text on a mirrored instance becomes plain
/// outlines, since its letters read backwards; on an unmirrored one its path moves with it). A Part left without instances goes.
/// Returns the new shapes' ids.
pub fn break_into_shapes(d: &mut ProjectData, id: ObjectId) -> Vec<ObjectId> {
    let Some(inst) = instance(d, id).cloned() else {
        return vec![];
    };
    let Some(part) = part_of(d, &inst).cloned() else {
        return vec![];
    };
    let mut gmap: HashMap<i64, i64> = HashMap::new();
    for g in &part.groups {
        let mut g = g.clone();
        let nid = d.groups.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        gmap.insert(g.id, nid);
        g.id = nid;
        g.locked = false;
        if inst.mirror {
            g.text = None;
        } else if let Some(t) = g.text.as_mut() {
            for q in t.path.iter_mut() {
                *q = to_world(&inst, *q);
            }
        }
        d.groups.push(g);
    }
    let mut gc = shapes::GroupCopies::new(&d.loops);
    let mut map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut out = Vec::with_capacity(part.loops.len());
    for pl in &part.loops {
        let mut l = shape_world(&inst, pl);
        gc.apply(&mut l);
        l.grp = pl.grp.and_then(|g| gmap.get(&g).copied());
        d.loops.push(l);
        let n = crate::ids::fresh(d);
        if let Some(l) = d.loops.last_mut() {
            l.id = n;
        }
        map.insert(pl.id, n);
        out.push(n);
    }
    crate::flute::copied_by(&mut d.ops, &map);
    for o in d.ops.iter_mut() {
        if !o.p.tabs {
            continue;
        }
        let Some(v) = o.p.tab_pts.as_mut() else {
            continue;
        };
        for t in part.tabs.iter().filter(|t| t.op == o.id) {
            let Some(&s) = map.get(&t.s) else { continue };
            if let Some(a) = shapes::tab_anchor(&d.loops, s, to_world(&inst, [t.x, t.y])) {
                v.push(a);
            }
        }
    }
    d.instances.retain(|i| i.id != id);
    cleanup_orphans(d);
    crate::arrays::prune(d);
    out
}

/// Removes the Parts no instance places.
pub fn cleanup_orphans(d: &mut ProjectData) {
    let used: HashSet<ObjectId> = d.instances.iter().map(|i| i.part).collect();
    d.parts.retain(|p| used.contains(&p.id));
}

/// Makes the Part references point at something that exists (after undo, redo or a deleted operation): instances of a Part that
/// is gone go, a Part's shapes lose operations that are gone (`ops` are the project's operation ids), its tabs on shapes or
/// operations that are gone (or no longer linked) go, and Parts without instances go.
pub fn repair_refs(d: &mut ProjectData, ops: &[OperationId]) {
    let parts: HashSet<ObjectId> = d.parts.iter().map(|p| p.id).collect();
    d.instances.retain(|i| parts.contains(&i.part));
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
    for o in d
        .ops
        .iter()
        .filter(|o| matches!(o.p.kind, OpKind::Inlay | OpKind::Plug))
    {
        let op = crate::objects::operation_name(o);
        if let Some(p) = d
            .parts
            .iter()
            .find(|p| p.loops.iter().any(|l| d.op_cuts(o, l)) && cut_instances(d, p.id) > 1)
        {
            out.push(tr_f("{op}: inlay on part '{part}' ({n} instances): break the instances into shapes first (right-click → Break into shapes).",
                &[("op", &op), ("part", &p.name), ("n", &cut_instances(d, p.id))]));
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
    let in_part = d
        .parts
        .iter()
        .any(|p| p.loops.iter().any(|l| sel.contains(&l.id)) && cut_instances(d, p.id) > 1);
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
        (Some(a), Some(b)) => Some([
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]),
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

/// The instance under the point `p` (mm), within `tol`: the instance whose drawn shape (`expand::for_display`) is nearest, a live-array
/// copy of an instance picking its original. Hidden instances are not drawn, so not picked.
pub fn pick_instance(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<ObjectId> {
    pick_feature(d, p, tol).map(|(_, i)| i)
}

/// The instances inside (or, with `touch`, touching) the box `r` (mm), hidden and locked ones left out.
pub fn instances_in_box(d: &ProjectData, r: [f64; 4], touch: bool) -> Vec<ObjectId> {
    d.instances
        .iter()
        .filter(|i| !i.hide && !i.lock)
        .filter(|i| {
            part_of(d, i).is_some_and(|p| {
                let placed: Vec<LoopData> = p.loops.iter().map(|l| shape_world(i, l)).collect();
                if touch {
                    placed.iter().any(|l| shapes::touches_box(l, r))
                } else {
                    !placed.is_empty() && placed.iter().all(|l| shapes::inside_box(l, r))
                }
            })
        })
        .map(|i| i.id)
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
    Some(s)
}

/// Writes the edited project `sub` (from [`edit_session`] for instance `inst`) back: the Part's shapes, groups and tabs, in its own
/// coordinates, then the operations and layers (the project's own manual tabs kept). A Part left with no shape goes with its
/// instances. False when the instance is gone.
pub fn commit_session(d: &mut ProjectData, inst: ObjectId, sub: &ProjectData) -> bool {
    let Some(i) = instance(d, inst).cloned() else {
        return false;
    };
    let Some(k) = d.parts.iter().position(|p| p.id == i.part) else {
        return false;
    };
    let loops: Vec<LoopData> = sub
        .loops
        .iter()
        .map(|l| {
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
    if d.parts[k].loops.is_empty() {
        let id = d.parts[k].id;
        d.instances.retain(|x| x.part != id);
        cleanup_orphans(d);
        crate::arrays::prune(d);
    }
    true
}

/// What the canvas shows around an open Part while instance `inst` is edited as `sub`: the rest of the drawing (the top-level
/// shapes of `main`) and every other placement, of this Part (live, from `sub`) and of the others. The edited instance itself is
/// `sub`'s own shapes, so it is left out.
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
            .filter(|s| !(s.source.instance == Some(inst) && s.source.cell.is_none()))
            .map(|s| s.geometry),
    );
    out
}

// ---------- Part features in the Operations step ----------

/// Conservative world-space AABB for a Part's local bounding box under `inst`, padded by 0.002 mm
/// to strictly enclose 1/1000 mm integer rounding in `shape_world`. (A native shape's placed points are derived again and
/// can differ by a few µm more; only pick pruning reads this box.)
fn inst_world_aabb(inst: &PartInstance, local_bb: [f64; 4]) -> [f64; 4] {
    let (s, c) = inst.rot_deg.to_radians().sin_cos();
    let corners = [
        [local_bb[0], local_bb[1]],
        [local_bb[2], local_bb[1]],
        [local_bb[2], local_bb[3]],
        [local_bb[0], local_bb[3]],
    ];
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for [lx, ly] in corners {
        let x = if inst.mirror { -lx } else { lx };
        let wx = inst.x + x * c - ly * s;
        let wy = inst.y + x * s + ly * c;
        x0 = x0.min(wx);
        x1 = x1.max(wx);
        y0 = y0.min(wy);
        y1 = y1.max(wy);
    }
    [x0 - 0.002, y0 - 0.002, x1 + 0.002, y1 + 0.002]
}

#[inline]
fn point_to_aabb_dist_sq(p: [f64; 2], b: [f64; 4]) -> f64 {
    let dx = if p[0] < b[0] {
        b[0] - p[0]
    } else if p[0] > b[2] {
        p[0] - b[2]
    } else {
        0.0
    };
    let dy = if p[1] < b[1] {
        b[1] - p[1]
    } else if p[1] > b[3] {
        p[1] - b[3]
    } else {
        0.0
    };
    dx * dx + dy * dy
}

/// The feature under the point `p` (mm), within `tol`: the Part shape's id and the instance it was picked on, from what is drawn
/// (`expand::for_display`). A live-array copy of an instance picks on its original.
pub fn pick_feature(d: &ProjectData, p: [f64; 2], tol: f64) -> Option<(ObjectId, ObjectId)> {
    if d.instances.is_empty() || !p[0].is_finite() || !p[1].is_finite() {
        return None;
    }
    let local_bbs: Vec<(ObjectId, Option<[f64; 4]>)> = d
        .parts
        .iter()
        .map(|part| {
            let bb = shapes::bbox_many(part.loops.iter().filter(|l| !d.shape_hidden(l)));
            (part.id, bb)
        })
        .collect();
    let part_local_bb = |pid: ObjectId| {
        local_bbs
            .iter()
            .find(|(id, _)| *id == pid)
            .and_then(|(_, b)| *b)
    };

    let arrayed;
    let placed: Vec<(&PartInstance, &PartDef, [f64; 4])> = if d.arrays.is_empty() {
        d.instances
            .iter()
            .filter(|i| !i.hide)
            .filter_map(|i| {
                let part = part_of(d, i)?;
                let lbb = part_local_bb(part.id)?;
                Some((i, part, inst_world_aabb(i, lbb)))
            })
            .collect()
    } else {
        arrayed = crate::expand::placements(d);
        arrayed
            .iter()
            .filter(|(i, _)| !i.hide)
            .filter_map(|(i, _)| {
                let part = part_of(d, i)?;
                let lbb = part_local_bb(part.id)?;
                Some((i, part, inst_world_aabb(i, lbb)))
            })
            .collect()
    };
    if placed.is_empty() {
        return None;
    }

    let prune_tol = tol.is_finite() && p[0].abs().max(p[1].abs()) < 1e100;
    let mut best_edge: Option<(ObjectId, ObjectId, f64)> = None;
    if !(prune_tol && tol < 0.0) {
        for &(inst, part, wb) in &placed {
            if prune_tol {
                let limit = best_edge.map_or(tol, |(_, _, bd)| bd);
                if point_to_aabb_dist_sq(p, wb) > limit * limit + 1e-9 {
                    continue;
                }
            }
            for pl in part.loops.iter().filter(|l| !d.shape_hidden(l)) {
                let w = shape_world(inst, pl);
                let dist = shapes::dist_to_loop(&w, p);
                if dist <= tol && best_edge.is_none_or(|(_, _, bd)| dist < bd) {
                    best_edge = Some((pl.id, inst.id, dist));
                }
            }
        }
    }
    if let Some((shape_id, inst_id, _)) = best_edge {
        return Some((shape_id, inst_id));
    }

    let mut best_inner: Option<(ObjectId, ObjectId, f64)> = None;
    for &(inst, part, wb) in &placed {
        if p[0] < wb[0] || p[0] > wb[2] || p[1] < wb[1] || p[1] > wb[3] {
            continue;
        }
        for pl in part
            .loops
            .iter()
            .filter(|l| l.closed() && !d.shape_hidden(l))
        {
            let w = shape_world(inst, pl);
            let Some(b) = shapes::bbox(&w) else { continue };
            if p[0] < b[0] || p[0] > b[2] || p[1] < b[1] || p[1] > b[3] {
                continue;
            }
            let area = (b[2] - b[0]) * (b[3] - b[1]);
            if best_inner.is_some_and(|(_, _, a)| area >= a) {
                continue;
            }
            if shapes::point_in_loop(&w, p) {
                best_inner = Some((pl.id, inst.id, area));
            }
        }
    }
    best_inner.map(|(shape_id, inst_id, _)| (shape_id, inst_id))
}

/// The features (Part shape ids) placed inside (or, with `touch`, touching) the box `r` on any shown instance.
pub fn features_in_box(d: &ProjectData, r: [f64; 4], touch: bool) -> Vec<ObjectId> {
    let mut out = BTreeSet::new();
    for i in d.instances.iter().filter(|i| !i.hide) {
        let Some(p) = part_of(d, i) else { continue };
        for l in p.loops.iter().filter(|l| !d.shape_hidden(l)) {
            let w = shape_world(i, l);
            if if touch {
                shapes::touches_box(&w, r)
            } else {
                shapes::inside_box(&w, r)
            } {
                out.insert(l.id);
            }
        }
    }
    out.into_iter().collect()
}

/// The Part shapes an operation edit reaches: the Part shapes in `sel`, and every shape of the Part of an instance in `sel`.
pub fn feature_ids(d: &ProjectData, sel: &Selection) -> Selection {
    let whole: Selection = d
        .instances
        .iter()
        .filter(|i| sel.contains(&i.id))
        .map(|i| i.part)
        .collect();
    let whole = &whole;
    d.parts
        .iter()
        .flat_map(|p| {
            p.loops
                .iter()
                .filter(move |l| whole.contains(&p.id) || sel.contains(&l.id))
                .map(|l| l.id)
        })
        .collect()
}

/// How many placements a feature has: the instances of its Part (`None` when `shape` is not a Part shape).
pub fn feature_instances(d: &ProjectData, shape: ObjectId) -> Option<usize> {
    let p = part_of_shape(d, shape)?;
    Some(d.instances.iter().filter(|i| i.part == p.id).count())
}

/// What the status bar says of a selection that holds features of placed Parts: "Part feature · 3 instances", or "2 part features ·
/// 3 instances" (the instances of the Parts they belong to). `None` when the selection holds none.
pub fn feature_label(d: &ProjectData, sel: &Selection) -> Option<String> {
    use crate::i18n::tr_nf;
    let picked: Vec<u64> = d
        .parts
        .iter()
        .filter(|p| p.loops.iter().any(|l| sel.contains(&l.id)))
        .map(|p| p.id.get())
        .collect();
    if picked.is_empty() {
        return None;
    }
    let k = d
        .parts
        .iter()
        .flat_map(|p| p.loops.iter())
        .filter(|l| sel.contains(&l.id))
        .count();
    let n = d
        .instances
        .iter()
        .filter(|i| picked.contains(&i.part.get()))
        .count();
    Some(if k == 1 {
        tr_nf(
            n as u64,
            "Part feature · {n} instance",
            "Part feature · {n} instances",
            &[],
        )
    } else {
        tr_nf(
            n as u64,
            "{k} part features · {n} instance",
            "{k} part features · {n} instances",
            &[("k", &k)],
        )
    })
}

/// The Part shape `shape` as instance `inst` places it.
pub fn feature_world(d: &ProjectData, shape: ObjectId, inst: ObjectId) -> Option<LoopData> {
    let i = instance(d, inst)?;
    let l = part_of(d, i)?.loops.iter().find(|l| l.id == shape)?;
    Some(shape_world(i, l))
}

/// Where the start point of Part shape `shape` goes when the pointer `w` (mm) meets it on instance `inst`: the Part and
/// the fraction of the outline, the point brought into the Part's coordinates. `None` when it is there already.
pub fn feature_start_at(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<(ObjectId, f64)> {
    let i = instance(d, inst)?;
    let p = part_of(d, i)?;
    let l = p.loops.iter().find(|l| l.id == shape)?;
    let (f, _) = shapes::fraction_at(l, to_local(i, w))?;
    (!l.start.is_some_and(|s| (s - f).abs() < 1e-6)).then_some((p.id, f))
}

/// Sets the start point of Part shape `shape` where the pointer `w` (mm) meets it on instance `inst`
/// ([`feature_start_at`]), so every instance starts at the same place of its outline. True when changed.
pub fn set_feature_start(
    d: &mut ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> bool {
    let Some((part, f)) = feature_start_at(d, shape, inst, w) else {
        return false;
    };
    for l in d
        .parts
        .iter_mut()
        .filter(|p| p.id == part)
        .flat_map(|p| p.loops.iter_mut())
        .filter(|l| l.id == shape)
    {
        l.start = Some(f);
    }
    true
}

/// Puts the start point of Part shape `shape` back to automatic. True when changed.
pub fn reset_feature_start(d: &mut ProjectData, shape: ObjectId) -> bool {
    d.parts
        .iter_mut()
        .flat_map(|p| p.loops.iter_mut())
        .find(|l| l.id == shape)
        .is_some_and(|l| l.start.take().is_some())
}

/// A manual tab of a Part, where one placement shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedTab {
    pub part: ObjectId,
    /// Index into the Part's `tabs`.
    pub index: usize,
    pub instance: ObjectId,
    pub at: [f64; 2],
}

/// Every manual tab of operation `op` on Part shapes, on every shown instance.
pub fn placed_tabs(d: &ProjectData, op: OperationId) -> Vec<PlacedTab> {
    let mut out = vec![];
    for i in d.instances.iter().filter(|i| !i.hide) {
        let Some(p) = part_of(d, i) else { continue };
        for (index, t) in p.tabs.iter().enumerate().filter(|(_, t)| t.op == op) {
            let Some(l) = p
                .loops
                .iter()
                .find(|l| l.id == t.s && l.uses_operation(op) && l.closed())
            else {
                continue;
            };
            if let Some((q, _, _)) =
                shapes::nearest_on_loop(&shape_world(i, l), to_world(i, [t.x, t.y]))
            {
                out.push(PlacedTab {
                    part: p.id,
                    index,
                    instance: i.id,
                    at: q,
                });
            }
        }
    }
    out
}

/// The closed Part shape of operation `op` nearest to `w` on a shown instance: (shape, instance, point on it, distance).
pub fn nearest_feature(
    d: &ProjectData,
    op: OperationId,
    w: [f64; 2],
) -> Option<(ObjectId, ObjectId, [f64; 2], f64)> {
    d.instances
        .iter()
        .filter(|i| !i.hide)
        .filter_map(|i| part_of(d, i).map(|p| (i, p)))
        .flat_map(|(i, p)| {
            p.loops
                .iter()
                .filter(|l| l.uses_operation(op) && l.closed() && l.pt.is_none())
                .filter_map(move |l| {
                    shapes::nearest_on_loop(&shape_world(i, l), w)
                        .map(|(q, dist, _)| (l.id, i.id, q, dist))
                })
        })
        .min_by(|a, b| a.3.total_cmp(&b.3))
}

/// The local point of `shape` (of the Part instance `inst` places) nearest to world point `w`.
fn local_on(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<(ObjectId, [f64; 2])> {
    let i = instance(d, inst)?;
    let p = part_of(d, i)?;
    let l = p.loops.iter().find(|l| l.id == shape)?;
    shapes::nearest_on_loop(l, to_local(i, w)).map(|(q, _, _)| (p.id, q))
}

/// Adds a manual tab of operation `op` on Part shape `shape` where `w` meets it on instance `inst`: every instance gets it.
pub fn add_part_tab(
    d: &mut ProjectData,
    op: OperationId,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> bool {
    let Some((part, q)) = local_on(d, shape, inst, w) else {
        return false;
    };
    let Some(p) = d.parts.iter_mut().find(|p| p.id == part) else {
        return false;
    };
    p.tabs.push(PartTabPt {
        op,
        s: shape,
        x: q[0],
        y: q[1],
    });
    true
}

/// Moves tab `index` of Part `part` to where `w` meets Part shape `shape` on instance `inst`.
pub fn move_part_tab(
    d: &mut ProjectData,
    part: ObjectId,
    index: usize,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> bool {
    let Some((p_id, q)) = local_on(d, shape, inst, w) else {
        return false;
    };
    if p_id != part {
        return false;
    }
    let Some(t) = d
        .parts
        .iter_mut()
        .find(|p| p.id == part)
        .and_then(|p| p.tabs.get_mut(index))
    else {
        return false;
    };
    if (t.x - q[0]).abs() < 1e-9 && (t.y - q[1]).abs() < 1e-9 && t.s == shape {
        return false;
    }
    *t = PartTabPt {
        op: t.op,
        s: shape,
        x: q[0],
        y: q[1],
    };
    true
}

/// Removes tab `index` of Part `part`.
pub fn remove_part_tab(d: &mut ProjectData, part: ObjectId, index: usize) -> bool {
    d.parts.iter_mut().find(|p| p.id == part).is_some_and(|p| {
        if index < p.tabs.len() {
            p.tabs.remove(index);
            true
        } else {
            false
        }
    })
}

/// The manual tabs of operation `op` that the Parts hold (one per tab, not per placement).
pub fn part_tab_count(d: &ProjectData, op: OperationId) -> usize {
    d.parts
        .iter()
        .flat_map(|p| &p.tabs)
        .filter(|t| t.op == op)
        .count()
}

/// Starts manual tabs of operation `op` on the Parts' shapes: `n` evenly spaced tabs on each closed shape the operation cuts, in the
/// Part's own coordinates (as `shapes::auto_tabs` does for top-level shapes). True when one was added.
pub fn seed_part_tabs(d: &mut ProjectData, op: OperationId, n: usize) -> bool {
    let mut changed = false;
    for p in &mut d.parts {
        let new: Vec<PartTabPt> = p
            .loops
            .iter()
            .filter(|l| l.uses_operation(op) && l.closed() && l.pt.is_none())
            .flat_map(|l| {
                shapes::auto_tab_points(std::slice::from_ref(l), op, n)
                    .into_iter()
                    .map(move |q| PartTabPt {
                        op,
                        s: l.id,
                        x: q[0],
                        y: q[1],
                    })
            })
            .collect();
        changed |= !new.is_empty();
        p.tabs.extend(new);
    }
    changed
}

/// Removes every manual tab of operation `op` that the Parts hold. True when one was removed.
pub fn clear_part_tabs(d: &mut ProjectData, op: OperationId) -> bool {
    let mut changed = false;
    for p in &mut d.parts {
        let n = p.tabs.len();
        p.tabs.retain(|t| t.op != op);
        changed |= n != p.tabs.len();
    }
    changed
}

#[cfg(test)]
mod tests;
