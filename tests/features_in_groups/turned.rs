//! The place of a plug that came out of a turned group (G15): it stays where it is, linked.
use super::super::group_order::Rng;
use super::*;
use patiocnc_core::commands::project::put_plug_on_sheet;
use patiocnc_core::commands::{groups, modify};

/// Pockets of every kind of outline, one in the other, and their plug beside them or on a blank.
fn pockets(rng: &mut Rng, blank: bool) -> ProjectData {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    let at = |n: usize| 100.0 + n as f64 / 1000.0;
    let (x, y) = (at(rng.below(2000)), at(rng.below(2000)));
    let n = 3 + rng.below(40);
    let star = (0..n).map(|i| {
        let a = std::f64::consts::TAU * i as f64 / n as f64;
        let r = 10.0 + rng.below(9000) as f64 / 1000.0;
        [x + r * a.cos(), y + r * a.sin()]
    });
    let star: Vec<[f64; 2]> = star.collect();
    d.loops.push(shapes::new_poly(&star, true, None).unwrap());
    d.loops.push(shapes::new_circle(
        [x, y],
        4.0 + rng.below(3000) as f64 / 1000.0,
        None,
    ));
    if rng.below(2) == 0 {
        let r = [x + 30.0, y - 3.7, x + 41.3, y + 12.123];
        d.loops
            .push(shapes::new_rect([r[0], r[1]], [r[2], r[3]], 2.0, None));
    }
    patiocnc_core::ids::normalize(&mut d);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    linked::add_inlay(&mut d, &all, None).unwrap();
    if !blank {
        let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
        shapes::put_plug_on_sheet(&mut d, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    }
    let mut f = shapes::blank_project();
    f.data = d;
    Document::new(f, String::new()).data().clone()
}

fn plug(d: &ProjectData) -> &Feature {
    let mut all = d
        .groups
        .iter()
        .chain(d.parts.iter().flat_map(|p| &p.groups));
    all.find_map(|g| g.linked.as_ref()).unwrap()
}

/// What is cut, with the outlines in any order and from any point.
fn outlines(d: &ProjectData) -> Vec<Vec<[i64; 2]>> {
    let mut all: Vec<_> = sequence(d)
        .into_iter()
        .map(|l| {
            let mut p: Vec<[i64; 2]> = l.pts.chunks(2).map(|p| [p[0], p[1]]).collect();
            let first = (0..p.len()).min_by_key(|&k| p[k]).unwrap();
            p.rotate_left(first);
            p
        })
        .collect();
    all.sort();
    all
}

/// Whether the plug's outlines are, point for point, what its settings make now.
fn as_made(d: &ProjectData) -> bool {
    let own = d.loops.iter().filter(|l| l.grp.is_some());
    let made = plug(d).contours(d).unwrap();
    let made = made
        .iter()
        .map(|p| p.iter().flatten().copied().collect::<Vec<i64>>());
    own.map(|l| l.pts.clone()).eq(made)
}

/// `TURNED=20000` runs that many, `FROM=9000` starts there.
#[test]
fn a_group_with_an_inlay_is_broken_up_at_any_angle() {
    let n = std::env::var("TURNED").ok().and_then(|n| n.parse().ok());
    let mut placed = 0;
    let from = std::env::var("FROM").ok().and_then(|n| n.parse().ok());
    for seed in from.unwrap_or(0)..n.unwrap_or(150u64) {
        let mut rng = Rng(seed * 7919 + 5);
        let blank = rng.below(3) == 0;
        let d = pockets(&mut rng, blank);
        let mut held = doc(&d);
        let top = group(&mut held, &whole(&d));
        let turn = match rng.below(3) {
            0 => 90.0 * rng.below(4) as f64,
            1 => rng.below(360) as f64,
            _ => rng.below(360_000) as f64 / 1000.0,
        };
        let by = [rng.below(9999), rng.below(9999)].map(|n| n as f64 / 7919.0);
        edit(&mut held, |d| {
            let i = &mut d.instances[0];
            (i.x, i.y) = (i.x + 200.0 + by[0], i.y + 200.0 + by[1]);
            (i.rot_deg, i.mirror) = (turn, seed % 2 == 0);
        });
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed}");
        let before = held.data().clone();
        let one: Selection = [top].into_iter().collect();
        assert_eq!(why::break_shapes(&before, &one), None, "{seed} {turn}");
        held.take_follow_note();
        commands::break_into_shapes(&mut held, &one).unwrap();
        assert_eq!(held.take_follow_note(), None, "{seed} {turn}");
        assert!(held.data().instances.is_empty(), "{seed} {turn}");
        assert!(outlines(held.data()) == outlines(&before), "{seed} {turn}");
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}");
        let broken = held.data().clone();
        assert!(broken.groups[0].linked.is_some(), "{seed} {turn}");
        placed += usize::from(matches!(
            plug(&broken),
            Feature::InlayPlug {
                turn_deg: Some(_),
                ..
            }
        ));
        // saved and opened, undone and done again
        let again = load_project_with_report(&save_project(held.file()).unwrap())
            .unwrap()
            .0;
        let again = Document::new(again, String::new());
        assert!(again.data().loops == broken.loops, "{seed} {turn}: opened");
        assert!(
            again.data().groups == broken.groups,
            "{seed} {turn}: opened"
        );
        there_and_back(&mut held, &before);
        // in a group again, and turned back there
        let g = group(&mut held, &whole(&broken));
        assert!(
            outlines(held.data()) == outlines(&broken),
            "{seed} {turn}: grouped"
        );
        assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}: grouped");
        commands::break_into_shapes(&mut held, &[g].into_iter().collect()).unwrap();
        assert!(held.data().instances.is_empty());
        assert!(
            outlines(held.data()) == outlines(&broken),
            "{seed} {turn}: out"
        );
        // moved together, it goes along
        let was = held.data().clone();
        edit(&mut held, |d| {
            for l in &mut d.loops {
                shapes::translate(l, 12.0, 7.0);
            }
        });
        assert_eq!(check_cutting(held.data()), Ok(()));
        if !blank {
            let boxes = |d: &ProjectData| -> Vec<[f64; 4]> {
                d.loops.iter().filter_map(shapes::bbox).collect()
            };
            let now = boxes(held.data());
            for a in boxes(&was) {
                let by = [12.0, 7.0, 12.0, 7.0];
                let near = |b: &[f64; 4]| (0..4).all(|k| (a[k] + by[k] - b[k]).abs() < 0.0205);
                assert!(now.iter().any(near), "{seed} {turn}: {a:?} {now:?}");
            }
        }
        assert!(as_made(held.data()), "{seed} {turn}");
        // to the other place and back: an ordinary plug
        let (pocket, op) = (d.ops[0].id, d.ops[1].id);
        let (own, beside) = (PlugPlace::OwnBoard, PlugPlace::BesidePocket);
        for to in [&own, &beside, &own, &beside] {
            put_plug_on_sheet(&mut held, pocket, op, to).unwrap();
            assert_eq!(check_cutting(held.data()), Ok(()), "{seed} {turn}");
        }
        let plain = matches!(plug(held.data()), Feature::InlayPlug { turn_deg: None, .. });
        assert!(plain, "{seed} {turn}");
    }
    assert!(placed > 50);
}

/// `n` pockets of different sizes in a row and their plug beside them, in one group.
fn row(n: usize) -> (Document, Selection) {
    let mut d = shapes::blank_project().data;
    (d.stock.w, d.stock.h) = (900.0, 900.0);
    let rect = |k: usize| {
        let x = 300.0 + 40.0 * k as f64;
        shapes::new_rect([x, 300.0], [x + 20.0 + k as f64, 330.0], 0.0, None)
    };
    d.loops = (0..n).map(rect).collect();
    patiocnc_core::ids::normalize(&mut d);
    let all: Selection = d.loops.iter().map(|l| l.id).collect();
    linked::add_inlay(&mut d, &all, None).unwrap();
    let (pocket, plug) = (d.ops[0].id, d.ops[1].id);
    shapes::put_plug_on_sheet(&mut d, pocket, plug, &PlugPlace::BesidePocket).unwrap();
    let mut f = shapes::blank_project();
    f.data = d;
    let mut held = Document::new(f, String::new());
    let all = whole(held.data());
    let top = groups::group(&mut held, &all).unwrap().value.selection;
    (held, top)
}

/// The group editor's document, which draws the features again as it opens.
fn session(held: &Document, id: ObjectId) -> Document {
    let mut f = shapes::blank_project();
    f.data = patiocnc_core::parts::edit_session(held.data(), id).unwrap();
    Document::new(f, String::new())
}

fn programs(d: &ProjectData) -> [Vec<String>; 2] {
    use patiocnc_core::model::Units;
    [Units::Metric, Units::Imperial].map(|u| patiocnc_core::generate(d, u).unwrap().lines.to_vec())
}

fn turn_of(d: &ProjectData) -> Option<f64> {
    match plug(d) {
        Feature::InlayPlug { turn_deg, .. } => *turn_deg,
        _ => panic!("no plug"),
    }
}

/// Half a turn puts the outlines of the plug in another order than its settings make them. Every command keeps it linked, as it is, in
/// its cutting order and with the same program.
#[test]
fn an_inlay_of_several_outlines_stays_linked_after_half_a_turn() {
    type Turn = fn(&mut Document, &Selection);
    let turns: [Turn; 3] = [
        |d, top| {
            modify::mirror(d, top, true).unwrap();
        },
        |d, top| {
            modify::rotate(d, top, [350.0, 315.0], 180.0).unwrap();
        },
        |d, top| {
            modify::mirror(d, top, false).unwrap();
        },
    ];
    for n in 1..=3 {
        for (k, turn) in turns.iter().enumerate() {
            let at = format!("{n} outlines, turn {k}");
            let (mut held, top) = row(n);
            turn(&mut held, &top);
            let before = held.data().clone();
            let was = (sequence(&before).len(), programs(&before));
            let places =
                |d: &ProjectData| -> Vec<_> { sequence(d).iter().map(shapes::bbox).collect() };
            let same = |held: &Document, what: &str| {
                let d = held.data();
                assert_eq!(check_cutting(d), Ok(()), "{at}: {what}");
                assert!(places(d) == places(&before), "{at}: {what}, order");
                assert!(outlines(d) == outlines(&before), "{at}: {what}, outlines");
                assert!(
                    (sequence(d).len(), programs(d)) == was,
                    "{at}: {what}, program"
                );
                plug(d);
            };
            groups::ungroup(&mut held, &top).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert!(held.data().instances.is_empty());
            same(&held, "Ungroup");
            // only another order needs to be said: from another point the numbers are put right
            let other_order = n > 1 && k < 2;
            assert_eq!(turn_of(held.data()), other_order.then_some(0.0), "{at}");
            let again = load_project_with_report(&save_project(held.file()).unwrap());
            let again = Document::new(again.unwrap().0, String::new());
            assert!(again.data().loops == held.data().loops, "{at}: opened");
            // in a group again, turned back, and out of it
            let all = whole(held.data());
            let top = groups::group(&mut held, &all).unwrap().value.selection;
            same(&held, "Group again");
            turn(&mut held, &top);
            assert_eq!(check_cutting(held.data()), Ok(()), "{at}");
            let turned = held.data().clone();
            groups::ungroup(&mut held, &top).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert!(outlines(held.data()) == outlines(&turned), "{at}: back");

            let (mut held, top) = row(n);
            turn(&mut held, &top);
            commands::break_into_shapes(&mut held, &top).unwrap();
            same(&held, "Break into shapes");
            assert_eq!(held.take_follow_note(), None, "{at}");

            // a pocket has one plug: no copy of the group is made or unlinked, and nothing changes
            let (mut held, top) = row(n);
            turn(&mut held, &top);
            edit(&mut held, |d| {
                let copy =
                    patiocnc_core::parts::duplicate_instance(d, *top.first().unwrap(), 0.0, 200.0);
                let mut all = d.instances.iter_mut();
                all.find(|i| Some(i.id) == copy).unwrap().skip = true;
            });
            let two = held.data().clone();
            assert!(groups::unlink(&mut held, &top).is_err(), "{at}");
            assert!(groups::duplicate_independent(&mut held, &top, [0.0, 200.0]).is_err());
            assert!(groups::duplicate_linked(&mut held, &top, [0.0, 200.0]).is_err());
            assert!(*held.data() == two, "{at}: Unlink and Duplicate");
            same(&held, "Unlink and Duplicate");

            // Done in the editor, with and without an edit
            let (mut held, top) = row(n);
            turn(&mut held, &top);
            let id = *top.first().unwrap();
            let sub = session(&held, id);
            patiocnc_core::commands::parts::commit_session(&mut held, id, "Edit", sub.data())
                .unwrap();
            same(&held, "Done");
            let mut sub = session(&held, id);
            edit(&mut sub, |d| shapes::translate(&mut d.loops[0], 0.0, 3.0));
            patiocnc_core::commands::parts::commit_session(&mut held, id, "Edit", sub.data())
                .unwrap();
            assert_eq!(check_cutting(held.data()), Ok(()), "{at}: Done");
            assert!(outlines(held.data()) == outlines(sub.data()), "{at}: Done");
            groups::ungroup(&mut held, &top).unwrap_or_else(|e| panic!("{at}: {e}"));
            assert!(outlines(held.data()) == outlines(sub.data()), "{at}: Done");
        }
    }
}

/// A plug that came out of a turned group may be off by its rounding and no more, and only its own outlines will do.
#[test]
fn a_turned_plug_that_is_off_is_refused() {
    let (mut held, top) = row(2);
    modify::mirror(&mut held, &top, true).unwrap();
    groups::ungroup(&mut held, &top).unwrap();
    assert_eq!(turn_of(held.data()), Some(0.0));
    for (by, fits) in [(12, true), (-12, true), (13, false), (-13, false)] {
        let mut d = held.data().clone();
        let l = d.loops.iter_mut().rfind(|l| l.grp.is_some()).unwrap();
        l.pts.iter_mut().step_by(2).for_each(|x| *x += by);
        assert_eq!(check_cutting(&d).is_ok(), fits, "{by}");
    }
    // one outline twice, and the other not at all
    let mut d = held.data().clone();
    let own: Vec<usize> = (0..d.loops.len())
        .filter(|&k| d.loops[k].grp.is_some())
        .collect();
    d.loops[own[0]].pts = d.loops[own[1]].pts.clone();
    assert!(check_cutting(&d).is_err());
}

/// A plug that is turned already goes the other way in a mirrored group.
#[test]
fn a_turned_plug_comes_out_of_a_mirrored_group_in_its_place() {
    for first in [90.0, 33.0] {
        for (then, turn) in [(0.0, -first), (12.5, 12.5 - first)] {
            let (mut held, top) = row(2);
            modify::rotate(&mut held, &top, [350.0, 315.0], first).unwrap();
            groups::ungroup(&mut held, &top).unwrap();
            let near = |a: Option<f64>, b: f64| (a.unwrap() - b.rem_euclid(180.0)).abs() < 1e-6;
            assert!(near(turn_of(held.data()), first), "{first}");
            let all = whole(held.data());
            let top = groups::group(&mut held, &all).unwrap().value.selection;
            modify::mirror(&mut held, &top, true).unwrap();
            modify::rotate(&mut held, &top, [350.0, 315.0], then).unwrap();
            let before = held.data().clone();
            groups::ungroup(&mut held, &top).unwrap_or_else(|e| panic!("{first} {then}: {e}"));
            assert!(near(turn_of(held.data()), turn), "{first} {then}");
            assert!(outlines(held.data()) == outlines(&before), "{first} {then}");
            assert_eq!(check_cutting(held.data()), Ok(()), "{first} {then}");
        }
    }
}

/// A plug that turned with its group until it does not fit on its sheet: the refusal names that, and what it says to do helps.
#[test]
fn a_plug_that_turned_off_its_blank_is_said_to() {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    (d.stock.w, d.stock.h) = (91.0, 91.0);
    d.loops = vec![shapes::new_rect([8.0, 8.0], [83.0, 83.0], 0.0, None)];
    patiocnc_core::ids::normalize(d);
    let square = Selection::from([d.loops[0].id]);
    linked::add_inlay(d, &square, None).unwrap();
    (d.stock.w, d.stock.h) = (200.0, 200.0);
    let board = |d: &ProjectData| (d.sheets[0].stock.w, d.sheets[0].stock.h);
    assert_eq!(board(d), (91.0, 91.0));
    // out of the way of the stock
    d.sheets[0].x = 250.0;
    let mut loose = Document::new(f.clone(), String::new());
    let mut doc = Document::new(f, String::new());
    let all = doc.data().loops.iter().map(|l| l.id).collect();
    let top = group(&mut doc, &all);
    let refused = |doc: &Document| sheets::generate(doc.data(), Units::Metric).err();
    let turn = |doc: &mut Document, deg: f64| {
        edit(doc, |d| {
            let i = d.instances.iter_mut().find(|i| i.id == top);
            i.unwrap().rot_deg = deg;
        })
    };
    assert_eq!(refused(&doc), None);
    // too large a pocket, loose and in a group that is not turned: there is nothing to turn back
    let enlarge = |loops: &mut Vec<LoopData>| {
        let l = loops.iter_mut().find(|l| l.grp.is_none()).unwrap();
        let large = shapes::new_rect([8.0, 8.0], [108.0, 108.0], 0.0, None);
        (l.pts, l.rc) = (large.pts, large.rc);
    };
    let off = |doc: &Document| {
        let said = refused(doc).expect("a refusal");
        assert!(said.contains("does not fit on its sheet"), "{said}");
        said.contains("Turn its group back")
    };
    edit(&mut loose, |d| enlarge(&mut d.loops));
    assert!(!off(&loose));
    edit(&mut doc, |d| enlarge(&mut d.parts[0].loops));
    assert!(!off(&doc));
    doc.undo(Scope::All).unwrap();
    turn(&mut doc, 30.0);
    assert!(off(&doc));
    let said = refused(&doc).expect("a refusal");
    assert!(said.contains("does not fit on its sheet"), "{said}");
    // the ways out that it gives: the group back, a smaller pocket, or a larger sheet with the plug in its middle
    turn(&mut doc, 0.0);
    assert_eq!(refused(&doc), None);
    turn(&mut doc, 30.0);
    edit(&mut doc, |d| {
        let l = d.parts[0].loops.iter_mut().find(|l| l.grp.is_none());
        let l = l.unwrap();
        let c = shapes::bbox(l).unwrap();
        let c = [(c[0] + c[2]) / 2.0, (c[1] + c[3]) / 2.0];
        let small = shapes::new_rect(c.map(|v| v - 25.0), c.map(|v| v + 25.0), 0.0, None);
        (l.pts, l.rc) = (small.pts, small.rc);
    });
    assert_eq!(refused(&doc), None);
    doc.undo(Scope::All).unwrap();
    assert_eq!(refused(&doc).as_ref(), Some(&said));
    let mut larger = doc.data().sheets[0].stock.clone();
    (larger.w, larger.h) = (120.0, 120.0);
    let id = doc.data().sheets[0].id;
    patiocnc_core::commands::sheets::set_stock(&mut doc, id, larger).unwrap();
    assert_eq!(refused(&doc), Some(said), "the plug keeps its place");
    edit(&mut doc, |d| {
        let mut all = d.parts[0].groups.iter_mut();
        let f = all.find_map(|g| g.linked.as_mut()).unwrap();
        f.set_plug_center([60.0; 2]);
    });
    assert_eq!(refused(&doc), None);
}
