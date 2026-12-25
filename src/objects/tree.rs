//! The object list as a tree: the groups with what is in them, then the texts, features and loose shapes in drawing order.
//!
//! A definition is listed once ([`ObjectIndex::rows`]) and shown under every placement of it that is open ([`Line`]), so a drawing with
//! many copies of a large group costs as little as the group itself. A shape in a group has one id for all copies: what is done
//! with its row is done in every copy.
use super::*;
use crate::model::{PartDef, PartInstance, ShapeGroup};
use crate::nesting;
use crate::selection::{Selection, Units};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// One row of the object list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// What the row stands for, by id: its shapes, in drawing order, or the one placed group.
    pub shapes: Vec<ObjectId>,
    /// The name shown: the user's, else the placed text's name, else the kind and a number ("Circle 2").
    pub label: String,
    /// The user named it.
    pub named: bool,
    /// What it is, translated ("Circle", "Text", "Linked group · 3 copies").
    pub kind: String,
    /// Typed geometry/unit kind for picking a row icon.
    pub row_kind: RowKind,
    /// The layer or layers of the row's shapes; a group is on none, its shapes are.
    pub layer: LayerRef,
    /// Every shape of the row is hidden / locked by its own flag, or the lock of its text or drawing.
    pub hidden: bool,
    pub locked: bool,
    /// Hidden or locked by its layer, or a group with something locked in it: the row's own buttons do not change that.
    pub layer_hidden: bool,
    pub layer_locked: bool,
    /// The operations that use any of its shapes, by id, in the order of the operation list.
    pub ops: Vec<OperationId>,
    /// What a placed group is a copy of.
    pub group: Option<GroupRow>,
    /// The definition the row is in, `None` on the drawing itself.
    pub scope: Option<ObjectId>,
    /// A group that is not cut (`PartInstance::skip`).
    pub skipped: bool,
}

/// The group of a [`Row`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupRow {
    /// The definition (`PartDef::id`).
    pub part: ObjectId,
    /// How often the drawing has it, in other groups too.
    pub copies: usize,
    /// In the group editor: there are copies outside the opened group as well.
    pub outside: bool,
}

impl GroupRow {
    pub fn linked(self) -> bool {
        self.copies > 1 || self.outside
    }
}

/// One visible line of the object list, ready for virtualized rendering (`ScrollArea::show_rows`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Into [`ObjectIndex::rows`].
    pub row: usize,
    /// Which one this is: a row shows once under every open placement of its group.
    pub key: u64,
    /// How many groups it is in.
    pub depth: usize,
    /// The placed group it is in.
    pub within: Option<ObjectId>,
    /// A group: whether what is in it is listed below it.
    pub open: Option<bool>,
    /// A group around it is hidden or locked.
    pub hidden: bool,
    pub locked: bool,
}

/// The lines to show for a search and the groups that are open.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tree {
    pub lines: Vec<Line>,
    /// What the search found, as a click selects it. Empty without one.
    pub found: Selection,
}

/// A row of the layer list.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRow {
    pub layer: Layer,
    /// How many shapes, texts and features are on it, those of a group once for all its copies.
    pub count: usize,
    /// The operations that cut the whole layer (`OpParams::layers`).
    pub ops: Vec<OperationId>,
    /// New shapes are drawn on it.
    pub active: bool,
}

/// Where a drop in the object list puts what is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drop {
    /// Into this placed group.
    Into(ObjectId),
    /// Out of its group, to where that is.
    Out,
}

/// More lines than anyone scrolls through: a search in groups that hold each other many times over stops here.
const MOST_LINES: usize = 200_000;

/// The name of the thing shape `id` belongs to, as the object list shows it.
pub fn shape_label(d: &ProjectData, id: ObjectId) -> String {
    let unit = crate::selection::unit_of(d, &[id]);
    Facts::new(d)
        .shapes(&d.loops, &d.groups, None, &[unit])
        .pop()
        .map(|r| r.label)
        .unwrap_or_default()
}

/// [`shape_label`] for many shapes of one project: the first few one by one, then all of them at once, as each one looks through the
/// whole drawing.
pub struct ShapeLabels<'a> {
    d: &'a ProjectData,
    asked: std::cell::Cell<usize>,
    all: std::cell::OnceCell<HashMap<ObjectId, String>>,
}

impl<'a> ShapeLabels<'a> {
    pub fn new(d: &'a ProjectData) -> Self {
        Self {
            d,
            asked: Default::default(),
            all: Default::default(),
        }
    }

    pub fn of(&self, id: ObjectId) -> String {
        self.asked.set(self.asked.get() + 1);
        if self.asked.get() <= 4 {
            return shape_label(self.d, id);
        }
        let all = self.all.get_or_init(|| {
            let rows = Facts::new(self.d).scope(&self.d.loops, &self.d.groups, None);
            (rows.iter())
                .flat_map(|r| r.shapes.iter().map(|id| (*id, r.label.clone())))
                .collect()
        });
        all.get(&id).cloned().unwrap_or_default()
    }
}

/// The rows of the drawing itself: the placed groups, then one per unit in drawing order.
pub fn rows(d: &ProjectData) -> Vec<Row> {
    let facts = Facts::new(d);
    let mut out = facts.groups(&d.instances, None);
    out.extend(facts.scope(&d.loops, &d.groups, None));
    out
}

fn units(loops: &[LoopData], groups: &[ShapeGroup]) -> Vec<Vec<ObjectId>> {
    let index = Units::of(loops, groups);
    let mut seen: HashSet<ObjectId> = HashSet::with_capacity(loops.len());
    let mut units = Vec::new();
    for l in loops {
        if !seen.contains(&l.id) {
            let unit = index.resolve(&[l.id]);
            seen.extend(unit.iter().copied());
            units.push(unit);
        }
    }
    units
}

/// What every row needs to know of the project, worked out once.
struct Facts<'a> {
    d: &'a ProjectData,
    hidden_layers: HashSet<LayerId>,
    locked_layers: HashSet<LayerId>,
    layers: HashSet<LayerId>,
    /// The operations (by index) that cut something in a definition, at any depth.
    cut_by: HashMap<ObjectId, HashSet<usize>>,
    counts: HashMap<ObjectId, usize>,
    outside: HashSet<ObjectId>,
}

impl<'a> Facts<'a> {
    fn new(d: &'a ProjectData) -> Self {
        let own = |p: &PartDef| -> HashSet<usize> {
            (d.ops.iter().enumerate())
                .filter(|(_, o)| p.loops.iter().any(|l| d.op_cuts(o, l)))
                .map(|(k, _)| k)
                .collect()
        };
        let layers = |f: fn(&Layer) -> bool| d.layers.iter().filter(move |l| f(l)).map(|l| l.id);
        Self {
            d,
            hidden_layers: layers(|l| l.hidden).collect(),
            locked_layers: layers(|l| l.locked).collect(),
            layers: layers(|_| true).collect(),
            cut_by: nesting::gathered(d, own, |all, inner| all.extend(inner)),
            counts: nesting::placed_counts(d, |_| true),
            outside: nesting::elsewhere(d),
        }
    }

    fn layer_of(&self, l: &LoopData) -> LayerId {
        (l.lay.filter(|id| self.layers.contains(id))).unwrap_or(LayerId::FIRST)
    }

    fn scope(
        &self,
        loops: &[LoopData],
        groups: &[ShapeGroup],
        scope: Option<ObjectId>,
    ) -> Vec<Row> {
        self.shapes(loops, groups, scope, &units(loops, groups))
    }

    /// One row per unit of `units`, which are shapes of `loops`.
    fn shapes(
        &self,
        loops: &[LoopData],
        groups: &[ShapeGroup],
        scope: Option<ObjectId>,
        units: &[Vec<ObjectId>],
    ) -> Vec<Row> {
        let d = self.d;
        let texts: HashSet<i64> = (groups.iter().filter(|g| g.text.is_some()))
            .map(|g| g.id)
            .collect();
        let locked: HashSet<i64> = (groups.iter().filter(|g| g.locked)).map(|g| g.id).collect();
        // "Circle 1", "Circle 2", ... count the standalone shapes of each kind in one place (including individual shapes from an
        // SVG/DXF import), so a number stays with its shape while filtered.
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        let mut numbered: HashMap<ObjectId, usize> = HashMap::new();
        for l in loops {
            if !l.grp.is_some_and(|g| texts.contains(&g)) {
                let n = counts.entry(shape_kind(l)).or_default();
                *n += 1;
                numbered.insert(l.id, *n);
            }
        }
        let by_id: HashMap<ObjectId, &LoopData> = loops.iter().map(|l| (l.id, l)).collect();
        let row = |unit: &Vec<ObjectId>| {
            let loops: Vec<&LoopData> = unit
                .iter()
                .filter_map(|id| by_id.get(id))
                .copied()
                .collect();
            let first = *loops.first()?;
            let own = (loops.iter().map(|l| l.name.trim())).find(|n| !n.is_empty());
            // a text, or the outlines of a linked feature
            let whole = (groups.iter())
                .find(|g| first.grp == Some(g.id) && (g.text.is_some() || g.linked.is_some()))
                .filter(|g| loops.iter().all(|l| l.grp == Some(g.id)));
            let (row_kind, kind, fallback) = match whole {
                Some(g) if g.text.is_some() => {
                    (RowKind::Text, tr("Text").to_string(), g.name.clone())
                }
                Some(g) if loops.len() > 1 => {
                    let kind = tr("Linked feature").to_string();
                    (RowKind::Feature, kind, g.name.clone())
                }
                _ => {
                    let kind = tr_dyn(shape_kind(first));
                    let n = numbered.get(&first.id).copied().unwrap_or(1);
                    let label = format!("{kind} {n}");
                    (shape_row_kind(first), shape_kind_text(first), label)
                }
            };
            let mut on: Vec<LayerId> = loops.iter().map(|l| self.layer_of(l)).collect();
            on.sort_unstable();
            on.dedup();
            let cut = |o: &&Operation| loops.iter().any(|l| d.op_cuts(o, l));
            let text_lock = |l: &LoopData| l.grp.is_some_and(|g| locked.contains(&g));
            Some(Row {
                shapes: unit.clone(),
                named: own.is_some(),
                label: own.map_or(fallback, str::to_string),
                kind,
                row_kind,
                hidden: loops.iter().all(|l| l.hide),
                locked: loops.iter().all(|l| l.lock || text_lock(l)),
                layer_hidden: on.iter().any(|l| self.hidden_layers.contains(l)),
                layer_locked: on.iter().any(|l| self.locked_layers.contains(l)),
                layer: match on.as_slice() {
                    [only] => LayerRef::Single(*only),
                    _ => LayerRef::Mixed(on),
                },
                ops: d.ops.iter().filter(cut).map(|o| o.id).collect(),
                group: None,
                scope,
                skipped: false,
            })
        };
        units.iter().filter_map(row).collect()
    }

    /// One row per placed group of `placed`, which are in `scope`.
    fn groups(&self, placed: &[PartInstance], scope: Option<ObjectId>) -> Vec<Row> {
        let d = self.d;
        if placed.is_empty() {
            return Vec::new();
        }
        let numbers = numbers(d);
        let names: HashMap<ObjectId, &str> =
            d.parts.iter().map(|p| (p.id, p.name.as_str())).collect();
        let by_layer = crate::locks::by_layer(d);
        let shown = nesting::shown(d);
        let row = |i: &PartInstance| {
            let name = names.get(&i.part).copied().unwrap_or_default();
            let group = GroupRow {
                part: i.part,
                copies: self.counts.get(&i.part).copied().unwrap_or(1),
                outside: self.outside.contains(&i.part),
            };
            let cut = self.cut_by.get(&i.part);
            Row {
                shapes: vec![i.id],
                label: label(i, name, numbers.get(&i.id).copied()),
                named: !i.name.trim().is_empty(),
                kind: match (group.linked(), group.copies) {
                    (false, _) => tr("Independent group").to_string(),
                    (true, 1) => tr("Linked group").to_string(),
                    (true, n) => tr_f("Linked group · {n} copies", &[("n", &n)]),
                },
                row_kind: RowKind::Group,
                layer: LayerRef::Mixed(vec![]),
                hidden: i.hide,
                locked: i.lock,
                layer_hidden: !shown.contains(&i.part),
                layer_locked: by_layer(i),
                ops: (d.ops.iter().enumerate())
                    .filter(|(k, _)| cut.is_some_and(|c| c.contains(k)))
                    .map(|(_, o)| o.id)
                    .collect(),
                group: Some(group),
                scope,
                skipped: i.skip,
            }
        };
        placed.iter().map(row).collect()
    }
}

#[cfg(test)]
thread_local! {
    /// How often [`numbers`] counted the copies, for tests that count work.
    pub(crate) static NUMBERED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The number of each copy of a group that has more than one: first those on the drawing, then those in other groups.
fn numbers(d: &ProjectData) -> HashMap<ObjectId, usize> {
    #[cfg(test)]
    NUMBERED.set(NUMBERED.get() + 1);
    let mut of: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    for i in d
        .instances
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.children))
    {
        of.entry(i.part).or_default().push(i.id);
    }
    (of.into_values().filter(|ids| ids.len() > 1))
        .flat_map(|ids| ids.into_iter().enumerate().map(|(k, id)| (id, k + 1)))
        .collect()
}

fn label(i: &PartInstance, group: &str, number: Option<usize>) -> String {
    match (i.name.trim(), number) {
        ("", Some(n)) => tr_f("{part} #{n}", &[("part", &group), ("n", &n)]),
        ("", None) => group.to_string(),
        (own, _) => own.to_string(),
    }
}

/// What a placed group is called: its own name, else that of the group, numbered ("Side panel #2") when there are more copies. To name
/// several, use one [`InstanceNames`].
pub fn instance_label(d: &ProjectData, i: &PartInstance) -> String {
    InstanceNames::new(d).of(i)
}

/// What the placed groups of a project are called ([`instance_label`]), with the copies counted once for all of them.
pub(crate) struct InstanceNames<'a> {
    groups: HashMap<ObjectId, &'a str>,
    numbers: HashMap<ObjectId, usize>,
}

impl<'a> InstanceNames<'a> {
    pub fn new(d: &'a ProjectData) -> Self {
        let mut groups = HashMap::with_capacity(d.parts.len());
        for p in &d.parts {
            groups.entry(p.id).or_insert(p.name.as_str());
        }
        Self {
            groups,
            numbers: numbers(d),
        }
    }

    pub fn of(&self, i: &PartInstance) -> String {
        let name = self.groups.get(&i.part).copied().unwrap_or_default();
        label(i, name, self.numbers.get(&i.id).copied())
    }
}

/// Everything a row of the list can hide or lock, in groups too.
pub fn everything(d: &ProjectData) -> Vec<ObjectId> {
    let shapes = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
    let groups = (d.instances.iter()).chain(d.parts.iter().flat_map(|p| &p.children));
    shapes.map(|l| l.id).chain(groups.map(|i| i.id)).collect()
}

/// Document-derived data reused when the query or what is open changes.
pub struct ObjectIndex {
    /// The rows of the drawing and of every group on it.
    pub rows: Vec<Row>,
    /// Those of the drawing itself, and those in each definition.
    top: std::ops::Range<usize>,
    inside: HashMap<ObjectId, std::ops::Range<usize>>,
    pub op_names: HashMap<OperationId, String>,
    pub layer_names: HashMap<LayerId, String>,
    /// How many objects the drawing has: a group counts as one.
    pub object_count: usize,
    pub layers: Vec<LayerRow>,
    /// How many rows are hidden by their own eye.
    pub hidden_objects: usize,
    pub any_layer_hidden: bool,
    /// The file each shape of an imported drawing came from.
    import_names: HashMap<ObjectId, String>,
}

impl ObjectIndex {
    pub fn new(d: &ProjectData) -> Self {
        let facts = Facts::new(d);
        let mut rows = facts.groups(&d.instances, None);
        rows.extend(facts.scope(&d.loops, &d.groups, None));
        let top = 0..rows.len();
        let mut inside = HashMap::new();
        let mut import_names = HashMap::new();
        let mut names = |loops: &[LoopData], groups: &[ShapeGroup]| {
            let files: HashMap<_, _> = (groups.iter().filter(|g| g.text.is_none()))
                .map(|g| (g.id, &g.name))
                .collect();
            let of = |l: &LoopData| Some((l.id, (*files.get(&l.grp?)?).clone()));
            if !files.is_empty() {
                import_names.extend(loops.iter().filter_map(of));
            }
        };
        names(&d.loops, &d.groups);
        for p in d.parts.iter().filter(|p| facts.counts.contains_key(&p.id)) {
            let from = rows.len();
            rows.extend(facts.groups(&p.children, Some(p.id)));
            rows.extend(facts.scope(&p.loops, &p.groups, Some(p.id)));
            inside.insert(p.id, from..rows.len());
            names(&p.loops, &p.groups);
        }
        let mut on: HashMap<LayerId, usize> = HashMap::new();
        for id in rows.iter().flat_map(|r| r.layer.ids()) {
            *on.entry(*id).or_default() += 1;
        }
        let all = d.all_layers();
        let active = (all.iter().map(|l| l.id)).find(|id| *id == d.active_layer);
        let layer = |layer: Layer| LayerRow {
            count: on.get(&layer.id).copied().unwrap_or_default(),
            ops: (d.ops_cutting_layer(layer.id).into_iter())
                .map(|o| o.id)
                .collect(),
            active: layer.id == active.unwrap_or(LayerId::FIRST),
            layer,
        };
        Self {
            object_count: top.len(),
            top,
            inside,
            op_names: d.ops.iter().map(|o| (o.id, operation_name(o))).collect(),
            layer_names: all.iter().map(|l| (l.id, l.name.clone())).collect(),
            hidden_objects: rows.iter().filter(|r| r.hidden).count(),
            any_layer_hidden: all.iter().any(|l| l.hidden),
            layers: all.into_iter().map(layer).collect(),
            rows,
            import_names,
        }
    }

    fn of(&self, scope: Option<ObjectId>) -> std::ops::Range<usize> {
        match scope {
            None => self.top.clone(),
            Some(part) => self.inside.get(&part).cloned().unwrap_or(0..0),
        }
    }

    /// What a click on `row` selects: the group itself on the drawing. In a group it is the shapes, those of a group in it too, because
    /// only the group editor selects such a group as one. Nothing that is hidden.
    pub fn selects(&self, row: &Row) -> Vec<ObjectId> {
        let mut out = Vec::new();
        self.gather(row, &mut HashSet::new(), &mut out);
        out
    }

    fn gather(&self, row: &Row, seen: &mut HashSet<ObjectId>, out: &mut Vec<ObjectId>) {
        if row.hidden || row.layer_hidden {
            return;
        }
        match row.group {
            Some(group) if row.scope.is_some() => {
                if seen.insert(group.part) {
                    for k in self.of(Some(group.part)) {
                        self.gather(&self.rows[k], seen, out);
                    }
                }
            }
            _ => out.extend(&row.shapes),
        }
    }

    /// Whether `row` is in a group with linked copies, so what is done to it is done in all of them.
    pub fn in_linked(&self, row: &Row) -> bool {
        let of = |part| {
            self.rows
                .iter()
                .filter_map(|r| r.group)
                .find(|g| g.part == part)
        };
        row.scope.and_then(of).is_some_and(GroupRow::linked)
    }

    /// Whether all that a click on `row` selects is in `sel`.
    pub fn selected(&self, row: &Row, sel: &Selection) -> bool {
        let ids = self.selects(row);
        !ids.is_empty() && ids.iter().all(|id| sel.contains(id))
    }

    /// The selected rows a drag of the selected row `from` takes along, and the place they are in: beside it when all that is selected is
    /// there, else in the one other place that holds it all, so a group in a group goes as a group. `None` when there is none.
    pub fn dragged(&self, from: &Row, sel: &Selection) -> Option<(Option<ObjectId>, Vec<&Row>)> {
        let mut places = vec![from.scope, None];
        places.extend(
            self.inside
                .keys()
                .map(|&p| Some(p))
                .collect::<BTreeSet<_>>(),
        );
        places.into_iter().find_map(|place| {
            let rows: Vec<&Row> = (self.of(place).map(|k| &self.rows[k]))
                .filter(|r| self.selected(r, sel))
                .collect();
            let held: HashSet<ObjectId> = rows.iter().flat_map(|r| self.selects(r)).collect();
            sel.iter()
                .all(|id| held.contains(id))
                .then_some((place, rows))
        })
    }

    /// The lines of the list. A search opens the groups with something in them that it finds, and shows only that.
    pub fn tree(&self, query: &str, open: &HashSet<u64>) -> Tree {
        let mut walk = Walk {
            index: self,
            words: query.split_whitespace().map(str::to_lowercase).collect(),
            open,
            hit: HashMap::new(),
            tree: Tree::default(),
        };
        let top = Line {
            row: 0,
            key: 0,
            depth: 0,
            within: None,
            open: None,
            hidden: false,
            locked: false,
        };
        walk.lines(None, top);
        if !walk.words.is_empty() {
            walk.found(None, &mut HashSet::new());
        }
        walk.tree
    }

    /// The keys of the groups around the object with this id, outermost first, and its own: to open the list there. The first place
    /// when there are more.
    pub fn path(&self, id: ObjectId) -> Option<Vec<u64>> {
        let at = |id| self.rows.iter().find(|r| r.shapes.contains(&id));
        let mut row = at(id)?;
        let mut ids = vec![row.shapes[0]];
        while let Some(part) = row.scope {
            row = (self.rows.iter()).find(|r| r.group.is_some_and(|g| g.part == part))?;
            ids.push(row.shapes[0]);
        }
        let mut key = 0;
        let next = |id| {
            key = key_of(key, id);
            key
        };
        Some(ids.into_iter().rev().map(next).collect())
    }

    /// Where a drop on `line` (`None`: beside the lines) puts objects that are in `from`. `None` when they are there already.
    pub fn drop_on(&self, from: Option<ObjectId>, line: Option<&Line>) -> Option<Drop> {
        let out = from.is_some().then_some(Drop::Out);
        let Some(line) = line else { return out };
        let row = &self.rows[line.row];
        match (row.group, line.within) {
            (Some(g), _) => (from != Some(g.part)).then_some(Drop::Into(row.shapes[0])),
            _ if row.scope == from => None,
            (None, Some(group)) => Some(Drop::Into(group)),
            (None, None) => out,
        }
    }

    fn matches(&self, row: &Row, words: &[String]) -> bool {
        if words.is_empty() {
            return true;
        }
        let ops = row.ops.iter().filter_map(|id| self.op_names.get(id));
        let layers = (row.layer.ids().iter()).filter_map(|id| self.layer_names.get(id));
        let file = row.shapes.first().and_then(|id| self.import_names.get(id));
        let mut hay = format!("{} {}", row.label, row.kind);
        for name in ops.chain(layers).chain(file) {
            hay.push(' ');
            hay.push_str(name);
        }
        let lower = hay.to_lowercase();
        words.iter().all(|w| lower.contains(w.as_str()))
    }
}

fn key_of(around: u64, id: ObjectId) -> u64 {
    let mut h = DefaultHasher::new();
    (around, id).hash(&mut h);
    h.finish()
}

struct Walk<'a> {
    index: &'a ObjectIndex,
    words: Vec<String>,
    open: &'a HashSet<u64>,
    /// Whether the search finds something in a definition.
    hit: HashMap<ObjectId, bool>,
    tree: Tree,
}

impl Walk<'_> {
    fn hit(&mut self, part: ObjectId) -> bool {
        if let Some(&known) = self.hit.get(&part) {
            return known;
        }
        let index = self.index;
        let hit = index.of(Some(part)).any(|k| {
            let row = &index.rows[k];
            index.matches(row, &self.words) || row.group.is_some_and(|g| self.hit(g.part))
        });
        self.hit.insert(part, hit);
        hit
    }

    /// Adds the lines of what is in `scope`, below the line `around`.
    fn lines(&mut self, scope: Option<ObjectId>, around: Line) {
        let index = self.index;
        let searching = !self.words.is_empty();
        for k in index.of(scope) {
            if self.tree.lines.len() >= MOST_LINES {
                return;
            }
            let row = &index.rows[k];
            let key = key_of(around.key, row.shapes[0]);
            let open = row.group.map(|g| match searching {
                true => self.hit(g.part),
                false => self.open.contains(&key),
            });
            if searching && open != Some(true) && !index.matches(row, &self.words) {
                continue;
            }
            let line = Line {
                row: k,
                key,
                open,
                ..around
            };
            self.tree.lines.push(line);
            if let (Some(true), Some(g)) = (open, row.group) {
                let around = Line {
                    depth: line.depth + 1,
                    within: Some(row.shapes[0]),
                    hidden: line.hidden || row.hidden,
                    locked: line.locked || row.locked,
                    ..line
                };
                self.lines(Some(g.part), around);
            }
        }
    }

    /// Selects what the search finds; a group that it finds as a whole, so not what is in it.
    fn found(&mut self, scope: Option<ObjectId>, seen: &mut HashSet<ObjectId>) {
        let index = self.index;
        for row in index.of(scope).map(|k| &index.rows[k]) {
            if index.matches(row, &self.words) {
                self.tree.found.extend(index.selects(row));
            } else if let Some(g) = row.group.filter(|_| !row.hidden) {
                if self.hit(g.part) && seen.insert(g.part) {
                    self.found(Some(g.part), seen);
                }
            }
        }
    }
}

/// The row matches every word of `query` (in its name, its kind, its operations, its layers, or its import file), ignoring case.
pub fn row_matches(d: &ProjectData, row: &Row, query: &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    ObjectIndex::new(d).matches(row, &words)
}

/// Builds a one-off view of the object list.
pub fn tree(d: &ProjectData, query: &str, open: &HashSet<u64>) -> Tree {
    ObjectIndex::new(d).tree(query, open)
}
