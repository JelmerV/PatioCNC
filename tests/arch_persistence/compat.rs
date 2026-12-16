//! The compat rules (slice 8.2 of the [persistence plan](../../docs/plans/persistence.md)): the rules that read a project file's
//! text read it through one `compat::Probe`, and each still parses only its own part with its own types, so one rule's odd input
//! never switches another rule off. Air cut (L-PROJ-01) is pinned in `old_air_cut`, tab anchors (L-PROJ-03) in `report` and
//! `arch_persistence::old_positional_tabs_*`.
use super::{root, value};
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
        assert!(Probe::read(&text).job_names_a_dialect(), "{key}: {val}");
        assert!(has_postless_machine(&text), "{key}: {val}");
    }
    for key in ["post", "numbered"] {
        let text = dialect(key, Value::Null).to_string();
        assert!(!Probe::read(&text).job_names_a_dialect(), "{key}: null");
        let (f, _) = load_project_with_report(&text).unwrap();
        assert!(f.data.machine.is_none(), "{key}: null");
    }
}

#[test]
fn a_duplicated_job_post_does_not_name_a_dialect() {
    let text = dialect("post", json!("mach"))
        .to_string()
        .replace(r#""post":"mach""#, r#""post":"mach","post":"grbl""#);
    assert!(text.contains(r#""post":"mach","post":"grbl""#));
    // characterization: current behaviour, see `compat::Probe::job_names_a_dialect`, which parses `data.job` with derived types: a
    // duplicated key is an error there, so the rule reads no dialect and the project gets no machine copy. It then exports with
    // the default machine (GRBL), where a single `job.post` refuses the export (P05 fails open). No version writes a duplicate.
    assert!(!Probe::read(&text).job_names_a_dialect());
    let (f, _) = load_project_with_report(&text).unwrap();
    assert!(f.data.machine.is_none());
}

#[test]
fn each_text_rule_reads_its_own_part() {
    let tabs = value(
        &std::fs::read_to_string(root().join("tests/data/old_tab_anchors.project.json")).unwrap(),
    );
    // a job the dialect rule cannot parse (a duplicated key) does not hide the old tab anchors
    let mut v = tabs.clone();
    v["data"].as_object_mut().unwrap().remove("machine");
    v["data"]["job"]["post"] = json!("mach");
    let text = v
        .to_string()
        .replace(r#""post":"mach""#, r#""post":"mach","post":"mach""#);
    let (f, notes) = load_project_with_report(&text).unwrap();
    assert!(f.data.machine.is_none());
    assert_eq!(notes, [Note::OldTabs(vec!["Outer profile".into()])]);
    // and operations the tab rule cannot parse (a `kind` that is not text) do not hide the dialect
    let mut v = tabs;
    v["data"].as_object_mut().unwrap().remove("machine");
    v["data"]["job"]["post"] = json!("mach");
    v["data"]["ops"][0]["p"]["kind"] = json!(5);
    let text = v.to_string();
    let (f, notes) = load_project_with_report(&text).unwrap();
    assert!(f.data.machine.is_some_and(|m| m.post.is_none()));
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn the_probe_of_text_that_is_no_project_is_empty() {
    for text in ["", "not json", "[]", r#"{"data": null}"#, r#"{"data": 5}"#] {
        let p = Probe::read(text);
        assert!(!p.job_names_a_dialect(), "{text}");
        assert!(p.old_tab_ops().is_empty(), "{text}");
        assert!(old_tab_ops(text).is_empty(), "{text}");
        assert_eq!(machines::old_tab_note(text), None, "{text}");
    }
}
