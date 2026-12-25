//! What a group command refuses, and why: the project is left as it was and the reason says what to do.
use super::*;
use patiocnc_core::shapes::linked::{self, Feature};
use patiocnc_core::shapes::{LinkedOffset, OffsetSide};
use patiocnc_core::{commands, nesting, why};

fn has(why: &str, words: &str) {
    assert!(why.contains(words), "{why}");
}

/// Two groups on a grid, the second with linked copies, and one shape of each.
fn two_groups() -> (Document, [ObjectId; 3]) {
    let mut doc = document(grid(OpKind::Online));
    let a = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let b = one(&done(groups::group(&mut doc, &ids(&[4, 5]))));
    let c = one(&done(groups::duplicate_linked(
        &mut doc,
        &[b].into(),
        [0.0, 60.0],
    )));
    (doc, [a, b, c])
}

#[test]
fn linked_copies_keep_what_they_share() {
    let (mut doc, [a, b, c]) = two_groups();
    let (one_b, three) = (ids(&[4]), ids(&[3]));
    let why = refused(&mut doc, |d| groups::add_to_group(d, &three, b));
    has(&why, "use Unlink on it first");
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &one_b)),
        "Unlink",
    );
    has(
        &refused(&mut doc, |d| {
            groups::duplicate_independent(d, &one_b, [1.0, 1.0])
        }),
        "Unlink",
    );
    let resize = |sel: Selection| {
        move |d: &mut Document| {
            groups::resize_unlinked(d, &sel, [0.0, 0.0, 10.0, 10.0], [0.0, 0.0, 20.0, 20.0])
        }
    };
    has(&refused(&mut doc, resize([b].into())), "keeps its size");
    // also when it is inside another group
    let outer = one(&done(groups::group(&mut doc, &[a, c].into())));
    has(&refused(&mut doc, resize([outer].into())), "keeps its size");
    has(
        &refused(&mut doc, resize([outer, ObjectId::from_wire(3)].into())),
        "keeps its size",
    );
    done(groups::unlink(&mut doc, &[outer].into()));
    done(resize([outer].into())(&mut doc));
    has(
        &refused(&mut doc, |d| groups::unlink(d, &[outer].into())),
        "no linked copies",
    );
    has(
        &refused(&mut doc, |d| {
            groups::duplicate_linked(d, &ids(&[3]), [1.0, 1.0])
        }),
        "group the shapes first",
    );
}

#[test]
fn a_group_does_not_go_into_itself() {
    let (mut doc, [a, b, _]) = two_groups();
    let outer = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(3)].into(),
    )));
    for to in [outer, a] {
        has(
            &refused(&mut doc, |d| groups::add_to_group(d, &[outer].into(), to)),
            "itself",
        );
    }
    // nor a linked copy of it into the other
    let copy = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 9.0],
    )));
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &[outer].into(), copy)),
        "itself",
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &[a].into(), outer)),
        "already",
    );
    has(
        &refused(&mut doc, |d| {
            groups::add_to_group(d, &[b].into(), ObjectId::from_wire(3))
        }),
        "Choose a group",
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &[a, b].into())),
        "same group",
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &[b].into())),
        "two or more",
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &ids(&[3]))),
        "two or more",
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &Selection::new())),
        "first",
    );
    has(
        &refused(&mut doc, |d| groups::ungroup(d, &ids(&[7]))),
        "no group",
    );
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &ids(&[7]))),
        "not in a group",
    );
}

#[test]
fn the_limits_of_nesting_leave_the_project_alone() {
    let mut doc = document(grid(OpKind::Draw));
    let mut top = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    for _ in 1..nesting::MAX_GROUP_DEPTH {
        let part = doc
            .data()
            .instances
            .iter()
            .find(|i| i.id == top)
            .unwrap()
            .part;
        scripted::run(&mut doc, None, |d| {
            d.sid += 2;
            let (p, i) = (ObjectId::from_wire(d.sid - 1), ObjectId::from_wire(d.sid));
            let child = PartInstance {
                part,
                id: top,
                ..PartInstance::default()
            };
            d.parts.push(PartDef {
                id: p,
                name: "P".into(),
                children: vec![child],
                ..PartDef::default()
            });
            d.instances = vec![PartInstance {
                part: p,
                id: i,
                ..PartInstance::default()
            }];
            top = i;
        })
        .unwrap();
    }
    let sel: Selection = [top, ObjectId::from_wire(5)].into();
    has(&refused(&mut doc, |d| groups::group(d, &sel)), "at most 64");
}

#[test]
fn nothing_locked_changes() {
    let mut d = grid(OpKind::Online);
    d.loops[2].lock = true;
    let mut doc = document(d);
    let a = groups::group(&mut doc, &ids(&[2, 3])).unwrap().value;
    // one locked shape locks the group, and the user is told
    has(&a.notices.concat(), "locked, because something in it was");
    let a = one(&a);
    assert!(doc.data().instances[0].lock && doc.data().parts[0].loops[1].lock);
    assert!(!doc.data().parts[0].loops[0].lock);
    let b = one(&done(groups::group(&mut doc, &ids(&[7, 8]))));
    let one_a: Selection = [a].into();
    has(&refused(&mut doc, |d| groups::ungroup(d, &one_a)), "locked");
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[5]), a)),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &one_a, b)),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &ids(&[2]))),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &ids(&[2, 3]))),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::fit_to_stock(d, &one_a)),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::array(d, &one_a, GridArray::default())),
        "locked",
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[2]), b)),
        "locked",
    );
    assert!(
        why::groups::open(doc.data(), a).is_some() && why::groups::open(doc.data(), b).is_none()
    );
    // around it, all the same
    let outer = one(&done(groups::group(&mut doc, &[a, b].into())));
    assert!(doc.data().instances[0].lock);
    let resize = |d: &mut Document| {
        groups::resize_unlinked(
            d,
            &[outer].into(),
            [0.0, 0.0, 9.0, 9.0],
            [0.0, 0.0, 8.0, 8.0],
        )
    };
    has(&refused(&mut doc, resize), "locked");
    scripted::run(&mut doc, None, |d| d.instances[0].lock = false).unwrap();
    has(&refused(&mut doc, resize), "unlock that first");
    // a copy is not locked as a whole, what is locked in it stays so
    let copy = one(&done(groups::duplicate_independent(
        &mut doc,
        &[outer].into(),
        [0.0, 0.0],
    )));
    assert!(
        !doc.data()
            .instances
            .iter()
            .find(|i| i.id == copy)
            .unwrap()
            .lock
    );
}

#[test]
fn locks_and_eyes_come_back() {
    for (hide, lock) in [(true, false), (false, true), (true, true)] {
        let mut d = grid(OpKind::Online);
        for l in &mut d.loops[3..6] {
            (l.hide, l.lock) = (hide, lock);
        }
        let mut doc = document(d);
        let start = doc.data().clone();
        let all = one(&done(groups::group(&mut doc, &ids(&[4, 5, 6]))));
        // all hidden or locked: the group is, and showing or unlocking it does all of them
        let d = doc.data();
        assert_eq!((d.instances[0].hide, d.instances[0].lock), (hide, lock));
        assert!(d.parts[0].loops.iter().all(|l| !l.hide && !l.lock));
        if !lock {
            done(groups::ungroup(&mut doc, &[all].into()));
            assert!(same_shapes(&start, doc.data()));
        }
        // some of them: those stay so, and the group is seen
        let mut doc = document(start.clone());
        done(groups::group(&mut doc, &ids(&[4, 9])));
        let d = doc.data();
        assert_eq!((d.instances[0].hide, d.instances[0].lock), (false, lock));
        assert_eq!(
            (d.parts[0].loops[0].hide, d.parts[0].loops[0].lock),
            (hide, lock)
        );
    }
    // locked by its layer
    let mut d = grid(OpKind::Online);
    let second = d.add_layer("Second");
    d.loops[0].lay = Some(second);
    d.layers.iter_mut().find(|l| l.id == second).unwrap().locked = true;
    let mut doc = document(d);
    assert!(!done(groups::group(&mut doc, &ids(&[1, 2])))
        .notices
        .is_empty());
}

#[test]
fn a_group_that_is_not_cut_stays_so() {
    let (mut doc, [a, ..]) = two_groups();
    scripted::run(&mut doc, None, |d| d.instances[0].skip = true).unwrap();
    has(
        &refused(&mut doc, |d| groups::ungroup(d, &[a].into())),
        "not to be cut",
    );
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &ids(&[1]))),
        "not to be cut",
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[3]), a)),
        "not to be cut",
    );
    // in a group of its own it keeps that
    let before = shapes_cut(doc.data());
    let outer = one(&done(groups::group(
        &mut doc,
        &[a, ObjectId::from_wire(3)].into(),
    )));
    assert!(shapes_cut(doc.data()) == before);
    done(groups::ungroup(&mut doc, &[outer].into()));
    assert!(doc.data().instances.iter().any(|i| i.id == a && i.skip));
    scripted::run(&mut doc, None, |d| {
        d.instances.iter_mut().for_each(|i| i.hide = i.id == a)
    })
    .unwrap();
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[3]), a)),
        "hidden",
    );
}

/// A linked feature goes with its sources, on the drawing and in a group.
#[test]
fn what_belongs_together_stays_together() {
    let mut d = grid(OpKind::Online);
    let offset = LinkedOffset {
        source: d.loops[4].id,
        distance_mm: 3.0,
        side: OffsetSide::Outside,
    };
    let made = linked::put(&mut d, None, Feature::Offset { offset }, None).unwrap();
    shapes::assign_to_op(&mut d.loops, &made, Some(d.ops[0].id));
    let result = *made.first().unwrap();
    let mut doc = document(d);
    let start = doc.data().clone();
    let words = "together with everything it follows";
    has(
        &refused(&mut doc, |d| groups::group(d, &ids(&[5, 6]))),
        words,
    );
    has(
        &refused(&mut doc, |d| {
            groups::group(d, &[result, ObjectId::from_wire(6)].into())
        }),
        words,
    );
    let g = one(&done(groups::group(
        &mut doc,
        &[result, ObjectId::from_wire(5), ObjectId::from_wire(6)].into(),
    )));
    let h = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &ids(&[5]))),
        words,
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[5]), h)),
        words,
    );
    // both go, and the feature still follows
    let both: Selection = [result, ObjectId::from_wire(5)].into();
    done(groups::add_to_group(&mut doc, &both, h));
    done(groups::remove_from_group(&mut doc, &both));
    done(groups::ungroup(&mut doc, &[g, h].into()));
    assert!(same_shapes(&start, doc.data()));
}

/// One plug, one pocket: an inlay goes in a group and comes out, and is never there twice.
#[test]
fn an_inlay_is_never_there_twice() {
    let mut d = grid(OpKind::Online);
    d.loops[4].ops.clear();
    linked::add_inlay(&mut d, &ids(&[5]), None).unwrap();
    let plug: Selection = d.loops[9..].iter().map(|l| l.id).collect();
    let mut doc = document(d);
    let start = doc.data().clone();
    let mut all = plug.clone();
    all.extend(ids(&[5, 6]));
    has(
        &refused(&mut doc, |d| {
            groups::duplicate_independent(d, &plug, [60.0, 0.0])
        }),
        "second one",
    );
    has(
        &refused(&mut doc, |d| {
            groups::duplicate_independent(d, &ids(&[5]), [60.0, 0.0])
        }),
        "cut otherwise",
    );
    let g = one(&done(groups::group(&mut doc, &all)));
    assert!(programs(doc.data()) == programs(&start));
    for f in [groups::duplicate_independent, groups::duplicate_linked] {
        has(
            &refused(&mut doc, |d| f(d, &[g].into(), [60.0, 0.0])),
            "one plug for one pocket",
        );
    }
    has(
        &refused(&mut doc, |d| {
            groups::array(
                d,
                &[g].into(),
                GridArray {
                    cols: 2,
                    ..GridArray::default()
                },
            )
        }),
        "an array cannot repeat it",
    );
    let outer = one(&done(groups::group(
        &mut doc,
        &[g, ObjectId::from_wire(1)].into(),
    )));
    has(
        &refused(&mut doc, |d| {
            groups::duplicate_linked(d, &[outer].into(), [60.0, 0.0])
        }),
        "one plug for one pocket",
    );
    done(groups::ungroup(&mut doc, &[outer].into()));
    done(groups::ungroup(&mut doc, &[g].into()));
    assert!(same_shapes(&start, doc.data()));
    // turned or mirrored, the group comes apart with the plug where it is
    for (deg, mirror) in [(33.0, false), (90.0, false), (0.0, true)] {
        let mut doc = document(start.clone());
        let g = one(&done(groups::group(&mut doc, &all)));
        scripted::run(&mut doc, None, |d| {
            d.instances.iter_mut().for_each(|i| i.mirror = mirror);
            patiocnc_core::parts::rotate_instances(d, &[g].into(), [100.0, 100.0], deg)
        })
        .unwrap();
        let before = programs(doc.data());
        done(groups::ungroup(&mut doc, &[g].into()));
        assert!(doc.data().instances.is_empty());
        assert!(doc.data().groups.iter().any(|g| g.linked.is_some()));
        assert!(programs(doc.data()) == before, "{deg} {mirror}");
    }
}

/// A second array of what an array repeats would take the first one's copies away.
#[test]
fn what_an_array_repeats_gets_no_second_one() {
    let g = GridArray {
        cols: 3,
        sx: 45.0,
        ..GridArray::default()
    };
    let mut doc = document(grid(OpKind::Online));
    let one = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let sel: Selection = [one, ObjectId::from_wire(3)].into();
    done(groups::array(&mut doc, &sel, g.clone()));
    let other = ObjectId::from_wire(4);
    for part in [[one].into(), ids(&[3]), sel, [one, other].into()] {
        let why = refused(&mut doc, |d| groups::array(d, &part, g.clone()));
        has(&why, "already repeats something of the selection");
    }
    done(groups::array(&mut doc, &[other].into(), g));
    assert_eq!(doc.data().arrays.len(), 2);
}

/// Loose originals of a live array with an inlay cannot be cut, and do not become so in a group.
#[test]
fn an_inlay_on_an_array_stays_refused() {
    for kind in [OpKind::Inlay, OpKind::Plug] {
        let mut doc = document(grid(kind));
        let g = GridArray {
            cols: 2,
            sx: 10.0,
            ..GridArray::default()
        };
        has(
            &refused(&mut doc, |d| groups::array(d, &ids(&[1, 2]), g.clone())),
            "an array cannot repeat it",
        );
        // the Array window makes none either, but a file can hold one
        commands::arrays::create_for(&mut doc, &ids(&[1, 2]), g.clone(), false).unwrap();
        assert!(doc.data().arrays.is_empty());
        scripted::run(&mut doc, None, |d| {
            patiocnc_core::arrays::create_for(d, &ids(&[1, 2]), g.clone())
        })
        .unwrap();
        assert!(program(doc.data(), Units::Metric).is_err());
        has(
            &refused(&mut doc, |d| groups::group(d, &ids(&[1, 2]))),
            "flatten the live array",
        );
        let mut doc = document(grid(kind));
        let one = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
        has(
            &refused(&mut doc, |d| groups::array(d, &[one].into(), g.clone())),
            "an array cannot repeat it",
        );
    }
}

/// A layer that is locked after its shapes were grouped locks the groups that hold them, at any depth.
#[test]
fn a_locked_layer_locks_the_groups_with_its_shapes() {
    let mut d = grid(OpKind::Online);
    let second = d.add_layer("Second");
    d.loops[0].lay = Some(second);
    let mut doc = document(d);
    let inner = one(&done(groups::group(&mut doc, &ids(&[1, 2]))));
    let outer = one(&done(groups::group(
        &mut doc,
        &[inner, ObjectId::from_wire(3)].into(),
    )));
    let copy = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 60.0],
    )));
    let free = one(&done(groups::group(&mut doc, &ids(&[7, 8]))));
    scripted::run(&mut doc, None, |d| {
        d.layers.iter_mut().find(|l| l.id == second).unwrap().locked = true
    })
    .unwrap();
    let sel: Selection = [outer].into();
    let words = "unlock that first";
    has(&refused(&mut doc, |d| groups::ungroup(d, &sel)), words);
    has(&refused(&mut doc, |d| groups::unlink(d, &sel)), words);
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &sel, free)),
        words,
    );
    has(
        &refused(&mut doc, |d| groups::add_to_group(d, &ids(&[5]), outer)),
        words,
    );
    has(
        &refused(&mut doc, |d| groups::remove_from_group(d, &ids(&[2]))),
        words,
    );
    has(
        &refused(&mut doc, |d| groups::group(d, &ids(&[1, 2]))),
        words,
    );
    has(&refused(&mut doc, |d| groups::fit_to_stock(d, &sel)), words);
    has(
        &refused(&mut doc, |d| {
            groups::resize_unlinked(d, &sel, [0.0, 0.0, 9.0, 9.0], [0.0, 0.0, 8.0, 8.0])
        }),
        words,
    );
    has(
        &refused(&mut doc, |d| {
            groups::array(
                d,
                &sel,
                GridArray {
                    cols: 2,
                    ..GridArray::default()
                },
            )
        }),
        words,
    );
    // its lock can be reached in the editor
    assert_eq!(why::groups::open(doc.data(), outer), None);
    scripted::run(&mut doc, None, |d| {
        d.layers.iter_mut().for_each(|l| l.locked = false)
    })
    .unwrap();
    done(groups::ungroup(&mut doc, &[copy].into()));
}
