//! Saving and opening projects, and the names of their files.
mod project_extension_tests {
    use super::super::*;
    use patiocnc_core::{load_project, save_project};
    #[test]
    fn new_project_extension_and_older_file_names_round_trip() {
        for name in [
            "design",
            "design.json",
            "design.putiacnc",
            "design.putia",
            "design.patio",
        ] {
            assert_eq!(
                project_save_path(name.into()),
                std::path::PathBuf::from("design.patio")
            );
        }
        assert_eq!(
            project_save_path("design.PATIO".into()),
            std::path::PathBuf::from("design.PATIO")
        );
        let text = include_str!("../../../../tests/data/outside_holes.project.json");
        let p = load_project(text).unwrap();
        assert_eq!(
            load_project(&save_project(&p).unwrap()).unwrap().data.loops,
            p.data.loops
        );
    }
}

mod saved_project_tests {
    use super::super::*;
    use patiocnc_core::{load_project, save_project};

    #[test]
    fn save_writes_core_s_wire_text_named_after_the_file() {
        // the bytes the app wrote before the save adapter moved to core: `save_project(&project_for_save(file, stem))`
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../../tests/data/rack_two_tools.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let dir = std::env::temp_dir().join(format!("patio-save-wire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Rack 2.patio");
        a.doc.set_path(path.display().to_string());
        a.save();
        let want = save_project(&patiocnc_core::project_for_save(a.doc.file(), "Rack 2")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), want);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_writes_patio_and_older_file_names_still_open() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../../tests/data/two_ops_toolchange.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-save-{unique}"));
        a.finish_dialog(DlgKind::SaveAs, path.clone());
        let saved = path.with_extension("patio");
        assert_eq!(std::path::Path::new(a.doc.path()), saved);
        assert_eq!(a.file_name(), format!("patio-save-{unique}.patio"));
        assert!(!a.doc.dirty());
        let mut reopened = App::new(None);
        reopened.open(saved.to_str().unwrap());
        assert_eq!(reopened.doc.data().loops, a.doc.data().loops);
        assert_eq!(reopened.doc.data().ops, a.doc.data().ops);
        // a `.json` project keeps its name on Save (PutiaCNC's `.putia`/`.putiacnc` do not: see the test below)
        let older = path.with_extension("json");
        std::fs::copy(&saved, &older).unwrap();
        reopened.perform(Action::Open(older.to_str().unwrap().to_string()));
        assert_eq!(reopened.doc.data().loops, a.doc.data().loops);
        assert_eq!(reopened.doc.data().ops, a.doc.data().ops);
        reopened.save();
        assert_eq!(
            std::path::Path::new(reopened.doc.path()),
            older,
            "Save preserves the existing file name"
        );
        load_project(&std::fs::read_to_string(&older).unwrap()).unwrap();
        std::fs::remove_file(older).unwrap();
        std::fs::remove_file(saved).unwrap();
    }

    /// compat(L-PUTIA-01): a project PutiaCNC saved opens with its drawing and operations, says so, and Save never writes into it.
    #[test]
    fn a_putiacnc_project_opens_and_save_does_not_overwrite_it() {
        let fixture = include_str!("../../../../tests/fixtures/putiacnc/two_ops_toolchange.putia");
        let twin = load_project(include_str!(
            "../../../../tests/data/two_ops_toolchange.project.json"
        ))
        .unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for extension in ["putia", "putiacnc"] {
            let old = std::env::temp_dir().join(format!("patio-legacy-{unique}.{extension}"));
            std::fs::write(&old, fixture).unwrap();
            let mut a = App::new(None);
            a.open(old.to_str().unwrap());
            assert_eq!(a.doc.data().loops, twin.data.loops);
            assert_eq!(a.doc.data().ops, twin.data.ops);
            assert!(
                a.ui.error
                    .as_deref()
                    .is_some_and(|m| m.contains("PutiaCNC")),
                "{:?}",
                a.ui.error
            );
            assert!(!a.save_in_place(a.doc.path()));
            assert!(
                a.save_in_place("/a/b.patio")
                    && a.save_in_place("/a/b.json")
                    && !a.save_in_place("")
            );
            // what Save As writes carries the current tag only
            assert!(save_project(a.doc.file())
                .unwrap()
                .contains(r#""app":"patio-cnc""#));
            assert_eq!(std::fs::read_to_string(&old).unwrap(), fixture);
            std::fs::remove_file(old).unwrap();
        }
    }

    /// The same when the file is named `.json`, as PutiaCNC's first projects were: by its name alone it was saved over.
    #[test]
    fn a_putiacnc_project_named_json_is_not_overwritten_either() {
        let dir = std::env::temp_dir().join(format!("patio-putia-json-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("sign.json");
        let fixture = include_str!("../../../../tests/fixtures/putiacnc/two_ops_toolchange.putia");
        std::fs::write(&old, fixture).unwrap();
        let mut a = App::new(None);
        a.open(old.to_str().unwrap());
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.contains("PutiaCNC"), "{said}");
        a.edit(None, |d| d.stock.w += 10.0);
        a.save();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), fixture);
        assert!(a.doc.dirty(), "it still needs a name");
        // under a name of its own, Save writes there from then on
        a.ui.dlg = None;
        let new = dir.join("sign.patio");
        a.finish_dialog(DlgKind::SaveAs, new.clone());
        a.edit(None, |d| d.stock.w += 10.0);
        a.save();
        assert!(!a.doc.dirty() && new.exists());
        // and a project of PatioCNC named `.json` is saved in place
        std::fs::copy(&new, &old).unwrap();
        a.open(old.to_str().unwrap());
        assert_eq!(a.ui.error, None);
        assert!(a.save_in_place(a.doc.path()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// *Save as* gives the name its `.patio` after the dialog asked about the file that was typed: another project was replaced unasked.
    #[test]
    fn save_as_does_not_replace_a_project_it_did_not_ask_about() {
        let dir = std::env::temp_dir().join(format!("patio-save-as-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("sign.patio");
        std::fs::write(&there, "another project").unwrap();
        for typed in ["sign", "sign.json"] {
            let refused = confirmed_save_path(dir.join(typed)).unwrap_err();
            assert!(refused.contains("sign.patio"), "{refused}");
        }
        assert_eq!(confirmed_save_path(there.clone()), Ok(there));
        assert_eq!(
            confirmed_save_path(dir.join("new")),
            Ok(dir.join("new.patio"))
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What the start had to say stays beside the reason a project does not open, and the refused file stays in the recent files.
    #[test]
    fn a_refused_project_keeps_the_messages_before_it_and_its_place_in_the_recent_files() {
        let dir = std::env::temp_dir().join(format!("patio-refused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join("old.patio").display().to_string();
        std::fs::write(&old, r#"{"app":"patio-cnc","v":3,"name":"x","data":{}}"#).unwrap();
        let gone = dir.join("gone.patio").display().to_string();
        let mut a = App::new(None);
        a.ui.prefs.recent = vec![old.clone(), gone.clone()];
        a.say_too(Level::Warning, "One machine was left out.");
        a.open_argument(&old);
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(said.starts_with("One machine was left out. "), "{said}");
        assert!(said.contains("earlier version"), "{said}");
        a.open(&gone);
        let said = a.ui.error.clone().unwrap_or_default();
        assert!(!said.contains("machine was left out"), "{said}");
        assert_eq!(a.ui.prefs.recent, [old]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saved_project_omits_gcode_and_older_files_with_gcode_still_open() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        a.start_generation();
        a.finish_generation();
        assert!(a.tp.state.output.is_some());
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-no-gcode-{unique}.patio"));
        a.doc.set_path(path.display().to_string());
        a.save();
        let json = std::fs::read_to_string(&path).unwrap();
        let val: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(
            val["data"].get("gcode").is_none(),
            "saved project must not embed a gcode key"
        );
        // An older project file that still carries a "gcode" key opens without error.
        let mut legacy = val;
        legacy["data"]["gcode"] = serde_json::Value::String("G0 X10 Y10\nM2".into());
        let loaded = load_project(&serde_json::to_string(&legacy).unwrap()).unwrap();
        assert_eq!(loaded.data.loops, a.doc.data().loops);
        assert_eq!(loaded.data.ops, a.doc.data().ops);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn save_after_edit_returns_immediately_without_waiting_for_generation() {
        let mut a = App::new(None);
        a.doc.replace(
            load_project(include_str!(
                "../../../../tests/data/outside_holes.project.json"
            ))
            .unwrap(),
            String::new(),
        );
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("patio-fast-save-{unique}.patio"));
        a.doc.set_path(path.display().to_string());
        // Attach a pending generation job that never completes; Save must not block on it.
        let (_tx, pending) = crate::jobs::Job::pending();
        a.tp.jobs.gen_job = Some(pending);
        a.edit(None, |d| {
            d.stock.t += 3.0;
        });
        a.after_doc_edit();
        assert!(a.gen_stale());
        a.save();
        assert!(!a.doc.dirty(), "Save succeeded immediately");
        assert!(
            a.gen_stale(),
            "Save did not wait for or consume the running generation"
        );
        let reopened = load_project(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reopened.data.stock.t, a.doc.data().stock.t);
        std::fs::remove_file(path).unwrap();
    }
}

mod project_name_tests {
    use super::super::*;
    use patiocnc_core::load_project;
    #[test]
    fn save_as_switches_to_the_new_filename_and_save_writes_there() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("patio-save-as-{unique}"));
        std::fs::create_dir(&dir).unwrap();
        let original = dir.join("Garden sign.project.json");
        let legacy = include_str!("../../../../tests/data/two_ops_toolchange.project.json");
        std::fs::write(&original, legacy).unwrap();

        let mut a = App::new(None);
        assert_eq!(a.file_name(), tr("Untitled"));
        a.perform(Action::Open(original.display().to_string()));
        assert_eq!(a.file_name(), "Garden sign.project.json");

        let copy = dir.join("Sign for Anna.patio");
        a.finish_dialog(DlgKind::SaveAs, dir.join("Sign for Anna"));
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        assert_eq!(a.file_stem("output"), "Sign for Anna");
        assert!(!a.doc.dirty());
        a.edit(None, |d| d.stock.t += 2.0);
        a.save();
        let saved = load_project(&std::fs::read_to_string(&copy).unwrap()).unwrap();
        assert_eq!(saved.name, "Sign for Anna");
        assert_eq!(saved.data.stock.t, a.doc.data().stock.t);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), legacy);

        a.edit(None, |d| d.stock.t += 2.0);
        a.finish_dialog(DlgKind::SaveAs, dir.join("missing").join("New name"));
        assert!(a.doc.dirty());
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        assert!(a.ui.error.is_some());
        a.perform(Action::Open(
            dir.join("missing.patio").display().to_string(),
        ));
        assert_eq!(a.file_name(), "Sign for Anna.patio");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening_legacy_tab_anchors_shows_warning_and_normalized_saved_data() {
        let mut a = App::new(None);
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/data/old_tab_anchors.project.json");
        a.open(&path.display().to_string());
        assert_eq!(
            a.ui.banner_level.as_ref().map(|(l, _)| *l),
            Some(Level::Warning)
        );
        assert!(
            a.ui.error
                .as_deref()
                .is_some_and(|e| e.contains("Outer profile")),
            "expected warning banner naming Outer profile, got: {:?}",
            a.ui.error
        );
        // the banner is the note the file's text gives, word for word (the load report says the same as before it existed)
        let text = std::fs::read_to_string(&path).unwrap();
        let said = a.ui.error.clone().unwrap_or_default();
        assert_eq!(
            said.split_once(" This project was saved by PutiaCNC.")
                .map(|(note, _)| note.to_string()),
            patiocnc_core::machines::old_tab_note(&text),
            "banner text"
        );
        let saved = a.doc.saved_data().expect("saved_data set on open");
        assert!(
            patiocnc_core::changes::diff(saved, a.doc.data()).is_empty(),
            "saved_data taken after normalize must report no changes on a freshly opened file"
        );
    }
}
