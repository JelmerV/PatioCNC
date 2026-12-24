//! Selecting across groups: the selection box, everything on a layer, and what is then done with it. The shapes of a group, at any
//! depth, are selected as they are seen, and an operation or a layer reaches every one of them in one undo step.
use super::group_commands::{document, done, ids, one, programs, same};
use super::group_order::grid;
use patiocnc_core::commands::panel::{self, Intent};
use patiocnc_core::commands::{self, groups, project, scripted};
use patiocnc_core::document::Document;
use patiocnc_core::history::Scope;
use patiocnc_core::ids::{LayerId, ObjectId};
use patiocnc_core::model::*;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::pick::in_box;
use patiocnc_core::selection::Selection;
use patiocnc_core::shapes::{self, Membership};
use patiocnc_core::{expand, objects, parts};

fn id(n: u64) -> ObjectId {
    ObjectId::from_wire(n)
}

/// Four squares of 10 mm, 20 mm apart: 1 is loose, 2 and 3 are in a group that is in a group with 4. Returns the outer group.
fn row() -> (Document, ObjectId) {
    let mut d = shapes::blank_project().data;
    d.loops = (0..4)
        .map(|k| {
            let x = 20.0 * f64::from(k);
            let mut l = shapes::new_rect([x, 0.0], [x + 10.0, 10.0], 0.0, None);
            l.id = id(k as u64 + 1);
            l
        })
        .collect();
    d.ops.clear();
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    let mut doc = document(d);
    let inner = one(&done(groups::group(&mut doc, &ids(&[2, 3]))));
    let outer = one(&done(groups::group(&mut doc, &[inner, id(4)].into())));
    (doc, outer)
}

fn edit(doc: &mut Document, f: impl FnOnce(&mut ProjectData)) {
    scripted::run(doc, None, f).unwrap();
}

fn shape(d: &mut ProjectData, n: u64) -> &mut LoopData {
    let inside = d.parts.iter_mut().flat_map(|p| &mut p.loops);
    let mut all = d.loops.iter_mut().chain(inside);
    all.find(|l| l.id == id(n)).unwrap()
}

/// The nested group's placement.
fn nested(d: &mut ProjectData) -> &mut PartInstance {
    let mut held = d.parts.iter_mut().flat_map(|p| &mut p.children);
    held.next().unwrap()
}

/// Puts shapes on a new layer.
fn layer_of(doc: &mut Document, shapes: &[u64]) -> LayerId {
    let mut made = LayerId::FIRST;
    edit(doc, |d| {
        made = d.add_layer("Other");
        for n in shapes {
            shape(d, *n).lay = Some(made);
        }
    });
    made
}

const ALL: [f64; 4] = [-5.0, -5.0, 75.0, 15.0];
const MIDDLE: [f64; 4] = [15.0, -5.0, 55.0, 15.0];

/// What a box takes: inside and touching in Design, then the same in Operations.
fn boxes(doc: &Document, r: [f64; 4]) -> [Selection; 4] {
    [(false, false), (true, false), (false, true), (true, true)]
        .map(|(touch, features)| in_box(doc.data(), r, touch, features))
}

#[test]
fn a_box_reaches_every_level() {
    let (doc, outer) = row();
    let group: Selection = [outer].into();
    let both: Selection = [id(1), outer].into();
    let every = ids(&[1, 2, 3, 4]);
    assert_eq!(boxes(&doc, ALL), [both.clone(), both, every.clone(), every]);
    // 4 sticks out
    let inner = ids(&[2, 3]);
    assert_eq!(boxes(&doc, MIDDLE), [ids(&[]), group, inner.clone(), inner]);
    // inside an outline is not on it
    assert_eq!(
        boxes(&doc, [22.0, 2.0, 28.0, 8.0]),
        [(); 4].map(|()| ids(&[]))
    );
}

#[test]
fn a_box_sees_no_hidden_shape_group_or_layer() {
    let (doc, outer) = row();
    let group: Selection = [outer].into();
    let with = |f: &dyn Fn(&mut ProjectData)| {
        let mut doc = document(doc.data().clone());
        edit(&mut doc, f);
        doc
    };
    let four = with(&|d| shape(d, 4).hide = true);
    // what it shows is inside, so it is
    assert_eq!(boxes(&four, MIDDLE)[0], group);
    assert_eq!(
        boxes(&four, [55.0, -5.0, 75.0, 15.0]),
        [(); 4].map(|()| ids(&[]))
    );
    let inner = with(&|d| nested(d).hide = true);
    assert_eq!(boxes(&inner, MIDDLE), [(); 4].map(|()| ids(&[])));
    assert_eq!(boxes(&inner, [55.0, -5.0, 75.0, 15.0])[0], group);
    assert_eq!(boxes(&inner, ALL)[2], ids(&[1, 4]));
    let top = with(&|d| d.instances[0].hide = true);
    assert_eq!(boxes(&top, ALL), [(); 4].map(|()| ids(&[1])));
    let layer = with(&|d| {
        let other = d.add_layer("Other");
        shape(d, 3).lay = Some(other);
        d.layer_mut(other).unwrap().hidden = true;
    });
    assert_eq!(boxes(&layer, ALL)[2], ids(&[1, 2, 4]));
    let nothing = with(&|d| {
        (2..5).for_each(|n| shape(d, n).hide = true);
    });
    assert_eq!(boxes(&nothing, ALL), [(); 4].map(|()| ids(&[1])));
}

#[test]
fn a_box_leaves_out_what_is_locked() {
    let (mut doc, outer) = row();
    let both: Selection = [id(1), outer].into();
    let other = layer_of(&mut doc, &[3]);
    edit(&mut doc, |d| d.layer_mut(other).unwrap().locked = true);
    // part of the group is on the locked layer: that shape alone is left out
    assert_eq!(boxes(&doc, ALL)[0], both);
    assert_eq!(boxes(&doc, ALL)[2], ids(&[1, 2, 4]));
    edit(&mut doc, |d| {
        (1..5).for_each(|n| shape(d, n).lay = Some(other));
    });
    assert_eq!(boxes(&doc, ALL), [(); 4].map(|()| ids(&[])));
    edit(&mut doc, |d| {
        d.layer_mut(other).unwrap().locked = false;
        d.instances[0].lock = true;
    });
    assert_eq!(boxes(&doc, ALL), [(); 4].map(|()| ids(&[1])));
}

/// Turned, mirrored and copied groups: the same answer as looking at every placed shape one by one.
#[test]
fn a_box_finds_turned_and_mirrored_groups() {
    let (mut doc, outer) = row();
    let copy = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 40.0],
    )));
    edit(&mut doc, |d| {
        parts::rotate_instances(d, &[copy].into(), [35.0, 45.0], 37.0);
        parts::mirror_instances(d, &[copy].into(), true);
        nested(d).rot_deg = 20.0;
    });
    let d = doc.data();
    let placed = parts::placed_shapes(d, |_| true);
    let mut found = 0;
    for k in 0..400 {
        let (x, y) = (
            f64::from(k % 20) * 5.0 - 10.0,
            f64::from(k / 20) * 5.0 - 10.0,
        );
        let r = [
            x,
            y,
            x + 13.0 + f64::from(k % 7) * 8.0,
            y + 11.0 + f64::from(k % 5) * 12.0,
        ];
        for (touch, features) in [(false, false), (true, false), (false, true), (true, true)] {
            let hit = |l: &LoopData| match touch {
                true => shapes::touches_box(l, r),
                false => shapes::inside_box(l, r),
            };
            let mut want: Selection = d.loops.iter().filter(|l| hit(l)).map(|l| l.id).collect();
            for top in [outer, copy] {
                let mut mine = placed.iter().filter(|(i, _)| *i == top).map(|(_, l)| l);
                if features {
                    want.extend(mine.filter(|l| hit(l)).map(|l| l.id));
                } else if if touch { mine.any(hit) } else { mine.all(hit) } {
                    want.insert(top);
                }
            }
            found += want.len();
            assert_eq!(
                in_box(d, r, touch, features),
                want,
                "{r:?} {touch} {features}"
            );
        }
    }
    assert!(found > 200, "{found}");
    // the box round the selection goes round the shapes at every level
    let of = |top: ObjectId| {
        let mine = placed.iter().filter(|(i, _)| *i == top).map(|(_, l)| l);
        shapes::bbox_many(mine).unwrap()
    };
    for top in [outer, copy] {
        let b = parts::selection_bbox(d, &[top].into()).unwrap();
        assert!(b.iter().zip(of(top)).all(|(a, b)| (a - b).abs() < 0.0015));
    }
}

#[test]
fn a_layer_selects_loose_and_nested_shapes_that_are_seen() {
    let (mut doc, outer) = row();
    let other = layer_of(&mut doc, &[1, 3]);
    let on = |doc: &Document, layer| objects::select_layer(doc.data(), layer);
    assert_eq!(on(&doc, other), ids(&[1, 3]));
    assert_eq!(on(&doc, LayerId::FIRST), ids(&[2, 4]));
    let with = |f: &dyn Fn(&mut ProjectData)| {
        let mut doc = document(doc.data().clone());
        edit(&mut doc, f);
        on(&doc, other)
    };
    assert_eq!(with(&|d| shape(d, 3).hide = true), ids(&[1]));
    assert_eq!(with(&|d| shape(d, 1).hide = true), ids(&[3]));
    assert_eq!(with(&|d| nested(d).hide = true), ids(&[1]));
    assert_eq!(with(&|d| d.instances[0].hide = true), ids(&[1]));
    assert_eq!(
        with(&|d| d.layer_mut(other).unwrap().hidden = true),
        ids(&[])
    );
    // shown by another copy
    done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 40.0],
    ));
    edit(&mut doc, |d| d.instances[0].hide = true);
    assert_eq!(on(&doc, other), ids(&[1, 3]));
}

/// 4,000 shapes, 20 in each of 200 groups that are in 10 others.
#[test]
fn a_layer_of_thousands_of_nested_shapes_is_selected() {
    let mut d = shapes::blank_project().data;
    let layer = d.add_layer("Other");
    let mut next = 1;
    let mut fresh = || {
        next += 1;
        id(next)
    };
    d.loops.clear();
    let mut inner = vec![];
    for k in 0..200 {
        let part = PartDef {
            id: fresh(),
            loops: (0..20)
                .map(|n| {
                    let x = f64::from(n) * 3.0;
                    let mut l = shapes::new_rect([x, 0.0], [x + 2.0, 2.0], 0.0, None);
                    (l.id, l.lay) = (fresh(), (n % 2 == 0).then_some(layer));
                    l
                })
                .collect(),
            ..PartDef::default()
        };
        inner.push(PartInstance {
            id: fresh(),
            part: part.id,
            y: f64::from(k) * 3.0,
            ..PartInstance::default()
        });
        d.parts.push(part);
    }
    for children in inner.chunks(20) {
        let part = PartDef {
            id: fresh(),
            children: children.to_vec(),
            ..PartDef::default()
        };
        d.instances.push(PartInstance {
            id: fresh(),
            part: part.id,
            ..PartInstance::default()
        });
        d.parts.push(part);
    }
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    let t = std::time::Instant::now();
    let sel = objects::select_layer(&d, layer);
    println!("select_layer: {:?}", t.elapsed());
    assert_eq!(sel.len(), 2000);
    let t = std::time::Instant::now();
    assert_eq!(
        in_box(&d, [-1.0, -1.0, 100.0, 700.0], false, true).len(),
        4000
    );
    println!("in_box: {:?}", t.elapsed());
    let all: Vec<ObjectId> = sel.into_iter().collect();
    let t = std::time::Instant::now();
    assert!(objects::move_to_layer(&mut d, &all, LayerId::FIRST));
    println!("move_to_layer: {:?}", t.elapsed());
    assert!(objects::select_layer(&d, layer).is_empty());
}

fn cut_by(doc: &Document, op: patiocnc_core::ids::OperationId) -> usize {
    let e = expand::cutting(doc.data());
    e.loops.iter().filter(|l| l.uses_operation(op)).count()
}

/// Adding an operation to a layer, taking the shapes off it and putting them on another layer: every shape, one step each.
#[test]
fn what_is_done_with_a_layer_reaches_every_shape_on_it() {
    let (mut doc, outer) = row();
    done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 40.0],
    ));
    let other = layer_of(&mut doc, &[1, 3, 4]);
    let sel = objects::select_layer(doc.data(), other);
    assert_eq!(sel, ids(&[1, 3, 4]));
    let start = doc.data().clone();
    let steps = doc.history().undo_len();
    let undone = |doc: &mut Document| {
        assert_eq!(doc.history().undo_len(), steps + 1);
        doc.undo(Scope::All).unwrap();
        // the counter for operation ids does not go back
        let mut back = doc.data().clone();
        back.oid = start.oid;
        assert!(same(&back, &start));
        doc.redo(Scope::All).unwrap();
    };
    let made = commands::add_operation(&mut doc, &sel, OpKind::Outside).unwrap();
    let (op, _) = made.value.unwrap();
    // the loose one, and the two others in both copies of the group
    assert_eq!(cut_by(&doc, op), 5);
    undone(&mut doc);
    assert_eq!(cut_by(&doc, op), 5);
    let mut with = |how, sel: Selection, n| {
        let before = doc.history().undo_len();
        panel::apply(&mut doc, &Intent::UseShapes(sel, op, how)).unwrap();
        assert_eq!(
            (doc.history().undo_len(), cut_by(&doc, op)),
            (before + 1, n),
            "{how:?}"
        );
    };
    with(Membership::Remove, sel.clone(), 0);
    with(Membership::Add, sel.clone(), 5);
    with(Membership::Replace, ids(&[2]), 2);
    with(Membership::Replace, sel.clone(), 5);

    let before = doc.data().clone();
    let steps = doc.history().undo_len();
    let all: Vec<ObjectId> = sel.iter().copied().collect();
    let moved = project::move_to_layer(&mut doc, &all, LayerId::FIRST).unwrap();
    assert!(moved.value && doc.history().undo_len() == steps + 1);
    let first = objects::select_layer(doc.data(), LayerId::FIRST);
    assert_eq!(first, ids(&[1, 2, 3, 4]));
    assert_eq!(
        cut_by(&doc, op),
        5,
        "moving off a layer is no change of operation"
    );
    doc.undo(Scope::All).unwrap();
    assert!(same(doc.data(), &before));
}

/// An operation that cuts a layer cuts what is put on it, grouped or not, at the same place in the program.
#[test]
fn a_grouped_shape_changes_layer_as_a_loose_one() {
    let mut d = grid(OpKind::Online);
    let layer = d.add_layer("Cut");
    d.ops[0].p.layers = vec![layer];
    d.loops.iter_mut().for_each(|l| {
        l.set_operation(None);
    });
    d.loops[8].lay = Some(layer);
    let mut loose = document(d);
    let mut grouped = document(loose.data().clone());
    let inner = one(&done(groups::group(&mut grouped, &ids(&[2, 6]))));
    done(groups::group(&mut grouped, &[inner, id(4)].into()));
    let mut seen = vec![programs(loose.data())];
    for (moved, to) in [(&[2, 5][..], layer), (&[4], layer), (&[2], LayerId::FIRST)] {
        let moved: Vec<ObjectId> = moved.iter().map(|n| id(*n)).collect();
        for doc in [&mut loose, &mut grouped] {
            assert!(project::move_to_layer(doc, &moved, to).unwrap().value);
        }
        let program = programs(loose.data());
        assert!(program == programs(grouped.data()), "{moved:?}");
        assert!(!seen.contains(&program), "nothing changed");
        seen.push(program);
    }
}

/// The eye and the lock of a layer hold for the shapes of groups on it, and change no program.
#[test]
fn hiding_or_locking_a_layer_holds_grouped_shapes_too() {
    let mut doc = document(grid(OpKind::Outside));
    let inner = one(&done(groups::group(&mut doc, &ids(&[2, 6]))));
    let outer = one(&done(groups::group(&mut doc, &[inner, id(4)].into())));
    let layer = layer_of(&mut doc, &[6]);
    let mut free = LayerId::FIRST;
    edit(&mut doc, |d| free = d.add_layer("Free"));
    let program = programs(doc.data());
    let six = [id(6)];
    let movable =
        |doc: &Document, ids: &[ObjectId]| objects::layer_move_sources(doc.data(), ids).is_some();
    assert!(movable(&doc, &six) && movable(&doc, &[id(1), id(4), id(6)]));
    assert!(!movable(&doc, &[outer]), "a group has no layer of its own");
    assert!(!movable(&doc, &[id(999)]) && !movable(&doc, &[id(6), id(999)]));
    edit(&mut doc, |d| d.layer_mut(layer).unwrap().hidden = true);
    assert!(programs(doc.data()) == program);
    assert!(!movable(&doc, &six));
    assert!(objects::select_layer(doc.data(), layer).is_empty());
    edit(&mut doc, |d| {
        let l = d.layer_mut(layer).unwrap();
        (l.hidden, l.locked) = (false, true);
    });
    assert!(programs(doc.data()) == program);
    assert!(!movable(&doc, &six) && movable(&doc, &[id(2), id(4)]));
    assert!(!project::move_to_layer(&mut doc, &six, free).unwrap().value);
    // it is still selected with its layer, to be cut
    assert_eq!(objects::select_layer(doc.data(), layer), ids(&[6]));
}
