//! Where a plug's new sheet goes while a group is open: clear of everything the project has round that group.
use crate::plug_sheets::{cut_rect, doc, now, opened};
use patiocnc_core::commands;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::OperationId;
use patiocnc_core::model::{GridArray, Place, ProjectData, TabPt};
use patiocnc_core::opkind::OpKind;
use patiocnc_core::selection::Selection;
use patiocnc_core::sheets::{self, plug_stock, PlugPlace};
use patiocnc_core::{arrays, expand, parts, shapes};

/// A sheet made while a group is open gets room that is free in the whole project, so closing the group moves nothing: not a group with
/// the inlay and parts on both sheets either, nor a second new sheet or what sticks out of it.
#[test]
fn a_sheet_made_in_the_part_editor_stays_where_it_was_made() {
    let (mut d, inst, [pocket, plug]) = opened();
    let mut sub = parts::edit_session(&d, inst).unwrap();
    let own = plug_stock(&sub.stock);
    shapes::put_plug_on_sheet(&mut sub, pocket, plug, &PlugPlace::New(own)).unwrap();
    let at = sub.sheets[0].x;
    assert!(at > 330.0, "past the shape outside the group");
    // all of the group, with a part at each end of the new sheet
    let parts_there = [at - 2.0, at + 185.0].map(|x| cut_rect(&mut sub, plug, x, 5.0));
    let mut all: Selection = sub.loops.iter().map(|l| l.id).collect();
    all.extend(parts_there);
    parts::make_part(&mut sub, &all, "Inner").unwrap();

    // opened in turn, that group sees the same, and gets a third sheet
    let inner = sub.instances[0].id;
    let mut deeper = parts::edit_session(&sub, inner).unwrap();
    let pocket = [cut_rect(&mut deeper, pocket, 150.0, 80.0)].into();
    let mut deep = doc(deeper);
    commands::project::add_inlay(&mut deep, &pocket).unwrap();
    let mut deeper = deep.data().clone();
    let ops: Vec<OperationId> = deeper.ops.iter().map(|o| o.id).collect();
    let own = PlugPlace::New(plug_stock(&deeper.stock));
    shapes::put_plug_on_sheet(&mut deeper, ops[2], ops[3], &own).unwrap();
    assert_eq!(deeper.sheets.len(), 2);
    let want = now(&deeper);
    assert_eq!(want.len(), 3);
    assert!(parts::commit_session(&mut sub, inner, &deeper));
    assert_eq!((&sub.sheets, now(&sub)), (&deeper.sheets, want.clone()));
    assert!(parts::commit_session(&mut d, inst, &sub));
    assert_eq!((&d.sheets, now(&d)), (&deeper.sheets, want));
}

/// A group that is linked, in an opened group: its copies outside change with it, and a new sheet keeps off them as they are now, a plug
/// too, also in a group opened in that one and after an undo.
#[test]
fn a_sheet_made_in_the_part_editor_keeps_off_linked_copies_that_grew() {
    use commands::{groups, modify, parts as pc};
    let (mut d, _, [pocket, plug]) = opened();
    let mut out = d.ops[0].clone();
    (out.id, out.p.kind) = (OperationId::from_wire(50).unwrap(), OpKind::Outside);
    let cut = out.id;
    d.ops.push(out);
    d.oid = 50;
    let q = cut_rect(&mut d, cut, 20.0, 110.0);
    let q = parts::make_part(&mut d, &[q].into(), "Q").unwrap();
    let held = d.instances.iter().map(|i| i.id).collect();
    let mut m = doc(d);
    // the copy lies right of the shape where the next sheet would go
    groups::duplicate_linked(&mut m, &[q].into(), [320.0, 0.0]).unwrap();
    groups::group(&mut m, &held).unwrap();
    let outer = m.data().instances.iter().map(|i| i.id).max().unwrap();

    let mut p = m.session(parts::edit_session(m.data(), outer).unwrap());
    let mut s = p.session(parts::edit_session(p.data(), q).unwrap());
    let far = shapes::new_rect([170.0, 110.0], [180.0, 120.0], 0.0, Some(cut));
    modify::add_shape(&mut s, far).unwrap();
    pc::commit_session(&mut p, q, "Q", s.data()).unwrap();
    let place = |p: &ProjectData| {
        let mut p = p.clone();
        let own = PlugPlace::New(plug_stock(&p.stock));
        shapes::put_plug_on_sheet(&mut p, pocket, plug, &own).unwrap();
        p
    };
    let made = place(p.data());
    assert!(made.sheets[0].x > 500.0, "{}", made.sheets[0].x);
    // a group beside it, opened in the opened one, knows it as well
    let other = (p.data().instances.iter().find(|i| i.id != q)).unwrap().id;
    let deeper = parts::edit_session(p.data(), other).unwrap();
    assert_eq!(place(&deeper).sheets[0].x, made.sheets[0].x);

    let want = now(&made);
    let mut done = m.data().clone();
    assert!(parts::commit_session(&mut done, outer, &made));
    assert_eq!((&done.sheets, now(&done)), (&made.sheets, want));

    p.undo(Scope::All).unwrap();
    let x = place(p.data()).sheets[0].x;
    assert!(x > 350.0 && x < 500.0, "as it was: {x}");
}

/// The copies of a live array outside the opened group move apart as well when the group in it grows, and so do the other shapes in the
/// array: all of them are kept off, from a group opened deeper too.
#[test]
fn a_sheet_made_in_the_part_editor_keeps_off_an_array_that_grew() {
    use commands::{groups, modify, parts as pc};
    for (centres, wrap) in [(false, false), (true, false), (false, true)] {
        let (mut d, _, [pocket, plug]) = opened();
        let mut out = d.ops[0].clone();
        (out.id, out.p.kind) = (OperationId::from_wire(50).unwrap(), OpKind::Outside);
        let cut = out.id;
        d.ops.push(out);
        d.oid = 50;
        let q = cut_rect(&mut d, cut, 20.0, 110.0);
        let q = parts::make_part(&mut d, &[q].into(), "Q").unwrap();
        let beside = cut_rect(&mut d, cut, 340.0, 125.0);
        let held = d.instances.iter().map(|i| i.id).collect();
        let mut m = doc(d);
        groups::duplicate_linked(&mut m, &[q].into(), [320.0, 0.0]).unwrap();
        let last = |d: &ProjectData| d.instances.iter().map(|i| i.id).max().unwrap();
        let mut all: Selection = [last(m.data()), beside].into();
        if wrap {
            // in a group that the opened one does not know
            groups::group(&mut m, &all).unwrap();
            all = [last(m.data())].into();
        }
        groups::group(&mut m, &held).unwrap();
        let outer = last(m.data());
        let mut d = m.data().clone();
        let grid = GridArray {
            id: 0,
            cols: 4,
            rows: 1,
            sx: 20.0,
            sy: 0.0,
            centres,
            ..Default::default()
        };
        arrays::create_for(&mut d, &all, grid);
        let m = doc(d);

        let mut p = m.session(parts::edit_session(m.data(), outer).unwrap());
        let mut s = p.session(parts::edit_session(p.data(), q).unwrap());
        let far = shapes::new_rect([90.0, 110.0], [100.0, 120.0], 0.0, Some(cut));
        modify::add_shape(&mut s, far).unwrap();
        pc::commit_session(&mut p, q, "Q", s.data()).unwrap();
        let place = |p: &ProjectData| {
            let mut p = p.clone();
            let own = PlugPlace::New(plug_stock(&p.stock));
            shapes::put_plug_on_sheet(&mut p, pocket, plug, &own).unwrap();
            p
        };
        let made = place(p.data());
        let other = (p.data().instances.iter().find(|i| i.id != q)).unwrap().id;
        let deeper = parts::edit_session(p.data(), other).unwrap();
        assert_eq!(place(&deeper).sheets[0].x, made.sheets[0].x);

        let want = now(&made);
        let mut done = m.data().clone();
        assert!(parts::commit_session(&mut done, outer, &made));
        assert_eq!((&done.sheets, now(&done)), (&made.sheets, want));
        let [x0, _, x1, _] = sheets::all(&done)[1].rect();
        let right = (expand::for_cutting(&done).data.loops.iter())
            .filter(|l| l.ops.contains(&cut))
            .filter_map(shapes::bbox)
            .fold(0.0, |far: f64, b| far.max(b[2]));
        assert!(right < x0, "{right} {x0} {x1} {centres} {wrap}");
    }
}

/// Tabs and a chosen start on the linked group that grows: they keep their place on it, in the group and on its copies outside, and
/// the new sheet for the plug and Done say nothing of them.
#[test]
fn tabs_stay_on_a_linked_group_that_grew_beside_a_new_sheet() {
    use commands::{groups, modify, parts as pc};
    use patiocnc_core::shapes::places;
    for array in [false, true] {
        let (mut d, _, [pocket, plug]) = opened();
        let mut out = d.ops[0].clone();
        (out.id, out.p.kind) = (OperationId::from_wire(50).unwrap(), OpKind::Outside);
        let cut = out.id;
        d.ops.push(out);
        d.oid = 50;
        let shape = cut_rect(&mut d, cut, 20.0, 110.0);
        let l = d.loops.last_mut().unwrap();
        l.start = places::round(l, 0.6);
        let on = [0.1, 0.35, 0.85].map(|at| TabPt {
            s: shape,
            place: places::round(l, at).unwrap(),
        });
        let p = &mut d.ops.last_mut().unwrap().p;
        (p.tabs, p.tab_pts) = (true, Some(on.into()));
        let q = parts::make_part(&mut d, &[shape].into(), "Q").unwrap();
        let held = d.instances.iter().map(|i| i.id).collect();
        let mut m = doc(d);
        groups::duplicate_linked(&mut m, &[q].into(), [320.0, 0.0]).unwrap();
        let last = |d: &ProjectData| d.instances.iter().map(|i| i.id).max().unwrap();
        let copy = last(m.data());
        groups::group(&mut m, &held).unwrap();
        let outer = last(m.data());
        if array {
            let mut d = m.data().clone();
            let grid = GridArray {
                id: 0,
                cols: 3,
                rows: 1,
                sx: 20.0,
                sy: 0.0,
                ..Default::default()
            };
            arrays::create_for(&mut d, &[copy].into(), grid);
            m = doc(d);
        }

        // ten times as wide, and turned
        let mut p = m.session(parts::edit_session(m.data(), outer).unwrap());
        let mut s = p.session(parts::edit_session(p.data(), q).unwrap());
        let all: Selection = s.data().loops.iter().map(|l| l.id).collect();
        let b = shapes::bbox(&s.data().loops[0]).unwrap();
        groups::resize_unlinked(&mut s, &all, b, [b[0], b[1], b[0] + 100.0, b[3]]).unwrap();
        modify::mirror(&mut s, &all, true).unwrap();
        pc::commit_session(&mut p, q, "Q", s.data()).unwrap();
        let own = PlugPlace::New(plug_stock(&p.data().stock));
        commands::project::put_plug_on_sheet(&mut p, pocket, plug, &own).unwrap();
        let (sheets, want) = (p.data().sheets.clone(), now(p.data()));
        pc::commit_session(&mut m, outer, "", p.data()).unwrap();
        assert_eq!((&m.data().sheets, now(m.data())), (&sheets, want));
        for doc in [&mut s, &mut p, &mut m] {
            assert_eq!(doc.take_follow_note(), None, "{array}");
        }

        let d = m.data();
        let def = d.parts.iter().find(|p| p.name == "Q").unwrap();
        let l = &def.loops[0];
        let [x0, y0, x1, y1] = shapes::bbox(l).unwrap();
        // where they were on the small one, mirrored
        let share = |p: &Place| {
            let q = places::point_at(l, p).expect("on the outline").0;
            [(x1 - q[0]) / (x1 - x0), (q[1] - y0) / (y1 - y0)]
        };
        let start = share(&l.start.expect("a start"));
        let tabs: Vec<_> = def.tabs.iter().map(|t| share(&t.place)).collect();
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-3;
        assert!(near(start, [0.6, 1.0]), "{start:?}");
        assert!(tabs.len() == 3, "{tabs:?}");
        for want in [[0.4, 0.0], [1.0, 0.4], [0.0, 0.6]] {
            assert!(tabs.iter().any(|t| near(*t, want)), "{want:?} {tabs:?}");
        }
        // and the copies keep off the new sheet
        let x = d.sheets[0].x;
        let cut: Vec<_> = (expand::for_cutting(d).data.loops.iter())
            .filter(|l| l.ops.contains(&cut))
            .filter_map(shapes::bbox)
            .collect();
        assert_eq!(cut.len(), if array { 4 } else { 2 });
        assert!(cut.iter().all(|b| b[2] < x), "{x} {cut:?}");
    }
}
