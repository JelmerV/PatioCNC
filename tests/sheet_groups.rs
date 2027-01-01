//! What is done to one sheet reaches only the parts that lie on it: of groups with parts on several, as *Nest* leaves them, and with what
//! sticks out over an edge.
use std::collections::BTreeMap;

use patiocnc_core::commands::{sheets as cmd, tools::commit};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::model::{GridArray, Operation, PartInstance, Points, ProjectData, Sheet};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::Values;
use patiocnc_core::tools::nest::over::{plan, Over};
use patiocnc_core::tools::nest::{self, on_sheets::Fill, Params};
use patiocnc_core::tools::{AfterSelect, PlanEdit, StopFlag, ToolContext, ToolPlan};
use patiocnc_core::{parts, shapes, sheets};

fn op() -> OperationId {
    OperationId::from_wire(1).unwrap()
}

/// Sheets of `w` × `h` mm in a row, 50 mm apart, and one profile.
fn row<const N: usize>(w: f64, h: f64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    d.ops.clear();
    (d.stock.w, d.stock.h, d.stock.t) = (w, h, 12.0);
    let mut p = shapes::default_op_params(&d.tools[0].id);
    (p.kind, p.depth) = (OpKind::Outside, 12.0);
    d.ops.push(Operation {
        id: op(),
        name: "Cut".into(),
        p,
    });
    d.oid = 1;
    for k in 1..N {
        d.sheets.push(Sheet {
            id: ObjectId::NONE,
            x: k as f64 * (w + 50.0),
            y: 0.0,
            stock: d.stock.clone(),
            clamps: None,
        });
    }
    ids::normalize(&mut d);
    d
}

/// A part of `w` × `h` mm at (x, y).
fn part(d: &mut ProjectData, x: f64, y: f64, w: f64, h: f64) -> ObjectId {
    d.loops
        .push(shapes::new_rect([x, y], [x + w, y + h], 0.0, Some(op())));
    ids::normalize(d);
    d.loops.last().unwrap().id
}

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

/// The boxes of what each sheet cuts, from its own corner, in µm.
fn cut(d: &ProjectData) -> BTreeMap<ObjectId, Vec<[i64; 4]>> {
    let um = |v: f64| (v * 1000.0).round() as i64;
    let of = |j: &sheets::Job| {
        let mut v: Vec<_> = (j.data.loops.iter())
            .map(|l| shapes::bbox(l).unwrap().map(um))
            .collect();
        v.sort_unstable();
        (j.id, v)
    };
    sheets::jobs(d).iter().map(of).collect()
}

/// Every sheet, duplicated and resized in turn: the others stay as they are, and the copy has what its original has.
fn each_sheet_alone(d: &ProjectData) {
    let before = cut(d);
    for (id, own) in &before {
        let mut doc = doc(d.clone());
        let made = cmd::duplicate(&mut doc, *id).unwrap().value;
        let mut now = cut(doc.data());
        assert_eq!(now.remove(&made.id).as_ref(), Some(own), "the copy");
        assert_eq!(now, before, "the other sheets");
        assert_eq!(doc.selection(), &made.copies);
        doc.undo(Scope::All).unwrap();
        assert_eq!(cut(doc.data()), before);

        for (dw, dh) in [(100.0, 0.0), (0.0, 80.0)] {
            let mut stock = sheets::or_first(d, *id).stock.clone();
            (stock.w, stock.h) = (stock.w + dw, stock.h + dh);
            let made = cmd::set_stock(&mut doc, *id, stock).unwrap().value;
            assert_eq!(cut(doc.data()), before, "a larger sheet");
            assert_eq!(made.effects, sheets::Effects::default());
            doc.undo(Scope::All).unwrap();
        }
    }
}

#[test]
fn a_sheet_is_copied_and_resized_with_its_part_of_a_group() {
    let mut d = row::<3>(200.0, 150.0);
    part(&mut d, 20.0, 20.0, 50.0, 50.0);
    let two = [
        part(&mut d, 370.0, 20.0, 60.0, 60.0),
        part(&mut d, 520.0, 20.0, 140.0, 100.0),
    ];
    let id = parts::make_part(&mut d, &two.into(), "Box").unwrap();
    each_sheet_alone(&d);

    // the copy is a group of its own, with the one part
    let third = d.sheets[1].id;
    let mut doc = doc(d);
    let made = cmd::duplicate(&mut doc, third).unwrap().value;
    let d = doc.data();
    let copy = parts::instance(d, *made.copies.first().unwrap()).unwrap();
    let old = parts::instance(d, id).unwrap();
    assert_ne!(copy.part, old.part);
    let held = |i: &PartInstance| parts::part_of(d, i).unwrap().loops.len();
    assert_eq!((held(copy), held(old)), (1, 2));
}

/// Groups in the group, one of them there twice, each time on another sheet.
#[test]
fn groups_inside_a_divided_group_are_copied_too() {
    let mut d = row::<2>(300.0, 200.0);
    let inner = part(&mut d, 20.0, 20.0, 40.0, 30.0);
    let inner = parts::make_part(&mut d, &[inner].into(), "Foot").unwrap();
    let there = parts::duplicate_instance(&mut d, inner, 400.0, 60.0).unwrap();
    let own = [
        part(&mut d, 100.0, 20.0, 50.0, 50.0),
        part(&mut d, 500.0, 20.0, 50.0, 80.0),
    ];
    let all: Selection = own.into_iter().chain([inner, there]).collect();
    let mut doc = doc(d);
    patiocnc_core::commands::groups::group(&mut doc, &all).unwrap();
    let d = doc.data().clone();
    assert_eq!(d.instances.len(), 1, "one group with two in it");
    let before = cut(&d);
    assert_eq!(before.values().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
    for (id, own) in &before {
        cmd::duplicate(&mut doc, *id).unwrap();
        let mut now = cut(doc.data());
        now.retain(|k, _| !before.contains_key(k));
        assert_eq!(now.into_values().collect::<Vec<_>>(), vec![own.clone()]);
        doc.undo(Scope::All).unwrap();
    }
}

/// A live array of a group that lies over an edge between sheets: its copies stay with it, and the parts on the sheet are copied.
#[test]
fn a_divided_group_in_an_array_leaves_the_array_alone() {
    let mut d = row::<2>(300.0, 200.0);
    let two = [
        part(&mut d, 20.0, 20.0, 40.0, 30.0),
        part(&mut d, 370.0, 20.0, 40.0, 30.0),
    ];
    let id = parts::make_part(&mut d, &two.into(), "Pair").unwrap();
    d.arrays.push(GridArray {
        id: 1,
        cols: 1,
        rows: 2,
        ..GridArray::default()
    });
    for i in d.instances.iter_mut().filter(|i| i.id == id) {
        i.arr = Some(1);
    }
    let before = cut(&d);
    let mut doc = doc(d);
    let made = cmd::duplicate(&mut doc, ObjectId::NONE).unwrap().value;
    assert_eq!((made.left_out, made.copies.len()), (1, 1));
    let mut now = cut(doc.data());
    assert_eq!(now.remove(&made.id).unwrap().len(), 1);
    assert_eq!(now, before);
}

/// Boxes of six panels, nested over as many sheets as they need.
#[test]
fn sheets_of_nested_groups_are_copied_and_resized_alone() {
    let mut d = row::<1>(600.0, 400.0);
    for (g, (w, h, t)) in [(260.0, 180.0, 120.0), (170.0, 210.0, 90.0)]
        .into_iter()
        .enumerate()
    {
        let sizes = [(w, h), (w, h), (w, t), (w, t), (t, h), (t, h)];
        let own: Selection = (sizes.into_iter().enumerate())
            .map(|(k, (a, b))| {
                let at = (k as f64 * 320.0, 1000.0 + 300.0 * g as f64);
                part(&mut d, at.0, at.1, a, b)
            })
            .collect();
        parts::make_part(&mut d, &own, "Box").unwrap();
    }
    let mut doc = doc(d);
    let sel: Selection = doc.data().instances.iter().map(|i| i.id).collect();
    let over = Over {
        sheets: vec![ObjectId::NONE],
        add: true,
        ..Over::default()
    };
    let params = Params {
        gap: 5.0,
        margin: 5.0,
        outlines: true,
        holes: true,
        angles: vec![0.0, 90.0],
        clear: true,
        fill: Fill::More,
        keep_groups: false,
    };
    let made = plan(doc.data(), &sel, &params, &over, &StopFlag::default()).unwrap();
    let step = ToolPlan {
        key: ToolContext::of(&doc).key(nest::ID, &Values::defaults(nest::DESCRIPTOR.fields)),
        label: "Nest",
        edits: vec![PlanEdit::Nest(Box::new(made))],
        notes: vec![],
        select: AfterSelect::Keep,
        to_polyline: vec![],
        kept_native: vec![],
        lifted: None,
    };
    commit(&mut doc, &step).unwrap();
    let d = doc.data();
    assert_eq!((d.instances.len(), d.loops.len()), (2, 0));
    assert!(!d.sheets.is_empty());
    each_sheet_alone(d);
}

/// A hole in the part of a plate that sticks out over an edge lies on no sheet itself. It stays with its plate: in the copy of the
/// sheet, and on a sheet that grows until the plate fits.
#[test]
fn a_hole_beyond_the_edge_stays_with_its_plate() {
    // how the plate and its hole are drawn: loose, a group, a group with a linked copy elsewhere
    for how in 0..3 {
        for top in [false, true] {
            let mut d = row::<2>(300.0, 300.0);
            if top {
                (d.sheets[0].x, d.sheets[0].y) = (0.0, 350.0);
            }
            let mut add = |x: f64, w: f64| {
                if top {
                    part(&mut d, 50.0 + x / 100.0, x, w, w)
                } else {
                    part(&mut d, x, 50.0 + x / 100.0, w, w)
                }
            };
            let both = Selection::from([add(220.0, 120.0), add(310.0, 20.0)]);
            if how > 0 {
                let g = parts::make_part(&mut d, &both, "Plate").unwrap();
                if how == 2 {
                    parts::duplicate_instance(&mut d, g, 0.0, 2000.0);
                }
            }
            let drawn = cut(&d)[&ObjectId::NONE].clone();
            assert_eq!(drawn.len(), 1, "the hole is beside the sheet");

            let mut e = doc(d.clone());
            let grown = cmd::set_stock(&mut e, ObjectId::NONE, {
                let mut s = d.stock.clone();
                (s.w, s.h) = (400.0, 400.0);
                s
            });
            assert!(grown.unwrap().value.effects.shifted.is_empty());
            let at = |d: &ProjectData| -> Vec<[f64; 4]> {
                let x = patiocnc_core::expand::for_cutting(d);
                (x.data.loops.iter().filter_map(shapes::bbox)).collect()
            };
            assert_eq!(at(e.data())[..2], at(&d)[..2], "nothing moves: {how} {top}");
            assert_eq!(cut(e.data())[&ObjectId::NONE].len(), 2);

            let mut e = doc(d.clone());
            let made = cmd::duplicate(&mut e, ObjectId::NONE).unwrap();
            assert_eq!(made.value.left_out, 0);
            let last = e.data().sheets.last().unwrap().clone();
            let copied = at(e.data());
            let offset =
                |b: &[f64; 4]| [b[0] + last.x, b[1] + last.y, b[2] + last.x, b[3] + last.y];
            for b in at(&d).iter().take(2) {
                assert!(
                    copied.contains(&offset(b)),
                    "{how} {top}: {b:?} in {copied:?}"
                );
            }
        }
    }
}

/// Shapes without an operation go with their sheet too, so that a group that is nested first and given its operations after is no
/// exception.
#[test]
fn shapes_without_an_operation_go_with_their_sheet() {
    let mut d = row::<2>(300.0, 300.0);
    let ids = [
        part(&mut d, 20.0, 20.0, 100.0, 100.0),
        part(&mut d, 370.0, 20.0, 230.0, 100.0),
    ];
    parts::make_part(&mut d, &Selection::from(ids), "Set").unwrap();
    let with = |d: &ProjectData, o: Option<OperationId>| {
        let mut d = d.clone();
        let nested = d.parts.iter_mut().flat_map(|p| &mut p.loops);
        for l in d.loops.iter_mut().chain(nested) {
            l.ops = o.into_iter().collect();
        }
        d
    };
    let before = cut(&d);
    let bare = with(&d, None);
    let mut e = doc(bare.clone());
    let mut s = d.stock.clone();
    s.w = 400.0;
    cmd::set_stock(&mut e, ObjectId::NONE, s).unwrap();
    assert_eq!(cut(&with(e.data(), Some(op()))), before);
    for id in sheets::all(&d).iter().map(|s| s.id) {
        let mut e = doc(bare.clone());
        let new = cmd::duplicate(&mut e, id).unwrap().value.id;
        let after = cut(&with(e.data(), Some(op())));
        assert_eq!(after[&new], before[&id]);
        assert!(before.iter().all(|(k, v)| after[k] == *v));
    }
}

/// A sheet keeps its size when a group that cannot be moved part by part would be cut differently, and the inspector says why. One that
/// gets longer says what beside the sheets it takes in.
#[test]
fn a_sheet_that_would_disturb_another_keeps_its_size() {
    use patiocnc_core::commands::panel::{Intent, Note};
    let mut d = row::<3>(200.0, 200.0);
    let ids = [
        part(&mut d, 10.0, 10.0, 50.0, 50.0),
        part(&mut d, 510.0, 10.0, 50.0, 50.0),
    ];
    let g = parts::make_part(&mut d, &Selection::from(ids), "Set").unwrap();
    let mut s = d.stock.clone();
    s.w = 240.0;
    let intent = Intent::Stock(s);
    let takes = |d: &mut ProjectData| match intent.apply_to(d) {
        Some(Note::Reboard(done)) => (
            sheets::taken_in(d, done.effects.started.len(), false),
            done.note,
        ),
        other => panic!("{other:?}"),
    };
    assert_eq!(takes(&mut d.clone()), (None, None));
    let mut linked = d.clone();
    parts::duplicate_instance(&mut linked, g, 0.0, 1000.0);
    let before = linked.clone();
    let note = intent.apply_to(&mut linked);
    let why = sheets::SheetError::Disturbs.text();
    assert!(matches!(note, Some(Note::Sheet(m)) if m == why));
    assert_eq!(linked, before);

    part(&mut d, 190.0, 80.0, 30.0, 30.0);
    part(&mut d, 205.0, 90.0, 10.0, 10.0);
    let said = "1 object that lay beside the sheets is now cut from this sheet.";
    assert_eq!(takes(&mut d), (Some(said.into()), None));
}

/// The parts a removed sheet leaves in the drawing never come to be cut from another sheet that makes room.
#[test]
fn parked_parts_of_a_group_go_with_no_sheet() {
    let mut d = row::<3>(300.0, 300.0);
    let ids = [
        part(&mut d, 20.0, 20.0, 100.0, 100.0),
        part(&mut d, 770.0, 150.0, 100.0, 100.0),
    ];
    part(&mut d, 370.0, 20.0, 260.0, 260.0);
    parts::make_part(&mut d, &Selection::from(ids), "Set").unwrap();
    let third = d.sheets[1].id;
    let mut e = doc(d);
    cmd::remove(&mut e, third).unwrap();
    let before = cut(e.data());
    let mut s = e.data().stock.clone();
    s.w = 500.0;
    cmd::set_stock(&mut e, ObjectId::NONE, s).unwrap();
    assert_eq!(cut(e.data()), before);
}

/// A frame round everything, or a line through it, says nothing about what lies beside the sheets.
#[test]
fn a_frame_round_everything_holds_nothing() {
    for line in [false, true] {
        let mut d = row::<2>(300.0, 300.0);
        part(&mut d, 370.0, 20.0, 260.0, 260.0);
        part(&mut d, 900.0, 20.0, 100.0, 100.0);
        part(&mut d, -200.0, 20.0, 100.0, 100.0);
        let mut frame = shapes::new_rect([-300.0, -300.0], [1000.0, 600.0], 0.0, None);
        if line {
            frame.pts = Points::new(vec![-300_000, 50_000, 1_000_000, 50_000]);
            frame.c = 0;
        }
        d.loops.push(frame);
        ids::normalize(&mut d);
        // the frame itself is on the sheet that covers most of it, and not cut
        let cut = |d: &ProjectData| {
            let mut d = d.clone();
            d.loops.retain(|l| !l.ops.is_empty());
            cut(&d)
        };
        let before = cut(&d);
        for id in sheets::all(&d).iter().map(|s| s.id) {
            let mut e = doc(d.clone());
            let new = cmd::duplicate(&mut e, id).unwrap().value.id;
            let mut now = cut(e.data());
            assert_eq!(now.remove(&new).unwrap(), before[&id]);
            assert_eq!(now, before);
            let mut e = doc(d.clone());
            let mut s = d.stock.clone();
            s.w = 450.0;
            cmd::set_stock(&mut e, id, s).unwrap();
            assert_eq!(cut(e.data()), before);
        }
    }
}

/// What lies beside the sheets stays as it is drawn, a plate with its holes, wherever it is.
#[test]
fn parked_plates_keep_their_holes() {
    for group in [false, true] {
        let mut d = row::<2>(300.0, 300.0);
        let ids = [
            part(&mut d, 250.0, 400.0, 150.0, 100.0),
            part(&mut d, 260.0, 420.0, 20.0, 20.0),
            part(&mut d, 370.0, 420.0, 20.0, 20.0),
        ];
        if group {
            parts::make_part(&mut d, &Selection::from(ids), "Plate").unwrap();
        }
        let boxes = |d: &ProjectData| -> Vec<[f64; 4]> {
            let x = patiocnc_core::expand::for_cutting(d);
            (x.data.loops.iter().filter_map(shapes::bbox)).collect()
        };
        let was = boxes(&d);
        let mut e = doc(d.clone());
        let mut s = d.stock.clone();
        s.w = 400.0;
        cmd::set_stock(&mut e, ObjectId::NONE, s).unwrap();
        assert_eq!(boxes(e.data()), was);
    }
}
