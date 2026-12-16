//! The app's half of the persistence characterization (G1(e), G6, G7, G9 and G10 of the
//! [model plan](../../../../docs/plans/model.md#r24-persistence)): what opening, saving, recovering and reading the config files do
//! today, pinned before the persistence boundary moves. The core half is `tests/arch_persistence.rs` and its submodules.
use super::*;
use patiocnc_core::model::Operation;
use patiocnc_core::opkind::OpKind;
use patiocnc_core::{ids::OperationId, load_project, shapes};
use std::path::PathBuf;

fn repo(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(rel)
}

/// A fresh, empty folder for one test.
fn temp(tag: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("patio-gui-persist-{tag}-{unique}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn g1e_opening_an_old_air_cut_project_makes_every_operation_an_air_cut() {
    let path = repo("tests/fixtures/old-project/air_cut_job.project.json");
    let mut a = App::new(None);
    a.open(&path.display().to_string());
    assert_eq!(a.ui.error, None, "it opens without a note");
    let d = a.doc.data();
    assert!(!d.ops.is_empty() && d.ops.iter().all(|o| o.p.air));
    assert!(!d.job.air);
    // the conversion happened in the loader, before the document took the project: opening is not an edit
    assert!(!a.doc.dirty());
    let saved = a.doc.saved_data().expect("saved data taken on open");
    assert!(patiocnc_core::changes::diff(saved, a.doc.data()).is_empty());
}

#[test]
fn g6_saving_keeps_the_second_and_rest_tools() {
    let mut f = shapes::blank_project();
    f.data.tools = patiocnc_core::setup::starter_tools(Default::default());
    let id = |name: &str| {
        f.data
            .tools
            .iter()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .id
            .clone()
    };
    let (vbit, flat2, flat3, flat6) = (
        id("90° V-bit (6 mm)"),
        id("2 mm flat end mill"),
        id("3 mm flat end mill"),
        id("6 mm flat end mill"),
    );
    let mut v = shapes::default_op_params(&vbit);
    v.kind = OpKind::VCarve;
    v.flat = Some(1.5);
    v.tool2 = Some(flat2.clone());
    let mut p = shapes::default_op_params(&flat6);
    p.kind = OpKind::Pocket;
    p.rest = Some(flat3.clone());
    for (n, params) in [(1, v), (2, p)] {
        f.data.ops.push(Operation {
            id: OperationId::from_wire(n).unwrap(),
            name: String::new(),
            p: params,
        });
    }
    f.data.oid = 2;
    let all = f.data.tools.len();
    let mut a = App::new(None);
    a.doc.replace(f, String::new());
    let dir = temp("g6");
    let path = dir.join("tools.patio");
    a.doc.set_path(path.display().to_string());
    a.save();
    let back = load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut kept: Vec<String> = back.data.tools.iter().map(|t| t.id.clone()).collect();
    kept.sort();
    let mut want = vec![vbit, flat2, flat3, flat6];
    want.sort();
    // #100: `project_for_save` keeps `tool`, `tool2` and `rest`, and still drops the tools no operation uses
    assert_eq!(kept, want);
    assert!(back.data.tools.len() < all);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn g7_recovering_an_old_project_keeps_its_machine_and_its_note() {
    let fixture = repo("tests/fixtures/old-project/rack_two_tools-v0.7.6.project.json");
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&fixture).unwrap()).unwrap();
    assert_eq!(raw["data"]["machine"]["post"], "mach");
    let dir = temp("g7");
    let snapshot = dir.join("1-2.patio-recovery");
    let text = serde_json::json!({
        "format": "patio-recovery-v1",
        "saved": 1,
        "original": fixture.display().to_string(),
        "project": raw,
    });
    std::fs::write(&snapshot, text.to_string()).unwrap();
    let mut a = App::new(None);
    a.perform(Action::Recover(snapshot.clone()));
    assert!(
        a.ui.error
            .as_deref()
            .is_none_or(|e| !e.contains("recovery")),
        "{:?}",
        a.ui.error
    );
    let m = a.doc.data().machine.as_ref().expect("the machine copy");
    assert_eq!(
        m.post.as_deref(),
        Some("mach"),
        "the old post is kept, never converted"
    );
    assert!(patiocnc_core::machines::old_machine_note(a.doc.data()).is_some());
    assert!(a.doc.dirty(), "a recovered project is unsaved");
    // the same file opened: the same project (both go through `reset_after_load`). Each `App::new` makes a library with fresh
    // cutter ids, and the copies of the library's cutters differ only in those, so the cutters compared are the ones the
    // operations use.
    let mut b = App::new(None);
    b.open(&fixture.display().to_string());
    assert_eq!(
        same_but_library_cutters(a.doc.data()),
        same_but_library_cutters(b.doc.data())
    );
    a.ui.recovery.clear();
    drop(a);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn g7_a_snapshot_loses_the_job_dialect_and_gets_the_default_machine() {
    // the current project without its machine copy, with the dialect in the job as versions before 0.8.0 wrote it (P05)
    let mut raw: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(repo("tests/data/two_ops_toolchange.project.json")).unwrap(),
    )
    .unwrap();
    raw["data"].as_object_mut().unwrap().remove("machine");
    raw["data"]["job"]["post"] = serde_json::json!("mach");
    let opened = load_project(&raw.to_string()).unwrap();
    assert!(
        opened
            .data
            .machine
            .as_ref()
            .is_some_and(|m| m.post.is_none()),
        "opening the file gives it a machine without a post (P05)"
    );
    let dir = temp("g7-dialect");
    let snapshot = dir.join("1-2.patio-recovery");
    let text = serde_json::json!({"format": "patio-recovery-v1", "saved": 1, "original": "", "project": raw});
    std::fs::write(&snapshot, text.to_string()).unwrap();
    // opened as a file, it keeps the machine without a post, so it cannot export until a machine is chosen
    let file = dir.join("dialect.project.json");
    std::fs::write(&file, raw.to_string()).unwrap();
    let mut b = App::new(None);
    b.open(&file.display().to_string());
    let opened_machine = b.doc.data().machine.clone().expect("a machine copy");
    assert_eq!(opened_machine.post, None);
    assert!(patiocnc_core::machines::old_machine_note(b.doc.data()).is_some());
    let mut a = App::new(None);
    a.perform(Action::Recover(snapshot));
    assert_eq!(a.ui.error, None);
    let recovered = a.doc.data().machine.clone().expect("a machine copy");
    // characterization: current behaviour, see `recovery::read`, which reads the embedded project as a `ProjectFile` and loads its
    // re-serialized text: the old `job.post` is gone before `load_project` looks for it (P05), the project arrives without a
    // machine, and `reset_after_load` gives it the default machine (GRBL here), with no note. Opened as a file, the same project
    // cannot export until a machine is chosen; recovered, it exports as GRBL. Snapshots this version writes hold loaded projects,
    // so only a hand-made snapshot or one written by a version that kept `job.post` in memory reaches this.
    assert_eq!(recovered.post.as_deref(), Some("builtin:grbl"));
    assert!(patiocnc_core::machines::old_machine_note(a.doc.data()).is_none());
    a.ui.recovery.clear();
    drop(a);
    let _ = std::fs::remove_dir_all(dir);
}

/// `d` without the cutters no operation uses (the library's, copied in by `reset_after_load` with each app's own ids).
fn same_but_library_cutters(
    d: &patiocnc_core::model::ProjectData,
) -> patiocnc_core::model::ProjectData {
    let mut d = d.clone();
    let used: Vec<String> = d.ops.iter().map(|o| o.p.tool.clone()).collect();
    d.tools.retain(|t| used.contains(&t.id));
    d
}

/// The config notes about `file`. `prefs::take_notes` empties the one process-wide list, so only this module's single notes test
/// calls it; other tests' notes are dropped.
fn notes_about(file: &std::path::Path) -> Vec<String> {
    let name = file.display().to_string();
    crate::prefs::take_notes()
        .into_iter()
        .filter(|n| n.contains(&name))
        .collect()
}

#[test]
fn g9_g10_an_unreadable_settings_or_tool_library_file_is_kept_and_reported() {
    let cfg = crate::toolmgr::config_dir().unwrap();
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();

    // G9: one preset that is not a valid operation
    let settings = cfg.join("settings.json");
    let text = r#"{"update_check":true,"recent":["/a/b.patio"],"operation_presets":[{"name":"Laser","params":{"type":"laser"},"tools":[]}]}"#;
    std::fs::write(&settings, text).unwrap();
    let s = crate::prefs::load();
    // characterization: current behaviour, see `prefs::load` (one `serde_json::from_str` of the whole file): one invalid preset
    // makes the whole settings file unreadable, so the other settings (here the update check and the recent files) fall back to
    // the defaults with it; the file is kept aside whole and the note says where.
    assert_eq!(s, crate::prefs::Settings::default());
    let kept = cfg.join("settings.json.unreadable");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
    assert!(!settings.exists(), "moved, not copied");
    let notes = notes_about(&settings);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains(&kept.display().to_string()), "{notes:?}");

    // G10: a malformed tool library store
    let libs = crate::toolmgr::libs_path().unwrap();
    std::fs::write(&libs, "{ broken").unwrap();
    let loaded = crate::toolmgr::load_tool_libs();
    // the default library (its ids are new each time, so the names are compared)
    let names = |l: &patiocnc_core::toollib::ToolLibs| -> Vec<(String, Vec<String>)> {
        l.libs
            .iter()
            .map(|lib| {
                (
                    lib.name.clone(),
                    lib.tools.iter().map(|t| t.name.clone()).collect(),
                )
            })
            .collect()
    };
    assert_eq!(
        names(&loaded),
        names(&patiocnc_core::toollib::ToolLibs::default())
    );
    let kept = cfg.join("tool-libraries.json.unreadable");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ broken");
    let notes = notes_about(&libs);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains(&kept.display().to_string()), "{notes:?}");

    // a second unreadable copy does not overwrite the first
    std::fs::write(&libs, "{ broken again").unwrap();
    crate::toolmgr::load_tool_libs();
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{ broken");
    assert_eq!(
        std::fs::read_to_string(cfg.join("tool-libraries.json.unreadable-2")).unwrap(),
        "{ broken again"
    );
    notes_about(&libs);

    // when it cannot be kept aside, the file stays where it is and the note says that the next save replaces it. A failing rename
    // and copy cannot be made portably (permissions do not bind root), so this takes the other way to the same report: every name
    // `persist::set_aside` would keep it under is taken.
    std::fs::write(&libs, "{ broken a third time").unwrap();
    for n in 3..1000 {
        std::fs::write(cfg.join(format!("tool-libraries.json.unreadable-{n}")), "").unwrap();
    }
    crate::toolmgr::load_tool_libs();
    assert_eq!(
        std::fs::read_to_string(&libs).unwrap(),
        "{ broken a third time"
    );
    let notes = notes_about(&libs);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("nor kept aside"), "{notes:?}");
    let _ = std::fs::remove_dir_all(&cfg);
}
