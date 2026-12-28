//! The Nest tool with several sheets ([plan](../docs/plans/sheets.md#6-nesting-over-sheets)): which sheets it fills, what a locked sheet
//! keeps, and that Apply writes what the preview showed.
use crate::nest_sheets::{
    add, bbox, board, document, everything, placed, project, rect, Rng, FIRST,
};
use crate::sheet_tools::plan as tool_plan;
use patiocnc_core::commands::sheets as sheet_cmd;
use patiocnc_core::commands::tools::commit;
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::ObjectId;
use patiocnc_core::model::ProjectData;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::{FieldValue, Values};
use patiocnc_core::sheets;
use patiocnc_core::tools::nest::on_sheets::{content, left_some, ALL, LOCKED, MORE, SHEETS, THIS};
use patiocnc_core::tools::nest::over::STAYS;
use patiocnc_core::tools::nest::{self, NEST};
use patiocnc_core::tools::{ShapeTool, StopFlag, ToolContext, ToolPlan};

fn fill(how: &'static str) -> [(&'static str, FieldValue); 1] {
    [(SHEETS, FieldValue::Choice(how))]
}

/// Two sheets of 300 × 200 mm and `n` plates of 140 × 90 mm beside them: four go on a sheet.
fn plates(n: usize, sheets: usize) -> (ProjectData, Vec<ObjectId>) {
    let mut d = project(&vec![board(300.0, 200.0, 18.0); sheets], 18.0);
    let ids = (0..n)
        .map(|k| add(&mut d, rect(2000.0, 200.0 * k as f64, 140.0, 90.0), 2))
        .collect();
    (d, ids)
}

/// On how many sheets there are parts, by sheet, and how many lie beside them.
fn spread(d: &ProjectData) -> (Vec<usize>, usize) {
    let mut on = vec![0; sheets::all(d).len()];
    let mut beside = 0;
    for ps in placed(d).values() {
        match sheets::Places::new(d).of(bbox(ps)) {
            Some(k) => on[k] += 1,
            None => beside += 1,
        }
    }
    (on, beside)
}

/// Runs the tool on everything with sheet `active`: the plan and the drawing after it, which is one step and the one that was previewed.
fn run(d: &ProjectData, how: &'static str, active: ObjectId) -> (ToolPlan, Document) {
    run_with(d, &fill(how), active)
}

fn run_with(
    d: &ProjectData,
    values: &[(&'static str, FieldValue)],
    active: ObjectId,
) -> (ToolPlan, Document) {
    let mut doc = document(d.clone());
    doc.set_selection(everything(d));
    let made = tool_plan(&doc, &NEST, values, active);
    let (shown, _) = made.preview(doc.data());
    commit(&mut doc, &made).unwrap();
    assert_eq!(*doc.data(), shown);
    if !made.edits.is_empty() {
        doc.undo(Scope::All).unwrap();
        assert_eq!(doc.data().loops, d.loops);
        assert_eq!(doc.data().sheets, d.sheets);
        doc.redo(Scope::All);
        assert_eq!(doc.data().sheets, shown.sheets);
    }
    (made, doc)
}

#[test]
fn it_fills_the_active_sheet_all_or_as_many_as_it_takes() {
    let (d, _) = plates(10, 2);
    let second = d.sheets[0].id;
    let (made, doc) = run(&d, THIS, second);
    assert_eq!(spread(doc.data()), (vec![0, 4], 6));
    assert!(left_some(&made.notes));
    let (made, doc) = run(&d, ALL, second);
    assert_eq!(spread(doc.data()), (vec![4, 4], 2));
    assert!(left_some(&made.notes));
    let (made, doc) = run(&d, MORE, second);
    assert_eq!(spread(doc.data()), (vec![4, 4, 2], 0));
    assert!(!left_some(&made.notes), "{:?}", made.notes);
}

/// With one sheet *All sheets* is the tool as it always was, and only *add more* makes another.
#[test]
fn one_sheet_is_nested_as_before() {
    let (d, _) = plates(6, 1);
    let (this, _) = run(&d, THIS, FIRST);
    let (all, doc) = run(&d, ALL, FIRST);
    assert_eq!(this.edits, all.edits);
    assert_eq!(this.notes, all.notes);
    assert!(left_some(&all.notes));
    assert_eq!(doc.data().sheets.len(), 0);
    let (_, doc) = run(&d, MORE, FIRST);
    assert_eq!(spread(doc.data()), (vec![4, 2], 0));
}

/// In an opened group no sheet can be added, so what does not fit is left.
#[test]
fn an_opened_group_gets_no_sheets() {
    let (d, _) = plates(6, 1);
    let mut doc = document(d.clone());
    doc.set_selection(everything(&d));
    let mut v = Values::defaults(nest::DESCRIPTOR.fields);
    let ctx = ToolContext::of(&doc);
    v.set(SHEETS, FieldValue::Choice(MORE), &Default::default())
        .unwrap();
    let held = ctx.within_group(true);
    assert_ne!(ctx.key(nest::ID, &v), held.key(nest::ID, &v));
    let made = NEST.plan(&held, &v).unwrap();
    let (after, _) = made.preview(&d);
    assert_eq!(after.sheets.len(), 0);
    assert!(left_some(&made.notes));
}

/// What a locked sheet holds stays and nothing comes to it, whichever sheets are filled.
#[test]
fn a_locked_sheet_is_left_alone() {
    let (mut d, _) = plates(5, 2);
    let there = add(&mut d, rect(420.0, 20.0, 60.0, 60.0), 2);
    let second = d.sheets[0].id;
    let mut doc = document(d);
    sheet_cmd::set_nest_lock(&mut doc, second, true).unwrap();
    assert_eq!(sheets::nest_locked(doc.data()), [second]);
    let d = doc.data().clone();
    let before = placed(&d)[&there].clone();
    for (how, want) in [
        (THIS, (vec![4, 1], 1)),
        (ALL, (vec![4, 1], 1)),
        (MORE, (vec![4, 1, 1], 0)),
    ] {
        let (made, doc) = run(&d, how, FIRST);
        assert_eq!(spread(doc.data()), want, "{how}");
        assert_eq!(placed(doc.data())[&there], before, "{how}");
        assert!(made.note_ids().contains(&STAYS), "{how}");
        let new = &doc.data().sheets[1..];
        assert!(
            new.iter().all(|s| !s.stock.nest_lock),
            "a copy is not locked"
        );
    }
    let (made, doc) = run(&d, THIS, second);
    assert_eq!(made.note_ids(), [LOCKED]);
    assert_eq!(*doc.data(), d);
    sheet_cmd::set_nest_lock(&mut { doc }, FIRST, true).unwrap();
    let mut both = d.clone();
    both.stock.nest_lock = true;
    let (made, _) = run(&both, ALL, FIRST);
    assert_eq!(made.note_ids(), [LOCKED]);
}

/// The lock goes with the sheets: one that is left alone has none, as nothing could take it away.
#[test]
fn the_last_sheet_is_not_locked() {
    let (d, _) = plates(1, 2);
    let second = d.sheets[0].id;
    let mut doc = document(d);
    sheet_cmd::set_nest_lock(&mut doc, second, true).unwrap();
    sheet_cmd::remove(&mut doc, FIRST).unwrap();
    assert!(!doc.data().stock.nest_lock);
}

/// A plug's own sheet copies the pocket's board, but not its lock. When it goes, the sheet left alone has none either.
#[test]
fn a_plug_and_its_sheet_know_no_lock() {
    use patiocnc_core::{commands, shapes, sheets::PlugPlace};
    let start = || {
        let (mut d, ids) = plates(1, 1);
        d.stock.nest_lock = true;
        (d, ids[0])
    };
    // linked
    let (d, id) = start();
    let mut doc = document(d);
    commands::linked::add_inlay(&mut doc, &[id].into(), None).unwrap();
    assert_eq!(doc.data().sheets.len(), 1);
    assert!(!doc.data().sheets[0].stock.nest_lock);
    // a plug of its own, on its board and beside the pocket again
    let (mut d, id) = start();
    let sel = [id].into();
    d.ops.clear();
    assert!(shapes::add_operation(&mut d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let (inlay, plug) = (d.ops[0].id, d.ops[1].id);
    shapes::put_plug_on_sheet(&mut d, inlay, plug, &PlugPlace::OwnBoard).unwrap();
    assert!(!d.sheets[0].stock.nest_lock && d.stock.nest_lock);
    shapes::put_plug_on_sheet(&mut d, inlay, plug, &PlugPlace::BesidePocket).unwrap();
    assert!(d.sheets.is_empty() && !d.stock.nest_lock);
}

/// A plate with an inlay's pocket in it, others beside it, and the plug on a sheet of its own: whichever sheet is filled, the pocket
/// stays in its plate and the plug stays on its place, linked or not, locked or not. So it is in an opened group, which holds it all.
#[test]
fn a_plate_keeps_its_pocket_and_the_plug_its_place() {
    use patiocnc_core::{commands, parts, shapes, sheets::PlugPlace};
    let mut moved = 0;
    for seed in 0..60 {
        let mut r = Rng(seed);
        let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
        let (x, y) = (r.below(180) as f64, r.below(110) as f64);
        let plate = add(&mut d, rect(x, y, 100.0, 80.0), 2);
        let spot = rect(x + 10.0 + r.below(50) as f64, y + 10.0, 30.0, 30.0);
        let pocket = add(&mut d, spot, 0);
        for k in 0..r.below(3) {
            add(&mut d, rect(900.0, 150.0 * k as f64, 60.0, 50.0), 2);
        }
        let mut d = if seed % 2 == 0 {
            let mut doc = document(d);
            commands::linked::add_inlay(&mut doc, &[pocket].into(), None).unwrap();
            doc.data().clone()
        } else {
            let sel = [pocket].into();
            let made = shapes::add_operation(&mut d, &sel, patiocnc_core::opkind::OpKind::Inlay);
            assert!(made.is_none());
            let (cut, plug) = (d.ops[d.ops.len() - 2].id, d.ops[d.ops.len() - 1].id);
            shapes::put_plug_on_sheet(&mut d, cut, plug, &PlugPlace::OwnBoard).unwrap();
            d
        };
        let own = d.sheets[0].id;
        d.sheets[0].stock.nest_lock = seed % 3 == 0;
        if seed % 5 == 4 {
            let all = everything(&d);
            let inst = parts::make_part(&mut d, &all, "All").unwrap();
            d = parts::edit_session(&d, inst).unwrap();
        }
        let on = |ps: &Vec<[f64; 2]>, d: &ProjectData| sheets::Places::new(d).of(bbox(ps));
        let was = placed(&d);
        let plugs: Vec<_> = (was.iter())
            .filter(|(_, ps)| on(ps, &d) == Some(1))
            .map(|(id, _)| *id)
            .collect();
        assert!(!plugs.is_empty(), "{seed}");
        let from = |d: &ProjectData| {
            let (a, b) = (bbox(&placed(d)[&plate]), bbox(&placed(d)[&pocket]));
            [b[0] - a[0], b[1] - a[1]]
        };
        for how in [THIS, ALL, MORE] {
            for active in [FIRST, own] {
                let still = (nest::STEP, FieldValue::Choice(nest::STEP_NONE));
                let (made, doc) = run_with(&d, &[fill(how)[0].clone(), still], active);
                let (a, b) = (from(&d), from(doc.data()));
                let near = |p: [f64; 2], q: [f64; 2]| (0..2).all(|i| (p[i] - q[i]).abs() < 1e-6);
                assert!(near(a, b), "{seed} {how} {a:?} {b:?}");
                let now = placed(doc.data());
                for id in &plugs {
                    let (p, q) = (bbox(&was[id]), bbox(&now[id]));
                    assert!(near([p[0], p[1]], [q[0], q[1]]), "{seed} {how}: the plug");
                }
                assert!(made.edits.is_empty() || made.note_ids().contains(&STAYS));
                moved += usize::from(was[&plate] != now[&plate]);
            }
        }
    }
    assert!(moved > 100, "{moved}");
}

/// Closing a group does not take the lock of a sheet, though the group had only that sheet left while it was open.
#[test]
fn closing_a_group_keeps_the_locks() {
    use patiocnc_core::{parts, shapes, sheets::PlugPlace};
    let (mut d, ids) = plates(1, 1);
    let sel = [ids[0]].into();
    d.ops.truncate(2);
    assert!(shapes::add_operation(&mut d, &sel, patiocnc_core::opkind::OpKind::Inlay).is_none());
    let (inlay, plug) = (d.ops[d.ops.len() - 2].id, d.ops[d.ops.len() - 1].id);
    shapes::put_plug_on_sheet(&mut d, inlay, plug, &PlugPlace::OwnBoard).unwrap();
    d.stock.nest_lock = true;
    let all = everything(&d);
    let inst = parts::make_part(&mut d, &all, "Inlay").unwrap();
    // cut from the plug's sheet too, so that sheet stays
    let at = sheets::all(&d)[1].rect();
    add(&mut d, rect(at[0] + 200.0, at[1] + 120.0, 40.0, 40.0), 2);
    let mut sub = parts::edit_session(&d, inst).unwrap();
    shapes::put_plug_on_sheet(&mut sub, inlay, plug, &PlugPlace::BesidePocket).unwrap();
    assert!(sub.sheets.is_empty() && !sub.stock.nest_lock);
    assert!(parts::commit_session(&mut d, inst, &sub));
    assert_eq!((d.sheets.len(), d.stock.nest_lock), (1, true));
}

/// The window's plan is made on a worker, and is the one Apply would make itself.
#[test]
fn the_worker_finds_the_same_plan() {
    let (d, _) = plates(10, 2);
    let mut doc = document(d.clone());
    doc.set_selection(everything(&d));
    let mut v = Values::defaults(nest::DESCRIPTOR.fields);
    for (how, says) in [
        (ALL, "2 sheets, 84 % used."),
        (MORE, "3 sheets, 70 % used. 1 sheet is new."),
    ] {
        v.set(SHEETS, FieldValue::Choice(how), &Default::default())
            .unwrap();
        let ctx = ToolContext::of(&doc);
        let mut search = NEST.search(&ctx, &v, &StopFlag::default()).unwrap();
        let found = search.round().unwrap();
        assert!(search.done() && search.only_one());
        assert_eq!(found, NEST.plan(&ctx, &v).unwrap());
        assert_eq!(search.status().as_deref(), Some(says));
    }
}

#[test]
fn what_lies_on_a_sheet_is_found_whole() {
    let (mut d, _) = plates(2, 2);
    let a = add(&mut d, rect(20.0, 20.0, 60.0, 60.0), 2);
    let b = add(&mut d, rect(30.0, 30.0, 10.0, 10.0), 1);
    d.loops.last_mut().unwrap().hide = true;
    let c = add(&mut d, rect(420.0, 20.0, 60.0, 60.0), 2);
    assert_eq!(content(&d, FIRST), Selection::from([a, b]));
    assert_eq!(content(&d, d.sheets[0].id), Selection::from([c]));
    assert_eq!(content(&d, ObjectId::from_wire(77)), Selection::new());
}

/// On drawings from random numbers: Apply does what the preview shows in one step, no part is lost or doubled, what lies on a locked
/// sheet stays and nothing comes to it, and no sheet is added unless that was asked.
#[test]
fn random_drawings_keep_every_part_and_every_locked_sheet() {
    for seed in 0..40 {
        let mut r = Rng(seed);
        let count = 1 + r.below(4) as usize;
        let boards: Vec<_> = (0..count)
            .map(|_| {
                let t = if r.below(4) == 0 { 12.0 } else { 18.0 };
                board(200.0 + r.below(200) as f64, 200.0, t)
            })
            .collect();
        let mut d = project(&boards, 18.0);
        for s in 0..count {
            let lock = count > 1 && r.below(3) == 0;
            match s {
                0 => d.stock.nest_lock = lock,
                _ => d.sheets[s - 1].stock.nest_lock = lock,
            }
        }
        for _ in 0..3 + r.below(9) {
            let (x, y) = (r.below(1500) as f64, r.below(260) as f64);
            let (w, h) = (20.0 + r.below(120) as f64, 20.0 + r.below(90) as f64);
            add(&mut d, rect(x, y, w, h), 2);
        }
        let active = sheets::all(&d)[r.below(count as u64) as usize].id;
        let locked = sheets::nest_locked(&d);
        let on = |d: &ProjectData| -> Vec<_> {
            placed(d)
                .into_iter()
                .filter(|(_, ps)| {
                    let k = sheets::Places::new(d).of(bbox(ps));
                    k.is_some_and(|k| locked.contains(&sheets::all(d)[k].id))
                })
                .collect()
        };
        for how in [THIS, ALL, MORE] {
            let (_, doc) = run(&d, how, active);
            let ids = |d: &ProjectData| placed(d).into_keys().collect::<Vec<_>>();
            assert_eq!(ids(doc.data()), ids(&d), "{seed} {how}");
            assert_eq!(on(doc.data()), on(&d), "{seed} {how}");
            if how != MORE {
                assert_eq!(doc.data().sheets, d.sheets, "{seed} {how}");
            }
        }
    }
}

/// A new sheet does not keep clear of where the parts it gets were, only of what stays: a shape that is not selected.
#[test]
fn new_sheets_take_the_room_that_the_parts_leave() {
    for stays in [false, true] {
        let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
        let ids: Vec<_> = (0..6)
            .map(|k| add(&mut d, rect(200.0 * k as f64, 20.0, 140.0, 90.0), 2))
            .collect();
        let mut doc = document(d.clone());
        // the third lies at 400 to 540 mm, where the second sheet comes
        let sel = ids.iter().copied().filter(|id| !stays || *id != ids[2]);
        doc.set_selection(sel.collect());
        let made = tool_plan(&doc, &NEST, &fill(MORE), FIRST);
        let (after, _) = made.preview(&d);
        let new = &after.sheets[0];
        assert_eq!((after.sheets.len(), new.y), (1, 0.0));
        assert_eq!(new.x, if stays { 590.0 } else { 350.0 });
        let places = sheets::Places::new(&after);
        for l in &after.loops {
            let on = places.of(patiocnc_core::shapes::bbox(l).unwrap());
            assert_eq!(on.is_some(), !stays || l.id != ids[2]);
        }
    }
}
