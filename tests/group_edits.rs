//! An edit of a group loses nothing that is not said: taken apart with its tabs switched off or as the original of a live array, and
//! edited in the Part editor.
use super::group_order::sequence;
use patiocnc_core::commands::{groups, parts as commands, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{ObjectId, OperationId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::{
    arrays, checks, cut_order, expand, generate, load_project_with_report, parts, save_project,
};

const PROFILE: u64 = 1;

fn op() -> OperationId {
    OperationId::from_wire(PROFILE as i64).unwrap()
}

/// A profile through 12 mm of stock around each of the rectangles `at` (lower-left corner, 40 × 30 mm), with hand-placed tabs.
fn plates(at: &[[f64; 2]]) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h, d.stock.t) = (400.0, 250.0, 12.0);
    d.loops = (at.iter())
        .map(|&[x, y]| shapes::new_rect([x, y], [x + 40.0, y + 30.0], 0.0, None))
        .collect();
    patiocnc_core::ids::normalize(&mut d);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    shapes::add_operation(&mut d, &all, OpKind::Outside);
    let p = &mut d.ops[0].p;
    (p.depth, p.tabs, p.through) = (12.0, true, false);
    p.tab_pts = Some(vec![]);
    d
}

/// Puts two tabs on each shape: in the middle of its lower and upper side.
fn with_tabs(mut d: ProjectData) -> ProjectData {
    let ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
    let pts = d.ops[0].p.tab_pts.as_mut().unwrap();
    for s in ids {
        pts.extend([0.0, 1.0].map(|v| TabPt { s, u: 0.5, v }));
    }
    d
}

fn doc(d: ProjectData) -> Document {
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new())
}

fn edit<R>(doc: &mut Document, f: impl FnOnce(&mut ProjectData) -> R) -> R {
    scripted::run(doc, None, f).unwrap().value
}

fn group(doc: &mut Document, positions: &[usize]) -> ObjectId {
    let sel: Selection = positions.iter().map(|&k| doc.data().loops[k].id).collect();
    commands::make_part(doc, &sel).unwrap().value.unwrap()
}

fn one(id: ObjectId) -> Selection {
    [id].into_iter().collect()
}

/// What is cut: each outline with its operations, in any order.
fn cuts(d: &ProjectData) -> Vec<(Vec<i64>, Vec<OperationId>)> {
    let mut all: Vec<_> = (sequence(d).into_iter()).map(|l| (l.pts, l.ops)).collect();
    all.sort();
    all
}

fn program(d: &ProjectData) -> Vec<String> {
    generate(d, Units::Metric).unwrap().lines.clone()
}

/// The tabs in the project as it is cut.
fn tabs(d: &ProjectData) -> usize {
    expand::cutting(d).as_ref().ops[0]
        .p
        .tab_pts
        .as_ref()
        .map_or(0, Vec::len)
}

#[test]
fn hand_placed_tabs_stay_when_a_group_is_taken_apart_with_its_tabs_off() {
    let mut d = doc(with_tabs(plates(&[
        [20.0, 20.0],
        [100.0, 20.0],
        [20.0, 100.0],
    ])));
    let program_before = program(d.data());
    let g = group(&mut d, &[0, 1]);
    edit(&mut d, |d| d.ops[0].p.tabs = false);
    commands::break_into_shapes(&mut d, &one(g)).unwrap();
    edit(&mut d, |d| d.ops[0].p.tabs = true);
    assert_eq!(tabs(d.data()), 6);
    let after = program(d.data());
    assert_eq!(after.len(), program_before.len());
}

/// An operation that spaces its tabs evenly goes on doing so.
#[test]
fn taking_a_group_apart_places_no_tabs_by_hand() {
    let mut d = plates(&[[20.0, 20.0], [100.0, 20.0]]);
    d.ops[0].p.tab_pts = None;
    let mut d = doc(d);
    let g = group(&mut d, &[0, 1]);
    edit(&mut d, |d| {
        let s = d.parts[0].loops[0].id;
        d.parts[0].tabs.push(PartTabPt {
            op: op(),
            s,
            x: 0.0,
            y: 0.0,
        });
        d.ops[0].p.tabs = false;
    });
    commands::break_into_shapes(&mut d, &one(g)).unwrap();
    assert_eq!(d.data().ops[0].p.tab_pts, None);
}

fn found(d: &ProjectData) -> Vec<checks::Kind> {
    let out = generate(d, Units::Metric).unwrap();
    checks::run(d, &out).iter().map(|f| f.kind).collect()
}

/// A tab on one part does not hold another.
#[test]
fn each_part_that_is_cut_free_needs_a_tab() {
    use checks::Kind::{CutLoose, LooseOrder};
    let far = [[20.0, 20.0], [100.0, 20.0]];
    let mut d = with_tabs(plates(&far));
    d.machine = None;
    let loose = |d: &ProjectData| -> Vec<_> {
        let mut all = found(d);
        all.retain(|k| matches!(k, CutLoose | LooseOrder));
        all
    };
    assert_eq!(loose(&d), []);
    let second = d.loops[1].id;
    d.ops[0]
        .p
        .tab_pts
        .as_mut()
        .unwrap()
        .retain(|t| t.s != second);
    assert_eq!(loose(&d), [CutLoose]);
    // a hole that is cut afterwards is in a loose part only when it is in the one without tabs
    for (x, want) in [(30.0, vec![CutLoose]), (110.0, vec![CutLoose, LooseOrder])] {
        let mut d = d.clone();
        let mut hole = shapes::new_circle([x, 30.0], 5.0, None);
        hole.id = patiocnc_core::ids::fresh(&mut d);
        let hole_id = hole.id;
        d.loops.push(hole);
        shapes::add_operation(&mut d, &one(hole_id), OpKind::Pocket);
        assert_eq!(loose(&d), want, "{x}");
    }
    // two that the cutter cannot pass between are one part
    let mut near = with_tabs(plates(&[[20.0, 20.0], [61.0, 20.0]]));
    let second = near.loops[1].id;
    near.ops[0]
        .p
        .tab_pts
        .as_mut()
        .unwrap()
        .retain(|t| t.s != second);
    assert_eq!(loose(&near), []);
    // one that lies in the hole of another is a part of its own, and a hole in it is in that part
    let mut inside = with_tabs(plates(&[[20.0, 20.0]]));
    for r in [[25.0, 22.0, 55.0, 48.0], [36.0, 31.0, 44.0, 39.0]] {
        let mut l = shapes::new_rect([r[0], r[1]], [r[2], r[3]], 0.0, Some(op()));
        l.id = patiocnc_core::ids::fresh(&mut inside);
        inside.loops.push(l);
    }
    assert_eq!(loose(&inside), [CutLoose]);
    let mut hole = shapes::new_circle([40.0, 35.0], 1.5, None);
    hole.id = patiocnc_core::ids::fresh(&mut inside);
    let (hole_id, inner) = (hole.id, inside.loops[2].id);
    inside.loops.push(hole);
    shapes::add_operation(&mut inside, &one(hole_id), OpKind::Pocket);
    inside.ops[1].p.kind = OpKind::Online;
    assert_eq!(loose(&inside), [CutLoose, LooseOrder]);
    // a tab on it ties it to the ring around it, which is as loose as the frame around that
    let tab = |s| TabPt { s, u: 0.5, v: 0.0 };
    inside.ops[0].p.tab_pts = Some(vec![tab(inner)]);
    assert_eq!(loose(&inside), [CutLoose, LooseOrder]);
}

/// The parts of `d` that are cut free, as the warning counts them.
fn parts_free(d: &ProjectData) -> usize {
    let out = generate(d, Units::Metric).unwrap();
    let all = checks::run(d, &out);
    let mut said = all.iter().filter(|f| f.kind == checks::Kind::CutLoose);
    let Some(f) = said.next() else { return 0 };
    assert!(said.next().is_none(), "one warning for the operation");
    if f.msg.contains("cuts a part free") {
        return 1;
    }
    let words = f.msg.split_whitespace().skip_while(|w| *w != "cuts");
    words.skip(1).find_map(|w| w.parse().ok()).unwrap()
}

/// A frame, with a part in its opening: a tab holds what it is on only when the other side of the cut stays held.
#[test]
fn a_tab_on_the_edge_of_an_opening_does_not_hold_the_part() {
    let frame = [[20.0, 20.0, 120.0, 120.0], [40.0, 40.0, 100.0, 100.0]];
    let inner = [60.0, 60.0, 80.0, 80.0];
    // the shapes with a tab, and how many parts come loose: the frame alone, then with the part in its opening
    let alone: [(&[usize], usize); 3] = [(&[0], 0), (&[1], 1), (&[0, 1], 0)];
    let around: [(&[usize], usize); 7] = [
        (&[0], 1),
        (&[1], 2),
        (&[2], 2),
        (&[0, 1], 1),
        (&[0, 2], 1),
        (&[1, 2], 2),
        (&[0, 1, 2], 0),
    ];
    let cases = (alone.iter().map(|c| (2, c))).chain(around.iter().map(|c| (3, c)));
    for (n, (tabs, free)) in cases {
        // drawn either way round; loose, then in a group that is turned, mirrored and repeated
        for backwards in [false, true] {
            for (grouped, copies) in [(false, 1), (true, 1), (true, 2)] {
                let mut d = plates(&vec![[0.0, 0.0]; n]);
                (d.stock.w, d.stock.h) = (900.0, 900.0);
                d.machine = None;
                for (l, r) in d.loops.iter_mut().zip(frame.iter().chain([&inner])) {
                    let new = shapes::new_rect([r[0], r[1]], [r[2], r[3]], 0.0, Some(op()));
                    (l.pts, l.rc) = (new.pts, new.rc);
                    if backwards {
                        l.pts = l.pts.chunks(2).rev().flatten().copied().collect();
                    }
                }
                let on = |k: &usize| TabPt {
                    s: d.loops[*k].id,
                    u: 0.5,
                    v: 0.0,
                };
                let placed = tabs.iter().map(on).collect();
                d.ops[0].p.tab_pts = Some(placed);
                if grouped {
                    let all: Selection = d.loops.iter().map(|l| l.id).collect();
                    let g = parts::make_part(&mut d, &all, "").unwrap();
                    let i = &mut d.instances[0];
                    (i.rot_deg, i.mirror, i.x, i.y) = (37.0, true, 300.0, 400.0);
                    arrays::create_for(&mut d, &one(g), grid(copies, 1));
                }
                let what = format!("{n} {tabs:?} {backwards} {grouped} {copies}");
                assert_eq!(parts_free(&d), free * copies as usize, "{what}");
            }
        }
    }
}

/// Tabs spaced evenly are on every outline, so nothing comes loose but a part too small for one. An opening cut by an Inside profile
/// is not this profile's: the part is held by the tabs on its own edge.
#[test]
fn evenly_spaced_tabs_and_openings_of_another_operation_hold_the_part() {
    let mut d = plates(&[[20.0, 20.0], [100.0, 20.0]]);
    d.machine = None;
    let hole = shapes::new_rect([30.0, 30.0], [50.0, 40.0], 0.0, Some(op()));
    d.loops.push(hole);
    patiocnc_core::ids::normalize(&mut d);
    d.ops[0].p.tab_pts = None;
    assert_eq!(parts_free(&d), 0);
    let mut small = d.clone();
    small.loops[1] = shapes::new_rect([100.0, 20.0], [101.0, 21.0], 0.0, Some(op()));
    patiocnc_core::ids::normalize(&mut small);
    assert_eq!(parts_free(&small), 1);
    // the opening as an Inside profile, without tabs
    let id = d.loops[2].id;
    d.loops[2].ops.clear();
    shapes::add_operation(&mut d, &one(id), OpKind::Inside);
    for o in &mut d.ops {
        if o.p.kind == OpKind::Inside {
            (o.p.depth, o.p.tabs, o.p.through) = (12.0, false, false);
        }
    }
    let ends = |k: usize| TabPt {
        s: d.loops[k].id,
        u: 0.5,
        v: 0.0,
    };
    let placed = vec![ends(0), ends(1)];
    let outside = d.ops.iter_mut().find(|o| o.p.kind == OpKind::Outside);
    outside.unwrap().p.tab_pts = Some(placed);
    assert_eq!(parts_free(&d), 0);
}

fn grid(cols: u32, rows: u32) -> GridArray {
    GridArray {
        cols,
        rows,
        sx: 5.0,
        sy: 5.0,
        ..GridArray::default()
    }
}

#[test]
fn a_group_in_a_live_array_is_taken_apart_with_its_copies() {
    let turned = |deg: f64, mirror: bool, mir: bool| {
        let mut d = doc(with_tabs(plates(&[
            [20.0, 20.0],
            [70.0, 60.0],
            [20.0, 200.0],
        ])));
        let g = group(&mut d, &[0, 1]);
        edit(&mut d, |d| {
            (d.instances[0].rot_deg, d.instances[0].mirror) = (deg, mirror);
            let grid = GridArray {
                mir_col_x: mir,
                ..grid(3, 1)
            };
            arrays::create_for(d, &one(g), grid);
        });
        (d, g)
    };
    for deg in [0.0, 90.0, 33.0] {
        for (mirror, mir) in [(false, false), (true, false), (false, true), (true, true)] {
            let what = format!("{deg} {mirror} {mir}");
            let (mut d, g) = turned(deg, mirror, mir);
            let before = d.data().clone();
            assert_eq!(cuts(&before).len(), 7, "{what}");
            commands::break_into_shapes(&mut d, &one(g)).unwrap();
            assert!(d.data().instances.is_empty(), "{what}");
            assert!(cuts(d.data()) == cuts(&before), "{what}");
            assert_eq!(tabs(d.data()), tabs(&before), "{what}");
            if (deg, mirror, mir) == (0.0, false, false) {
                // the loose shapes are the originals now, as when an older version ungrouped them
                assert_eq!(d.data().arrays.len(), 1);
                assert_eq!(d.data().loops.len(), 3);
                assert!(program(d.data()) == program(&before));
                assert_eq!(d.take_follow_note(), None);
            }
            // when they cannot be, that is said
            let separate = d.data().arrays.is_empty();
            assert_eq!(d.data().loops.len(), if separate { 7 } else { 3 }, "{what}");
            assert_eq!(d.take_follow_note().is_some(), separate, "{what}");
            d.undo(Scope::All).unwrap();
            assert!(d.data().instances == before.instances && d.data().arrays == before.arrays);
            assert_eq!(d.data().loops, before.loops);
        }
    }
}

/// What Make Part and Break into shapes leave in a live array is an original of it, which the Array command does not repeat again;
/// what they take out of one is free, copies included.
#[test]
fn array_agrees_on_what_is_still_in_a_live_array() {
    for grouped in [false, true] {
        for ends in [false, true] {
            let mut d = doc(with_tabs(plates(&[[20.0, 20.0], [70.0, 60.0]])));
            let before: Selection = if grouped {
                one(group(&mut d, &[0, 1]))
            } else {
                d.data().loops.iter().map(|l| l.id).collect()
            };
            // half of 1/1000 mm between the copies of a group ends the array, and so does a shape that is not in it
            let sx = if grouped && ends { 5.0005 } else { 5.0 };
            let first = d.data().loops.first().map(|l| l.id);
            let originals = match first {
                Some(id) if ends => one(id),
                _ => before.clone(),
            };
            let layout = GridArray { sx, ..grid(3, 1) };
            groups::array(&mut d, &originals, layout.clone()).unwrap();
            let what = format!("{grouped} {ends}");
            assert_eq!(
                cuts(d.data()).len(),
                if ends && !grouped { 4 } else { 6 },
                "{what}"
            );
            if grouped {
                commands::break_into_shapes(&mut d, &before).unwrap();
            } else {
                commands::make_part(&mut d, &before).unwrap();
            }
            assert_eq!(d.data().arrays.is_empty(), ends, "{what}");
            let shapes = d.data().loops.iter().map(|l| l.id);
            let groups = d.data().instances.iter().map(|i| i.id);
            for id in shapes.chain(groups).collect::<Vec<_>>() {
                let again = groups::array(&mut d, &one(id), layout.clone());
                assert_eq!(again.is_ok(), ends, "{what}: {again:?}");
                if ends {
                    d.undo(Scope::All).unwrap();
                }
            }
        }
    }
}

/// The copies of a turned or mirrored group can round otherwise than those of the loose shapes. Then the array is not kept, in
/// either direction, so nothing is cut 1/1000 mm away, and that is said.
#[test]
fn an_array_whose_copies_would_round_otherwise_is_not_kept() {
    for (deg, mirror, mir) in [(33.0, false, false), (0.0, true, true), (147.3, true, true)] {
        // a gap no coordinate can hold: half of 1/1000 mm
        for (sx, ends) in [(5.0, false), (5.0005, true)] {
            let what = format!("{deg} {mirror} {mir} {sx}");
            let mut d = doc(with_tabs(plates(&[[20.0, 20.0], [70.0, 60.0]])));
            let g = group(&mut d, &[0, 1]);
            edit(&mut d, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (deg, mirror);
                let grid = GridArray {
                    mir_col_x: mir,
                    sx,
                    ..grid(3, 1)
                };
                arrays::create_for(d, &one(g), grid);
            });
            let before = d.data().clone();
            commands::break_into_shapes(&mut d, &one(g)).unwrap();
            assert!(cuts(d.data()) == cuts(&before), "{what}");
            assert_eq!(d.data().arrays.is_empty(), ends, "{what}");
            assert_eq!(d.data().loops.len(), if ends { 6 } else { 2 }, "{what}");
            assert_eq!(d.take_follow_note().is_some(), ends, "{what}");
        }
    }
}

/// An inlay in a live array is refused in a group as on loose shapes: taking the group apart leaves the array and the refusal as they
/// were, and flattening it then frees the inlay.
#[test]
fn an_inlay_in_a_live_array_stays_refused_when_its_group_is_taken_apart() {
    let mut d = plates(&[[20.0, 20.0]]);
    d.ops.clear();
    d.loops[0].ops.clear();
    let id = d.loops[0].id;
    shapes::add_operation(&mut d, &one(id), OpKind::Inlay);
    d.loops.truncate(1);
    d.groups.clear();
    let mut d = doc(d);
    let g = group(&mut d, &[0]);
    edit(&mut d, |d| {
        arrays::create_for(d, &one(g), grid(2, 1));
    });
    let before = d.data().clone();
    let refused = generate(&before, Units::Metric).unwrap_err();
    assert!(refused.contains("flatten the array first"), "{refused}");
    commands::break_into_shapes(&mut d, &one(g)).unwrap();
    assert!(cuts(d.data()) == cuts(&before));
    assert_eq!(generate(d.data(), Units::Metric).unwrap_err(), refused);
    let array = d.data().arrays[0].id;
    edit(&mut d, |d| {
        arrays::flatten(d, array);
    });
    assert_eq!(d.data().loops.len(), 2);
    program(d.data());
}

/// The other originals of the array stay in it.
#[test]
fn one_of_the_groups_in_a_live_array_is_taken_apart() {
    for skip in [false, true] {
        let mut d = doc(plates(&[[20.0, 20.0], [70.0, 60.0], [20.0, 100.0]]));
        let (a, b) = (group(&mut d, &[0]), group(&mut d, &[0]));
        let loose = d.data().loops[0].id;
        edit(&mut d, |d| {
            let sel = [a, b, loose].into_iter().collect();
            arrays::create_for(d, &sel, grid(2, 2));
            d.instances[1].skip = skip;
        });
        let before = cuts(d.data());
        assert_eq!(before.len(), if skip { 8 } else { 12 });
        commands::break_into_shapes(&mut d, &one(a)).unwrap();
        assert!(cuts(d.data()) == before);
        // with an original that is not cut the order would change, so its copies are groups of their own, and that is said
        assert_eq!(d.data().arrays.is_empty(), skip);
        assert_eq!(d.data().instances.len(), if skip { 4 } else { 1 });
        assert_eq!(d.take_follow_note().is_some(), skip);
    }
}

/// Make Part on originals of a live array: the copies stay, in the array when the same is cut, else as shapes, and that is said.
#[test]
fn shapes_in_a_live_array_become_a_part_with_their_copies() {
    // which shapes are originals, which go into the Part, and whether the array is still there after it
    let cases: [(&[usize], &[usize], bool); 6] = [
        (&[0], &[0], true),
        (&[0, 1, 2], &[0, 1, 2], true),
        (&[0, 1, 2], &[2], true),
        (&[0, 1, 2], &[0], true),
        (&[0], &[0, 1], false),
        (&[0, 1], &[1, 2], false),
    ];
    for (originals, sel, live) in cases {
        for mir in [false, true] {
            let what = format!("{originals:?} {sel:?} {mir}");
            let mut d = doc(with_tabs(plates(&[
                [20.0, 20.0],
                [70.0, 60.0],
                [20.0, 100.0],
            ])));
            edit(&mut d, |d| {
                let ids: Selection = originals.iter().map(|&k| d.loops[k].id).collect();
                let grid = GridArray {
                    mir_col_x: mir,
                    ..grid(2, 1)
                };
                arrays::create_for(d, &ids, grid);
            });
            let before = d.data().clone();
            assert_eq!(cuts(&before).len(), 3 + originals.len(), "{what}");
            group(&mut d, sel);
            assert!(cuts(d.data()) == cuts(&before), "{what}");
            assert_eq!(tabs(d.data()), tabs(&before), "{what}");
            assert_eq!(d.data().arrays.len(), usize::from(live), "{what}");
            let loose = if live { 3 } else { 3 + originals.len() } - sel.len();
            assert_eq!(d.data().loops.len(), loose, "{what}");
            let note = d.take_follow_note();
            assert_eq!(
                note.is_some_and(|n| n.contains("live array")),
                !live,
                "{what}"
            );
            if originals.len() == 3 && sel.len() == 3 {
                assert!(sequence(d.data()) == sequence(&before), "{what}");
            }
            d.undo(Scope::All).unwrap();
            assert_eq!(
                (&d.data().loops, &d.data().arrays),
                (&before.loops, &before.arrays)
            );
        }
    }
}

/// Opens group `g` as the Part editor does, runs `f` on it and presses Done.
fn in_editor(d: &mut Document, g: ObjectId, f: impl FnOnce(&mut Document)) -> ProjectData {
    let mut session = d.session(parts::edit_session(d.data(), g).unwrap());
    f(&mut session);
    let sub = session.data().clone();
    assert!(commands::commit_session(d, g, "Group", &sub).unwrap().value);
    sub
}

/// The group's shapes as the editor had them, among those cut.
fn has_all(d: &ProjectData, sub: &ProjectData, what: &str) {
    let all = cuts(d);
    for c in cuts(sub) {
        assert!(all.contains(&c), "{what}: {c:?} is gone");
    }
}

fn plates_in_a_group() -> (Document, ObjectId) {
    let mut d = doc(with_tabs(plates(&[
        [20.0, 20.0],
        [100.0, 20.0],
        [180.0, 20.0],
        [20.0, 160.0],
    ])));
    let g = group(&mut d, &[0, 1, 2]);
    (d, g)
}

#[test]
fn a_group_made_in_the_part_editor_is_a_group_in_the_group() {
    for (deg, mirror) in [(0.0, false), (90.0, true), (180.0, false), (270.0, true)] {
        for all in [false, true] {
            let what = format!("{deg} {mirror} {all}");
            let (mut d, g) = plates_in_a_group();
            edit(&mut d, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (deg, mirror);
            });
            let before = d.data().clone();
            let sub = in_editor(&mut d, g, |s| {
                let which: &[usize] = if all { &[0, 1, 2] } else { &[1, 2] };
                let inner = group(s, which);
                assert!(cuts(s.data()).len() == 3);
                // one in the other, and another copy that is turned and not cut
                if !all {
                    edit(s, |d| {
                        let two = parts::duplicate_instance(d, inner, 0.0, 60.0).unwrap();
                        parts::rotate_instances(d, &one(two), [100.0, 100.0], 90.0);
                        d.instances[1].skip = true;
                        d.instances[1].name = "Spare".into();
                    });
                }
            });
            assert!(cuts(d.data()) == cuts(&before), "{what}");
            has_all(d.data(), &sub, &what);
            let nested = &parts::part_of(d.data(), &d.data().instances[0])
                .unwrap()
                .children;
            assert_eq!(nested.len(), if all { 1 } else { 2 }, "{what}");
            assert!(all || nested[1].skip && nested[1].name == "Spare", "{what}");
            assert_eq!(tabs(d.data()), 8, "{what}");
            assert!(sequence(d.data()) == sequence(&before), "{what}: the order");
            // one step
            d.undo(Scope::All).unwrap();
            assert_eq!(
                (&d.data().parts, &d.data().loops),
                (&before.parts, &before.loops)
            );
            d.redo(Scope::All).unwrap();
            assert!(cuts(d.data()) == cuts(&before), "{what}");
            // saved and opened
            let text = save_project(d.file()).unwrap();
            let again = load_project_with_report(&text).unwrap().0;
            assert!(sequence(&again.data) == sequence(d.data()), "{what}");
            // edited again, the groups in it stay
            in_editor(&mut d, g, |s| {
                edit(s, |d| d.notes = "again".into());
            });
            assert!(cuts(d.data()) == cuts(&before), "{what}");
        }
    }
}

/// Turned by any angle, what goes into a group there stays in its place but for a rounding, in every copy.
#[test]
fn a_group_made_in_a_turned_part_moves_nothing() {
    for (k, mirror) in (0..40).map(|k| (k, k % 2 == 0)) {
        let (mut d, g) = plates_in_a_group();
        edit(&mut d, |d| {
            (d.instances[0].rot_deg, d.instances[0].mirror) = (f64::from(k) * 9.13, mirror);
            d.instances[0].x += f64::from(k) * 0.3337;
            let two = parts::duplicate_instance(d, g, 0.0, 90.0).unwrap();
            parts::rotate_instances(d, &one(two), [100.0, 100.0], 17.0);
        });
        let before = sequence(d.data());
        in_editor(&mut d, g, |s| {
            // in the order they were cut, which the project then keeps
            edit(s, |d| {
                let order = cut_order::explicit(d);
                let sel: Selection = [d.loops[0].id, d.loops[2].id].into();
                parts::make_part(d, &sel, "").unwrap();
                cut_order::record(d, order);
            });
        });
        let after = sequence(d.data());
        assert_eq!(before.len(), after.len());
        let same = |a: &LoopData, b: &LoopData| {
            let near = |(p, q): (&i64, &i64)| p.abs_diff(*q) <= 2;
            (a.pts.len(), &a.ops) == (b.pts.len(), &b.ops) && a.pts.iter().zip(&b.pts).all(near)
        };
        // the loose shape and the group are cut in the order they were, its copy has the shapes of its groups last
        for (a, b) in before.iter().zip(&after).take(4) {
            assert!(same(a, b), "{k}");
        }
        assert!(
            before.iter().all(|a| after.iter().any(|b| same(a, b))),
            "{k}"
        );
    }
}

/// A group holds no live array: its copies become shapes in the group, and that is said.
#[test]
fn a_live_array_made_in_the_part_editor_keeps_its_copies() {
    let (mut d, g) = plates_in_a_group();
    let sub = in_editor(&mut d, g, |s| {
        let (a, b) = (s.data().loops[0].id, s.data().loops[1].id);
        let inner = commands::make_part(s, &one(b)).unwrap().value.unwrap();
        edit(s, |d| {
            arrays::create_for(d, &one(a), grid(1, 3));
            arrays::create_for(d, &one(inner), grid(1, 2));
        });
    });
    assert_eq!(cuts(&sub).len(), 6);
    has_all(d.data(), &sub, "array");
    assert_eq!(cuts(d.data()).len(), 7);
    assert_eq!(tabs(d.data()), 14);
    let note = d.take_follow_note().unwrap();
    assert!(note.contains("live array"), "{note}");
    d.undo(Scope::All).unwrap();
    assert_eq!(cuts(d.data()).len(), 4);
}

/// What the editor shows of the project around the group is the project's.
#[test]
fn what_the_part_editor_changes_of_the_project_stays_changed() {
    let (mut d, g) = plates_in_a_group();
    let before = d.data().clone();
    in_editor(&mut d, g, |s| {
        edit(s, |d| {
            (d.stock.w, d.stock.t) = (500.0, 15.0);
            d.job.wcs = 2;
            d.tools[0].name = "Changed".into();
            d.notes = "Kept".into();
            d.clamps.push(Clamp {
                x: 1.0,
                y: 1.0,
                w: 20.0,
                h: 10.0,
                height: 20.0,
            });
            d.hidden_ops = vec![op()];
            d.machine = None;
        });
    });
    let now = d.data();
    assert_eq!((now.stock.w, now.stock.t), (500.0, 15.0));
    assert_eq!(now.tools[0].name, "Changed");
    assert_eq!((now.notes.as_str(), now.job.wcs), ("Kept", 2));
    assert_eq!(now.clamps.len(), 1);
    assert_eq!(now.hidden_ops, [op()]);
    assert_eq!(now.loops, before.loops);
    d.undo(Scope::All).unwrap();
    assert_eq!(d.data().stock, before.stock);
    assert_eq!(d.data().tools, before.tools);
}

/// A tile that fits its field exactly does not fit it where another copy is, off by a rounding. That copy keeps it, unlinked.
#[test]
fn deleting_the_first_copy_leaves_the_other_one_cuttable() {
    use patiocnc_core::shapes::tile_fill::{EdgeTreatment, Pattern, TileFill};
    let (mut unlinked, mut kept) = (0, 0);
    for k in 0..24 {
        let mut d = shapes::blank_project().data;
        (d.stock.w, d.stock.h) = (400.0, 400.0);
        let inch = 25.4 / 16.0;
        let at = [inch * f64::from(k), inch * f64::from(k % 5)];
        let r = |x0: f64, y0: f64, x1: f64, y1: f64| {
            shapes::new_rect(
                [at[0] + x0 * inch, at[1] + y0 * inch],
                [at[0] + x1 * inch, at[1] + y1 * inch],
                0.0,
                None,
            )
        };
        d.loops = vec![r(0.0, 0.0, 8.0, 8.0), r(20.0, 0.0, 28.0, 8.0)];
        patiocnc_core::ids::normalize(&mut d);
        let (field, tile) = (d.loops[0].id, d.loops[1].id);
        let b = shapes::bbox(&d.loops[1]).unwrap();
        let fill = TileFill {
            boundary: field,
            keep_outs: vec![],
            pattern: Pattern::Custom {
                shapes: vec![tile],
                origin_mm: [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0],
                size_mm: [40.0, 40.0],
            },
            offset_mm: [0.0, 0.0],
            rotation_deg: 0.0,
            edges: EdgeTreatment::WholeShapes,
        };
        let Ok(made) = linked::put(&mut d, None, Feature::Tile { fill }, None) else {
            continue; // the rounding of its corners made it too large already
        };
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(&mut d, &made, OpKind::Online);
        let mut d = doc(d);
        let positions: Vec<usize> = (0..all.len()).collect();
        let first = group(&mut d, &positions);
        for j in 1..12 {
            let mut d = doc(d.data().clone());
            let second = edit(&mut d, |d| {
                parts::duplicate_instance(
                    d,
                    first,
                    inch * f64::from(j) + 100.0,
                    inch * f64::from(j),
                )
                .unwrap()
            });
            if let Err(e) = generate(d.data(), Units::Metric) {
                eprintln!("gen {k} {j}: {e}");
                continue;
            }
            let was = cuts(d.data());
            let mine: Vec<_> = was[was.len() / 2..].to_vec();
            d.take_follow_note();
            edit(&mut d, |d| {
                parts::delete_instances(d, &one(first));
            });
            let what = format!("{k} {j}");
            assert_eq!(d.data().instances[0].id, second);
            assert!(cuts(d.data()) == mine, "{what}");
            assert_eq!(linked::check_cutting(d.data()), Ok(()), "{what}");
            let lost = d.data().parts[0].groups.iter().all(|g| g.linked.is_none());
            assert_eq!(d.take_follow_note().is_some(), lost, "{what}");
            unlinked += usize::from(lost);
            kept += usize::from(!lost);
        }
    }
    assert!(unlinked > 0 && kept > 0, "{unlinked} {kept}");
}

/// What the editor left alone keeps its exact values, also in a turned Part with hand-placed tabs: which operation is active is all
/// that changes here, and it makes no step.
#[test]
fn choosing_an_operation_in_the_editor_leaves_a_turned_part_as_it_is() {
    for (turned, mirror) in [(33.0, false), (147.3, true)] {
        let mut d = doc(with_tabs(plates(&[[20.0, 20.0], [70.0, 60.0]])));
        let g = group(&mut d, &[0, 1]);
        edit(&mut d, |d| {
            let i = &mut d.instances[0];
            (i.rot_deg, i.mirror, i.x) = (turned, mirror, 77.31);
        });
        let (before, steps) = (d.data().clone(), d.history().undo_len());
        assert!(!before.parts[0].tabs.is_empty());
        let mut session = parts::edit_session(d.data(), g).unwrap();
        session.act = session
            .ops
            .last()
            .map(|o| o.id)
            .filter(|id| before.act != Some(*id));
        assert_ne!(session.act, before.act);
        commands::commit_session(&mut d, g, "", &session).unwrap();
        assert_eq!(d.data().parts, before.parts);
        assert_eq!(d.data().act, session.act);
        assert_eq!(d.history().undo_len(), steps);
    }
}
