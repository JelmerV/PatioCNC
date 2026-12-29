//! Several sheets in one project ([plan](../docs/plans/sheets.md)): which sheet a thing is cut from, the commands on sheets, undo, and
//! what a file may hold. `golden::matrix::fixtures` compares the programs with those of one-sheet projects over all golden fixtures.
use patiocnc_core::commands::{self, scripted, sheets as cmd};
use patiocnc_core::document::edit::EditError;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{Clamp, GridArray, Operation, ProjectData, Sheet, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::sheets::{self, SheetError};
use patiocnc_core::toolpath::{Cache, Cancel};
use patiocnc_core::{expand, load_project, parts, save_project, shapes, Units};
use serde_json::{json, Value};

const FIRST: ObjectId = ObjectId::NONE;

fn op() -> OperationId {
    OperationId::from_wire(1).unwrap()
}

/// A 200 × 100 sheet and one engraving operation.
fn blank() -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (200.0, 100.0, 12.0);
    let mut p = shapes::default_op_params(&d.tools[0].id);
    p.kind = OpKind::Online;
    p.depth = 2.0;
    d.ops.push(Operation {
        id: op(),
        name: "Engrave".into(),
        p,
    });
    d.oid = 1;
    d
}

fn rect(d: &mut ProjectData, x: f64, y: f64, w: f64, h: f64) -> ObjectId {
    d.loops
        .push(shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op())));
    patiocnc_core::ids::normalize(d);
    d.loops.last().unwrap().id
}

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

fn sel(ids: &[ObjectId]) -> Selection {
    ids.iter().copied().collect()
}

/// A sheet of 200 × 100 at (x, y).
fn sheet(d: &mut ProjectData, x: f64, y: f64) {
    let stock = d.stock.clone();
    d.sheets.push(Sheet {
        id: FIRST,
        x,
        y,
        stock,
        clamps: None,
    });
    patiocnc_core::ids::normalize(d);
}

/// The boxes of what each sheet cuts, from its own corner, in µm.
fn cut(d: &ProjectData) -> Vec<Vec<[i64; 4]>> {
    sheets::jobs(d)
        .iter()
        .map(|j| {
            let mut v: Vec<_> = (j.data.loops.iter())
                .map(|l| {
                    shapes::bbox(l)
                        .unwrap()
                        .map(|v| (v * 1000.0).round() as i64)
                })
                .collect();
            v.sort_unstable();
            v
        })
        .collect()
}

fn programs(d: &ProjectData, cache: &Cache) -> Vec<(usize, String)> {
    sheets::generate_cached(d, Units::Metric, cache, &Cancel::never())
        .unwrap()
        .iter()
        .map(|s| (s.index, s.out.gcode()))
        .collect()
}

// ---------- which sheet ----------

#[test]
fn the_sheet_a_shape_is_cut_from() {
    // sheets at x 0..200 and 250..450; (x, y, w, h) and the sheet it is on
    let table: [(&str, [f64; 4], Option<usize>, usize); 11] = [
        ("inside", [10.0, 10.0, 50.0, 50.0], Some(0), 1),
        ("inside the second", [260.0, 10.0, 50.0, 50.0], Some(1), 1),
        ("over the edge", [180.0, 10.0, 60.0, 20.0], Some(0), 1),
        ("a corner only", [199.0, 99.0, 45.0, 60.0], Some(0), 1),
        (
            "two, more on the second",
            [190.0, 0.0, 100.0, 20.0],
            Some(1),
            2,
        ),
        ("two, equal", [190.0, 0.0, 70.0, 20.0], Some(0), 2),
        ("between", [205.0, 10.0, 40.0, 20.0], None, 0),
        ("against the edge", [200.0, 10.0, 50.0, 20.0], None, 0),
        ("above", [10.0, 120.0, 50.0, 50.0], None, 0),
        ("a line", [260.0, 10.0, 50.0, 0.0], Some(1), 1),
        ("a point", [300.0, 50.0, 0.0, 0.0], Some(1), 1),
    ];
    for (name, [x, y, w, h], want, touched) in table {
        let mut d = blank();
        sheet(&mut d, 250.0, 0.0);
        let mut l = match name {
            "a line" => shapes::new_poly(&[[x, y], [x + w, y]], false, Some(op())).unwrap(),
            "a point" => shapes::new_point([x, y], Some(op())),
            _ => shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op())),
        };
        l.id = ObjectId::from_wire(900);
        d.loops.push(l);
        d.sid = 900;
        assert_eq!(sheets::of_shape(&d, d.loops[0].id), want, "{name}");
        let b = shapes::bbox(&d.loops[0]).unwrap();
        assert_eq!(sheets::Places::new(&d).touched(b), touched, "{name}");
        let jobs = cut(&d);
        for (k, on) in jobs.iter().enumerate() {
            assert_eq!(on.len(), usize::from(want == Some(k)), "{name}, sheet {k}");
        }
        // with one sheet everything is on it
        d.sheets.clear();
        assert_eq!(sheets::of_shape(&d, d.loops[0].id), Some(0), "{name}");
        assert_eq!(cut(&d)[0].len(), 1, "{name}");
    }
}

#[test]
fn copies_of_an_array_and_of_a_group_are_placed_one_by_one() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    // originals at 100, copies at 200 (between the sheets) and 300
    let a = rect(&mut d, 100.0, 10.0, 40.0, 30.0);
    d.arrays.push(GridArray {
        id: 1,
        cols: 3,
        rows: 1,
        sx: 60.0,
        ..GridArray::default()
    });
    d.loops[0].arr = Some(1);
    assert_eq!(cut(&d)[0], [[100_000, 10_000, 140_000, 40_000]]);
    assert_eq!(cut(&d)[1], [[50_000, 10_000, 90_000, 40_000]]);
    assert_eq!(sheets::of_shape(&d, a), Some(0));

    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    let (a, b) = (
        rect(&mut d, 10.0, 10.0, 40.0, 10.0),
        rect(&mut d, 10.0, 30.0, 10.0, 10.0),
    );
    let mut doc = doc(d);
    let first = scripted::run(&mut doc, Some("Group"), |d| {
        parts::make_part(d, &sel(&[a, b]), "Bracket")
    })
    .unwrap()
    .value
    .unwrap();
    // turned and mirrored on the second sheet, and once between the sheets
    scripted::run(&mut doc, Some("Copies"), |d| {
        let two = parts::duplicate_instance(d, first, 300.0, 20.0).unwrap();
        let i = d.instances.iter_mut().find(|i| i.id == two).unwrap();
        i.rot_deg = 90.0;
        i.mirror = true;
        parts::duplicate_instance(d, first, 0.0, 200.0).unwrap();
    })
    .unwrap();
    let d = doc.data();
    let on = cut(d);
    assert_eq!((on[0].len(), on[1].len()), (2, 2));
    let turned: Vec<(i64, i64)> = on[1].iter().map(|b| (b[2] - b[0], b[3] - b[1])).collect();
    assert!(turned.contains(&(10_000, 40_000)), "{turned:?}");
    let expanded = expand::cutting(d);
    assert_eq!(expanded.loops.len(), 6, "one copy is on no sheet");
}

#[test]
fn manual_tabs_and_numbers_stay_with_their_operation() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    rect(&mut d, 260.0, 10.0, 50.0, 50.0);
    // a second operation with nothing on sheet 1, and one with nothing at all
    for n in 2..4 {
        let mut o = d.ops[0].clone();
        o.id = OperationId::from_wire(n).unwrap();
        d.ops.push(o);
    }
    d.oid = 3;
    let second = d.ops[1].id;
    d.loops[0].ops.push(second);
    let out = sheets::generate(&d, Units::Metric).unwrap();
    assert_eq!(out.len(), 1, "an empty sheet has no program");
    assert_eq!(out[0].index, 1);
    let ops: std::collections::BTreeSet<usize> = out[0].out.moves.iter().map(|m| m.op).collect();
    assert_eq!(ops, [0, 1].into());
    let none: Vec<_> = (out[0].out.notes.iter())
        .filter(|n| n.code == patiocnc_core::toolpath::NoteCode::NoShapes)
        .map(|n| n.op)
        .collect();
    assert_eq!(none, [Some(2)], "said once, for the one that cuts nowhere");
}

#[test]
fn nothing_on_any_sheet_is_an_error_and_one_program_refuses_several_sheets() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    rect(&mut d, 0.0, 300.0, 20.0, 20.0);
    let e = sheets::generate(&d, Units::Metric).unwrap_err();
    assert!(e.contains("lies on a sheet"), "{e}");
    rect(&mut d, 0.0, 0.0, 20.0, 20.0);
    assert!(sheets::generate(&d, Units::Metric).is_ok());
    // what cannot be cut says on which sheet it lies
    let own = d.clone();
    d.ops[0].p.kind = OpKind::Pocket;
    d.sheets[0].stock.name = "Shelves".into();
    let narrow = rect(&mut d, 260.0, 10.0, 60.0, 1.0);
    let e = sheets::generate(&d, Units::Metric).unwrap_err();
    assert!(e.starts_with("Sheet 2: Shelves: No toolpath"), "{e}");
    d = own;
    assert!(d.loops.iter().all(|l| l.id != narrow));
    // what would cut everything as one job from sheet 1's stock
    assert!(patiocnc_core::generate(&d, Units::Metric).is_err());
}

#[test]
fn cold_warm_and_without_a_cache_agree_and_a_moved_sheet_prepares_nothing() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    d.ops[0].p.kind = OpKind::Pocket;
    rect(&mut d, 20.0, 20.0, 60.0, 40.0);
    rect(&mut d, 270.0, 10.0, 70.0, 50.0);
    let cache = Cache::with_budget(1 << 26, 1 << 26);
    let cold = programs(&d, &cache);
    assert_eq!(cold.len(), 2);
    assert_eq!(programs(&d, &cache), cold, "warm");
    assert_eq!(
        programs(&d, &Cache::disabled()),
        cold,
        "PATIOCNC_NO_CACHE=1"
    );
    let runs = cache.stats().prepare_runs;
    d.sheets[0].x += 40.0;
    shapes::translate(&mut d.loops[1], 40.0, 0.0);
    assert_eq!(programs(&d, &cache), cold);
    assert_eq!(cache.stats().prepare_runs, runs);
}

/// The relief is on sheet 1. A shape on sheet 2 that is linked to its operation is cut by that operation nowhere, as in a project
/// with one sheet.
#[test]
fn an_operation_on_the_relief_never_cuts_the_shapes_linked_to_it() {
    for kind in [OpKind::Relief, OpKind::Photo] {
        let mut d = blank();
        sheet(&mut d, 250.0, 0.0);
        d.ops[0].p.kind = kind;
        d.relief = Some(patiocnc_core::model::Relief {
            name: "Hill".into(),
            nx: 30,
            ny: 20,
            res: 1.0,
            zmax: 5.0,
            hm: "".into(),
            x: 10.0,
            y: 10.0,
            scale: 1.0,
            edge: false,
        });
        rect(&mut d, 260.0, 10.0, 50.0, 50.0);
        let mut second = d.ops[0].clone();
        second.id = OperationId::from_wire(2).unwrap();
        second.p.kind = OpKind::Online;
        d.ops.push(second);
        d.oid = 2;
        let jobs = sheets::jobs(&d);
        assert_eq!((jobs[0].cuts(), jobs[1].cuts()), (true, false), "{kind:?}");
        assert!(jobs[1].data.loops.is_empty(), "{kind:?}");
        // another operation still cuts it, alone
        let id = d.ops[1].id;
        d.loops[0].ops.push(id);
        let jobs = sheets::jobs(&d);
        assert_eq!(jobs[1].data.loops[0].ops, [id], "{kind:?}");
        assert!(jobs[1].cuts());
        assert!(jobs[1].data.relief.is_none() && jobs[0].data.relief.is_some());
    }
}

/// A sheet of its own for the pocket, its plug on a third.
fn inlay_on_the_second() -> (Document, Selection) {
    let mut d = blank();
    d.ops.clear();
    d.loops
        .push(shapes::new_rect([260.0, 20.0], [290.0, 60.0], 0.0, None));
    sheet(&mut d, 250.0, 0.0);
    let pocket = sel(&[d.loops[0].id]);
    let mut doc = doc(d);
    let plug = commands::linked::add_inlay(&mut doc, &pocket, None).unwrap();
    let all = plug.value.unwrap().union(&pocket).copied().collect();
    assert!(doc.data().ops.iter().any(|o| o.p.sheet.is_some()));
    (doc, all)
}

#[test]
fn an_inlay_needs_nothing_on_the_first_sheet() {
    let (doc, _) = inlay_on_the_second();
    let out = sheets::generate(doc.data(), Units::Metric).unwrap();
    let made: Vec<_> = (out.iter()).map(|s| (s.index, s.out.moves[0].op)).collect();
    // the pocket from the second, the plug from the third
    assert_eq!(made, [(1, 0), (2, 1)]);
}

// ---------- the commands ----------

/// Runs `f`, checks that it is one step that undo and redo repeat exactly, and gives back what it returned.
fn one_step<T>(doc: &mut Document, f: impl FnOnce(&mut Document) -> T) -> T {
    let content = |d: &ProjectData| {
        let mut d = d.clone();
        (d.sid, d.oid) = (0, 0); // ids are never given out twice, so the counters stay
        d
    };
    let (before, picked) = (content(doc.data()), doc.selection().clone());
    let out = f(doc);
    let (after, now) = (content(doc.data()), doc.selection().clone());
    assert_ne!(before, after);
    doc.undo(Scope::All).unwrap();
    assert_eq!(content(doc.data()), before);
    assert_eq!(doc.selection(), &picked);
    doc.redo(Scope::All).unwrap();
    assert_eq!(content(doc.data()), after);
    assert_eq!(doc.selection(), &now);
    out
}

#[test]
fn a_new_sheet_never_takes_a_shape() {
    let mut d = blank();
    rect(&mut d, 10.0, 10.0, 50.0, 50.0);
    // right where the next sheet would go, overhanging, and far to the right
    let beside = rect(&mut d, 260.0, 10.0, 40.0, 40.0);
    let far = rect(&mut d, 600.0, 90.0, 40.0, 40.0);
    let mut doc = doc(d);
    let made = one_step(&mut doc, |doc| cmd::add(doc, FIRST).unwrap().value);
    assert_eq!(made.effects.stopped, sel(&[beside, far]));
    let s = &doc.data().sheets[0];
    assert_eq!((s.x, s.y, s.id), (350.0, 0.0, made.id));
    for n in 2..12 {
        let made = one_step(&mut doc, |doc| cmd::add(doc, FIRST).unwrap().value);
        assert_eq!(made.effects, sheets::Effects::default(), "sheet {}", n + 1);
        assert_eq!(cut(doc.data()).iter().map(Vec::len).sum::<usize>(), 1);
    }
    let rows: Vec<f64> = (sheets::all(doc.data()).iter()).map(|s| s.y).collect();
    assert_eq!(
        rows,
        [0., 0., 0., 0., 0., 150., 150., 150., 150., 150., 300., 300.]
    );
    for _ in doc.data().sheets.len() + 1..sheets::MAX_SHEETS {
        cmd::add(&mut doc, FIRST).unwrap();
    }
    let was = doc.data().clone();
    assert_eq!(
        cmd::add(&mut doc, FIRST).unwrap_err(),
        EditError::Sheets(SheetError::TooMany)
    );
    assert_eq!(doc.data(), &was);
}

#[test]
fn a_larger_sheet_moves_its_neighbours_with_everything_on_them() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    sheet(&mut d, 500.0, 0.0);
    sheet(&mut d, 0.0, 150.0);
    rect(&mut d, 10.0, 10.0, 50.0, 50.0);
    rect(&mut d, 260.0, 10.0, 50.0, 50.0);
    rect(&mut d, 510.0, 10.0, 60.0, 50.0);
    rect(&mut d, 10.0, 160.0, 70.0, 50.0);
    d.sheets[1].clamps = Some(vec![Clamp {
        x: 1.0,
        y: 1.0,
        w: 10.0,
        h: 10.0,
        height: 5.0,
    }]);
    let was = cut(&d);
    let ids: Vec<ObjectId> = d.sheets.iter().map(|s| s.id).collect();
    let mut doc = doc(d);
    let size = |d: &ProjectData, w: f64, h: f64| Stock {
        w,
        h,
        ..d.stock.clone()
    };
    // sheet 1, both ways
    let to = size(doc.data(), 230.4, 120.0);
    let v = one_step(&mut doc, |doc| {
        cmd::set_stock(doc, FIRST, to).unwrap().value
    });
    assert_eq!(v.effects, sheets::Effects::default());
    assert_eq!(cut(doc.data()), was);
    let at: Vec<_> = doc.data().sheets.iter().map(|s| (s.x, s.y)).collect();
    assert_eq!(at, [(281.0, 0.0), (531.0, 0.0), (0.0, 170.0)]);
    // the second: only what is right of it
    let to = size(doc.data(), 300.0, 100.0);
    one_step(&mut doc, |doc| cmd::set_stock(doc, ids[0], to).unwrap());
    assert_eq!(cut(doc.data()), was);
    let at: Vec<_> = doc.data().sheets.iter().map(|s| (s.x, s.y)).collect();
    assert_eq!(at, [(281.0, 0.0), (631.0, 0.0), (0.0, 170.0)]);
    // smaller moves nothing
    let to = size(doc.data(), 100.0, 100.0);
    one_step(&mut doc, |doc| cmd::set_stock(doc, ids[0], to).unwrap());
    let now: Vec<_> = doc.data().sheets.iter().map(|s| (s.x, s.y)).collect();
    assert_eq!(at, now);
    // a size nothing can have changes nothing
    for w in [0.0, -1.0, f64::NAN, f64::INFINITY, 1e7] {
        let was = doc.data().clone();
        let to = size(doc.data(), w, 100.0);
        let e = cmd::set_stock(&mut doc, ids[0], to).unwrap_err();
        assert_eq!(e, EditError::Sheets(SheetError::Size));
        assert_eq!(doc.data(), &was);
    }
}

#[test]
fn the_first_sheet_stays_at_the_origin_when_one_left_of_it_grows() {
    let mut d = blank();
    sheet(&mut d, -260.0, 0.0);
    rect(&mut d, 10.0, 10.0, 50.0, 50.0);
    rect(&mut d, -250.0, 10.0, 40.0, 50.0);
    let was = cut(&d);
    let id = d.sheets[0].id;
    let mut doc = doc(d);
    let to = Stock {
        w: 300.0,
        ..doc.data().stock.clone()
    };
    one_step(&mut doc, |doc| cmd::set_stock(doc, id, to).unwrap());
    assert_eq!(cut(doc.data()), was);
    assert_eq!(doc.data().sheets[0].x, -350.0);
}

#[test]
fn removing_the_first_sheet_puts_the_next_in_its_place() {
    let mut d = blank();
    sheet(&mut d, 250.0, 10.0);
    sheet(&mut d, 500.0, 0.0);
    d.sheets[0].stock.t = 6.0;
    let clamp = |x: f64| Clamp {
        x,
        y: 1.0,
        w: 10.0,
        h: 10.0,
        height: 5.0,
    };
    d.clamps = vec![clamp(1.0)];
    d.sheets[0].clamps = Some(vec![clamp(2.0)]);
    let a = rect(&mut d, 10.0, 10.0, 50.0, 50.0);
    rect(&mut d, 260.0, 20.0, 60.0, 50.0);
    rect(&mut d, 510.0, 10.0, 70.0, 50.0);
    let was = programs(&d, &Cache::new());
    let ids: Vec<ObjectId> = d.sheets.iter().map(|s| s.id).collect();
    let mut doc = doc(d);
    let e = one_step(&mut doc, |doc| cmd::remove(doc, FIRST).unwrap().value);
    assert_eq!(e.stopped, sel(&[a]));
    assert!(e.shifted.is_empty() && e.started.is_empty(), "{e:?}");
    let d = doc.data();
    assert_eq!(
        (d.stock.t, d.sheets.len(), d.sheets[0].id),
        (6.0, 1, ids[1])
    );
    assert_eq!(d.clamps, [clamp(2.0)]);
    assert_eq!(
        d.sheets[0].clamps,
        Some(vec![clamp(1.0)]),
        "keeps what it had"
    );
    let now = programs(d, &Cache::new());
    // the same programs, each under the number its sheet has now
    let renumbered = |t: &str, from: usize| {
        t.replace(
            &format!("(Sheet {from}: "),
            &format!("(Sheet {}: ", from - 1),
        )
    };
    assert_eq!(now[0].1, renumbered(&was[1].1, 2));
    assert_eq!(now[1].1, renumbered(&was[2].1, 3));
    // the last but one: everything is on the sheet that is left
    let e = one_step(&mut doc, |doc| cmd::remove(doc, ids[1]).unwrap().value);
    assert_eq!(e.started, sel(&[a]));
    assert!(e.stopped.is_empty());
    let was = doc.data().clone();
    assert_eq!(
        cmd::remove(&mut doc, FIRST).unwrap_err(),
        EditError::Sheets(SheetError::Last)
    );
    assert_eq!(doc.data(), &was);
}

#[test]
fn a_copied_sheet_cuts_the_same() {
    let mut d = blank();
    d.stock.name = "Shelves".into();
    rect(&mut d, 10.0, 10.0, 30.0, 30.0);
    let part = rect(&mut d, 120.0, 10.0, 30.0, 30.0);
    d.arrays.push(GridArray {
        id: 1,
        cols: 2,
        rows: 1,
        sx: 5.0,
        ..GridArray::default()
    });
    d.loops[0].arr = Some(1);
    let mut doc = doc(d);
    scripted::run(&mut doc, Some("Group"), |d| {
        parts::make_part(d, &sel(&[part]), "Bracket")
    })
    .unwrap();
    let made = one_step(&mut doc, |doc| cmd::duplicate(doc, FIRST).unwrap().value);
    let d = doc.data();
    assert_eq!((made.left_out, made.copies.len()), (0, 2));
    assert_eq!(doc.selection(), &made.copies);
    assert_eq!(
        (d.arrays.len(), d.parts.len(), d.instances.len()),
        (2, 1, 2)
    );
    assert_eq!(d.sheets[0].stock.name, "", "names are not copied");
    let on = cut(d);
    assert_eq!(on[0].len(), 3);
    assert_eq!(on[0], on[1]);
    // an array that reaches past the sheet is not copied, only what it is made from
    scripted::run(&mut doc, Some("More"), |d| d.arrays[0].rows = 9).unwrap();
    let made = one_step(&mut doc, |doc| cmd::duplicate(doc, FIRST).unwrap().value);
    assert_eq!(made.left_out, 5);
    assert_eq!(doc.data().arrays.len(), 2);
}

#[test]
fn a_copied_sheet_is_without_the_inlay_and_still_cuts() {
    let (mut doc, inlay) = inlay_on_the_second();
    let id = doc.data().sheets[0].id;
    let was = programs(doc.data(), &Cache::new());
    let made = one_step(&mut doc, |doc| cmd::duplicate(doc, id).unwrap().value);
    assert!(made.copies.is_empty());
    assert!(!made.inlays.is_empty() && made.inlays.is_subset(&inlay));
    assert_eq!(programs(doc.data(), &Cache::new()), was);
}

#[test]
fn names_and_clamps() {
    let mut d = blank();
    rect(&mut d, 10.0, 10.0, 30.0, 30.0);
    let cache = Cache::with_budget(1 << 26, 1 << 26);
    let plain = programs(&d, &cache);
    let runs = cache.stats();
    let mut doc = doc(d);
    one_step(&mut doc, |doc| cmd::rename(doc, FIRST, "  Sides ").unwrap());
    assert_eq!(doc.data().stock.name, "Sides");
    assert!(patiocnc_core::stale::stale_ops(
        &{
            let mut d = doc.data().clone();
            d.stock.name.clear();
            d
        },
        doc.data()
    )
    .is_empty());
    assert_eq!(programs(doc.data(), &cache), plain, "a name cuts nothing");
    let now = cache.stats();
    assert_eq!(
        (now.prepare_runs, now.plan_runs),
        (runs.prepare_runs, runs.plan_runs),
        "nor is anything made again for it"
    );
    let id = cmd::add(&mut doc, FIRST).unwrap().value.id;
    one_step(&mut doc, |doc| cmd::rename(doc, id, "Shelves").unwrap());
    assert_eq!(doc.data().sheets[0].stock.name, "Shelves");
    assert!(!cmd::rename(&mut doc, id, "Shelves").unwrap().changed.any());
    let clamps = vec![Clamp {
        x: 1.0,
        y: 2.0,
        w: 3.0,
        h: 4.0,
        height: 5.0,
    }];
    let (one, own) = (clamps.clone(), clamps.clone());
    one_step(&mut doc, |doc| cmd::set_clamps(doc, id, Some(own)).unwrap());
    assert!(sheets::all(doc.data())[0].clamps.is_empty());
    one_step(&mut doc, |doc| cmd::set_clamps(doc, id, None).unwrap());
    one_step(&mut doc, |doc| {
        cmd::set_clamps(doc, FIRST, Some(one)).unwrap()
    });
    assert_eq!(sheets::all(doc.data())[1].clamps, clamps);
    let gone = ObjectId::from_wire(9999);
    let missing = EditError::Sheets(SheetError::Missing);
    assert_eq!(cmd::rename(&mut doc, gone, "x").unwrap_err(), missing);
    assert_eq!(cmd::add(&mut doc, gone).unwrap_err(), missing);
    assert_eq!(cmd::duplicate(&mut doc, gone).unwrap_err(), missing);
    assert_eq!(cmd::remove(&mut doc, gone).unwrap_err(), missing);
}

/// The clamps card: a change goes to the sheet it is about, or to all that share the first sheet's.
#[test]
fn the_clamps_card_changes_the_clamps_of_its_sheet() {
    use patiocnc_core::commands::panel::{apply, Intent};
    let clamp = |x: f64| Clamp {
        x,
        y: 10.0,
        w: 30.0,
        h: 20.0,
        height: 15.0,
    };
    let mut d = blank();
    d.clamps = vec![clamp(1.0)];
    sheet(&mut d, 300.0, 0.0);
    sheet(&mut d, 600.0, 0.0);
    let (two, three) = (d.sheets[0].id, d.sheets[1].id);
    let mut doc = doc(d);
    let on = |doc: &Document| {
        let all = sheets::all(doc.data());
        all.iter().map(|s| s.clamps.to_vec()).collect::<Vec<_>>()
    };
    apply(&mut doc, &Intent::Clamps(two, vec![clamp(2.0)])).unwrap();
    assert_eq!(on(&doc), vec![vec![clamp(2.0)]; 3], "shared by all");
    doc.end_continuous();
    // its own: a copy to begin with, which the others do not follow
    apply(&mut doc, &Intent::OwnClamps(two, true)).unwrap();
    assert_eq!(on(&doc), vec![vec![clamp(2.0)]; 3]);
    apply(&mut doc, &Intent::Clamps(two, vec![])).unwrap();
    apply(&mut doc, &Intent::Clamps(three, vec![clamp(3.0)])).unwrap();
    let want = [vec![clamp(3.0)], vec![], vec![clamp(3.0)]];
    assert_eq!(on(&doc), want);
    // asking again, and a sheet that is gone, change nothing
    doc.end_continuous();
    let steps = doc.history().undo_len();
    for i in [
        Intent::OwnClamps(two, true),
        Intent::OwnClamps(three, false),
        Intent::Clamps(two, vec![]),
        Intent::Clamps(ObjectId::from_wire(999), vec![clamp(9.0)]),
    ] {
        assert!(!apply(&mut doc, &i).unwrap().changed.any(), "{i:?}");
    }
    assert_eq!(doc.history().undo_len(), steps);
    apply(&mut doc, &Intent::OwnClamps(two, false)).unwrap();
    assert_eq!(on(&doc), vec![vec![clamp(3.0)]; 3]);
}

/// The clamps that a sheet has of its own are still changed when the job setup is used inside an opened group.
#[test]
fn clamps_of_a_sheet_set_with_a_group_open_come_back() {
    let clamp = |x: f64| Clamp {
        x,
        y: 40.0,
        w: 30.0,
        h: 20.0,
        height: 15.0,
    };
    let mut d = blank();
    d.clamps = vec![clamp(1.0)];
    let shapes = [
        rect(&mut d, 10.0, 10.0, 20.0, 20.0),
        rect(&mut d, 50.0, 10.0, 20.0, 20.0),
    ];
    sheet(&mut d, 300.0, 0.0);
    let two = d.sheets[0].id;
    let mut doc = doc(d);
    let made = commands::parts::make_part(&mut doc, &sel(&shapes)).unwrap();
    let at = made.value.expect("a group");
    let mut sub = parts::edit_session(doc.data(), at).unwrap();
    sub.sheets[0].clamps = Some(vec![clamp(2.0)]);
    let steps = doc.history().undo_len();
    commands::parts::commit_session(&mut doc, at, "G", &sub).unwrap();
    let on = sheets::or_first(doc.data(), two).clamps.to_vec();
    assert_eq!(
        (on, &doc.data().clamps),
        (vec![clamp(2.0)], &vec![clamp(1.0)])
    );
    assert_eq!(doc.history().undo_len(), steps + 1);
}

/// *Add a sheet here*: what lay beside the only sheet is cut from the new one, and the rest from where it was.
#[test]
fn a_sheet_added_here_cuts_what_lay_beside_the_first() {
    let mut d = blank();
    rect(&mut d, 10.0, 10.0, 20.0, 20.0);
    rect(&mut d, 20.0, 150.0, 60.0, 40.0);
    let mut doc = doc(d);
    let made = one_step(&mut doc, cmd::add_here).unwrap().value;
    assert_eq!(doc.data().sheets[0].id, made.id);
    assert!(made.effects.stopped.is_empty());
    assert_eq!(
        cut(doc.data()).iter().map(Vec::len).collect::<Vec<_>>(),
        [1, 1]
    );
    // with two there is no such offer
    assert!(matches!(
        cmd::add_here(&mut doc),
        Err(EditError::Sheets(SheetError::NoPlace))
    ));
}

/// What lies over the edge of the first sheet stays on it: the new sheet keeps clear of it, or there is no offer.
#[test]
fn a_sheet_added_here_takes_nothing_from_the_first() {
    let mut d = blank();
    (d.stock.w, d.stock.h) = (200.0, 100.0);
    let over = rect(&mut d, 185.0, 10.0, 65.0, 30.0);
    let beside = rect(&mut d, 300.0, 10.0, 40.0, 30.0);
    let mut near = d.clone();
    let mut two = doc(d);
    let e = cmd::add_here(&mut two).unwrap().value.effects;
    assert_eq!(e.shifted, sel(&[beside]), "not {over:?}");
    assert_eq!(
        cut(two.data()).iter().map(Vec::len).collect::<Vec<_>>(),
        [1, 1]
    );
    rect(&mut near, 210.0, 60.0, 30.0, 30.0);
    assert_eq!(patiocnc_core::sheets::room_here(&near), None);

    // a line over the edge: along the edge of the new sheet it would be on that one
    for (y, offered) in [(50.0, false), (49.0, true)] {
        let mut d = blank();
        (d.stock.w, d.stock.h) = (200.0, 100.0);
        let part = rect(&mut d, 210.0, 50.0, 190.0, 40.0);
        let line = [[190.0, y], [260.0, y]];
        d.loops
            .push(shapes::new_poly(&line, false, Some(op())).unwrap());
        patiocnc_core::ids::normalize(&mut d);
        let shifted = cmd::add_here(&mut doc(d)).map(|o| o.value.effects.shifted);
        assert_eq!(shifted.ok(), offered.then(|| sel(&[part])), "{y}");
    }
}

#[test]
fn moving_to_a_sheet_keeps_the_place_on_it() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    d.sheets[0].stock.w = 100.0;
    let id = d.sheets[0].id;
    let a = rect(&mut d, 10.0, 15.0, 30.0, 30.0);
    let b = rect(&mut d, 160.0, 15.0, 30.0, 30.0);
    let loose = rect(&mut d, 0.0, 500.0, 30.0, 30.0);
    let mut doc = doc(d);
    let mut place = |s: ObjectId, to: ObjectId| {
        let e = one_step(&mut doc, |doc| {
            cmd::move_to_sheet(doc, &sel(&[s]), to).unwrap().value
        });
        let l = doc.data().loops.iter().find(|l| l.id == s).unwrap();
        let b = shapes::bbox(l).unwrap();
        (e, [b[0], b[1]])
    };
    let (e, at) = place(a, id);
    assert_eq!((at, e.shifted), ([260.0, 15.0], sel(&[a])));
    assert_eq!(place(b, id).1, [320.0, 15.0], "inside the smaller sheet");
    let (e, at) = place(loose, id);
    assert_eq!((at, e.started), ([250.0, 0.0], sel(&[loose])));
    assert_eq!(place(a, FIRST).1, [10.0, 15.0]);
    assert!(!cmd::move_to_sheet(&mut doc, &sel(&[a]), FIRST)
        .unwrap()
        .changed
        .any());
}

// ---------- files ----------

fn wire(d: &ProjectData) -> String {
    let mut f = shapes::blank_project();
    f.data = d.clone();
    save_project(&f).unwrap()
}

#[test]
fn sheets_are_written_only_when_there_are_some() {
    let mut d = blank();
    let one: Value = serde_json::from_str(&wire(&d)).unwrap();
    assert!(one["data"].get("sheets").is_none() && one["data"]["stock"].get("name").is_none());
    sheet(&mut d, 250.0, 0.0);
    let two: Value = serde_json::from_str(&wire(&d)).unwrap();
    assert_eq!(two["v"], one["v"]);
    let back = load_project(&two.to_string()).unwrap().data;
    assert_eq!(back.sheets, d.sheets);
}

#[test]
fn files_with_sheets_that_cannot_be() {
    let mut d = blank();
    sheet(&mut d, 250.0, 0.0);
    rect(&mut d, 260.0, 10.0, 30.0, 30.0);
    let good: Value = serde_json::from_str(&wire(&d)).unwrap();
    let with = |f: &dyn Fn(&mut Value)| {
        let mut v = good.clone();
        f(&mut v["data"]);
        load_project(&v.to_string())
    };
    type Damage<'a> = (&'a str, &'a dyn Fn(&mut Value));
    let bad: [Damage; 14] = [
        ("over the first", &|d| d["sheets"][0]["x"] = json!(199)),
        ("not whole", &|d| d["sheets"][0]["x"] = json!(250.5)),
        ("far away", &|d| d["sheets"][0]["x"] = json!(1e9)),
        ("huge place", &|d| d["sheets"][0]["y"] = json!(1e300)),
        ("no place", &|d| d["sheets"][0]["x"] = Value::Null),
        ("text", &|d| d["sheets"][0]["x"] = json!("0")),
        ("no width", &|d| d["sheets"][0]["stock"]["w"] = json!(0)),
        ("negative", &|d| d["sheets"][0]["stock"]["h"] = json!(-5)),
        ("tiny", &|d| d["sheets"][0]["stock"]["w"] = json!(1e-9)),
        ("huge", &|d| d["sheets"][0]["stock"]["w"] = json!(1e300)),
        ("no thickness", &|d| d["sheets"][0]["stock"]["t"] = json!(0)),
        ("no stock", &|d| {
            d["sheets"][0].as_object_mut().unwrap().remove("stock");
        }),
        ("not a list", &|d| d["sheets"] = json!({"0": 1})),
        ("too many", &|d| {
            let s = d["sheets"][0].clone();
            let many = (1..=200).map(|i| {
                let mut s = s.clone();
                s["x"] = json!(250 * i);
                s["id"] = json!(1000 + i);
                s
            });
            d["sheets"] = many.collect();
        }),
    ];
    for (name, f) in bad {
        assert!(with(f).is_err(), "{name}");
    }
    // an id that something else has, or none: it gets one of its own
    for id in [json!(d.loops[0].id), json!(0)] {
        let f = with(&|d| d["sheets"][0]["id"] = id.clone()).unwrap();
        let (s, l) = (f.data.sheets[0].id, f.data.loops[0].id);
        assert!(!s.is_none() && s != l, "{s:?} {l:?}");
        assert_eq!(cut(&f.data), cut(&d));
    }
}

// ---------- random edits ----------

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// One random command; whether it made a step.
fn random_edit(doc: &mut Document, r: &mut Rng) -> bool {
    let d = doc.data();
    let sheets: Vec<ObjectId> = sheets::all(d).iter().map(|s| s.id).collect();
    let id = sheets[r.below(sheets.len() as u64) as usize];
    let things: Vec<ObjectId> = (d.loops.iter().map(|l| l.id))
        .chain(d.instances.iter().map(|i| i.id))
        .collect();
    let thing = sel(&[things[r.below(things.len() as u64) as usize]]);
    let steps = doc.history().undo_len();
    match r.below(9) {
        0 | 1 => drop(cmd::add(doc, id).unwrap()),
        2 if things.len() < 60 => drop(cmd::duplicate(doc, id).unwrap()),
        3 | 4 => {
            let stock = Stock {
                w: 60.0 + r.below(3000) as f64 / 10.0,
                h: 60.0 + r.below(2000) as f64 / 10.0,
                ..d.stock.clone()
            };
            let was = cut(d);
            let v = cmd::set_stock(doc, id, stock).unwrap().value;
            // whatever is cut from another place says so
            if v.effects == sheets::Effects::default() {
                assert_eq!(cut(doc.data()), was);
            }
        }
        5 if sheets.len() > 1 => drop(cmd::remove(doc, id).unwrap()),
        6 | 7 => drop(cmd::move_to_sheet(doc, &thing, id).unwrap()),
        _ => drop(commands::translate_selection(doc, &thing, 37.5, -12.25).unwrap()),
    }
    doc.history().undo_len() != steps
}

#[test]
fn any_edits_survive_undo_and_a_file() {
    for seed in 1..=60_u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut d = blank();
        for i in 0..6 {
            let (x, y) = (r.below(500) as f64, r.below(150) as f64);
            rect(&mut d, x, y, 10.0 + i as f64, 25.0);
        }
        d.loops[0].arr = Some(1);
        d.arrays.push(GridArray {
            id: 1,
            cols: 3,
            rows: 2,
            ..GridArray::default()
        });
        let part = d.loops[1].id;
        parts::make_part(&mut d, &sel(&[part]), "Bracket").unwrap();
        let mut doc = doc(d);
        let mut states = vec![doc.data().clone()];
        for _ in 0..12 {
            if random_edit(&mut doc, &mut r) {
                states.push(doc.data().clone());
            }
        }
        let d = doc.data();
        sheets::check(&d.stock, &d.sheets).unwrap();
        let back = load_project(&wire(d)).unwrap().data;
        let jobs = |d: &ProjectData| -> Vec<_> {
            (sheets::jobs(d).into_iter())
                .map(|j| {
                    let j = j.data.into_owned();
                    (j.stock, j.clamps, j.loops, j.ops)
                })
                .collect()
        };
        assert_eq!(jobs(&back), jobs(d), "seed {seed}");
        for want in states.iter().rev().skip(1) {
            doc.undo(Scope::All).unwrap();
            assert_eq!(
                (&doc.data().loops, &doc.data().sheets),
                (&want.loops, &want.sheets)
            );
            assert_eq!(cut(doc.data()), cut(want), "seed {seed}");
        }
        for want in states.iter().skip(1) {
            doc.redo(Scope::All).unwrap();
            assert_eq!(
                (&doc.data().loops, &doc.data().sheets),
                (&want.loops, &want.sheets)
            );
            assert_eq!(
                (&doc.data().stock, &doc.data().arrays),
                (&want.stock, &want.arrays)
            );
        }
    }
}

/// Not a check: how long the programs of 1, 5 and 20 sheets take, first and again, with the app's cache size.
///   cargo test --release --test integration sheets::measure -- --ignored --nocapture
#[test]
#[ignore = "a measurement"]
fn measure() {
    let kinds = [OpKind::Pocket, OpKind::VCarve];
    for (kind, n) in kinds.into_iter().flat_map(|k| [(k, 1), (k, 5), (k, 20)]) {
        let mut d = blank();
        d.ops[0].p.kind = kind;
        if kind == OpKind::VCarve {
            d.ops[0].p.tool = d
                .tools
                .iter()
                .find(|t| t.shape == "vbit")
                .unwrap()
                .id
                .clone();
        }
        d.stock.h = 200.0;
        for k in 0..24 {
            let (x, y) = (5.0 + 32.0 * (k % 6) as f64, 5.0 + 48.0 * (k / 6) as f64);
            rect(&mut d, x, y, 20.0 + k as f64 / 4.0, 40.0);
        }
        let mut doc = doc(d);
        for _ in 1..n {
            cmd::duplicate(&mut doc, FIRST).unwrap();
        }
        // sheets with the same content share what is prepared: make each its own
        scripted::run(&mut doc, None, |d| {
            for (i, l) in d.loops.iter_mut().enumerate() {
                shapes::translate(l, (i / 24) as f64 * 0.01, 0.0);
            }
        })
        .unwrap();
        let cache = Cache::with_budget(256 << 20, 128 << 20);
        let time = || {
            let t = std::time::Instant::now();
            assert_eq!(programs(doc.data(), &cache).len(), n);
            t.elapsed().as_secs_f64() * 1000.0
        };
        let (first, again) = (time(), time());
        let t = std::time::Instant::now();
        let jobs = sheets::jobs(doc.data()).len();
        let split = t.elapsed().as_secs_f64() * 1000.0;
        println!("{kind:?}, {jobs} sheets: first {first:.0} ms, again {again:.0} ms, split {split:.1} ms");
    }
}
