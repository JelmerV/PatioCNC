use super::*;
use crate::curve::primitive::PrimitiveValue;
use crate::curve::Seg;
use crate::shapes::{blank_project, Drawing};
use crate::{load_project, save_project};
use serde_json::{json, Value};

fn drawings() -> Vec<LoopData> {
    let (a, b) = ([10.1, 20.3], [57.7, 41.9]);
    let star = |ratio| Drawing::Polygon {
        centre: a,
        radius: 13.0,
        angle: 1.234,
        corners: 5,
        ratio,
    };
    [
        Drawing::Rect { a, b, radius: 0.0 },
        Drawing::Rect { a, b, radius: 3.3 },
        Drawing::Ellipse { a, b },
        Drawing::Circle {
            centre: a,
            radius: 7.0,
        },
        star(None),
        star(Some(0.37)),
    ]
    .iter()
    .map(|d| {
        let mut l = d.shape().expect("draws");
        crate::shapes::rotate_about(&mut l, 5.0, 5.0, 33.3);
        crate::shapes::mirror_x(&mut l, 80.0);
        l
    })
    .collect()
}

fn read(v: Value) -> Result<LoopData, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[test]
fn a_primitive_is_saved_with_its_record_and_read_back_the_same() {
    let mut f = blank_project();
    f.data.loops = drawings();
    crate::ids::normalize(&mut f.data);
    let text = save_project(&f).expect("saves");
    let back = load_project(&text).expect("opens");
    assert_eq!(back.data.loops, f.data.loops);
    assert!(back.data.loops.iter().all(|l| l.primitive().is_some()));
    assert_eq!(save_project(&back).expect("saves"), text);

    // a plain path and a legacy shape write no record
    f.data.loops.iter_mut().for_each(|l| {
        assert!(l.drop_primitive());
        assert!(!l.drop_primitive());
    });
    assert!(!save_project(&f).expect("saves").contains("\"pr\""));
}

#[test]
fn a_record_its_outline_is_not_built_from_is_refused() {
    for l in drawings() {
        let v = serde_json::to_value(&l).expect("writes");
        assert_eq!(read(v.clone()), Ok(l.clone()));
        let with = |f: &dyn Fn(&mut Value)| {
            let mut v = v.clone();
            f(&mut v);
            read(v)
        };
        let of = |key: &'static str, x: Value| with(&move |v| v["pr"][key] = x.clone());
        // another size, place or turn; the outline of another file
        for (k, x) in [
            ("w", json!(99.0)),
            ("at", json!([0.0, 0.0])),
            ("d", json!(!l.primitive().unwrap().place().reversed)),
        ] {
            let e = of(k, x).expect_err(k);
            assert!(e.contains("do not match its outline"), "{k}: {e}");
        }
        // values no primitive can have, for whichever form
        for (k, x) in [
            ("w", json!(-1.0)),
            ("w", json!(0.0)),
            ("h", json!(1e300)),
            ("h", json!("9")),
            ("at", json!([1e9, 0.0])),
            ("a", json!(360.0)),
            ("a", json!(-1e-9)),
            ("k", json!("blob")),
            ("r", json!(-2.0)),
            ("r", json!(1e6)),
            ("n", json!(2)),
            ("n", json!(4_000_000_000u32)),
            ("q", json!(1.5)),
            ("what", json!(1)),
        ] {
            assert!(of(k, x.clone()).is_err(), "{k}: {x}");
        }
        // nudged a little further than two computers differ, and a type a record does not have
        let e = with(&|v| {
            let y = v["cv"]["s"][1].as_f64().unwrap();
            v["cv"]["s"][1] = json!(y + 5e-6);
            let last = v["cv"]["g"].as_array().unwrap().len() - 1;
            let n = v["cv"]["g"][last].as_array().unwrap().len();
            let at = if v["cv"]["g"][last][0] == "A" {
                2
            } else {
                n - 1
            };
            v["cv"]["g"][last][at] = json!(y + 5e-6);
        });
        assert!(e.expect_err("nudged").contains("do not match its outline"));
        let nodes = l.native().unwrap().contour().segs.len();
        assert!(with(&|v| v["cv"]["n"] = json!("c".repeat(nodes))).is_err());
        assert!(with(&|v| v["ce"] = json!(0.4)).is_err());
        assert!(with(&|v| {
            let v = v.as_object_mut().unwrap();
            v.remove("cv");
            v.remove("ce");
            v.insert("pts".into(), json!([0, 0, 9, 9, 0, 9]));
        })
        .is_err());
    }
}

#[test]
fn every_edit_of_the_outline_itself_drops_the_record_and_its_values_rebuild_it() {
    for l in drawings() {
        let c = l.native().unwrap().contour().clone();
        let ce = l.native().unwrap().error_bound();
        let mut same = l.clone();
        same.set_native(c.clone(), ce).expect("sets");
        assert!(same.primitive().is_none() && same.pts == l.pts);
        assert_ne!(same, l, "a change to save and to undo");
        let mut geometry = l.clone();
        geometry.keep_geometry_only();
        assert_eq!(geometry, same);

        // points another part of the program changed are no primitive any more
        let mut moved = l.clone();
        moved.pts.moving()[0] += 1;
        assert!(moved.primitive().is_none());

        let p = l.primitive().unwrap().with(PrimitiveValue::Width(31.0));
        let mut wide = l.clone();
        wide.set_primitive(p.unwrap()).expect("sets");
        let had = |l: &LoopData| {
            (l.native().unwrap().contour().segs.iter()).any(|s| matches!(s, Seg::Arc { .. }))
        };
        assert_eq!(
            had(&wide),
            had(&l) && !matches!(l.primitive().unwrap().form(), Form::Ellipse)
        );
        assert!((wide.primitive().unwrap().extent()[0] - 31.0).abs() < 1e-9);
    }
}
