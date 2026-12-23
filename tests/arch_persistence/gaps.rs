//! The persistence characterization gaps G4, G5, G8, G11, G12 and G13 of the
//! [model plan](../../docs/plans/model.md#r24-persistence): what loading does today with the `ops` alias, the project version
//! (re-pinned by decision M14), an embedded post package, a backup's machine index, the second normalization in `Document::new`
//! and a non-string operation type. G1 is in `old_air_cut.rs`, G2 and G3 in
//! `arch_persistence.rs`; G6, G7, G9 and G10 are GUI tests (`gui/src/app/tests/persistence.rs`).
use super::{diff, project_files, root, value};
use patiocnc_core::backup::{Bundle, Manifest, MANIFEST};
use patiocnc_core::document::Document;
use patiocnc_core::machines::{machine_json, Store, MACHINE_JSON};
use patiocnc_core::model::{Machine, ProjectFile};
use patiocnc_core::persistence::CURRENT_VERSION;
use patiocnc_core::post::machine::package_hash;
use patiocnc_core::{load_project, project_for_save, save_project, shapes};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

fn outside_holes() -> Value {
    value(&std::fs::read_to_string(root().join("tests/data/outside_holes.project.json")).unwrap())
}

/// A fresh, empty folder of this test's own.
fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-arch-persist-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `base` (a saved blank project) with three operations and one shape whose operations are written under `key`, as `ids`.
fn shape_with(base: &Value, key: &str, ids: Value) -> Value {
    let mut v = base.clone();
    let p = serde_json::to_value(shapes::default_op_params("t")).unwrap();
    v["data"]["ops"] = json!([{"id": 1, "p": p}, {"id": 2, "p": p}, {"id": 3, "p": p}]);
    v["data"]["loops"] = json!([{"id": 1, "c": 1, "pts": [0, 0, 1000, 0, 1000, 1000]}]);
    v["data"]["loops"][0][key] = ids;
    v
}

#[test]
fn g4_the_ops_alias_loads_like_op_and_is_saved_as_op() {
    // one blank project for both: each `blank_project` makes new tool ids
    let base = value(&save_project(&shapes::blank_project()).unwrap());
    let alias = load_project(&shape_with(&base, "ops", json!([1, 2])).to_string()).unwrap();
    let plain = load_project(&shape_with(&base, "op", json!([1, 2])).to_string()).unwrap();
    assert_eq!(alias, plain);
    let saved = value(&save_project(&alias).unwrap());
    assert_eq!(saved["data"]["loops"][0]["op"], json!([1, 2]));
    assert!(saved["data"]["loops"][0].get("ops").is_none());
    // both spellings in one shape
    let mut both = shape_with(&base, "op", json!([1]));
    both["data"]["loops"][0]["ops"] = json!([2]);
    let e = load_project(&both.to_string()).unwrap_err();
    // characterization: current behaviour, see `LoopData::ops` (`rename = "op", alias = "ops"`): serde reads the two spellings as
    // one field, so a shape that has both is a duplicate field and the whole file is refused with serde's message.
    assert!(e.contains("duplicate field `op`"), "{e}");
}

#[test]
fn g5_the_project_version_is_checked_on_load_and_stamped_on_save() {
    // decision M14 (model plan), with CV2a (native curves): the newest version is 5 (sheets, MS1), and a file is written in the lowest
    // version that holds it, 2 unless it has native curve geometry (3) or groups inside groups (4, `nested_groups::`)
    // or a second sheet (5, `sheets::`). An older or current file loads with its version as read; a file save
    // writes the lowest one; `save_project` alone (the wire encoder the recovery snapshot also uses) passes an older version
    // through and writes a plain project stamped 3, 4 or 5 as 2 (native geometry: `native_curves_need_format_3`).
    assert_eq!(CURRENT_VERSION, 5);
    assert_eq!(
        shapes::blank_project().v,
        2,
        "a new project starts at the plain version"
    );
    for version in [0, 1, 2, 3, 4, 5] {
        let mut v = outside_holes();
        v["v"] = json!(version);
        let f = load_project(&v.to_string()).unwrap_or_else(|e| panic!("v {version}: {e}"));
        assert_eq!(f.v, version);
        assert_eq!(
            value(&save_project(&f).unwrap())["v"],
            json!(version.min(2))
        );
        assert_eq!(project_for_save(&f, "stamped").v, 2);
    }
    let mut old = outside_holes();
    old["v"] = json!(1);
    let mut plain = outside_holes();
    plain["v"] = json!(2);
    let (a, b) = (
        load_project(&old.to_string()).unwrap(),
        load_project(&plain.to_string()).unwrap(),
    );
    assert_eq!(
        a.data, b.data,
        "version 1 and 2 files are read the same way"
    );
    // a newer file is refused with the versions named, also when its content no longer decodes as this version's
    let newer = |v: u32| {
        format!(
            "This project was saved by a newer version of PatioCNC (project format {v}; this version reads formats up to 5). \
             Open it with that version or a newer one."
        )
    };
    for version in [6, 99] {
        let mut v = outside_holes();
        v["v"] = json!(version);
        assert_eq!(load_project(&v.to_string()).unwrap_err(), newer(version));
        v["data"]["ops"][0]["p"]["type"] = json!("a kind of the future");
        assert_eq!(load_project(&v.to_string()).unwrap_err(), newer(version));
        v["data"] = json!("no longer an object");
        assert_eq!(load_project(&v.to_string()).unwrap_err(), newer(version));
    }
    // ... but a file of another program stays refused as one
    let mut other = outside_holes();
    other["v"] = json!(99);
    other["app"] = json!("another-program");
    assert_eq!(
        load_project(&other.to_string()).unwrap_err(),
        "This is not a PatioCNC project file."
    );
    // a negative or text version is no version: the file is refused as malformed
    for bad in [json!(-1), json!("2"), json!("99")] {
        let mut v = outside_holes();
        v["v"] = bad.clone();
        let e = load_project(&v.to_string()).unwrap_err();
        assert!(e.starts_with("Not a valid project file"), "v {bad}: {e}");
    }
    // the `data.v` that files carry is no field of the project: it is dropped on save
    assert_eq!(outside_holes()["data"]["v"], json!(1));
    let saved = value(&save_project(&load_project(&outside_holes().to_string()).unwrap()).unwrap());
    assert!(saved["data"].get("v").is_none());
}

/// `patio-gcode <project>` with an empty config folder of its own: its exit code and output bytes.
fn cli(project: &Path, cfg: &Path) -> (Option<i32>, Vec<u8>, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .arg(project)
        .env("PATIOCNC_CONFIG_DIR", cfg)
        .output()
        .unwrap();
    (
        o.status.code(),
        o.stdout,
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn g8_an_embedded_post_package_survives_a_save_and_exports_the_same_bytes() {
    let path = root().join("tests/data/tx35_two_tools.project.json");
    let first = load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let package = |f: &ProjectFile| {
        f.data
            .machine
            .as_ref()
            .and_then(|m| m.post_package.clone())
            .expect("the TX-35 project carries its post package")
    };
    let p1 = package(&first);
    assert_eq!(
        p1.hash,
        package_hash(&p1.files),
        "the checked-in hash is the files' hash"
    );
    let second = load_project(&save_project(&first).unwrap()).unwrap();
    let p2 = package(&second);
    assert_eq!(
        p2, p1,
        "load -> save -> load keeps the package, hash included"
    );
    assert_eq!(p2.hash, package_hash(&p2.files));

    let dir = temp("g8");
    let resaved = dir.join("resaved.project.json");
    std::fs::write(&resaved, save_project(&second).unwrap()).unwrap();
    let (code_a, out_a, err_a) = cli(&path, &dir);
    let (code_b, out_b, err_b) = cli(&resaved, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code_a, Some(0), "{err_a}");
    assert_eq!(code_b, Some(0), "{err_b}");
    assert!(!out_a.is_empty());
    assert!(out_a == out_b, "the program changed with the round trip");
    assert_eq!(err_a, err_b);
}

#[test]
fn g11_a_backup_refuses_a_version_1_machine_index_that_the_store_reads() {
    let index = r#"{"v":1,"def":"m1","order":["shop"]}"#;
    let machine = machine_json(&Machine {
        id: "m1".into(),
        name: "Shop".into(),
        ..Default::default()
    });
    let mut b = Bundle::new();
    b.put(MANIFEST, &Manifest::now("0.8.0").to_json());
    b.put("machines/index.json", index);
    b.put(&format!("machines/shop/{MACHINE_JSON}"), &machine);
    let e = b.validate().unwrap_err();
    assert!(
        e.contains("machines/index.json") && e.contains("invalid version"),
        "{e}"
    );
    // the same index with `v: 2` is a valid backup: the version alone refuses it
    b.put("machines/index.json", &index.replace("\"v\":1", "\"v\":2"));
    b.validate().unwrap();

    let cfg = temp("g11");
    std::fs::create_dir_all(cfg.join("machines/shop")).unwrap();
    std::fs::write(cfg.join("machines/index.json"), index).unwrap();
    std::fs::write(cfg.join("machines/shop").join(MACHINE_JSON), &machine).unwrap();
    let loaded = Store::load(&cfg);
    let _ = std::fs::remove_dir_all(&cfg);
    // characterization: current behaviour, see M06 in the model plan: `Store::load` reads the index whatever its `v` (it orders
    // the list and names the default), while a backup restore (`Bundle::validate`, backup.rs) requires `v == 2`, so a config
    // folder this version runs on can make a backup it refuses to restore only if the index was written by hand or by an
    // older version.
    assert_eq!(loaded.machines.def, "m1");
    assert_eq!(
        loaded
            .machines
            .list
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["m1"]
    );
    assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
}

#[test]
fn g12_document_new_normalizes_a_loaded_project_to_the_same_data() {
    // P19: `Document::new` repeats `ids::normalize`, `repair_refs` and the linked-shape refresh that load already ran
    for p in project_files() {
        let f = load_project(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let doc = Document::new(f.clone(), String::new());
        assert!(
            doc.data() == &f.data,
            "{}: Document::new changed loaded data: {:?}",
            p.display(),
            diff(doc.file(), &f)
        );
    }
}

#[test]
fn g13_a_non_string_operation_type_is_named_as_an_unknown_type() {
    let mut v = outside_holes();
    v["data"]["ops"][0]["p"]["type"] = json!(5);
    assert_eq!(
        load_project(&v.to_string()).unwrap_err(),
        "Operation 1 has an unknown type \"5\"."
    );
    v["data"]["ops"][0]["p"]["type"] = json!(["outside"]);
    assert_eq!(
        load_project(&v.to_string()).unwrap_err(),
        "Operation 1 has an unknown type \"[\"outside\"]\"."
    );
    v["data"]["ops"][0]["p"]["type"] = Value::Null;
    let e = load_project(&v.to_string()).unwrap_err();
    // characterization: current behaviour, see `opkind::first_unknown_type`, which reads a `null` type as no type and so finds no
    // unknown one, while serde refuses it before `first_missing_type` runs: a null type gets the generic malformed-file message,
    // not "Operation 1 has no type." (P12).
    assert!(e.starts_with("Not a valid project file"), "{e}");
}
