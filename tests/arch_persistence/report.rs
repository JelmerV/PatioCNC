//! The load report (slice 8.1 of the [persistence plan](../../docs/plans/persistence.md)): `load_project_with_report` produces the
//! notes about older shapes of a file in one place, with the same data and errors as `load_project` and the same note text the CLI
//! and the app showed before the report existed (`machines::old_tab_note` on the file's text).
use super::{project_files, root, value};
use patiocnc_core::persistence::Note;
use patiocnc_core::{load_project, load_project_with_report, machines};
use serde_json::json;
use std::process::Command;

fn old_tabs_text() -> String {
    std::fs::read_to_string(root().join("tests/data/old_tab_anchors.project.json")).unwrap()
}

#[test]
fn the_report_has_the_data_of_load_project_and_the_old_tab_note() {
    // the checked-in projects include `tests/data/old_tab_anchors.project.json`, the one with a note
    for p in project_files() {
        let text = std::fs::read_to_string(&p).unwrap();
        let (f, notes) = load_project_with_report(&text).unwrap();
        assert_eq!(f, load_project(&text).unwrap(), "{}", p.display());
        let shown: Vec<String> = notes.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            machines::old_tab_note(&text)
                .into_iter()
                .collect::<Vec<_>>(),
            "{}",
            p.display()
        );
    }
}

#[test]
fn old_positional_tabs_are_reported_by_operation_label() {
    let (f, notes) = load_project_with_report(&old_tabs_text()).unwrap();
    assert_eq!(notes, [Note::OldTabs(vec!["Outer profile".into()])]);
    assert_eq!(f.data.ops[0].p.tab_pts, None, "evenly spaced tabs instead");
    // the whole sentence, written out: the other checks compare the note with `machines::old_tab_note`, the same code
    assert_eq!(
        notes[0].to_string(),
        "Manual tabs of Outer profile were placed by an older version and could not be kept: evenly spaced tabs hold the part instead. Check them, or place them again."
    );
    // the label list is worded as before: one, two, or a list with a final "and"
    let mut three = value(&old_tabs_text());
    let op = three["data"]["ops"][0].clone();
    three["data"]["ops"] = json!([op.clone(), op.clone(), op]);
    for (i, name) in ["A", "B", "C"].iter().enumerate() {
        three["data"]["ops"][i]["id"] = json!(100 + i);
        three["data"]["ops"][i]["name"] = json!(name);
    }
    let text = three.to_string();
    let (_, notes) = load_project_with_report(&text).unwrap();
    assert_eq!(
        notes,
        [Note::OldTabs(vec!["A".into(), "B".into(), "C".into()])]
    );
    assert_eq!(notes[0].to_string(), machines::old_tab_note(&text).unwrap());
    assert!(notes[0]
        .to_string()
        .starts_with("Manual tabs of A, B, and C were placed"));
}

#[test]
fn a_refused_file_gets_the_error_load_project_gave() {
    let base = value(
        &std::fs::read_to_string(root().join("tests/data/outside_holes.project.json")).unwrap(),
    );
    let with_type = |kind: serde_json::Value| {
        let mut v = base.clone();
        v["data"]["ops"][0]["p"]["type"] = kind;
        v.to_string()
    };
    let mut no_type = base.clone();
    no_type["data"]["ops"][0]["p"]
        .as_object_mut()
        .unwrap()
        .remove("type");
    let mut id_zero = base.clone();
    id_zero["data"]["ops"][0]["id"] = json!(0);
    // the texts are written out: the report's loader is `load_project`'s, so comparing the two would pin nothing
    let cases = [
        (
            "{".to_string(),
            "Not a valid project file: EOF while parsing an object",
        ),
        (
            json!({"app": "other", "data": {}}).to_string(),
            "Not a valid project file: missing field `stock`",
        ),
        (
            with_type(json!(null)),
            "Not a valid project file: invalid type: null, expected a string",
        ),
        (
            with_type(json!(5)),
            "Operation 1 has an unknown type \"5\".",
        ),
        (
            with_type(json!("frobnicate")),
            "Operation 1 has an unknown type \"frobnicate\".",
        ),
        (no_type.to_string(), "Operation 1 has no type."),
        (id_zero.to_string(), "Operation 1 has no id."),
    ];
    for (text, want) in cases {
        // serde's line and column are left out
        let e = load_project_with_report(&text).unwrap_err();
        assert!(e.starts_with(want), "{e}");
        assert_eq!(load_project(&text).unwrap_err(), e);
    }
}

#[test]
fn the_cli_prints_the_report_as_notes() {
    let cfg = std::env::temp_dir().join(format!("patio-arch-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .arg(root().join("tests/data/old_tab_anchors.project.json"))
        .env("PATIOCNC_CONFIG_DIR", &cfg)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&cfg);
    assert_eq!(o.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&o.stderr);
    let note = machines::old_tab_note(&old_tabs_text()).unwrap();
    assert_eq!(
        stderr.lines().next(),
        Some(format!("note: {note}").as_str())
    );
    assert_eq!(stderr.matches("Manual tabs of").count(), 1, "{stderr}");
}

#[test]
fn an_unnamed_operation_with_old_tabs_is_named_by_its_kind_and_number() {
    let mut v = value(&old_tabs_text());
    v["data"]["ops"][0].as_object_mut().unwrap().remove("name");
    let text = v.to_string();
    let (_, notes) = load_project_with_report(&text).unwrap();
    // fixed (sprint 2026-12-17, maintainer decision): the label read the kind from `p.kind`, a key no file has, so an unnamed
    // operation was named " 1"; it reads `p.type` now, and the note names the operation as the app calls an unnamed one
    let label = format!("{} 1", patiocnc_core::opkind::OpKind::Outside.label());
    assert_eq!(notes, [Note::OldTabs(vec![label.clone()])]);
    assert!(!label.starts_with(' '), "{label}");
    assert_eq!(notes[0].to_string(), machines::old_tab_note(&text).unwrap());
    assert!(notes[0]
        .to_string()
        .starts_with(&format!("Manual tabs of {label} were placed")));
}
