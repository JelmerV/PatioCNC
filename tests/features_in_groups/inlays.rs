//! The plug of a linked inlay fits its pocket, whatever is done to the group they are in: a command keeps the two together or is
//! refused, and a project whose plug would not fit makes no program.
use super::super::group_order::Rng;
use super::*;
use patiocnc_core::commands::project::put_plug_on_piece;
use patiocnc_core::nesting;
use patiocnc_core::pieces::default_piece;

/// Two pockets without any symmetry, and their plug on a blank or beside them.
fn odd_inlay(blank: bool, by_layer: bool) -> ProjectData {
    let mut d = inlay(blank, by_layer);
    for l in d.loops.iter_mut().filter(|l| ids(&[1, 5]).contains(&l.id)) {
        let b = shapes::bbox(l).unwrap();
        let at = |x: f64, y: f64| [b[0] + x, b[1] + y];
        let pts = [at(0.0, 0.0), at(12.0, 0.0), at(12.0, 5.0), at(3.0, 9.0)];
        l.pts = shapes::new_poly(&pts, true, None).unwrap().pts;
        (l.rc, l.start) = (None, None);
    }
    let file = ProjectFile {
        data: d,
        ..shapes::blank_project()
    };
    Document::new(file, String::new()).data().clone()
}

/// The stock-coordinate outlines operation `op` cuts.
fn cut_by(d: &ProjectData, op: OperationId) -> Vec<Vec<[i64; 2]>> {
    let e = patiocnc_core::expand::cutting(d);
    let e = e.as_ref();
    let op = e.ops.iter().find(|o| o.id == op).unwrap();
    let cut = e.loops.iter().filter(|l| e.op_cuts(op, l));
    cut.map(|l| l.pts.chunks(2).map(|p| [p[0], p[1]]).collect())
        .collect()
}

/// Whether the outlines of the plug are those of the pocket, each once, as in a mirror and moved together. To 0.02 mm: a turned group
/// is on a grid of its own.
fn fits(pocket: &[Vec<[i64; 2]>], plug: &[Vec<[i64; 2]>]) -> bool {
    if pocket.len() != plug.len() {
        return false;
    }
    let turned = |deg: f64| {
        // the mirror image may be turned with its group: the plug fits all the same when it is taken out and turned over
        let (s, c) = deg.to_radians().sin_cos();
        let mut p: Vec<Vec<[f64; 2]>> = (pocket.iter())
            .map(|l| {
                let at = |p: &[i64; 2]| {
                    let (x, y) = (-p[0] as f64, p[1] as f64);
                    [x * c - y * s, x * s + y * c]
                };
                l.iter().map(at).collect()
            })
            .collect();
        let corner = |ls: &[Vec<[f64; 2]>]| {
            let all = || ls.iter().flatten();
            let min = |k: usize| all().map(|p| p[k]).fold(f64::MAX, f64::min);
            [min(0), min(1)]
        };
        let q: Vec<Vec<[f64; 2]>> = (plug.iter())
            .map(|l| l.iter().map(|p| [p[0] as f64, p[1] as f64]).collect())
            .collect();
        let (a, b) = (corner(&p), corner(&q));
        for v in p.iter_mut().flatten() {
            *v = [v[0] - a[0] + b[0], v[1] - a[1] + b[1]];
        }
        let near = |v: &[f64; 2], w: &[f64; 2]| (v[0] - w[0]).hypot(v[1] - w[1]) < 20.0;
        let same = |v: &[[f64; 2]], w: &[[f64; 2]]| {
            v.len() == w.len() && v.iter().all(|x| w.iter().any(|y| near(x, y)))
        };
        p.iter()
            .all(|v| q.iter().filter(|w| same(v, w)).count() == 1)
    };
    let y = &pocket[0];
    let edge = |l: &[[i64; 2]]| {
        let far = |k: usize| {
            let (a, b) = (l[k], l[(k + 1) % l.len()]);
            let v = [(b[0] - a[0]) as f64, (b[1] - a[1]) as f64];
            (v[0].hypot(v[1]), v[1].atan2(v[0]).to_degrees())
        };
        (0..l.len())
            .map(far)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap()
            .1
    };
    let mirrored: Vec<[i64; 2]> = y.iter().rev().map(|p| [-p[0], p[1]]).collect();
    // whichever outline of the plug is that of the first pocket
    plug.iter().any(|x| turned(edge(x) - edge(&mirrored)))
}

/// Each linked pocket that is cut has one plug, and it fits: checked on what the program is made from.
fn check(d: &ProjectData, what: &str) -> bool {
    if check_cutting(d).is_err() || !parts::inlay_conflicts(d).is_empty() {
        return false;
    }
    let groups = d
        .groups
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.groups));
    for f in groups.filter_map(|g| g.linked.as_ref()) {
        if let Feature::InlayPlug { pocket, plug, .. } = f {
            let (a, b) = (cut_by(d, *pocket), cut_by(d, *plug));
            // a group that is not cut has neither
            assert!(
                a.is_empty() && b.is_empty() || fits(&a, &b),
                "{what}: {a:?} {b:?}"
            );
        }
    }
    // and no pocket without one: nothing in these projects unlinks an inlay
    for o in d.ops.iter().filter(|o| o.p.kind == OpKind::Inlay) {
        let groups = d
            .groups
            .iter()
            .chain(d.parts.iter().flat_map(|p| &p.groups));
        let linked = groups
            .filter_map(|g| g.linked.as_ref())
            .any(|f| matches!(f, Feature::InlayPlug { pocket, .. } if *pocket == o.id));
        assert!(
            linked || cut_by(d, o.id).is_empty(),
            "{what}: a pocket without a plug"
        );
    }
    true
}

fn one(i: ObjectId) -> Selection {
    [i].into_iter().collect()
}

/// Puts everything on the drawing that is an instance in one group.
fn nest(doc: &mut Document) -> ObjectId {
    edit(doc, |d| {
        let outer = patiocnc_core::ids::fresh(d);
        let children = std::mem::take(&mut d.instances);
        d.parts.push(PartDef {
            id: outer,
            name: "Outer".into(),
            children,
            ..PartDef::default()
        });
        let top = patiocnc_core::ids::fresh(d);
        d.instances.push(PartInstance {
            id: top,
            part: outer,
            ..PartInstance::default()
        });
        top
    })
}

#[test]
fn the_plug_goes_to_a_separate_piece_and_back_in_a_group_as_on_the_drawing() {
    for by_layer in [false, true] {
        for blank in [true, false] {
            let d = odd_inlay(blank, by_layer);
            let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
            let (mut loose, mut held) = (doc(&d), doc(&d));
            group(&mut held, &whole(&d));
            for (on, x) in [
                (!blank, 210.0),
                (blank, 210.0),
                (true, 210.0),
                (true, 230.5),
                (false, 0.0),
            ] {
                let before = held.data().clone();
                for doc in [&mut loose, &mut held] {
                    let piece = on.then(|| PlugPiece {
                        x,
                        ..default_piece(&d.stock)
                    });
                    put_plug_on_piece(doc, pocket, plug, piece).unwrap();
                }
                assert!(held.data().loops.len() + whole(&d).len() == d.loops.len());
                assert!(sequence(held.data()) == sequence(loose.data()));
                assert!(programs(held.data()) == programs(loose.data()));
                assert!(check(held.data(), "moved"));
                if *held.data() != before {
                    there_and_back(&mut held, &before);
                }
            }
        }
    }
}

/// The same for an inlay whose plug is not linked: its shapes stay in the group.
#[test]
fn an_unlinked_plug_in_a_group_is_made_again_there() {
    let mut d = base();
    shapes::add_inlay(&mut d, &ids(&[1]));
    patiocnc_core::ids::normalize(&mut d);
    let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
    let sel: Selection = (d.loops.iter())
        .filter(|l| l.id == id(1) || l.uses_operation(plug))
        .map(|l| l.id)
        .collect();
    assert_eq!(sel.len(), 2);
    for turn in [0.0, 90.0] {
        let mut held = doc(&d);
        let top = group(&mut held, &sel);
        edit(&mut held, |d| {
            parts::rotate_instances(d, &one(top), [100.0, 100.0], turn)
        });
        let mut loose = doc(held.data());
        commands::break_into_shapes(&mut loose, &one(top)).unwrap();
        for on in [true, false] {
            for doc in [&mut held, &mut loose] {
                let piece = on.then(|| default_piece(&d.stock));
                put_plug_on_piece(doc, pocket, plug, piece).unwrap();
            }
            assert_eq!(held.data().parts[0].loops.len(), 2);
            let sorted = |d: &ProjectData| {
                let mut all = cut_by(d, plug);
                all.sort();
                all
            };
            assert_eq!(sorted(held.data()), sorted(loose.data()));
            assert_eq!(sorted(held.data()).len(), 1);
        }
    }
}

#[test]
fn a_turned_group_is_broken_up_with_the_plug_in_its_place_or_not_at_all() {
    let (mut broken, mut refused) = (0, 0);
    for by_layer in [false, true] {
        for blank in [true, false] {
            let d = odd_inlay(blank, by_layer);
            for mirror in [false, true] {
                for turn in [0.0, 37.0, 90.0, 180.0] {
                    let what = format!("layer {by_layer}, blank {blank}, mirror {mirror}, {turn}");
                    let mut held = doc(&d);
                    let top = group(&mut held, &whole(&d));
                    edit(&mut held, |d| {
                        let i = &mut d.instances[0];
                        (i.rot_deg, i.mirror) = (turn, mirror);
                        (i.x, i.y) = (i.x + 0.0123, i.y + 40.4567);
                    });
                    assert!(
                        check(held.data(), &what),
                        "{what}: {:?}",
                        check_cutting(held.data())
                    );
                    let before = held.data().clone();
                    let why = why::break_shapes(&before, &one(top));
                    commands::break_into_shapes(&mut held, &one(top)).unwrap();
                    // the mirror image of a turned pocket is turned the other way: only half a turn makes no difference
                    let same = blank || turn == 0.0 || turn == 180.0;
                    assert_eq!(why.is_none(), same, "{what}: {why:?}");
                    if !same {
                        assert_eq!(*held.data(), before, "{what}");
                        refused += 1;
                        continue;
                    }
                    broken += 1;
                    assert_eq!(held.take_follow_note(), None, "{what}");
                    cut_in_place(held.data(), &before, &what);
                    assert!(check(held.data(), &what), "{what}");
                    there_and_back(&mut held, &before);
                    // and it follows
                    let g = held
                        .data()
                        .groups
                        .iter()
                        .find(|g| g.linked.is_some())
                        .unwrap();
                    let source = linked::sources_of(held.data(), g.id)[0];
                    let was = cut_by(held.data(), d.ops[2].id);
                    edit(&mut held, |d| change_source(d, source));
                    assert_ne!(cut_by(held.data(), d.ops[2].id), was, "{what}");
                    assert!(check(held.data(), &what), "{what}");
                }
            }
        }
    }
    assert!(broken > 0 && refused > 0);
}

#[test]
fn a_feature_that_cannot_stay_linked_is_named_and_undo_links_it_again() {
    for (name, d) in features() {
        if name.starts_with("inlay") {
            continue;
        }
        let linked = |d: &ProjectData| {
            let all = d
                .groups
                .iter()
                .chain(d.parts.iter().flat_map(|p| &p.groups));
            all.filter(|g| g.linked.is_some()).count()
        };
        for (turn, mirror) in [
            (0.0, false),
            (0.0, true),
            (90.0, false),
            (180.0, false),
            (37.0, true),
        ] {
            let mut held = doc(&d);
            let top = group(&mut held, &whole(&d));
            edit(&mut held, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (turn, mirror)
            });
            held.take_follow_note();
            let before = held.data().clone();
            commands::break_into_shapes(&mut held, &one(top)).unwrap();
            let gone = linked(&before) - linked(held.data());
            let note = held.take_follow_note();
            assert_eq!(
                note.is_some(),
                gone > 0,
                "{name}, {turn} {mirror}: {note:?}"
            );
            for g in before
                .parts
                .iter()
                .flat_map(|p| &p.groups)
                .filter(|_| gone == linked(&before))
            {
                assert!(note.as_ref().unwrap().contains(&g.name));
            }
            assert_eq!(
                check_cutting(held.data()),
                Ok(()),
                "{name}, {turn} {mirror}"
            );
            held.undo(Scope::All).unwrap();
            assert_eq!(linked(held.data()), linked(&before));
            assert_eq!(held.data().parts, before.parts);
        }
    }
}

/// A fillet of chosen corners goes by the numbers of its source's points. When that source is itself made again, the rounded corner
/// stays the one that was chosen, or the link goes with a word.
#[test]
fn a_chosen_corner_stays_the_same_corner_after_breaking_a_turned_group() {
    let mut linked = 0;
    for turn in [0.0, 90.0, 180.0, 270.0] {
        for mirror in [false, true] {
            let mut d = base();
            let inside = Feature::Offset {
                offset: LinkedOffset {
                    source: id(1),
                    distance_mm: 2.0,
                    side: OffsetSide::Inside,
                },
            };
            let inner = add(&mut d, inside);
            let mut round = fillet(inner, &[0]);
            if let Feature::Fillet { radius_mm, .. } = &mut round {
                *radius_mm = 1.5;
            }
            add(&mut d, round);
            let mut held = doc(&d);
            let top = group(&mut held, &whole(&d));
            edit(&mut held, |d| {
                (d.instances[0].rot_deg, d.instances[0].mirror) = (turn, mirror);
            });
            let mut broken = doc(held.data());
            commands::break_into_shapes(&mut broken, &one(top)).unwrap();
            if broken.take_follow_note().is_some() {
                continue;
            }
            linked += 1;
            for doc in [&mut held, &mut broken] {
                edit(doc, |d| {
                    let groups = d
                        .groups
                        .iter()
                        .chain(d.parts.iter().flat_map(|p| &p.groups));
                    let source = groups
                        .filter_map(|g| g.linked.as_ref())
                        .find(|f| matches!(f, Feature::Offset { .. }))
                        .and_then(|f| f.sources().next());
                    let all = d
                        .loops
                        .iter_mut()
                        .chain(d.parts.iter_mut().flat_map(|p| &mut p.loops));
                    let l = all.into_iter().find(|l| Some(l.id) == source).unwrap();
                    let b = shapes::bbox(l).unwrap();
                    let centre = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                    shapes::scale_about(l, centre[0], centre[1], 1.2, 1.2);
                });
            }
            let points = |d: &ProjectData| -> Vec<[i64; 2]> {
                let all = sequence(d).into_iter().flat_map(|l| l.pts);
                let all: Vec<i64> = all.collect();
                all.chunks(2).map(|p| [p[0], p[1]]).collect()
            };
            let (a, b) = (points(held.data()), points(broken.data()));
            assert_eq!(a.len(), b.len());
            let near =
                |p: &[i64; 2], q: &[i64; 2]| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()) <= 5;
            let lost = a.iter().find(|p| !b.iter().any(|q| near(p, q)));
            assert_eq!(lost, None, "{turn} {mirror}");
        }
    }
    assert!(linked > 0);
}

/// A mirrored text is outlines only: that it no longer follows its shape is said too.
#[test]
fn a_mirrored_text_that_followed_a_shape_is_named() {
    let d = super::sets::sets();
    for mirror in [false, true] {
        let mut held = doc(&d);
        let top = group(&mut held, &super::sets::set(&d, true));
        edit(&mut held, |d| d.instances[0].mirror = mirror);
        commands::break_into_shapes(&mut held, &one(top)).unwrap();
        let note = held.take_follow_note();
        assert_eq!(note.is_some_and(|n| n.contains("HELLO")), mirror);
    }
}

/// Two groups that share the pocket operation, in one group: refused, and breaking up the outer one does not hide it.
#[test]
fn an_outer_group_whose_groups_share_a_pocket_stays_whole() {
    for blank in [true, false] {
        let d = odd_inlay(blank, false);
        let mut held = doc(&d);
        let top = group(&mut held, &whole(&d));
        let copy = edit(&mut held, |d| parts::duplicate_instance(d, top, 0.0, 130.0)).unwrap();
        commands::make_unique(&mut held, &one(copy)).unwrap();
        let outer = nest(&mut held);
        assert!(check_cutting(held.data()).is_err());
        assert!(why::break_shapes(held.data(), &one(outer)).is_some());
        let before = held.data().clone();
        commands::break_into_shapes(&mut held, &one(outer)).unwrap();
        assert_eq!(*held.data(), before);
        // with one of the two not cut, that one stays a group
        edit(&mut held, |d| {
            let p = d.parts.iter_mut().find(|p| !p.children.is_empty()).unwrap();
            p.children[1].skip = true;
        });
        assert!(check(held.data(), "one is not cut"));
        assert_eq!(why::break_shapes(held.data(), &one(outer)), None);
        commands::break_into_shapes(&mut held, &one(outer)).unwrap();
        assert!(check(held.data(), "broken up"));
        let rest = held.data().instances[0].id;
        edit(&mut held, |d| parts::set_skip(d, &one(rest), false));
        assert!(
            check_cutting(held.data()).is_err(),
            "cut again, it is refused"
        );
    }
}

/// On the drawing too, a pocket is not cut where no plug follows it.
#[test]
fn a_loose_inlay_does_not_cut_a_pocket_in_a_group_and_has_one_plug() {
    let d = odd_inlay(true, false);
    let mut held = doc(&d);
    group(&mut held, &ids(&[9]));
    edit(&mut held, |d| {
        let pocket = d.ops[1].id;
        d.parts[0].loops[0].set_operation(Some(pocket));
    });
    let e = check_cutting(held.data()).unwrap_err();
    assert!(e.contains("in a group"), "{e}");
    edit(&mut held, |d| d.instances[0].skip = true);
    assert_eq!(check_cutting(held.data()), Ok(()));
    let mut two = d.clone();
    let mut g = two.groups[0].clone();
    g.id += 1;
    let more: Vec<_> = (two.loops.iter().filter(|l| l.grp == Some(g.id - 1)))
        .map(|l| LoopData {
            id: ObjectId::NONE,
            grp: Some(g.id),
            ..l.clone()
        })
        .collect();
    two.groups.push(g);
    two.loops.extend(more);
    patiocnc_core::ids::normalize(&mut two);
    let e = check_cutting(&two).unwrap_err();
    assert!(e.contains("second plug"), "{e}");
}

#[test]
fn no_sequence_of_commands_makes_a_plug_that_does_not_fit() {
    let (mut accepted, mut refused, mut loose) = (0, 0, 0);
    for seed in 0..300 {
        let mut rng = Rng(seed);
        let d = odd_inlay(rng.below(2) == 0, rng.below(2) == 0);
        let (pocket, plug) = (d.ops[1].id, d.ops[2].id);
        let mut held = doc(&d);
        for step in 0..14 {
            let d = held.data();
            let what = rng.below(12);
            let place = format!("seed {seed}, step {step}, {what}");
            let before = d.clone();
            let i = (!d.instances.is_empty()).then(|| d.instances[rng.below(d.instances.len())].id);
            let at = [rng.below(3000) as f64 / 7.0, rng.below(200) as f64];
            match (what, i) {
                (0 | 1, _) => {
                    let sel = whole(d);
                    if !sel.is_empty() && why::make_part(d, &sel).is_none() {
                        group(&mut held, &sel);
                    }
                }
                (2, _) => {
                    let piece = (rng.below(3) > 0).then(|| PlugPiece {
                        x: 200.0 + rng.below(50) as f64,
                        ..default_piece(&d.stock)
                    });
                    put_plug_on_piece(&mut held, pocket, plug, piece).unwrap();
                }
                (_, None) => continue,
                (3, Some(i)) => {
                    edit(&mut held, |d| parts::duplicate_instance(d, i, 1.0, at[1]));
                }
                (4, Some(i)) => {
                    commands::make_unique(&mut held, &one(i)).unwrap();
                }
                (5, _) => {
                    nest(&mut held);
                }
                (6 | 7, Some(i)) => {
                    let why = why::break_shapes(d, &one(i));
                    commands::break_into_shapes(&mut held, &one(i)).unwrap();
                    assert_eq!(why.is_some(), *held.data() == before, "{place}");
                    loose += usize::from(why.is_none());
                }
                (8, Some(i)) => {
                    let deg = [90.0, 180.0, 37.0, -37.0][rng.below(4)];
                    edit(&mut held, |d| parts::rotate_instances(d, &one(i), at, deg));
                }
                (9, Some(i)) => {
                    edit(&mut held, |d| {
                        parts::mirror_instances(d, &one(i), at[1] > 100.0)
                    });
                }
                (10, Some(i)) => {
                    let skip = rng.below(2) == 0;
                    edit(&mut held, |d| parts::set_skip(d, &one(i), skip));
                }
                (_, Some(i)) if d.instances.len() > 1 => {
                    edit(&mut held, |d| parts::delete_instances(d, &one(i)));
                }
                _ => continue,
            }
            assert!(nesting::check(held.data()).is_ok());
            match check(held.data(), &place) {
                true => accepted += 1,
                false => refused += 1,
            }
            if *held.data() != before && rng.below(4) == 0 {
                there_and_back(&mut held, &before);
            }
        }
    }
    assert!(accepted > 500 && refused > 300 && loose > 100);
}
