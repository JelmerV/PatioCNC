//! Curves everywhere AC2a: drawing native shapes, lifting on edit, and the conversions, as commands. Each is one undo step or none.
use super::curve_nodes::{one_step, put_tabs, refused, shape, tab_places};
use super::*;
use crate::commands::curves::{self, CurveCommandError as Refused};
use crate::curve::primitive::{Form, PrimitiveValue as Value};
use crate::curve::{Contour, NodeType, Seg, SegType};
use crate::ids::LayerId;
use crate::shapes::{drawn_as, Drawing, DrawnAs, LiftError};
use std::collections::BTreeSet;

fn add(d: &mut Document, l: LoopData) -> ObjectId {
    crate::commands::modify::add_shape(d, l)
        .expect("adds")
        .value
}

fn drawn(d: &mut Document, a: [f64; 2], b: [f64; 2], radius: f64) -> ObjectId {
    let r = Drawing::Rect { a, b, radius };
    curves::add_drawn(d, &r).expect("adds").value
}

/// Cut by operation 1, on layer 5, named, with a chosen start.
fn dressed(mut l: LoopData) -> LoopData {
    l.ops = vec![op1()];
    l.lay = Some(LayerId::from_wire(5));
    l.name = "Edge".into();
    l.start = shapes::places::round(&l, 0.4).filter(|_| l.closed());
    l
}

fn near(a: [f64; 2], b: [f64; 2], d: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < d
}

fn start(l: &LoopData) -> [f64; 2] {
    shapes::places::start_point(l).expect("closed")
}

#[test]
fn what_is_added_is_the_preview() {
    let mut d = doc();
    let line = Drawing::Line {
        points: vec![[0.0, 0.0], [30.0, 0.0], [30.0, 9.5]],
        closed: false,
    };
    let circle = Drawing::Circle {
        centre: [5.0, 5.0],
        radius: 3.0,
    };
    for drawing in [line, circle] {
        let preview = drawing.shape().expect("draws");
        let id = one_step(&mut d, |d| curves::add_drawn(d, &drawing).expect("adds")).value;
        assert_eq!(shape(&d, id).cv, preview.cv);
        assert_eq!(shape(&d, id).pts, preview.pts);
        assert!(d.selection().contains(&id));
    }
    let nothing = Drawing::Circle {
        centre: [5.0, 5.0],
        radius: 0.0,
    };
    refused(&mut d, |d| curves::add_drawn(d, &nothing));
}

#[test]
fn several_shapes_become_curves_at_once_and_the_others_are_named() {
    let mut d = doc();
    let zigzag = [[0.0, 0.0], [40.0, 3.0], [37.0, 30.0], [9.0, 21.0]];
    let poly = add(
        &mut d,
        dressed(shapes::new_poly(&zigzag, true, None).unwrap()),
    );
    let rect = add(
        &mut d,
        dressed(shapes::new_rect([60.0, 0.0], [90.0, 20.0], 4.0, None)),
    );
    let mut dot = shapes::new_point([3.0, 90.0], None);
    dot.name = "Pilot".into();
    let dot = add(&mut d, dot);
    let round = shapes::new_rect([0.0, 50.0], [30.0, 70.0], 0.0, None);
    let round = shapes::round_corners(&round, shapes::CornerKind::Fillet, 5.0);
    let round = add(&mut d, round.unwrap().0);
    let curve = drawn(&mut d, [0.0, 100.0], [9.0, 109.0], 0.0);
    put_tabs(&mut d, 0, poly, &[[20.0, 1.5]]);
    put_tabs(&mut d, 0, rect, &[[60.0, 10.0]]);
    let was = d.data().clone();
    let old = |id| was.loops.iter().find(|l| l.id == id).unwrap();

    let sel = Selection::from([poly, rect, dot, round, curve]);
    let r = one_step(&mut d, |d| {
        curves::convert_to_curves(d, &sel, None).expect("converts")
    });
    let r = r.value;
    assert_eq!((r.shapes, r.recognised, r.deviation), (2, 0, 0.0));
    let mut named: Vec<_> = r.refused.iter().map(|n| (n.name.as_str(), n.why)).collect();
    named.sort_unstable();
    assert_eq!(named.len(), 2);
    assert_eq!(named[0], ("Pilot", LiftError::DrillPoint.why()));
    assert_eq!(named[1].1, LiftError::Fillet.why());

    assert_eq!(shape(&d, poly).pts, old(poly).pts);
    assert!(shape(&d, poly).native().unwrap().primitive().is_none());
    assert_eq!(shapes::corner_radius(shape(&d, rect)), Some(4.0));
    for id in [poly, rect] {
        let (l, o) = (shape(&d, id), old(id));
        assert_eq!((&l.ops, l.lay, &l.name), (&o.ops, o.lay, &o.name));
        assert!(near(start(l), start(o), 0.02));
    }
    assert!(near(tab_places(&d, 0, poly)[0], [20.0, 1.5], 0.01));
    assert!(near(tab_places(&d, 0, rect)[0], [60.0, 10.0], 0.01));

    // the fillet becomes part of the outline, and then it can be a curve
    let one = Selection::from([round]);
    let n = one_step(&mut d, |d| {
        curves::convert_to_paths(d, &one).expect("converts")
    });
    assert_eq!((n.value, &shape(&d, round).pts), (1, &old(round).pts));
    let r = curves::convert_to_curves(&mut d, &one, None).expect("converts");
    assert_eq!((r.value.shapes, r.value.refused.len()), (1, 0));
    // nothing left to convert: no step
    let steps = d.history().undo_len();
    let r = curves::convert_to_curves(&mut d, &one, None).expect("nothing");
    assert_eq!((r.value.shapes, d.history().undo_len()), (0, steps));
}

#[test]
fn recognition_finds_the_arcs_and_says_how_far_they_are() {
    let mut d = doc();
    let slot = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .line([0.0, 20.0])
        .arc([0.0, 0.0], 1.0)
        .close()
        .unwrap();
    let id = curves::add_contour(&mut d, slot.clone()).unwrap().value;
    let one = Selection::from([id]);
    curves::convert_to_polylines(&mut d, &one).unwrap();
    edit_shapes(&mut d, None, &one, false, |l| {
        l.start = shapes::places::round(l, 0.4)
    })
    .unwrap();
    let was = start(shape(&d, id));
    // first lines, then arcs in the curve of lines
    curves::convert_to_curves(&mut d, &one, None).unwrap();
    assert_eq!(
        curves::contour_of(&d, id).unwrap().segs.len(),
        shape(&d, id).pts.len() / 2
    );
    let r = one_step(&mut d, |d| {
        curves::convert_to_curves(d, &one, Some(0.02)).expect("converts")
    });
    assert_eq!((r.value.shapes, r.value.recognised), (1, 1));
    assert!(r.value.deviation > 0.0 && r.value.deviation <= 0.02);
    let n = shape(&d, id).native().unwrap();
    assert_eq!(n.error_bound(), Some(r.value.deviation));
    let c = n.contour();
    let arcs = c
        .segs
        .iter()
        .filter(|s| matches!(s, Seg::Arc { .. }))
        .count();
    assert_eq!((c.segs.len(), arcs), (4, 2));
    assert!(near(start(shape(&d, id)), was, 0.03));
    // a rectangle is not taken for anything else
    let r = drawn(&mut d, [0.0, 0.0], [20.0, 20.0], 0.0);
    let r = curves::convert_to_curves(&mut d, &Selection::from([r]), Some(0.5)).unwrap();
    assert_eq!(r.value, curves::Converted::default());
}

/// Puts the shape `id` in a placed text.
fn into_text(d: &mut Document, id: ObjectId) {
    crate::commands::run(d, None, |d| {
        d.groups.push(crate::model::ShapeGroup {
            id: 77,
            name: "Sign".into(),
            locked: false,
            text: Some(serde_json::from_value(serde_json::json!({"content": "I", "font": "Inter", "size": 9.0, "spacing": 0.0, "align": "Left"})).expect("a text")),
            linked: None,
            generated: None,
        });
        d.loops.iter_mut().find(|l| l.id == id).unwrap().grp = Some(77);
    })
    .unwrap();
}

#[test]
fn a_shape_made_from_settings_is_not_converted() {
    let mut d = doc();
    let id = add(&mut d, shapes::new_rect([0.0, 0.0], [9.0, 9.0], 0.0, None));
    into_text(&mut d, id);
    let r = curves::convert_to_curves(&mut d, &Selection::from([id]), None).unwrap();
    assert_eq!((r.value.shapes, r.value.refused.len()), (0, 1));
    assert!(!shape(&d, id).is_native());
}

/// Beside a shape that can take a typed value, one that is made from settings stays as it is (on its own: `hand_edits`).
#[test]
fn a_typed_value_leaves_a_shape_made_from_settings() {
    let mut d = doc();
    let id = drawn(&mut d, [0.0, 0.0], [9.0, 9.0], 0.0);
    into_text(&mut d, id);
    let was = shape(&d, id).clone();
    let free = drawn(&mut d, [30.0, 0.0], [39.0, 9.0], 0.0);
    let both = Selection::from([id, free]);
    let o = curves::set_primitive_value(&mut d, &both, Value::Width(20.0), false);
    assert_eq!(o.unwrap().value, 1);
    assert_eq!(shape(&d, id), &was);
}

/// Looking is no edit (AD2): a drag that ends where it began, or a frame of one that is there again, leaves a polyline a polyline.
#[test]
fn a_polyline_whose_outline_is_put_back_is_no_curve() {
    let mut d = doc();
    for l in [
        shapes::new_poly(&[[0.0, 0.0], [40.0, 3.0], [37.0, 30.0]], true, None).unwrap(),
        shapes::new_rect([60.0, 0.0], [90.0, 20.0], 4.0, None),
    ] {
        let id = add(&mut d, l);
        let was = shape(&d, id).clone();
        let steps = d.history().undo_len();
        let c = curves::shape_to_edit(&d, id)
            .unwrap()
            .native()
            .unwrap()
            .contour()
            .clone();
        curves::set_contour(&mut d, id, c.clone(), false).unwrap();
        assert_eq!((shape(&d, id), d.history().undo_len()), (&was, steps));
        let moved = c.with_node(1, [70.0, -9.0]).unwrap();
        curves::set_contour(&mut d, id, moved, true).unwrap();
        assert!(shape(&d, id).is_native());
        curves::set_contour(&mut d, id, c, true).unwrap();
        d.end_continuous();
        assert_eq!((shape(&d, id), d.history().undo_len()), (&was, steps));
    }
}

/// The type a node has already is no edit of a primitive; another type is one, and makes it a path.
#[test]
fn a_node_type_that_changes_nothing_keeps_the_primitive() {
    let mut d = doc();
    let rect = drawn(&mut d, [0.0, 0.0], [30.0, 20.0], 0.0);
    let round = Drawing::Ellipse {
        a: [50.0, 0.0],
        b: [90.0, 20.0],
    };
    let round = curves::add_drawn(&mut d, &round).unwrap().value;
    let steps = d.history().undo_len();
    let node = BTreeSet::from([1]);
    for (id, t) in [(rect, NodeType::Corner), (round, NodeType::Smooth)] {
        assert_eq!(
            curves::set_node_types(&mut d, id, &node, t)
                .unwrap()
                .value
                .set,
            1
        );
        assert!(shape(&d, id).primitive().is_some());
    }
    assert_eq!(d.history().undo_len(), steps);
    curves::set_node_types(&mut d, round, &node, NodeType::Corner).unwrap();
    assert!(shape(&d, round).primitive().is_none());
}

/// The nodes Edit points shows are found among the points of the outline: those of an arc have others between them.
#[test]
fn the_points_at_the_nodes_of_a_shape() {
    let at = |l: &LoopData, nodes: &[usize]| -> Vec<[f64; 2]> {
        let nodes = l.numbers_of_nodes(&nodes.iter().copied().collect());
        let found = shapes::places::points_of(l, nodes);
        let pts = shapes::points(l);
        found.iter().map(|&i| pts[i]).collect()
    };
    let rect = |radius| {
        Drawing::Rect {
            a: [0.0, 0.0],
            b: [30.0, 20.0],
            radius,
        }
        .shape()
        .unwrap()
    };
    assert_eq!(at(&rect(0.0), &[2]), [[30.0, 20.0]]);
    let round = rect(5.0);
    let nodes = round.native().unwrap().contour().clone();
    for k in 0..nodes.node_count() {
        assert!(
            near(at(&round, &[k])[0], nodes.node(k).unwrap(), 1e-3),
            "node {k}"
        );
    }
    // a legacy one, whose curve may start at another corner
    let old = shapes::new_rect([0.0, 0.0], [30.0, 20.0], 0.0, None);
    let lifted = old
        .lifted()
        .unwrap()
        .native()
        .unwrap()
        .contour()
        .node(3)
        .unwrap();
    assert_eq!(at(&old, &[3]), [lifted]);
    // two nodes at one place are two points
    let eight = [
        [0.0, 0.0],
        [10.0, 10.0],
        [20.0, 0.0],
        [10.0, -10.0],
        [0.0, 0.0],
        [-10.0, 10.0],
    ];
    let l = shapes::new_poly(&eight, true, None).unwrap();
    let both = l.numbers_of_nodes(&BTreeSet::from([0, 4]));
    assert_eq!(shapes::places::points_of(&l, both), [0, 4]);
}

/// All corners of a large outline are found in a time that grows with their number, not with its square (0.02 s, not 2 s).
#[test]
fn the_points_at_very_many_nodes() {
    let n = 20_000;
    let at = |k: usize| {
        let a = k as f64 / n as f64 * std::f64::consts::TAU;
        let r = 400.0 + if k.is_multiple_of(2) { 1.0 } else { 0.0 };
        [r * a.cos(), r * a.sin()]
    };
    let l = shapes::new_poly(&(0..n).map(at).collect::<Vec<_>>(), true, None).unwrap();
    let all: Vec<usize> = (0..l.pts.count()).collect();
    let nodes: BTreeSet<usize> = all.iter().copied().collect();
    let before = std::time::Instant::now();
    for l in [&l, &l.lifted().unwrap()] {
        let numbers = l.numbers_of_nodes(&nodes);
        assert_eq!(shapes::places::points_of(l, numbers), all);
    }
    assert!(
        before.elapsed().as_secs_f64() < 2.0,
        "{:?}",
        before.elapsed()
    );
}

/// Fillet and chamfer on picked nodes round those alone, of a drawn rectangle as of a polyline.
#[test]
fn picked_nodes_of_a_curve_are_the_only_ones_rounded() {
    use crate::tools::{corners, Points};
    let mut d = doc();
    let id = drawn(&mut d, [0.0, 0.0], [30.0, 20.0], 0.0);
    let picked = BTreeSet::from([2]);
    let p = Points {
        shape: id,
        picked: &picked,
    };
    let made = corners::points(d.data(), p, shapes::CornerKind::Chamfer, 4.0);
    let crate::tools::PlanEdit::Replace { shape, .. } = &made.edits[0] else {
        panic!("replaces it")
    };
    let mut pts = shapes::points(shape);
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        pts,
        [
            [0.0, 0.0],
            [0.0, 20.0],
            [26.0, 20.0],
            [30.0, 0.0],
            [30.0, 16.0]
        ]
    );
}

#[test]
fn simplify_keeps_a_curve_of_straight_lines_a_curve() {
    let points = vec![[0.0, 0.0], [10.0, 0.01], [20.0, 0.0], [20.0, 20.0]];
    let mut l = Drawing::Line {
        points,
        closed: false,
    }
    .shape()
    .unwrap();
    assert_eq!(shapes::simplify(&mut l, 0.05), (4, 3));
    assert!(l.is_native());
    assert_eq!(shapes::points(&l), [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0]]);
    let mut round = Drawing::Rect {
        a: [0.0, 0.0],
        b: [30.0, 20.0],
        radius: 5.0,
    }
    .shape()
    .unwrap();
    let was = round.clone();
    assert_eq!(shapes::simplify(&mut round, 1.0), (8, 8));
    assert_eq!(round, was);
}

#[test]
fn a_typed_value_rebuilds_the_shape_and_its_tabs_go_along() {
    let mut d = doc();
    let id = drawn(&mut d, [0.0, 0.0], [40.0, 20.0], 4.0);
    let one = Selection::from([id]);
    edit_shapes(&mut d, None, &one, false, |l| l.ops = vec![op1()]).unwrap();
    put_tabs(&mut d, 0, id, &[[40.0, 10.0], [20.0, 0.0]]);
    let set = |d: &mut Document, v| {
        let r = curves::set_primitive_value(d, &one, v, false);
        r.expect("sets").value
    };
    assert_eq!(one_step(&mut d, |d| set(d, Value::Width(80.0))), 1);
    assert_eq!(shapes::bbox(shape(&d, id)), Some([0.0, 0.0, 80.0, 20.0]));
    assert_eq!(shapes::corner_radius(shape(&d, id)), Some(4.0));
    // on the right side still, and halfway the bottom still
    let t = tab_places(&d, 0, id);
    assert!(
        near(t[0], [80.0, 10.0], 0.01) && near(t[1], [40.0, 0.0], 0.01),
        "{t:?}"
    );
    assert_eq!(set(&mut d, Value::Radius(99.0)), 1);
    assert_eq!(shapes::corner_radius(shape(&d, id)), Some(10.0));
    assert_eq!(set(&mut d, Value::Corners(5)), 0, "it has none");

    // a drag there and back ends as it began, whatever the frames between held the radius to
    let began = shape(&d, id).clone();
    for w in [30.0, 3.0, 80.0] {
        curves::set_primitive_value(&mut d, &one, Value::Width(w), true).expect("a frame");
    }
    assert_eq!(shape(&d, id), &began);
    let steps = d.history().undo_len();
    d.end_continuous();
    assert!(d.history().undo_len() <= steps + 1);

    // a drawn legacy shape gets the value and becomes a curve in the same step
    let old = add(
        &mut d,
        shapes::new_rect([0.0, 50.0], [40.0, 70.0], 0.0, None),
    );
    let both = Selection::from([id, old]);
    let n = one_step(&mut d, |d| {
        curves::set_primitive_value(d, &both, Value::Radius(3.0), false).expect("sets")
    });
    assert_eq!(n.value, 2);
    assert_eq!(shapes::corner_radius(shape(&d, old)), Some(3.0));
    assert!(shape(&d, old).is_native());
}

#[test]
fn a_shape_in_a_group_converts_and_takes_values_where_it_is() {
    let mut d = doc();
    let ids = [
        add(
            &mut d,
            shapes::new_rect([0.0, 0.0], [40.0, 20.0], 0.0, None),
        ),
        add(&mut d, shapes::new_circle([60.0, 10.0], 5.0, None)),
    ];
    d.set_selection(Selection::from(ids));
    let g = crate::commands::groups::group(&mut d, &Selection::from(ids));
    assert!(g.is_ok());
    let sel = d.selection().clone();
    let in_group = |d: &Document| -> Vec<LoopData> {
        let p = d
            .data()
            .parts
            .iter()
            .find(|p| p.loops.iter().any(|l| l.id == ids[0]));
        p.expect("the group").loops.clone()
    };
    let r = curves::convert_to_curves(&mut d, &sel, None).expect("converts");
    assert_eq!((r.value.shapes, r.value.refused.len()), (2, 0));
    assert!(in_group(&d).iter().all(|l| l.primitive().is_some()));
    let n = curves::set_primitive_value(&mut d, &sel, Value::Radius(2.0), false).expect("sets");
    assert_eq!(n.value, 1);
    assert_eq!(shapes::corner_radius(&in_group(&d)[0]), Some(2.0));
    let n = curves::reverse_curves(&mut d, &sel).expect("reverses");
    assert_eq!(n.value, 2);
    assert!(in_group(&d).iter().all(|l| l.primitive().is_some()));
    let n = curves::convert_to_paths(&mut d, &sel).expect("converts");
    assert_eq!(n.value, 2);
    assert!(in_group(&d)
        .iter()
        .all(|l| l.is_native() && l.primitive().is_none()));
}

/// Decision AD2: a curve edit that meets a polyline lifts it, and Undo brings the polyline back.
#[test]
fn a_curve_edit_of_a_polyline_lifts_it_in_the_same_step() {
    let corners = [[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]];
    let nodes = BTreeSet::from([1]);
    type Edit<'a> = &'a dyn Fn(&mut Document, ObjectId) -> Result<(), Refused>;
    let edits: [(&str, Edit); 6] = [
        ("set", &|d, id| {
            let c = curves::shape_to_edit(d, id)?;
            let c = c.native().unwrap().contour().with_node(1, [44.0, -3.0])?;
            curves::set_contour(d, id, c, false).map(|_| ())
        }),
        ("kind", &|d, id| {
            curves::set_seg_kinds(d, id, &nodes, SegType::Arc).map(|_| ())
        }),
        ("nodes", &|d, id| {
            curves::delete_nodes(d, id, &nodes, false).map(|_| ())
        }),
        ("segment", &|d, id| {
            curves::delete_segment(d, id, 2).map(|_| ())
        }),
        ("break", &|d, id| {
            curves::break_at_node(d, id, 2).map(|_| ())
        }),
        ("rect", &|d, id| {
            curves::set_seg_kinds(d, id, &BTreeSet::from([0]), SegType::Cubic).map(|_| ())
        }),
    ];
    for (what, edit) in edits {
        let mut d = doc();
        let l = match what {
            "rect" => shapes::new_rect([0.0, 0.0], [40.0, 30.0], 0.0, None),
            _ => shapes::new_poly(&corners, true, None).unwrap(),
        };
        let id = add(&mut d, dressed(l));
        put_tabs(&mut d, 0, id, &[[0.0, 12.0]]);
        one_step(&mut d, |d| {
            edit(d, id).unwrap_or_else(|e| panic!("{what}: {e}"))
        });
        let l = shape(&d, id);
        assert!(l.is_native() && l.primitive().is_none(), "{what}");
        assert_eq!((l.name.as_str(), &l.ops), ("Edge", &vec![op1()]));
        assert!(near(tab_places(&d, 0, id)[0], [0.0, 12.0], 0.01), "{what}");
    }
    // one that cannot be lifted says why, and nothing changes
    let mut d = doc();
    let id = add(&mut d, shapes::new_point([5.0, 5.0], None));
    let e = refused(&mut d, |d| curves::delete_nodes(d, id, &nodes, false));
    assert_eq!(e, Refused::Lift(LiftError::DrillPoint));

    // two open polylines join into one curve
    let a = add(
        &mut d,
        shapes::new_poly(&[[0.0, 0.0], [9.0, 0.0]], false, None).unwrap(),
    );
    let b = add(
        &mut d,
        shapes::new_poly(&[[20.0, 5.0], [30.0, 5.0]], false, None).unwrap(),
    );
    one_step(&mut d, |d| {
        curves::join_nodes(d, (a, 1), (b, 0), crate::curve::JoinEnds::Line).expect("joins")
    });
    assert_eq!(curves::contour_of(&d, a).unwrap().segs.len(), 3);
}

#[test]
fn an_edit_of_the_outline_ends_the_primitive_and_no_edit_does_not() {
    let mut d = doc();
    let id = drawn(&mut d, [0.0, 0.0], [40.0, 20.0], 0.0);
    let began = shape(&d, id).clone();
    let c = curves::contour_of(&d, id).unwrap().clone();
    let steps = d.history().undo_len();
    curves::set_contour(&mut d, id, c.clone(), false).expect("is so");
    assert_eq!((shape(&d, id), d.history().undo_len()), (&began, steps));
    // a drag away and back
    for (x, still) in [(45.0, false), (40.0, true)] {
        let c = c.with_node(2, [x, 20.0]).unwrap();
        curves::set_contour(&mut d, id, c, true).expect("a frame");
        assert_eq!(shape(&d, id).primitive().is_some(), still);
    }
    assert_eq!(shape(&d, id), &began);
    d.end_continuous();
    one_step(&mut d, |d| {
        curves::set_contour(d, id, c.with_node(2, [45.0, 20.0]).unwrap(), false).expect("moves")
    });
    assert!(shape(&d, id).is_native() && drawn_as(shape(&d, id)).is_none());
}

#[test]
fn reversing_and_plain_paths_leave_the_outline_as_it_is() {
    let mut d = doc();
    let star = Drawing::Polygon {
        centre: [50.0, 50.0],
        radius: 20.0,
        angle: 0.3,
        corners: 5,
        ratio: Some(0.5),
    };
    let id = curves::add_drawn(&mut d, &star).unwrap().value;
    let one = Selection::from([id]);
    let area = |d: &Document| curves::contour_of(d, id).unwrap().signed_area();
    let was = area(&d);
    one_step(&mut d, |d| {
        curves::reverse_curves(d, &one).expect("reverses")
    });
    assert!((area(&d) + was).abs() < 1e-9);
    let form = Form::Polygon {
        corners: 5,
        ratio: Some(0.5),
    };
    assert_eq!(shape(&d, id).primitive().map(|p| p.form()), Some(form));
    assert_eq!(crate::objects::shape_kind(shape(&d, id)), "Star");
    let pts = shape(&d, id).pts.clone();
    let n = one_step(&mut d, |d| {
        curves::convert_to_paths(d, &one).expect("converts")
    });
    assert_eq!((n.value, &shape(&d, id).pts), (1, &pts));
    assert_eq!(crate::objects::shape_kind(shape(&d, id)), "Shape");
    // the legacy ones become the curve they stand for, as a path
    let old = add(&mut d, shapes::new_circle([9.0, 9.0], 4.0, None));
    let n = curves::convert_to_paths(&mut d, &Selection::from([old, id])).unwrap();
    assert_eq!(n.value, 1);
    assert_eq!(drawn_as(shape(&d, old)), Some(DrawnAs::Circle));
    assert!(shape(&d, old).primitive().is_none());
}

/// Copies, live copies of a group turned and mirrored, and ungrouping all move the record with the outline.
#[test]
fn copies_and_placed_groups_keep_the_primitive() {
    let mut d = doc();
    let id = drawn(&mut d, [0.0, 0.0], [40.0, 20.0], 4.0);
    crate::commands::modify::duplicate(&mut d, &Selection::from([id])).expect("copies");
    let copy = *d.selection().iter().next().expect("the copy");
    assert_eq!(drawn_as(shape(&d, copy)), drawn_as(shape(&d, id)));

    let all = Selection::from([id, copy]);
    d.set_selection(all.clone());
    crate::commands::groups::group(&mut d, &all).expect("groups");
    let group = d.selection().clone();
    let n = curves::set_primitive_value(&mut d, &group, Value::Radius(2.5), false).expect("sets");
    assert_eq!(n.value, 2);
    crate::commands::groups::duplicate_linked(&mut d, &group, [100.0, 0.0]).expect("copies");
    crate::commands::run(&mut d, None, |d| {
        let i = d.instances.last_mut().expect("the copy");
        (i.rot_deg, i.mirror) = (30.0, true);
    })
    .expect("turns");
    // a group with linked copies is changed in the group itself
    refused(&mut d, |d| {
        curves::set_primitive_value(d, &group, Value::Radius(1.0), false)
    });
    let both: Selection = d.data().instances.iter().map(|i| i.id).collect();
    let before = d.data().loops.len();
    crate::commands::groups::ungroup(&mut d, &both).expect("ungroups");
    let radii: Vec<_> = (d.data().loops.iter())
        .filter(|l| l.primitive().is_some())
        .map(|l| shapes::corner_radius(l).map(|r| (r * 1000.0).round()))
        .collect();
    assert!(d.data().loops.len() >= before + 4);
    assert_eq!(radii, [Some(2500.0); 4]);
    let text = crate::save_project(d.file()).expect("saves");
    assert_eq!(
        crate::load_project(&text).expect("opens").data.loops,
        d.data().loops
    );
}

/// What is said when a tool makes a polyline is about curves: a drawn rectangle or star of straight lines has none to lose, a
/// rounded one has.
#[test]
fn only_a_shape_with_curves_is_said_to_lose_them() {
    for (radius, said) in [(0.0, false), (4.0, true)] {
        let mut d = doc();
        let id = drawn(&mut d, [0.0, 0.0], [40.0, 20.0], radius);
        let line = shapes::new_poly(&[[0.0, 0.0], [9.0, 9.0], [0.0, 9.0]], true, None).unwrap();
        crate::commands::run(&mut d, None, |d| {
            let l = d.loops.iter_mut().find(|l| l.id == id).unwrap();
            *l = LoopData { id, ..line };
        })
        .unwrap();
        assert_eq!(d.take_follow_note().is_some(), said, "radius {radius}");
    }
}

/// The corners of an older rectangle with a large radius are too coarse to convert it as it is, but a typed radius builds them again.
#[test]
fn a_radius_typed_for_an_older_rectangle_with_a_large_one_counts() {
    for radius in [130.0, 140.0, 400.0] {
        let old = shapes::new_rect([0.0, 0.0], [1000.0, 900.0], radius, None);
        let mut d = doc();
        let id = add(&mut d, old.clone());
        let n = curves::set_primitive_value(&mut d, &[id].into(), Value::Radius(150.0), false);
        assert_eq!(n.expect("sets").value, 1, "{radius}");
        assert_eq!(shapes::corner_radius(shape(&d, id)), Some(150.0));
        assert_eq!(shapes::bbox(shape(&d, id)), shapes::bbox(&old));
        // points that are not that rectangle are left alone
        let mut other = old;
        other.pts.moving()[10] += 50;
        let id = add(&mut d, other);
        let n = curves::set_primitive_value(&mut d, &[id].into(), Value::Radius(150.0), false);
        assert_eq!(n.expect("nothing").value, 0, "{radius}");
    }
}
