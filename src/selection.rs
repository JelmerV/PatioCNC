//! What a click or a command on a shape really applies to: a placed text, the outlines of a linked feature and a
//! user group (Edit > Group) are selected, moved and copied as one unit. Pure functions of the project, so the rules are tested here and the
//! window only calls them. Selections are sets of shape ids (`LoopData::id`), not list positions.
use crate::ids::LayerId;
use crate::ids::ObjectId;
use crate::model::ProjectData;
use crate::shapes::GroupCopies;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The selected objects: shapes, Part shapes and Part instances, by id (`ids::all_ids`). Never an expanded (synthetic) id.
pub type Selection = BTreeSet<ObjectId>;

/// What a selected id stands for. Shapes, Parts' shapes and instances share one id space (`ids::all_ids`), so the selection
/// (`Document::selection`) holds plain ids and the kind of each follows from the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SelItem {
    /// A top-level shape, by id.
    Shape(ObjectId),
    /// A whole placed instance, by id: Design, and Operations with Arrange on.
    Instance(ObjectId),
    /// A shape inside a Part, by the Part's and the shape's ids: Operations picking and in-place Part editing.
    PartShape { part: ObjectId, shape: ObjectId },
}

impl SelItem {
    /// The id the selection holds for it.
    pub fn id(self) -> ObjectId {
        match self {
            SelItem::Shape(id) | SelItem::Instance(id) => id,
            SelItem::PartShape { shape, .. } => shape,
        }
    }
}

/// What the selected id `id` stands for, or `None` when nothing in the project has it.
pub fn item(d: &ProjectData, id: ObjectId) -> Option<SelItem> {
    if d.loops.iter().any(|l| l.id == id) {
        return Some(SelItem::Shape(id));
    }
    if d.instances.iter().any(|i| i.id == id) {
        return Some(SelItem::Instance(id));
    }
    d.parts
        .iter()
        .find(|p| p.loops.iter().any(|l| l.id == id))
        .map(|p| SelItem::PartShape {
            part: p.id,
            shape: id,
        })
}

/// The items of a selection, in id order; ids nothing has are left out.
pub fn items(d: &ProjectData, sel: &Selection) -> Vec<SelItem> {
    sel.iter().filter_map(|&id| item(d, id)).collect()
}

/// The operation (its index, `Move::op`) whose cut passes nearest to `p` seen from above, within `tol` mm, with the distance. Of cuts
/// that lie on each other the last operation's, which is drawn over the others. Rapids and straight plunges are not looked at.
pub fn pick_cut(moves: &[crate::moves::Move], p: [f64; 2], tol: f64) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for m in moves.iter().filter(|m| m.cut) {
        let reach = best.map_or(tol, |(_, d)| d) + 1e-6;
        let (a, b) = ([m.from[0], m.from[1]], [m.to[0], m.to[1]]);
        // a program has up to millions of moves: most are nowhere near, which the box tells without a distance
        let far = |i: usize| p[i] < a[i].min(b[i]) - reach || p[i] > a[i].max(b[i]) + reach;
        if a == b || far(0) || far(1) {
            continue;
        }
        let d = crate::shapes::seg_dist(p, a, b);
        if d <= reach && d <= tol {
            // nearly as near is on top of it, so a later operation takes over and the distance stays the smaller one
            best = Some((m.op, best.map_or(d, |(_, was)| d.min(was))));
        }
    }
    best
}

/// What a click on the drawing takes when an outline and a cut are both near it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeOrCut {
    Shape,
    Cut,
}

/// The nearer of an outline at `shape` mm and a cut at `cut` mm from a click, where less than `same` mm is no difference: a cut that
/// runs on its outline (an engraving). The click then means the operation, unless one is `open`: its shapes are being picked.
pub fn shape_or_cut(shape: f64, cut: f64, same: f64, open: bool) -> ShapeOrCut {
    if cut + same < shape || (!open && cut <= shape + same) {
        ShapeOrCut::Cut
    } else {
        ShapeOrCut::Shape
    }
}

fn loops_of<'a>(
    d: &'a ProjectData,
    sel: &'a Selection,
) -> impl Iterator<Item = &'a crate::model::LoopData> + 'a {
    d.loops.iter().filter(|l| sel.contains(&l.id))
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Membership {
    Text(i64),
    Group(i64),
}

/// Index of the links that join shapes into selection units.
pub(crate) struct Units {
    memberships: HashMap<ObjectId, Vec<Membership>>,
    members: HashMap<Membership, Vec<ObjectId>>,
}

impl Units {
    pub(crate) fn new(d: &ProjectData) -> Self {
        let texts: HashSet<_> = d
            .groups
            .iter()
            .filter(|g| g.text.is_some() || g.linked.is_some())
            .map(|g| g.id)
            .collect();
        let mut units = Self {
            memberships: HashMap::new(),
            members: HashMap::new(),
        };
        for l in &d.loops {
            let text = l.grp.filter(|g| texts.contains(g)).map(Membership::Text);
            let group = l.ug.map(Membership::Group);
            for membership in text.into_iter().chain(group) {
                units.memberships.entry(l.id).or_default().push(membership);
                units.members.entry(membership).or_default().push(l.id);
            }
        }
        units
    }

    pub(crate) fn resolve(&self, seed: &[ObjectId]) -> Vec<ObjectId> {
        if let [id] = seed {
            if !self.memberships.contains_key(id) {
                return vec![*id];
            }
        }
        let mut queue: Vec<_> = seed.to_vec();
        let mut shapes: BTreeSet<_> = queue.iter().copied().collect();
        let mut visited = HashSet::new();
        while let Some(id) = queue.pop() {
            for &membership in self.memberships.get(&id).into_iter().flatten() {
                if visited.insert(membership) {
                    queue.extend(
                        self.members[&membership]
                            .iter()
                            .copied()
                            .filter(|id| shapes.insert(*id)),
                    );
                }
            }
        }
        shapes.into_iter().collect()
    }
}

/// The shapes of `seed` plus everything that belongs with them (user groups, placed text and linked features).
pub fn unit_of(d: &ProjectData, seed: &[ObjectId]) -> Vec<ObjectId> {
    if let [id] = seed {
        let grouped = d.loops.iter().find(|l| l.id == *id).is_some_and(|l| {
            l.ug.is_some()
                || l.grp.is_some_and(|id| {
                    d.groups
                        .iter()
                        .any(|g| g.id == id && (g.text.is_some() || g.linked.is_some()))
                })
        });
        if !grouped {
            return vec![*id];
        }
    }
    Units::new(d).resolve(seed)
}

/// The units of a selection as they move (Align to each other, Distribute, Nest): a linked result goes in one unit
/// with those of its sources that are in the selection, because it is made from them and follows where they go.
/// Units keep the order of their first appearance in `units`.
pub fn join_linked(d: &ProjectData, units: Vec<Vec<ObjectId>>) -> Vec<Vec<ObjectId>> {
    let mut root: Vec<usize> = (0..units.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    let of: HashMap<ObjectId, usize> = units
        .iter()
        .enumerate()
        .flat_map(|(i, u)| u.iter().map(move |&id| (id, i)))
        .collect();
    for g in d.groups.iter().filter(|g| g.linked.is_some()) {
        let Some(result) = d
            .loops
            .iter()
            .filter(|l| l.grp == Some(g.id))
            .find_map(|l| of.get(&l.id).copied())
        else {
            continue;
        };
        for source in crate::shapes::linked::sources_of(d, g.id) {
            if let Some(&unit) = of.get(&source) {
                let (a, b) = (find(&mut root, result), find(&mut root, unit));
                root[a.max(b)] = a.min(b);
            }
        }
    }
    let mut joined: Vec<Vec<ObjectId>> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for (i, unit) in units.into_iter().enumerate() {
        let r = find(&mut root, i);
        let k = *slot.entry(r).or_insert_with(|| {
            joined.push(Vec::new());
            joined.len() - 1
        });
        joined[k].extend(unit);
    }
    joined
}

/// The selection is exactly one group already, so grouping it again would change nothing.
pub fn is_whole_group(d: &ProjectData, sel: &Selection) -> bool {
    let mut group: Option<i64> = None;
    for l in loops_of(d, sel) {
        let Some(g) = l.ug else { return false };
        match group {
            None => group = Some(g),
            Some(prev) if prev != g => return false,
            Some(_) => {}
        }
    }
    group.is_some()
}

/// Some selected shape is in a user group.
pub fn in_group(d: &ProjectData, sel: &Selection) -> bool {
    loops_of(d, sel).any(|l| l.ug.is_some())
}

/// How many separate things the selection holds: a placed text or a group counts once, however many shapes it has.
pub fn unit_count(d: &ProjectData, sel: &Selection) -> usize {
    let mut n = 0;
    let mut grouped = BTreeSet::new();
    let mut found = 0usize;
    for l in &d.loops {
        if !sel.contains(&l.id) {
            continue;
        }
        found += 1;
        let in_text = l
            .grp
            .is_some_and(|g| d.groups.iter().any(|x| x.id == g && x.text.is_some()));
        if in_text || l.ug.is_some() {
            grouped.insert(l.id);
        } else {
            n += 1;
        }
    }
    n += sel.len().saturating_sub(found);
    if grouped.is_empty() {
        return n;
    }
    let units = Units::new(d);
    while let Some(&i) = grouped.iter().next() {
        for k in units.resolve(&[i]) {
            grouped.remove(&k);
        }
        grouped.remove(&i);
        n += 1;
    }
    n
}

/// Grouping the selection would do something: two or more units, not already exactly one group.
pub fn can_group(d: &ProjectData, sel: &Selection) -> bool {
    unit_count(d, sel) >= 2 && !is_whole_group(d, sel)
}

/// Distinct layers spanned by the selection (expanded to whole selection units), in sorted order.
pub fn group_layers(d: &ProjectData, sel: &Selection) -> Vec<LayerId> {
    let all: Selection = unit_of(d, &sel.iter().copied().collect::<Vec<_>>())
        .into_iter()
        .collect();
    let mut lays: Vec<LayerId> = loops_of(d, &all).map(|l| d.layer_of(l)).collect();
    lays.sort_unstable();
    lays.dedup();
    lays
}

/// Edit > Group. Returns the new selection (the whole unit), or `None` when there is nothing to group
/// or when the selected shapes span multiple layers (use [`group_on_layer`] with an explicit destination layer).
pub fn group(d: &mut ProjectData, sel: &Selection) -> Option<Selection> {
    if !can_group(d, sel) {
        return None;
    }
    if group_layers(d, sel).len() > 1 {
        return None;
    }
    let all = unit_of(d, &sel.iter().copied().collect::<Vec<_>>());
    let id = GroupCopies::new(&d.loops).fresh();
    let all_ids: Selection = all.iter().copied().collect();
    for l in &mut d.loops {
        if all_ids.contains(&l.id) {
            l.ug = Some(id);
        }
    }
    Some(all.into_iter().collect())
}

/// Edit > Group onto an explicit destination `layer_id`. Places every shape of the expanded selection unit
/// on `layer_id` and assigns them a fresh user group id.
pub fn group_on_layer(
    d: &mut ProjectData,
    sel: &Selection,
    layer_id: LayerId,
) -> Option<Selection> {
    if !can_group(d, sel) {
        return None;
    }
    let all_ids =
        crate::objects::layer_move(d, &sel.iter().copied().collect::<Vec<_>>(), layer_id)?;
    let lay = (layer_id != LayerId::FIRST).then_some(layer_id);
    let id = GroupCopies::new(&d.loops).fresh();
    for l in &mut d.loops {
        if all_ids.contains(&l.id) {
            l.ug = Some(id);
            l.lay = lay;
        }
    }
    Some(all_ids.into_iter().collect())
}

/// Edit > Ungroup: the groups in the selection fall apart. False when nothing was grouped.
pub fn ungroup(d: &mut ProjectData, sel: &Selection) -> bool {
    if !in_group(d, sel) {
        return false;
    }
    for l in &mut d.loops {
        if sel.contains(&l.id) {
            l.ug = None;
        }
    }
    true
}

/// The 3×3 reference point (top row first); 6 is the lower-left corner used by older versions.
pub fn anchor_position(b: [f64; 4], anchor: usize) -> [f64; 2] {
    let a = anchor.min(8);
    let (fx, fy) = ((a % 3) as f64 / 2.0, 1.0 - (a / 3) as f64 / 2.0);
    [b[0] + (b[2] - b[0]) * fx, b[1] + (b[3] - b[1]) * fy]
}

/// Reposition/resize a selection around its chosen reference point.
pub fn bbox_from_anchor(point: [f64; 2], size: [f64; 2], anchor: usize) -> [f64; 4] {
    let origin = anchor_position([0.0, 0.0, size[0], size[1]], anchor);
    [
        point[0] - origin[0],
        point[1] - origin[1],
        point[0] - origin[0] + size[0],
        point[1] - origin[1] + size[1],
    ]
}

/// Selectable units under a point, front to back: their shape ids. Text/user groups occur once and hidden layers are skipped.
pub fn pick_stack(d: &ProjectData, point: [f64; 2], tolerance: f64) -> Vec<ObjectId> {
    let mut seen = BTreeSet::new();
    let mut hits = Vec::new();
    for l in d.loops.iter().rev() {
        if d.shape_hidden(l) || seen.contains(&l.id) {
            continue;
        }
        if crate::shapes::dist_to_loop(l, point) <= tolerance
            || crate::shapes::point_in_loop(l, point)
        {
            seen.extend(unit_of(d, &[l.id]));
            hits.push(l.id);
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes;

    fn three_circles() -> ProjectData {
        let mut d = shapes::blank_project().data;
        d.loops.clear();
        for x in [10.0, 30.0, 50.0] {
            d.loops.push(shapes::new_circle([x, 20.0], 5.0, None));
        }
        crate::ids::normalize(&mut d);
        d
    }
    fn set(v: &[ObjectId]) -> Selection {
        v.iter().copied().collect()
    }

    #[test]
    fn grouping_needs_two_shapes_and_selects_them_all() {
        let mut d = three_circles();
        let (a, b) = (d.loops[0].id, d.loops[1].id);
        assert!(!can_group(&d, &set(&[a])));
        assert_eq!(group(&mut d, &set(&[a, b])), Some(set(&[a, b])));
        assert!(
            d.loops[0].ug.is_some() && d.loops[0].ug == d.loops[1].ug && d.loops[2].ug.is_none()
        );
    }

    #[test]
    fn a_placed_text_is_one_unit_so_it_cannot_be_grouped_alone() {
        let mut d = three_circles();
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        // circles 0 and 1 are the letters of one placed text
        let spec: crate::model::TextSpec = serde_json::from_str(
            r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#,
        )
        .expect("a text spec");
        d.groups.push(crate::model::ShapeGroup {
            id: 7,
            name: "Text".into(),
            locked: false,
            linked: None,
            generated: None,
            text: Some(spec),
        });
        d.loops[0].grp = Some(7);
        d.loops[1].grp = Some(7);
        assert_eq!(unit_count(&d, &set(&[a, b])), 1);
        assert!(!can_group(&d, &set(&[a, b])));
        assert_eq!(unit_count(&d, &set(&[a, b, c])), 2);
        assert!(can_group(&d, &set(&[a, b, c])));
    }

    #[test]
    fn a_click_on_one_member_reaches_the_whole_group() {
        let mut d = three_circles();
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        group(&mut d, &set(&[a, c]));
        assert_eq!(unit_of(&d, &[c]), vec![a, c]);
        assert_eq!(unit_of(&d, &[b]), vec![b]);
    }

    #[test]
    fn a_group_that_is_the_whole_selection_is_not_grouped_again() {
        let mut d = three_circles();
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        group(&mut d, &set(&[a, b]));
        assert!(is_whole_group(&d, &set(&[a, b])));
        assert!(!can_group(&d, &set(&[a, b])));
        assert_eq!(group(&mut d, &set(&[a, b])), None);
        // adding a loose shape makes a new group around everything
        assert!(can_group(&d, &set(&[a, b, c])));
    }

    #[test]
    fn ungroup_frees_the_selected_members() {
        let mut d = three_circles();
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        group(&mut d, &set(&[a, b, c]));
        assert!(ungroup(&mut d, &set(&[a, b, c])));
        assert!(d.loops.iter().all(|l| l.ug.is_none()));
        assert!(
            !ungroup(&mut d, &set(&[a, b, c])),
            "nothing left to ungroup"
        );
    }

    #[test]
    fn each_group_gets_its_own_id() {
        let mut d = three_circles();
        let (a, b, c) = (d.loops[0].id, d.loops[1].id, d.loops[2].id);
        group(&mut d, &set(&[a, b]));
        let first = d.loops[0].ug;
        d.loops.push(shapes::new_circle([70.0, 20.0], 5.0, None));
        crate::ids::normalize(&mut d);
        let e = d.loops[3].id;
        group(&mut d, &set(&[c, e]));
        assert_ne!(first, d.loops[2].ug);
    }

    #[test]
    fn grouping_across_layers_requires_explicit_destination_layer() {
        let mut d = three_circles();
        let lay = d.add_layer("Second");
        d.loops[1].lay = Some(lay);
        let (a, b) = (d.loops[0].id, d.loops[1].id);
        let sel = set(&[a, b]);
        assert_eq!(group_layers(&d, &sel), vec![LayerId::FIRST, lay]);
        assert_eq!(
            group(&mut d, &sel),
            None,
            "must not silently reassign layers"
        );
        assert!(d.loops[0].ug.is_none() && d.loops[1].ug.is_none());
        assert_eq!(d.layer_of(&d.loops[0]), LayerId::FIRST);
        assert_eq!(d.layer_of(&d.loops[1]), lay);
        assert_eq!(group_on_layer(&mut d, &sel, lay), Some(sel));
        assert!(d.loops[0].ug.is_some() && d.loops[0].ug == d.loops[1].ug);
        assert_eq!(d.layer_of(&d.loops[0]), lay);
        assert_eq!(d.layer_of(&d.loops[1]), lay);
    }
}

#[cfg(test)]
mod precision_tests {
    use super::*;
    #[test]
    fn all_nine_anchors_stay_fixed_when_resizing() {
        let original = [10.0, 20.0, 50.0, 40.0];
        for anchor in 0..9 {
            let point = anchor_position(original, anchor);
            let resized = bbox_from_anchor(point, [80.0, 60.0], anchor);
            assert_eq!(anchor_position(resized, anchor), point);
            assert_eq!(
                [resized[2] - resized[0], resized[3] - resized[1]],
                [80.0, 60.0]
            );
        }
        assert_eq!(anchor_position(original, 6), [10.0, 20.0]);
        assert_eq!(
            bbox_from_anchor([30.0, 30.0], [80.0, 60.0], 4),
            [-10.0, 0.0, 70.0, 60.0]
        );
    }
    #[test]
    fn overlapping_stack_skips_hidden_shapes_and_groups() {
        let mut d = crate::shapes::blank_project().data;
        d.loops = (0..4)
            .map(|_| crate::shapes::new_circle([20.0, 20.0], 10.0, None))
            .collect();
        d.loops[0].ug = Some(1);
        d.loops[1].ug = Some(1);
        crate::ids::normalize(&mut d);
        let (one, two, three) = (d.loops[1].id, d.loops[2].id, d.loops[3].id);
        assert_eq!(pick_stack(&d, [20.0, 20.0], 1.0), vec![three, two, one]);
        let layer = d.add_layer("hidden");
        d.layer_mut(layer).unwrap().hidden = true;
        d.loops[3].lay = Some(layer);
        assert_eq!(pick_stack(&d, [20.0, 20.0], 1.0), vec![two, one]);
        assert!(pick_stack(&d, [200.0, 200.0], 1.0).is_empty());
    }
}

#[cfg(test)]
mod sel_item_tests {
    use super::*;
    use crate::shapes::{blank_project, new_rect};

    #[test]
    fn a_selected_id_says_what_it_is() {
        let mut d = blank_project().data;
        d.loops.push(new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None));
        d.loops.push(new_rect([20.0, 0.0], [30.0, 10.0], 0.0, None));
        crate::ids::normalize(&mut d);
        let (a, b) = (d.loops[0].id, d.loops[1].id);
        let inst = crate::parts::make_part(&mut d, &Selection::from([b]), "").unwrap();
        let part = d.parts[0].id;
        assert_eq!(item(&d, a), Some(SelItem::Shape(a)));
        assert_eq!(item(&d, inst), Some(SelItem::Instance(inst)));
        assert_eq!(item(&d, b), Some(SelItem::PartShape { part, shape: b }));
        assert_eq!(
            item(&d, part),
            None,
            "a Part itself is not selected, its instances are"
        );
        assert_eq!(
            items(
                &d,
                &Selection::from([a, b, inst, ObjectId::from_wire(99_999)])
            )
            .iter()
            .map(|i| i.id())
            .collect::<Vec<_>>(),
            vec![a, b, inst]
        );
    }

    fn cut(op: usize, from: [f64; 3], to: [f64; 3]) -> crate::moves::Move {
        crate::moves::Move {
            from,
            to,
            cut: true,
            dt: 0.0,
            feed: 1000.0,
            stop: false,
            pass: 1,
            op,
            role: Default::default(),
            lap: false,
        }
    }

    #[test]
    fn the_nearest_cut_is_picked() {
        let rapid = crate::moves::Move {
            cut: false,
            ..cut(3, [0.0, 5.0, 5.0], [100.0, 5.0, 5.0])
        };
        let moves = [
            cut(0, [0.0, 0.0, -1.0], [100.0, 0.0, -1.0]),
            cut(1, [0.0, 8.0, -1.0], [100.0, 8.0, -1.0]),
            rapid,
            cut(2, [50.0, 4.0, 5.0], [50.0, 4.0, -5.0]),
        ];
        let pick = |p, tol| pick_cut(&moves, p, tol);
        assert_eq!(pick([20.0, 1.0], 3.0), Some((0, 1.0)));
        assert_eq!(pick([20.0, 6.0], 3.0), Some((1, 2.0)));
        // a rapid, a plunge, past the end of a cut, nowhere near
        assert_eq!(pick([20.0, 4.0], 3.0), None);
        assert_eq!(pick([50.0, 4.0], 3.0), None);
        assert_eq!(pick([104.0, 0.0], 3.0), None);
        assert_eq!(pick([20.0, 50.0], 3.0), None);
        assert_eq!(pick_cut(&[], [0.0, 0.0], 3.0), None);
        // two operations along the same line: the one drawn on top, whatever comes after it elsewhere
        let twice = [
            cut(0, [0.0, 0.0, -1.0], [100.0, 0.0, -1.0]),
            cut(1, [100.0, 0.0, -1.0], [0.0, 0.0, -1.0]),
            cut(1, [0.0, 0.0, -1.0], [0.0, 90.0, -1.0]),
        ];
        assert_eq!(pick_cut(&twice, [50.0, 1.0], 3.0), Some((1, 1.0)));
    }

    #[test]
    fn the_nearer_of_an_outline_and_a_cut_is_taken() {
        let take = |shape, cut, open| shape_or_cut(shape, cut, 0.5, open);
        for open in [false, true] {
            assert_eq!(take(3.0, 1.0, open), ShapeOrCut::Cut);
            assert_eq!(take(1.0, 3.0, open), ShapeOrCut::Shape);
            assert_eq!(take(f64::INFINITY, 1.0, open), ShapeOrCut::Cut);
        }
        // on each other
        assert_eq!(take(1.0, 1.0, false), ShapeOrCut::Cut);
        assert_eq!(take(1.0, 1.0, true), ShapeOrCut::Shape);
    }
}
