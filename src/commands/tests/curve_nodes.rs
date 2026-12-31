//! Curves everywhere AC1b: the node edits as commands. Each is one step that Undo takes back whole, or a reason and no
//! change; the pieces and the joined shape keep what belongs to the shapes they came from.
use super::*;
use crate::commands::curves::{self, CurveCommandError as Refused};
use crate::curve::{Contour, CurveError, JoinEnds, NodeType, Seg};
use crate::ids::LayerId;
use crate::model::Layer;
use std::collections::BTreeSet;

pub(super) fn op(n: i64) -> OperationId {
    OperationId::from_wire(n).expect("non-zero")
}

fn layer(n: i64) -> Layer {
    serde_json::from_value(serde_json::json!({"id": n, "name": "Signs"})).expect("a layer")
}

/// A 40 by 20 mm outline of three lines and a curve on top.
fn outline() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .cubic([30.0, 28.0], [10.0, 28.0], [0.0, 20.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes")
}

fn wave(x: f64) -> Contour {
    Contour::new([x, 60.0])
        .cubic([x + 5.0, 70.0], [x + 14.0, 60.0], [x + 20.0, 60.0])
        .cubic([x + 26.0, 60.0], [x + 35.0, 70.0], [x + 40.0, 60.0])
}

/// The document of the other tests with the curve `c` added: named, on layer 5 and cut by operation 1.
fn with(c: Contour) -> (Document, ObjectId) {
    let mut d = doc();
    let id = curves::add_contour(&mut d, c).expect("adds").value;
    crate::commands::run(&mut d, None, |d| {
        d.layers.push(layer(5));
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.name = "Edge".into();
        l.lay = Some(LayerId::from_wire(5));
        l.ops = vec![op1()];
    })
    .expect("sets up");
    let _ = d.take_follow_note();
    (d, id)
}

pub(super) fn shape(d: &Document, id: ObjectId) -> &LoopData {
    d.data().loops.iter().find(|l| l.id == id).expect("there")
}

pub(super) fn contour(d: &Document, id: ObjectId) -> Contour {
    curves::contour_of(d, id).expect("a curve").clone()
}

/// Puts manual tabs at `at` on shape `id` in the operation at `k`.
pub(super) fn put_tabs(d: &mut Document, k: usize, id: ObjectId, at: &[[f64; 2]]) {
    crate::commands::run(d, None, |d| {
        let tabs = (at.iter()).map(|p| shapes::tab_anchor(&d.loops, id, *p).expect("anchors"));
        let tabs: Vec<_> = tabs.collect();
        d.ops[k].p.tab_pts.get_or_insert_default().extend(tabs);
    })
    .expect("tabs");
}

/// Where the tabs on shape `id` are.
pub(super) fn tab_places(d: &Document, k: usize, id: ObjectId) -> Vec<[f64; 2]> {
    let l = shape(d, id);
    let tabs = d.data().ops[k].p.tab_pts.iter().flatten();
    tabs.filter(|t| t.s == id)
        .map(|t| shapes::places::point_at(l, &t.place).expect("a place").0)
        .collect()
}

fn at(p: [f64; 2], q: [f64; 2]) -> bool {
    (p[0] - q[0]).hypot(p[1] - q[1]) < 0.01
}

/// `edit` is one step, which Undo takes back and Redo makes again, and the project can be saved and opened after it.
pub(super) fn one_step<T>(d: &mut Document, edit: impl FnOnce(&mut Document) -> T) -> T {
    let before = d.data().clone();
    let steps = d.history().undo_len();
    let r = edit(d);
    assert_eq!(d.history().undo_len(), steps + 1, "one step");
    let after = d.data().clone();
    d.undo(Scope::All).expect("undo");
    assert_eq!(d.data().loops, before.loops);
    assert_eq!(d.data().ops, before.ops);
    d.redo(Scope::All).expect("redo");
    assert_eq!(d.data().loops, after.loops);
    assert_eq!(d.data().ops, after.ops);
    let text = crate::save_project(d.file()).expect("saves");
    let back = crate::load_project(&text).expect("opens");
    assert_eq!(back.data.loops, after.loops);
    r
}

/// `edit` is refused: no step, no change.
pub(super) fn refused<T: std::fmt::Debug>(
    d: &mut Document,
    edit: impl FnOnce(&mut Document) -> Result<T, Refused>,
) -> Refused {
    let (before, steps) = (d.data().clone(), d.history().undo_len());
    let e = edit(d).expect_err("refused");
    assert_eq!(d.history().undo_len(), steps);
    assert_eq!(d.data(), &before);
    assert!(!e.to_string().is_empty());
    e
}

#[test]
fn node_types_are_set_in_one_step_and_the_nodes_that_cannot_are_named() {
    let (mut d, id) = with(wave(0.0));
    let nodes = BTreeSet::from([0, 1]);
    let r = one_step(&mut d, |d| {
        curves::set_node_types(d, id, &nodes, NodeType::Symmetric).expect("sets")
    });
    assert_eq!(r.value.set, 1);
    assert_eq!(r.value.refused, [(0, CurveError::EndNode)]);
    assert_eq!(contour(&d, id).node_type(1), Some(NodeType::Symmetric));
    // again: nothing to do, no step
    let steps = d.history().undo_len();
    let r = curves::set_node_types(&mut d, id, &nodes, NodeType::Symmetric).expect("is so");
    assert!(r.value.set == 1 && !r.changed.any());
    assert_eq!(d.history().undo_len(), steps);
    // only a type: no point moves, and it is a step all the same
    let pts = shape(&d, id).pts.clone();
    one_step(&mut d, |d| {
        curves::set_node_types(d, id, &nodes, NodeType::Corner).expect("sets")
    });
    assert_eq!(shape(&d, id).pts, pts);
    let ends = BTreeSet::from([0, 2]);
    let e = refused(&mut d, |d| {
        curves::set_node_types(d, id, &ends, NodeType::Smooth)
    });
    assert_eq!(e, Refused::Curve(CurveError::EndNode));

    let (mut d, id) = with(outline());
    let corner = BTreeSet::from([2]);
    let e = refused(&mut d, |d| {
        curves::set_node_types(d, id, &corner, NodeType::Symmetric)
    });
    assert_eq!(e, Refused::Curve(CurveError::OneHandle));
}

#[test]
fn deleted_nodes_leave_the_tabs_and_the_start_where_they_were() {
    let (split, _) = outline().split(2, 0.4).expect("splits");
    let (mut d, id) = with(split);
    put_tabs(&mut d, 0, id, &[[20.0, 0.0], [40.0, 15.0]]);
    crate::commands::run(&mut d, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.start = shapes::places::nearest(l, [40.0, 10.0]);
    })
    .expect("start");
    let new = BTreeSet::from([3]);
    one_step(&mut d, |d| {
        curves::delete_nodes(d, id, &new, true).expect("deletes")
    });
    let c = contour(&d, id);
    let (Seg::Cubic { c1: a, .. }, Seg::Cubic { c1: b, .. }) = (c.segs[2], outline().segs[2])
    else {
        panic!("{c:?}")
    };
    assert!(at(a, b), "the curve before the split is back: {a:?}");
    // the corner at (0, 20) goes: the box is smaller, the tabs and the start stay where they were
    let corner = BTreeSet::from([0]);
    one_step(&mut d, |d| {
        curves::delete_nodes(d, id, &corner, false).expect("deletes")
    });
    let places = tab_places(&d, 0, id);
    assert!(at(places[1], [40.0, 15.0]), "{places:?}");
    let l = shape(&d, id);
    let start = shapes::places::start_point(l).expect("a point");
    assert!(at(start, [40.0, 10.0]), "{start:?}");
    let all = BTreeSet::from([0, 1]);
    let e = refused(&mut d, |d| curves::delete_nodes(d, id, &all, true));
    assert_eq!(e, Refused::Curve(CurveError::TooFewNodes));
}

#[test]
fn a_deleted_segment_opens_a_closed_curve_and_takes_its_tabs() {
    let (mut d, id) = with(outline());
    put_tabs(&mut d, 0, id, &[[20.0, 0.0], [40.0, 15.0], [0.0, 5.0]]);
    let r = one_step(&mut d, |d| {
        curves::delete_segment(d, id, 1).expect("deletes")
    });
    assert_eq!(r.value, [id]);
    assert_eq!(d.selection(), &Selection::from([id]));
    let c = contour(&d, id);
    assert!(!c.closed && c.segs.len() == 3);
    assert_eq!((c.start, c.end()), ([40.0, 20.0], [40.0, 0.0]));
    let places = tab_places(&d, 0, id);
    assert!(places.len() == 2 && at(places[0], [20.0, 0.0]) && at(places[1], [0.0, 5.0]));
    let l = shape(&d, id);
    assert_eq!((l.name.as_str(), l.ops.as_slice()), ("Edge", &[op1()][..]));
    assert_eq!(l.start, None);
    // closed again with a line, the tabs are in force where they were
    one_step(&mut d, |d| {
        curves::join_nodes(d, (id, 0), (id, 3), JoinEnds::Line).expect("closes")
    });
    assert!(contour(&d, id).closed);
    let places = tab_places(&d, 0, id);
    assert!(at(places[0], [20.0, 0.0]) && at(places[1], [0.0, 5.0]));
}

#[test]
fn an_open_curve_becomes_two_shapes_that_keep_everything() {
    for delete in [true, false] {
        let c = wave(0.0).line([60.0, 60.0]);
        let (mut d, id) = with(c.clone());
        let known: Vec<_> = d.data().loops.iter().map(|l| l.id).collect();
        put_tabs(&mut d, 0, id, &[c.eval(0, 0.5).unwrap(), [50.0, 60.0]]);
        let r = one_step(&mut d, |d| match delete {
            true => curves::delete_segment(d, id, 1).expect("deletes"),
            false => curves::break_at_node(d, id, 1).expect("breaks"),
        });
        let [first, second] = r.value[..] else {
            panic!("{r:?}")
        };
        assert_eq!(first, id);
        assert!(!known.contains(&second));
        assert_eq!(d.selection(), &Selection::from([first, second]));
        let (a, b) = (shape(&d, first), shape(&d, second));
        assert_eq!((&a.name, a.lay, &a.ops), (&b.name, b.lay, &b.ops));
        assert_eq!(
            (a.name.as_str(), a.lay),
            ("Edge", Some(LayerId::from_wire(5)))
        );
        assert_eq!(contour(&d, first).segs, [c.segs[0]]);
        let rest = if delete { 2 } else { 1 };
        assert_eq!(contour(&d, second).segs, c.segs[rest..]);
        // each tab is on the piece its place went to
        let (ta, tb) = (tab_places(&d, 0, first), tab_places(&d, 0, second));
        assert!(
            ta.len() == 1 && at(ta[0], c.eval(0, 0.5).unwrap()),
            "{ta:?}"
        );
        assert!(tb.len() == 1 && at(tb[0], [50.0, 60.0]), "{tb:?}");
    }
}

#[test]
fn a_closed_curve_broken_at_a_node_and_joined_again_is_the_same_curve() {
    let (mut d, id) = with(outline());
    put_tabs(&mut d, 0, id, &[[20.0, 0.0]]);
    let r = one_step(&mut d, |d| curves::break_at_node(d, id, 2).expect("breaks"));
    assert_eq!(r.value, [id]);
    let c = contour(&d, id);
    assert!(!c.closed && c.start == [40.0, 20.0] && c.end() == c.start);
    one_step(&mut d, |d| {
        curves::join_nodes(d, (id, 4), (id, 0), JoinEnds::Middle).expect("closes")
    });
    let c = contour(&d, id);
    assert!(c.closed && c.segs.len() == 4);
    assert!(at(tab_places(&d, 0, id)[0], [20.0, 0.0]));
}

/// Opened at its second node it begins with that one, and still runs the same way round.
#[test]
fn half_a_disc_broken_at_either_node_and_joined_again_keeps_its_tabs() {
    let mut half = Contour::new([0.0, 0.0]);
    half.segs.push(Seg::Arc {
        to: [40.0, 0.0],
        bulge: -1.0,
    });
    let half = half.line([0.0, 0.0]).close().expect("closes");
    let on = [[20.0, 20.0], [12.0, 0.0]];
    for node in [0, 1] {
        let (mut d, id) = with(half.clone());
        put_tabs(&mut d, 0, id, &on);
        one_step(&mut d, |d| {
            curves::break_at_node(d, id, node).expect("breaks")
        });
        one_step(&mut d, |d| {
            curves::join_nodes(d, (id, 0), (id, 2), JoinEnds::Line).expect("closes")
        });
        let places = tab_places(&d, 0, id);
        assert!(at(places[0], on[0]) && at(places[1], on[1]), "{places:?}");
    }
}

/// The last node of a path that was closed where it began can lie on the first one in whole micrometres, and is drawn once.
#[test]
fn tabs_stay_on_a_curve_whose_last_node_lies_on_its_first() {
    let c = Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .line([40.0, 20.0])
        .line([0.0, 20.0])
        .line([0.0003, 0.0])
        .line([0.0, 0.0])
        .close()
        .expect("closes");
    let on = [[0.0, 7.0], [40.0, 7.0], [30.0, 0.0]];
    let (mut d, id) = with(c);
    put_tabs(&mut d, 0, id, &on);
    let places = tab_places(&d, 0, id);
    assert!((0..3).all(|k| at(places[k], on[k])), "{places:?}");
    // on the side that the fourth node begins, not on the last one, which is 0.0003 mm
    let tabs = d.data().ops[0].p.tab_pts.as_ref().expect("tabs");
    let first = tabs.iter().find(|t| t.s == id).expect("a tab");
    assert_eq!(first.place.node, 4);
    // and when another node goes
    one_step(&mut d, |d| {
        curves::delete_nodes(d, id, &BTreeSet::from([2]), false).expect("deletes")
    });
    let places = tab_places(&d, 0, id);
    assert!(at(places[0], on[0]) && at(places[2], on[2]), "{places:?}");
}

#[test]
fn two_curves_joined_keep_the_first_shape_and_the_operations_of_both() {
    let (mut d, first) = with(wave(0.0));
    // the second runs towards the first, is approximate, and is cut by operation 2 and, by its layer, by operation 3
    let second = curves::add_contour(&mut d, wave(41.0).reversed().0)
        .expect("adds")
        .value;
    crate::commands::run(&mut d, None, |d| {
        for n in [2, 3] {
            let mut o = d.ops[0].clone();
            o.id = op(n);
            o.p.tab_pts = None;
            d.ops.push(o);
        }
        d.oid = 3;
        d.layers.push(layer(6));
        d.ops[2].p.layers = vec![LayerId::from_wire(6)];
        let l = d.loops.iter_mut().find(|l| l.id == second).expect("there");
        let c = l.native().expect("curve").contour().clone();
        l.set_native(c, Some(0.004)).expect("sets");
        l.ops = vec![op(2)];
        l.lay = Some(LayerId::from_wire(6));
        l.name = "Other".into();
    })
    .expect("sets up");
    put_tabs(&mut d, 0, first, &[[20.0, 60.0]]);
    put_tabs(&mut d, 1, second, &[[61.0, 60.0]]);
    let r = one_step(&mut d, |d| {
        curves::join_nodes(d, (first, 2), (second, 2), JoinEnds::Middle).expect("joins")
    });
    assert_eq!(r.value, first);
    assert_eq!(d.selection(), &Selection::from([first]));
    assert!(d.data().loops.iter().all(|l| l.id != second));
    let l = shape(&d, first);
    assert_eq!(
        (l.name.as_str(), l.lay),
        ("Edge", Some(LayerId::from_wire(5)))
    );
    assert_eq!(l.ops, [op1(), op(2), op(3)]);
    assert_eq!(l.native().and_then(|n| n.error_bound()), Some(0.004));
    let c = contour(&d, first);
    assert_eq!(
        (c.start, c.segs.len(), c.end()),
        ([0.0, 60.0], 4, [81.0, 60.0])
    );
    assert_eq!(c.node(2), Some([40.5, 60.0]));
    assert!(at(tab_places(&d, 0, first)[0], [20.0, 60.0]));
    assert!(at(tab_places(&d, 1, first)[0], [61.0, 60.0]));
}

#[test]
fn what_cannot_be_edited_is_refused_with_its_reason() {
    let (mut d, id) = with(wave(0.0));
    let other = curves::add_contour(&mut d, wave(60.0)).expect("adds").value;
    let ring = curves::add_contour(&mut d, outline()).expect("adds").value;
    let point = shapes::new_point([5.0, 90.0], None);
    let point = crate::commands::modify::add_shape(&mut d, point);
    let point = point.expect("adds").value;
    let grouped = ObjectId::from_wire(11);
    let one = BTreeSet::from([1]);
    let join = |d: &mut Document, a, b| curves::join_nodes(d, a, b, JoinEnds::Line);

    // nothing that can be one (a polyline is lifted), in a group, not there
    assert_eq!(
        refused(&mut d, |d| curves::delete_segment(d, point, 0)),
        Refused::Lift(crate::shapes::LiftError::DrillPoint)
    );
    for id in [grouped, ObjectId::from_wire(999)] {
        assert!(matches!(
            refused(&mut d, |d| curves::break_at_node(d, id, 1)),
            Refused::NotEditable(_)
        ));
    }
    // an end that is none, one end with itself, a closed curve, a segment and a node that are not there
    let not_an_end = Refused::Curve(CurveError::NotAnEnd);
    for (a, b) in [
        ((id, 1), (other, 0)),
        ((id, 0), (id, 0)),
        ((id, 0), (id, 1)),
        ((id, 0), (ring, 0)),
        ((id, 9), (other, 0)),
    ] {
        assert_eq!(refused(&mut d, |d| join(d, a, b)), not_an_end);
    }
    for e in [
        refused(&mut d, |d| curves::delete_segment(d, id, 2)),
        refused(&mut d, |d| curves::break_at_node(d, id, 3)),
        refused(&mut d, |d| curves::delete_nodes(d, id, &[7].into(), true)),
    ] {
        assert_eq!(e, Refused::Curve(CurveError::NoSuchSeg));
    }
    assert_eq!(
        refused(&mut d, |d| curves::break_at_node(d, id, 2)),
        Refused::Curve(CurveError::AlreadyEnd)
    );
    // copied by a live array, the other not
    crate::commands::run(&mut d, None, |d| {
        let l = d.loops.iter_mut().find(|l| l.id == other).expect("there");
        l.arr = Some(1);
    })
    .expect("array");
    assert_eq!(
        refused(&mut d, |d| join(d, (id, 2), (other, 0))),
        Refused::NotEditable(crate::why::ONE_ARRAY)
    );
    // locked, one of two is enough
    edit_shapes(&mut d, None, &Selection::from([other]), false, |l| {
        l.lock = true
    })
    .expect("locks");
    for e in [
        refused(&mut d, |d| join(d, (id, 2), (other, 0))),
        refused(&mut d, |d| {
            curves::set_node_types(d, other, &one, NodeType::Corner)
        }),
        refused(&mut d, |d| curves::delete_nodes(d, other, &one, true)),
    ] {
        assert_eq!(e, Refused::NotEditable(crate::why::LOCKED));
    }
}

#[test]
fn a_change_of_type_alone_is_named_and_recorded() {
    let (mut d, id) = with(wave(0.0));
    let before = d.data().clone();
    curves::set_node_types(&mut d, id, &BTreeSet::from([1]), NodeType::Corner).expect("sets");
    let all = crate::changes::diff(&before, d.data());
    assert_eq!(all.len(), 1, "{all:?}");
    assert!(all[0].text.ends_with("reshaped"), "{all:?}");
}

#[test]
fn both_pieces_keep_the_flip_of_a_flute_and_the_bound_of_an_approximate_curve() {
    let c = wave(0.0);
    let (mut d, id) = with(c.clone());
    crate::commands::run(&mut d, None, |d| {
        d.ops[0].p.flute = Some(crate::flute::Flute {
            flip: vec![id],
            ..Default::default()
        });
        let l = d.loops.iter_mut().find(|l| l.id == id).expect("there");
        l.set_native(c, Some(0.003)).expect("sets");
    })
    .expect("sets up");
    let flips = |d: &Document| d.data().ops[0].p.flute.clone().expect("a flute").flip;
    let r = one_step(&mut d, |d| curves::break_at_node(d, id, 1).expect("breaks"));
    let second = r.value[1];
    assert_eq!(flips(&d), [id, second]);
    for id in [id, second] {
        let bound = shape(&d, id).native().and_then(|n| n.error_bound());
        assert_eq!(bound, Some(0.003));
    }
    // joined, the path runs with the first curve's flip: here one that is not flipped takes in one that is
    let plain = curves::add_contour(&mut d, wave(60.0)).expect("adds").value;
    edit_shapes(&mut d, None, &Selection::from([plain]), false, |l| {
        l.ops = vec![op1()]
    })
    .expect("cut");
    one_step(&mut d, |d| {
        curves::join_nodes(d, (plain, 0), (second, 1), JoinEnds::Line).expect("joins")
    });
    assert_eq!(flips(&d), [id]);
}

#[test]
fn opening_a_curve_drops_its_chosen_start() {
    for delete in [true, false] {
        let (mut d, id) = with(outline());
        edit_shapes(&mut d, None, &Selection::from([id]), false, |l| {
            l.start = shapes::places::round(l, 0.4)
        })
        .expect("start");
        one_step(&mut d, |d| match delete {
            true => curves::delete_segment(d, id, 2).expect("deletes"),
            false => curves::break_at_node(d, id, 2).expect("breaks"),
        });
        assert_eq!(shape(&d, id).start, None);
    }
}
