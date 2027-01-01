//! Characterization of the project file boundary (`load_project` / `save_project`), pinned before the persistence-boundary and
//! typed-id refactors: every checked-in project round-trips to the same data, a second save is byte-identical to the first,
//! unknown keys are dropped, the wire forms of a shape's operation ids, and the fix-ups `load_project` runs today.
//!
//! These tests assert what the code does now; a test that pins a surprising behaviour says so in a
//! `// characterization: current behaviour, see ...` comment.
//!
//! The gaps the [model plan](../docs/plans/model.md#r24-persistence) lists as G1-G13 are pinned here (G2, G3) and in the
//! submodules: `old_air_cut` (G1), `gaps` (G4, G5, G8, G11-G13). `report` pins the load report of slice 8.1, `compat` the text
//! probe of slice 8.2. G6, G7, G9 and G10 need the app: `gui/src/app/tests/persistence.rs`.
mod compat;
mod damaged;
mod format;
mod gaps;
mod normalize;
mod old_air_cut;
mod places;
mod report;
mod save;

use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::OperationId;
use patiocnc_core::ids::EXPANDED_ID;
use patiocnc_core::model::{Operation, ProjectFile, TabPt};
use patiocnc_core::{expand, legacy, load_project, sample, save_project, shapes};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every project file checked into the repository: `tests/data/*.json` that are PatioCNC projects (the snapshots and the card
/// table are not), the pre-0.8.0 fixtures in `tests/fixtures/old-project/`, the PutiaCNC-format files in
/// `tests/fixtures/putiacnc/` (their old tag is read through `legacy::current_tag`) and `examples/projects/*.project.json`.
fn project_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in [
        "tests/data",
        "tests/fixtures/old-project",
        "tests/fixtures/putiacnc",
        "examples/projects",
    ] {
        let mut v: Vec<PathBuf> = std::fs::read_dir(root().join(dir))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json" || x == "putia"))
            .filter(|p| {
                let text = std::fs::read_to_string(p).unwrap();
                serde_json::from_str::<Value>(&text).is_ok_and(|v| {
                    v["app"]
                        .as_str()
                        .is_some_and(|app| legacy::current_tag(app) == "patio-cnc")
                })
            })
            .collect();
        v.sort();
        out.extend(v);
    }
    out
}

/// Makes a saved project say that PutiaCNC wrote it: only those files are read with the `compat` rules.
fn from_putia(v: &mut Value) {
    (v["app"], v["v"]) = (json!("putia-cnc"), json!(2));
}

fn value(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

/// The JSON paths where `a` and `b` differ (at most 1000).
fn diff_paths(a: &Value, b: &Value, at: String, out: &mut Vec<String>) {
    if out.len() >= 1000 || a == b {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                diff_paths(
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    format!("{at}.{k}"),
                    out,
                );
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diff_paths(p, q, format!("{at}[{i}]"), out);
            }
        }
        _ => out.push(format!("{at}: {a} != {b}")),
    }
}

/// Whether a `diff_paths` line is two numbers that agree to 1e-12 (relative).
fn float_drift(line: &str) -> bool {
    let Some((_, vals)) = line.rsplit_once(": ") else {
        return false;
    };
    let Some((a, b)) = vals.split_once(" != ") else {
        return false;
    };
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.0),
        _ => false,
    }
}

fn diff(a: &ProjectFile, b: &ProjectFile) -> Vec<String> {
    let mut out = Vec::new();
    diff_paths(
        &serde_json::to_value(a).unwrap(),
        &serde_json::to_value(b).unwrap(),
        String::new(),
        &mut out,
    );
    out
}

/// load -> save -> load gives the same data, and save -> load -> save gives the same bytes.
fn assert_round_trip(f1: &ProjectFile, ctx: &str) {
    let s1 = save_project(f1).unwrap();
    let f2 =
        load_project(&s1).unwrap_or_else(|e| panic!("{ctx}: the saved file does not load: {e}"));
    assert!(
        f1 == &f2,
        "{ctx}: load -> save -> load changed the project: {:?}",
        diff(f1, &f2)
    );
    let s2 = save_project(&f2).unwrap();
    assert_eq!(
        value(&s1),
        value(&s2),
        "{ctx}: the re-serialized form differs"
    );
    assert_eq!(
        s1, s2,
        "{ctx}: a second save is not byte-identical to the first"
    );
}

#[test]
fn every_checked_in_project_round_trips_and_saves_idempotently() {
    let files = project_files();
    assert!(
        files.len() >= 20,
        "expected the fixture projects, found {}",
        files.len()
    );
    for p in &files {
        let text = std::fs::read_to_string(p).unwrap();
        let f1 = load_project(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_round_trip(&f1, &p.display().to_string());
    }
}

#[test]
fn every_sample_project_round_trips_and_saves_idempotently() {
    for inches in [false, true] {
        for kind in [
            sample::Kind::NamePlate,
            sample::Kind::Box,
            sample::Kind::Relief,
            sample::Kind::ShapedRelief,
            sample::Kind::Oval,
            sample::Kind::FlutedColumn,
        ] {
            let mut f = shapes::blank_project();
            sample::fill_kind(&mut f.data, inches, kind).unwrap();
            // a sample is made in memory: the first load is the one that normalizes it as a file
            let f1 = load_project(&save_project(&f).unwrap()).unwrap();
            // characterization: current behaviour, see serde_json without its `float_roundtrip` feature (Cargo.toml): parsing
            // the shortest decimal of a computed float can land one ulp away (a sample's 10.799999999999999 reads back as
            // 10.8), so the first save of an in-memory project is not exactly lossless. Only float drift is allowed here; the
            // loaded project is then a fixed point (`assert_round_trip`).
            let drift = diff(&f1, &f);
            assert!(
                drift.iter().all(|d| float_drift(d)),
                "sample {kind:?} (inches {inches}): the first load changes more than float digits: {drift:?}"
            );
            assert_round_trip(&f1, &format!("sample {kind:?} (inches {inches})"));
        }
    }
}

#[test]
fn the_blank_project_round_trips() {
    let f = shapes::blank_project();
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    assert_eq!(back, f);
    assert_round_trip(&back, "blank project");
}

#[test]
fn unknown_keys_load_and_are_dropped_on_save() {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    // files of older versions carry `exported`, which is not a field of `ProjectFile`
    v["exported"] = json!("2026-07-01T00:00:00Z");
    v["future_top"] = json!(1);
    v["data"]["future_data"] = json!({"x": 1});
    v["data"]["ops"][0]["future_op"] = json!(true);
    v["data"]["ops"][0]["p"]["futureParam"] = json!(3.5);
    v["data"]["loops"][0]["future_shape"] = json!("x");
    v["data"]["stock"]["future_stock"] = json!(0);
    let f = load_project(&v.to_string()).unwrap();
    let out = value(&save_project(&f).unwrap());
    // characterization: current behaviour, see `load_project` ("Keys this version does not know are ignored"): an unknown
    // key does not survive a save, so a file written by a newer version loses its new settings when saved here.
    assert!(out.get("exported").is_none() && out.get("future_top").is_none());
    assert!(out["data"].get("future_data").is_none());
    assert!(out["data"]["ops"][0].get("future_op").is_none());
    assert!(out["data"]["ops"][0]["p"].get("futureParam").is_none());
    assert!(out["data"]["loops"][0].get("future_shape").is_none());
    assert!(out["data"]["stock"].get("future_stock").is_none());
    // and nothing known was lost
    let plain = load_project(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(f, plain);
}

#[test]
fn an_unknown_operation_type_refuses_the_file_and_names_it() {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    v["data"]["ops"][1]["p"]["type"] = json!("laser");
    let e = load_project(&v.to_string()).unwrap_err();
    assert!(e.contains("laser"), "{e}");
    assert!(
        e.contains('2'),
        "the message names the operation by its place: {e}"
    );
}

#[test]
fn an_operation_without_a_type_refuses_the_file_and_names_it() {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    // fixed (phase-0 baseline F8, decision M11): a missing type was read as Outside profile
    v["data"]["ops"][1]["p"]
        .as_object_mut()
        .unwrap()
        .remove("type");
    let e = load_project(&v.to_string()).unwrap_err();
    assert_eq!(e, "Operation 2 has no type.");
    v["data"]["ops"][1].as_object_mut().unwrap().remove("p");
    assert!(
        load_project(&v.to_string()).is_err(),
        "nor without settings at all"
    );
}

#[test]
fn a_file_of_another_app_or_without_data_is_refused() {
    let blank = value(&save_project(&shapes::blank_project()).unwrap());
    let mut other = blank.clone();
    other["app"] = json!("other-cam");
    assert!(load_project(&other.to_string()).is_err());
    let mut no_app = blank.clone();
    no_app.as_object_mut().unwrap().remove("app");
    assert!(load_project(&no_app.to_string()).is_err());
    let mut no_data = blank;
    no_data.as_object_mut().unwrap().remove("data");
    assert!(load_project(&no_data.to_string()).is_err());
    assert!(load_project("not json").is_err());
}

#[test]
fn a_new_project_has_z0_on_the_bed_and_an_opened_one_keeps_its_own() {
    use patiocnc_core::modes::ZZero;
    // set wrongly to the stock top, this zero leaves the tool in the air; the other way round it cuts into the bed
    let new = patiocnc_core::shapes::blank_project();
    assert_eq!(new.data.stock.z_zero(), ZZero::Height);
    assert_eq!(new.data.stock.top_z(), new.data.stock.t);
    let back = load_project(&save_project(&new).unwrap()).unwrap();
    assert_eq!(back.data.stock, new.data.stock);
    // a file that says nothing, or says the stock top (every upstream project), is still cut from the stock top
    for zm in ["", r#","zm":"top","zh":0"#] {
        for app in [r#""putia-cnc""#, r#""patio-cnc","v":8"#] {
            let text =
                format!(r#"{{"app":{app},"data":{{"stock":{{"w":100,"h":50,"t":6{zm}}}}}}}"#);
            assert_eq!(
                load_project(&text).unwrap().data.stock.top_z(),
                0.0,
                "{app} {zm}"
            );
        }
    }
}

#[test]
fn a_minimal_file_loads_with_defaults() {
    let text = r#"{"app":"patio-cnc","v":8,"data":{"stock":{"w":100,"h":50,"t":6}}}"#;
    let f = load_project(text).unwrap();
    assert_eq!((f.v, f.name.as_str()), (8, ""));
    let d = &f.data;
    assert_eq!((d.stock.w, d.stock.h, d.stock.t), (100.0, 50.0, 6.0));
    assert_eq!(
        (
            d.stock.mat.as_str(),
            d.stock.zr.as_str(),
            d.stock.zm.as_str()
        ),
        ("wood", "ll", "top")
    );
    assert!(d.ops.is_empty() && d.tools.is_empty() && d.loops.is_empty() && d.machine.is_none());
    assert_eq!((d.sid, d.oid, d.act, d.job.safe), (0, 0, None, 0.0));
    // the defaults written back: the keys skipped when empty are absent, the others written
    let out = value(&save_project(&f).unwrap());
    let keys: Vec<&str> = out["data"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["act", "job", "loops", "oid", "ops", "stock", "tools"]
    );
    assert_round_trip(&f, "minimal file");
}

#[test]
fn operation_id_wire_forms_of_a_shape() {
    let base = value(&save_project(&shapes::blank_project()).unwrap());
    let with_loop = |op: Value| {
        let mut v = base.clone();
        let p = shapes::default_op_params("t");
        v["data"]["ops"] = json!([
            {"id": 1, "p": serde_json::to_value(&p).unwrap()},
            {"id": 2, "p": serde_json::to_value(&p).unwrap()},
            {"id": 3, "p": serde_json::to_value(&p).unwrap()}
        ]);
        v["data"]["loops"] = json!([{"id": 1, "c": 1, "pts": [0, 0, 1000, 0, 1000, 1000]}]);
        v["data"]["loops"][0]["op"] = op;
        load_project(&v.to_string()).unwrap()
    };
    let ops = |f: &ProjectFile| {
        f.data.loops[0]
            .ops
            .iter()
            .map(|id| id.get())
            .collect::<Vec<_>>()
    };
    let wire = |f: &ProjectFile| value(&save_project(f).unwrap())["data"]["loops"][0].clone();
    // read: a scalar, 0 = none, an array (zeros dropped, sorted, deduplicated)
    assert_eq!(ops(&with_loop(json!(0))), Vec::<i64>::new());
    assert_eq!(ops(&with_loop(json!(2))), vec![2]);
    assert_eq!(ops(&with_loop(json!([3, 0, 1, 3]))), vec![1, 3]);
    assert_eq!(ops(&with_loop(json!([]))), Vec::<i64>::new());
    // write: always under `op`, none as 0, one as a number, several as an array
    let none = wire(&with_loop(json!([])));
    assert_eq!(
        none["op"],
        json!(0),
        "a shape of no operation still writes `op: 0`"
    );
    assert!(none.get("ops").is_none());
    assert_eq!(
        wire(&with_loop(json!([2])))["op"],
        json!(2),
        "a one-element array is written as a number"
    );
    assert_eq!(wire(&with_loop(json!([3, 1])))["op"], json!([1, 3]));
    assert_eq!(
        wire(&with_loop(json!([2])))["op"],
        json!(2),
        "the alias is written back as `op`"
    );
    // a reference to an operation that does not exist is dropped on load (`shapes::repair_refs`)
    assert_eq!(ops(&with_loop(json!([2, 9]))), vec![2]);
    // a negative id that names no operation goes too
    assert_eq!(ops(&with_loop(json!(-1))), Vec::<i64>::new());
}

#[test]
fn load_repairs_dangling_references() {
    let mut f = shapes::blank_project();
    let d = &mut f.data;
    let tool = d.tools[0].id.clone();
    d.loops
        .push(shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None));
    d.loops[0].id = ObjectId::from_wire(3);
    d.loops[0].ops = vec![
        OperationId::from_wire(1).unwrap(),
        OperationId::from_wire(4).unwrap(),
    ];
    d.sid = 3;
    let mut p = shapes::default_op_params(&tool);
    p.tab_pts = Some(vec![
        TabPt {
            s: ObjectId::from_wire(3),
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s: ObjectId::from_wire(99),
            place: patiocnc_core::model::Place::new(1, 0.5),
        },
        TabPt {
            s: ObjectId::NONE,
            place: patiocnc_core::model::Place::new(3, 0.5),
        },
        TabPt {
            s: ObjectId::from_wire(EXPANDED_ID + 3),
            place: patiocnc_core::model::Place::new(3, 0.5),
        },
    ]);
    d.ops.push(Operation {
        id: OperationId::from_wire(1).unwrap(),
        name: String::new(),
        p: p.clone(),
    });
    // an operation that names a shape that does not use it: its tab goes
    let mut q = p;
    q.tab_pts = Some(vec![TabPt {
        s: ObjectId::from_wire(3),
        place: patiocnc_core::model::Place::new(4, 0.5),
    }]);
    d.ops.push(Operation {
        id: OperationId::from_wire(2).unwrap(),
        name: String::new(),
        p: q,
    });
    d.act = OperationId::from_wire(7);
    d.hidden_ops = vec![
        OperationId::from_wire(2).unwrap(),
        OperationId::from_wire(8).unwrap(),
    ];
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    let d = &back.data;
    assert_eq!(
        d.loops[0].ops,
        vec![OperationId::from_wire(1).unwrap()],
        "the link to the missing operation 4 is dropped"
    );
    assert_eq!(
        d.ops[0].p.tab_pts.as_deref(),
        Some(
            &[TabPt {
                s: ObjectId::from_wire(3),
                place: patiocnc_core::model::Place::new(1, 0.5),
            }][..]
        )
    );
    assert_eq!(
        d.ops[1].p.tab_pts.as_deref(),
        Some(&[][..]),
        "manual mode stays, with no tab"
    );
    assert_eq!(d.hidden_ops, vec![OperationId::from_wire(2).unwrap()]);
    assert_eq!(
        d.act,
        OperationId::from_wire(1),
        "an active operation that is gone becomes the first operation"
    );
}

#[test]
fn view_fields_and_counters_are_saved() {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    for id in [4, 9] {
        f.data.ops.push(Operation {
            id: OperationId::from_wire(id).unwrap(),
            name: String::new(),
            p: shapes::default_op_params(&tool),
        });
    }
    f.data.act = OperationId::from_wire(9);
    f.data.oid = 12;
    f.data.hidden_ops = vec![OperationId::from_wire(4).unwrap()];
    f.data.sid = 40;
    let v = value(&save_project(&f).unwrap());
    assert_eq!(
        (v["data"]["act"].clone(), v["data"]["oid"].clone()),
        (json!(9), json!(12))
    );
    assert_eq!(v["data"]["hidden_ops"], json!([4]));
    assert_eq!(
        v["data"]["sid"],
        json!(40),
        "the shape-id counter is saved even with no shape"
    );
    let back = load_project(&v.to_string()).unwrap();
    assert_eq!(
        (
            back.data.act,
            back.data.oid,
            back.data.hidden_ops.clone(),
            back.data.sid
        ),
        (
            OperationId::from_wire(9),
            12,
            vec![OperationId::from_wire(4).unwrap()],
            40
        )
    );
}

#[test]
fn oid_is_not_raised_to_the_largest_operation_id_on_load() {
    let mut f = shapes::blank_project();
    let tool = f.data.tools[0].id.clone();
    f.data.ops.push(Operation {
        id: OperationId::from_wire(30).unwrap(),
        name: String::new(),
        p: shapes::default_op_params(&tool),
    });
    f.data.oid = 2;
    let back = load_project(&save_project(&f).unwrap()).unwrap();
    // characterization: current behaviour, see `ids::normalize`, which keeps `sid` above every shape id but nothing does the
    // same for `oid`: the operation counter stays below an operation id in use. The adders (`add_operation`, `Preset::apply`)
    // take max(oid, largest id) + 1, so no id is handed out twice.
    assert_eq!(back.data.oid, 2);
    let mut d = back.data;
    shapes::add_operation(
        &mut d,
        &Default::default(),
        patiocnc_core::opkind::OpKind::Pocket,
    );
    assert_eq!(
        d.ops.last().unwrap().id,
        OperationId::from_wire(31).unwrap()
    );
    assert_eq!(d.oid, 31);
}

#[test]
fn project_wide_air_cut_moves_onto_every_operation_on_load() {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    from_putia(&mut v);
    v["data"]["job"]["air"] = json!(true);
    let f = load_project(&v.to_string()).unwrap();
    assert!(
        f.data.ops.iter().all(|o| o.p.air),
        "each operation is an air cut"
    );
    let out = value(&save_project(&f).unwrap());
    // the model has no project switch (slice 8.4): nothing writes it again
    assert_eq!(out["data"]["job"].get("air"), None);
    assert!(out["data"]["ops"]
        .as_array()
        .unwrap()
        .iter()
        .all(|o| o["p"]["air"] == json!(true)));
}

#[test]
fn a_job_dialect_without_a_machine_gets_a_machine_copy_without_a_post() {
    for key in ["post", "numbered"] {
        let mut v = value(
            &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
                .unwrap(),
        );
        from_putia(&mut v);
        v["data"].as_object_mut().unwrap().remove("machine");
        v["data"]["job"][key] = json!(if key == "post" {
            json!("grbl")
        } else {
            json!(true)
        });
        let f = load_project(&v.to_string()).unwrap();
        let m = f
            .data
            .machine
            .as_ref()
            .unwrap_or_else(|| panic!("{key}: a machine copy is made"));
        assert!(
            m.post.is_none(),
            "{key}: it has no post, so it is never read as GRBL"
        );
        // the old job key itself is not kept
        let out = value(&save_project(&f).unwrap());
        assert!(out["data"]["job"].get(key).is_none(), "{key}");
    }
    // without the old keys and without a machine, none is made
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    v["data"].as_object_mut().unwrap().remove("machine");
    assert!(load_project(&v.to_string()).unwrap().data.machine.is_none());
}

#[test]
fn save_does_not_normalize_so_an_expansion_would_write_reserved_ids() {
    let f = load_project(
        &std::fs::read_to_string(root().join("tests/data/parts.project.json")).unwrap(),
    )
    .unwrap();
    let e = expand::for_cutting(&f.data);
    let mut copy = f.clone();
    copy.data = e.data.into_owned();
    let v = value(&save_project(&copy).unwrap());
    let ids: Vec<u64> = v["data"]["loops"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["id"].as_u64())
        .collect();
    // characterization: current behaviour, see `save_project`, which serializes what it is given: the reserved range is kept
    // out of files only because nothing saves an expansion; loading such a file renumbers the ids below `EXPANDED_ID`.
    assert!(ids.iter().any(|&id| id >= EXPANDED_ID), "{ids:?}");
    let back = load_project(&v.to_string()).unwrap();
    assert!(back
        .data
        .loops
        .iter()
        .all(|l| l.id > ObjectId::NONE && l.id.get() < EXPANDED_ID));
    assert!(back.data.sid < EXPANDED_ID);
}

#[test]
fn save_writes_no_id_for_an_unnumbered_shape_and_load_numbers_it() {
    let mut f = shapes::blank_project();
    f.data
        .loops
        .push(shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None));
    assert_eq!(f.data.loops[0].id, ObjectId::NONE);
    let v = value(&save_project(&f).unwrap());
    assert!(
        v["data"]["loops"][0].get("id").is_none(),
        "id 0 is skipped on save"
    );
    assert!(v["data"].get("sid").is_none(), "sid 0 is skipped on save");
    let back = load_project(&v.to_string()).unwrap();
    assert_eq!((back.data.loops[0].id.get(), back.data.sid), (1, 1));
}

#[test]
fn checked_in_projects_load_already_normalized() {
    // the checked-in files carry valid ids: loading renumbers nothing (the first load is a fixed point of the id fix-up)
    for p in project_files() {
        let text = std::fs::read_to_string(&p).unwrap();
        let raw = value(&text);
        let f = load_project(&text).unwrap();
        let file_ids: Vec<Option<u64>> = raw["data"]["loops"]
            .as_array()
            .map(|a| a.iter().map(|l| l["id"].as_u64()).collect())
            .unwrap_or_default();
        let loaded: Vec<Option<u64>> = f.data.loops.iter().map(|l| Some(l.id.get())).collect();
        if file_ids.iter().all(Option::is_some) {
            assert_eq!(file_ids, loaded, "{}: shape ids", p.display());
        }
    }
}

#[test]
fn old_project_fixtures_keep_their_machine_copy_unconverted() {
    for name in [
        "rack_two_tools-v0.7.6.project.json",
        "slow_inlay-v0.7.0.project.json",
    ] {
        let path = root().join("tests/fixtures/old-project").join(name);
        let text = std::fs::read_to_string(&path).unwrap();
        let raw = value(&text);
        let f = load_project(&text).unwrap();
        let saved = value(&save_project(&f).unwrap());
        // whatever the old machine copy held under `post`, it is written back as it was read (no reader converts it)
        assert_eq!(
            raw["data"]["machine"]["post"], saved["data"]["machine"]["post"],
            "{name}"
        );
    }
}

#[test]
fn the_fixture_list_is_what_this_file_expects() {
    let names: Vec<String> = project_files()
        .iter()
        .map(|p| {
            p.strip_prefix(root())
                .unwrap_or(Path::new("?"))
                .display()
                .to_string()
        })
        .collect();
    assert!(names.iter().any(|n| n.ends_with("parts.project.json")));
    assert!(names.iter().any(|n| n.ends_with("oval-sign.project.json")));
    assert!(names.iter().any(|n| n.ends_with("holder_clamp.json")));
    assert!(!names
        .iter()
        .any(|n| n.ends_with(".snapshot.json") || n.ends_with("op_card_rows.json")));
}

#[test]
fn old_positional_tabs_become_evenly_spaced_tabs_and_stay_so_after_a_save() {
    let text =
        std::fs::read_to_string(root().join("tests/data/old_tab_anchors.project.json")).unwrap();
    // G2: the import warns, and names the operation whose tabs moved
    let note = patiocnc_core::machines::old_tab_note(&text).expect("the old file warns");
    assert!(note.contains("Outer profile"), "{note}");
    let first = load_project(&text).unwrap();
    let op = &first.data.ops[0];
    assert!(op.p.tabs, "the operation still asks for tabs");
    // fixed (phase-0 baseline F2, decision M9): the old anchors cannot be kept, and the empty manual list `repair_refs` left
    // cut the part free; the load clears the list, so the operation falls back to evenly spaced tabs
    assert_eq!(op.p.tab_pts, None);
    let with_tabs = patiocnc_core::generate(&first.data, patiocnc_core::Units::Metric).unwrap();
    let mut no_tabs = first.data.clone();
    no_tabs.ops[0].p.tabs = false;
    let without = patiocnc_core::generate(&no_tabs, patiocnc_core::Units::Metric).unwrap();
    let cuts = |o: &patiocnc_core::Output| {
        o.moves
            .iter()
            .map(|m| (m.to[2] * 1000.0).round() as i64)
            .collect::<Vec<_>>()
    };
    assert_ne!(cuts(&with_tabs), cuts(&without), "the part is held by tabs");
    // one save removes the old keys: the reopened project warns about nothing and keeps its evenly spaced tabs
    let saved = save_project(&first).unwrap();
    assert!(patiocnc_core::machines::old_tab_note(&saved).is_none());
    let again = load_project(&saved).unwrap();
    assert!(again.data.ops[0].p.tabs);
    assert_eq!(again.data.ops[0].p.tab_pts, None);
}
