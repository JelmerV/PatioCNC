//! The compat rules (slice 8.2 of the [persistence plan](../../docs/plans/persistence.md)): the rules that read a project file's
//! text read it through one `compat::Probe`, and each still parses only its own part with its own types, so one rule's odd input
//! never switches another rule off. Air cut (L-PROJ-01) is pinned in `old_air_cut`, tab anchors (L-PROJ-03) in `report` and
//! `arch_persistence::old_positional_tabs_*`.
use super::{from_putia, root, value};
use patiocnc_core::persistence::compat::{old_tab_ops, Probe};
use patiocnc_core::persistence::Note;
use patiocnc_core::{load_project_with_report, machines};
use serde_json::{json, Value};

/// `two_ops_toolchange` without its machine copy, with `job[key] = val` (the shape versions before 0.8.0 wrote).
fn dialect(key: &str, val: Value) -> Value {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/two_ops_toolchange.project.json"))
            .unwrap(),
    );
    from_putia(&mut v);
    v["data"].as_object_mut().unwrap().remove("machine");
    v["data"]["job"][key] = val;
    v
}

fn has_postless_machine(text: &str) -> bool {
    let (f, _) = load_project_with_report(text).unwrap();
    f.data.machine.is_some_and(|m| m.post.is_none())
}

#[test]
fn any_value_of_the_old_job_keys_names_a_dialect_but_null() {
    for (key, val) in [
        ("post", json!("grbl")),
        ("post", json!("")),
        ("numbered", json!(true)),
        ("numbered", json!(false)),
        ("post", json!({"x": 1})),
    ] {
        let text = dialect(key, val.clone()).to_string();
        assert!(
            Probe::read(&text).unwrap().job_names_a_dialect(),
            "{key}: {val}"
        );
        assert!(has_postless_machine(&text), "{key}: {val}");
    }
    for key in ["post", "numbered"] {
        let text = dialect(key, Value::Null).to_string();
        assert!(
            !Probe::read(&text).unwrap().job_names_a_dialect(),
            "{key}: null"
        );
        let (f, _) = load_project_with_report(&text).unwrap();
        assert!(f.data.machine.is_none(), "{key}: null");
    }
}

#[test]
fn a_job_whose_old_keys_cannot_be_read_names_a_dialect() {
    for (key, val) in [("post", json!("mach")), ("numbered", json!(true))] {
        let once = format!("\"{key}\":{val}");
        let text = dialect(key, val)
            .to_string()
            .replace(&once, &format!("{once},{once}"));
        assert!(text.contains(&format!("{once},{once}")), "{key}");
        // fixed (sprint 2026-12-17, maintainer decision): a key given twice made the rule's parse fail, so the project got no
        // machine copy and exported as GRBL while the same project with the key once refuses export (P05 failed open). It now
        // fails closed: a machine copy without a post, no export until a machine is chosen.
        assert!(Probe::read(&text).unwrap().job_names_a_dialect(), "{key}");
        assert!(has_postless_machine(&text), "{key}");
    }
}

#[test]
fn a_job_written_as_a_list_names_a_dialect() {
    // the model reads a job that is a list as a job of defaults (every field has one), so the file loads; the rule's own
    // parse cannot read it, and fails closed like a key given twice
    let mut v = dialect("post", json!("mach"));
    v["data"]["job"] = json!([]);
    let text = v.to_string();
    assert!(Probe::read(&text).unwrap().job_names_a_dialect());
    assert!(has_postless_machine(&text));
}

#[test]
fn the_cli_refuses_to_export_a_project_whose_job_has_its_post_twice() {
    let dir = std::env::temp_dir().join(format!("patio-arch-dialect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("cfg")).unwrap();
    let text = dialect("post", json!("mach"))
        .to_string()
        .replace(r#""post":"mach""#, r#""post":"mach","post":"grbl""#);
    assert!(
        text.contains(r#""post":"mach","post":"grbl""#),
        "the key twice"
    );
    let path = dir.join("twice.project.json");
    std::fs::write(&path, text).unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .arg(&path)
        .env("PATIOCNC_CONFIG_DIR", dir.join("cfg"))
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{stderr}");
    assert!(o.stdout.is_empty(), "no G-code");
    assert!(stderr.contains("it names no post"), "{stderr}");
}

#[test]
fn each_text_rule_reads_its_own_part() {
    let tabs = value(
        &std::fs::read_to_string(root().join("tests/data/old_tab_anchors.project.json")).unwrap(),
    );
    // a job the dialect rule cannot parse (a duplicated key: read as a dialect, failing closed) does not hide the old tab anchors
    let mut v = tabs.clone();
    v["data"].as_object_mut().unwrap().remove("machine");
    v["data"]["job"]["post"] = json!("mach");
    let text = v
        .to_string()
        .replace(r#""post":"mach""#, r#""post":"mach","post":"mach""#);
    let (f, notes) = load_project_with_report(&text).unwrap();
    assert!(f.data.machine.is_some_and(|m| m.post.is_none()));
    assert_eq!(notes, [Note::OldTabs(vec!["Outer profile".into()])]);
    // and a key of an operation that the tab rule does not read (a `kind`, which no file has) hides nothing: both rules apply
    let mut v = tabs;
    v["data"].as_object_mut().unwrap().remove("machine");
    v["data"]["job"]["post"] = json!("mach");
    v["data"]["ops"][0]["p"]["kind"] = json!(5);
    let text = v.to_string();
    let (f, notes) = load_project_with_report(&text).unwrap();
    assert!(f.data.machine.is_some_and(|m| m.post.is_none()));
    assert_eq!(notes, [Note::OldTabs(vec!["Outer profile".into()])]);
}

#[test]
fn text_that_is_no_project_has_no_probe_and_no_old_tabs() {
    for text in ["", "not json", "5", r#"{"data": 5}"#] {
        assert!(Probe::read(text).is_err(), "{text}");
        assert!(old_tab_ops(text).is_empty(), "{text}");
        assert_eq!(machines::old_tab_note(text), None, "{text}");
    }
    let none = Probe::read(r#"{"data": null}"#).unwrap();
    assert!(!none.job_names_a_dialect());
    assert_eq!(none.old_tab_ops(), Ok(vec![]));
}
