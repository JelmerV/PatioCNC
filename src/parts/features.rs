//! The features of placed Parts in the Operations step: a Part's own shapes, picked, labelled, started and given tabs through the
//! instance they are seen on. An instance is always the top-level one; the Part can be nested in the one it places, also more than
//! once, and then the placement nearest to the pointer counts.
use super::*;

/// The features (Part shape ids) placed inside (or, with `touch`, touching) the box `r` on any shown instance; a locked one
/// (`locks::left_by_box`) is left out.
pub fn features_in_box(d: &ProjectData, r: [f64; 4], touch: bool) -> Vec<ObjectId> {
    let mut out = BTreeSet::new();
    let defs = Defs::new(d);
    let left = crate::locks::left_by_box(d);
    let shown = |i: &&PartInstance| !i.hide && !left(i);
    for i in d.instances.iter().filter(shown) {
        for level in defs.levels(i).iter().filter(|l| !l.place.hide) {
            for l in level.part.loops.iter().filter(|l| !d.shape_hidden(l)) {
                let w = shape_world(&level.place, l);
                if if touch {
                    shapes::touches_box(&w, r)
                } else {
                    shapes::inside_box(&w, r)
                } {
                    out.insert(l.id);
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The Part shapes an operation edit reaches: the Part shapes in `sel`, and every shape of the Part of an instance in `sel`,
/// those of the groups nested in it included.
pub fn feature_ids(d: &ProjectData, sel: &Selection) -> Selection {
    let selected = d.instances.iter().filter(|i| sel.contains(&i.id));
    let whole = &nesting::reachable_from(d, selected.map(|i| i.part));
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

/// The manual tabs the Parts hold for the last operation, on the shapes `sel` reaches, for the new operation `op` that starts with its
/// settings: by the Part's place in the list. None when that operation has no manual tabs.
pub(crate) fn tabs_for_new(
    d: &ProjectData,
    sel: &Selection,
    op: OperationId,
) -> Vec<(usize, Vec<PartTabPt>)> {
    let last = d.ops.iter().rev().find(|o| o.id != op);
    let Some(last) = last.filter(|o| o.p.tab_pts.is_some()) else {
        return vec![];
    };
    let features = feature_ids(d, sel);
    let of = |p: &PartDef| -> Vec<PartTabPt> {
        let mine = p.tabs.iter();
        mine.filter(|t| t.op == last.id && features.contains(&t.s))
            .map(|t| PartTabPt { op, ..*t })
            .collect()
    };
    (d.parts.iter().map(of).enumerate())
        .filter(|(_, tabs)| !tabs.is_empty())
        .collect()
}

/// How many placements a feature has: the instances of its Part, nested ones once per place (`None` when `shape` is not a Part shape).
pub fn feature_instances(d: &ProjectData, shape: ObjectId) -> Option<usize> {
    let p = part_of_shape(d, shape)?;
    let counts = nesting::placed_counts(d, |_| true);
    Some(counts.get(&p.id).copied().unwrap_or(0))
}

/// What the status bar says of a selection that holds features of placed Parts: "Part feature · 3 instances", or "2 part features ·
/// 3 instances" (the instances of the Parts they belong to). `None` when the selection holds none.
pub fn feature_label(d: &ProjectData, sel: &Selection) -> Option<String> {
    use crate::i18n::tr_nf;
    let picked: Vec<ObjectId> = d
        .parts
        .iter()
        .filter(|p| p.loops.iter().any(|l| sel.contains(&l.id)))
        .map(|p| p.id)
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
    let counts = nesting::placed_counts(d, |_| true);
    let n: usize = picked.iter().filter_map(|p| counts.get(p)).sum();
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

/// Every placement of Part shape `shape` through instance `inst`, shown ones first: the placement, the Part and its shape.
fn placements_of(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
) -> Vec<(PartInstance, &PartDef, &LoopData)> {
    let Some(i) = instance(d, inst) else {
        return vec![];
    };
    let mut out: Vec<_> = Defs::new(d)
        .levels(i)
        .into_iter()
        .filter_map(|l| {
            let own = l.part.loops.iter().find(|s| s.id == shape)?;
            Some((l.place.into_owned(), l.part, own))
        })
        .collect();
    out.sort_by_key(|(place, ..)| place.hide);
    out
}

/// The one of [`placements_of`] whose outline is nearest to `w`.
fn placement_near(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<(PartInstance, &PartDef, &LoopData)> {
    let mut all = placements_of(d, shape, inst);
    if all.len() > 1 {
        all.sort_by_cached_key(|(place, _, l)| {
            let dist = shapes::nearest_on_loop(&shape_world(place, l), w);
            // whole 1/1000 mm: a key has to be ordered
            (place.hide, dist.map_or(i64::MAX, |(_, dist, _)| to_i(dist)))
        });
    }
    all.into_iter().next()
}

/// The Part shape `shape` as instance `inst` places it (the first place, when it is nested in it more than once).
pub fn feature_world(d: &ProjectData, shape: ObjectId, inst: ObjectId) -> Option<LoopData> {
    let (place, _, l) = placements_of(d, shape, inst).into_iter().next()?;
    Some(shape_world(&place, l))
}

/// [`feature_world`], where it lies nearest to `w` (mm).
pub fn feature_world_near(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<LoopData> {
    let (place, _, l) = placement_near(d, shape, inst, w)?;
    Some(shape_world(&place, l))
}

/// An instance that shows Part shape `shape`: `prefer` when it does, else the first one.
pub fn feature_instance(
    d: &ProjectData,
    shape: ObjectId,
    prefer: Option<ObjectId>,
) -> Option<ObjectId> {
    let part = part_of_shape(d, shape)?.id;
    let defs = Defs::new(d);
    let shows = |i: &&PartInstance| {
        !i.hide
            && defs
                .levels(i)
                .iter()
                .any(|l| l.part.id == part && !l.place.hide)
    };
    prefer
        .and_then(|k| instance(d, k))
        .filter(shows)
        .or_else(|| d.instances.iter().find(shows))
        .map(|i| i.id)
}

/// Where the start point of Part shape `shape` goes when the pointer `w` (mm) meets it on instance `inst`: the Part and
/// the fraction of the outline, the point brought into the Part's coordinates. `None` when it is there already.
pub fn feature_start_at(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<(ObjectId, f64)> {
    let (place, p, l) = placement_near(d, shape, inst, w)?;
    let (f, _) = shapes::fraction_at(l, to_local(&place, w))?;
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
    let defs = Defs::new(d);
    for i in d.instances.iter().filter(|i| !i.hide) {
        for level in defs.levels(i).iter().filter(|l| !l.place.hide) {
            let p = level.part;
            for (index, t) in p.tabs.iter().enumerate().filter(|(_, t)| t.op == op) {
                let Some(l) = p
                    .loops
                    .iter()
                    .find(|l| l.id == t.s && l.uses_operation(op) && l.closed())
                else {
                    continue;
                };
                let at = to_world(&level.place, [t.x, t.y]);
                if let Some((q, _, _)) = shapes::nearest_on_loop(&shape_world(&level.place, l), at)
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
    }
    out
}

/// The closed Part shape of operation `op` nearest to `w` on a shown instance: (shape, instance, point on it, distance).
pub fn nearest_feature(
    d: &ProjectData,
    op: OperationId,
    w: [f64; 2],
) -> Option<(ObjectId, ObjectId, [f64; 2], f64)> {
    let defs = Defs::new(d);
    let mut best: Option<(ObjectId, ObjectId, [f64; 2], f64)> = None;
    for i in d.instances.iter().filter(|i| !i.hide) {
        for level in defs.levels(i).iter().filter(|l| !l.place.hide) {
            for l in &level.part.loops {
                if !(l.uses_operation(op) && l.closed() && l.pt.is_none()) {
                    continue;
                }
                if let Some((q, dist, _)) =
                    shapes::nearest_on_loop(&shape_world(&level.place, l), w)
                {
                    if best.is_none_or(|b| dist.total_cmp(&b.3).is_lt()) {
                        best = Some((l.id, i.id, q, dist));
                    }
                }
            }
        }
    }
    best
}

/// The local point of Part shape `shape`, seen on instance `inst`, nearest to world point `w`.
fn local_on(
    d: &ProjectData,
    shape: ObjectId,
    inst: ObjectId,
    w: [f64; 2],
) -> Option<(ObjectId, [f64; 2])> {
    let (place, p, l) = placement_near(d, shape, inst, w)?;
    shapes::nearest_on_loop(l, to_local(&place, w)).map(|(q, _, _)| (p.id, q))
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
