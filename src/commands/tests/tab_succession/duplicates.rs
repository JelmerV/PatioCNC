//! Clean up takes the second of two equal shapes away: its tabs and start go to the first, or a message says that they went.
use super::*;
use crate::shapes::places::start_point;

const TAB: Pt = [250.0, 30.0];
const START: Pt = [225.0, 0.0];

/// Two equal rectangles, the second with a tab and a chosen start. `by_layer`: the first is cut only through its layer.
fn twice(by_layer: bool) -> (Document, ObjectId, ObjectId) {
    let mut d = doc();
    let c = rect([200.0, 0.0], [250.0, 50.0]);
    let (a, b) = (cut(&mut d, c.clone()), cut(&mut d, c));
    crate::commands::run(&mut d, None, |d| {
        let five = LayerId::from_wire(5);
        d.layers.push(layer(5));
        d.ops[0].p.layers = vec![five];
        for l in d.loops.iter_mut().filter(|l| l.id == a || l.id == b) {
            if l.id == b {
                l.start = shapes::places::nearest(l, START);
            } else if by_layer {
                (l.lay, l.ops) = (Some(five), vec![]);
            }
        }
    })
    .expect("sets up");
    put_tabs(&mut d, 0, b, &[TAB]);
    d.set_selection(Selection::from([a, b]));
    (d, a, b)
}

fn said_nothing_and_kept(d: &mut Document, l: &LoopData, tabs: &[Pt]) {
    let start = start_point(l).expect("the start of the one that went");
    assert!(apart(start, START) < 1e-9, "{start:?}");
    assert!(tabs.len() == 1 && apart(tabs[0], TAB) < 1e-9, "{tabs:?}");
    assert_eq!(d.take_follow_note(), None);
}

#[test]
fn the_shape_that_stays_takes_the_tab_and_the_start() {
    for by_layer in [true, false] {
        let (mut d, a, b) = twice(by_layer);
        run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
        assert!(d.data().loops.iter().all(|l| l.id != b));
        let (l, tabs) = (shape(&d, a).clone(), tab_places(&d, 0, a));
        said_nothing_and_kept(&mut d, &l, &tabs);
        assert_eq!(d.data().cut_by(&l), vec![op1()]);
    }
}

#[test]
fn the_shape_that_stays_in_a_group_takes_them_too() {
    for by_layer in [true, false] {
        let (mut d, a, b) = twice(by_layer);
        let both = Selection::from([a, b]);
        let made = groups::group(&mut d, &both).expect("groups");
        assert!(made.changed.any());
        run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
        let find = |p: &&crate::model::PartDef| p.loops.iter().any(|l| l.id == a);
        let part = d.data().parts.iter().find(find).expect("the group").clone();
        assert!(part.loops.iter().all(|l| l.id != b));
        assert!(part.tabs.iter().all(|t| t.s == a));
        let sel = [a].into_iter().collect();
        let l = crate::parts::lift::placed_shapes(d.data(), &sel).remove(0);
        let at = |t: &crate::model::PartTabPt| shapes::places::point_at(&l, &t.place);
        let tabs: Vec<Pt> = part.tabs.iter().filter_map(at).map(|p| p.0).collect();
        said_nothing_and_kept(&mut d, &l, &tabs);
    }
}

#[test]
fn a_start_goes_with_a_message_when_the_other_has_its_own() {
    for group in [false, true] {
        for own in [START, [200.0, 10.0]] {
            let (mut d, a, b) = twice(false);
            let start = |l: &mut LoopData| l.start = shapes::places::nearest(l, own);
            edit_shapes(&mut d, None, &Selection::from([a]), false, start).expect("a start");
            if group {
                let both = Selection::from([a, b]);
                let made = groups::group(&mut d, &both).expect("groups");
                assert!(made.changed.any());
            }
            run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
            let sel = [a].into_iter().collect();
            let l = crate::parts::lift::placed_shapes(d.data(), &sel).remove(0);
            assert!(apart(start_point(&l).expect("its own"), own) < 1e-9);
            let went = "The chosen start of a duplicate went with it.".to_string();
            assert_eq!(d.take_follow_note(), (own != START).then_some(went));
        }
    }
}

#[test]
fn the_start_goes_over_when_simplify_takes_its_corner_out() {
    let mut d = doc();
    // a bend of 0.3 mm in the long side
    let c = Contour::new([200.0, 0.0]).line([225.0, -0.3]);
    let c = c.line([250.0, 0.0]).line([250.0, 50.0]).line([200.0, 0.0]);
    let c = c.close().expect("closes");
    let (a, b) = (cut(&mut d, c.clone()), cut(&mut d, c));
    let both = Selection::from([a, b]);
    curves::convert_to_polylines(&mut d, &both).expect("converts");
    let start = |l: &mut LoopData| l.start = shapes::places::nearest(l, [225.0, -0.3]);
    edit_shapes(&mut d, None, &Selection::from([b]), false, start).expect("a start");
    d.take_follow_note();
    d.set_selection(both);
    run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
    let at = start_point(shape(&d, a)).expect("the start of the one that went");
    assert!(apart(at, START) < 1e-9, "{at:?}");
    assert_eq!(d.take_follow_note(), None);
}

#[test]
fn a_shape_that_is_only_deleted_goes_without_a_message() {
    let (mut d, _, b) = twice(false);
    crate::commands::delete_selection(&mut d, &Selection::from([b])).expect("deletes");
    assert!(d.data().loops.iter().all(|l| l.id != b));
    assert_eq!(d.take_follow_note(), None);
}

/// Where a shape is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Loose,
    Grouped,
    /// In a group that was mirrored and moved there.
    Mirrored,
    /// In a group within another.
    Nested,
}

/// Puts the loose shape `id` in groups, where it stays in place: what to select for it.
fn put_in(d: &mut Document, id: ObjectId, place: Place) -> Selection {
    let mut sel = Selection::from([id]);
    let by = [0, 1, 1, 2][place as usize];
    for k in 0..by {
        // with another shape around the same centre
        let half = 2.0 + (2 * id.get() + k) as f64 / 10.0;
        let (low, high) = ([225.0 - half, 25.0 - half], [225.0 + half, 25.0 + half]);
        sel.insert(curves::add_contour(d, rect(low, high)).expect("adds").value);
        let made = groups::group(d, &sel).expect("groups");
        assert!(made.changed.any());
        sel = made.value.selection;
    }
    if place == Place::Mirrored {
        modify::mirror(d, &sel, true).expect("mirrors");
    }
    sel
}

/// Where the start and the tabs of shape `id` are on the stock.
fn places_of(doc: &Document, id: ObjectId) -> (Option<Pt>, Vec<Pt>) {
    let d = doc.data();
    let l = crate::parts::lift::placed_shapes(d, &[id].into_iter().collect());
    let l = l.first().expect("there");
    let part = d.parts.iter().find(|p| p.loops.iter().any(|l| l.id == id));
    let tabs: Vec<Pt> = match part {
        None => tab_places(doc, 0, id),
        Some(p) => {
            let own = p.loops.iter().find(|l| l.id == id).expect("there");
            let at = crate::parts::regroup::first_places(d, &[p.id].into_iter().collect());
            let tabs = p.tabs.iter().filter(|t| t.s == id);
            let on = |t: &crate::model::PartTabPt| shapes::places::point_at(own, &t.place);
            let points = tabs.filter_map(on).map(|q| q.0);
            points
                .map(|q| crate::parts::to_world(&at[&p.id], q))
                .collect()
        }
    };
    (start_point(l), tabs)
}

#[test]
fn nothing_goes_without_a_message_between_places() {
    use Place::*;
    let near = |p: Pt, q: Pt| apart(p, q) < 0.003;
    let mut wrong = vec![];
    for stays in [Loose, Grouped, Mirrored, Nested] {
        for goes in [Loose, Grouped, Mirrored, Nested] {
            // the shape that stays has no start, the same one or another; it is selected too, or only the one that goes
            for (own, only) in [(0, false), (1, false), (2, false), (0, true), (2, true)] {
                for by_layer in [false, true] {
                    let (mut d, a, b) = twice(by_layer);
                    let start = [None, Some(START), Some([200.0, 10.0])][own];
                    crate::commands::run(&mut d, None, |d| {
                        let l = d.loops.iter_mut().find(|l| l.id == a).expect("there");
                        l.start = start.and_then(|p| shapes::places::nearest(l, p));
                    })
                    .expect("a start");
                    // it can have the same tab too
                    let tab = own == 1 && !by_layer;
                    if tab {
                        put_tabs(&mut d, 0, a, &[TAB, [200.0, 30.0]]);
                    }
                    let (one, other) = (put_in(&mut d, a, stays), put_in(&mut d, b, goes));
                    d.take_follow_note();
                    d.set_selection(if only { other } else { &one | &other });
                    let ((had, _), (start, tabs)) = (places_of(&d, a), places_of(&d, b));
                    let start = start.expect("a start");
                    assert_eq!(tabs.len(), 1);
                    run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
                    let there = |id| {
                        let all = d.data().parts.iter().flat_map(|p| &p.loops);
                        d.data().loops.iter().chain(all).any(|l| l.id == id)
                    };
                    let case = format!("{stays:?} {goes:?} own {own} only {only} {by_layer}");
                    if there(b) {
                        // in a group that is not selected, the other one is not looked at
                        assert!(only && stays != Loose && there(a), "{case}");
                        continue;
                    }
                    assert!(there(a), "{case}");
                    let (now, on) = places_of(&d, a);
                    let said = d.take_follow_note();
                    let mut want = vec![];
                    if tab {
                        assert_eq!(on.len(), 2, "{case}: {on:?}");
                        want.push("Tabs that came to the same place became one.");
                    }
                    if !on.iter().any(|p| near(*p, tabs[0])) {
                        assert!(only && by_layer, "{case}: {on:?}");
                        want.push("1 holding tab went with the part of the outline it was on.");
                    }
                    if !now.is_some_and(|p| near(p, start)) {
                        assert!(only || had.is_some(), "{case}: {now:?}");
                        want.push("The chosen start of a duplicate went with it.");
                    }
                    let want = (!want.is_empty()).then(|| want.join(" "));
                    if said != want {
                        wrong.push(format!("{case}: {said:?}, not {want:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}

/// A shape in a group that is set not to be cut is no duplicate of one that is cut: with that one gone nothing would be cut there.
#[test]
fn a_group_that_is_not_cut_takes_no_shape_that_is() {
    for skipped in [[true, false], [false, true], [true, true], [false, false]] {
        for select in [false, true] {
            let (mut d, a, b) = twice(false);
            let groups = [a, b].map(|id| put_in(&mut d, id, Place::Grouped));
            for (g, skip) in groups.iter().zip(skipped) {
                crate::commands::parts::set_skip(&mut d, g, skip).expect("sets");
            }
            let cut = |d: &Document| {
                let e = crate::expand::for_cutting(d.data());
                let at = |l: &&LoopData| l.uses_operation(op1());
                e.data
                    .loops
                    .iter()
                    .filter(at)
                    .map(|l| l.pts.to_vec())
                    .collect::<BTreeSet<_>>()
            };
            let before = cut(&d);
            d.set_selection(match select {
                true => &groups[0] | &groups[1],
                false => Selection::new(),
            });
            run_tool(&mut d, &clean::CLEAN, &clean_all());
            assert_eq!(cut(&d), before, "{skipped:?} {select}");
            let parts = d.data().parts.iter().flat_map(|p| &p.loops);
            let left = parts.filter(|l| l.id == a || l.id == b).count();
            let alike = skipped[0] == skipped[1];
            assert_eq!(left, if alike { 1 } else { 2 }, "{skipped:?} {select}");
        }
    }
}

#[test]
fn a_shape_in_copies_or_an_array_keeps_its_places() {
    // the group of the second shape is repeated: Clean up leaves it, and the loose one, as they are
    for array in [false, true] {
        for select in [false, true] {
            let (mut d, a, b) = twice(false);
            let group = put_in(&mut d, b, Place::Grouped);
            if array {
                let g = crate::model::GridArray {
                    cols: 2,
                    rows: 1,
                    sx: 90.0,
                    ..Default::default()
                };
                groups::array(&mut d, &group, g).expect("an array");
            } else {
                groups::duplicate_linked(&mut d, &group, [90.0, 0.0]).expect("a copy");
            }
            d.take_follow_note();
            let sel = match select {
                true => &group | &Selection::from([a]),
                false => Selection::new(),
            };
            d.set_selection(sel);
            let before = (places_of(&d, a), places_of(&d, b));
            run_tool(&mut d, &clean::CLEAN, &clean_all());
            assert_eq!((places_of(&d, a), places_of(&d, b)), before);
            assert_eq!(d.take_follow_note(), None, "{array} {select}");
        }
    }
    // two loose shapes in one array: as without it
    let (mut d, a, b) = twice(false);
    let g = crate::model::GridArray {
        cols: 2,
        rows: 1,
        sx: 90.0,
        ..Default::default()
    };
    let both = Selection::from([a, b]);
    crate::commands::arrays::create_for(&mut d, &both, g, false).expect("an array");
    d.take_follow_note();
    d.set_selection(both);
    run_tool(&mut d, &clean::CLEAN, &clean_all()).expect("runs");
    assert!(d.data().loops.iter().all(|l| l.id != b));
    let (l, tabs) = (shape(&d, a).clone(), tab_places(&d, 0, a));
    assert!(l.arr.is_some());
    said_nothing_and_kept(&mut d, &l, &tabs);
}

/// Two open paths are not joined there and back either, which would put the one that is cut in the group.
#[test]
fn an_open_path_in_a_group_that_is_not_cut_takes_none_that_is() {
    for (which, duplicates) in [(0, true), (1, true), (0, false)] {
        let mut d = doc();
        let line = Contour::new([200.0, 0.0]).line([250.0, 20.0]);
        let ids = [cut(&mut d, line.clone()), cut(&mut d, line)];
        let group = put_in(&mut d, ids[which], Place::Grouped);
        crate::commands::parts::set_skip(&mut d, &group, true).expect("sets");
        d.set_selection(&group | &Selection::from([ids[1 - which]]));
        let before = d.data().clone();
        let mut v = Values::defaults(clean::CLEAN.descriptor().fields);
        let tools = d.data().tools.clone();
        for (key, value) in [(clean::JOIN, true), (clean::DUPLICATES, duplicates)] {
            let ctx = FieldContext { tools: &tools };
            v.set(key, FieldValue::Bool(value), &ctx)
                .expect("a setting");
        }
        let plan = clean::CLEAN.plan(&ToolContext::of(&d), &v).expect("a plan");
        if !plan.edits.is_empty() {
            let refused = crate::commands::tools::commit(&mut d, &plan);
            assert!(!duplicates && refused.is_err(), "{which}: {refused:?}");
        }
        assert!(*d.data() == before, "{which} {duplicates}");
    }
}
