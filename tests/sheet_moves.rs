//! With several sheets: what a generated set, a new operation and a box become when shapes leave a sheet, pass over one or lie on a thin
//! one (`docs/plans/sheets.md`, MS4).
use crate::grouped_tools::linked_offset;
use crate::sheet_tools::{
    beside_another, blank, board, doc, fingered, fingers_right, made, made_for, plan, rect, second,
    work, AT,
};
use patiocnc_core::commands::{self, arrays, sheets as cmd, tools as run};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{self, ObjectId, OperationId};
use patiocnc_core::model::{Generated, GridArray, LoopData, Operation, ProjectData, Sheet, Stock};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::tools::{boxes, fingers};
use patiocnc_core::{inspect, parts, save_project, shapes, sheets, Units};

/// The drawing of an opened group does not show what lies on the sheets, so they keep their size there, in a group inside it too, and
/// closing the group moves nothing. The only sheet of a project takes another size.
#[test]
fn sheets_keep_their_size_while_a_group_is_open() {
    let mut d = beside_another(board(800.0, 600.0, 6.0), &[rect(50.0, 50.0, 40.0, 40.0)]);
    d.loops.push(rect(200.0, 50.0, 40.0, 40.0));
    ids::normalize(&mut d);
    let mut doc = doc(d);
    let [first, other] = [0, 2].map(|k| doc.data().loops[k].id);
    let inner = commands::parts::make_part(&mut doc, &[first].into()).unwrap();
    let inner = inner.value.expect("a group");
    commands::groups::group(&mut doc, &[inner, other].into()).unwrap();
    let at = *doc.selection().iter().next().unwrap();
    let wide = |d: &ProjectData| Stock {
        w: d.stock.w + 700.0,
        ..d.stock.clone()
    };
    let outer = parts::edit_session(doc.data(), at).unwrap();
    let inside = parts::edit_session(&outer, outer.instances[0].id).unwrap();
    // also once the drawing of the group has one sheet left
    let mut one = outer.clone();
    one.sheets.clear();
    for s in [&outer, &inside, &one] {
        let mut open = self::doc(s.clone());
        let before = open.data().clone();
        let stock = wide(&before);
        let why = cmd::set_stock(&mut open, ObjectId::NONE, stock.clone()).unwrap_err();
        assert_eq!(why.to_string(), "Finish editing the group first");
        let intent = commands::panel::Intent::Stock(stock);
        let said = commands::panel::apply(&mut open, &intent).unwrap();
        assert!(matches!(said.value, Some(commands::panel::Note::Sheet(_))));
        assert_eq!(open.data(), &before);
    }
    // whatever such a drawing says
    let mut s = outer;
    s.stock = wide(&s);
    let mut now = doc.data().clone();
    assert!(parts::commit_session(&mut now, at, &s));
    assert_eq!(&now, doc.data());

    let mut d = doc.data().clone();
    d.sheets.clear();
    let stock = wide(&d);
    let mut open = self::doc(parts::edit_session(&d, at).unwrap());
    cmd::set_stock(&mut open, ObjectId::NONE, stock.clone()).unwrap();
    assert!(parts::commit_session(&mut d, at, open.data()));
    assert_eq!(d.stock, stock);
}

/// The result of a linked offset follows its source: alone it does not go to another sheet, and that is said.
#[test]
fn a_linked_result_stays_on_its_sheet_and_says_why() {
    let mut doc = made();
    let source = doc.data().loops[0].id;
    let made = commands::linked::put(&mut doc, None, linked_offset(source), None).unwrap();
    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    let result: Selection = (doc.data().loops.iter().map(|l| l.id))
        .filter(|id| patiocnc_core::why::linked(doc.data(), &[*id].into()).is_some())
        .collect();
    assert!(!result.is_empty(), "{made:?}");
    let to = second(doc.data());
    cmd::move_to_sheet(&mut doc, &result, to).unwrap();
    assert!(doc
        .take_follow_note()
        .unwrap()
        .contains("follows its sources"));
    assert_eq!(doc.data(), &before);
    assert_eq!(doc.history().undo_len(), steps);
}

/// Three sheets in a row: 18 mm, 6 mm and 18 mm.
fn row() -> Document {
    let mut d = made().data().clone();
    let last = Sheet {
        id: ObjectId::NONE,
        x: AT[0] + 1500.0,
        y: 0.0,
        stock: board(800.0, 600.0, 18.0),
        clamps: None,
    };
    d.sheets.push(last);
    ids::normalize(&mut d);
    doc(d)
}

fn depth_of(d: &ProjectData, of: &Selection) -> Option<f64> {
    let l = d.loops.iter().find(|l| of.contains(&l.id)).unwrap();
    l.fj.as_ref().map(|f| f.depth)
}

/// The shapes of the first fitted set, and whether it is still one.
fn fitted(d: &ProjectData) -> Selection {
    let g = (d.groups.iter())
        .find(|g| matches!(g.generated, Some(Generated::FitJoints(_))))
        .unwrap();
    (d.loops.iter())
        .filter(|l| l.grp == Some(g.id))
        .map(|l| l.id)
        .collect()
}

fn sets(d: &ProjectData) -> usize {
    d.groups.iter().filter(|g| g.generated.is_some()).count()
}

/// Moves one point of one shape of `of` by hand.
fn change_by_hand(doc: &mut Document, of: &Selection) {
    let one: Selection = [*of.iter().next().unwrap()].into();
    commands::edit_shapes(doc, None, &one, false, |l| l.pts.moving()[0] += 700).unwrap();
}

#[test]
fn a_drag_makes_a_set_for_the_sheet_it_ends_on_and_not_for_one_it_passes() {
    for by_hand in [false, true] {
        let mut doc = row();
        let fj = fingered(doc.data(), false, 850.0);
        let fit = fitted(doc.data());
        if by_hand {
            change_by_hand(&mut doc, &fj);
            change_by_hand(&mut doc, &fit);
        }
        let start = doc.data().clone();
        let steps = doc.history().undo_len();
        // there and back, and over the thin sheet to one like its own
        for (frames, stays) in [(&[980.0, -980.0][..], true), (&[980.0, 1500.0], false)] {
            for of in [&fj, &fit] {
                for dx in frames {
                    commands::drag_selection(&mut doc, of, *dx, 0.0).unwrap();
                    assert_eq!(depth_of(doc.data(), &fj), Some(18.0), "not while it moves");
                }
                doc.end_continuous();
                assert_eq!(depth_of(doc.data(), &fj), Some(18.0), "by hand: {by_hand}");
                assert_eq!(sets(doc.data()), sets(&start), "by hand: {by_hand}");
                assert_eq!(doc.take_follow_note(), None);
                assert_eq!(doc.history().undo_len(), steps + usize::from(!stays));
                if !stays {
                    doc.undo(Scope::All).unwrap();
                }
                assert_eq!(doc.data().loops, start.loops);
            }
        }
        // left on the thin one it is made for that, or says that it was changed by hand; one step either way
        commands::drag_selection(&mut doc, &fj, 980.0, 0.0).unwrap();
        doc.end_continuous();
        let note = doc.take_follow_note();
        if by_hand {
            assert_eq!(depth_of(doc.data(), &fj), None);
            assert!(note.unwrap().contains("changed by hand"));
        } else {
            assert_eq!((depth_of(doc.data(), &fj), note), (Some(6.0), None));
        }
        assert_eq!(doc.history().undo_len(), steps + 1);
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data(), &start);
        // a drag that is taken back leaves nothing to follow
        commands::drag_selection(&mut doc, &fj, 980.0, 0.0).unwrap();
        doc.cancel_continuous();
        doc.end_continuous();
        assert_eq!(doc.take_follow_note(), None);
        assert_eq!(doc.data(), &start);
    }
}

/// A finger-jointed board made on the 6 mm sheet as a Part with a second copy on the 18 mm one; the copies' ids, first the one it was
/// made with.
fn on_both() -> (Document, [ObjectId; 2]) {
    let d = beside_another(board(700.0, 500.0, 6.0), &[rect(20.0, 20.0, 90.0, 70.0)]);
    let (id, on) = (d.loops[1].id, second(&d));
    let mut doc = doc(d);
    let f = fingers_right();
    work(&mut doc, &fingers::FINGERS, &f, [id].into(), on);
    let mut d = doc.data().clone();
    let set = fingered(&d, true, 850.0);
    parts::make_part(&mut d, &set, "Side").unwrap();
    let mut i = d.instances[0].clone();
    i.id = ObjectId::NONE;
    i.x -= AT[0] - 200.0;
    d.instances.push(i);
    ids::normalize(&mut d);
    let copies = [d.instances[0].id, d.instances[1].id];
    (self::doc(d), copies)
}

fn part_depth(d: &ProjectData) -> f64 {
    let l = d.parts[0].loops.iter().find_map(|l| l.fj.as_ref());
    l.unwrap().depth
}

#[test]
fn deleting_the_copies_on_one_sheet_makes_the_set_for_the_other() {
    let (mut doc, [thin, thick]) = on_both();
    let before = doc.data().clone();
    assert_eq!(part_depth(&before), 6.0);
    for (gone, want, name) in [(thin, 18.0, "Side #1"), (thick, 6.0, "Side #2")] {
        commands::delete_selection(&mut doc, &[gone].into()).unwrap();
        let label = doc.history().undo_label(0);
        assert!(
            label.starts_with("Delete") && label.contains(name),
            "{label}"
        );
        assert_eq!(part_depth(doc.data()), want);
        assert_eq!(doc.data().instances.len(), 1);
        assert_eq!(doc.history().undo_len(), 1, "one step");
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data(), &before);
    }
}

#[test]
fn the_original_of_a_live_array_over_two_sheets_stays_as_it_was_made() {
    let mut doc = made();
    let set = fingered(doc.data(), false, 850.0);
    let before = doc.data().loops.clone();
    let g = GridArray {
        cols: 2,
        rows: 1,
        sx: 980.0,
        centres: true,
        ..Default::default()
    };
    arrays::create_for(&mut doc, &set, g, false).unwrap();
    assert_eq!(depth_of(doc.data(), &set), Some(18.0));
    let note = doc.take_follow_note().unwrap();
    assert!(note.contains("different thickness"), "{note}");
    assert_eq!(doc.data().loops.len(), before.len());
}

#[test]
fn removing_a_sheet_makes_the_sets_on_it_for_the_one_left() {
    for first in [false, true] {
        let mut doc = made();
        let before = doc.data().clone();
        let id = if first {
            ObjectId::NONE
        } else {
            second(&before)
        };
        cmd::remove(&mut doc, id).unwrap();
        let t = doc.data().stock.t;
        let (f, fit, b) = made_for(doc.data());
        let boards = sheets::Boards::new(doc.data());
        assert_eq!(t, if first { 6.0 } else { 18.0 });
        // what still lies on the sheet that is left is made for it
        for l in doc.data().loops.iter().filter(|l| l.fj.is_some()) {
            if boards.sheets(&[l.id]) == [0] {
                assert_eq!(l.fj.as_ref().unwrap().depth, t);
            }
        }
        assert_eq!((f.len(), fit.len(), b.len()), (2, 2, 1));
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data(), &before);
    }
}

#[test]
fn a_new_operation_never_goes_deeper_than_the_sheet_under_its_shapes_unasked() {
    let kinds = [OpKind::Outside, OpKind::Pocket];
    // the last operation: its kind and depth, on the 18 mm sheet; the new one on the 6 mm sheet and its depth
    let cases = [
        (kinds[0], 12.0, kinds[0], 3.0),
        (kinds[0], 12.0, kinds[1], 3.0),
        (kinds[1], 12.0, kinds[0], 3.0),
        (kinds[1], 12.0, kinds[1], 3.0),
        (kinds[0], 5.0, kinds[0], 5.0),
        // through its own sheet, so through this one, as far below it
        (kinds[0], 18.2, kinds[0], 6.2),
        (kinds[0], 18.2, kinds[1], 3.0),
    ];
    for (last, depth, kind, want) in cases {
        let mut d = beside_another(board(500.0, 400.0, 6.0), &[rect(20.0, 20.0, 60.0, 60.0)]);
        let mut p = shapes::default_op_params(&d.tools[0].id);
        (p.kind, p.depth) = (last, depth);
        let id = OperationId::from_wire(1).unwrap();
        d.ops.push(Operation {
            id,
            name: String::new(),
            p,
        });
        d.oid = 1;
        d.loops[0].ops.push(id);
        let on_thin: Selection = [d.loops[1].id].into();
        let on_thick: Selection = [d.loops[0].id].into();
        let new = |sel: &Selection| {
            let mut doc = doc(d.clone());
            commands::add_operation(&mut doc, sel, kind).unwrap();
            doc.data().ops[1].p.depth
        };
        assert_eq!(new(&on_thin), want, "{last:?} {depth} → {kind:?}");
        // on the sheet of the last operation: what one sheet alone gives
        let mut alone = d.clone();
        alone.sheets.clear();
        alone.loops.truncate(1);
        let mut one = self::doc(alone);
        commands::add_operation(&mut one, &on_thick, kind).unwrap();
        assert_eq!(new(&on_thick), one.data().ops[1].p.depth);
    }
}

/// The depth of a new operation of the kind of the last one, for a rectangle on the sheet `on` of `thick` (`None`: no operation yet; else its
/// depth and the sheets it cuts from).
fn next_depth(thick: [f64; 2], last: Option<(f64, &[usize])>, kind: OpKind, on: usize) -> f64 {
    let r = rect(120.0, 20.0, 60.0, 60.0);
    let mut d = beside_another(board(500.0, 400.0, thick[1]), &[r.clone(), r.clone()]);
    d.stock.t = thick[0];
    d.loops.push(LoopData {
        id: ObjectId::NONE,
        ..r
    });
    ids::normalize(&mut d);
    // on each sheet one shape for the last operation and one for the new one
    let (cut, free) = (
        [d.loops[0].id, d.loops[1].id],
        [d.loops[3].id, d.loops[2].id],
    );
    if let Some((depth, sheets)) = last {
        let mut p = shapes::default_op_params(&d.tools[0].id);
        (p.kind, p.depth) = (kind, depth);
        let id = OperationId::from_wire(1).unwrap();
        d.ops.push(Operation {
            id,
            name: String::new(),
            p,
        });
        d.oid = 1;
        for l in d.loops.iter_mut() {
            if sheets.iter().any(|k| cut[*k] == l.id) {
                l.ops.push(id);
            }
        }
    }
    let mut doc = doc(d);
    commands::add_operation(&mut doc, &[free[on]].into(), kind).unwrap();
    doc.data().ops.last().unwrap().p.depth
}

#[test]
fn a_new_operation_is_never_made_deeper_by_the_sheets_of_the_last_one() {
    use OpKind::{Outside, Pocket, VCarve};
    // no operation yet: what a board of 18 mm alone gives, however thin the first sheet is
    for first in [2.0, 3.0] {
        assert_eq!(next_depth([first, 18.0], None, Outside, 1), 3.0);
    }
    // the last one cuts from both: its depth was meant for the thicker one too, and goes through the thin one only if through both
    for depth in [6.0, 10.0, 18.0, 18.2] {
        let last = Some((depth, &[0, 1][..]));
        assert_eq!(next_depth([18.0, 6.0], last, Outside, 0), depth);
    }
    for (depth, want) in [(10.0, 3.0), (18.0, 6.0), (18.2, 6.2)] {
        let last = Some((depth, &[0, 1][..]));
        assert_eq!(next_depth([18.0, 6.0], last, Outside, 1), want);
    }
    // it cuts nothing now, or a thinner sheet
    for sheets in [&[][..], &[0]] {
        for kind in [Outside, Pocket, VCarve] {
            assert_eq!(next_depth([6.0, 18.0], Some((6.0, sheets)), kind, 1), 6.0);
        }
    }
    // a kind that is never a through cut does not become one
    assert_eq!(next_depth([18.0, 6.0], Some((18.0, &[0])), VCarve, 1), 3.0);
}

#[test]
fn a_box_with_a_plate_off_its_sheet_lies_beside_the_sheets_and_says_so() {
    // the last sheet, so nothing is in the way right of it
    let d = beside_another(board(500.0, 400.0, 6.0), &[rect(20.0, 20.0, 400.0, 70.0)]);
    let n = d.loops.len();
    let mut doc = doc(d);
    let on = second(doc.data());
    doc.set_selection(Selection::new());
    let p = plan(&doc, &boxes::BOX, &[], on);
    assert!(p.note_ids().contains(&boxes::BESIDE), "{:?}", p.note_ids());
    run::commit(&mut doc, &p).unwrap();
    let places = sheets::Places::new(doc.data());
    for l in &doc.data().loops[n..] {
        assert_eq!(places.of(shapes::bbox(l).unwrap()), None);
    }
    // one that fits on it says nothing
    let mut alone = blank(board(800.0, 600.0, 18.0));
    alone.sheets = doc.data().sheets.clone();
    alone.sheets[0].stock = board(1400.0, 900.0, 6.0);
    let doc = self::doc(alone);
    let small = [(boxes::WIDTH, FieldValue::Length(90.0))];
    let p = plan(&doc, &boxes::BOX, &small, second(doc.data()));
    assert!(!p.note_ids().contains(&boxes::BESIDE), "{:?}", p.note_ids());
}

#[test]
fn inspect_gives_the_depth_in_the_thickest_sheet_an_operation_cuts() {
    let mut d = beside_another(board(500.0, 400.0, 6.0), &[rect(20.0, 20.0, 60.0, 60.0)]);
    let id = OperationId::from_wire(1).unwrap();
    let mut p = shapes::default_op_params(&d.tools[0].id);
    (p.kind, p.through) = (OpKind::Outside, true);
    d.ops.push(Operation {
        id,
        name: String::new(),
        p,
    });
    d.oid = 1;
    d.loops.iter_mut().for_each(|l| l.ops.push(id));
    let depth = |d: &ProjectData| {
        let mut f = shapes::blank_project();
        f.data = d.clone();
        let name = format!("patio-sheet-moves-{}.patio", std::process::id());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, save_project(&f).unwrap()).unwrap();
        let report = inspect::run(&inspect::Request {
            command: inspect::Command::Inspect,
            file: file.to_str().unwrap(),
            machine: None,
            units: Units::Metric,
        });
        let _ = std::fs::remove_file(&file);
        report.project.unwrap().operations[0].depth_mm
    };
    assert_eq!(depth(&d), 18.0);
    d.loops.remove(0);
    assert_eq!(depth(&d), 6.0);
}
