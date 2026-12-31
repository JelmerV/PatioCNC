//! Curves everywhere AC2b: the numbers of the nodes in a file, and that what leaves an outline as it is leaves them too.
use super::*;
use crate::shapes::{round_corners, CornerKind};

fn polyline(ids: Value) -> Value {
    json!({"id": 1, "c": 1, "op": 0, "ids": ids, "pts": [0, 0, 40000, 0, 40000, 20000, 0, 20000]})
}

/// Two lines and a half circle.
fn curve(ids: Value) -> Value {
    json!({"id": 1, "c": 1, "op": 0, "ids": ids, "cv": {"s": [0.0, 0.0],
        "g": [["L", 40.0, 0.0], ["A", 40.0, 20.0, 1.0], ["L", 0.0, 0.0]]}})
}

fn numbers(l: &LoopData) -> Vec<u32> {
    let n = match l.native() {
        Some(n) => n.contour().node_count(),
        None => l.pts.count(),
    };
    (0..n).map(|k| l.numbers().at(k)).collect()
}

fn loaded(shape: Value) -> Result<LoopData, String> {
    load_project(&file_with_shape(shape)).map(|f| f.data.loops[0].clone())
}

fn written(l: &LoopData) -> Value {
    let mut f = shapes::blank_project();
    f.data.loops.push(l.clone());
    json_of(&f)["data"]["loops"][0].clone()
}

#[test]
fn numbers_out_of_order_are_saved_as_runs_and_come_back() {
    for (shape, want) in [
        (polyline(json!([3, 4, 1, 2])), vec![3, 4, 1, 2]),
        (polyline(json!([1, 1, 9, 7])), vec![1, 9, 8, 7]),
        (curve(json!([5, 5, 2, 3])), vec![5, 2, 3]),
    ] {
        let l = loaded(shape.clone()).expect("loads");
        assert_eq!(numbers(&l), want);
        assert_eq!(written(&l)["ids"], shape["ids"]);
    }
}

#[test]
fn numbers_in_order_are_not_in_the_file() {
    for shape in [polyline(json!([1, 4])), curve(json!([1, 3]))] {
        let l = loaded(shape).expect("loads");
        assert!(written(&l).get("ids").is_none());
    }
}

#[test]
fn a_file_whose_numbers_do_not_match_its_nodes_is_refused() {
    let wrong = [
        json!([1, 3]),
        json!([1, 5]),
        json!([1, 2, 2, 3]),
        json!([0, 3]),
    ];
    let ids = wrong.into_iter().chain([json!([1, 4, 5])]);
    for shape in ids.map(polyline).chain([curve(json!([1, 4]))]) {
        let e = loaded(shape.clone()).unwrap_err();
        assert!(e.contains("numbers of a shape's nodes"), "{shape}: {e}");
    }
}

#[test]
fn moving_turning_and_converting_keep_the_numbers() {
    for shape in [
        polyline(json!([7, 7, 2, 3, 9, 9])),
        curve(json!([5, 5, 2, 3])),
    ] {
        let l = loaded(shape).expect("loads");
        let was = numbers(&l);
        let mut m = l.clone();
        shapes::translate(&mut m, 3.0, 4.0);
        assert_eq!(numbers(&m), was);
        // mirrored in a group and back: every edge the other way, and as it was again
        let mirrored = crate::model::PartInstance {
            mirror: true,
            rot_deg: 90.0,
            ..Default::default()
        };
        let w = crate::parts::shape_world(&mirrored, &l);
        let mut there = numbers(&w);
        assert!(w.numbers().turned_from(l.numbers()));
        assert_ne!(there, was);
        there.sort_unstable();
        let mut all = was.clone();
        all.sort_unstable();
        assert_eq!(there, all);
        let back = crate::parts::shape_local(&mirrored, &w);
        assert_eq!(numbers(&back), was);
        assert!(!back.numbers().turned_from(l.numbers()));
        // as a polyline the nodes of a curve are still there
        let mut p = l.clone();
        p.drop_native();
        assert!(was.iter().all(|n| numbers(&p).contains(n)));
        assert_eq!(p.pts.numbers().at(0), was[0]);
    }
}

#[test]
fn a_fillet_keeps_the_numbers_of_the_outline_it_was_made_from() {
    let l = loaded(polyline(json!([3, 4, 1, 2]))).expect("loads");
    let round = round_corners(&l, CornerKind::Fillet, 3.0).unwrap().0;
    let mut f = shapes::blank_project();
    f.data.loops.push(round.clone());
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    assert_eq!(back.data.loops[0], round);
    let source = &back.data.loops[0].fillet.as_ref().unwrap().source;
    assert_eq!(source.numbers(), l.pts.numbers());
}
