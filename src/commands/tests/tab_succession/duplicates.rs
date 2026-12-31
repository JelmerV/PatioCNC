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
