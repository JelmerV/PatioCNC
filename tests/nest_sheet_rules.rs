//! What goes together, where it may go and what is said about it when nesting over sheets ([plan](../docs/plans/sheets.md)): a small
//! drawing for each rule. The rules of distance are tested on random drawings in `nest_sheets`.
use crate::nest_sheets::{
    add, all, bbox, board, document, everything, form, nested, params, placed, poly, project, rect,
    sheet_of, Rng, FIRST,
};
use crate::sheet_tools::plan as tool_plan;
use patiocnc_core::commands::groups;
use patiocnc_core::commands::tools::commit;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{GridArray, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use patiocnc_core::sheets::PlugPlace;
use patiocnc_core::tools::nest::over::{plan, Over, BESIDE, STAYS};
use patiocnc_core::tools::nest::{BORDER, LEFT_OUT, NEST, NONE_FITS, SHARED, TOO_LARGE};
use patiocnc_core::tools::{StopFlag, ToolNote};

/// A project of one large sheet with a Pocket (3), 5 mm deep, besides the two profiles.
fn with_pocket() -> ProjectData {
    let mut d = project(&[board(400.0, 300.0, 18.0)], 18.0);
    let mut pocket = d.ops[1].clone();
    pocket.id = OperationId::from_wire(3).unwrap();
    (pocket.p.kind, pocket.p.depth, pocket.p.tabs) = (OpKind::Pocket, 5.0, false);
    d.ops.push(pocket);
    d.oid = 3;
    d
}

/// Where the shapes lie from the lower left corner of the first, when nothing turns.
fn from_first(d: &ProjectData) -> Vec<[f64; 2]> {
    let at: Vec<[f64; 4]> = placed(d).values().map(|p| bbox(p)).collect();
    let first = at[0];
    at.iter()
        .map(|b| [b[0] - first[0], b[1] - first[1]].map(|v| (v * 100.0).round() / 100.0))
        .collect()
}

/// Nests everything with both tools without turning; how many parts the one over sheets found.
fn both_keep_together(d: &ProjectData) -> usize {
    let mut p = params();
    p.angles = vec![0.0];
    let (made, doc) = nested(d, &everything(d), &p, &all(d));
    assert_eq!(from_first(doc.data()), from_first(d));
    let mut doc = document(d.clone());
    doc.set_selection(everything(d));
    let still = [(
        patiocnc_core::tools::nest::STEP,
        patiocnc_core::settings::FieldValue::Choice(patiocnc_core::tools::nest::STEP_NONE),
    )];
    let one = tool_plan(&doc, &NEST, &still, FIRST);
    commit(&mut doc, &one).unwrap();
    assert_ne!(placed(doc.data()), placed(d), "they moved");
    assert_eq!(from_first(doc.data()), from_first(d));
    made.parts
}

/// A rabbet is drawn over the edge of its plate. It stays with the plate, loose and in a group, and so does a second shape along the
/// plate's own edge and whatever is worked in a hole that is cut out.
#[test]
fn what_is_worked_into_a_part_goes_with_it_over_its_edge_too() {
    let mut d = with_pocket();
    let at = [1000.0, 1000.0];
    add(&mut d, rect(at[0], at[1], 200.0, 100.0), 2);
    add(&mut d, rect(at[0] - 10.0, at[1] - 10.0, 20.0, 120.0), 3);
    add(&mut d, rect(at[0], at[1], 200.0, 100.0), 3);
    add(&mut d, rect(at[0] + 80.0, at[1] + 40.0, 20.0, 20.0), 1);
    add(&mut d, rect(at[0] + 88.0, at[1] + 48.0, 4.0, 4.0), 3);
    // a second pocket that meets only the first one
    add(&mut d, rect(at[0] - 15.0, at[1] + 20.0, 8.0, 8.0), 3);
    // the drawing order does not matter
    let mut other_way = d.clone();
    other_way.loops[1..].reverse();
    for d in [d, other_way] {
        assert_eq!(both_keep_together(&d), 1);
        let mut doc = document(d.clone());
        groups::group(&mut doc, &everything(&d)).unwrap();
        assert_eq!(both_keep_together(doc.data()), 1);
    }
}

/// A group of holes only has no edge of a part in it, so it stays as it was drawn.
#[test]
fn a_group_of_holes_stays_whole() {
    let mut d = with_pocket();
    for k in 0..4 {
        add(
            &mut d,
            rect(1000.0 + 30.0 * f64::from(k), 900.0, 10.0, 10.0),
            3,
        );
    }
    let mut doc = document(d.clone());
    groups::group(&mut doc, &everything(&d)).unwrap();
    assert_eq!(both_keep_together(doc.data()), 1);
}

/// A border that nothing cuts, drawn around parts that are, does not hold them together. Lines go with the part and not with the border.
#[test]
fn a_border_around_the_parts_leaves_them_to_be_nested() {
    let mut d = with_pocket();
    let border = add(&mut d, rect(1000.0, 1000.0, 400.0, 300.0), 0);
    for k in 0..4 {
        let at = [1010.0 + 95.0 * f64::from(k), 1050.0];
        add(&mut d, rect(at[0], at[1], 80.0, 60.0), 2);
        add(&mut d, poly(at, &[[10.0, 10.0], [90.0, 20.0]], false), 0);
        add(&mut d, rect(at[0] + 20.0, at[1] - 5.0, 10.0, 20.0), 3);
    }
    for grouped in [false, true] {
        let mut doc = document(d.clone());
        if grouped {
            groups::group(&mut doc, &everything(&d)).unwrap();
        }
        let d = doc.data().clone();
        let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
        assert_eq!((made.parts, made.sheets, made.left_out), (4, 1, 1));
        assert_eq!(placed(doc.data())[&border], placed(&d)[&border]);
        for (id, ps) in placed(doc.data()) {
            assert!(id == border || sheet_of(&d, &ps) == Some(0), "{id:?}");
        }
    }
    let mut doc = document(d.clone());
    doc.set_selection(everything(&d));
    let one = tool_plan(&doc, &NEST, &[], FIRST);
    assert_eq!(one.note_ids(), [LEFT_OUT, TOO_LARGE]);
}

/// Without operations nothing tells a border from a plate with holes: it all moves as one, and when that does not fit it is said why.
#[test]
fn a_border_around_shapes_without_operations_is_pointed_out() {
    let mut d = with_pocket();
    add(&mut d, rect(1000.0, 1000.0, 400.0, 300.0), 0);
    add(&mut d, rect(1010.0, 1010.0, 80.0, 60.0), 0);
    let sel = everything(&d);
    let (one_hole, _) = nested(&d, &sel, &params(), &all(&d));
    assert!(!one_hole.notes.iter().any(|n| n.id == BORDER));
    add(&mut d, rect(1110.0, 1010.0, 80.0, 60.0), 0);
    let mut doc = document(d.clone());
    doc.set_selection(everything(&d));
    let one = tool_plan(&doc, &NEST, &[], FIRST);
    assert_eq!(one.note_ids(), [NONE_FITS, BORDER, TOO_LARGE]);
    let (over, _) = nested(&d, &everything(&d), &params(), &all(&d));
    let ids: Vec<_> = over.notes.iter().map(|n| n.id).collect();
    assert_eq!(ids, [BORDER, NONE_FITS, TOO_LARGE]);
}

/// From the second sheet on a shape beside the sheets is not cut. The step that adds that sheet says so, and which.
#[test]
fn a_second_sheet_says_what_is_no_longer_cut() {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    let parts: Selection = (0..3)
        .map(|k| add(&mut d, rect(300.0 * f64::from(k), 1000.0, 250.0, 150.0), 2))
        .collect();
    let beside = [0.0, 100.0].map(|x| add(&mut d, rect(x, 2000.0, 50.0, 50.0), 2));
    let too_large = add(&mut d, rect(0.0, 3000.0, 900.0, 900.0), 2);
    let mut sel = parts.clone();
    sel.insert(too_large);
    let (made, doc) = nested(&d, &sel, &params(), &all(&d));
    assert_eq!((made.added(), made.left_out), (2, 1));
    let want: Selection = beside.into_iter().chain([too_large]).collect();
    assert_eq!(made.effects.stopped, want);
    assert_eq!(made.effects.shifted, parts);
    let note = made.notes.iter().find(|n| n.id == BESIDE).unwrap();
    assert!(note.text.starts_with("3 shapes"), "{}", note.text);
    // the same again on what has several sheets by now: nothing new is lost
    let now = doc.data();
    let made = plan(now, &sel, &params(), &all(now), &StopFlag::default()).unwrap();
    assert_eq!(made.effects.stopped, Selection::new());
    // and on one sheet nothing is
    let one = Selection::from([*parts.iter().next().unwrap()]);
    let (made, _) = nested(&d, &one, &params(), &all(&d));
    assert_eq!((made.added(), made.effects.stopped.len()), (0, 0));
    assert!(made.notes.is_empty());
}

/// The copies of a live array go where their shape goes. With a locked sheet that could be onto it or off it, so they stay.
#[test]
fn a_live_array_leaves_a_locked_sheet_alone() {
    let boards = [board(400.0, 300.0, 18.0), board(400.0, 300.0, 18.0)];
    for x in [200.0, 700.0] {
        let mut d = project(&boards, 18.0);
        let shape = add(&mut d, rect(x, 100.0, 50.0, 50.0), 2);
        let other = add(&mut d, rect(100.0, 100.0, 50.0, 50.0), 2);
        d.arrays.push(GridArray {
            id: 1,
            cols: 2,
            rows: 1,
            sx: 450.0,
            sy: 0.0,
            ..GridArray::default()
        });
        d.loops[0].arr = Some(1);
        let over = Over {
            locked: vec![d.sheets[0].id],
            ..all(&d)
        };
        let (made, doc) = nested(&d, &everything(&d), &params(), &over);
        assert!(made.notes.iter().any(|n| n.id == STAYS));
        assert_eq!(made.parts, 1);
        let (was, now) = (placed(&d), placed(doc.data()));
        assert_eq!(was[&shape], now[&shape]);
        assert_ne!(was[&other], now[&other]);
    }
}

/// A part keeps to sheets of its own thickness, material and cut, also when another sheet has all the room.
#[test]
fn a_part_keeps_to_its_material() {
    let own = board(300.0, 200.0, 18.0);
    let (mut birch, mut sent) = (own.clone(), own.clone());
    birch.mat = "birch-ply".into();
    sent.cut = "acrylic".into();
    for other in [birch, sent, board(300.0, 200.0, 12.0)] {
        assert_ne!(other, own);
        let mut d = project(&[own.clone(), other.clone()], 18.0);
        // two that need a sheet each, one on each sheet and one more on the second
        add(&mut d, rect(10.0, 10.0, 200.0, 150.0), 2);
        add(&mut d, rect(410.0, 10.0, 200.0, 150.0), 2);
        add(&mut d, rect(420.0, 20.0, 200.0, 150.0), 2);
        let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
        assert_eq!((made.parts, made.added()), (3, 1));
        let d = doc.data();
        let on = |id: u64| sheet_of(d, &placed(d)[&ObjectId::from_wire(id)]).unwrap();
        let mut second = [on(2), on(3)];
        second.sort_unstable();
        assert_eq!((on(1), second), (0, [1, 2]));
        let added = &d.sheets[1].stock;
        assert_eq!(
            (&added.mat, &added.cut, added.t),
            (&other.mat, &other.cut, other.t)
        );
    }
}

/// What lies on no sheet takes the board of the sheet that is open.
#[test]
fn a_part_on_no_sheet_goes_on_the_board_that_is_open() {
    let mut d = project(&[board(300.0, 200.0, 18.0), board(300.0, 200.0, 6.0)], 18.0);
    add(&mut d, rect(0.0, 1000.0, 100.0, 100.0), 2);
    for (active, want) in [(FIRST, 0), (d.sheets[0].id, 1)] {
        let over = Over { active, ..all(&d) };
        let (_, doc) = nested(&d, &everything(&d), &params(), &over);
        let now = placed(doc.data());
        assert_eq!(sheet_of(&d, now.values().next().unwrap()), Some(want));
    }
}

/// An inlay's plug that was put on a sheet has its place there.
#[test]
fn a_plug_on_a_sheet_stays() {
    let mut d = project(&[board(400.0, 300.0, 18.0)], 18.0);
    let pocket = add(&mut d, rect(100.0, 100.0, 60.0, 40.0), 0);
    assert!(shapes::add_operation(&mut d, &[pocket].into(), OpKind::Inlay).is_none());
    let [.., cut, plug] = &d.ops[..] else {
        panic!("a pocket and a plug");
    };
    let (cut, plug) = (cut.id, plug.id);
    shapes::put_plug_on_sheet(&mut d, cut, plug, &PlugPlace::OwnBoard).unwrap();
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert!(made.notes.iter().any(|n| n.id == STAYS));
    let (was, now) = (placed(&d), placed(doc.data()));
    assert_ne!(was[&pocket], now[&pocket]);
    let plugs: Vec<_> = d.loops.iter().filter(|l| l.uses_operation(plug)).collect();
    assert!(!plugs.is_empty());
    assert!(plugs.iter().all(|l| was[&l.id] == now[&l.id]));
}

/// What is worked over the edge of a part goes with it from the hole that nesting put it in too, so nesting can be done again.
#[test]
fn a_part_in_a_hole_keeps_what_is_worked_over_its_edge() {
    for border in [false, true] {
        let mut d = with_pocket();
        if border {
            add(&mut d, rect(900.0, 900.0, 500.0, 400.0), 0);
        }
        let frame = add(&mut d, rect(1000.0, 1000.0, 300.0, 200.0), 2);
        let hole = add(&mut d, rect(1030.0, 1030.0, 240.0, 140.0), 2);
        let part = add(&mut d, rect(1100.0, 1050.0, 100.0, 80.0), 2);
        let rabbet = add(&mut d, rect(1090.0, 1070.0, 20.0, 30.0), 3);
        let line = add(
            &mut d,
            poly([1150.0, 1040.0], &[[0.0, 0.0], [0.0, 30.0]], false),
            0,
        );
        // and what is worked in the frame stays with the frame
        let slot = add(&mut d, rect(990.0, 1100.0, 30.0, 10.0), 3);
        let sel: Selection = [frame, hole, part, rabbet, line, slot].into();
        let mut p = params();
        p.angles = vec![0.0];
        let mut now = d;
        for _ in 0..3 {
            let (made, doc) = nested(&now, &sel, &p, &all(&now));
            assert_eq!((made.parts, made.notes.len()), (2, 0), "{:?}", made.notes);
            let (a, b) = (placed(&now), placed(doc.data()));
            let by = |id| {
                let (a, b) = (bbox(&a[&id]), bbox(&b[&id]));
                [b[0] - a[0], b[1] - a[1]].map(|v| (v * 100.0).round())
            };
            assert_eq!((by(rabbet), by(line)), (by(part), by(part)));
            assert_eq!((by(hole), by(slot)), (by(frame), by(frame)));
            now = doc.data().clone();
            // drawn elsewhere by hand, for another go
            let moved = [frame, hole, slot];
            for l in now.loops.iter_mut().filter(|l| moved.contains(&l.id)) {
                shapes::translate(l, 3.0, 2.0);
            }
        }
    }
}

/// A pocket or an engraved border around several parts is not of one of them. Around one part it is.
#[test]
fn a_pocket_over_several_parts_holds_none_and_that_is_said() {
    let plates = |n: usize| {
        let mut d = with_pocket();
        let pocket = add(&mut d, rect(990.0, 990.0, 410.0, 310.0), 3);
        for k in 0..n {
            let x = 1000.0 + 95.0 * k as f64;
            add(&mut d, rect(x, 1050.0, 80.0, 60.0), 2);
            add(&mut d, rect(x + 70.0, 1060.0, 20.0, 10.0), 3);
            add(&mut d, rect(x + 20.0, 1080.0, 10.0, 10.0), 1);
        }
        (d, pocket)
    };
    let (d, pocket) = plates(4);
    let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
    assert_eq!((made.parts, made.left_out), (4, 1));
    assert_eq!(placed(doc.data())[&pocket], placed(&d)[&pocket]);
    assert!(made.notes.iter().any(|n| n.id == SHARED));
    let mut doc = document(d.clone());
    doc.set_selection(everything(&d));
    assert_eq!(
        tool_plan(&doc, &NEST, &[], FIRST).note_ids(),
        [SHARED, LEFT_OUT, TOO_LARGE]
    );
    let (one, _) = plates(1);
    let (made, _) = nested(&one, &everything(&one), &params(), &all(&one));
    assert!(!made.notes.iter().any(|n| n.id == SHARED));
    assert_eq!((made.parts, made.left_out), (0, 1));
}

/// A groove across two plates can go with one only, so that is said. One across a plate and the hole in it is of that plate, and a line
/// that nothing cuts is worked into none.
#[test]
fn a_groove_across_two_parts_is_pointed_out() {
    for (line, op) in [(false, 3), (true, 3), (true, 0)] {
        for two in [false, true] {
            let mut d = with_pocket();
            add(&mut d, rect(1000.0, 1000.0, 100.0, 80.0), 2);
            add(&mut d, rect(1040.0, 1030.0, 20.0, 20.0), 2);
            if two {
                add(&mut d, rect(1110.0, 1000.0, 100.0, 80.0), 2);
            }
            let groove = match line {
                true => poly([990.0, 1040.0], &[[0.0, 0.0], [230.0, 0.0]], false),
                false => rect(990.0, 1035.0, 230.0, 10.0),
            };
            if line {
                d.ops[2].p.kind = OpKind::Online;
            }
            add(&mut d, groove, op);
            let (made, _) = nested(&d, &everything(&d), &params(), &all(&d));
            assert_eq!(made.parts, 1 + usize::from(two));
            let said = |notes: &[ToolNote]| notes.iter().any(|n| n.id == SHARED);
            assert_eq!(said(&made.notes), two && op != 0);
            if two {
                // the way out that the note gives
                let mut doc = document(d.clone());
                groups::group(&mut doc, &everything(&d)).unwrap();
                let over = Over {
                    keep_groups: true,
                    ..all(&d)
                };
                let (made, _) = nested(doc.data(), &everything(doc.data()), &params(), &over);
                assert_eq!((made.parts, said(&made.notes)), (1, false));
            }
        }
    }
}

/// Plates drawn edge to edge: a line or a dado up to the common edge is of the plate it lies in, and not of its neighbour.
#[test]
fn a_line_up_to_a_common_edge_stays_in_its_plate() {
    for (op, line) in [(3, true), (0, true), (3, false)] {
        for at in 0..3 {
            for turned in [0.0, 30.0] {
                let mut d = with_pocket();
                d.ops[2].p.kind = if line { OpKind::Online } else { OpKind::Pocket };
                let plates = [0.0, 100.0, 200.0]
                    .map(|x| add(&mut d, rect(1000.0 + x, 1000.0, 100.0, 80.0), 2));
                let own = 1000.0 + 100.0 * at as f64;
                let mark = match line {
                    true => poly([own, 1040.0], &[[0.0, 0.0], [100.0, 0.0]], false),
                    false => rect(own, 1035.0, 100.0, 10.0),
                };
                let mark = add(&mut d, mark, op);
                for l in &mut d.loops {
                    shapes::rotate_about(l, 1100.0, 1040.0, turned);
                }
                let (made, doc) = nested(&d, &everything(&d), &params(), &all(&d));
                assert_eq!((made.parts, made.notes.len()), (3, 0), "{:?}", made.notes);
                let mut one = document(d.clone());
                one.set_selection(everything(&d));
                let planned = tool_plan(&one, &NEST, &[], FIRST);
                assert!(!planned.note_ids().contains(&SHARED));
                commit(&mut one, &planned).unwrap();
                for doc in [doc, one] {
                    let (was, now) = (placed(&d), placed(doc.data()));
                    let (a, b) = (was[&plates[at]][0], now[&plates[at]][0]);
                    for (x, y) in form(&was[&mark], a).iter().zip(form(&now[&mark], b)) {
                        assert!((x - y).abs() < 0.005, "plate {at}: by {}", x - y);
                    }
                }
            }
        }
    }
}

/// A frame whose edge is worked too, as with a chamfer, has parts put in its hole. They are no part of that, so nothing is said the next
/// time, but for a pocket that takes away all that is in it.
#[test]
fn what_goes_round_a_hole_is_not_worked_into_the_parts_in_it() {
    for kind in [OpKind::Online, OpKind::Pocket] {
        let mut d = with_pocket();
        d.ops[2].p.kind = kind;
        add(&mut d, rect(1000.0, 1000.0, 300.0, 200.0), 2);
        add(&mut d, rect(1030.0, 1030.0, 240.0, 140.0), 2);
        add(&mut d, rect(1000.0, 1000.0, 300.0, 200.0), 3);
        for x in [1050.0, 1150.0] {
            add(&mut d, rect(x, 1050.0, 70.0, 60.0), 2);
        }
        let (made, _) = nested(&d, &everything(&d), &params(), &all(&d));
        assert_eq!(made.parts, 3);
        let said = made.notes.iter().any(|n| n.id == SHARED);
        assert_eq!(said, kind == OpKind::Pocket);
    }
}

/// Of a text or a group of pockets over the edge of a part some shapes may lie in it and the others beside it, with none on the edge.
#[test]
fn a_group_of_details_over_an_edge_goes_with_the_part() {
    let mut d = with_pocket();
    let plate = add(&mut d, rect(1000.0, 1000.0, 200.0, 100.0), 2);
    let marks: Selection = [1150.0, 1180.0, 1205.0, 1225.0]
        .into_iter()
        .map(|x| add(&mut d, rect(x, 1040.0, 10.0, 10.0), 3))
        .collect();
    let mut doc = document(d);
    groups::group(&mut doc, &marks).unwrap();
    assert!(doc.data().loops.iter().any(|l| l.id == plate));
    assert_eq!(both_keep_together(doc.data()), 1);
}

/// Frames with a hole and parts with a rabbet, an engraved line and a hole, over their edges or in them, in any order: nested again and
/// again by both tools each part keeps what it has.
#[test]
fn nested_again_every_part_keeps_what_is_worked_into_it() {
    let mut in_holes = 0;
    for seed in 0..12 {
        let r = &mut Rng(seed);
        let mut d = with_pocket();
        d.stock = board(700.0, 500.0, 18.0);
        let mut parts: Vec<Vec<ObjectId>> = vec![];
        let mut holes = vec![];
        for k in 0..12 {
            let at = [
                1000.0 + 400.0 * f64::from(k % 4),
                1000.0 + 300.0 * f64::from(k / 4),
            ];
            let frame = r.below(3) == 0;
            let (w, h) = match frame {
                true => (r.mm(200, 300), r.mm(160, 220)),
                false => (r.mm(50, 110), r.mm(40, 90)),
            };
            let mut of = vec![add(&mut d, rect(at[0], at[1], w, h), 2)];
            if frame {
                holes.push(add(
                    &mut d,
                    rect(at[0] + 25.0, at[1] + 25.0, w - 50.0, h - 50.0),
                    2,
                ));
                of.extend(holes.last());
            }
            let side = [at[0] - 8.0, at[0] + w - 8.0][r.below(2) as usize];
            of.push(add(&mut d, rect(side, at[1] + r.mm(2, 20), 16.0, 12.0), 3));
            let line = [[w / 2.0, -5.0], [w / 2.0, r.mm(4, 20)]];
            of.push(add(&mut d, poly(at, &line, false), 0));
            parts.push(of);
        }
        // the ids say nothing about what belongs together
        for k in (1..d.loops.len()).rev() {
            let other = r.below(k as u64 + 1) as usize;
            d.loops.swap(k, other);
        }
        let mut doc = document(d);
        for go in 0..4 {
            let was = placed(doc.data());
            let sel = everything(doc.data());
            if go % 2 == 0 {
                doc.set_selection(sel);
                let one = tool_plan(&doc, &NEST, &[], FIRST);
                commit(&mut doc, &one).unwrap();
            } else {
                (_, doc) = nested(doc.data(), &sel, &params(), &all(doc.data()));
            }
            let now = placed(doc.data());
            for of in &parts {
                let (a, b) = (was[&of[0]][0], now[&of[0]][0]);
                for id in of {
                    for (x, y) in form(&was[id], a).iter().zip(form(&now[id], b)) {
                        assert!((x - y).abs() < 0.005, "{seed}, {go}: {id:?} by {}", x - y);
                    }
                }
            }
            in_holes += (holes.iter())
                .flat_map(|h| parts.iter().map(move |of| (h, of)))
                .filter(|(h, of)| {
                    let (own, h, b) = (of.contains(h), bbox(&now[h]), bbox(&now[&of[0]]));
                    !own && b[0] > h[0] && b[1] > h[1] && b[2] < h[2] && b[3] < h[3]
                })
                .count();
        }
    }
    assert!(in_holes > 10, "{in_holes} in holes");
}

/// How far each of `ids` moves when everything is nested without turning, over sheets and on the one.
fn moved(d: &ProjectData, ids: &[ObjectId]) -> [Vec<[f64; 2]>; 2] {
    let mut p = params();
    p.angles = vec![0.0];
    let (_, over) = nested(d, &everything(d), &p, &all(d));
    let mut one = document(d.clone());
    one.set_selection(everything(d));
    let still = [(
        patiocnc_core::tools::nest::STEP,
        patiocnc_core::settings::FieldValue::Choice(patiocnc_core::tools::nest::STEP_NONE),
    )];
    let planned = tool_plan(&one, &NEST, &still, FIRST);
    commit(&mut one, &planned).unwrap();
    [over, one].map(|doc| {
        let (was, now) = (placed(d), placed(doc.data()));
        let by = |id| {
            let (a, b) = (bbox(&was[id]), bbox(&now[id]));
            [b[0] - a[0], b[1] - a[1]].map(|v| (v * 100.0).round() / 100.0)
        };
        ids.iter().map(by).collect()
    })
}

/// A mark that comes a little over the common edge of two plates is of the plate that most of it lies in, whichever was drawn first. So
/// is a rabbet along an edge with a notch in it, which counts as a part too.
#[test]
fn what_is_worked_into_two_parts_goes_with_the_one_that_holds_most() {
    for (line, op) in [(true, 3), (true, 0), (false, 3)] {
        for at in [0, 1] {
            let mut d = with_pocket();
            d.ops[2].p.kind = if line { OpKind::Online } else { OpKind::Pocket };
            let plates =
                [0.0, 100.0].map(|x| add(&mut d, rect(1000.0 + x, 1000.0, 100.0, 80.0), 2));
            // 0.05 mm over the common edge
            let x = [1000.0, 1099.95][at];
            let mark = match line {
                true => poly(
                    [x, 1040.0],
                    &[[0.0, 0.0], [60.0, 0.0], [100.05, 0.0]],
                    false,
                ),
                false => rect(x, 1035.0, 100.05, 10.0),
            };
            let mark = add(&mut d, mark, op);
            for by in moved(&d, &[mark, plates[at], plates[1 - at]]) {
                assert_eq!(by[0], by[1], "{line} {op}: plate {at}");
                assert_ne!(by[0], by[2]);
            }
        }
    }
    let mut d = with_pocket();
    let notch = add(&mut d, rect(1080.0, 990.0, 20.0, 20.0), 2);
    let plate = add(&mut d, rect(1000.0, 1000.0, 200.0, 100.0), 2);
    let rabbet = add(&mut d, rect(995.0, 995.0, 210.0, 15.0), 3);
    for by in moved(&d, &[rabbet, plate, notch]) {
        assert_eq!(by[0], by[1]);
        assert_ne!(by[0], by[2]);
    }
}

/// A pocket or an engraved line around a part in a hole is of that part, and does not tie it to the frame that the hole is in.
#[test]
fn what_goes_round_a_part_in_a_hole_is_of_that_part() {
    for kind in [OpKind::Pocket, OpKind::Online] {
        let mut d = with_pocket();
        d.ops[2].p.kind = kind;
        let frame = add(&mut d, rect(1000.0, 1000.0, 200.0, 150.0), 2);
        let hole = add(&mut d, rect(1030.0, 1030.0, 140.0, 90.0), 2);
        let part = add(&mut d, rect(1070.0, 1050.0, 50.0, 40.0), 2);
        let round = add(&mut d, rect(1060.0, 1045.0, 70.0, 50.0), 3);
        let wider = add(&mut d, rect(1055.0, 1040.0, 80.0, 60.0), 3);
        // what is worked in the hole beside it is still of the frame
        let slot = add(&mut d, rect(1035.0, 1035.0, 8.0, 8.0), 3);
        for by in moved(&d, &[frame, hole, slot, part, round, wider]) {
            assert_eq!([by[1], by[2]], [by[0]; 2], "{kind:?}");
            assert_eq!([by[4], by[5]], [by[3]; 2], "{kind:?}");
            assert_ne!(by[0], by[3], "{kind:?}");
        }
    }
}
