//! Curves everywhere AC1b: the node types on the wire, and that they are part of the shape but not of its geometry.
use super::*;
use crate::curve::NodeType::{self, Corner, Smooth, Symmetric};
use crate::curve::Seg;

/// Closed, four nodes: a line, a cubic that leaves it along its tangent, a cubic with equal handles in line, a cubic.
fn shape_with(n: Value) -> Value {
    json!({"id": 1, "c": 1, "op": 0, "cv": {"s": [0.0, 0.0], "g": [
        ["L", 40.0, 0.0],
        ["C", 50.0, 0.0, 60.0, 10.0, 60.0, 20.0],
        ["C", 60.0, 30.0, 40.0, 50.0, 30.0, 40.0],
        ["C", 20.0, 45.0, 5.0, 10.0, 0.0, 0.0]
    ], "n": n}})
}

fn loaded(n: Value) -> LoopData {
    let f = load_project(&file_with_shape(shape_with(n))).expect("loads");
    f.data.loops[0].clone()
}

fn types(l: &LoopData) -> &[NodeType] {
    l.native().expect("native").contour().types()
}

#[test]
fn every_type_comes_back_from_a_save() {
    let l = loaded(json!("csyc"));
    assert_eq!(types(&l), [Corner, Smooth, Symmetric, Corner]);
    let mut f = shapes::blank_project();
    f.data.loops.push(l);
    crate::persistence::validate_and_normalize(&mut f.data);
    let j = json_of(&f);
    assert_eq!(j["data"]["loops"][0]["cv"]["n"], json!("csyc"));
    assert_eq!(j["v"], json!(persistence::CURRENT_VERSION));
    let text = save_project(&f).expect("saves");
    let back = load_project(&text).expect("loads");
    assert_eq!(back.data.loops, f.data.loops);
    assert!(
        save_project(&back).expect("saves") == text,
        "the same text again"
    );
}

#[test]
fn a_curve_without_types_writes_none() {
    let mut without = shape_with(json!(""));
    without["cv"].as_object_mut().expect("object").remove("n");
    let f = load_project(&file_with_shape(without)).expect("loads");
    assert!(types(&f.data.loops[0]).is_empty());
    let j = json_of(&f);
    let keys: Vec<_> = (j["data"]["loops"][0]["cv"].as_object())
        .expect("object")
        .keys()
        .cloned()
        .collect();
    assert_eq!(keys, ["g", "s"]);
}

#[test]
fn a_type_the_outline_contradicts_is_read_as_a_corner_and_no_point_moves() {
    let plain = loaded(json!("cccc"));
    // every node is asked to be what it is not: the last one has a bend, and only node 2 has two equal handles
    for (n, want) in [
        ("ssss", [Corner, Smooth, Smooth, Corner]),
        ("yyyy", [Corner, Corner, Symmetric, Corner]),
    ] {
        let l = loaded(json!(n));
        assert_eq!(types(&l), want, "{n}");
        assert_eq!(l.pts, plain.pts);
        let segs = |l: &LoopData| l.native().expect("native").contour().segs.clone();
        assert_eq!(segs(&l), segs(&plain));
    }
}

#[test]
fn types_that_do_not_fit_the_nodes_are_refused() {
    let not = "node types do not match its nodes";
    for (n, why) in [
        (json!(""), not),
        (json!("ccc"), not),
        (json!("ccccc"), not),
        (json!("c".repeat(100_000)), not),
        (json!("cccx"), not),
        (json!("CCCC"), not),
        (json!("ccc "), not),
        (json!("ccc\u{0441}"), not), // a Cyrillic letter that looks like c
        (json!(["c", "c", "c", "c"]), "invalid type"),
        (json!(4), "invalid type"),
        (json!({"0": "c"}), "invalid type"),
    ] {
        let e = load_project(&file_with_shape(shape_with(n.clone()))).expect_err("refused");
        assert!(e.to_string().contains(why), "{n}: {e}");
    }
    // on an open curve there is one node more
    let mut open = shape_with(json!("csyc"));
    open["c"] = json!(0);
    assert!(load_project(&file_with_shape(open.clone())).is_err());
    open["cv"]["n"] = json!("csycc");
    assert!(load_project(&file_with_shape(open)).is_ok());
}

#[test]
fn a_type_is_part_of_the_shape_but_not_of_its_geometry() {
    let (a, b) = (loaded(json!("csyc")), loaded(json!("cccc")));
    assert_ne!(a, b, "a change to save and to undo");
    let (ca, cb) = (a.native().expect("native"), b.native().expect("native"));
    assert_eq!(contour_key(ca.contour()), contour_key(cb.contour()));
    let key = |n: &Native| serde_json::to_string(&wire(n.contour())).expect("json");
    assert_eq!(key(ca), key(cb));
    assert!(!key(ca).contains("\"n\""));
    assert_eq!(a.pts, b.pts);
}

#[test]
fn a_shape_keeps_its_types_through_moves_and_mirrors() {
    let l = loaded(json!("csyc"));
    let want = types(&l).to_vec();
    let mut m = l.clone();
    shapes::translate(&mut m, 12.5, -3.25);
    assert_eq!(types(&m), want);
    // a mirror keeps the direction of an outline, so its nodes run the other way round from the start
    let mut m = l.clone();
    assert!(m.transform_native(&affine(-1.0, 0.0, 0.0, 1.0, 100.0, 0.0), true));
    assert_eq!(types(&m), [Corner, Corner, Symmetric, Smooth]);
    // stretched: collinear stays collinear and halves stay halves
    let mut m = l.clone();
    assert!(m.transform_native(&affine(1.7, 0.0, 0.0, 0.6, 0.0, 0.0), true));
    assert_eq!(types(&m), want);
    // once it is a polyline there is nothing to have a type
    let mut m = l;
    m.drop_native();
    assert!(m.native().is_none());
}

#[test]
fn a_contour_set_on_a_shape_stores_only_types_its_outline_allows() {
    let l = loaded(json!("csyc"));
    let mut c = l.native().expect("native").contour().clone();
    // a handle moved without a word to the types: the outline has a corner at node 2 now
    let Seg::Cubic { c1, .. } = &mut c.segs[2] else {
        panic!("{c:?}")
    };
    *c1 = [70.0, 25.0];
    assert_eq!(c.types(), [Corner, Smooth, Symmetric, Corner]);
    let mut l = LoopData::default();
    l.set_native(c, None).expect("sets");
    assert_eq!(types(&l), [Corner, Smooth, Corner, Corner]);
}
