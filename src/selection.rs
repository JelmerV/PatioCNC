//! What a click or a command on a loose shape really applies to: a placed text and the outlines of a linked feature are selected, moved
//! and copied as one unit (a group is one placed instance, `crate::nesting`). Pure functions of the project, so the rules are tested here and the
//! window only calls them. Selections are sets of shape ids (`LoopData::id`), not list positions.
use crate::ids::ObjectId;
use crate::model::{LoopData, ProjectData, ShapeGroup};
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
/// that lie on each other the last operation's, which is drawn over the others. Rapids, straight plunges and operations that are not
/// `shown` are not looked at.
pub fn pick_cut(
    moves: &[crate::moves::Move],
    p: [f64; 2],
    tol: f64,
    shown: impl Fn(usize) -> bool,
) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for m in moves.iter().filter(|m| m.cut) {
        let reach = best.map_or(tol, |(_, d)| d) + 1e-6;
        let (a, b) = ([m.from[0], m.from[1]], [m.to[0], m.to[1]]);
        // a program has up to millions of moves: most are nowhere near, which the box tells without a distance
        let far = |i: usize| p[i] < a[i].min(b[i]) - reach || p[i] > a[i].max(b[i]) + reach;
        if a == b || far(0) || far(1) || !shown(m.op) {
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

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Membership {
    Text(i64),
}

/// Index of the links that join shapes into selection units.
pub(crate) struct Units {
    memberships: HashMap<ObjectId, Vec<Membership>>,
    members: HashMap<Membership, Vec<ObjectId>>,
}

impl Units {
    pub(crate) fn new(d: &ProjectData) -> Self {
        Self::of(&d.loops, &d.groups)
    }

    /// The units among `loops`, whose texts and linked features are in `groups`: those of the drawing, or of one group.
    pub(crate) fn of(loops: &[LoopData], groups: &[ShapeGroup]) -> Self {
        let texts: HashSet<_> = groups
            .iter()
            .filter(|g| g.text.is_some() || g.linked.is_some())
            .map(|g| g.id)
            .collect();
        let mut units = Self {
            memberships: HashMap::new(),
            members: HashMap::new(),
        };
        for l in loops {
            let text = l.grp.filter(|g| texts.contains(g)).map(Membership::Text);
            if let Some(membership) = text {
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

/// The shapes of `seed` plus everything that belongs with them (placed text and linked features).
pub fn unit_of(d: &ProjectData, seed: &[ObjectId]) -> Vec<ObjectId> {
    if let [id] = seed {
        let grouped = d.loops.iter().find(|l| l.id == *id).is_some_and(|l| {
            l.grp.is_some_and(|id| {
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

/// Everything that shows, as *Select all* takes it: the loose shapes and the placed groups, but not what is hidden by its own eye or by
/// its layers.
pub fn all_shown(d: &ProjectData) -> Selection {
    let shown = crate::nesting::shown(d);
    let loose = d.loops.iter().filter(|l| !d.shape_hidden(l)).map(|l| l.id);
    let groups = (d.instances.iter()).filter(|i| !i.hide && shown.contains(&i.part));
    loose.chain(groups.map(|i| i.id)).collect()
}

/// How many separate things the selection holds: a placed text counts once, however many shapes it has.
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
        if in_text {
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
    fn a_placed_text_is_one_unit() {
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
        assert_eq!(unit_count(&d, &set(&[a, b, c])), 2);
        // a click on one letter reaches all of it
        assert_eq!(unit_of(&d, &[b]), vec![a, b]);
        assert_eq!(unit_of(&d, &[c]), vec![c]);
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
        let pick = |p, tol| pick_cut(&moves, p, tol, |_| true);
        assert_eq!(pick([20.0, 1.0], 3.0), Some((0, 1.0)));
        assert_eq!(pick([20.0, 6.0], 3.0), Some((1, 2.0)));
        // a rapid, a plunge, past the end of a cut, nowhere near
        assert_eq!(pick([20.0, 4.0], 3.0), None);
        assert_eq!(pick([50.0, 4.0], 3.0), None);
        assert_eq!(pick([104.0, 0.0], 3.0), None);
        assert_eq!(pick([20.0, 50.0], 3.0), None);
        assert_eq!(pick_cut(&[], [0.0, 0.0], 3.0, |_| true), None);
        // two operations along the same line: the one drawn on top, whatever comes after it elsewhere
        let twice = [
            cut(0, [0.0, 0.0, -1.0], [100.0, 0.0, -1.0]),
            cut(1, [100.0, 0.0, -1.0], [0.0, 0.0, -1.0]),
            cut(1, [0.0, 0.0, -1.0], [0.0, 90.0, -1.0]),
        ];
        let on = |shown: fn(usize) -> bool| pick_cut(&twice, [50.0, 1.0], 3.0, shown);
        assert_eq!(on(|_| true), Some((1, 1.0)));
        // one that is not shown never takes the place of one that is
        assert_eq!(on(|op| op != 1), Some((0, 1.0)));
        assert_eq!(on(|_| false), None);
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
