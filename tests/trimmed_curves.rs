//! Trim on curves (curves everywhere AC3a): the pieces are exact pieces of the curve wherever the shape is, they end on both shapes, and
//! the operations, tabs and start go along. What lies beside a cut and may not be changed stays as it is.
use patiocnc_core::commands::{self, curves, groups, modify, scripted, trim};
use patiocnc_core::curve::{Contour, Pt, Seg};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId, OperationId};
use patiocnc_core::model::{Layer, LoopData, ProjectData, ProjectFile, Sheet, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::trim::{plan_trim, NoTrim};
use patiocnc_core::{expand, parts, persistence, shapes};

/// The most (mm) the end of a piece may be off either shape.
const ENDS: f64 = 1e-6;
/// How far (mm) a tab is at most from the curve: it is shown on the points of it.
pub(crate) const DERIVED: f64 = 0.01;

pub(crate) fn far(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn on(l: &LoopData, p: Pt) -> f64 {
    l.outline().unwrap().nearest(p).unwrap().dist
}

fn contour(l: &LoopData) -> &Contour {
    l.native().expect("a curve").contour()
}

fn line(a: Pt, b: Pt) -> Contour {
    Contour::new(a).line(b)
}

fn circle(c: Pt, r: f64) -> Contour {
    Contour::circle_of(c, r).unwrap()
}

fn slot() -> Contour {
    Contour::new([40.0, 40.0])
        .line([90.0, 40.0])
        .arc([90.0, 70.0], 1.0)
        .line([40.0, 70.0])
        .arc([40.0, 40.0], 1.0)
        .close()
        .unwrap()
}

fn leaf() -> Contour {
    Contour::new([30.0, 50.0])
        .cubic([45.0, 15.0], [80.0, 20.0], [95.0, 55.0])
        .cubic([80.0, 90.0], [50.0, 95.0], [30.0, 50.0])
        .close()
        .unwrap()
}

/// `all` as curves, each cut by both of two operations with manual tabs.
pub(crate) fn document(all: &[Contour]) -> (Document, Vec<ObjectId>) {
    let mut file = shapes::blank_project();
    (file.data.stock.w, file.data.stock.h) = (400.0, 300.0);
    file.data.loops.clear();
    file.data.ops.clear();
    let mut doc = Document::new(file, String::new());
    let add = |c: &Contour| curves::add_contour(&mut doc, c.clone()).unwrap().value;
    let ids: Vec<ObjectId> = all.iter().map(add).collect();
    let sel: Selection = ids.iter().copied().collect();
    for kind in [OpKind::Online, OpKind::Outside] {
        commands::add_operation(&mut doc, &sel, kind).unwrap();
    }
    scripted::run(&mut doc, None, |d| {
        for o in &mut d.ops {
            (o.p.tabs, o.p.tab_pts) = (true, Some(vec![]));
        }
    })
    .unwrap();
    doc.take_follow_note();
    (doc, ids)
}

/// Puts a tab of each operation in turn at each of these places of loose shape `id`, and its start at the last one.
fn mark(doc: &mut Document, id: ObjectId, at: &[Pt]) {
    scripted::run(doc, None, |d| {
        for (k, p) in at.iter().enumerate() {
            let t = shapes::tab_anchor(&d.loops, id, *p).unwrap();
            let of = k % d.ops.len();
            d.ops[of].p.tab_pts.get_or_insert_default().push(t);
        }
        let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
        l.start = at.last().and_then(|p| shapes::places::nearest(l, *p));
    })
    .unwrap();
}

/// What a click of Trim at `at` on shape `id` does, as on the canvas: whether it did anything.
pub(crate) fn click(doc: &mut Document, id: ObjectId, at: Pt) -> Result<(), String> {
    let view = trim::in_view(doc).to_vec();
    let t = view.iter().position(|l| l.id == id).unwrap();
    let l = match trim::from_group(doc, id) {
        Some(l) => l?,
        None => view[t].clone(),
    };
    let plan = plan_trim(&l, &view, t, at).map_err(|e| format!("{e:?}"))?;
    trim::trim(doc, id, plan).map_err(|e| e.to_string())?;
    Ok(())
}

/// Every shape where it lies on the stock, with its tabs: where, and of which operation. Those on an open one wait.
pub(crate) fn seen(d: &ProjectData) -> Vec<(LoopData, Vec<(OperationId, Pt)>)> {
    let x = expand::cutting(d);
    let tabs = |l: &LoopData| {
        let all = x.ops.iter().flat_map(|o| {
            let on = move |t: &&TabPt| t.s == l.id;
            let own = o.p.tab_pts.iter().flatten().filter(on);
            own.map(|t| (o.id, shapes::places::point_at(l, &t.place).unwrap().0))
        });
        all.collect()
    };
    x.loops.iter().map(|l| (l.clone(), tabs(l))).collect()
}

fn reopened(doc: &Document) -> Document {
    let text = serde_json::to_string(&ProjectFile {
        data: doc.data().clone(),
        ..shapes::blank_project()
    });
    let (file, notes) = persistence::load_project_with_report(&text.unwrap()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    Document::new(file, String::new())
}

/// One click is one step, and what it makes is the same after undo and redo and after the file is opened again.
pub(crate) fn in_one_step(doc: &mut Document, f: impl FnOnce(&mut Document)) {
    let (was, steps) = (doc.data().clone(), doc.history().undo_len());
    f(doc);
    let now = doc.data().clone();
    assert_eq!(doc.history().undo_len(), steps + 1);
    let plain = |d: &ProjectData| ProjectData {
        sid: 0,
        ..d.clone()
    };
    doc.undo(Scope::Drawing).unwrap();
    assert_eq!(plain(doc.data()), plain(&was));
    doc.redo(Scope::Drawing).unwrap();
    assert_eq!(plain(doc.data()), plain(&now));
    let again = reopened(doc);
    for (a, b) in seen(doc.data()).iter().zip(seen(again.data())) {
        let c = |l: &LoopData| l.native().map(|n| n.contour().clone());
        assert_eq!((&a.0.pts, c(&a.0), &a.1), (&b.0.pts, c(&b.0), &b.1));
    }
}

/// Where the shape that is trimmed is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Home {
    Loose,
    Group,
    /// In a group that was turned and mirrored.
    Turned,
    /// In a group in a turned one.
    Nested,
    SecondSheet,
}

/// Puts shape `id` there, and the shapes `across` are where they cross it as before.
pub(crate) fn put(doc: &mut Document, id: ObjectId, home: Home) {
    let mut sel = Selection::from([id]);
    match home {
        Home::Loose => return,
        Home::SecondSheet => {
            scripted::run(doc, None, |d| {
                d.sheets.push(Sheet {
                    id: ObjectId::from_wire(d.sid + 1),
                    x: 500.0,
                    y: 30.0,
                    stock: d.stock.clone(),
                    clamps: None,
                });
                d.sid += 1;
            })
            .unwrap();
            let all: Selection = doc.data().loops.iter().map(|l| l.id).collect();
            commands::translate_selection(doc, &all, 510.0, 40.0).unwrap();
            return;
        }
        _ => {}
    }
    let count = if home == Home::Nested { 2 } else { 1 };
    for _ in 0..count {
        sel = commands::parts::make_part(doc, &sel)
            .unwrap()
            .value
            .into_iter()
            .collect();
    }
    if home != Home::Group {
        modify::mirror(doc, &sel, true).unwrap();
        modify::rotate(doc, &sel, [60.0, 50.0], 33.0).unwrap();
    }
}

pub(crate) const HOMES: [Home; 5] = [
    Home::Loose,
    Home::Group,
    Home::Turned,
    Home::Nested,
    Home::SecondSheet,
];

#[test]
fn the_pieces_are_the_curve_itself_wherever_it_is_and_end_on_both_shapes() {
    for (what, c) in [
        ("circle", circle([65.0, 55.0], 25.0)),
        ("slot", slot()),
        ("cubics", leaf()),
    ] {
        for home in HOMES {
            let what = format!("{what} {home:?}");
            let (mut doc, ids) = document(std::slice::from_ref(&c));
            let places = (0..8).map(|k| c.eval(k % c.segs.len(), 0.07 + 0.12 * k as f64));
            mark(
                &mut doc,
                ids[0],
                &places.map(Option::unwrap).collect::<Vec<_>>(),
            );
            put(&mut doc, ids[0], home);
            let (was, tabs) = seen(doc.data()).remove(0);
            let whole = contour(&was).clone();
            // a line and a circle across it, where it lies now
            let b = whole.bounds();
            let middle = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            let across = [
                line(
                    [middle[0] - 60.0, middle[1] - 13.0],
                    [middle[0] + 60.0, middle[1] + 7.0],
                ),
                circle([middle[0] + 21.0, b[3]], 11.3),
            ];
            let across = across.map(|c| curves::add_contour(&mut doc, c).unwrap().value);
            let others: Vec<LoopData> = (doc.data().loops.iter())
                .filter(|l| across.contains(&l.id))
                .cloned()
                .collect();
            doc.take_follow_note();
            let at = whole.eval(0, 0.37).unwrap();
            in_one_step(&mut doc, |doc| click(doc, ids[0], at).unwrap());
            let now: Vec<_> = (seen(doc.data()).into_iter())
                .filter(|(l, _)| !across.contains(&l.id))
                .collect();
            assert_eq!(now.len(), 1, "{what}: one open piece");
            let (l, left) = &now[0];
            let piece = contour(l);
            assert!(!piece.closed && l.ops == was.ops, "{what}");
            for end in [piece.start, piece.end()] {
                let other = others
                    .iter()
                    .map(|o| on(o, end))
                    .fold(f64::INFINITY, f64::min);
                let own = whole.nearest(end).unwrap().dist;
                assert!(other < ENDS && own < ENDS, "{what}: {other} {own}");
            }
            // every segment is a piece of the same kind
            let kinds = |c: &Contour, arc: bool| {
                let is = |s: &&Seg| matches!(s, Seg::Arc { .. }) == arc;
                c.segs.iter().filter(is).count() > 0
            };
            assert!(kinds(piece, false) <= kinds(&whole, false), "{what}");
            for k in 0..piece.segs.len() {
                for t in [0.1, 0.5, 0.9] {
                    let p = piece.eval(k, t).unwrap();
                    assert!(whole.nearest(p).unwrap().dist < ENDS, "{what}");
                }
            }
            assert!(on(l, at) > 0.01, "{what}: what was clicked is gone");
            // the tabs on it are where they were, of the same operations
            let stay = |t: &&(OperationId, Pt)| on(l, t.1) < DERIVED;
            let stay: Vec<_> = tabs.iter().filter(stay).collect();
            assert_eq!(stay.len(), left.len(), "{what}");
            for t in &stay {
                let there = left.iter().any(|x| x.0 == t.0 && far(x.1, t.1) < DERIVED);
                assert!(there, "{what}: {t:?} of {left:?}");
            }
            assert!(l.start.is_none(), "{what}: an open path has none");
            let said = doc.take_follow_note().unwrap_or_default();
            let gone = tabs.len() - stay.len();
            assert!(
                gone > 0 && said.contains(&format!("{gone} holding tab")),
                "{what}: {said}"
            );
            assert!(!said.contains("polyline"), "{said}");
        }
    }
}

/// A line that ends at the cut joins the piece, but not one that may not be changed, cannot be seen or lies in a group.
#[test]
fn what_lies_beside_a_cut_joins_only_when_it_may_be_changed() {
    let all = [
        line([0.0, 50.0], [100.0, 50.0]),
        line([40.0, 50.0], [40.0, 90.0]),
    ];
    let run = |make: &dyn Fn(&mut Document, ObjectId)| {
        let (mut doc, ids) = document(&all);
        make(&mut doc, ids[1]);
        // (in a group it has another id here)
        let was = seen(doc.data()).into_iter().find(|x| x.0.id != ids[0]);
        in_one_step(&mut doc, |doc| click(doc, ids[0], [10.0, 50.0]).unwrap());
        let now = seen(doc.data());
        let same = now.iter().any(|x| Some(x) == was.as_ref());
        (now.len(), same)
    };
    let loops = |doc: &mut Document, f: &dyn Fn(&mut LoopData, &mut ObjectId)| {
        scripted::run(doc, None, |d| {
            let mut id = ObjectId::NONE;
            f(d.loops.last_mut().unwrap(), &mut id);
        })
        .unwrap();
    };
    assert_eq!(run(&|_, _| {}), (1, false));
    assert_eq!(run(&|doc, _| loops(doc, &|l, _| l.lock = true)), (2, true));
    assert_eq!(run(&|doc, _| loops(doc, &|l, _| l.hide = true)), (2, true));
    // another operation
    assert_eq!(
        run(&|doc, _| loops(doc, &|l, _| l.ops.truncate(1))),
        (2, true)
    );
    let held = |doc: &mut Document, id: ObjectId| {
        commands::parts::make_part(doc, &[id].into())
            .unwrap()
            .value
            .unwrap();
    };
    assert_eq!(run(&held), (2, true));
    // a locked layer
    let on_layer = |doc: &mut Document, id: ObjectId| {
        let layer = LayerId::from_wire(7);
        scripted::run(doc, None, |d| {
            d.layers.push(Layer {
                id: layer,
                name: "Kept".into(),
                color: String::new(),
                hidden: false,
                locked: true,
            });
            let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
            l.lay = Some(layer);
        })
        .unwrap();
    };
    assert_eq!(run(&on_layer), (2, true));
}

/// A polyline becomes a curve when a piece joins it, so that the piece stays one; else it is left alone.
#[test]
fn a_polyline_beside_a_cut_is_a_curve_only_when_it_joins() {
    for joins in [true, false] {
        let end = if joins { 25.0 } else { 27.0 };
        let all = [
            circle([0.0, 0.0], 25.0),
            line([end, 0.0], [60.0, 0.0]),
            line([0.0, 10.0], [0.0, 40.0]),
        ];
        let (mut doc, ids) = document(&all);
        scripted::run(&mut doc, None, |d| {
            let l = d.loops.iter_mut().find(|l| l.id == ids[1]).unwrap();
            l.drop_native();
            if !joins {
                // (something else for it to be cut at)
                let b = d.loops.iter_mut().find(|l| l.id == ids[2]).unwrap();
                b.set_native(line([0.0, -40.0], [0.0, 40.0]), None).unwrap();
            }
        })
        .unwrap();
        in_one_step(&mut doc, |doc| click(doc, ids[0], [18.0, 17.0]).unwrap());
        let d = doc.data();
        let side = d.loops.iter().find(|l| l.id == ids[1]);
        assert_eq!(side.is_some_and(|l| !l.is_native()), !joins);
        let curved = d.loops.iter().filter(|l| l.is_native());
        let arcs = curved.filter(|l| contour(l).segs.iter().any(|s| matches!(s, Seg::Arc { .. })));
        assert_eq!(arcs.count(), 1);
    }
}

/// Two circles trimmed to the outline round both: closed again, with the start and the tabs of each that lie on it.
#[test]
fn two_circles_trimmed_against_each_other_are_one_closed_outline() {
    let (a, b) = (circle([60.0, 60.0], 30.0), circle([95.0, 60.0], 30.0));
    let (mut doc, ids) = document(&[a, b]);
    let [left, right] = [[30.0, 60.0], [125.0, 60.0]];
    let (inner, top) = ([90.0, 60.0], [60.0, 90.0]);
    mark(&mut doc, ids[0], &[left, inner, top]);
    mark(&mut doc, ids[1], &[[95.0, 30.0], right]);
    doc.take_follow_note();
    in_one_step(&mut doc, |doc| click(doc, ids[0], [89.0, 62.0]).unwrap());
    let said = doc.take_follow_note().unwrap();
    assert!(
        said.contains("1 holding tab ") && said.contains("start"),
        "{said}"
    );
    in_one_step(&mut doc, |doc| click(doc, ids[1], [66.0, 62.0]).unwrap());
    let said = doc.take_follow_note();
    assert!(said.is_none(), "{said:?}");
    let now = seen(doc.data());
    let [(l, tabs)] = &now[..] else {
        panic!("one outline")
    };
    assert!(contour(l).closed);
    let want = [left, top, [95.0, 30.0], right];
    let there = tabs.len() == 4
        && want
            .iter()
            .all(|p| tabs.iter().any(|t| far(t.1, *p) < DERIVED));
    assert!(there, "{tabs:?}");
    // the circle that was closed until then keeps its start
    let start = shapes::places::point_at(l, &l.start.unwrap()).unwrap().0;
    assert!(far(start, right) < DERIVED, "{start:?}");
}

#[test]
fn a_group_with_a_linked_copy_is_refused_and_an_opened_group_is_trimmed() {
    let all = [circle([60.0, 60.0], 30.0), line([0.0, 50.0], [200.0, 71.0])];
    let (mut doc, ids) = document(&all);
    mark(&mut doc, ids[0], &[[30.0, 60.0], [60.0, 90.0]]);
    let g = groups::group(&mut doc, &ids.iter().copied().collect()).unwrap();
    let g = g.value.selection;
    let inst = *g.first().unwrap();
    let mut session = doc.session(parts::edit_session(doc.data(), inst).unwrap());
    let before = session.data().clone();
    let c = contour(before.loops.iter().find(|l| l.id == ids[0]).unwrap()).clone();
    click(&mut session, ids[0], c.eval(1, 0.5).unwrap()).unwrap();
    assert_eq!(session.data().loops.len(), 2);
    commands::parts::commit_session(&mut doc, inst, "G", session.data()).unwrap();
    let part = &doc.data().parts[0];
    let l = part.loops.iter().find(|l| l.id == ids[0]).unwrap();
    assert!(
        !contour(l).closed && part.tabs.len() == 2,
        "{:?}",
        part.tabs
    );
    groups::duplicate_linked(&mut doc, &g, [0.0, 100.0]).unwrap();
    let was = doc.data().clone();
    let why = click(&mut doc, ids[0], [60.0, 90.0]).unwrap_err();
    assert!(why.contains("linked copies"), "{why}");
    assert_eq!(doc.data(), &was);
}

/// Very small and very large shapes, far from the origin, both ways round.
#[test]
fn a_cut_is_as_exact_on_tiny_and_on_huge_shapes() {
    for (size, at) in [(0.05, 0.0), (0.5, 900.0), (20.0, 3000.0), (1500.0, 100.0)] {
        for back in [false, true] {
            let c = circle([at, at], size);
            let c = if back { c.reversed().0 } else { c };
            let cut = line(
                [at - 2.0 * size, at + 0.3 * size],
                [at + 2.0 * size, at - 0.1 * size],
            );
            let (mut doc, ids) = document(&[c, cut]);
            let top = [at, at + size];
            let other = doc.data().loops[1].clone();
            in_one_step(&mut doc, |doc| click(doc, ids[0], top).unwrap());
            let l = doc.data().loops.iter().find(|l| l.id == ids[0]).unwrap();
            let c = contour(l);
            for p in [c.start, c.end()] {
                assert!(on(&other, p) < ENDS, "{size}: {}", on(&other, p));
                assert!((far(p, [at, at]) - size).abs() < ENDS, "{size}");
            }
            assert!(on(l, top) > 0.5 * size);
        }
    }
}

/// Nothing to cut at: no crossing, one touch of a closed shape, and a copy that lies exactly on it.
#[test]
fn a_shape_that_nothing_cuts_is_left_alone() {
    let c = circle([60.0, 60.0], 30.0);
    for other in [
        line([0.0, 0.0], [200.0, 0.0]),
        line([0.0, 90.0], [200.0, 90.0]),
        circle([60.0, 60.0], 30.0),
        circle([60.0, 60.0], 20.0),
    ] {
        let (doc, _) = document(&[c.clone(), other]);
        let loops = &doc.data().loops;
        let plan = plan_trim(&loops[0], loops, 0, [39.0, 39.0]);
        assert_eq!(plan.err(), Some(NoTrim::Nothing));
    }
}

struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[((self.unit() * v.len() as f64) as usize).min(v.len() - 1)]
    }
}

/// A shape on places of a coarse grid, so that edges, ends and centres of two often coincide or touch; `by` moves it a hair from there.
fn on_a_grid(r: &mut Rng, size: f64, by: f64) -> Option<Contour> {
    let cells = [0.0, 0.25, 0.5, 0.75, 1.0];
    let p = |r: &mut Rng| [0, 1].map(|_| r.of(&cells) * size + by);
    let c = p(r);
    if r.unit() < 0.3 {
        return Contour::circle_of(c, r.of(&cells[1..]) * size).ok();
    }
    let n = r.of(&[1, 2, 3, 4, 6]);
    let mut path = Contour::new(c);
    let mut last = c;
    for _ in 0..n {
        let to = p(r);
        if far(to, last) < 0.1 * size {
            continue;
        }
        path = match r.of(&[0, 0, 1, 2]) {
            0 => path.line(to),
            1 => path.arc(to, r.of(&[-1.0, 1.0, 0.41421356237309503, 0.1])),
            _ => path.cubic(p(r), p(r), to),
        };
        last = to;
    }
    if r.unit() < 0.5 && path.segs.len() > 1 {
        if far(last, c) > 0.1 * size {
            path = path.line(c);
        }
        path = path.close().ok()?;
    }
    (!path.segs.is_empty() && path.validate().is_ok()).then_some(path)
}

/// Whatever lies on whatever: what goes and what stays are the whole outline, what stays is on it, and it is cut where the two meet.
#[test]
fn shapes_that_coincide_and_touch_are_cut_into_exact_parts() {
    let mut cuts = 0;
    for seed in 1..=4000u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let size = r.of(&[0.2, 8.0, 100.0, 1700.0]);
        let by = r.of(&[0.0, 0.0, 1e-7, 1e-4, 0.006, 0.02]);
        let Some(c) = on_a_grid(&mut r, size, 0.0) else {
            continue;
        };
        let shape = |c: Contour, line: bool| {
            let mut l = LoopData::default();
            l.set_native(c, None).ok()?;
            if line {
                l.drop_native();
            }
            Some(l)
        };
        let count = r.of(&[1, 2, 4]);
        let others = (0..count).filter_map(|_| on_a_grid(&mut r, size, by));
        let others: Vec<Contour> = others.collect();
        let lines = r.unit() < 0.2;
        // (one with nothing inside is no shape)
        let Some(own) = shape(c.clone(), false) else {
            continue;
        };
        let mut loops = vec![own];
        loops.extend(others.into_iter().filter_map(|c| shape(c, lines)));
        let at = c.eval(r.of(&[0, c.segs.len() - 1]), r.unit()).unwrap();
        let plan = match plan_trim(&loops[0], &loops, 0, at) {
            Ok(plan) => plan,
            Err(NoTrim::Nothing) => continue,
            Err(e) => panic!("{seed}: {e:?}"),
        };
        cuts += 1;
        let long = |c: &Contour| c.length(1e-7 * size).unwrap();
        let red: f64 = plan.remove.windows(2).map(|p| far(p[0], p[1])).sum();
        let left: f64 = plan.pieces.iter().map(|l| long(contour(l))).sum();
        let off = (red + left - long(&c)).abs();
        assert!(off < 0.002 * size + (0.2 * size).min(0.06), "{seed}: {off}");
        let own_ends = [c.start, c.end()];
        for l in &plan.pieces {
            let piece = contour(l);
            assert!(!piece.closed && piece.validate().is_ok());
            for k in 0..piece.segs.len() {
                for t in [0.0, 0.3, 0.8, 1.0] {
                    let p = piece.eval(k, t).unwrap();
                    let off = c.nearest(p).unwrap().dist;
                    // (the nearest place of a large cubic with a cusp is not found more exactly)
                    assert!(off < ENDS + 1e-7 * size, "{seed}: {off}");
                }
            }
            for end in [piece.start, piece.end()] {
                let own_end = !c.closed && own_ends.iter().any(|p| far(*p, end) < ENDS);
                let near = loops[1..].iter().map(|o| on(o, end));
                // (an end that stops just short of it is on it)
                let ok = near.fold(f64::INFINITY, f64::min) < 0.0101;
                // or the shape meets itself there
                let own = (0..c.segs.len()).filter(|k| {
                    let one = Contour::of(c.seg_from(*k), vec![c.segs[*k]], false);
                    one.nearest(end).unwrap().dist < ENDS
                });
                assert!(
                    own_end
                        || ok
                        || own.count() > 1
                        || c.segs.iter().any(|s| matches!(s, Seg::Cubic { .. })),
                    "{seed}: {end:?}"
                );
            }
        }
    }
    assert!(cuts > 1500, "{cuts}");
}
