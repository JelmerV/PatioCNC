use super::*;
use crate::model::{GridArray, PartDef, PartInstance};
use crate::selection::Selection;
use crate::{expand, nesting, parts, shapes};

/// `n` rectangles in a row, ids from 1, each named after its id.
fn row(n: u64) -> ProjectData {
    let mut d = shapes::blank_project().data;
    d.loops.clear();
    for i in 1..=n {
        let x = i as f64 * 20.0;
        let mut l = shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, None);
        l.id = ObjectId::from_wire(i);
        l.name = i.to_string();
        d.loops.push(l);
    }
    d.sid = n;
    d
}

/// The names of the shapes in cutting order.
fn cut(d: &ProjectData) -> String {
    let e = expand::cutting(d);
    let names: Vec<&str> = e.loops.iter().map(|l| l.name.as_str()).collect();
    names.join(" ")
}

fn sel(ids: &[u64]) -> Selection {
    ids.iter().map(|&i| ObjectId::from_wire(i)).collect()
}

fn group(d: &mut ProjectData, ids: &[u64]) -> ObjectId {
    let order = explicit(d);
    let g = parts::make_part(d, &sel(ids), "").unwrap();
    record(d, order);
    g
}

/// Puts the instances `held` into a new group without shapes.
fn nest(d: &mut ProjectData, held: &[ObjectId]) -> ObjectId {
    let order = explicit(d);
    let (inside, outside) = std::mem::take(&mut d.instances)
        .into_iter()
        .partition(|i| held.contains(&i.id));
    d.instances = outside;
    let (part, top) = (
        ObjectId::from_wire(d.sid + 1),
        ObjectId::from_wire(d.sid + 2),
    );
    d.sid += 2;
    d.parts.push(PartDef {
        id: part,
        children: inside,
        ..PartDef::default()
    });
    d.instances.push(PartInstance {
        id: top,
        part,
        ..PartInstance::default()
    });
    record(d, order);
    nesting::check(d).unwrap();
    top
}

#[test]
fn grouping_and_nesting_keep_the_order_and_ungrouping_restores_the_project_order() {
    let mut d = row(6);
    let a = group(&mut d, &[2, 5]);
    assert_eq!(cut(&d), "1 2 3 4 5 6");
    let b = group(&mut d, &[3, 6]);
    assert_eq!(cut(&d), "1 2 3 4 5 6");
    let n = nest(&mut d, &[a, b]);
    assert_eq!(cut(&d), "1 2 3 4 5 6");
    // without the key the groups come last
    let mut bare = d.clone();
    bare.cut_order.clear();
    assert_eq!(cut(&bare), "1 4 2 5 3 6");
    parts::break_into_shapes(&mut d, n);
    let names: Vec<&str> = d.loops.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names.join(" "), "1 2 3 4 5 6");
    assert!(d.cut_order.is_empty() && d.parts.is_empty());
}

#[test]
fn a_group_of_the_last_shapes_needs_no_key() {
    let mut d = row(4);
    group(&mut d, &[3, 4]);
    assert!(d.cut_order.is_empty(), "{:?}", d.cut_order);
    assert_eq!(cut(&d), "1 2 3 4");
}

#[test]
fn copies_stay_in_the_default_order() {
    let mut d = row(4);
    let g = group(&mut d, &[2]);
    let copy = parts::duplicate_instance(&mut d, g, 0.0, 50.0).unwrap();
    assert_eq!(cut(&d), "1 2 3 4 2");
    // the copy made unique, and the original made unique: neither moves
    let mut one = d.clone();
    parts::make_unique(&mut one, &[copy].into_iter().collect()).unwrap();
    assert_eq!(cut(&one), "1 2 3 4 2");
    let mut two = d.clone();
    parts::make_unique(&mut two, &[g].into_iter().collect()).unwrap();
    assert_eq!(cut(&two), "1 2 3 4 2");
    let e = expand::cutting(&two);
    assert!(e.loops[1].pts[1] < e.loops[4].pts[1], "the original first");
    // breaking the copy leaves the original where it is
    parts::break_into_shapes(&mut d, copy);
    assert_eq!(cut(&d), "1 2 3 4 2");
}

/// Another placement comes where it came, but in it the shapes are cut in the order of the first one, however that is said; and taking
/// one of them apart leaves it so.
#[test]
fn a_linked_copy_is_cut_in_the_order_of_the_first() {
    let lows = |d: &ProjectData| -> Vec<i64> {
        let e = expand::cutting(d);
        e.loops.iter().map(|l| l.pts[1] / 50_000).collect()
    };
    // 1, then the group, which has in it a group of 4, or of 2 and 4
    for (held, own, bare) in [
        (&[4][..], &[2, 3, 5][..], "1 2 3 5 4 2 3 5 4 2 3 5 4"),
        (&[2, 4], &[3, 5], "1 3 5 2 4 3 5 2 4 3 5 2 4"),
    ] {
        let mut d = row(5);
        let inner = group(&mut d, held);
        let outer = group(&mut d, own);
        let order = explicit(&d);
        let at = d.instances.iter().position(|i| i.id == inner).unwrap();
        let nested = d.instances.remove(at);
        let p = d.instances[0].part;
        d.parts.iter_mut().find(|q| q.id == p).unwrap().children = vec![nested];
        record(&mut d, order);
        assert_eq!(cut(&d), "1 2 3 4 5");
        let copy = parts::duplicate_instance(&mut d, outer, 0.0, 50.0).unwrap();
        let far = parts::duplicate_instance(&mut d, copy, 0.0, 50.0).unwrap();
        let was = (cut(&d), lows(&d));
        assert_eq!(was.0, "1 2 3 4 5 2 3 4 5 2 3 4 5");
        assert_eq!(was.1, [0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2]);
        for which in [outer, copy, far] {
            let mut b = d.clone();
            assert_eq!(parts::break_into_shapes(&mut b, which).len(), 4);
            // the loose shapes keep their place: the key names what is cut before them
            assert_eq!((cut(&b), lows(&b)), was, "{which:?}");
            let key = b.cut_order.clone();
            tidy(&mut b);
            assert_eq!(b.cut_order, key);
            let mut u = d.clone();
            parts::make_unique(&mut u, &[which].into()).unwrap();
            if held.len() == 1 {
                assert_eq!((cut(&u), lows(&u)), was, "{which:?}");
            } else {
                // the group in it stays a linked copy, so the key can name its shapes in one of the two only: the first placement
                // stays as it was, and in the other definition that group is cut whole
                assert_eq!(cut(&u)[..9], was.0[..9], "{which:?}");
                assert_eq!(lows(&u), was.1);
            }
        }
        // without the key, each is cut as ever: its own shapes, then the group in it
        d.cut_order.clear();
        assert_eq!(cut(&d), bare);
    }
}

/// Two loose shapes, and between them a linked group: 1 (2 3 4) 5, with 2 and 4 in a group in it. The second one comes last.
fn linked() -> (ProjectData, [ObjectId; 2]) {
    let mut d = row(5);
    let inner = group(&mut d, &[2, 4]);
    let outer = nest(&mut d, &[inner]);
    let order = explicit(&d);
    let at = d.loops.iter().position(|l| l.name == "3").unwrap();
    let three = d.loops.remove(at);
    let p = d.instances[0].part;
    d.parts.iter_mut().find(|q| q.id == p).unwrap().loops = vec![three];
    record(&mut d, order);
    let copy = parts::duplicate_instance(&mut d, outer, 0.0, 50.0).unwrap();
    assert_eq!(cut(&d), "1 2 3 4 5 2 3 4");
    (d, [outer, copy])
}

/// Deleting the placement the key names shapes by leaves the others where they were, in their order.
#[test]
fn deleting_the_first_placement_moves_nothing() {
    let (mut d, [first, second]) = linked();
    let third = parts::duplicate_instance(&mut d, second, 0.0, 50.0).unwrap();
    for (gone, left) in [
        (vec![first], "1 5 2 3 4 2 3 4"),
        (vec![first, second], "1 5 2 3 4"),
        (vec![second], "1 2 3 4 5 2 3 4"),
        (vec![third], "1 2 3 4 5 2 3 4"),
    ] {
        let mut d = d.clone();
        assert!(parts::delete_instances(&mut d, &gone.into_iter().collect()));
        assert_eq!(cut(&d), left);
        crate::shapes::repair_refs(&mut d);
        assert_eq!(cut(&d), left);
    }
    // also when it is in a group that goes
    let order = explicit(&d);
    let around = {
        let at = d.instances.iter().position(|i| i.id == first).unwrap();
        let held = d.instances.remove(at);
        let top = nest(&mut d, &[]);
        let p = d.instances.last().unwrap().part;
        d.parts.iter_mut().find(|q| q.id == p).unwrap().children = vec![held];
        record(&mut d, order);
        top
    };
    assert_eq!(cut(&d), "1 2 3 4 5 2 3 4 2 3 4");
    assert!(parts::delete_instances(&mut d, &[around].into()));
    assert_eq!(cut(&d), "1 5 2 3 4 2 3 4");
}

/// The copies of a live array are cut as their original is, cell by cell, whichever placement that is; and flattened they stay so.
#[test]
fn array_copies_are_cut_in_the_order_of_their_original() {
    let (d, both) = linked();
    let grid = crate::model::GridArray {
        cols: 1,
        rows: 3,
        sy: 200.0,
        ..Default::default()
    };
    for which in both {
        let mut d = d.clone();
        crate::arrays::create_for(&mut d, &[which].into(), grid.clone());
        let want = "1 2 3 4 5 2 3 4 2 3 4 2 3 4";
        assert_eq!(cut(&d), want);
        let id = d.arrays[0].id;
        crate::arrays::flatten(&mut d, id);
        assert!(d.arrays.is_empty());
        assert_eq!(cut(&d), want);
        // and with the original gone
        assert!(parts::delete_instances(&mut d, &[which].into()));
        let first = which == both[0];
        assert_eq!(
            cut(&d),
            if first {
                "1 5 2 3 4 2 3 4 2 3 4"
            } else {
                "1 2 3 4 5 2 3 4 2 3 4"
            }
        );
    }
}

#[test]
fn making_a_group_with_groups_in_it_unique_keeps_their_place() {
    let mut d = row(5);
    let inner = group(&mut d, &[2, 4]);
    let outer = nest(&mut d, &[inner]);
    let copy = parts::duplicate_instance(&mut d, outer, 0.0, 50.0).unwrap();
    let low = |d: &ProjectData| -> Vec<bool> {
        let e = expand::cutting(d);
        e.loops.iter().map(|l| l.pts[1] < 20_000).collect()
    };
    let (names, where_) = (cut(&d), low(&d));
    assert_eq!(names, "1 2 3 4 5 2 4");
    for which in [outer, copy] {
        let mut u = d.clone();
        parts::make_unique(&mut u, &[which].into_iter().collect()).unwrap();
        tidy(&mut u);
        assert_eq!((cut(&u), low(&u)), (names.clone(), where_.clone()));
        nesting::check(&u).unwrap();
        let ids = crate::ids::all_ids(&u).len();
        crate::ids::normalize(&mut u);
        assert_eq!(crate::ids::all_ids(&u).len(), ids, "ids stay unique");
    }
}

#[test]
fn live_array_copies_stay_after_what_they_copy() {
    let mut d = row(4);
    d.arrays.push(GridArray {
        id: 7,
        cols: 1,
        rows: 2,
        sy: 30.0,
        ..GridArray::default()
    });
    d.loops[0].arr = Some(7);
    let before = cut(&d);
    assert_eq!(before, "1 2 3 4 1");
    let g = group(&mut d, &[2, 4]);
    assert_eq!(cut(&d), before);
    // an array of the group adds its copies behind the loose ones
    d.instances[0].arr = Some(7);
    assert_eq!(cut(&d), "1 2 3 4 1 2 4");
    let mut again = d.clone();
    let order = explicit(&again);
    record(&mut again, order);
    assert_eq!(cut(&again), "1 2 3 4 1 2 4");
    assert_eq!(parts::instance(&d, g).unwrap().arr, Some(7));
}

#[test]
fn the_loose_shapes_order_is_theirs_alone() {
    let mut d = row(5);
    group(&mut d, &[3]);
    // what the group followed is deleted: it follows what came before that
    let mut gone = d.clone();
    gone.loops.retain(|l| l.name != "2");
    assert_eq!(cut(&gone), "1 3 4 5");
    tidy(&mut gone);
    assert_eq!(cut(&gone), "1 3 4 5");
    // a new shape goes last
    let mut more = d.clone();
    let mut l = more.loops[0].clone();
    l.id = ObjectId::from_wire(99);
    l.name = "new".into();
    more.loops.push(l);
    assert_eq!(cut(&more), "1 2 3 4 5 new");
}

#[test]
fn tidy_drops_what_says_nothing_and_changes_nothing_twice() {
    let mut d = row(4);
    group(&mut d, &[2]);
    let (want, key) = (cut(&d), d.cut_order.clone());
    let mut noisy = d.clone();
    noisy.cut_order = [ObjectId::from_wire(12345)]
        .into_iter()
        .chain(key.iter().copied())
        .chain(key.iter().copied())
        .collect();
    tidy(&mut noisy);
    assert_eq!(cut(&noisy), want);
    let once = noisy.clone();
    tidy(&mut noisy);
    assert_eq!(noisy, once);
    // a key on a project without groups goes
    let mut plain = row(3);
    plain.cut_order = vec![ObjectId::from_wire(2), ObjectId::from_wire(1)];
    tidy(&mut plain);
    assert!(plain.cut_order.is_empty());
    assert_eq!(cut(&plain), "1 2 3");
}

#[test]
fn a_skipped_group_keeps_its_place_for_when_it_is_cut_again() {
    let mut d = row(4);
    group(&mut d, &[2]);
    d.instances[0].skip = true;
    tidy(&mut d);
    assert_eq!(cut(&d), "1 3 4");
    d.instances[0].skip = false;
    assert_eq!(cut(&d), "1 2 3 4");
}
