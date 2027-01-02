//! A set that lies beside the sheets until a step brings it on one of another thickness.
use super::combined::{linked, offset, text};
use super::*;
use patiocnc_core::commands::generate;
use patiocnc_core::ids::OperationId;
use patiocnc_core::surface;

/// The set of [`held`] right of the first sheet, which is `t` thick and ends at 400 mm; the other one begins at 1400 mm.
fn beside(set: Set, k: usize, t: f64) -> ProjectData {
    let mut d = held(set, k);
    d.loops.retain(|l| l.name != PARTNER);
    d.tools = patiocnc_core::setup::starter_tools(Default::default());
    (d.stock.w, d.stock.t) = (400.0, t);
    d.sheets.truncate(1);
    d.sheets[0].x = 1400.0;
    let b = shapes::bbox_many(d.loops.iter()).unwrap();
    for l in &mut d.loops {
        shapes::translate(l, 450.0 - b[0], 20.0 - b[1]);
    }
    let m = d.machine.get_or_insert_with(Default::default);
    (m.x, m.y) = (1390.0, d.stock.h);
    d
}

/// The project without the operation that surfaces and its rectangle.
fn without_surfacing(d: &ProjectData, ops: &[OperationId]) -> ProjectData {
    let mut d = d.clone();
    d.ops.retain(|o| ops.contains(&o.id));
    d.loops.retain(|l| l.ops.iter().all(|o| ops.contains(o)));
    d
}

#[test]
fn surfacing_the_work_area_keeps_the_places_of_a_set_it_moves() {
    for set in [Set::Box, Set::Divided, Set::Fingers, Set::Fitted] {
        // (the one with a divider does not fit 15 mm)
        let to = if set == Set::Divided { 9.0 } else { 15.0 };
        for (k, t) in (0..4).flat_map(|k| [10.0, to].map(|t| (k, t))) {
            let what = format!("{set:?} {k} to {t} mm");
            let d = beside(set, k, t);
            let ops: Vec<OperationId> = d.ops.iter().map(|o| o.id).collect();
            let was = thicknesses(&d);
            // the sheet alone gets that size
            let mut want = doc(d.clone());
            let w = Stock {
                w: 1390.0,
                ..d.stock.clone()
            };
            cmd::set_stock(&mut want, ObjectId::NONE, w).unwrap();
            let said = want.take_follow_note();
            assert_ne!(thicknesses(want.data()), was, "{what}: made again");

            let mut now = doc(d.clone());
            let tool = surface::suggest_tool(&d.tools).unwrap();
            let spec = surface::defaults(tool, false);
            let done = generate::add_surfacing(&mut now, &spec, true).unwrap();
            assert!(done.value.is_ok(), "{what}");
            same(want.data(), &without_surfacing(now.data(), &ops), &what);
            assert_eq!(now.take_follow_note(), said, "{what}");
            now.undo(Scope::All).unwrap();
            same(&d, now.data(), &what);
        }
    }
}

/// A text that was moved by hand does not follow the linked outline it was set along any more when that gets other settings.
#[test]
fn a_text_that_lets_go_of_a_linked_outline_says_so() {
    for by_hand in [false, true] {
        let mut d = blank(board(500.0, 400.0, 6.0));
        d.loops.push(rect(100.0, 100.0, 120.0, 80.0));
        ids::normalize(&mut d);
        let source = d.loops[0].id;
        let mut doc = doc(d);
        let made = linked(&mut doc, offset(source));
        text(&mut doc, made);
        let letter = |d: &Document| d.data().loops.last().unwrap().clone();
        if by_hand {
            let id = letter(&doc).id;
            commands::translate_selection(&mut doc, &[id].into(), 3.0, 5.0).unwrap();
        }
        doc.take_follow_note();
        let was = letter(&doc);
        let groups = &doc.data().groups;
        let g = groups.iter().find(|g| g.linked.is_some()).unwrap().id;
        let offset = LinkedOffset {
            source,
            distance_mm: 9.0,
            side: OffsetSide::Outside,
        };
        let done = commands::linked::put(&mut doc, Some(g), Feature::Offset { offset }, None);
        done.unwrap().value.unwrap();
        let note = doc.take_follow_note();
        let says = note.is_some_and(|n| n.contains("no longer follows the shape"));
        assert_eq!((says, letter(&doc) == was), (by_hand, by_hand));
    }
}
