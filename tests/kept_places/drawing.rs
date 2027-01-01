//! A random drawing of everything that can hold a tab, a chosen start or a rounded corner: polylines, curves, primitives, a text, a box
//! and linked outlines, on the drawing, in groups in groups, mirrored and turned, and in linked copies.
use super::boards;
use super::seen::{self, shape, P};
use crate::sheet_tools::{fingers_right, slotted, work};
use patiocnc_core::commands::{self, generate, groups, linked, modify, scripted, tabs};
use patiocnc_core::curve::Contour;
use patiocnc_core::document::Document;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldContext, FieldValue, Values};
use patiocnc_core::shapes::linked::Feature;
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::shapes::{self, Drawing, LinkedOffset, OffsetSide};
use patiocnc_core::text::{text_loops, Align, Flow, TextStyle};
use patiocnc_core::tools::fingers::FINGERS;
use patiocnc_core::tools::fit_joints::FIT_JOINTS;
use patiocnc_core::tools::{boxes, ShapeTool, ToolContext};

#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % n.max(1)
    }
    pub fn unit(&mut self) -> f64 {
        self.below(1_000_000) as f64 / 1e6
    }
    pub fn from(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    pub fn chance(&mut self, of: usize) -> bool {
        self.below(of) == 0
    }
    pub fn of<T: Clone>(&mut self, v: &[T]) -> Option<T> {
        (!v.is_empty()).then(|| v[self.below(v.len())].clone())
    }
}

const FONT: &[u8] = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf");

/// How far apart the shapes are.
const CELL: f64 = 90.0;

/// The corners of an uneven outline round `c`, no two edges alike.
pub fn corners(r: &mut Rng, c: P, n: usize) -> Vec<P> {
    let turn = r.unit();
    let corner = |k: usize| {
        let a = (k as f64 + turn) / n as f64 * std::f64::consts::TAU;
        let len = r.from(17.0, 27.0);
        [c[0] + len * a.cos(), c[1] + len * a.sin()]
    };
    (0..n).map(corner).collect()
}

/// A closed curve through uneven corners, its edges lines, arcs and curves.
pub fn curve(r: &mut Rng, c: P) -> Contour {
    let n = 4 + r.below(3);
    let v = corners(r, c, n);
    let mut out = Contour::new(v[0]);
    for k in 0..n {
        let (a, b) = (v[k], v[(k + 1) % n]);
        let on = |t: f64, off: f64| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0].hypot(d[1]);
            [
                a[0] + d[0] * t + d[1] / len * off,
                a[1] + d[1] * t - d[0] / len * off,
            ]
        };
        out = match r.below(3) {
            0 => out.arc(b, r.from(0.05, 0.3)),
            1 => out.cubic(on(0.3, r.from(1.0, 4.0)), on(0.7, r.from(1.0, 4.0)), b),
            _ => out.line(b),
        };
    }
    out.close().expect("closes")
}

/// One closed shape round `c`.
pub fn closed(r: &mut Rng, c: P) -> LoopData {
    let (w, h) = (r.from(14.0, 24.0), r.from(12.0, 22.0));
    let (a, b) = ([c[0] - w, c[1] - h], [c[0] + w, c[1] + h]);
    let radius = r.from(2.0, 8.0);
    let angle = r.from(0.0, 1.0);
    let drawn = |d: Drawing| d.shape().expect("a shape");
    match r.below(12) {
        0 | 1 => {
            let n = 3 + r.below(5);
            shapes::new_poly(&corners(r, c, n), true, None).expect("a polygon")
        }
        2 => shapes::new_rect(a, b, 0.0, None),
        3 => shapes::new_rect(a, b, radius, None),
        4 => shapes::new_ellipse(a, b, None),
        5 => drawn(Drawing::Rect { a, b, radius: 0.0 }),
        6 => drawn(Drawing::Rect { a, b, radius }),
        7 => drawn(Drawing::Ellipse { a, b }),
        8 => drawn(Drawing::Polygon {
            centre: c,
            radius: w,
            angle,
            corners: 3 + r.below(6) as u32,
            ratio: r.chance(2).then_some(0.5),
        }),
        _ => {
            let mut l = LoopData::default();
            l.set_native(curve(r, c), None).expect("a curve");
            l
        }
    }
}

/// Two outlines that are drawn over themselves: one round `c` with a slit or an island on a bridge of no width, and one round `x` that
/// crosses itself.
fn over_itself(r: &mut Rng, c: P, x: P) -> [LoopData; 2] {
    let (w, h) = (r.from(20.0, 26.0), r.from(18.0, 24.0));
    let (at, up) = (r.from(-0.4, 0.4) * w, r.from(-0.6, -0.3) * h);
    let (a, b, top) = (at - r.from(3.0, 9.0), at + r.from(3.0, 9.0), up + h);
    let mut v = vec![[-w, -h], [at, -h], [at, up]];
    match r.below(3) {
        0 => {}
        1 => v.extend([[a, up], [a, top], [b, top], [b, up], [at, up]]),
        _ => v.extend([[at, top], [b, top], [b, up], [at, up]]),
    }
    v.extend([[at, -h], [w, -h], [w, h], [-w, h]]);
    let first = r.below(v.len());
    v.rotate_left(first);
    let on: Vec<P> = v.iter().map(|p| [c[0] + p[0], c[1] + p[1]]).collect();
    let n = 5 + r.below(3);
    let mut across = corners(r, x, n);
    for k in 0..n {
        let to = r.below(n);
        across.swap(k, to);
    }
    [on, across].map(|v| {
        let mut l = shapes::new_poly(&v, true, None).expect("an outline");
        if r.chance(2) {
            l.lift_native().expect("a curve");
        }
        l
    })
}

/// Long, narrow plates with round corners, polylines and now and then a curve: another width leaves most of their outline where it was.
fn long(r: &mut Rng) -> [LoopData; 2] {
    [([400.0, 60.0], 8.0), ([300.0, 18.0], 5.0)].map(|([w, h], most)| {
        let a = [r.from(10.0, 30.0), 1000.0 + 2.0 * h + r.from(0.0, 9.0)];
        let (b, radius) = ([a[0] + w, a[1] + h], r.from(2.0, most));
        match r.chance(4) {
            true => (Drawing::Rect { a, b, radius }).shape().expect("a plate"),
            false => shapes::new_rect(a, b, radius, None),
        }
    })
}

/// An open path round `c`, a polyline or a curve.
fn open(r: &mut Rng, c: P) -> LoopData {
    let v = corners(r, c, 5);
    if r.chance(2) {
        return shapes::new_poly(&v[..4], false, None).expect("a path");
    }
    let c = Contour::new(v[0]).line(v[1]).arc(v[2], 0.2).line(v[3]);
    let mut l = LoopData::default();
    l.set_native(c, None).expect("a curve");
    l
}

pub fn text(content: &str, at: P, size: f64) -> (Vec<LoopData>, TextSpec) {
    let style = TextStyle::plain(size, 0.0, Align::Left);
    let loops = text_loops(FONT, 0, content, style, at, None).expect("letters");
    let spec = serde_json::json!({
        "content": content, "font": "Inter SemiBold", "size": size, "spacing": 0.0,
        "align": Align::Left, "flow": Flow::Straight,
    });
    (loops, serde_json::from_value(spec).expect("a text"))
}

pub fn values(t: &dyn ShapeTool, set: &[(&str, FieldValue)]) -> Values {
    let mut v = Values::defaults(t.descriptor().fields);
    for (k, x) in set {
        v.set(k, x.clone(), &FieldContext::default())
            .expect("a value");
    }
    v
}

pub fn document(data: ProjectData) -> Document {
    let file = ProjectFile {
        data,
        ..shapes::blank_project()
    };
    let mut doc = Document::new(file, String::new());
    scripted::run(&mut doc, None, |_| {}).expect("settles");
    doc
}

/// The operations tabs are put on.
pub fn holding(d: &ProjectData) -> Vec<OperationId> {
    let holds = |o: &&Operation| o.p.tab_pts.is_some();
    d.ops.iter().filter(holds).map(|o| o.id).collect()
}

/// Puts up to three tabs, and now and then a start, at random places of the loose shape `id`.
pub fn mark(doc: &mut Document, r: &mut Rng, id: ObjectId) {
    let Some(l) = doc.data().loops.iter().find(|l| l.id == id) else {
        return;
    };
    if !l.closed() || l.pt.is_some() {
        return;
    }
    let line = seen::Line::of(l);
    let ops: Vec<_> = (holding(doc.data()).into_iter())
        .filter(|o| l.uses_operation(*o))
        .collect();
    for op in ops {
        let from = r.unit();
        for k in 0..r.below(4) {
            // now and then on a node
            let s = match r.chance(6) {
                true => line.node(r.below(line.nodes.len())).1,
                false => (from + (k as f64 + 0.6 * r.unit()) / 4.0) * line.len(),
            };
            let anchor = shapes::tab_anchor(&doc.data().loops, id, line.at(s));
            let near = |t: &TabPt| {
                let on = shapes::tab_resolve(&doc.data().loops, op, t);
                on.is_some_and(|(p, _)| seen::far(p, line.at(s)) < 0.5)
            };
            let o = doc.data().ops.iter().find(|o| o.id == op).expect("there");
            if (o.p.tab_pts.iter().flatten()).any(|t| t.s == id && near(t)) {
                continue;
            }
            tabs::add(doc, op, anchor.expect("an outline")).expect("a tab");
        }
    }
    if r.chance(2) {
        let p = line.at(r.unit() * line.len());
        scripted::run(doc, None, |d| {
            let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
            seen::start_at(l, p);
        })
        .expect("a start");
    }
}

/// Puts up to three tabs on the loose shape `id` while it is open, as one has that was opened.
pub fn waiting(doc: &mut Document, r: &mut Rng, id: ObjectId) {
    let Some(l) = doc.data().loops.iter().find(|l| l.id == id) else {
        return;
    };
    if l.closed()
        || doc
            .data()
            .ops
            .iter()
            .any(|o| o.p.tab_pts.iter().flatten().any(|t| t.s == id))
    {
        return;
    }
    let line = seen::Line::of(l);
    let mut tabs = vec![];
    for op in holding(doc.data())
        .into_iter()
        .filter(|o| l.uses_operation(*o))
    {
        let from = r.unit();
        for k in 0..r.below(4) {
            let p = line.at((from + k as f64 + 0.6 * r.unit()) / 4.0 * line.len());
            tabs.extend(seen::place_on(l, p).map(|place| (op, TabPt { s: id, place })));
        }
    }
    scripted::run(doc, None, |d| {
        for (op, t) in tabs {
            let o = d.ops.iter_mut().find(|o| o.id == op).expect("there");
            o.p.tab_pts.get_or_insert_default().push(t);
        }
    })
    .expect("tabs");
}

/// The corners of `l` a fillet of `mm` can round, some of them, by the places of their nodes.
pub fn sharp(r: &mut Rng, l: &LoopData, mm: f64) -> Vec<usize> {
    let n = l
        .native()
        .map_or(l.pts.len() / 2, |n| n.contour().node_count());
    let fits = |k: &usize| {
        let one = l.numbers_of_nodes(&[*k].into());
        let made = shapes::round_corners_at(l, shapes::CornerKind::Fillet, mm, Some(&one));
        made.is_some_and(|(_, done, held)| done == 1 && held == 0)
    };
    let all: Vec<usize> = (0..n).filter(fits).collect();
    let some: Vec<usize> = all.iter().copied().filter(|_| r.chance(2)).collect();
    if some.is_empty() {
        all.into_iter().take(1).collect()
    } else {
        some
    }
}

/// Adds a linked outline that follows the loose shape `id`, when one can be made. Returns its outlines.
pub fn follow(doc: &mut Document, r: &mut Rng, id: ObjectId, kind: usize) -> Vec<ObjectId> {
    let Some(l) = doc.data().loops.iter().find(|l| l.id == id) else {
        return vec![];
    };
    let feature = match kind {
        0 => Feature::Offset {
            offset: LinkedOffset {
                source: id,
                distance_mm: r.from(1.0, 3.0),
                side: OffsetSide::Outside,
            },
        },
        1 => {
            let picked = sharp(r, l, 2.0);
            if picked.is_empty() {
                return vec![];
            }
            seen::fillet(l, 2.0, &picked)
        }
        _ => Feature::Tile {
            fill: TileFill {
                boundary: id,
                keep_outs: vec![],
                pattern: Pattern::Preset {
                    shape: Preset::Diamond,
                    size_mm: 14.0,
                    coverage: 0.7,
                },
                offset_mm: [1.0, 0.5],
                rotation_deg: 0.0,
                edges: EdgeTreatment::Trim { min_area_mm2: 4.0 },
            },
        },
    };
    match linked::put(doc, None, feature, None).expect("a step").value {
        Ok(ids) => ids.into_iter().collect(),
        Err(_) => vec![],
    }
}

pub fn assign(doc: &mut Document, ids: &[ObjectId], op: OperationId) {
    let sel: Selection = ids.iter().copied().collect();
    scripted::run(doc, None, |d| {
        for l in d.loops.iter_mut().filter(|l| sel.contains(&l.id)) {
            l.add_operation(op);
        }
    })
    .expect("cut");
}

/// A drawing with two operations that hold tabs.
pub fn drawing(r: &mut Rng, seed: u64) -> Document {
    drawing_with(r, seed, None)
}

/// [`drawing`] with a box of the size `of`, when it has one.
pub fn drawing_with(r: &mut Rng, seed: u64, of: Option<[f64; 3]>) -> Document {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (1500.0, 1500.0);
    let mut doc = document(d);
    let mut cells: Vec<P> = (0..24)
        .map(|k| {
            let cell = |k: usize| (k as f64 + 0.6) * CELL;
            [cell(k % 6), cell(k / 6)]
        })
        .collect();
    // off the grid of whole numbers
    let mut cell = |r: &mut Rng| {
        let c = cells.swap_remove(r.below(cells.len()));
        [c[0] + r.from(-3.0, 3.0), c[1] + r.from(-3.0, 3.0)]
    };
    let mut loops: Vec<LoopData> = (0..7)
        .map(|_| {
            let c = cell(r);
            closed(r, c)
        })
        .collect();
    let c = cell(r);
    loops.push(open(r, c));
    let (c, x) = (cell(r), cell(r));
    loops.extend(over_itself(r, c, x));
    let ids = commands::add_shapes(&mut doc, None, loops)
        .expect("shapes")
        .value;
    let sel: Selection = ids.iter().copied().collect();
    for kind in [OpKind::Outside, OpKind::Online] {
        commands::add_operation(&mut doc, &sel, kind).expect("an operation");
    }
    scripted::run(&mut doc, None, |d| {
        for o in d.ops.iter_mut().rev().take(2) {
            (o.p.tabs, o.p.tab_pts) = (true, Some(vec![]));
        }
    })
    .expect("tabs");
    let ops = holding(doc.data());
    let mut all = ids.clone();
    for kind in 0..3 {
        if r.chance(2) {
            let id = ids[r.below(7)];
            let made = follow(&mut doc, r, id, kind);
            assign(&mut doc, &made, ops[kind % ops.len()]);
            // a tile fill has many
            all.extend(made.into_iter().take(3));
        }
    }
    if seed.is_multiple_of(3) {
        let c = cell(r);
        let (letters, spec) = text("Abi", [c[0] - 25.0, c[1] - 8.0], 14.0);
        generate::place_text(&mut doc, letters, spec, "Text: Abi".into(), None, None)
            .expect("a text");
        let made: Vec<ObjectId> = doc.selection().iter().copied().collect();
        assign(&mut doc, &made, ops[0]);
        all.extend(made);
    }
    if seed % 4 == 1 {
        let made = commands::add_shapes(&mut doc, None, long(r).into());
        let made = made.expect("shapes").value;
        assign(&mut doc, &made, ops[0]);
        all.extend(made);
    }
    if seed.is_multiple_of(4) {
        // (the first is the box of the form)
        let sizes = [
            [120.0, 80.0, 50.0],
            [120.0, 80.0, 80.0],
            [200.0, 120.0, 80.0],
            [160.0, 100.0, 70.0],
        ];
        let [w, d, h] = of.unwrap_or(sizes[r.below(4)]);
        let finger = r.of(&[10.0, 10.0, 8.0, 15.0, 20.0]).expect("a width");
        let t = r.of(&[12.0, 5.0, 9.0]).expect("a thickness");
        scripted::run(&mut doc, None, |d| d.stock.t = t).expect("a stock");
        let between = if h < 6.0 * t { 0 } else { r.below(3) as i64 };
        let set = [
            (boxes::WIDTH, FieldValue::Length(w)),
            (boxes::DEPTH, FieldValue::Length(d)),
            (boxes::HEIGHT, FieldValue::Length(h)),
            (boxes::FINGER, FieldValue::Length(finger)),
            (boxes::DIV_W, FieldValue::Count(between)),
        ];
        let v = values(&boxes::BOX, &set);
        doc.sel_mut().clear();
        let plan = boxes::BOX.plan(&ToolContext::of(&doc), &v).expect("a box");
        commands::tools::commit(&mut doc, &plan).expect("a box");
        let plates: Selection = doc.selection().clone();
        commands::translate_selection(&mut doc, &plates, 0.0, 600.0).expect("moves");
        let mut made: Vec<ObjectId> = plates.into_iter().collect();
        if !seed.is_multiple_of(8) {
            made.extend(sets(&mut doc));
            scripted::run(&mut doc, None, |d| at_the_edge(d, &made)).expect("moves");
        }
        assign(&mut doc, &made, ops[0]);
        all.extend(made);
    }
    for id in all {
        mark(&mut doc, r, id);
    }
    group(&mut doc, r);
    if !seed.is_multiple_of(8) {
        scripted::run(&mut doc, None, |d| boards::divide(d, seed)).expect("sheets");
    }
    document(doc.data().clone())
}

/// A plate with finger joints and two boards fitted into each other, besides the box.
fn sets(doc: &mut Document) -> Vec<ObjectId> {
    let mut made = vec![];
    let plate = shapes::new_rect([0.0, 1200.0], [90.0, 1270.0], 0.0, None);
    let boards = slotted().into_iter().map(|mut l| {
        shapes::translate(&mut l, 0.0, 1300.0);
        l
    });
    for (tool, set, drawn) in [
        (
            &FINGERS as &dyn ShapeTool,
            &fingers_right()[..],
            vec![plate],
        ),
        (&FIT_JOINTS, &[], boards.collect()),
    ] {
        let ids = commands::add_shapes(doc, None, drawn).expect("shapes");
        let sel: Selection = ids.value.into_iter().collect();
        work(doc, tool, set, sel, ObjectId::NONE);
        made.extend(doc.selection().iter().copied());
    }
    made
}

/// Puts shapes in a column over the edge between the first two sheets, just on the first, so that a small move brings them onto the other.
fn at_the_edge(d: &mut ProjectData, ids: &[ObjectId]) {
    let mut y = 430.0;
    for l in d.loops.iter_mut().filter(|l| ids.contains(&l.id)) {
        let b = shapes::bbox(l).expect("an outline");
        shapes::translate(l, boards::EDGE - 3.0 - (b[0] + b[2]) / 2.0, y - b[1]);
        y += b[3] - b[1] + 10.0;
    }
}

/// Puts some of the shapes in groups: mirrored, turned, in each other, with linked copies.
fn group(doc: &mut Document, r: &mut Rng) {
    for _ in 0..r.below(4) {
        let d = doc.data();
        let all: Vec<ObjectId> = (d.loops.iter().map(|l| l.id))
            .chain(d.instances.iter().map(|i| i.id))
            .collect();
        let some: Vec<ObjectId> = (0..1 + r.below(3)).filter_map(|_| r.of(&all)).collect();
        let sel: Selection = (some.iter())
            .flat_map(|id| patiocnc_core::selection::unit_of(d, &[*id]))
            .collect();
        let Ok(made) = groups::group(doc, &sel) else {
            continue;
        };
        let g = made.value.selection;
        match r.below(4) {
            0 => {
                modify::mirror(doc, &g, r.chance(2)).expect("mirrors");
            }
            1 => {
                modify::rotate(doc, &g, [500.0, 300.0], [90.0, 33.0, 180.0][r.below(3)])
                    .expect("turns");
            }
            2 => {
                let _ = groups::duplicate_linked(doc, &g, [650.0, 13.0]);
            }
            _ => {}
        }
    }
}

/// The nodes of the outline of shape `id`, and whether they are those of a curve.
pub fn nodes(d: &ProjectData, id: ObjectId) -> Vec<P> {
    let Some(l) = shape(d, id) else {
        return vec![];
    };
    let line = seen::Line::of(l);
    (0..line.nodes.len()).map(|k| line.node(k).0).collect()
}
