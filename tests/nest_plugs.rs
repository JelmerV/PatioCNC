//! Nesting with an inlay in the selection: a plug that has its place on a sheet stays there with all that is cut around it and in it,
//! and a pocket stays in its plate, whichever sheets are filled and however the parts are grouped.
use crate::nest_on_sheets::{fill, run_with};
use crate::nest_sheets::{
    add, bbox, board, document, everything, placed, project, rect, Rng, FIRST,
};
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::{LoopData, ProjectData};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::settings::FieldValue;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, Preset, TileFill};
use patiocnc_core::sheets::PlugPlace;
use patiocnc_core::tools::nest;
use patiocnc_core::tools::nest::on_sheets::{ALL, MORE, THIS};
use patiocnc_core::tools::nest::over::{BEARINGS_WHOLE, STAYS};
use patiocnc_core::tools::ToolPlan;
use patiocnc_core::{commands, parts, shapes, sheets};

const OUTSIDE: i64 = 2;
const INSIDE: i64 = 1;

/// Gives `pocket` an inlay with the plug on a sheet of its own; the new shapes are the plug.
fn inlay(mut d: ProjectData, pocket: ObjectId, linked: bool) -> (ProjectData, ObjectId) {
    let before = everything(&d);
    let sel = [pocket].into();
    if linked {
        let mut doc = document(d);
        commands::linked::add_inlay(&mut doc, &sel, None).unwrap();
        d = doc.data().clone();
    } else {
        assert!(shapes::add_operation(&mut d, &sel, OpKind::Inlay).is_none());
        put(&mut d, &PlugPlace::OwnBoard);
    }
    let plug = everything(&d).difference(&before).next().copied();
    (d, plug.unwrap())
}

/// Puts the plug of the only inlay of `d`.
fn put(d: &mut ProjectData, place: &PlugPlace) {
    let (cut, plug) = (d.ops[d.ops.len() - 2].id, d.ops[d.ops.len() - 1].id);
    shapes::put_plug_on_sheet(d, cut, plug, place).unwrap();
    // a step makes a linked plug anew where it goes now
    let mut doc = document(d.clone());
    commands::sheets::rename(&mut doc, FIRST, "First").unwrap();
    *d = doc.data().clone();
}

/// Adds `l`, cut by `op`, with a number that no plug gets.
fn also(d: &mut ProjectData, mut l: LoopData, op: i64) -> ObjectId {
    l.id = ObjectId::from_wire(d.sid + 100);
    l.ops = vec![OperationId::from_wire(op).unwrap()];
    d.sid += 100;
    let id = l.id;
    d.loops.push(l);
    id
}

fn around(b: [f64; 4], by: f64) -> LoopData {
    let (w, h) = (b[2] - b[0] + 2.0 * by, b[3] - b[1] + 2.0 * by);
    rect(b[0] - by, b[1] - by, w, h)
}

fn still() -> (&'static str, FieldValue) {
    (nest::STEP, FieldValue::Choice(nest::STEP_NONE))
}

/// How far each of `ids` moves with each choice of sheets, and with each sheet active.
fn moves(d: &ProjectData, ids: &[ObjectId], mut see: impl FnMut(&str, &ToolPlan, &[[f64; 2]])) {
    let was = placed(d);
    for how in [THIS, ALL, MORE] {
        for s in sheets::all(d) {
            let (made, doc) = run_with(d, &[fill(how)[0].clone(), still()], s.id);
            let now = placed(doc.data());
            let by = |id: &ObjectId| {
                let (a, b) = (bbox(&was[id]), bbox(&now[id]));
                [b[0] - a[0], b[1] - a[1]].map(|x| (x * 1e6).round() / 1e6)
            };
            let by: Vec<_> = ids.iter().map(by).collect();
            see(&format!("{how}, sheet {} active", s.id), &made, &by);
        }
    }
}

/// A plate of 100 × 80 mm with a pocket in it, on a sheet of 300 × 200 mm.
fn plate() -> (ProjectData, ObjectId, ObjectId) {
    let mut d = project(&[board(300.0, 200.0, 18.0)], 18.0);
    let plate = add(&mut d, rect(100.0, 60.0, 100.0, 80.0), OUTSIDE);
    let pocket = add(&mut d, rect(130.0, 80.0, 30.0, 30.0), 0);
    (d, plate, pocket)
}

/// What cuts the plug free, and a hole in it, stay with it. So they do in an opened group.
#[test]
fn a_plug_that_stays_keeps_what_belongs_to_it() {
    for linked in [true, false] {
        for (by, op) in [(10.0, OUTSIDE), (-10.0, INSIDE)] {
            let (d, plate, pocket) = plate();
            let (mut d, plug) = inlay(d, pocket, linked);
            let b = bbox(&placed(&d)[&plug]);
            let with = also(&mut d, around(b, by), op);
            let mut group = d.clone();
            let all = everything(&group);
            let inst = parts::make_part(&mut group, &all, "All").unwrap();
            let opened = parts::edit_session(&group, inst).unwrap();
            for d in [d, opened] {
                let mut went = 0;
                moves(&d, &[plug, with, plate, pocket], |at, made, by| {
                    assert_eq!([by[0], by[1]], [[0.0; 2]; 2], "{linked} {op}: {at}");
                    assert_eq!(by[2], by[3], "{linked} {op}: {at}");
                    assert!(made.note_ids().contains(&STAYS));
                    went += usize::from(by[2] != [0.0; 2]);
                });
                assert!(went > 0);
            }
        }
    }
}

/// A group of the pocket and the plug alone stays with the plug, and so does the plate that the pocket is in.
#[test]
fn a_plate_stays_with_a_pocket_that_stays() {
    for linked in [true, false] {
        let (d, plate, pocket) = plate();
        let (mut d, plug) = inlay(d, pocket, linked);
        let loose = also(&mut d, rect(900.0, 0.0, 60.0, 50.0), OUTSIDE);
        parts::make_part(&mut d, &[pocket, plug].into(), "Inlay").unwrap();
        moves(&d, &[plate, pocket, plug, loose], |at, made, by| {
            assert_eq!(by[..3], [[0.0; 2]; 3], "{linked}: {at}");
            assert!(by[3] != [0.0; 2] && made.note_ids().contains(&STAYS));
        });
    }
}

/// Nothing goes over a selected plug that stays, also when the other shapes are not kept clear of.
#[test]
fn a_plug_that_stays_is_never_nested_over() {
    for outlines in [true, false] {
        for sheets in [1, 2] {
            let mut d = project(&vec![board(300.0, 200.0, 18.0); sheets], 18.0);
            let plate = add(&mut d, rect(900.0, 60.0, 100.0, 80.0), OUTSIDE);
            let pocket = add(&mut d, rect(930.0, 80.0, 30.0, 30.0), 0);
            assert!(shapes::add_operation(&mut d, &[pocket].into(), OpKind::Inlay).is_none());
            put(&mut d, &PlugPlace::Sheet(FIRST));
            let plug = d.ops[d.ops.len() - 1].id;
            let plug = d
                .loops
                .iter()
                .find(|l| l.id != pocket && l.uses_operation(plug));
            let plug = plug.unwrap().id;
            // where the plate would go
            for l in d.loops.iter_mut().filter(|l| l.id == plug) {
                l.pts = rect(40.0, 40.0, 30.0, 30.0).pts;
            }
            for how in [THIS, ALL] {
                let values = [
                    fill(how)[0].clone(),
                    still(),
                    (nest::CLEAR, FieldValue::Bool(false)),
                    (nest::OUTLINES, FieldValue::Bool(outlines)),
                ];
                let (_, doc) = run_with(&d, &values, FIRST);
                let now = placed(doc.data());
                let (a, b) = (bbox(&now[&plate]), bbox(&now[&plug]));
                assert!(a[0] < 700.0, "{a:?}");
                let apart = a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];
                assert!(apart, "{sheets} {how}: {a:?} {b:?}");
            }
        }
    }
}

/// Two sheets of 200 × 300 mm and beside them a group of two plates that fit only when turned, with a shape in the first one.
fn upright() -> (ProjectData, [ObjectId; 3]) {
    let mut d = project(&vec![board(200.0, 300.0, 18.0); 2], 18.0);
    let a = add(&mut d, rect(1000.0, 0.0, 220.0, 80.0), OUTSIDE);
    let inner = add(&mut d, rect(1020.0, 20.0, 60.0, 30.0), 0);
    let b = add(&mut d, rect(1000.0, 100.0, 220.0, 80.0), OUTSIDE);
    d.sid = 100;
    (d, [a, inner, b])
}

/// A linked plug and a tile fill are made anew without the turn of their part, so a group with one is not taken apart for turned parts:
/// what the preview shows is what Apply writes ([`run_with`] compares them). Without turning its parts go one by one.
#[test]
fn a_group_with_what_does_not_turn_is_turned_whole() {
    let (d, [_, pocket, _]) = upright();
    let (mut with_plug, _) = inlay(d, pocket, true);
    put(&mut with_plug, &PlugPlace::BesidePocket);
    let (mut with_tiles, [_, boundary, _]) = upright();
    let fill_in = TileFill {
        boundary,
        keep_outs: vec![],
        pattern: Pattern::Preset {
            shape: Preset::Square,
            size_mm: 12.0,
            coverage: 0.5,
        },
        offset_mm: [0.0; 2],
        rotation_deg: 0.0,
        edges: EdgeTreatment::WholeShapes,
    };
    let made = linked::put(&mut with_tiles, None, Feature::Tile { fill: fill_in }, None).unwrap();
    shapes::assign_to_op(&mut with_tiles.loops, &made, OperationId::from_wire(INSIDE));
    for mut d in [with_plug, with_tiles] {
        let all = everything(&d);
        parts::make_part(&mut d, &all, "Both").unwrap();
        for how in [ALL, MORE] {
            let (made, doc) = run_with(&d, &fill(how), FIRST);
            assert!(made.note_ids().contains(&BEARINGS_WHOLE));
            assert_eq!(made.edits.len(), 1);
            // the two plates still lie side by side
            let (was, now) = (sizes(&d), sizes(doc.data()));
            assert!((was[0] - now[1]).abs() < 1e-6 && (was[1] - now[0]).abs() < 1e-6);
            let (made, _) = run_with(&d, &[fill(how)[0].clone(), still()], FIRST);
            assert!(!made.note_ids().contains(&BEARINGS_WHOLE));
        }
    }
}

/// The width and height of all that is drawn.
fn sizes(d: &ProjectData) -> [f64; 2] {
    let all: Vec<[f64; 2]> = placed(d).into_values().flatten().collect();
    let b = bbox(&all);
    [b[2] - b[0], b[3] - b[1]]
}

/// Drawings of plates with a pocket for a plug, which lies on a sheet of its own, on the first one or beside the pocket, linked or not,
/// with an outline or a hole at the plug, and with groups and locks. What belongs together keeps its place to each other, a plug with
/// its place on a sheet stays, and Apply writes what the preview showed.
#[test]
fn what_belongs_together_stays_together() {
    let (mut moved, mut stayed, mut turned) = (0, 0, 0);
    for seed in 0..160 {
        let mut r = Rng(seed);
        let n = 1 + r.below(2) as usize;
        let mut d = project(&vec![board(300.0, 200.0, 18.0); n], 18.0);
        let (x, y) = (r.below(180) as f64, r.below(110) as f64);
        let far = if r.below(3) == 0 { 1500.0 } else { 0.0 };
        let plate = add(&mut d, rect(far + x, y, 100.0, 80.0), OUTSIDE);
        // a plug beside its pocket lies in the plate too, and not over its edge
        let fixed = r.below(4) != 0;
        let along = 8.0 + r.below(if fixed { 50 } else { 6 }) as f64;
        let spot = rect(far + x + along, y + 10.0, 30.0, 30.0);
        let pocket = add(&mut d, spot, 0);
        let others: Vec<ObjectId> = (0..r.below(3))
            .map(|k| add(&mut d, rect(1900.0, 150.0 * k as f64, 60.0, 50.0), OUTSIDE))
            .collect();
        let linked = r.below(2) == 0;
        let (mut d, plug) = inlay(d, pocket, linked);
        if !fixed {
            put(&mut d, &PlugPlace::BesidePocket);
        } else if r.below(4) == 0 {
            put(&mut d, &PlugPlace::Sheet(FIRST));
        }
        // (known: one that is not linked and beside its pocket can be taken from the outline around it)
        let mut tied = vec![vec![plate, pocket]];
        if linked || fixed {
            let mut own = vec![plug];
            let b = bbox(&placed(&d)[&plug]);
            match r.below(3) {
                0 => own.push(also(&mut d, around(b, 6.0), OUTSIDE)),
                1 => own.push(also(&mut d, around(b, -10.0), INSIDE)),
                _ => {}
            }
            tied.push(own);
        }
        if let Some(s) = d.sheets.last_mut() {
            s.stock.nest_lock = r.below(4) == 0;
        }
        let pick: Selection = match r.below(6) {
            0 => everything(&d),
            1 if tied.len() > 1 => [pocket, plug].into(),
            2 if tied.len() > 1 => tied[1].iter().copied().collect(),
            3 => [plate, pocket].into_iter().chain(others).collect(),
            _ => Selection::new(),
        };
        let grouped = (!pick.is_empty())
            .then(|| parts::make_part(&mut d, &pick, "Some"))
            .flatten();
        if let Some(inst) = grouped.filter(|_| pick.len() > 2 && r.below(2) == 0) {
            if let Some(open) = parts::edit_session(&d, inst) {
                d = open;
            }
        }
        let was = placed(&d);
        tied.iter_mut()
            .for_each(|t| t.retain(|id| was.contains_key(id)));
        let clear = (nest::CLEAR, FieldValue::Bool(r.below(3) != 0));
        for how in [THIS, ALL, MORE] {
            for step in [Some(still()), None] {
                let active = sheets::all(&d)[r.below(sheets::all(&d).len() as u64) as usize].id;
                let values = [fill(how)[0].clone(), clear.clone()];
                let turning = step.is_none();
                let values: Vec<_> = values.into_iter().chain(step).collect();
                let (made, doc) = run_with(&d, &values, active);
                let now = placed(doc.data());
                let size =
                    |ids: &[ObjectId], of: &std::collections::BTreeMap<ObjectId, Vec<[f64; 2]>>| {
                        let all: Vec<_> = ids.iter().flat_map(|id| of[id].clone()).collect();
                        let b = bbox(&all);
                        let (w, h) = (b[2] - b[0], b[3] - b[1]);
                        [w.min(h), w.max(h)]
                    };
                for ids in tied.iter().filter(|t| !t.is_empty()) {
                    let (a, b) = (size(ids, &was), size(ids, &now));
                    let same = (0..2).all(|k| (a[k] - b[k]).abs() < 1e-6);
                    assert!(same, "{seed} {how} turning {turning}: {a:?} {b:?}");
                    if turning {
                        continue;
                    }
                    let by = |id: &ObjectId| {
                        let (a, b) = (bbox(&was[id]), bbox(&now[id]));
                        [b[0] - a[0], b[1] - a[1]]
                    };
                    let first = by(&ids[0]);
                    for id in ids {
                        let near = (0..2).all(|k| (by(id)[k] - first[k]).abs() < 1e-6);
                        assert!(near, "{seed} {how}: {id} is left behind");
                    }
                }
                if fixed && was.contains_key(&plug) {
                    assert_eq!(was[&plug], now[&plug], "{seed} {how}");
                    stayed += usize::from(made.note_ids().contains(&STAYS));
                }
                moved += usize::from(was.get(&plate) != now.get(&plate));
                turned += usize::from(turning && !made.edits.is_empty());
            }
        }
    }
    assert!(
        moved > 200 && stayed > 200 && turned > 100,
        "{moved} {stayed} {turned}"
    );
}
