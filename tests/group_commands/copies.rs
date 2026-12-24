//! Copies, Unlink, live arrays, resizing and groups of older versions.
use super::*;
use patiocnc_core::{commands, expand, parts};
use std::collections::BTreeSet;

fn cells(cols: u32, rows: u32) -> GridArray {
    GridArray {
        cols,
        rows,
        sx: 45.0,
        sy: 35.0,
        ..GridArray::default()
    }
}

/// Every shape as it is cut, and its place.
fn cut(d: &ProjectData) -> BTreeSet<Vec<i64>> {
    sequence(d).into_iter().map(|l| l.pts).collect()
}

#[test]
fn a_copy_of_its_own_changes_nothing_else() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let b = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(3)].into(),
    )));
    let linked = one(&done(groups::duplicate_linked(
        &mut doc,
        &[b].into(),
        [0.0, 11.0],
    )));
    assert_eq!(doc.data().parts.len(), 2);
    let own = one(&done(groups::duplicate_independent(
        &mut doc,
        &[b].into(),
        [0.0, 22.0],
    )));
    // with groups of its own at every depth
    assert_eq!(doc.data().parts.len(), 4);
    let of = |d: &ProjectData, id| d.instances.iter().find(|i| i.id == id).unwrap().part;
    assert_eq!(of(doc.data(), b), of(doc.data(), linked));
    assert_ne!(of(doc.data(), b), of(doc.data(), own));
    // an edit in it changes only that
    let before = cut(doc.data());
    let (copy, part) = (doc.data().clone(), of(doc.data(), own));
    let inner = copy.parts.iter().find(|p| p.id == part).unwrap().children[0].part;
    scripted::run(&mut doc, None, |d| {
        let p = d.parts.iter_mut().find(|p| p.id == inner).unwrap();
        shapes::translate(&mut p.loops[0], 1.0, 0.0);
    })
    .unwrap();
    assert_eq!(before.difference(&cut(doc.data())).count(), 1);
    // Unlink: the same shapes, and an edit in one is not in the other
    let before = programs(doc.data());
    done(groups::unlink(&mut doc, &[linked].into()));
    assert!(programs(doc.data()) == before);
    assert_eq!(doc.data().parts.len(), 6);
    refused(&mut doc, |d| groups::unlink(d, &[b].into()));
}

/// A copy is locked as what it is a copy of, a group as much as a shape.
#[test]
fn a_copy_of_something_locked_is_locked() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let lock = |d: &mut ProjectData| (d.instances[0].lock, d.loops[0].lock) = (true, true);
    scripted::run(&mut doc, None, lock).unwrap();
    let shape = doc.data().loops[0].id;
    let copies = done(groups::duplicate_independent(
        &mut doc,
        &[a, shape].into(),
        [0.0, 22.0],
    ));
    let linked = done(groups::duplicate_linked(&mut doc, &[a].into(), [0.0, 44.0]));
    let d = doc.data();
    let locked = |id: &ObjectId| {
        d.instances.iter().any(|i| i.id == *id && i.lock)
            || d.loops.iter().any(|l| l.id == *id && l.lock)
    };
    assert_eq!((copies.selection.len(), linked.selection.len()), (2, 1));
    assert!(copies.selection.iter().chain(&linked.selection).all(locked));
}

/// Two that are selected together each become their own; what they hold twice stays linked in each.
#[test]
fn unlink_keeps_the_links_inside() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let a2 = one(&done(groups::duplicate_linked(
        &mut doc,
        &[a].into(),
        [0.0, 11.0],
    )));
    let b = one(&done(groups::group(&mut doc, &[a, a2].into())));
    let c = one(&done(groups::duplicate_linked(
        &mut doc,
        &[b].into(),
        [0.0, 40.0],
    )));
    let e = one(&done(groups::duplicate_linked(
        &mut doc,
        &[b].into(),
        [0.0, 80.0],
    )));
    assert_eq!(doc.data().parts.len(), 2);
    let before = programs(doc.data());
    done(groups::unlink(&mut doc, &[c, e].into()));
    assert!(programs(doc.data()) == before);
    assert_eq!(doc.data().parts.len(), 6);
    for p in doc.data().parts.iter().filter(|p| !p.children.is_empty()) {
        assert_eq!(p.children[0].part, p.children[1].part);
    }
    // ungrouping one of linked copies leaves the other
    refused(&mut doc, |d| groups::unlink(d, &[b].into()));
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let b = one(&done(groups::duplicate_linked(
        &mut doc,
        &[a].into(),
        [0.0, 11.0],
    )));
    let before = programs(doc.data());
    let out = done(groups::ungroup(&mut doc, &[b].into()));
    assert_eq!(out.selection.len(), 2);
    assert!(doc.data().instances.iter().any(|i| i.id == a));
    assert!(programs(doc.data()) == before);
}

/// Copies inside a group land the same way on the stock, however the group is turned.
#[test]
fn a_copy_in_a_turned_group_is_where_it_was_asked() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    scripted::run(&mut doc, None, |d| {
        parts::rotate_instances(d, &[a].into(), [50.0, 50.0], 90.0)
    })
    .unwrap();
    let before = cut(doc.data());
    let copy = done(groups::duplicate_independent(
        &mut doc,
        &ids(&[1]),
        [0.0, 60.0],
    ));
    let new: Vec<Vec<i64>> = cut(doc.data()).difference(&before).cloned().collect();
    assert_eq!((new.len(), copy.selection.len()), (1, 1));
    let moved: Vec<i64> = new[0]
        .chunks(2)
        .flat_map(|p| [p[0], p[1] - 60_000])
        .collect();
    assert!(before.contains(&moved), "{moved:?}");
}

#[test]
fn a_live_array_of_groups() {
    for kind in [OpKind::Draw, OpKind::Online] {
        let mut d = grid(kind);
        (d.stock.w, d.stock.h) = (900.0, 900.0);
        let mut doc = document(d);
        let a = one(&done(groups::group(&mut doc, &ids(&[1, 5]))));
        done(groups::array(&mut doc, &[a].into(), cells(3, 2)));
        assert_eq!(expand::cutting(doc.data()).loops.len(), 9 + 5 * 2);
        let (before, order) = (programs(doc.data()), sequence(doc.data()));
        // apart, its shapes are the originals
        done(groups::ungroup(&mut doc, &[a].into()));
        assert!(programs(doc.data()) == before && sequence(doc.data()) == order);
        assert_eq!(
            doc.data().loops.iter().filter(|l| l.arr.is_some()).count(),
            2
        );
        // and together again the group is
        let g = one(&done(groups::group(&mut doc, &ids(&[1, 5]))));
        assert!(programs(doc.data()) == before && doc.data().instances[0].arr.is_some());
        let why = refused(&mut doc, |d| {
            groups::group(d, &ids(&[2, 3]).union(&[g].into()).copied().collect())
        });
        assert!(why.contains("one live array"), "{why}");
        for f in [
            groups::remove_from_group,
            |d: &mut Document, s: &Selection| groups::duplicate_independent(d, s, [1.0, 1.0]),
        ] {
            let why = refused(&mut doc, |d| f(d, &ids(&[1])));
            assert!(why.contains("live array"), "{why}");
        }
        // a copy is no original
        let copy = one(&done(groups::duplicate_independent(
            &mut doc,
            &[g].into(),
            [400.0, 400.0],
        )));
        assert_eq!(expand::cutting(doc.data()).loops.len(), 9 + 5 * 2 + 2);
        commands::delete_selection(&mut doc, &[copy].into()).unwrap();
        // flattened, the cells are linked copies, and it is cut in the same order
        let order = sequence(doc.data());
        let id = doc.data().arrays[0].id;
        commands::arrays::flatten(&mut doc, id).unwrap();
        assert_eq!(doc.data().instances.len(), 6);
        assert!(
            sequence(doc.data()) == order,
            "{kind:?}: another order when flattened"
        );
    }
}

/// An array of loose shapes and a group, with a stored order: flattened it is cut as before.
#[test]
fn a_mixed_array_is_flattened_in_its_order() {
    let (mut own, mut all) = (0, 0);
    for (seed, kind) in [OpKind::Draw, OpKind::Online, OpKind::Pocket, OpKind::Draw]
        .into_iter()
        .enumerate()
    {
        let mut rng = Rng(seed as u64 + 3);
        for _ in 0..12 {
            let mut d = grid(kind);
            (d.stock.w, d.stock.h) = (900.0, 900.0);
            let mut doc = document(d);
            let n = |rng: &mut Rng| 1 + rng.below(9) as u64;
            let (a, b) = (n(&mut rng), n(&mut rng));
            if a == b {
                continue;
            }
            let g = one(&done(groups::group(&mut doc, &ids(&[a, b]))));
            let mut sel: Selection = [g].into();
            sel.extend(
                (0..2)
                    .map(|_| ObjectId::from_wire(n(&mut rng)))
                    .filter(|i| doc.data().loops.iter().any(|l| l.id == *i)),
            );
            done(groups::array(&mut doc, &sel, cells(2, 2)));
            let (order, cut) = (sequence(doc.data()), programs(doc.data()));
            let id = doc.data().arrays[0].id;
            let made = commands::arrays::flatten(&mut doc, id).unwrap().value;
            own += usize::from(patiocnc_core::arrays::unlinked(doc.data(), &made));
            all += 1;
            assert!(doc.data().arrays.is_empty());
            assert!(
                sequence(doc.data()) == order,
                "{kind:?} {a} {b} {sel:?}: another order"
            );
            assert!(programs(doc.data()) == cut, "{kind:?}: another program");
        }
    }
    // linked where the order allows it
    println!("{own} of {all} not linked");
    assert!(own > 0 && own < all, "{own} of {all}");
}

#[test]
fn a_group_is_resized_as_loose_shapes_in_one_drag() {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let outer = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(5)].into(),
    )));
    let start = doc.data().clone();
    let sel: Selection = [outer].into();
    let old = parts::selection_bbox(&start, &sel).unwrap();
    let to = |k: f64| [old[0], old[1], old[0] + (old[2] - old[0]) * k, old[3]];
    for k in [0.9, 0.3, 1.7, 1.25] {
        groups::resize_drag(&mut doc, &start, &sel, old, to(k)).unwrap();
    }
    doc.end_continuous();
    let dragged = doc.data().clone();
    assert_eq!(parts::selection_bbox(&dragged, &sel), Some(to(1.25)));
    // one step, and what one resize gives
    doc.undo(Scope::All).unwrap();
    assert!(same(&start, doc.data()));
    done(groups::resize_unlinked(&mut doc, &sel, old, to(1.25)));
    assert!(same(&dragged, doc.data()));
    // a drag that is cancelled leaves nothing
    let before = doc.data().clone();
    let (steps, b) = (doc.edit_ver(), to(1.25));
    groups::resize_drag(&mut doc, &before, &sel, b, old).unwrap();
    doc.cancel_continuous();
    assert!(same(&before, doc.data()), "{steps}");
    // no size at all
    for new in [[0.0; 4], [f64::NAN; 4]] {
        refused(&mut doc, |d| groups::resize_unlinked(d, &sel, b, new));
    }
}

#[test]
fn fit_to_stock_makes_it_smaller_or_only_moves_it() {
    let mut doc = document(grid(OpKind::Online));
    let (w, h) = (doc.data().stock.w, doc.data().stock.h);
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let b = one(&done(groups::duplicate_linked(
        &mut doc,
        &[a].into(),
        [500.0, 0.0],
    )));
    let sel: Selection = [b].into();
    let old = parts::selection_bbox(doc.data(), &sel).unwrap();
    // a linked copy that fits moves, and the other one stays
    let first = parts::selection_bbox(doc.data(), &[a].into());
    done(groups::fit_to_stock(&mut doc, &sel));
    let new = parts::selection_bbox(doc.data(), &sel).unwrap();
    assert!((new[2] - new[0] - (old[2] - old[0])).abs() < 1e-9);
    assert!(
        ((new[0] + new[2]) / 2.0 - w / 2.0).abs() < 1e-3
            && ((new[1] + new[3]) / 2.0 - h / 2.0).abs() < 1e-3
    );
    assert_eq!(parts::selection_bbox(doc.data(), &[a].into()), first);
    // one that is too large keeps its size
    scripted::run(&mut doc, None, |d| d.stock.w = 40.0).unwrap();
    let why = refused(&mut doc, |d| groups::fit_to_stock(d, &sel));
    assert!(why.contains("Unlink"), "{why}");
    done(groups::unlink(&mut doc, &sel));
    done(groups::fit_to_stock(&mut doc, &sel));
    let new = parts::selection_bbox(doc.data(), &sel).unwrap();
    assert!((new[0], new[2]) == (0.0, 40.0), "{new:?}");
    assert_eq!(parts::selection_bbox(doc.data(), &[a].into()), first);
}

/// A group of an older version that was left as it is: one object still, and ungrouped, grouped and copied without a new mark.
#[test]
fn groups_of_older_versions() {
    let mut d = grid(OpKind::Draw);
    for l in &mut d.loops[..3] {
        l.ug = Some(4);
    }
    let mut doc = document(d.clone());
    // (a document that is not opened from a file does not convert)
    assert_eq!(doc.data().loops[0].ug, Some(4));
    let before = programs(doc.data());
    assert_eq!(
        patiocnc_core::selection::unit_of(doc.data(), &[ObjectId::from_wire(1)]).len(),
        3
    );
    done(groups::ungroup(&mut doc, &ids(&[1, 2, 3])));
    assert!(doc.data().loops.iter().all(|l| l.ug.is_none()));
    assert!(programs(doc.data()) == before);
    // whole, it becomes a real one
    let mut doc = document(d.clone());
    done(groups::group(&mut doc, &ids(&[1])));
    assert!(
        doc.data().parts[0].loops.len() == 3
            && doc.data().parts[0].loops.iter().all(|l| l.ug.is_none())
    );
    assert!(programs(doc.data()) == before);
    // with another shape it is a group in the group still
    let mut doc = document(d.clone());
    let g = one(&done(groups::group(&mut doc, &ids(&[2, 7]))));
    assert_eq!(
        doc.data().parts[0]
            .loops
            .iter()
            .filter(|l| l.ug.is_some())
            .count(),
        3
    );
    done(groups::ungroup(&mut doc, &[g].into()));
    assert!(same(&d, doc.data()) || programs(doc.data()) == before);
    // a copy is a real group
    let copy = done(groups::duplicate_independent(
        &mut doc,
        &ids(&[1, 2, 3]),
        [0.0, 5.0],
    ));
    assert!(copy.notices.is_empty(), "{:?}", copy.notices);
    let i = one(&copy);
    assert!(doc.data().instances.iter().any(|x| x.id == i));
    assert_eq!(
        doc.data().loops.iter().filter(|l| l.ug.is_some()).count(),
        3
    );
}

/// A group whose cells would be placed otherwise as a whole than each shape on its own: refused, not changed without a word.
#[test]
fn an_older_group_in_an_array_that_would_change_is_refused() {
    let mut d = grid(OpKind::Online);
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    for l in &mut d.loops[..2] {
        (l.ug, l.arr) = (Some(4), Some(6));
    }
    d.loops[4].ug = Some(4);
    d.arrays = vec![GridArray {
        id: 6,
        ..cells(2, 1)
    }];
    let mut doc = document(d);
    let why = refused(&mut doc, |d| groups::group(d, &ids(&[1, 2, 5])));
    assert!(why.contains("live array"), "{why}");
}

/// Project A of the maintainer's test report of 23 December: a profile round R1, and R2 and R3 pocketed and grouped by an older version.
fn project_a() -> ProjectData {
    let mut d = grid(OpKind::Outside);
    (d.stock.w, d.stock.h, d.stock.t) = (400.0, 250.0, 12.0);
    let mut pocket = d.ops[0].clone();
    pocket.id = patiocnc_core::ids::OperationId::from_wire(2).unwrap();
    pocket.p.kind = OpKind::Pocket;
    d.oid = 2;
    let (outside, inside) = (Some(d.ops[0].id), Some(pocket.id));
    d.ops.push(pocket);
    d.loops = vec![
        shapes::new_rect([30.0, 30.0], [70.0, 70.0], 0.0, outside),
        shapes::new_rect([120.0, 30.0], [160.0, 70.0], 0.0, inside),
        shapes::new_rect([200.0, 40.0], [250.0, 60.0], 0.0, inside),
    ];
    for (l, id) in d.loops.iter_mut().zip(1..) {
        l.id = ObjectId::from_wire(id);
        l.ug = (id > 1).then_some(1);
    }
    d
}

/// Finding 11: Group on an old group and a loose shape takes both, whether the old one was converted when it was opened or not.
#[test]
fn an_old_group_and_a_loose_shape_become_one_group() {
    let opened = {
        let text = save_project(document(project_a()).file()).unwrap();
        load_project(&text).unwrap().data
    };
    assert_eq!((opened.loops.len(), opened.instances.len()), (1, 1));
    let old = opened.instances[0].id;
    // a click on R2 selects the whole old group in both
    for (d, sel) in [
        (opened, [old, ObjectId::from_wire(1)].into()),
        (project_a(), ids(&[1, 2])),
    ] {
        let mut doc = document(d);
        let before = programs(doc.data());
        assert!(before.iter().all(Result::is_ok));
        let g = done(groups::group(&mut doc, &sel));
        let d = doc.data();
        assert!(d.loops.is_empty() && d.instances.len() == 1);
        assert!(programs(d) == before);
        // all three move
        let was = cut(d);
        scripted::run(&mut doc, None, |d| {
            parts::translate_selection(d, &g.selection, 5.0, 0.0)
        })
        .unwrap();
        let now = cut(doc.data());
        assert!(was.len() == 3 && now.len() == 3 && was.is_disjoint(&now));
    }
}
