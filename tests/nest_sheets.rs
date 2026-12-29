//! Nesting over several sheets ([plan](../docs/plans/sheets.md#6-nesting-over-sheets)): what lies on the sheets afterwards, on drawings
//! made from random numbers and on small ones made for one rule.
use crate::nest_real_parts::{distance, inside};
use crate::sheet_tools::plan as tool_plan;
use patiocnc_core::commands::tools::{commit, CommitError};
use patiocnc_core::commands::{groups, parts as part_cmd, sheets as sheet_cmd};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Clamp, GridArray, LoopData, Operation, ProjectData, Sheet, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldValue, Values};
use patiocnc_core::tools::nest::on_sheets::{self, Fill};
use patiocnc_core::tools::nest::over::{plan, Nested, Over, GROUPS_WHOLE, STAYS};
use patiocnc_core::tools::nest::{self, turns, Params, LEFT_OUT, NEST, NONE_FITS, PUT_ASIDE};
use patiocnc_core::tools::{AfterSelect, PlanEdit, StopFlag, ToolContext, ToolPlan};
use patiocnc_core::{parts, shapes, sheets};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

pub(crate) const FIRST: ObjectId = ObjectId::NONE;
const GAP: f64 = 6.0;
const MARGIN: f64 = 4.0;

pub(crate) fn params() -> Params {
    Params {
        gap: GAP,
        margin: MARGIN,
        outlines: true,
        holes: true,
        angles: turns(90.0),
        clear: true,
        fill: Fill::More,
        keep_groups: false,
    }
}

pub(crate) fn board(w: f64, h: f64, t: f64) -> Stock {
    Stock {
        w,
        h,
        t,
        ..shapes::blank_project().data.stock
    }
}

/// A project of these sheets, 100 mm apart, with an Inside (1) and an Outside (2) profile as deep as `depth`.
pub(crate) fn project(boards: &[Stock], depth: f64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.clamps.clear();
    d.stock = boards[0].clone();
    d.ops = [(1, OpKind::Inside), (2, OpKind::Outside)]
        .map(|(id, kind)| {
            let mut p = shapes::default_op_params(&d.tools[0].id);
            (p.kind, p.depth, p.tabs) = (kind, depth, true);
            Operation {
                id: OperationId::from_wire(id).unwrap(),
                name: String::new(),
                p,
            }
        })
        .into();
    d.oid = 2;
    let mut x = boards[0].w + 100.0;
    for (k, b) in boards.iter().enumerate().skip(1) {
        d.sheets.push(Sheet {
            id: ObjectId::from_wire(900 + k as u64),
            x,
            y: 0.0,
            stock: b.clone(),
            clamps: None,
        });
        x += b.w + 100.0;
    }
    d
}

/// Adds a shape cut by operation `op` (0: none).
pub(crate) fn add(d: &mut ProjectData, mut l: LoopData, op: i64) -> ObjectId {
    let id = ObjectId::from_wire(d.loops.len() as u64 + 1);
    l.id = id;
    l.ops = OperationId::from_wire(op).into_iter().collect();
    d.loops.push(l);
    id
}

pub(crate) fn rect(x: f64, y: f64, w: f64, h: f64) -> LoopData {
    shapes::new_rect([x, y], [x + w, y + h], 0.0, None)
}

pub(crate) fn poly(at: [f64; 2], ps: &[[f64; 2]], closed: bool) -> LoopData {
    let ps: Vec<[f64; 2]> = ps.iter().map(|p| [at[0] + p[0], at[1] + p[1]]).collect();
    shapes::new_poly(&ps, closed, None).unwrap()
}

fn clamp(x: f64, w: f64, h: f64) -> Clamp {
    Clamp {
        x,
        y: 0.0,
        w,
        h,
        height: 20.0,
    }
}

pub(crate) fn document(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

pub(crate) fn everything(d: &ProjectData) -> Selection {
    let groups = d.instances.iter().map(|i| i.id);
    d.loops.iter().map(|l| l.id).chain(groups).collect()
}

/// All sheets of `d`, with adding on.
pub(crate) fn all(d: &ProjectData) -> Over {
    Over {
        sheets: sheets::all(d).iter().map(|s| s.id).collect(),
        add: true,
        ..Over::default()
    }
}

/// `made` as the tool's plan for `doc` as it is now.
fn as_plan(doc: &Document, made: &Nested) -> ToolPlan {
    ToolPlan {
        key: ToolContext::of(doc).key(nest::ID, &Values::defaults(nest::DESCRIPTOR.fields)),
        label: "Nest shapes",
        edits: vec![PlanEdit::Nest(Box::new(made.clone()))],
        notes: made.notes.clone(),
        select: AfterSelect::Keep,
        to_polyline: vec![],
        kept_native: vec![],
        lifted: None,
    }
}

/// Nests `sel` and gives the plan and the project after it. One step, that undoes to what was there.
pub(crate) fn nested(
    d: &ProjectData,
    sel: &Selection,
    p: &Params,
    over: &Over,
) -> (Nested, Document) {
    let mut doc = document(d.clone());
    let before = doc.data().clone();
    let made = plan(doc.data(), sel, p, over, &StopFlag::default()).unwrap();
    let step = as_plan(&doc, &made);
    commit(&mut doc, &step).unwrap();
    let after = doc.data().clone();
    assert_eq!(
        doc.history().undo_len(),
        usize::from(!made.is_empty()),
        "one step"
    );
    if doc.undo(Scope::All).is_some() {
        assert_eq!(doc.data().loops, before.loops);
        assert_eq!(doc.data().instances, before.instances);
        assert_eq!(doc.data().parts, before.parts);
        assert_eq!(doc.data().sheets, before.sheets);
        doc.redo(Scope::All);
    }
    assert_eq!(doc.data().loops, after.loops);
    (made, doc)
}

/// The points of every shape where it lies in the drawing, those of groups too.
pub(crate) fn placed(d: &ProjectData) -> BTreeMap<ObjectId, Vec<[f64; 2]>> {
    let grouped = parts::placed_shapes(d, |_| true);
    let mut out = BTreeMap::new();
    for l in d.loops.iter().chain(grouped.iter().map(|(_, l)| l)) {
        assert!(
            out.insert(l.id, shapes::points(l)).is_none(),
            "a shape is there twice"
        );
    }
    out
}

pub(crate) fn bbox(ps: &[[f64; 2]]) -> [f64; 4] {
    let far = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    ps.iter().fold(far, |b, p| {
        [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ]
    })
}

/// The sheet these points lie on, whole and inside the margin. `None`: on no sheet at all.
pub(crate) fn sheet_of(d: &ProjectData, ps: &[[f64; 2]]) -> Option<usize> {
    let b = bbox(ps);
    let on = sheets::all(d).iter().position(|s| {
        let r = s.rect();
        b[0] < r[2] && b[2] > r[0] && b[1] < r[3] && b[3] > r[1]
    })?;
    let r = sheets::all(d)[on].rect();
    let m = MARGIN - 0.01;
    assert!(
        b[0] >= r[0] + m && b[1] >= r[1] + m && b[2] <= r[2] - m && b[3] <= r[3] - m,
        "over the margin of sheet {}: {b:?} in {r:?}",
        on + 1
    );
    Some(on)
}

/// The distances between the points, which a move and a turn leave as they are.
pub(crate) fn form(ps: &[[f64; 2]], to: [f64; 2]) -> Vec<f64> {
    ps.iter()
        .map(|p| (p[0] - to[0]).hypot(p[1] - to[1]))
        .collect()
}

pub(crate) struct Rng(pub u64);

impl Rng {
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    pub(crate) fn mm(&mut self, from: u64, to: u64) -> f64 {
        (from + self.below(to - from)) as f64
    }
}

/// One part of a random drawing: its outline and what is drawn in it.
struct Drawn {
    outline: ObjectId,
    content: Vec<ObjectId>,
}

/// An outline in a box of `w` by `h`: a plate, an L, or a plate with a round end.
fn outline(r: &mut Rng, at: [f64; 2], w: f64, h: f64) -> LoopData {
    let (a, b) = (w / 2.0, (h / 2.0).min(w / 2.0));
    match r.below(3) {
        0 => rect(at[0], at[1], w, h),
        1 => poly(
            at,
            &[[0.0, 0.0], [w, 0.0], [w, b], [a, b], [a, h], [0.0, h]],
            true,
        ),
        _ => {
            let mut ps = vec![[0.0, 0.0], [w - b, 0.0]];
            ps.extend((1..12).map(|k| {
                let t = std::f64::consts::PI * (f64::from(k) / 12.0 - 0.5);
                [w - b + b * t.cos(), b + b * t.sin()]
            }));
            ps.extend([[w - b, 2.0 * b], [0.0, 2.0 * b]]);
            poly(at, &ps, true)
        }
    }
}

/// Sheets of two thicknesses, one of them locked, a clamp, and parts with loose holes and an open engraving, some in one group, some
/// not selected. Every part lies on a sheet or beside them all, and none over another.
struct Scene {
    d: ProjectData,
    drawn: Vec<Drawn>,
    sel: Selection,
    locked: ObjectId,
}

/// A plate far from everything else.
fn add_far(doc: &mut Document) -> ObjectId {
    let mut d = doc.data().clone();
    let far = rect(0.0, 1500.0, 60.0, 50.0);
    let id = ObjectId::from_wire(5000);
    d.loops.push(LoopData {
        id,
        ops: vec![OperationId::from_wire(2).unwrap()],
        ..far
    });
    d.sid = 5000;
    *doc = document(d);
    id
}

/// How far each tab placed by hand is from the first point of its shape, in order.
fn tabs(d: &ProjectData) -> Vec<f64> {
    let cut = patiocnc_core::expand::cutting(d);
    let o = &cut.ops[1];
    let mut out: Vec<f64> = (o.p.tab_pts.iter().flatten())
        .map(|t| {
            let l = cut.loops.iter().find(|l| l.id == t.s).unwrap();
            let (at, _) = shapes::tab_resolve(&cut.loops, o.id, t).unwrap();
            let first = shapes::points(l)[0];
            (at[0] - first[0]).hypot(at[1] - first[1])
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

fn scene(seed: u64) -> Scene {
    let r = &mut Rng(seed);
    let mut boards: Vec<Stock> = (0..3 + r.below(2))
        .map(|k| {
            board(
                r.mm(220, 420),
                r.mm(180, 320),
                [18.0, 6.0][(k % 2) as usize],
            )
        })
        .collect();
    boards.push(board(300.0, 200.0, 18.0));
    let mut d = project(&boards, 18.0);
    let locked = d.sheets.last().unwrap().id;
    d.clamps.push(clamp(r.mm(20, 120), 30.0, 25.0));
    d.sheets[0].clamps = Some(vec![
        clamp(r.mm(0, 60), 30.0, 25.0),
        clamp(150.0, 30.0, 25.0),
    ]);
    let mut drawn = vec![];
    let mut sel = Selection::new();
    let mut together = Selection::new();
    let places = sheets::all(&d).iter().map(|s| s.rect()).collect::<Vec<_>>();
    let mut spots: Vec<[f64; 2]> = vec![];
    for b in &places {
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            spots.push([
                b[0] + 5.0 + 105.0 * f64::from(i),
                b[1] + 30.0 + 72.0 * f64::from(j),
            ]);
        }
    }
    // with few there is room for all, with many there is not
    let beside = [8, 40][(seed % 2) as usize] + r.below(8);
    spots.extend((0..beside).map(|k| [120.0 * k as f64, 700.0]));
    for at in spots {
        if r.below(4) == 0 {
            continue;
        }
        let (w, h) = (r.mm(40, 98), r.mm(36, 66));
        let l = outline(r, at, w, h);
        let outline = add(&mut d, l, 2);
        let mut content = vec![];
        if r.below(2) == 0 {
            let side = r.mm(6, 14);
            content.push(add(&mut d, rect(at[0] + 4.0, at[1] + 4.0, side, side), 1));
        }
        if r.below(2) == 0 {
            let line = [[3.0, 3.0], [w / 2.0 - 2.0, 5.0], [6.0, h / 2.0 - 2.0]];
            content.push(add(&mut d, poly(at, &line, false), 0));
        }
        let ids = std::iter::once(outline).chain(content.iter().copied());
        match r.below(6) {
            0 => {}
            1 | 2 => together.extend(ids),
            _ => sel.extend(ids),
        }
        drawn.push(Drawn { outline, content });
    }
    if seed % 5 < 2 {
        // tabs placed by hand, on every other outline
        let tabs = drawn.iter().step_by(2).filter_map(|q| {
            let l = d.loops.iter().find(|l| l.id == q.outline)?;
            shapes::tab_anchor(std::slice::from_ref(l), l.id, shapes::points(l)[2])
        });
        d.ops[1].p.tab_pts = Some(tabs.collect());
    }
    let mut doc = document(d);
    if !together.is_empty() {
        let mut group = part_cmd::make_part(&mut doc, &together)
            .unwrap()
            .value
            .unwrap();
        if seed % 3 == 1 {
            // in a group in a group, that is mirrored and turned, off the sheets
            let first = add_far(&mut doc);
            drawn.push(Drawn {
                outline: first,
                content: vec![],
            });
            groups::group(&mut doc, &[group, first].into()).unwrap();
            group = *doc.selection().iter().next().unwrap();
            let mut d = doc.data().clone();
            let i = d.instances.iter_mut().find(|i| i.id == group).unwrap();
            (i.mirror, i.rot_deg) = (
                seed.is_multiple_of(2),
                [90.0, 37.3][(seed % 4 / 2) as usize],
            );
            (i.x, i.y) = (0.0, 6000.0);
            doc = document(d);
        }
        sel.insert(group);
    }
    Scene {
        d: doc.data().clone(),
        drawn,
        sel,
        locked,
    }
}

#[test]
fn nested_parts_keep_their_distance_their_board_and_what_is_drawn_in_them() {
    let (mut on_added, mut nested_parts, mut left) = (0, 0, 0);
    for seed in 0..18 {
        let s = scene(seed);
        let mut over = all(&s.d);
        over.add = seed % 3 != 0;
        over.locked = vec![s.locked];
        let mut p = params();
        p.outlines = seed % 4 != 1;
        let (made, doc) = nested(&s.d, &s.sel, &p, &over);
        let again = plan(&s.d, &s.sel, &p, &over, &StopFlag::default()).unwrap();
        assert_eq!(made, again, "{seed}: the same input gives the same plan");
        let d = doc.data();
        let (was, now) = (placed(&s.d), placed(d));
        assert_eq!(
            was.keys().collect::<Vec<_>>(),
            now.keys().collect::<Vec<_>>(),
            "{seed}: no part is lost or doubled"
        );
        let old = sheets::all(&s.d);
        let new = sheets::all(d);
        assert_eq!(new.len(), old.len() + made.added(), "{seed}");
        let (a, b) = (tabs(&s.d), tabs(d));
        assert_eq!(a.len(), b.len(), "{seed}: tabs");
        assert!(
            a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.03),
            "{seed}: tabs"
        );
        let mut beside = 0;
        let mut on: Vec<Vec<&Drawn>> = vec![vec![]; new.len()];
        for q in &s.drawn {
            let (a, b) = (&was[&q.outline], &now[&q.outline]);
            for id in q.content.iter().chain([&q.outline]) {
                for (x, y) in form(&was[id], a[0]).iter().zip(form(&now[id], b[0])) {
                    assert!(
                        (x - y).abs() < 0.005,
                        "{seed}: {id:?} moved in its part by {}",
                        x - y
                    );
                }
            }
            let from = sheets::all(&s.d).iter().position(|s| {
                let (r, b) = (s.rect(), bbox(a));
                b[0] < r[2] && b[2] > r[0] && b[1] < r[3] && b[3] > r[1]
            });
            if a == b {
                // what is not nested may lie anywhere on its sheet
                if let Some(k) = from {
                    on[k].push(q);
                }
                continue;
            }
            assert_ne!(
                from.map(|k| old[k].id),
                Some(s.locked),
                "{seed}: a locked sheet"
            );
            let Some(to) = sheet_of(d, b) else {
                beside += 1;
                continue;
            };
            nested_parts += 1;
            on_added += usize::from(to >= old.len());
            assert_ne!(new[to].id, s.locked, "{seed}: a locked sheet");
            assert_eq!(
                new[to].stock.t,
                from.map_or(s.d.stock.t, |k| old[k].stock.t),
                "{seed}: another thickness"
            );
            on[to].push(q);
            for c in new[to].clamps {
                let (x, y) = (new[to].x + c.x, new[to].y + c.y);
                let clamp = [[x, y], [x + c.w, y], [x + c.w, y + c.h], [x, y + c.h]];
                assert!(distance(b, &clamp) > GAP - 0.02, "{seed}: at a clamp");
            }
        }
        assert!(beside <= made.left_out, "{seed}");
        left += made.left_out;
        for (k, on) in on.iter().enumerate() {
            for (i, a) in on.iter().enumerate() {
                for b in &on[..i] {
                    let moved = |q: &Drawn| was[&q.outline] != now[&q.outline];
                    if moved(a) || moved(b) {
                        let gap = distance(&now[&a.outline], &now[&b.outline]);
                        assert!(
                            gap > GAP - 0.02,
                            "{seed}, sheet {}: {gap} mm between two parts",
                            k + 1
                        );
                    }
                }
            }
        }
    }
    assert!(
        nested_parts > 200 && on_added > 5 && left > 5,
        "{nested_parts} nested, {on_added} on added sheets, {left} left out"
    );
}

/// Parts that fit on one sheet use one: the first that takes them all, also when an earlier one takes some.
#[test]
fn parts_that_fit_on_one_sheet_use_one() {
    let mut d = project(
        &[
            board(120.0, 120.0, 18.0),
            board(500.0, 400.0, 18.0),
            board(900.0, 900.0, 18.0),
        ],
        18.0,
    );
    for k in 0..8 {
        add(&mut d, rect(110.0 * f64::from(k), 1000.0, 100.0, 80.0), 2);
    }
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!(
        (made.sheets, made.added(), made.parts, made.left_out),
        (1, 0, 8, 0)
    );
    let on: Vec<_> = placed(doc.data())
        .values()
        .map(|p| sheet_of(&d, p))
        .collect();
    assert_eq!(on, vec![Some(1); 8]);
    assert!((made.used - 8.0 * 8000.0 / 200_000.0).abs() < 1e-6);
}

/// The large parts go first, so none is left for a sheet of its own because the small ones took the first sheet.
#[test]
fn a_large_part_is_not_left_for_later_because_there_are_many_small_ones() {
    let mut d = project(&[board(400.0, 300.0, 18.0)], 18.0);
    for k in 0..30 {
        let x = 60.0 * f64::from(k);
        add(&mut d, rect(x, 1000.0, 50.0, 50.0), 2);
    }
    add(&mut d, rect(0.0, 1200.0, 300.0, 280.0), 2);
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.sheets, made.left_out), (2, 0));
    let large = &placed(doc.data())[&ObjectId::from_wire(31)];
    assert_eq!(sheet_of(doc.data(), large), Some(0));
}

#[test]
fn a_part_larger_than_any_sheet_is_reported_and_adds_no_sheet() {
    let mut d = project(&[board(400.0, 300.0, 18.0)], 18.0);
    let large = add(&mut d, rect(0.0, 1000.0, 500.0, 350.0), 2);
    let only = Selection::from([large]);
    let (made, doc) = nested(&d, &only, &params(), &all(&d));
    assert!(made.is_empty());
    assert_eq!((made.added(), made.left_out), (0, 1));
    assert!(made.notes.iter().any(|n| n.id == NONE_FITS));
    assert_eq!(doc.data().loops, d.loops);
    // with one that does fit
    add(&mut d, rect(0.0, 1500.0, 50.0, 50.0), 2);
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.parts, made.added(), made.left_out), (1, 0, 1));
    assert!(made.notes.iter().any(|n| n.id == LEFT_OUT));
    assert_eq!(doc.data().loops[0], d.loops[0]);
}

/// Without adding, what finds no place stays, or goes beside the sheets when a nested part takes its place.
#[test]
fn what_finds_no_place_is_never_under_a_nested_part() {
    let mut d = project(
        &[board(300.0, 200.0, 18.0), board(200.0, 200.0, 18.0)],
        18.0,
    );
    for k in 0..20 {
        // three columns on the first sheet and two on the second
        let x = [0.0, 96.0, 192.0, 400.0, 496.0][k % 5];
        add(&mut d, rect(x, 51.0 * (k / 5) as f64, 90.0, 45.0), 2);
    }
    let mut over = all(&d);
    over.add = false;
    let (made, doc) = nested(&d, &everything(&d), &params(), &over);
    assert!(made.left_out > 0 && made.added() == 0);
    assert!(made.notes.iter().any(|n| n.id == PUT_ASIDE));
    let now = placed(doc.data());
    let all: Vec<_> = now.values().collect();
    for (i, a) in all.iter().enumerate() {
        for b in &all[..i] {
            assert!(distance(a, b) > GAP - 0.02);
        }
    }
}

/// An added sheet is a copy of the active one, and for parts of another board of the sheet they lie on.
#[test]
fn added_sheets_are_copies_with_the_clamps_of_the_first() {
    let mut d = project(&[board(400.0, 300.0, 18.0), board(300.0, 300.0, 6.0)], 18.0);
    d.sheets[0].clamps = Some(vec![clamp(0.0, 40.0, 40.0)]);
    for k in 0..3 {
        // thick ones beside the sheets, thin ones on the second sheet
        add(&mut d, rect(400.0 * f64::from(k), 1000.0, 350.0, 250.0), 2);
        add(&mut d, rect(510.0, 60.0 + f64::from(k), 250.0, 200.0), 2);
    }
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    let d = doc.data();
    let thick: Vec<f64> = sheets::all(d).iter().map(|s| s.stock.t).collect();
    assert_eq!((made.sheets, made.left_out), (6, 0));
    assert_eq!(thick, [18.0, 6.0, 18.0, 18.0, 6.0, 6.0]);
    assert_eq!(d.sheets[1].clamps, None);
    assert_eq!(d.sheets[4].clamps, d.sheets[0].clamps);
    assert!(sheets::check(&d.stock, &d.sheets).is_ok());
}

/// A locked sheet: nothing comes on it and nothing on it moves, and it says so.
#[test]
fn a_locked_sheet_is_left_alone() {
    let mut d = project(
        &[board(400.0, 300.0, 18.0), board(400.0, 300.0, 18.0)],
        18.0,
    );
    let there = add(&mut d, rect(50.0, 50.0, 50.0, 50.0), 2);
    add(&mut d, rect(600.0, 50.0, 50.0, 50.0), 2);
    let over = Over {
        locked: vec![FIRST],
        ..all(&d)
    };
    let (made, doc) = nested(&d, &everything(&d), &params(), &over);
    assert!(made.notes.iter().any(|n| n.id == STAYS));
    let now = placed(doc.data());
    assert_eq!(now[&there], placed(&d)[&there]);
    assert_eq!(made.parts, 1);
    assert_eq!(sheet_of(&d, &now[&ObjectId::from_wire(2)]), Some(1));
}

/// Holes, engravings and a grouped or loose thing on a plate go with it. What lies in a hole that is cut out is a part of its own.
#[test]
fn a_plate_moves_with_all_that_is_drawn_in_it() {
    // no room beside the plate
    let mut d = project(&[board(235.0, 165.0, 18.0)], 18.0);
    let at = [1000.0, 1000.0];
    let plate = add(&mut d, rect(at[0], at[1], 200.0, 150.0), 2);
    // closed, open, and over the edge
    let hole = add(&mut d, rect(at[0] + 10.0, at[1] + 10.0, 80.0, 60.0), 1);
    let line = add(&mut d, poly(at, &[[120.0, 20.0], [180.0, 100.0]], false), 0);
    let over_edge = add(
        &mut d,
        poly(at, &[[150.0, 120.0], [220.0, 130.0]], false),
        0,
    );
    // (an operation that cuts the plate too would take what is in it for a hole)
    let mut own = d.ops[1].clone();
    own.id = OperationId::from_wire(3).unwrap();
    d.ops.push(own);
    d.oid = 3;
    let in_hole = add(&mut d, rect(at[0] + 20.0, at[1] + 20.0, 30.0, 30.0), 3);
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.parts, made.sheets), (2, 1));
    let (was, now) = (placed(&d), placed(doc.data()));
    for id in [hole, line, over_edge] {
        for (x, y) in form(&was[&id], was[&plate][0])
            .iter()
            .zip(form(&now[&id], now[&plate][0]))
        {
            assert!((x - y).abs() < 0.005, "{id:?}");
        }
    }
    let part = &now[&in_hole];
    assert!(
        part.iter().all(|p| inside(*p, &now[&hole])),
        "back in a hole"
    );
    // a hole that is not cut out holds on to what is in it
    d.ops[0].p.depth = 6.0;
    let (made, _) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!(made.parts, 1);
}

/// A group of several parts is taken apart, stays one group, and its shapes keep their operations. Kept together it moves whole.
#[test]
fn a_group_of_several_parts_is_divided_over_sheets_and_stays_a_group() {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    let mut ids = Selection::new();
    for k in 0..4 {
        let x = 1000.0 + 300.0 * f64::from(k);
        ids.insert(add(&mut d, rect(x, 0.0, 250.0, 150.0), 2));
        ids.insert(add(&mut d, rect(x + 20.0, 20.0, 30.0, 30.0), 1));
    }
    let mut doc = document(d);
    let group = part_cmd::make_part(&mut doc, &ids).unwrap().value.unwrap();
    let d = doc.data().clone();
    let (made, doc) = nested(&d, &[group].into(), &params(), &all(&d));
    assert_eq!((made.parts, made.sheets, made.added()), (4, 4, 3));
    let after = doc.data();
    assert_eq!((after.instances.len(), after.parts.len()), (1, 1));
    assert_eq!(after.instances[0].id, group);
    let now = placed(after);
    let mut on: Vec<_> = now.values().map(|p| sheet_of(after, p).unwrap()).collect();
    on.sort_unstable();
    assert_eq!(on, [0, 0, 1, 1, 2, 2, 3, 3]);
    assert!((after.parts[0].loops.iter()).all(|l| !l.ops.is_empty()));
    // every sheet cuts its own plate and hole
    for job in sheets::jobs(after) {
        assert_eq!(job.data.loops.len(), 2);
        assert_eq!(job.beside, sheets::Beside::default());
    }
    let whole = Over {
        keep_groups: true,
        ..all(&d)
    };
    let made = plan(&d, &[group].into(), &params(), &whole, &StopFlag::default()).unwrap();
    assert_eq!((made.parts, made.left_out), (0, 1));
}

/// Linked copies move whole, each on its own, and it says so when they hold several parts.
#[test]
fn linked_copies_move_whole() {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    let ids: Selection = [0.0, 60.0]
        .map(|x| add(&mut d, rect(1000.0 + x, 0.0, 50.0, 150.0), 2))
        .into();
    let mut doc = document(d);
    let group = part_cmd::make_part(&mut doc, &ids).unwrap().value.unwrap();
    groups::duplicate_linked(&mut doc, &[group].into(), [200.0, 0.0]).unwrap();
    let d = doc.data().clone();
    assert_eq!((d.instances.len(), d.parts.len()), (2, 1));
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.parts, made.sheets), (2, 1));
    assert!(made.notes.iter().any(|n| n.id == GROUPS_WHOLE));
    assert_eq!(doc.data().parts, d.parts);
}

/// Copies that lie on each other are parts of their own, as are shapes that only overlap.
#[test]
fn equal_outlines_on_top_of_each_other_are_two_parts() {
    let mut d = project(&[board(400.0, 300.0, 18.0)], 18.0);
    for by in [0.0, 0.0, 20.0] {
        add(&mut d, rect(1000.0 + by, 0.0, 100.0, 80.0), 2);
    }
    add(&mut d, rect(1030.0, 10.0, 20.0, 20.0), 1);
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.parts, made.sheets, made.left_out), (3, 1, 0));
    let now = placed(doc.data());
    let plates: Vec<_> = now.values().take(3).collect();
    for (i, a) in plates.iter().enumerate() {
        assert!(plates[..i].iter().all(|b| distance(a, b) > GAP - 0.02));
    }
}

/// The tool for one sheet nests on the sheet that is open, and puts what is left beside all of them.
#[test]
fn nesting_on_one_sheet_leaves_the_other_sheets_free() {
    let mut d = project(
        &[board(200.0, 150.0, 18.0), board(200.0, 150.0, 18.0)],
        18.0,
    );
    let at = d.sheets[0].x;
    for (on, x) in [(FIRST, 0.0), (d.sheets[0].id, at)] {
        d.loops.clear();
        for _ in 0..2 {
            add(&mut d, rect(x + 20.0, 20.0, 160.0, 110.0), 2);
        }
        let mut doc = document(d.clone());
        doc.set_selection(everything(&d));
        let this = [(on_sheets::SHEETS, FieldValue::Choice(on_sheets::THIS))];
        let made = tool_plan(&doc, &NEST, &this, on);
        assert_eq!(made.note_ids(), [PUT_ASIDE]);
        commit(&mut doc, &made).unwrap();
        let now = placed(doc.data());
        let left: Vec<f64> = now.values().map(|p| bbox(p)[0]).collect();
        assert!(left[0] >= x && left[0] < x + 40.0, "{left:?}");
        assert!(left[1] > at + 200.0, "beside both sheets: {left:?}");
    }
}

/// Something that must stay makes the whole selection stay, as in a move.
#[test]
fn a_locked_shape_or_an_old_plan_changes_nothing() {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    add(&mut d, rect(1000.0, 0.0, 50.0, 50.0), 2);
    add(&mut d, rect(1100.0, 0.0, 50.0, 50.0), 2);
    let mut doc = document(d.clone());
    let made = plan(
        &d,
        &everything(&d),
        &params(),
        &all(&d),
        &StopFlag::default(),
    )
    .unwrap();
    let step = as_plan(&doc, &made);
    sheet_cmd::add(&mut doc, FIRST).unwrap();
    assert_eq!(commit(&mut doc, &step).unwrap_err(), CommitError::Stale);
    d.loops[0].lock = true;
    let made = plan(
        &d,
        &everything(&d),
        &params(),
        &all(&d),
        &StopFlag::default(),
    )
    .unwrap();
    assert!(made.is_empty() && !made.notes.is_empty());
}

/// The copies of a live array are not kept clear, and the plan says so.
#[test]
fn a_live_array_is_said_to_take_its_copies_along() {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    add(&mut d, rect(1000.0, 0.0, 50.0, 50.0), 2);
    d.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 1,
        sx: 5.0,
        sy: 5.0,
        ..GridArray::default()
    });
    d.loops[0].arr = Some(1);
    let made = plan(
        &d,
        &everything(&d),
        &params(),
        &all(&d),
        &StopFlag::default(),
    )
    .unwrap();
    let copies = patiocnc_core::tools::nest::COPIES;
    assert!(made.notes.iter().any(|n| n.id == copies));
}

/// Two hundred parts: how long it takes (`--nocapture` prints it), and that it ends soon once it is stopped.
#[test]
fn two_hundred_parts_are_nested_and_can_be_stopped() {
    let mut d = project(&[board(1220.0, 800.0, 18.0)], 18.0);
    let r = &mut Rng(7);
    for k in 0..200 {
        let at = [
            250.0 * f64::from(k % 20),
            2000.0 + 250.0 * f64::from(k / 20),
        ];
        let (w, h) = (r.mm(60, 240), r.mm(50, 200));
        let l = outline(r, at, w, h);
        add(&mut d, l, 2);
        add(&mut d, rect(at[0] + 5.0, at[1] + 5.0, 12.0, 12.0), 1);
    }
    let sel = everything(&d);
    let stop = StopFlag::default();
    let start = std::time::Instant::now();
    let made = plan(&d, &sel, &params(), &all(&d), &stop).unwrap();
    println!(
        "200 parts on {} sheets, {:.0} % used, in {:?}",
        made.sheets,
        made.used * 100.0,
        start.elapsed()
    );
    assert_eq!((made.parts, made.left_out), (200, 0));
    assert!(made.used > 0.5, "{}", made.used);
    stop.store(true, Ordering::Relaxed);
    assert_eq!(plan(&d, &sel, &params(), &all(&d), &stop), None);
    // halfway too, and soon
    let half = StopFlag::default();
    std::thread::scope(|s| {
        let work = s.spawn(|| plan(&d, &sel, &params(), &all(&d), &half));
        std::thread::sleep(start.elapsed() / 10);
        half.store(true, Ordering::Relaxed);
        assert_eq!(work.join().unwrap(), None);
    });
}
