use super::*;
use crate::model::{PartDef, ProjectFile};
use crate::{load_project, persistence, save_project, shapes};
use serde_json::{json, Value};

mod transform;

/// A closed contour of a line, a half-circle arc and a cubic back to the start.
fn slot_like() -> Contour {
    Contour::new([0.0, 0.0])
        .line([40.0, 0.0])
        .arc([40.0, 20.0], 1.0)
        .cubic([25.0, 30.0], [10.0, 10.0], [0.0, 0.0])
        .close()
        .expect("closes")
}

fn with_native(c: Contour) -> ProjectFile {
    let mut f = shapes::blank_project();
    let mut l = LoopData::default();
    l.set_native(c, None).expect("valid");
    f.data.loops.push(l);
    crate::persistence::validate_and_normalize(&mut f.data);
    f
}

fn json_of(f: &ProjectFile) -> Value {
    serde_json::from_str(&save_project(f).expect("saves")).expect("json")
}

/// The saved project with its one shape's wire form replaced by `shape` (merged over the native shape's fields).
fn file_with_shape(v: u32, shape: Value) -> String {
    let mut j = json_of(&with_native(slot_like()));
    j["v"] = json!(v);
    j["data"]["loops"][0] = shape;
    j.to_string()
}

fn native_shape() -> Value {
    json!({"id": 1, "c": 1, "op": 0, "cv": {"s": [0.0, 0.0], "g": [["L", 40.0, 0.0], ["A", 40.0, 20.0, 1.0], ["L", 0.0, 0.0]]}})
}

#[test]
fn a_native_shape_is_saved_as_its_contour_in_format_3_and_read_back_the_same() {
    let f = with_native(slot_like());
    let j = json_of(&f);
    assert_eq!(j["v"], json!(3));
    let shape = &j["data"]["loops"][0];
    assert!(
        shape.get("pts").is_none(),
        "no second polyline on disk: {shape}"
    );
    assert_eq!(shape["c"], json!(1));
    assert_eq!(shape["cv"]["s"], json!([0.0, 0.0]));
    assert_eq!(
        shape["cv"]["g"],
        json!([
            ["L", 40.0, 0.0],
            ["A", 40.0, 20.0, 1.0],
            ["C", 25.0, 30.0, 10.0, 10.0, 0.0, 0.0]
        ])
    );
    let back = load_project(&save_project(&f).expect("saves")).expect("loads");
    assert_eq!(back.data.loops, f.data.loops);
    let n = back.data.loops[0].native().expect("still native");
    assert_eq!(n.contour(), &slot_like());
    assert_eq!(
        back.data.loops[0].pts,
        derive_pts(&slot_like()).expect("derives")
    );
    // saved again, byte for byte (`float_roundtrip`: a number is read back as the same f64, see
    // `arbitrary_decimals_read_back_exactly`)
    assert_eq!(save_project(&back), save_project(&f));
}

#[test]
fn derived_points_follow_the_contour_within_the_tolerance() {
    let f = with_native(slot_like());
    let l = &f.data.loops[0];
    assert!(l.closed());
    let lowered = slot_like()
        .lower(DERIVE_TOL_MM, LowerLimits::default(), &|| false)
        .expect("lowers");
    let (pts, err) = lowered.to_kernel().expect("kernel");
    assert_eq!(l.pts, pts);
    assert!(err <= DERIVE_TOL_MM + crate::curve::QUANT_ERR_MM, "{err}");
    // more than the three corners: the arc and the cubic are followed
    assert!(l.pts.len() / 2 > 20, "{} points", l.pts.len() / 2);
}

#[test]
fn a_plain_project_stays_format_2_and_byte_identical() {
    let mut f = shapes::blank_project();
    f.data
        .loops
        .push(shapes::new_circle([50.0, 50.0], 20.0, None));
    crate::persistence::validate_and_normalize(&mut f.data);
    let text = save_project(&f).expect("saves");
    assert_eq!(json_of(&f)["v"], json!(2));
    assert!(!text.contains("\"cv\""));
    assert_eq!(persistence::project_for_save(&f, "x").v, 2);
    let back = load_project(&text).expect("loads");
    assert_eq!(save_project(&back).expect("saves"), text);
}

#[test]
fn every_writer_stamps_format_3_for_native_geometry() {
    let mut f = with_native(slot_like());
    // a project still stamped 2 in memory (as a recovery snapshot holds it) is written as 3
    f.v = 2;
    assert_eq!(json_of(&f)["v"], json!(3));
    assert_eq!(persistence::project_for_save(&f, "x").v, 3);
    // the recovery path: the snapshot's project goes through save_project and load_project
    let raw = serde_json::to_string(&f).expect("raw");
    let snap: ProjectFile = serde_json::from_str(&raw).expect("snapshot decodes");
    assert!(load_project(&save_project(&snap).expect("saves")).is_ok());
    // a native shape in a Part counts too
    let mut g = shapes::blank_project();
    let mut l = LoopData::default();
    l.set_native(slot_like(), None).expect("valid");
    g.data.parts.push(PartDef {
        loops: vec![l],
        ..Default::default()
    });
    assert_eq!(format_version(&g.data), 3);
    assert_eq!(json_of(&g)["v"], json!(3));
}

#[test]
fn native_geometry_in_an_older_format_file_is_refused() {
    let e = load_project(&file_with_shape(2, native_shape())).unwrap_err();
    assert!(e.contains("format 2"), "{e}");
    assert!(load_project(&file_with_shape(3, native_shape())).is_ok());
}

#[test]
fn conflicting_or_malformed_native_shapes_are_refused() {
    let bad = |edit: &dyn Fn(&mut Value)| {
        let mut s = native_shape();
        edit(&mut s);
        load_project(&file_with_shape(3, s)).unwrap_err()
    };
    for hint in ["cr", "el", "rc", "pt"] {
        let e = bad(&|s| s[hint] = json!(1.0));
        assert!(e.contains(&format!("\"{hint}\"")), "{hint}: {e}");
    }
    assert!(bad(&|s| s["pts"] = json!([0, 0, 1000, 0, 0, 1000])).contains("saved points"));
    assert!(bad(&|s| s["ce"] = json!(-1.0)).contains("approximation bound"));
    assert!(bad(&|s| s["c"] = json!(2)).contains("open or closed"));
    // closed, but the outline does not come back to its start
    assert!(bad(&|s| s["cv"]["g"][2] = json!(["L", 1.0, 0.0])).contains("open or closed"));
    // a zero-length segment
    assert!(
        bad(&|s| s["cv"]["g"][0] = json!(["L", 0.0, 0.0])).contains("curved shape is not valid")
    );
    // an arc with no bulge
    assert!(bad(&|s| s["cv"]["g"][1] = json!(["A", 40.0, 20.0, 0.0]))
        .contains("curved shape is not valid"));
    // unknown kind, wrong count of numbers
    assert!(!bad(&|s| s["cv"]["g"][0] = json!(["Q", 40.0, 0.0])).is_empty());
    assert!(!bad(&|s| s["cv"]["g"][0] = json!(["L", 40.0])).is_empty());
    assert!(!bad(&|s| s["cv"]["g"][0] = json!(["L", 40.0, 0.0, 1.0])).is_empty());
    // out of range (open, so it is not refused for its closure first)
    assert!(bad(&|s| {
        s["c"] = json!(0);
        s["cv"]["s"] = json!([1.0e9, 0.0]);
    })
    .contains("curved shape is not valid"));
    // too small to keep on the 1/1000 mm grid
    let tiny = json!({"id": 1, "c": 1, "op": 0, "cv": {"s": [0.0, 0.0], "g": [["L", 0.0001, 0.0], ["L", 0.0001, 0.0001], ["L", 0.0, 0.0]]}});
    assert!(load_project(&file_with_shape(3, tiny))
        .unwrap_err()
        .contains("curved shape is not valid"));
    // an error bound without native geometry
    let mut legacy = native_shape();
    legacy["cv"] = Value::Null;
    legacy["pts"] = json!([0, 0, 1000, 0, 0, 1000]);
    legacy["ce"] = json!(0.001);
    assert!(load_project(&file_with_shape(3, legacy))
        .unwrap_err()
        .contains("approximation bound"));
}

#[test]
fn an_error_bound_is_kept() {
    let mut f = shapes::blank_project();
    let mut l = LoopData::default();
    l.set_native(slot_like(), Some(0.002)).expect("valid");
    f.data.loops.push(l);
    let back = load_project(&save_project(&f).expect("saves")).expect("loads");
    assert_eq!(
        back.data.loops[0].native().and_then(Native::error_bound),
        Some(0.002)
    );
    let mut m = LoopData::default();
    assert_eq!(
        m.set_native(slot_like(), Some(f64::NAN)),
        Err(NativeError::BadErrorBound)
    );
    assert_eq!(m, LoopData::default(), "nothing changes on an error");
}

#[test]
fn a_shape_edited_as_points_is_no_longer_native_and_saves_its_points() {
    let mut f = with_native(slot_like());
    f.data.loops[0].pts[0] += 1000;
    let l = &f.data.loops[0];
    assert!(l.native().is_none(), "a stale contour is never current");
    assert!(!format_version(&f.data).eq(&3));
    let j = json_of(&f);
    assert_eq!(j["v"], json!(2));
    let shape = &j["data"]["loops"][0];
    assert!(shape.get("cv").is_none());
    assert_eq!(shape["pts"][0], json!(l.pts[0]));
    let back = load_project(&j.to_string()).expect("loads");
    assert_eq!(back.data.loops[0].pts, l.pts);
    assert!(!back.data.loops[0].is_native());
}

#[test]
fn a_point_edit_converts_a_native_shape_to_a_polyline() {
    let mut f = with_native(slot_like());
    let before = f.data.loops[0].pts.clone();
    shapes::make_polygon(&mut f.data.loops[0]);
    assert!(f.data.loops[0].cv.is_none());
    assert_eq!(f.data.loops[0].pts, before, "the points stay");
}

#[test]
fn setting_native_geometry_clears_the_drawn_shape_hints_and_follows_its_closure() {
    let mut l = shapes::new_circle([0.0, 0.0], 10.0, None);
    assert!(l.cr.is_some() && l.el.is_some());
    let open = Contour::new([0.0, 0.0])
        .line([10.0, 0.0])
        .arc([20.0, 0.0], 0.5);
    l.set_native(open, None).expect("valid");
    assert!(l.cr.is_none() && l.el.is_none() && l.rc.is_none() && l.pt.is_none());
    assert!(!l.closed());
    assert!(l.is_native());
}

/// A closed shape going `turns` times round a full circle of radius `r` mm: about 10,000 derived points a turn at 100 m.
fn coil(r: f64, turns: usize) -> Value {
    let mut g = Vec::new();
    for _ in 0..turns {
        g.push(json!(["A", 2.0 * r, 0.0, 1.0]));
        g.push(json!(["A", 0.0, 0.0, 1.0]));
    }
    json!({"c": 1, "op": 0, "cv": {"s": [0.0, 0.0], "g": g}})
}

#[test]
fn a_shape_needing_too_many_points_is_refused() {
    let err = load_project(&file_with_shape(3, coil(100_000.0, 30))).expect_err("refused");
    assert!(
        err.contains(&NativeError::TooManyPoints.to_string()),
        "{err}"
    );
    // just under the cap it loads
    let f = load_project(&file_with_shape(3, coil(100_000.0, 20))).expect("loads");
    assert!(f.data.loops[0].pts.len() / 2 <= MAX_SHAPE_POINTS);
}

#[test]
fn a_file_whose_curves_together_need_too_many_points_is_refused() {
    // each shape is under the per-shape cap (24 turns: about 240,000 points); 22 of them are over the file's budget
    let one = coil(100_000.0, 24);
    let mut j = json_of(&with_native(slot_like()));
    j["data"]["loops"] = Value::Array((0..22).map(|_| one.clone()).collect());
    let err = load_project(&j.to_string()).expect_err("refused");
    assert!(
        err.contains(&NativeError::TooManyPoints.to_string()),
        "{err}"
    );
    // a smaller file of the same shapes loads, and a load leaves no budget behind on the thread
    j["data"]["loops"] = Value::Array((0..2).map(|_| one.clone()).collect());
    load_project(&j.to_string()).expect("loads");
    assert_eq!(BUDGET.with(Cell::get), None);
}

#[test]
fn point_budgets_nest_and_are_spent_together() {
    let shape = || {
        let mut l = LoopData::default();
        l.set_native(slot_like(), None)
    };
    // what one shape costs, as lowering counts it (a closed contour's closing point too)
    let cost = with_point_budget(usize::MAX, || {
        shape().expect("unbounded");
        usize::MAX - BUDGET.with(Cell::get).expect("in scope")
    });
    assert!(cost > 3);
    let (inner, outer_left) = with_point_budget(3 * cost, || {
        let inner = with_point_budget(10 * cost, || (shape(), shape(), shape(), shape()));
        (inner, BUDGET.with(Cell::get))
    });
    assert!(inner.0.is_ok() && inner.1.is_ok() && inner.2.is_ok());
    assert_eq!(
        inner.3,
        Err(NativeError::TooManyPoints),
        "the outer budget bounds the inner one"
    );
    assert_eq!(
        outer_left,
        Some(0),
        "what the inner scope spent is spent for the outer"
    );
    assert_eq!(BUDGET.with(Cell::get), None);
}

#[test]
fn a_cached_shape_is_refused_at_the_same_budget_as_a_fresh_one() {
    // a contour no other test lowers, so the first derivation on this thread misses the cache
    let c = Contour::new([0.0, 0.0])
        .arc([31.7, 0.0], 1.0)
        .arc([0.0, 0.0], 1.0)
        .close()
        .expect("closes");
    let cost = with_point_budget(usize::MAX, || {
        derive_pts(&c).expect("derives");
        usize::MAX - BUDGET.with(Cell::get).expect("in scope")
    });
    // now cached: the same limits hold
    assert_eq!(
        with_point_budget(cost - 1, || derive_pts(&c)),
        Err(NativeError::TooManyPoints)
    );
    assert!(with_point_budget(cost, || derive_pts(&c)).is_ok());
    // and lowering afresh agrees: the limit `LowerLimits` is given is the same one
    let fresh = c.lower(
        DERIVE_TOL_MM,
        LowerLimits {
            max_points: cost - 1,
        },
        &|| false,
    );
    assert!(fresh.is_err());
    assert!(c
        .lower(DERIVE_TOL_MM, LowerLimits { max_points: cost }, &|| false)
        .is_ok());
}

#[test]
fn arbitrary_decimals_read_back_exactly() {
    // numbers as an importer or a transform leaves them, not round ones
    let c = Contour::new([0.1, 1.0 / 3.0])
        .line([40.123_456_789_012_34, 0.000_000_1])
        .arc([40.7, 20.000_000_000_000_004], 0.414_213_562_373_095_1)
        .cubic(
            [25.3e-3, 30.0 / 7.0],
            [10.0 * std::f64::consts::PI, 9.99],
            [0.1, 1.0 / 3.0],
        )
        .close()
        .expect("closes");
    let f = with_native(c.clone());
    let text = save_project(&f).expect("saves");
    // numbers serde_json reads one step off without `float_roundtrip` (two from the gallery projects)
    for v in [
        10.799_999_999_999_999_f64,
        14.788_815_711_637_813,
        911.285_847_333_333_3,
    ] {
        let back: f64 =
            serde_json::from_str(&serde_json::to_string(&v).expect("writes")).expect("reads");
        assert_eq!(back.to_bits(), v.to_bits(), "{v}");
    }
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..5000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let v = (seed >> 11) as f64 / (1u64 << 53) as f64 * 2000.0 - 1000.0;
        let back: f64 =
            serde_json::from_str(&serde_json::to_string(&v).expect("writes")).expect("reads");
        assert_eq!(back.to_bits(), v.to_bits(), "{v}");
    }
    let back = load_project(&text).expect("loads");
    let l = &back.data.loops[0];
    assert_eq!(
        l.native().expect("native").contour(),
        &c,
        "every f64 the same"
    );
    assert_eq!(l.pts, f.data.loops[0].pts);
    assert_eq!(save_project(&back).expect("saves"), text);
}

#[test]
fn a_shape_the_reader_would_refuse_is_written_as_its_points() {
    // a drawn-shape hint or a closure that disagrees with the contour, set after the fact, makes it no longer native
    let mut hinted = with_native(slot_like());
    hinted.data.loops[0].cr = Some(5.0);
    let mut reopened = with_native(slot_like());
    reopened.data.loops[0].c = 0;
    for f in [hinted, reopened] {
        assert!(!f.data.loops[0].is_native());
        let j = json_of(&f);
        assert_eq!(j["v"], json!(2));
        assert!(j["data"]["loops"][0].get("cv").is_none());
        let back = load_project(&j.to_string()).expect("loads");
        assert_eq!(back.data.loops[0].pts, f.data.loops[0].pts);
    }
}

#[test]
fn a_panic_inside_a_budget_scope_leaves_no_budget_behind() {
    let r = std::panic::catch_unwind(|| with_point_budget(10, || panic!("inside")));
    assert!(r.is_err());
    assert_eq!(BUDGET.with(Cell::get), None);
    let outer = with_point_budget(100, || {
        let _ = std::panic::catch_unwind(|| with_point_budget(10, || panic!("nested")));
        BUDGET.with(Cell::get)
    });
    assert_eq!(
        outer,
        Some(100),
        "the outer scope is restored, with nothing spent"
    );
}
