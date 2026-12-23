//! The saved record's format (tagged, versioned, skipped when absent), lenient reading, and when it is dropped.
use super::*;
use crate::model::ProjectData;

fn plate(id: u64, grp: i64) -> LoopData {
    let mut l = crate::shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
    l.id = ObjectId::from_wire(id);
    l.grp = Some(grp);
    l
}

fn group(id: i64, generated: Option<Generated>) -> ShapeGroup {
    ShapeGroup {
        id,
        name: "Box".into(),
        locked: false,
        text: None,
        linked: None,
        generated,
    }
}

fn boxed(ids: &[u64], cut: Option<u64>) -> Generated {
    let mut settings = SavedSettings::new();
    settings.insert("width".into(), SavedValue::Number(120.0));
    settings.insert("lid".into(), SavedValue::Bool(true));
    settings.insert("cutter".into(), SavedValue::None);
    Generated::Box(BoxRecord {
        v: V1,
        settings,
        plates: ids
            .iter()
            .enumerate()
            .map(|(k, id)| PlateRef {
                panel: k,
                outline: ObjectId::from_wire(*id),
                holes: Vec::new(),
            })
            .collect(),
        cut: cut.and_then(|c| OperationId::from_wire(c as i64)),
        follow: true,
        t: 0.0,
        dia: None,
    })
}

#[test]
fn a_record_is_tagged_and_versioned_and_absent_ones_are_not_written() {
    let g = group(3, Some(boxed(&[7, 8], Some(2))));
    let json = serde_json::to_value(&g).unwrap();
    assert_eq!(json["generated"]["kind"], "box");
    assert_eq!(json["generated"]["v"], 1);
    assert_eq!(json["generated"]["plates"][1]["outline"], 8);
    assert_eq!(
        json["generated"]["settings"]["cutter"],
        serde_json::Value::Null
    );
    let back: ShapeGroup = serde_json::from_value(json).unwrap();
    assert_eq!(back, g);
    let plain = serde_json::to_value(group(3, None)).unwrap();
    assert!(plain.get("generated").is_none(), "{plain}");
    let relief = Generated::ReliefShapes(ReliefRecord {
        v: V1,
        sources: vec![ReliefSource {
            shape: ObjectId::from_wire(4),
            height: 3.0,
            profile: ReliefProfile::Rounded,
            edge: 1.5,
        }],
        margin: 2.0,
        inputs: 99,
    });
    let json = serde_json::to_value(group(5, Some(relief.clone()))).unwrap();
    assert_eq!(json["generated"]["kind"], "relief_shapes");
    assert_eq!(json["generated"]["sources"][0]["profile"], "rounded");
    let back: ShapeGroup = serde_json::from_value(json).unwrap();
    assert_eq!(back.generated, Some(relief));
}

#[test]
fn a_record_of_a_later_version_or_kind_is_dropped_and_the_file_still_loads() {
    let mut json = serde_json::to_value(group(3, Some(boxed(&[7], None)))).unwrap();
    json["generated"]["v"] = 2.into();
    let g: ShapeGroup = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(g.generated, None);
    json["generated"] = serde_json::json!({"kind": "gear", "v": 1, "teeth": 12});
    let g: ShapeGroup = serde_json::from_value(json).unwrap();
    assert_eq!((g.id, g.generated), (3, None));
}

#[test]
fn a_record_that_does_not_read_is_dropped_and_a_key_this_version_does_not_know_is_not_written_back()
{
    // a known kind and version with a field missing or of another type: detached, and the file still loads
    let mut json = serde_json::to_value(group(3, Some(boxed(&[7], None)))).unwrap();
    for broken in [
        serde_json::json!({"kind": "box", "v": 1}),
        serde_json::json!({"kind": "box", "v": 1, "settings": {}, "plates": [{"panel": -1, "outline": 7}], "t": 6.0}),
    ] {
        json["generated"] = broken;
        let g: ShapeGroup = serde_json::from_value(json.clone()).unwrap();
        assert_eq!((g.id, &g.generated), (3, &None));
        assert!(serde_json::to_value(&g).unwrap().get("generated").is_none());
    }
    // why a new field raises the version: under the same one it is read past and gone after a save
    let mut json = serde_json::to_value(group(3, Some(boxed(&[7], None)))).unwrap();
    json["generated"]["lining"] = 2.into();
    let g: ShapeGroup = serde_json::from_value(json).unwrap();
    assert_eq!(g.generated, Some(boxed(&[7], None)));
    let saved = serde_json::to_value(&g).unwrap();
    assert!(saved["generated"].get("lining").is_none());
}

fn project(groups: Vec<ShapeGroup>, loops: Vec<LoopData>) -> ProjectData {
    let mut d = crate::shapes::blank_project().data;
    d.loops = loops;
    d.groups = groups;
    d
}

#[test]
fn a_record_holds_only_while_its_shapes_are_the_groups_own() {
    let ok = project(
        vec![group(3, Some(boxed(&[7, 8], None)))],
        vec![plate(7, 3), plate(8, 3)],
    );
    let mut d = ok.clone();
    assert!(!repair(&mut d));
    assert_eq!(d, ok);
    // a plate gone, a plate more in the group, a plate in another group, a plate named twice: detached
    for loops in [
        vec![plate(7, 3)],
        vec![plate(7, 3), plate(8, 3), plate(9, 3)],
        vec![plate(7, 3), plate(8, 4)],
    ] {
        let mut d = project(vec![group(3, Some(boxed(&[7, 8], None)))], loops);
        assert!(repair(&mut d));
        assert_eq!(d.groups[0].generated, None);
    }
    let mut d = project(
        vec![group(3, Some(boxed(&[7, 7], None)))],
        vec![plate(7, 3)],
    );
    assert!(repair(&mut d));
    assert_eq!(d.groups[0].generated, None);
}

#[test]
fn a_cut_that_is_gone_and_a_text_source_that_is_gone_are_forgotten() {
    let mut d = project(
        vec![group(3, Some(boxed(&[7], Some(5))))],
        vec![plate(7, 3)],
    );
    assert!(repair(&mut d));
    let Some(Generated::Box(b)) = &d.groups[0].generated else {
        panic!("kept")
    };
    assert_eq!(b.cut, None, "operation 5 is not in the project");
    let spec: crate::model::TextSpec = serde_json::from_value(serde_json::json!({
        "content": "Hi", "font": "Hack", "size": 5.0, "spacing": 0.0, "align": "Left",
        "flow": "Shape", "path_src": 42
    }))
    .unwrap();
    assert_eq!(spec.path_src, Some(ObjectId::from_wire(42)));
    let mut g = group(9, None);
    g.text = Some(spec);
    let mut d = project(vec![g.clone()], vec![plate(42, 1)]);
    assert!(!repair(&mut d), "its source is there");
    let mut d = project(vec![g], vec![plate(41, 1)]);
    assert!(repair(&mut d));
    assert_eq!(d.groups[0].text.as_ref().and_then(|t| t.path_src), None);
}

#[test]
fn a_record_in_a_part_holds_against_the_parts_shapes() {
    let mut d = crate::shapes::blank_project().data;
    d.parts.push(crate::model::PartDef {
        id: ObjectId::from_wire(50),
        name: "Box".into(),
        loops: vec![plate(7, 3)],
        groups: vec![group(3, Some(boxed(&[7], None)))],
        tabs: Vec::new(),
        children: vec![],
    });
    assert!(!repair(&mut d));
    d.parts[0].loops.clear();
    assert!(repair(&mut d));
    assert_eq!(d.parts[0].groups[0].generated, None);
}

fn fitted(ids: &[u64]) -> Generated {
    Generated::FitJoints(FitRecord {
        v: FIT_VERSION,
        design: ids
            .iter()
            .map(|id| DrawnShape {
                id: ObjectId::from_wire(*id),
                pts: vec![0, 0, 10_000, 0, 10_000, 10_000, 0, 10_000],
                rc: Some(0.0),
                cr: None,
                el: None,
            })
            .collect(),
        design_mm: Some(3.0),
        groups: vec![
            FitGroup::default(),
            FitGroup {
                target_mm: Some(4.0),
                fit: FitChoice::Custom(0.15),
                width: FitWidth::Left,
                depth: FitDepth::KeepInside,
                depth_offset_mm: 0.5,
            },
        ],
        overrides: vec![FitOverride {
            key: u64::MAX,
            off: true,
            ..FitOverride::default()
        }],
        t: 6.0,
        fp: 0xdead_beef_dead_beef,
        last: ids
            .iter()
            .map(|id| FittedShape {
                id: ObjectId::from_wire(*id),
                pts: vec![0, 0, 10_100, 0, 10_100, 10_000, 0, 10_000],
            })
            .collect(),
    })
}

#[test]
fn a_fitted_set_is_tagged_versioned_and_writes_only_what_it_has() {
    let g = group(3, Some(fitted(&[7, 8])));
    let json = serde_json::to_value(&g).unwrap();
    let r = &json["generated"];
    assert_eq!((&r["kind"], &r["v"]), (&"fit_joints".into(), &2.into()));
    assert_eq!(r["last"][1]["id"], 8);
    assert_eq!(r["last"][0]["pts"][2], 10_100);
    assert_eq!(r["design"][1]["id"], 8);
    assert_eq!(r["design"][0]["rc"], 0.0);
    assert!(r["design"][0].get("cr").is_none());
    assert_eq!(
        r["groups"][0],
        serde_json::json!({"fit": "snug", "width": "centre", "depth": "keep_outside"}),
        "a group that follows the stock names no target"
    );
    assert_eq!(r["groups"][1]["fit"], serde_json::json!({"custom": 0.15}));
    // 64-bit keys and fingerprints are written as hex digits: a JSON number that large does not survive every reader
    assert_eq!(
        r["overrides"][0],
        serde_json::json!({"key": "ffffffffffffffff", "off": true})
    );
    assert_eq!(r["fp"], "deadbeefdeadbeef");
    // the numbers version 1 wrote read to the same values
    let mut old = json.clone();
    old["generated"]["overrides"][0]["key"] = u64::MAX.into();
    old["generated"]["fp"] = 0xdead_beef_dead_beef_u64.into();
    assert_eq!(serde_json::from_value::<ShapeGroup>(old).unwrap(), g);
    for bad in ["", "xyz", "10000000000000000", "+1f"] {
        let mut j = json.clone();
        j["generated"]["fp"] = bad.into();
        let g: ShapeGroup = serde_json::from_value(j).unwrap();
        assert_eq!(g.generated, None, "{bad:?} is not a fingerprint");
    }
    let back: ShapeGroup = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
    assert_eq!(back, g, "keys and fingerprints come back exactly");
    // empty settings are not written
    let Generated::FitJoints(mut bare) = fitted(&[7]) else {
        panic!("a fitted set")
    };
    (bare.design_mm, bare.groups, bare.overrides) = (None, Vec::new(), Vec::new());
    bare.last.clear();
    let json = serde_json::to_value(Generated::FitJoints(bare)).unwrap();
    for k in ["design_mm", "groups", "overrides", "last"] {
        assert!(json.get(k).is_none(), "{k}: {json}");
    }
    // a version 1 record (as written before `last`) is read, without last shapes
    let v1 = serde_json::json!({"id": 3, "name": "Box", "generated": {
        "kind": "fit_joints", "v": 1, "t": 6.0, "fp": 12345,
        "design": [{"id": 7, "pts": [0, 0, 10000, 0, 10000, 10000]}],
        "overrides": [{"key": 9, "off": true}],
    }});
    let old: ShapeGroup = serde_json::from_value(v1).unwrap();
    let Some(Generated::FitJoints(r)) = &old.generated else {
        panic!("{old:?}")
    };
    assert_eq!((r.v, r.fp, r.overrides[0].key), (1, 12345, 9));
    assert!(r.last.is_empty());
    // a later version is dropped
    let mut json = serde_json::to_value(&g).unwrap();
    json["generated"]["v"] = 3.into();
    let g: ShapeGroup = serde_json::from_value(json).unwrap();
    assert_eq!(g.generated, None);
}

#[test]
fn a_fitted_set_holds_while_its_shapes_are_the_groups_own_and_follows_its_ids() {
    let ok = project(
        vec![group(3, Some(fitted(&[7, 8])))],
        vec![plate(7, 3), plate(8, 3)],
    );
    let mut d = ok.clone();
    assert!(!repair(&mut d));
    assert_eq!(d, ok);
    let mut n = ok.clone();
    crate::ids::normalize(&mut n);
    assert_eq!(
        (n.loops, n.groups),
        (ok.loops, ok.groups),
        "normalized ids keep the record"
    );
    for loops in [
        vec![plate(7, 3)],
        vec![plate(7, 3), plate(8, 3), plate(9, 3)],
        vec![plate(7, 3), plate(8, 4)],
    ] {
        let mut d = project(vec![group(3, Some(fitted(&[7, 8])))], loops);
        assert!(repair(&mut d));
        assert_eq!(d.groups[0].generated, None);
    }
    let mut r = fitted(&[7, 8]);
    r.remap(|id| ObjectId::from_wire(id.get() + 100));
    assert_eq!(
        r.shapes(),
        [ObjectId::from_wire(107), ObjectId::from_wire(108)]
    );
    let Generated::FitJoints(r) = r else {
        panic!("a fitted set")
    };
    assert_eq!(
        r.last.iter().map(|s| s.id.get()).collect::<Vec<_>>(),
        [107, 108],
        "the last shapes follow the ids too"
    );
}

#[test]
fn a_reference_to_an_id_two_shapes_share_is_dropped_on_load_not_kept_on_the_first() {
    let relief = |shape: u64| {
        Generated::ReliefShapes(ReliefRecord {
            v: V1,
            sources: vec![ReliefSource {
                shape: ObjectId::from_wire(shape),
                height: 3.0,
                profile: ReliefProfile::Flat,
                edge: 0.0,
            }],
            margin: 0.0,
            inputs: 1,
        })
    };
    let text = |src: u64| {
        let mut g = group(9, None);
        g.text = Some(
            serde_json::from_value(serde_json::json!({
                "content": "Hi", "font": "Hack", "size": 5.0, "spacing": 0.0, "align": "Left",
                "flow": "Shape", "path_src": src
            }))
            .unwrap(),
        );
        g
    };
    let file = |groups: Vec<ShapeGroup>, loops: Vec<LoopData>| {
        let mut f = crate::shapes::blank_project();
        (f.data.groups, f.data.loops) = (groups, loops);
        serde_json::to_string(&f).unwrap()
    };
    let groups = || {
        vec![
            text(5),
            group(10, Some(relief(5))),
            group(3, Some(boxed(&[5], None))),
            group(11, Some(relief(6))),
        ]
    };
    // each reference names one shape: all of it is kept
    let json = file(groups(), vec![plate(5, 3), plate(6, 1)]);
    let d = crate::load_project(&json).unwrap().data;
    assert_eq!(d.groups, groups());
    // two shapes of id 5: the second is renumbered, and nothing that named 5 is left on the first
    let json = file(groups(), vec![plate(5, 3), plate(5, 3), plate(6, 1)]);
    assert_eq!(json.matches("\"id\":5,").count(), 2, "{json}");
    let d = crate::load_project(&json).unwrap().data;
    let ids: Vec<u64> = d.loops.iter().map(|l| l.id.get()).collect();
    assert_eq!((ids[0], ids[2]), (5, 6));
    assert!(ids[1] != 5 && ids[1] != 6, "{ids:?}");
    let by_id = |id: i64| d.groups.iter().find(|g| g.id == id);
    assert_eq!(by_id(9).and_then(|g| g.text.as_ref()?.path_src), None);
    assert!(by_id(10).is_none(), "the recipe that named 5 went");
    // the box's record named 5: without it the group holds nothing but a mark, and goes as an old import group does
    assert!(by_id(3).is_none());
    assert!(d.loops.iter().all(|l| l.grp != Some(3)));
    assert_eq!(by_id(11), Some(&group(11, Some(relief(6)))), "untouched");
    // in a Part the same, by the Part's own shapes
    let mut d = crate::shapes::blank_project().data;
    d.parts.push(crate::model::PartDef {
        id: ObjectId::from_wire(50),
        name: "Box".into(),
        loops: vec![plate(7, 3), plate(7, 3)],
        groups: vec![group(3, Some(boxed(&[7], None))), text(7)],
        tabs: Vec::new(),
        children: vec![],
    });
    crate::ids::normalize(&mut d);
    assert_eq!(d.parts[0].groups[0].generated, None);
    assert_eq!(d.parts[0].groups[1].text.as_ref().unwrap().path_src, None);
}

#[test]
fn a_relief_fingerprint_is_written_as_hex_and_both_forms_read() {
    let record = |inputs: u64| {
        Generated::ReliefShapes(ReliefRecord {
            v: V1,
            sources: Vec::new(),
            margin: 0.0,
            inputs,
        })
    };
    // above 2^53: a reader of doubles would not give this number back
    let big = 0xfedc_ba98_7654_3211_u64;
    let json = serde_json::to_value(record(big)).unwrap();
    assert_eq!(json["inputs"], "fedcba9876543211");
    assert_eq!(
        serde_json::to_value(record(10)).unwrap()["inputs"],
        "000000000000000a"
    );
    let back: Generated = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(back, record(big));
    // the number an earlier build wrote
    let mut old = json.clone();
    old["inputs"] = serde_json::json!(big);
    let back: Generated = serde_json::from_value(old).unwrap();
    assert_eq!(back, record(big));
    // a record without it, and one that is not a fingerprint
    let mut none = json.clone();
    none.as_object_mut().unwrap().remove("inputs");
    assert_eq!(
        serde_json::from_value::<Generated>(none).unwrap(),
        record(0)
    );
    for bad in [
        "",
        "12",
        "fedcba987654321g",
        "+edcba9876543211",
        "0fedcba9876543211",
    ] {
        let mut j = json.clone();
        j["inputs"] = bad.into();
        assert!(serde_json::from_value::<Generated>(j).is_err(), "{bad}");
    }
    // a project without a recipe is written as before
    let plain = serde_json::to_string(&group(3, Some(boxed(&[7], None)))).unwrap();
    assert!(!plain.contains("inputs"), "{plain}");
    let f = crate::shapes::blank_project();
    let saved = crate::save_project(&f).unwrap();
    assert!(!saved.contains("inputs") && !saved.contains("generated"));
    assert_eq!(
        crate::save_project(&crate::load_project(&saved).unwrap()).unwrap(),
        saved
    );
}

mod detach;
