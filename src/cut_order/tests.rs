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

/// Delete, as in the window.
pub(crate) fn delete(d: &mut ProjectData, ids: &Selection) {
    let file = crate::model::ProjectFile {
        data: d.clone(),
        ..shapes::blank_project()
    };
    let mut doc = crate::document::Document::new(file, String::new());
    let steps = doc.history().undo_len();
    crate::commands::delete_selection(&mut doc, ids).unwrap();
    assert_eq!(doc.history().undo_len(), steps + 1);
    *d = doc.data().clone();
    doc.undo(crate::history::Scope::Drawing).unwrap();
    doc.redo(crate::history::Scope::Drawing).unwrap();
    assert_eq!(doc.data(), d);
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
        delete(&mut d, &gone.into_iter().collect());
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
    delete(&mut d, &[around].into());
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
        delete(&mut d, &[which].into());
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

/// Deleting a loose shape that the key names leaves the group after it where it was, also when it was the first.
#[test]
fn deleting_a_loose_shape_moves_no_group() {
    let mut d = row(6);
    group(&mut d, &[2, 5]);
    group(&mut d, &[3]);
    assert_eq!(cut(&d), "1 2 3 4 5 6");
    for (gone, left) in [
        (&[1][..], "2 3 4 5 6"),
        (&[4], "1 2 3 5 6"),
        (&[1, 4], "2 3 5 6"),
        (&[6], "1 2 3 4 5"),
        (&[1, 4, 6], "2 3 5"),
    ] {
        let mut d = d.clone();
        delete(&mut d, &sel(gone));
        assert_eq!(cut(&d), left);
    }
}

/// A command that puts a new shape in the place of a loose one leaves the group after it behind the new one.
#[test]
fn a_shape_that_takes_the_place_of_a_loose_one_is_cut_there() {
    let mut d = row(5);
    group(&mut d, &[2]);
    group(&mut d, &[4]);
    for (at, name, want) in [(0, "1", "new 2 3 4 5"), (1, "3", "1 2 new 4 5")] {
        let (_, changes) = crate::commands::scripted::derived(&d, |w| {
            assert_eq!(w.loops[at].name, name);
            w.loops[at].id = ObjectId::NONE;
            w.loops[at].name = "new".into();
        });
        let mut w = d.clone();
        crate::document::edit::apply(&mut w, changes).unwrap();
        assert_eq!(cut(&w), want);
    }
}

/// Whatever goes, by whichever command, what is left is cut in the order it was: random groups, linked copies and live arrays.
#[test]
fn what_is_left_keeps_its_order_whatever_goes() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 33) as usize % n.max(1)
    };
    let (mut keyed, mut nested) = (0, 0);
    for _ in 0..400 {
        let n = 5 + below(5) as u64;
        let mut d = row(n);
        for _ in 0..1 + below(3) {
            let some: Vec<u64> = (0..1 + below(3))
                .map(|_| 1 + below(n as usize) as u64)
                .collect();
            if !d.loops.iter().any(|l| some.contains(&l.id.get())) {
                continue;
            }
            let loose: Vec<u64> = (some.into_iter())
                .filter(|i| d.loops.iter().any(|l| l.id.get() == *i))
                .collect();
            let g = group(&mut d, &loose);
            if below(3) == 0 {
                nest(&mut d, &[g]);
                nested += 1;
            }
        }
        for k in 0..below(3) {
            let at = below(d.instances.len());
            let id = d.instances[at].id;
            parts::duplicate_instance(&mut d, id, 0.0, 50.0 * (k + 1) as f64);
        }
        if below(3) == 0 {
            let at = below(d.instances.len());
            let grid = GridArray {
                cols: 1,
                rows: 2,
                sy: 500.0,
                ..Default::default()
            };
            let id = d.instances[at].id;
            crate::arrays::create_for(&mut d, &[id].into(), grid);
        }
        keyed += usize::from(!d.cut_order.is_empty());
        let mut ids: Vec<ObjectId> = d.loops.iter().map(|l| l.id).collect();
        ids.extend(d.instances.iter().map(|i| i.id));
        let gone: Selection = (0..1 + below(2)).map(|_| ids[below(ids.len())]).collect();
        let mut left = d.clone();
        delete(&mut left, &gone);
        // told apart by place as well: linked copies have the same names
        let placed = |d: &ProjectData| -> Vec<(String, i64, i64)> {
            let e = expand::cutting(d);
            let of = |l: &crate::model::LoopData| (l.name.clone(), l.pts[0], l.pts[1]);
            e.loops.iter().map(of).collect()
        };
        let (was, now) = (placed(&d), placed(&left));
        let mut rest = was.iter();
        assert!(
            now.iter().all(|x| rest.any(|y| x == y)),
            "{gone:?} of {d:?}\n{was:?}\n{now:?}"
        );
    }
    assert!(keyed > 200 && nested > 50, "{keyed} {nested}");
}

/// `make_unique` leaves a group inside linked, and the key can name its shapes in one place only: the note says that the order changed.
/// Without it, there is no note.
#[test]
fn make_unique_says_when_the_order_changes() {
    let (d, [_, copy]) = linked();
    let mut plain = row(3);
    group(&mut plain, &[2]);
    let one = plain.instances[0].id;
    let two = parts::duplicate_instance(&mut plain, one, 0.0, 50.0).unwrap();
    for (mut d, id, changes) in [(d, copy, true), (plain, two, false)] {
        shapes::add_operation(&mut d, &Selection::new(), crate::opkind::OpKind::Draw);
        let op = d.ops.last().unwrap().id;
        let grouped = d.parts.iter_mut().flat_map(|p| &mut p.loops);
        (d.loops.iter_mut().chain(grouped)).for_each(|l| l.ops = vec![op]);
        let before = cut(&d);
        let file = crate::model::ProjectFile {
            data: d,
            ..shapes::blank_project()
        };
        let mut doc = crate::document::Document::new(file, String::new());
        let out = crate::commands::parts::make_unique(&mut doc, &[id].into()).unwrap();
        assert!(out.value.is_some());
        assert_eq!(cut(doc.data()) != before, changes);
        let note = doc.take_follow_note();
        assert_eq!(
            note.as_deref().is_some_and(|n| n.contains("another order")),
            changes,
            "{note:?}"
        );
    }
}

/// The outlines of a linked offset follow their source by themselves: when there is one less, the group cut after it stays there.
#[test]
fn a_linked_outline_that_goes_moves_no_group() {
    use crate::commands::{linked, modify};
    use crate::document::{edit, edit::Change, Document};
    let mut d = row(3);
    // two squares and a narrow bridge: moved inwards they come apart
    let xy = [
        0, 0, 20, 0, 20, 9, 40, 9, 40, 0, 60, 0, 60, 20, 40, 20, 40, 11, 20, 11, 20, 20, 0, 20,
    ];
    d.loops[0].pts = xy.iter().map(|v| v * 1000).collect();
    d.loops[0].cr = None;
    let file = crate::model::ProjectFile {
        data: d,
        ..shapes::blank_project()
    };
    let mut doc = Document::new(file, String::new());
    let feature = shapes::linked::Feature::Offset {
        offset: shapes::LinkedOffset {
            source: ObjectId::from_wire(1),
            distance_mm: 3.0,
            side: shapes::OffsetSide::Inside,
        },
    };
    let made = linked::put(&mut doc, None, feature, None).unwrap().value;
    assert_eq!(made.unwrap().len(), 2);
    for x in [200.0, 220.0, 250.0] {
        let mut l = shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, None);
        l.name = x.to_string();
        modify::add_shape(&mut doc, l).unwrap();
    }
    let names = |doc: &Document| -> Vec<String> {
        let e = expand::cutting(doc.data());
        let name = |l: &crate::model::LoopData| match l.name.parse::<u32>() {
            Ok(_) => l.name.clone(),
            _ => "offset".into(),
        };
        e.loops.iter().map(name).collect()
    };
    let grouped = (doc.data().loops.iter()).filter(|l| l.name == "200" || l.name == "220");
    let grouped: Selection = grouped.map(|l| l.id).collect();
    crate::commands::groups::group(&mut doc, &grouped).unwrap();
    let was = ["1", "2", "3", "offset", "offset", "200", "220", "250"];
    assert_eq!(names(&doc), was);
    assert!(!doc.data().cut_order.is_empty());
    let mut source = doc.data().loops[0].clone();
    source.pts = [0, 0, 60, 0, 60, 20, 0, 20].map(|v| v * 1000).to_vec();
    let id = source.id;
    doc.apply(
        None,
        vec![Change::Shape(edit::ListEdit::Replace { id, value: source })],
    )
    .unwrap();
    assert_eq!(names(&doc), ["1", "2", "3", "offset", "200", "220", "250"]);
    doc.undo(crate::history::Scope::Drawing).unwrap();
    assert_eq!(names(&doc), was);
}

/// The copies of a live array of a loose shape are cut after the group that is named, so its name cannot be left out.
#[test]
fn a_group_before_the_copies_of_a_loose_shape_stays_there() {
    let mut d = row(5);
    let grid = GridArray {
        cols: 1,
        rows: 2,
        sy: 100.0,
        ..Default::default()
    };
    crate::arrays::create_for(&mut d, &sel(&[1]), grid);
    let file = crate::model::ProjectFile {
        data: d,
        ..shapes::blank_project()
    };
    let mut doc = crate::document::Document::new(file, String::new());
    // the command writes the shortest key
    crate::commands::groups::group(&mut doc, &sel(&[3, 4])).unwrap();
    let d = doc.data().clone();
    assert_eq!(cut(&d), "1 2 3 4 5 1");
    for (gone, left) in [
        (&[&[2, 5][..]][..], "1 3 4 1"),
        (&[&[5], &[2]], "1 3 4 1"),
        (&[&[2], &[5]], "1 3 4 1"),
        (&[&[1]], "2 3 4 5"),
    ] {
        let mut d = d.clone();
        gone.iter().for_each(|ids| delete(&mut d, &sel(ids)));
        assert_eq!(cut(&d), left, "{gone:?}");
    }
}

/// A linked copy is cut in one go, so no key puts a loose shape between its shapes: that is noticed.
#[test]
fn an_order_no_key_gives_is_noticed() {
    let mut d = row(3);
    let first = group(&mut d, &[1, 2]);
    parts::duplicate_instance(&mut d, first, 0.0, 50.0).unwrap();
    d.cut_order.clear();
    let defs = Defs::new(&d);
    let order = Order::new(&d, &defs, &[]);
    let written = |of: [usize; 5]| {
        let all = slots(&d, &defs);
        let now: Vec<_> = (of.iter().enumerate())
            .map(|(n, &i)| ((false, n), all[i]))
            .collect();
        keep::written(&d, &order, &now)
    };
    // the loose shape, the two of the first placement, the two of its copy
    assert_eq!(written([0, 1, 2, 3, 4]), (vec![], true));
    assert!(written([1, 0, 2, 3, 4]).1);
    assert!(!written([1, 2, 3, 0, 4]).1);
}

#[test]
fn break_into_shapes_says_when_the_order_changes() {
    use crate::commands::{groups, parts::break_into_shapes};
    // the groups made in turn, the one broken up, and what is cut then
    for (groups, broken, order) in [
        (&[&[1, 2][..], &[3, 4]][..], 1, "3 4 1 2"),
        (&[&[1, 2], &[3, 4]], 0, "1 2 3 4"),
        (&[&[3, 4]], 0, "1 2 3 4"),
    ] {
        let mut d = row(4);
        let all: Selection = d.loops.iter().map(|l| l.id).collect();
        shapes::add_operation(&mut d, &all, crate::opkind::OpKind::Online);
        let file = crate::model::ProjectFile {
            data: d,
            ..shapes::blank_project()
        };
        let mut doc = crate::document::Document::new(file, String::new());
        for ids in groups {
            groups::group(&mut doc, &sel(ids)).unwrap();
        }
        assert_eq!(cut(doc.data()), "1 2 3 4");
        doc.take_follow_note();
        let top = doc.data().instances[broken].id;
        break_into_shapes(&mut doc, &Selection::from([top])).unwrap();
        assert_eq!(cut(doc.data()), order);
        let note = doc.take_follow_note().unwrap_or_default();
        assert_eq!(note.contains("another order"), order != "1 2 3 4", "{note}");
    }
}
