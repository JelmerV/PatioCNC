//! The names of things as the user sees them, and the object list of the left panel.
//!
//! A shape can carry a name the user gave it ("Outer edge", "Mounting holes", "Lettering"). The object list shows one row per thing a
//! click picks as one (a shape, a placed text, a group; `selection::unit_of`), with its name, what it is and the operations that cut
//! it, and filters the rows by words typed in its search box. Hiding and locking a row sets the flags on every shape of it.
use crate::i18n::{n_, tr, tr_dyn, tr_f};
use crate::ids::{LayerId, ObjectId, OperationId};
use crate::model::{Layer, LoopData, Operation, ProjectData};
use crate::opkind::OpKind;
use crate::selection::Selection;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Synthetic layer id used to track collapse state for the Mixed-layers bucket (legacy/hand-edited cross-layer groups).
pub const MIXED_LAYER_ID: LayerId = LayerId::from_wire(i64::MIN);
/// Synthetic section id used to track collapse state for the Linked Parts section.
pub const PARTS_SECTION_ID: LayerId = LayerId::from_wire(i64::MIN + 1);

/// The name of a stored operation kind, translated ("pocket" → "Pocket"); a string that names no kind as it is written.
/// (`OpKind::label` names a kind.)
pub fn op_kind_label(kind: &str) -> String {
    OpKind::parse(kind).map_or_else(|| kind.to_string(), OpKind::label)
}

/// What an operation is called: its own name, else its kind.
pub fn operation_name(op: &Operation) -> String {
    if op.name.trim().is_empty() {
        op.p.kind.label()
    } else {
        op.name.trim().to_string()
    }
}

/// What a placed Part instance is called: its own name, else its Part's name, numbered ("Side panel #2") when the Part has more than
/// one instance.
pub fn instance_label(d: &ProjectData, inst: &crate::model::PartInstance) -> String {
    if !inst.name.trim().is_empty() {
        return inst.name.trim().to_string();
    }
    let part = d
        .parts
        .iter()
        .find(|p| p.id == inst.part)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let siblings: Vec<u64> = d
        .instances
        .iter()
        .filter(|i| i.part == inst.part)
        .map(|i| i.id.get())
        .collect();
    if siblings.len() < 2 {
        return part;
    }
    let n = siblings
        .iter()
        .position(|&id| id == inst.id.get())
        .map_or(0, |k| k + 1);
    tr_f("{part} #{n}", &[("part", &part), ("n", &n)])
}

/// The operation with this id, by name.
pub fn operation_name_of(d: &ProjectData, id: OperationId) -> Option<String> {
    d.ops.iter().find(|o| o.id == id).map(operation_name)
}

/// Geometry/unit kind for icon display, independent of translations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Point,
    Circle,
    Ellipse,
    Rect,
    Line,
    OpenPath,
    Shape,
    /// A native curve shape (CV2a): lines, arcs and cubics, kept exactly.
    Curve,
    Text,
    Group,
    Part,
    PartInstance,
}

/// Which layer(s) a row's shapes belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerRef {
    /// Every shape of the row is on this layer id.
    Single(LayerId),
    /// A legacy/hand-edited group whose shapes span multiple layers (sorted unique layer ids).
    Mixed(Vec<LayerId>),
}

impl LayerRef {
    /// The single layer id when all shapes share one layer.
    pub fn single(&self) -> Option<LayerId> {
        match self {
            LayerRef::Single(id) => Some(*id),
            LayerRef::Mixed(_) => None,
        }
    }
}

fn row_kind_name(rk: RowKind) -> &'static str {
    match rk {
        RowKind::Point => n_("Point"),
        RowKind::Circle => n_("Circle"),
        RowKind::Ellipse => n_("Ellipse"),
        RowKind::Rect => n_("Rectangle"),
        RowKind::Line => n_("Line"),
        RowKind::OpenPath => n_("Open path"),
        RowKind::Curve => n_("Curve"),
        _ => n_("Shape"),
    }
}

/// What kind of shape this is, untranslated (a key for `tr`).
pub fn shape_kind(l: &LoopData) -> &'static str {
    row_kind_name(shape_row_kind(l))
}

/// What kind of shape this is, translated, with a curve's makeup: "Curve (3 lines, 1 arc, 2 curves)", so that a curve
/// kept exactly is told from a polyline ("Shape", "Open path") wherever the kind is shown.
pub fn shape_kind_text(l: &LoopData) -> String {
    let native = l.native();
    let kind = tr_dyn(row_kind_name(shape_row_kind_with(l, native)));
    match native {
        Some(n) => tr_f(
            "{kind} ({parts})",
            &[("kind", &kind), ("parts", &curve_makeup(n.contour()))],
        ),
        None => kind,
    }
}

/// The segments a curve is made of, counted by kind: "3 lines, 1 arc, 2 curves" (kinds it has none of are left out).
pub fn curve_makeup(c: &crate::curve::Contour) -> String {
    use crate::curve::Seg;
    let count = |f: fn(&Seg) -> bool| c.segs.iter().filter(|s| f(s)).count() as u64;
    let (lines, arcs, cubics) = (
        count(|s| matches!(s, Seg::Line { .. })),
        count(|s| matches!(s, Seg::Arc { .. })),
        count(|s| matches!(s, Seg::Cubic { .. })),
    );
    [
        (lines > 0).then(|| crate::i18n::tr_n(lines, "{n} line", "{n} lines")),
        (arcs > 0).then(|| crate::i18n::tr_n(arcs, "{n} arc", "{n} arcs")),
        (cubics > 0).then(|| crate::i18n::tr_n(cubics, "{n} curve", "{n} curves")),
    ]
    .into_iter()
    .flatten()
    // the separator is the language's: a list joined item by item through a translated pattern
    .reduce(|list, item| crate::i18n::tr_f("{list}, {item}", &[("list", &list), ("item", &item)]))
    .unwrap_or_default()
}

fn shape_row_kind_with(l: &LoopData, native: Option<&crate::model::native::Native>) -> RowKind {
    if let Some(n) = native {
        // the Circle tool's exact circle is a circle, as a drawn one is
        if n.contour().circle().is_some() {
            RowKind::Circle
        } else {
            RowKind::Curve
        }
    } else if l.pt.is_some() {
        RowKind::Point
    } else if l.cr.is_some() {
        RowKind::Circle
    } else if l.el.is_some() {
        RowKind::Ellipse
    } else if l.rc.is_some() {
        RowKind::Rect
    } else if l.c == 0 {
        if l.pts.len() <= 4 {
            RowKind::Line
        } else {
            RowKind::OpenPath
        }
    } else {
        RowKind::Shape
    }
}

/// Typed geometry kind of a single shape.
pub fn shape_row_kind(l: &LoopData) -> RowKind {
    shape_row_kind_with(l, l.native())
}

/// One row of the object list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The shapes the row stands for, by id (`LoopData::id`), in drawing order.
    pub shapes: Vec<ObjectId>,
    /// The name shown: the user's, else the placed text's name, else the kind and a number ("Circle 2").
    pub label: String,
    /// The user named it.
    pub named: bool,
    /// What it is, translated ("Circle", "Text", "Group of 4").
    pub kind: String,
    /// Typed geometry/unit kind for picking a row icon.
    pub row_kind: RowKind,
    /// Layer membership of the row's shapes (never silently collapsed to the first shape if mixed).
    pub layer: LayerRef,
    /// Every shape of the row is hidden / locked by its own flag.
    pub hidden: bool,
    pub locked: bool,
    /// Hidden or locked by its layer or a locked import, which the row's own buttons do not change.
    pub layer_hidden: bool,
    pub layer_locked: bool,
    /// The operations that use any of its shapes, by id, in the order of the operation list.
    pub ops: Vec<OperationId>,
    /// A Part's row (its id): `shapes` are its instances, and renaming it renames the Part.
    pub part: Option<ObjectId>,
    /// An instance's row: `shapes` is the instance.
    pub instance: bool,
    /// Every instance of the row is not cut (`PartInstance::skip`).
    pub skipped: bool,
    /// Indented under its Part.
    pub depth: u8,
}

/// One visible entry in the flattened Objects tree, ready for virtualized rendering (`ScrollArea::show_rows`).
#[derive(Debug, Clone, PartialEq)]
pub enum TreeItem {
    /// A drawing layer container header.
    Layer {
        layer: Layer,
        /// Total object units on this layer (before search filtering).
        total_count: usize,
        /// Matching object units under this layer (equals `total_count` when query is empty).
        shown_count: usize,
        /// Operations that cut this whole layer (`OpParams::layers`).
        layer_ops: Vec<OperationId>,
        /// Whether this layer's children are currently shown.
        expanded: bool,
        /// Whether new shapes are drawn on this layer (`ProjectData::active_layer`).
        active: bool,
    },
    /// Synthetic bucket shown only when legacy/hand-edited groups span multiple layers.
    MixedHeader { count: usize, expanded: bool },
    /// Collapsible section header for Linked Parts and their instances (shown when `ProjectData::parts` is non-empty).
    PartsHeader { count: usize, expanded: bool },
    /// An object, Part, or Part instance row nested under its header, indexing into [`Tree::rows`].
    Object { row_index: usize },
}

/// Flattened hierarchical Objects view built from `ProjectData`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    /// Every object row in the project, in drawing order.
    pub rows: Arc<[Row]>,
    /// Visible flattened items (layer headers and expanded object rows), in display order.
    pub items: Vec<TreeItem>,
    /// Indices into `rows` of all objects matching the current search query.
    pub matched_rows: Vec<usize>,
    /// Number of object rows hidden by their own eye flag (`Row::hidden`).
    pub hidden_objects: usize,
    /// Whether any layer is hidden.
    pub any_layer_hidden: bool,
}

/// The name of the thing shape `id` belongs to, as the object list shows it.
pub fn shape_label(d: &ProjectData, id: ObjectId) -> String {
    let unit = crate::selection::unit_of(d, &[id]);
    rows_for(d, &[unit])
        .pop()
        .map(|r| r.label)
        .unwrap_or_default()
}

/// The rows of the object list, one per unit, in drawing order.
pub fn rows(d: &ProjectData) -> Vec<Row> {
    let index = crate::selection::Units::new(d);
    let mut seen: HashSet<ObjectId> = HashSet::with_capacity(d.loops.len());
    let mut units = Vec::new();
    for l in &d.loops {
        if seen.contains(&l.id) {
            continue;
        }
        let unit = index.resolve(&[l.id]);
        seen.extend(unit.iter().copied());
        units.push(unit);
    }
    let mut out = rows_for(d, &units);
    out.extend(part_rows(d));
    out
}

pub(crate) fn part_names(d: &ProjectData) -> HashSet<&str> {
    d.parts.iter().map(|p| p.name.trim()).collect()
}

fn rows_for(d: &ProjectData, units: &[Vec<ObjectId>]) -> Vec<Row> {
    let text_groups: HashSet<i64> = d
        .groups
        .iter()
        .filter(|g| g.text.is_some())
        .map(|g| g.id)
        .collect();
    let locked_groups: HashSet<i64> = d.groups.iter().filter(|g| g.locked).map(|g| g.id).collect();
    let hidden_layers: HashSet<LayerId> =
        d.layers.iter().filter(|l| l.hidden).map(|l| l.id).collect();
    let locked_layers: HashSet<LayerId> =
        d.layers.iter().filter(|l| l.locked).map(|l| l.id).collect();
    let valid_layers: HashSet<LayerId> = d.layers.iter().map(|l| l.id).collect();
    let layer_of = |l: &LoopData| -> LayerId {
        let id = l.lay.unwrap_or(LayerId::FIRST);
        if id == LayerId::FIRST || valid_layers.contains(&id) {
            id
        } else {
            LayerId::FIRST
        }
    };

    // "Circle 1", "Circle 2", ... count the standalone shapes of each kind over the whole drawing
    // (including individual shapes from an SVG/DXF import), so a number stays with its shape while filtered.
    let mut counts: HashMap<&'static str, usize> = Default::default();
    let mut numbered: HashMap<ObjectId, usize> = Default::default();
    let mut kinds: HashMap<ObjectId, (RowKind, Option<&crate::model::native::Native>)> =
        HashMap::with_capacity(d.loops.len());
    for l in d.loops.iter() {
        let in_text = l.grp.is_some_and(|g| text_groups.contains(&g));
        if in_text {
            continue;
        }
        let native = l.native();
        let rk = shape_row_kind_with(l, native);
        kinds.insert(l.id, (rk, native));
        let n = counts.entry(row_kind_name(rk)).or_default();
        *n += 1;
        numbered.insert(l.id, *n);
    }
    let by_id: HashMap<crate::ids::ObjectId, &LoopData> =
        d.loops.iter().map(|l| (l.id, l)).collect();
    units
        .iter()
        .filter(|u| !u.is_empty())
        .filter_map(|unit| {
            let loops: Vec<&LoopData> = unit
                .iter()
                .filter_map(|id| by_id.get(id).copied())
                .collect();
            let first = *loops.first()?;
            let own = loops
                .iter()
                .map(|l| l.name.trim())
                .find(|n| !n.is_empty())
                .map(str::to_string);
            let text_group = first
                .grp
                .and_then(|g| d.groups.iter().find(|x| x.id == g && x.text.is_some()))
                .filter(|g| loops.iter().all(|l| l.grp == Some(g.id)));
            let (row_kind, kind, fallback) = if let Some(g) = text_group {
                (RowKind::Text, tr("Text").to_string(), g.name.clone())
            } else if loops.len() > 1 {
                let k = tr_f("Group of {n}", &[("n", &loops.len())]);
                (RowKind::Group, k, tr_f("Group {n}", &[("n", &1)]))
            } else {
                let (rk, native) = kinds.get(&first.id).copied().unwrap_or_else(|| {
                    let native = first.native();
                    (shape_row_kind_with(first, native), native)
                });
                let k = tr_dyn(row_kind_name(rk));
                let kind_text = match native {
                    Some(n) => tr_f(
                        "{kind} ({parts})",
                        &[("kind", &k), ("parts", &curve_makeup(n.contour()))],
                    ),
                    None => k.clone(),
                };
                let n = numbered.get(&unit[0]).copied().unwrap_or(0).max(1);
                (rk, kind_text, format!("{k} {n}"))
            };
            let mut lay_ids: Vec<LayerId> = loops.iter().map(|l| layer_of(l)).collect();
            lay_ids.sort_unstable();
            lay_ids.dedup();
            let layer = match lay_ids.as_slice() {
                [only] => LayerRef::Single(*only),
                _ => LayerRef::Mixed(lay_ids),
            };
            let ops = d
                .ops
                .iter()
                .filter(|o| loops.iter().any(|l| d.op_cuts(o, l)))
                .map(|o| o.id)
                .collect();
            Some(Row {
                shapes: unit.clone(),
                named: own.is_some(),
                label: own.unwrap_or(fallback),
                kind,
                row_kind,
                layer,
                hidden: loops.iter().all(|l| l.hide),
                locked: loops.iter().all(|l| l.lock),
                layer_hidden: !hidden_layers.is_empty()
                    && loops.iter().any(|l| hidden_layers.contains(&layer_of(l))),
                layer_locked: (!locked_layers.is_empty()
                    && loops.iter().any(|l| locked_layers.contains(&layer_of(l))))
                    || (!locked_groups.is_empty()
                        && loops
                            .iter()
                            .any(|l| l.grp.is_some_and(|g| locked_groups.contains(&g)))),
                ops,
                part: None,
                instance: false,
                skipped: false,
                depth: 0,
            })
        })
        .collect()
}

/// The rows of the Parts: one per Part ("Side panel", "Part · 3 instances", which selects every instance), then one per instance
/// under it, in project order.
fn part_rows(d: &ProjectData) -> Vec<Row> {
    let mut out = Vec::new();
    let mut by_part = HashMap::<_, Vec<_>>::new();
    for inst in &d.instances {
        by_part.entry(inst.part).or_default().push(inst);
    }
    // the operations (by index) of each Part; those of the groups nested in it are its operations too
    let cut_by = crate::nesting::gathered(
        d,
        |p| -> HashSet<usize> {
            (d.ops.iter().enumerate())
                .filter(|(_, o)| p.loops.iter().any(|l| d.op_cuts(o, l)))
                .map(|(k, _)| k)
                .collect()
        },
        |all, inner| all.extend(inner),
    );
    let on_locked_layer = crate::locks::by_layer(d);
    for p in &d.parts {
        let Some(insts) = by_part.remove(&p.id) else {
            continue;
        };
        let instance_count = insts.len();
        let cut = cut_by.get(&p.id);
        let ops: Vec<OperationId> = (d.ops.iter().enumerate())
            .filter(|(k, _)| cut.is_some_and(|c| c.contains(k)))
            .map(|(_, o)| o.id)
            .collect();
        out.push(Row {
            shapes: insts.iter().map(|i| i.id).collect(),
            label: p.name.clone(),
            named: true,
            kind: crate::i18n::tr_n(
                insts.len() as u64,
                "Part · {n} instance",
                "Part · {n} instances",
            ),
            row_kind: RowKind::Part,
            layer: LayerRef::Single(LayerId::FIRST),
            hidden: insts.iter().all(|i| i.hide),
            locked: insts.iter().all(|i| i.lock),
            layer_hidden: false,
            layer_locked: insts.iter().any(|i| on_locked_layer(i)),
            ops: ops.clone(),
            part: Some(p.id),
            instance: false,
            skipped: insts.iter().all(|i| i.skip),
            depth: 0,
        });
        for (index, i) in insts.into_iter().enumerate() {
            out.push(Row {
                shapes: vec![i.id],
                label: if !i.name.trim().is_empty() {
                    i.name.trim().to_string()
                } else if instance_count == 1 {
                    p.name.clone()
                } else {
                    tr_f("{part} #{n}", &[("part", &p.name), ("n", &(index + 1))])
                },
                named: !i.name.trim().is_empty(),
                kind: tr("Instance").to_string(),
                row_kind: RowKind::PartInstance,
                layer: LayerRef::Single(LayerId::FIRST),
                hidden: i.hide,
                locked: i.lock,
                layer_hidden: false,
                layer_locked: on_locked_layer(i),
                ops: ops.clone(),
                part: None,
                instance: true,
                skipped: i.skip,
                depth: 1,
            });
        }
    }
    out
}

fn words_match(hay: &str, words: &[String]) -> bool {
    let lower = hay.to_lowercase();
    words.iter().all(|w| lower.contains(w.as_str()))
}

fn row_matches_with(
    row: &Row,
    words: &[String],
    op_names: &HashMap<OperationId, String>,
    layer_names: &HashMap<LayerId, String>,
    loop_import_names: &HashMap<ObjectId, String>,
) -> bool {
    if words.is_empty() {
        return true;
    }
    let mut hay = format!("{} {}", row.label, row.kind);
    for id in &row.ops {
        if let Some(n) = op_names.get(id) {
            hay.push(' ');
            hay.push_str(n);
        }
    }
    if row.part.is_none() && !row.instance {
        match &row.layer {
            LayerRef::Single(id) => {
                if let Some(n) = layer_names.get(id) {
                    hay.push(' ');
                    hay.push_str(n);
                }
            }
            LayerRef::Mixed(ids) => {
                for id in ids {
                    if let Some(n) = layer_names.get(id) {
                        hay.push(' ');
                        hay.push_str(n);
                    }
                }
            }
        }
        if let Some(first) = row.shapes.first() {
            if let Some(n) = loop_import_names.get(first) {
                hay.push(' ');
                hay.push_str(n);
            }
        }
    }
    words_match(&hay, words)
}

/// The row matches every word of `query` (in its name, its kind, its operations, its layer(s), or its import file), ignoring case.
pub fn row_matches(d: &ProjectData, row: &Row, query: &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return true;
    }
    let op_names: HashMap<OperationId, String> =
        d.ops.iter().map(|o| (o.id, operation_name(o))).collect();
    let layer_names: HashMap<LayerId, String> =
        d.all_layers().into_iter().map(|l| (l.id, l.name)).collect();
    let import_names: HashMap<i64, &str> = d
        .groups
        .iter()
        .filter(|g| g.text.is_none())
        .map(|g| (g.id, g.name.as_str()))
        .collect();
    let mut loop_import_names = HashMap::new();
    if let Some(&first) = row.shapes.first() {
        if let Some(name) = d
            .loops
            .iter()
            .find(|l| l.id == first)
            .and_then(|l| l.grp)
            .and_then(|g| import_names.get(&g))
        {
            loop_import_names.insert(first, (*name).to_string());
        }
    }
    row_matches_with(row, &words, &op_names, &layer_names, &loop_import_names)
}

/// Document-derived data reused when the query or expansion state changes.
pub struct ObjectIndex {
    pub rows: Arc<[Row]>,
    pub op_names: HashMap<OperationId, String>,
    pub layer_names: HashMap<LayerId, String>,
    pub object_count: usize,
    layers: Vec<(Layer, Vec<OperationId>)>,
    active_layer: LayerId,
    loop_import_names: HashMap<ObjectId, String>,
    by_layer: HashMap<LayerId, Vec<usize>>,
    mixed: Vec<usize>,
    part_indices: Vec<usize>,
    hidden_objects: usize,
    any_layer_hidden: bool,
}

impl ObjectIndex {
    pub fn new(d: &ProjectData) -> Self {
        let rows: Arc<[Row]> = rows(d).into();
        let all_layers = d.all_layers();
        let op_names = d.ops.iter().map(|o| (o.id, operation_name(o))).collect();
        let layer_names = all_layers.iter().map(|l| (l.id, l.name.clone())).collect();
        let import_names: HashMap<_, _> = d
            .groups
            .iter()
            .filter(|g| g.text.is_none())
            .map(|g| (g.id, &g.name))
            .collect();
        let loop_import_names = if import_names.is_empty() {
            HashMap::new()
        } else {
            d.loops
                .iter()
                .filter_map(|l| {
                    l.grp
                        .and_then(|g| import_names.get(&g))
                        .map(|n| (l.id, (*n).clone()))
                })
                .collect()
        };
        let mut by_layer = HashMap::<_, Vec<_>>::new();
        let mut mixed = Vec::new();
        let mut part_indices = Vec::new();
        let mut hidden_objects = 0;
        let mut object_count = 0;
        for (idx, row) in rows.iter().enumerate() {
            if row.part.is_none() {
                object_count += 1;
                hidden_objects += usize::from(row.hidden);
            }
            if row.part.is_some() || row.instance {
                part_indices.push(idx);
            } else {
                match row.layer {
                    LayerRef::Single(id) => by_layer.entry(id).or_default().push(idx),
                    LayerRef::Mixed(_) => mixed.push(idx),
                }
            }
        }
        let active_layer = if all_layers.iter().any(|l| l.id == d.active_layer) {
            d.active_layer
        } else {
            LayerId::FIRST
        };
        let any_layer_hidden = all_layers.iter().any(|l| l.hidden);
        let layers = all_layers
            .into_iter()
            .map(|layer| {
                let ops = d
                    .ops_cutting_layer(layer.id)
                    .into_iter()
                    .map(|o| o.id)
                    .collect();
                (layer, ops)
            })
            .collect();
        Self {
            rows,
            op_names,
            layer_names,
            object_count,
            layers,
            active_layer,
            loop_import_names,
            by_layer,
            mixed,
            part_indices,
            hidden_objects,
            any_layer_hidden,
        }
    }

    /// Builds the visible hierarchy, auto-expanding matching sections during search.
    pub fn tree(&self, query: &str, collapsed_layers: &HashSet<LayerId>) -> Tree {
        let Self {
            rows,
            layers,
            op_names,
            layer_names,
            loop_import_names,
            by_layer,
            mixed,
            part_indices,
            hidden_objects,
            any_layer_hidden,
            active_layer,
            ..
        } = self;
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let searching = !words.is_empty();

        let mut items = Vec::with_capacity(layers.len() + rows.len() + 2);
        let mut matched_rows = Vec::new();

        for (layer, layer_ops) in layers {
            let all_on_layer = by_layer.get(&layer.id).map_or(&[][..], Vec::as_slice);
            let total_count = all_on_layer.len();
            let shown: Vec<usize> = if searching {
                all_on_layer
                    .iter()
                    .copied()
                    .filter(|&idx| {
                        row_matches_with(
                            &rows[idx],
                            &words,
                            op_names,
                            layer_names,
                            loop_import_names,
                        )
                    })
                    .collect()
            } else {
                all_on_layer.to_vec()
            };
            if searching && shown.is_empty() && !words_match(&layer.name, &words) {
                continue;
            }
            let expanded = if searching {
                !shown.is_empty()
            } else {
                !collapsed_layers.contains(&layer.id)
            };
            let shown_count = shown.len();
            let active = *active_layer == layer.id;
            items.push(TreeItem::Layer {
                layer: layer.clone(),
                total_count,
                shown_count,
                layer_ops: layer_ops.clone(),
                expanded,
                active,
            });
            matched_rows.extend(shown.iter().copied());
            if expanded {
                for row_index in shown {
                    items.push(TreeItem::Object { row_index });
                }
            }
        }

        if !mixed.is_empty() {
            let shown_mixed: Vec<usize> = if searching {
                mixed
                    .iter()
                    .copied()
                    .filter(|&idx| {
                        row_matches_with(
                            &rows[idx],
                            &words,
                            op_names,
                            layer_names,
                            loop_import_names,
                        )
                    })
                    .collect()
            } else {
                mixed.clone()
            };
            if !shown_mixed.is_empty() {
                let expanded = if searching {
                    true
                } else {
                    !collapsed_layers.contains(&MIXED_LAYER_ID)
                };
                items.push(TreeItem::MixedHeader {
                    count: shown_mixed.len(),
                    expanded,
                });
                matched_rows.extend(shown_mixed.iter().copied());
                if expanded {
                    for row_index in shown_mixed {
                        items.push(TreeItem::Object { row_index });
                    }
                }
            }
        }

        if !part_indices.is_empty() {
            let mut shown_parts = Vec::new();
            let mut part_count = 0;
            for family in part_indices
                .split_inclusive(|&idx| rows.get(idx + 1).is_none_or(|next| !next.instance))
            {
                let [parent, children @ ..] = family else {
                    continue;
                };
                let matches = |idx| {
                    row_matches_with(&rows[idx], &words, op_names, layer_names, loop_import_names)
                };
                let parent_matches = matches(*parent);
                let matching_children: Vec<_> = children
                    .iter()
                    .copied()
                    .filter(|&idx| matches(idx))
                    .collect();
                if !parent_matches && matching_children.is_empty() {
                    continue;
                }
                part_count += 1;
                shown_parts.push(*parent);
                if parent_matches {
                    matched_rows.push(*parent);
                }
                shown_parts.extend(matching_children.iter().copied());
                matched_rows.extend(matching_children);
            }
            if !shown_parts.is_empty() {
                let expanded = searching || !collapsed_layers.contains(&PARTS_SECTION_ID);
                items.push(TreeItem::PartsHeader {
                    count: part_count,
                    expanded,
                });
                if expanded {
                    for row_index in shown_parts {
                        items.push(TreeItem::Object { row_index });
                    }
                }
            }
        }

        Tree {
            rows: Arc::clone(rows),
            items,
            matched_rows,
            hidden_objects: *hidden_objects,
            any_layer_hidden: *any_layer_hidden,
        }
    }
}

/// Builds a one-off view of the Objects tree.
pub fn tree(d: &ProjectData, query: &str, collapsed_layers: &HashSet<LayerId>) -> Tree {
    ObjectIndex::new(d).tree(query, collapsed_layers)
}

/// Number of object units on layer `layer_id` (matching the unified Objects tree).
pub fn layer_object_count(d: &ProjectData, layer_id: LayerId) -> usize {
    rows(d)
        .into_iter()
        .filter(|r| r.part.is_none() && !r.instance && r.layer == LayerRef::Single(layer_id))
        .count()
}

/// Whether objects can be moved onto this layer.
pub fn layer_accepts_objects(d: &ProjectData, target: LayerId) -> bool {
    d.layers
        .iter()
        .find(|l| l.id == target)
        .map_or(target == LayerId::FIRST, |l| !l.locked && !l.hidden)
}

/// Resolves all source objects of a whole-unit layer move: loose shapes, and shapes of groups by their own ids, which then move in
/// every copy of the group. Hidden geometry and locked objects, layers and imports cannot be moved. A placed group as a whole has no
/// layer to change.
pub fn layer_move_sources(d: &ProjectData, shapes: &[ObjectId]) -> Option<HashSet<ObjectId>> {
    if shapes.is_empty() {
        return None;
    }
    let asked: Selection = shapes.iter().copied().collect();
    let mut unit = Selection::new();
    let places =
        std::iter::once((None, &d.loops)).chain(d.parts.iter().map(|p| (Some(p.id), &p.loops)));
    for (scope, loops) in places {
        if loops.iter().any(|l| asked.contains(&l.id)) {
            unit.extend(crate::why::groups::whole(d, scope, &asked));
        }
    }
    let all = d.loops.iter().chain(d.parts.iter().flat_map(|p| &p.loops));
    let mut found = 0;
    for l in all.filter(|l| unit.contains(&l.id)) {
        if d.shape_hidden(l) {
            return None;
        }
        found += 1;
    }
    let movable =
        found == unit.len() && asked.is_subset(&unit) && !crate::locks::selection(d, &unit);
    movable.then(|| unit.into_iter().collect())
}

/// Validates the sources and destination of a whole-unit layer move.
pub(crate) fn layer_move(
    d: &ProjectData,
    shapes: &[ObjectId],
    target: LayerId,
) -> Option<HashSet<ObjectId>> {
    if !layer_accepts_objects(d, target) {
        return None;
    }
    layer_move_sources(d, shapes)
}

/// Moves whole selection units onto an available layer. Returns whether any shape moved.
pub fn move_to_layer(d: &mut ProjectData, shapes: &[ObjectId], layer_id: LayerId) -> bool {
    let Some(unit) = layer_move(d, shapes, layer_id) else {
        return false;
    };
    let lay = (layer_id != LayerId::FIRST).then_some(layer_id);
    let mut changed = false;
    let inside = d.parts.iter_mut().flat_map(|p| &mut p.loops);
    for l in d.loops.iter_mut().chain(inside) {
        if unit.contains(&l.id) && l.lay != lay {
            l.lay = lay;
            changed = true;
        }
    }
    changed
}

/// Operation membership changes, counted per machinable shape including expanded copies.
pub fn assignment_changes(
    before: &ProjectData,
    after: &ProjectData,
) -> Vec<(OperationId, usize, usize)> {
    if before
        .ops
        .iter()
        .chain(&after.ops)
        .all(|o| o.p.layers.is_empty())
    {
        return Vec::new();
    }
    let before = crate::expand::cutting(before);
    let after = crate::expand::cutting(after);
    let mut membership = HashSet::new();
    for l in &before.loops {
        membership.extend(
            before
                .ops
                .iter()
                .filter(|o| l.uses_operation(o.id))
                .map(|o| (o.id, l.id)),
        );
    }
    let mut added = HashMap::<_, usize>::new();
    for l in &after.loops {
        for o in after.ops.iter().filter(|o| l.uses_operation(o.id)) {
            if !membership.remove(&(o.id, l.id)) {
                *added.entry(o.id).or_default() += 1;
            }
        }
    }
    let mut removed = HashMap::<_, usize>::new();
    for (op, _) in membership {
        *removed.entry(op).or_default() += 1;
    }
    before
        .ops
        .iter()
        .filter_map(|o| {
            let added = added.remove(&o.id).unwrap_or_default();
            let removed = removed.remove(&o.id).unwrap_or_default();
            (added != 0 || removed != 0).then_some((o.id, added, removed))
        })
        .collect()
}

/// Everything visible on layer `layer_id`: the loose shapes, a text or linked feature as a whole, and the shapes of placed groups at
/// any depth, each by its own id. That id stands for the shape in every copy of the group: what is done with it, as an operation or
/// another layer, is done in all of them. A shape that no visible copy shows is left out.
pub fn select_layer(d: &ProjectData, layer_id: LayerId) -> Selection {
    if d.layer_hidden(layer_id) {
        return Selection::new();
    }
    let on_layer = |l: &&LoopData| !l.hide && d.layer_of(l) == layer_id;
    let units = crate::selection::Units::new(d);
    let mut out = Selection::new();
    for l in d.loops.iter().filter(on_layer) {
        if !out.contains(&l.id) {
            out.extend(units.resolve(&[l.id]));
        }
    }
    // a unit can have hidden members
    let hidden = d.loops.iter().filter(|l| d.shape_hidden(l));
    for l in hidden {
        out.remove(&l.id);
    }
    let shown = crate::nesting::placed_counts(d, |i| !i.hide);
    let parts = d.parts.iter().filter(|p| shown.contains_key(&p.id));
    out.extend(parts.flat_map(|p| p.loops.iter().filter(on_layer).map(|l| l.id)));
    out
}

/// Deleting a layer relocates its contents to the first layer, so their locks apply here too.
pub fn can_delete_layer(d: &ProjectData, layer_id: LayerId) -> bool {
    layer_id != LayerId::FIRST
        && d.layers.iter().any(|l| l.id == layer_id && !l.locked)
        && !d.layer_locked(LayerId::FIRST)
        && d.loops
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.loops))
            .filter(|l| l.lay == Some(layer_id))
            .all(|l| !crate::document::loop_locked_ref_in(d, l))
}

/// Deletes layer `layer_id` (refusing Layer 0), moving its shapes to Layer 0, cleaning layer-based operations,
/// and updating `active_layer` if needed. Returns `true` when the layer was removed.
pub fn delete_layer(d: &mut ProjectData, layer_id: LayerId) -> bool {
    can_delete_layer(d, layer_id) && d.remove_layer(layer_id)
}

/// Names the shapes of a row (the whole unit carries the name). An empty name takes it away. The text is kept as typed (a field being
/// typed in needs its spaces); the list shows it trimmed. True when something changed.
pub fn set_name(d: &mut ProjectData, shapes: &[ObjectId], name: &str) -> bool {
    let name = if name.trim().is_empty() { "" } else { name };
    let first = shapes.first().copied();
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    for l in &mut d.loops {
        if !set.contains(&l.id) {
            continue;
        }
        // the first shape holds the name; the others of the unit lose any older one, so the row shows one name
        let want = if Some(l.id) == first { name } else { "" };
        if l.name != want {
            l.name = want.to_string();
            changed = true;
        }
    }
    for i in d.instances.iter_mut().filter(|i| set.contains(&i.id)) {
        if i.name != name {
            i.name = name.to_string();
            changed = true;
        }
    }
    changed
}

/// Renames a Part (its row in the list); an empty name is refused, since a Part is always called something. True when it changed.
pub fn rename_part(d: &mut ProjectData, part: ObjectId, name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    match d.parts.iter_mut().find(|p| p.id == part) {
        Some(p) if p.name != name => {
            p.name = name.to_string();
            true
        }
        _ => false,
    }
}

/// Hides or shows, locks or unlocks the shapes of a row. True when something changed.
pub fn set_hidden(d: &mut ProjectData, shapes: &[ObjectId], hidden: bool) -> bool {
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    for l in &mut d.loops {
        if set.contains(&l.id) {
            changed |= l.hide != hidden;
            l.hide = hidden;
        }
    }
    // a group in a group too, by its own id
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in d.instances.iter_mut().chain(nested) {
        if set.contains(&i.id) {
            changed |= i.hide != hidden;
            i.hide = hidden;
        }
    }
    changed
}
pub fn set_locked(d: &mut ProjectData, shapes: &[ObjectId], locked: bool) -> bool {
    let set: HashSet<ObjectId> = shapes.iter().copied().collect();
    let mut changed = false;
    // the lock on a whole text or drawing goes with that of its shapes: what stays locked keeps a lock of its own
    if !locked {
        let of = |g: &crate::model::ShapeGroup, l: &LoopData| l.grp == Some(g.id);
        for g in d.groups.iter_mut().filter(|g| g.locked) {
            if !d.loops.iter().any(|l| of(g, l) && set.contains(&l.id)) {
                continue;
            }
            g.locked = false;
            changed = true;
            let others = d.loops.iter_mut().filter(|l| of(g, l));
            for l in others.filter(|l| !set.contains(&l.id)) {
                l.lock = true;
            }
        }
    }
    for l in &mut d.loops {
        if set.contains(&l.id) {
            changed |= l.lock != locked;
            l.lock = locked;
        }
    }
    // a group in a group too, by its own id
    let nested = d.parts.iter_mut().flat_map(|p| &mut p.children);
    for i in d.instances.iter_mut().chain(nested) {
        if set.contains(&i.id) {
            changed |= i.lock != locked;
            i.lock = locked;
        }
    }
    changed
}

#[cfg(test)]
mod tests;
