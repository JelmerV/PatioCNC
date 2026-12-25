use super::*;
use crate::ids;
use crate::parts::{duplicate_instance, make_part, to_world};
use crate::shapes::{blank_project, new_circle, new_point, new_poly, new_rect};

fn project(loops: Vec<LoopData>) -> (ProjectData, Vec<ObjectId>) {
    let mut d = blank_project().data;
    d.loops = loops;
    ids::normalize(&mut d);
    let made = d.loops.iter().map(|l| l.id).collect();
    (d, made)
}

fn rect(a: [f64; 2], b: [f64; 2]) -> LoopData {
    new_rect(a, b, 0.0, None)
}

fn none() -> Selection {
    Selection::new()
}

/// What a click with nothing selected takes, as Design (`false`) or Operations (`true`) selects it.
fn click(d: &ProjectData, p: [f64; 2], features: bool) -> Option<ObjectId> {
    target(d, p, 1.0, features, &none()).map(|h| h.id(features))
}

/// A loose 200 x 100 outline round a placed Part (a 40 x 20 rectangle with a hole) and a loose line. Returns the outline, the line,
/// the Part's rectangle, its hole and the instance.
fn nested() -> (ProjectData, [ObjectId; 5]) {
    let line = new_poly(&[[120.0, 20.0], [180.0, 20.0]], false, None).unwrap();
    let (mut d, ids) = project(vec![
        rect([0.0, 0.0], [200.0, 100.0]),
        line,
        rect([20.0, 40.0], [60.0, 60.0]),
        new_circle([40.0, 50.0], 5.0, None),
    ]);
    let inst = make_part(&mut d, &Selection::from([ids[2], ids[3]]), "Bracket").unwrap();
    (d, [ids[0], ids[1], ids[2], ids[3], inst])
}

#[test]
fn what_lies_inside_a_closed_outline_is_picked_on_its_edge() {
    let (d, [outline, line, outer, hole, inst]) = nested();
    assert_eq!(click(&d, [150.0, 20.5], false), Some(line));
    assert_eq!(click(&d, [20.4, 50.0], false), Some(inst));
    assert_eq!(click(&d, [20.4, 50.0], true), Some(outer));
    assert_eq!(click(&d, [45.0, 50.3], false), Some(inst));
    assert_eq!(click(&d, [45.0, 50.3], true), Some(hole));
    assert_eq!(click(&d, [0.4, 50.0], false), Some(outline));
    assert_eq!(d.loops.len(), 2, "the Part's shapes left the drawing");
}

#[test]
fn the_empty_inside_of_what_is_not_selected_is_nothing() {
    let (d, _) = nested();
    // in the outline, in the Part's rectangle, in its hole
    for p in [[100.0, 80.0], [28.0, 50.0], [40.0, 50.0]] {
        assert_eq!(click(&d, p, false), None, "{p:?}");
        assert_eq!(click(&d, p, true), None, "{p:?}");
    }
}

#[test]
fn the_nearest_outline_wins_over_loose_and_placed_shapes() {
    // the loose shape's edge at x = 61, the Part's at x = 60
    let (mut d, ids) = project(vec![
        rect([61.0, 40.0], [90.0, 60.0]),
        rect([20.0, 40.0], [60.0, 60.0]),
    ]);
    let inst = make_part(&mut d, &Selection::from([ids[1]]), "P").unwrap();
    assert_eq!(click(&d, [60.2, 50.0], false), Some(inst));
    assert_eq!(click(&d, [60.8, 50.0], false), Some(ids[0]));
}

#[test]
fn the_selected_one_of_outlines_on_each_other_wins() {
    let shape = || rect([20.0, 40.0], [60.0, 60.0]);
    let (mut d, ids) = project(vec![shape(), shape(), shape()]);
    let inst = make_part(&mut d, &Selection::from([ids[2]]), "P").unwrap();
    // the placed outline lies one unit of the points (0.001 mm) farther away, as rounding can leave it
    let i = d.instances.iter_mut().find(|i| i.id == inst).unwrap();
    i.x += 0.001;
    let placed = shape_world(&d.instances[0], &d.parts[0].loops[0]);
    assert!((shapes::dist_to_loop(&placed, [20.0, 47.0]) - 0.001).abs() < 1e-9);
    let at = |sel: &Selection, features| {
        edge(&d, [20.0, 47.0], 1.0, features, sel).map(|h| h.id(features))
    };
    assert_eq!(at(&none(), false), Some(ids[0]), "the first");
    assert_eq!(at(&Selection::from([ids[1]]), false), Some(ids[1]));
    assert_eq!(at(&Selection::from([inst]), false), Some(inst));
    assert_eq!(at(&Selection::from([ids[2]]), true), Some(ids[2]));
    // it wins a tie, not a longer way
    d.loops[1] = rect([20.5, 40.0], [60.0, 60.0]);
    d.loops[1].id = ids[1];
    let far = Selection::from([ids[1]]);
    let hit = edge(&d, [20.0, 47.0], 1.0, false, &far).unwrap();
    assert_eq!(hit.shape, ids[0]);
}

#[test]
fn inside_what_is_selected_takes_it_unless_an_edge_is_touched() {
    let (mut d, [outline, line, outer, hole, inst]) = nested();
    let at = |d: &ProjectData, p, features, sel: &[ObjectId]| {
        let sel = sel.iter().copied().collect();
        target(d, p, 1.0, features, &sel).map(|h| h.id(features))
    };
    assert_eq!(at(&d, [100.0, 80.0], false, &[outline]), Some(outline));
    assert_eq!(at(&d, [150.0, 20.0], false, &[outline]), Some(line));
    assert_eq!(at(&d, [20.0, 50.0], false, &[outline]), Some(inst));
    // the Part: from inside its rectangle, not from beside it
    assert_eq!(at(&d, [28.0, 50.0], false, &[inst]), Some(inst));
    assert_eq!(at(&d, [100.0, 80.0], false, &[inst]), None);
    // the smallest of what is selected
    assert_eq!(at(&d, [28.0, 50.0], false, &[outline, inst]), Some(inst));
    // Operations: the feature that is selected, and only that one
    assert_eq!(at(&d, [28.0, 50.0], true, &[outer]), Some(outer));
    assert_eq!(at(&d, [28.0, 50.0], true, &[hole]), None);
    // on the instance that was pointed at
    let second = duplicate_instance(&mut d, inst, 60.0, 0.0).unwrap();
    let sel = Selection::from([outer]);
    let hit = target(&d, [88.0, 50.0], 1.0, true, &sel).unwrap();
    assert_eq!(hit.instance, Some(second));
}

#[test]
fn hidden_things_are_never_found() {
    let (d0, [outline, line, outer, _, inst]) = nested();
    let everything = Selection::from([outline, line, inst]);
    let gone = |d: &ProjectData, p: [f64; 2], id: ObjectId| {
        for features in [false, true] {
            let hit = target(d, p, 1.0, features, &everything).map(|h| h.id(features));
            assert_ne!(hit, Some(id));
            let ids = stack(d, p, 1.0, features);
            assert!(ids.iter().all(|h| h.id(features) != id));
        }
    };
    // a hidden shape, on its edge and inside while it is still selected
    let mut d = d0.clone();
    d.loops[0].hide = true;
    gone(&d, [0.0, 50.0], outline);
    gone(&d, [100.0, 80.0], outline);
    // a hidden layer, for a loose shape and for a Part's
    let mut d = d0.clone();
    let layer = d.add_layer("hidden");
    d.loops[1].lay = Some(layer);
    for l in &mut d.parts[0].loops {
        l.lay = Some(layer);
    }
    assert_eq!(click(&d, [150.0, 20.0], false), Some(line));
    d.layer_mut(layer).unwrap().hidden = true;
    gone(&d, [150.0, 20.0], line);
    gone(&d, [20.0, 50.0], inst);
    gone(&d, [20.0, 50.0], outer);
    gone(&d, [28.0, 50.0], inst);
    // a hidden instance
    let mut d = d0;
    d.instances[0].hide = true;
    gone(&d, [20.0, 50.0], inst);
    gone(&d, [20.0, 50.0], outer);
    gone(&d, [28.0, 50.0], inst);
}

#[test]
fn a_drill_point_is_hit_anywhere_on_its_mark() {
    let (mut d, ids) = project(vec![
        rect([0.0, 0.0], [100.0, 100.0]),
        new_point([50.0, 50.0], None),
        new_point([20.0, 50.0], None),
    ]);
    // zoomed in so far that the reach is less than the small circle that stands for the point
    for p in [[50.0, 50.0], [50.05, 49.98]] {
        assert_eq!(edge(&d, p, 0.05, false, &none()).unwrap().shape, ids[1]);
        assert_eq!(shapes::pick(&d.loops, p, 0.05), Some(1));
    }
    let inst = make_part(&mut d, &Selection::from([ids[2]]), "P").unwrap();
    let hit = edge(&d, [20.0, 50.0], 0.05, false, &none()).unwrap();
    assert_eq!(hit.id(false), inst);
}

#[test]
fn a_native_curve_is_picked_on_its_outline_wherever_it_is_placed() {
    let round = crate::curve::Contour::new([30.0, 0.0])
        .arc([30.0, 60.0], 1.0)
        .arc([30.0, 0.0], 1.0)
        .close()
        .unwrap();
    let mut l = LoopData::default();
    l.set_native(round, None).unwrap();
    let (mut d, ids) = project(vec![l]);
    assert_eq!(click(&d, [60.0, 30.0], false), Some(ids[0]));
    assert_eq!(click(&d, [30.0, 30.0], false), None);
    let inst = make_part(&mut d, &Selection::from([ids[0]]), "P").unwrap();
    {
        let i = d.instances.iter_mut().find(|i| i.id == inst).unwrap();
        (i.x, i.y, i.rot_deg, i.mirror) = (200.0, 100.0, 33.0, true);
    }
    let l = &d.parts[0].loops[0];
    let world = to_world(&d.instances[0], shapes::points(l)[3]);
    assert_eq!(click(&d, world, false), Some(inst));
    let centre = to_world(&d.instances[0], [0.0, 0.0]);
    assert_eq!(click(&d, centre, false), None);
    let sel = Selection::from([inst]);
    let hit = target(&d, centre, 1.0, false, &sel).unwrap();
    assert_eq!(hit.instance, Some(inst));
}

#[test]
fn the_stack_has_parts_and_goes_from_edges_to_what_is_around() {
    let (d, [outline, _, outer, hole, inst]) = nested();
    let at = |p, features| -> Vec<ObjectId> {
        let hits = stack(&d, p, 1.0, features);
        hits.iter().map(|h| h.id(features)).collect()
    };
    assert_eq!(at([20.0, 50.0], false), [inst, outline]);
    assert_eq!(at([20.0, 50.0], true), [outer, outline]);
    assert_eq!(at([45.0, 50.0], true), [hole, outer, outline]);
    assert_eq!(at([45.0, 50.0], false), [inst, outline], "a Part once");
    assert_eq!(at([100.0, 80.0], false), [outline]);
    assert!(at([300.0, 80.0], false).is_empty());
    // the nearest edge first, whatever the order in the project
    let (d, ids) = project(vec![
        rect([0.0, 0.0], [50.0, 50.0]),
        rect([0.6, 0.0], [50.0, 50.0]),
    ]);
    let order = |x: f64| stack(&d, [x, 25.0], 1.0, false)[0].shape;
    assert_eq!((order(0.1), order(0.5)), (ids[0], ids[1]));
}

#[test]
fn the_stack_skips_hidden_shapes_and_has_a_text_once() {
    let mut d = blank_project().data;
    d.loops = (0..4)
        .map(|_| new_circle([20.0, 20.0], 10.0, None))
        .collect();
    let spec = r#"{"content":"ab","font":"Hack","size":10.0,"spacing":0.0,"align":"Left"}"#;
    d.groups = vec![crate::model::ShapeGroup {
        id: 1,
        name: "Text: ab".into(),
        locked: false,
        linked: None,
        generated: None,
        text: Some(serde_json::from_str(spec).unwrap()),
    }];
    d.loops[0].grp = Some(1);
    d.loops[1].grp = Some(1);
    ids::normalize(&mut d);
    let (one, two, three) = (d.loops[1].id, d.loops[2].id, d.loops[3].id);
    let at = |d: &ProjectData, p| -> Vec<ObjectId> {
        stack(d, p, 1.0, false).iter().map(|h| h.shape).collect()
    };
    // inside, and on the edge
    assert_eq!(at(&d, [20.0, 20.0]), [three, two, one]);
    assert_eq!(at(&d, [30.0, 20.0]), [three, two, one]);
    let layer = d.add_layer("hidden");
    d.layer_mut(layer).unwrap().hidden = true;
    d.loops[3].lay = Some(layer);
    assert_eq!(at(&d, [20.0, 20.0]), [two, one]);
    assert!(at(&d, [200.0, 200.0]).is_empty());
}

#[test]
fn stepping_goes_on_when_something_comes_into_or_out_of_reach() {
    let line = |x: f64| new_poly(&[[x, 0.0], [x, 50.0]], false, None).unwrap();
    let (d, ids) = project(vec![line(10.0), line(10.4), line(11.2)]);
    let step = |x: f64, last: Option<Cycle>| {
        let (hit, cycle) = next_in_stack(&d, [x, 25.0], 1.0, false, last).unwrap();
        (hit.shape, cycle)
    };
    let (first, c) = step(10.0, None);
    assert_eq!((first, c.count()), (ids[0], (1, 2)));
    // the third line comes into reach, and is last although it is not the farthest
    let (second, c) = step(10.5, Some(c));
    assert_eq!((second, c.count()), (ids[1], (2, 3)));
    let (third, c) = step(10.5, Some(c));
    assert_eq!((third, c.count()), (ids[2], (3, 3)));
    // and out of it again: round to the first
    let (again, c) = step(10.0, Some(c));
    assert_eq!((again, c.count()), (ids[0], (1, 2)));
    // another place starts anew, and nothing there is nothing
    assert_eq!(step(12.0, Some(c.clone())).0, ids[2]);
    let there = next_in_stack(&d, [10.0, 45.0], 1.0, false, Some(c.clone()));
    assert_eq!(there.unwrap().0.shape, ids[0], "not the next one");
    assert!(next_in_stack(&d, [50.0, 25.0], 1.0, false, Some(c)).is_none());
}

/// Two lines on each other: a step farther along them than the reach is a step at another place, though the same lines are there.
#[test]
fn stepping_starts_anew_at_another_place() {
    let line = |x: f64| new_poly(&[[x, 0.0], [x, 50.0]], false, None).unwrap();
    let (d, ids) = project(vec![line(10.0), line(10.4)]);
    let (hit, c) = next_in_stack(&d, [10.0, 25.0], 1.0, false, None).unwrap();
    assert_eq!(hit.shape, ids[0]);
    let step = |y: f64| next_in_stack(&d, [10.0, y], 1.0, false, Some(c.clone())).unwrap();
    assert_eq!(step(25.9).0.shape, ids[1]);
    let (hit, c) = step(26.1);
    assert_eq!((hit.shape, c.count()), (ids[0], (1, 2)));
}
