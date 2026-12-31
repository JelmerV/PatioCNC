//! Linked features, generated sets, texts, reliefs, native curves and flipped flutes through the group commands.
use super::super::features_in_groups::{features, sets, whole};
use super::super::flute_flip;
use super::*;
use patiocnc_core::curve::Contour;
use patiocnc_core::generate;
use patiocnc_core::model::generated::Generated;
use patiocnc_core::{commands, parts, shapes::linked};

/// Groups `sel` with another shape, puts the group in one with a third, takes `sel` out again step by step and ungroups the rest: every
/// step cuts the same and names nothing that is lost, and at the end the project is what it was.
fn there_and_back(d: &ProjectData, sel: &Selection, what: &str) {
    let mut doc = document(d.clone());
    let start = doc.data().clone();
    let (cut, order) = (programs(&start), shapes_cut(&start));
    let check = |doc: &mut Document, step: &str, a: Answer| {
        let a = a.unwrap_or_else(|e| panic!("{what}, {step}: {e}")).value;
        assert!(a.notices.is_empty(), "{what}, {step}: {:?}", a.notices);
        assert!(
            shapes_cut(doc.data()) == order,
            "{what}, {step}: other shapes"
        );
        assert!(programs(doc.data()) == cut, "{what}, {step}: other program");
        a
    };
    let mut free = start
        .loops
        .iter()
        .filter(|l| !sel.contains(&l.id) && l.grp.is_none());
    let (x, y) = (free.next().unwrap().id, free.next().unwrap().id);
    let mut all = sel.clone();
    all.insert(x);
    let g = groups::group(&mut doc, &all);
    let g = one(&check(&mut doc, "group", g));
    let outer = groups::group(&mut doc, &[g, y].into());
    let outer = one(&check(&mut doc, "nest", outer));
    // one of its own in the group, and out of that again
    let units: Vec<ObjectId> = sel.iter().copied().collect();
    let inner = groups::group(&mut doc, &all);
    assert!(inner.is_err() || !units.is_empty(), "{what}");
    if let Ok(inner) = inner {
        let inner = one(&inner.value);
        let a = groups::ungroup(&mut doc, &[inner].into());
        check(&mut doc, "ungroup in a group", a);
    }
    let text = save_project(&project_for_save(doc.file(), "x")).unwrap();
    assert!(
        programs(&load_project(&text).unwrap().data) == cut,
        "{what}: opened"
    );
    for step in ["to the outer group", "to the drawing"] {
        let a = groups::remove_from_group(&mut doc, sel);
        check(&mut doc, step, a);
    }
    let a = groups::add_to_group(&mut doc, sel, outer);
    check(&mut doc, "back in", a);
    let a = groups::ungroup(&mut doc, &[outer].into());
    check(&mut doc, "ungroup", a);
    if doc.data().instances.iter().any(|i| i.id == g) {
        let a = groups::ungroup(&mut doc, &[g].into());
        check(&mut doc, "ungroup the inner", a);
    }
    assert!(doc.data().parts.is_empty() && doc.data().instances.is_empty());
    // the shapes of the drawing by id: a feature's come back in the order it makes them
    let shapes = |d: &ProjectData| {
        let mut v = d.loops.clone();
        v.sort_by_key(|l| l.id);
        v
    };
    assert!(shapes(&start) == shapes(doc.data()), "{what}: other shapes");
    assert_eq!(start.groups.len(), doc.data().groups.len(), "{what}");
    while doc.undo(Scope::All).is_some() {}
    assert!(same(&start, doc.data()), "{what}: undone");
}

#[test]
fn linked_features_go_in_and_out() {
    for (name, d) in features() {
        there_and_back(&d, &whole(&d), name);
    }
}

#[test]
fn a_box_and_a_text_along_a_shape_go_in_and_out() {
    let d = sets::sets();
    let (cut, text) = (sets::set(&d, false), sets::set(&d, true));
    there_and_back(&d, &cut, "box");
    there_and_back(&d, &text, "text");
    let mut both = cut.clone();
    both.extend(&text);
    there_and_back(&d, &both, "both");
    // a part of the box, and the shape without its text
    let mut doc = document(d);
    let mut some: Selection = cut.into_iter().skip(1).collect();
    some.extend(ids(&[1]));
    refused(&mut doc, |d| groups::group(d, &some));
    refused(&mut doc, |d| groups::group(d, &ids(&[1, 9])));
}

#[test]
fn a_relief_still_follows_the_shapes_it_is_made_from_in_a_group() {
    let mut d = grid(OpKind::Online);
    let record =
        serde_json::json!({"v": 1, "sources": [{"shape": 4, "height": 3.0, "profile": "flat"}]});
    d.groups.push(ShapeGroup {
        id: 7,
        name: "Relief".into(),
        locked: false,
        text: None,
        linked: None,
        generated: Some(Generated::ReliefShapes(
            serde_json::from_value(record).unwrap(),
        )),
    });
    let mut doc = document(d);
    let recipe = doc.data().groups.clone();
    done(groups::group(&mut doc, &ids(&[4, 5])));
    assert!(doc.data().groups == recipe);
    done(groups::group(&mut doc, &ids(&[1, 6])));
    assert!(doc.data().groups == recipe);
}

/// The grid with curves instead of shapes 2 and 6: one closed, one open, both with an arc's error bound.
fn curves() -> ProjectData {
    let mut d = grid(OpKind::Online);
    let closed = Contour::new([81.0, 31.0])
        .cubic([81.5, 45.25], [90.125, 52.0], [104.0, 51.0])
        .cubic([106.0, 40.0], [99.0, 33.0], [81.0, 31.0])
        .close()
        .unwrap();
    let open = Contour::new([131.0, 81.0])
        .cubic([140.0, 99.0], [150.0, 71.0], [153.0, 99.5])
        .line([133.0, 103.0]);
    for (k, c) in [(1, closed), (5, open)] {
        d.loops[k].set_native(c, Some(0.004)).unwrap();
        assert!(d.loops[k].is_native());
    }
    patiocnc_core::persistence::validate_and_normalize(&mut d);
    d
}

fn shape(d: &ProjectData, id: ObjectId) -> &LoopData {
    let held = d.parts.iter().flat_map(|p| &p.loops);
    d.loops.iter().chain(held).find(|l| l.id == id).unwrap()
}

#[test]
fn curves_stay_curves() {
    let mut doc = document(curves());
    let start = doc.data().clone();
    let native = ids(&[2, 6]);
    let as_was = |d: &ProjectData| {
        for &id in &native {
            let (a, b) = (shape(&start, id), shape(d, id));
            assert!(a.cv == b.cv && a.pts == b.pts, "{id:?}");
        }
    };
    let g = one(&done(groups::group(&mut doc, &ids(&[2, 6, 9]))));
    as_was(doc.data());
    let outer = one(&done(groups::group(
        &mut doc,
        &[g, ObjectId::from_wire(1)].into(),
    )));
    as_was(doc.data());
    let copy = one(&done(groups::duplicate_independent(
        &mut doc,
        &[outer].into(),
        [0.0, 7.125],
    )));
    // moved and resized they are the curves that loose ones would be
    let new = [20.0, 20.0, 95.5, 141.0];
    for id in [outer, copy] {
        let mut loose = document(doc.data().clone());
        commands::parts::break_into_shapes(&mut loose, &[id].into()).unwrap();
        while let Some(i) = loose
            .data()
            .instances
            .iter()
            .find(|i| i.id != copy && i.id != outer)
            .map(|i| i.id)
        {
            commands::parts::break_into_shapes(&mut loose, &[i].into()).unwrap();
        }
        let before: Selection = doc.data().loops.iter().map(|l| l.id).collect();
        let all: Selection = loose
            .data()
            .loops
            .iter()
            .map(|l| l.id)
            .filter(|id| !before.contains(id))
            .collect();
        assert_eq!(all.len(), 4);
        let old = parts::selection_bbox(doc.data(), &[id].into()).unwrap();
        let orig: Vec<(ObjectId, LoopData)> = loose
            .data()
            .loops
            .iter()
            .map(|l| (l.id, l.clone()))
            .collect();
        commands::modify::resize_drag(&mut loose, &all, &orig, old, new).unwrap();
        done(groups::resize_unlinked(&mut doc, &[id].into(), old, new));
        let cut = |d: &ProjectData| {
            let mut v: Vec<(Vec<i64>, bool, _)> = shapes_cut(d)
                .into_iter()
                .map(|l| (l.pts.to_vec(), l.is_native(), l.cv.clone()))
                .collect();
            // two that lie on each other can differ in the last digit of a curve
            v.sort_by_cached_key(|c| (c.0.clone(), format!("{:?}", c.2)));
            v
        };
        assert!(
            cut(loose.data()) == cut(doc.data()),
            "not resized as loose shapes"
        );
        assert_eq!(
            shapes_cut(doc.data())
                .iter()
                .filter(|l| l.is_native())
                .count(),
            if id == copy || doc.data().instances.len() > 1 {
                4
            } else {
                2
            }
        );
    }
}

#[test]
fn flips_follow_through_every_command() {
    let mut f = flute_flip::project();
    flute_flip::flute_mut(&mut f.data).flip = vec![flute_flip::id(2)];
    let mut doc = Document::new(f, String::new());
    let start = doc.data().clone();
    let text = |d: &ProjectData| generate(d, Units::Metric).unwrap().lines.clone();
    let cut = text(&start);
    let turned = |d: &ProjectData| flute_flip::turned(d);
    let g = one(&done(groups::group(&mut doc, &ids(&[2, 3]))));
    let outer = one(&done(groups::group(
        &mut doc,
        &[g, ObjectId::from_wire(1)].into(),
    )));
    assert_eq!(text(doc.data()), cut);
    done(groups::remove_from_group(&mut doc, &ids(&[2])));
    done(groups::remove_from_group(&mut doc, &ids(&[2])));
    assert_eq!(text(doc.data()), cut);
    done(groups::add_to_group(&mut doc, &ids(&[2]), outer));
    assert_eq!(text(doc.data()), cut);
    // copies have flips of their own, linked or not
    let linked = one(&done(groups::duplicate_linked(
        &mut doc,
        &[outer].into(),
        [0.0, 30.0],
    )));
    let of_copy = |d: &ProjectData| {
        let t = turned(d);
        (t.iter().filter(|t| **t).count(), t.len())
    };
    assert_eq!(of_copy(doc.data()), (2, 6));
    done(groups::unlink(&mut doc, &[linked].into()));
    assert_eq!(of_copy(doc.data()), (2, 6));
    let own = one(&done(groups::duplicate_independent(
        &mut doc,
        &[linked].into(),
        [0.0, 30.0],
    )));
    assert_eq!(of_copy(doc.data()), (3, 9));
    let b = parts::selection_bbox(doc.data(), &[own].into()).unwrap();
    done(groups::resize_unlinked(
        &mut doc,
        &[own].into(),
        b,
        [b[0], b[1], b[0] + (b[2] - b[0]) * 0.9, b[3]],
    ));
    assert_eq!(of_copy(doc.data()), (3, 9));
    done(groups::ungroup(&mut doc, &[own].into()));
    assert_eq!(of_copy(doc.data()), (3, 9));
    commands::delete_selection(&mut doc, &[linked].into()).unwrap();
    assert_eq!(of_copy(doc.data()), (2, 6));
    // the project from before, by undo
    while doc.undo(Scope::All).is_some() {}
    assert!(same(&start, doc.data()));
}

/// Two copies of a group with an offset each keep their own, and a copy of one leaves the other as it is.
#[test]
fn copied_features_follow_their_own_sources() {
    let (_, d) = features().into_iter().find(|(n, _)| *n == "chain").unwrap();
    let mut doc = document(d.clone());
    let mut all = whole(&d);
    let copies = done(groups::duplicate_independent(&mut doc, &all, [0.0, 200.0]));
    assert_eq!(copies.selection.len(), all.len());
    assert!(copies.notices.is_empty());
    let n = |d: &ProjectData| d.groups.iter().filter(|g| g.linked.is_some()).count();
    assert_eq!(n(doc.data()), 2 * n(&d));
    linked::check_cutting(doc.data()).unwrap();
    // only results: they are plain shapes in the copy, where they were asked
    all.remove(&ObjectId::from_wire(1));
    let there = |d: &ProjectData, sel: &Selection| -> Vec<Vec<i64>> {
        let own = d.loops.iter().filter(|l| sel.contains(&l.id));
        own.map(|l| l.pts.to_vec()).collect()
    };
    let was = there(doc.data(), &all);
    let copies = done(groups::duplicate_independent(&mut doc, &all, [90.0, 0.0]));
    let mut now = there(doc.data(), &copies.selection);
    (now.iter_mut()).for_each(|p| p.iter_mut().step_by(2).for_each(|x| *x -= 90_000));
    assert!(now == was);
    // the one that follows the other is still linked
    assert_eq!(n(doc.data()), 3 * n(&d) - 1);
    linked::check_cutting(doc.data()).unwrap();
}

/// The copy of a generated set is plain shapes: only one set can be made again from its settings.
#[test]
fn a_copied_box_is_plain_shapes() {
    let d = sets::sets();
    let cut = sets::set(&d, false);
    let made = |d: &ProjectData| d.groups.iter().filter(|g| g.generated.is_some()).count();
    let mut doc = document(d.clone());
    let copies = done(groups::duplicate_independent(&mut doc, &cut, [0.0, 300.0]));
    assert_eq!(copies.selection.len(), cut.len());
    assert_eq!(made(doc.data()), made(&d));
    let own = |l: &&LoopData| copies.selection.contains(&l.id);
    assert!((doc.data().loops.iter().filter(own)).all(|l| l.grp.is_none()));
}

/// Resizing a group makes the features in it again before it asks whether they can be cut.
#[test]
fn features_follow_a_resized_group() {
    for (name, d) in features() {
        if name.contains("inlay") {
            continue;
        }
        let mut doc = document(d.clone());
        let mut all = whole(&d);
        all.extend(ids(&[8]));
        let g = one(&done(groups::group(&mut doc, &all)));
        let old = parts::selection_bbox(doc.data(), &[g].into()).unwrap();
        for k in [1.4, 0.85] {
            let new = [
                old[0],
                old[1],
                old[0] + (old[2] - old[0]) * k,
                old[1] + (old[3] - old[1]) * k,
            ];
            let before = shapes_cut(doc.data());
            let now = parts::selection_bbox(doc.data(), &[g].into()).unwrap();
            let a = done(groups::resize_unlinked(&mut doc, &[g].into(), now, new));
            assert!(a.notices.is_empty(), "{name}");
            linked::check_cutting(doc.data()).unwrap();
            assert!(shapes_cut(doc.data()) != before, "{name}");
            assert!(programs(doc.data()).iter().all(Result::is_ok), "{name}");
        }
    }
}
