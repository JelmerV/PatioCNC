use super::*;

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patiocnc-backup-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn bundle() -> Bundle {
    let mut b = Bundle::new();
    b.put(MANIFEST, &Manifest::now("0.8.0").to_json());
    b.put(SETTINGS, r#"{"update_check":true}"#);
    b.put(TOOL_LIBS, &crate::toollib::ToolLibs::default().to_json());
    b.put(
        "machines/index.json",
        r#"{"v":2,"def":"m1","order":["shop"]}"#,
    );
    b.put(
        "machines/shop/machine.json",
        &crate::machines::machine_json(&crate::model::Machine {
            id: "m1".into(),
            name: "Shop".into(),
            ..Default::default()
        }),
    );
    b
}

#[test]
fn rejects_special_machine_folder_names() {
    for name in [".", "..", ".deleted", "CON", "LPT1.foo", "shop."] {
        assert!(
            setup_path(&format!("machines/{name}/machine.json")).is_none(),
            "{name}"
        );
    }
}

#[test]
fn refuses_malformed_components_before_replacing_settings() {
    let dir = temp("malformed");
    std::fs::write(dir.join(SETTINGS), "{}").unwrap();
    let mut b = bundle();
    b.put(WORKSPACES, "[]");
    assert!(restore(&b, &dir).is_err());
    assert_eq!(std::fs::read_to_string(dir.join(SETTINGS)).unwrap(), "{}");
}

#[test]
fn export_refuses_too_many_entries() {
    let mut b = bundle();
    for i in 0..MAX_ENTRIES {
        b.put(&format!("machines/m{i}/machine.json"), "{}");
    }
    assert!(b.to_zip().is_err());
}

#[test]
fn a_bundle_survives_a_zip_round_trip() {
    let b = bundle();
    let zip = b.to_zip().unwrap();
    let back = Bundle::from_zip(&zip).unwrap();
    assert_eq!(back.files, b.files);
    assert_eq!(
        back.to_zip().unwrap(),
        zip,
        "the same bundle gives the same bytes"
    );
    assert_eq!(back.manifest().unwrap().app, APP);
    assert_eq!(back.manifest().unwrap().v, V);
}

#[test]
fn a_path_outside_the_config_folder_is_refused() {
    for name in [
        "../evil",
        "/etc/passwd",
        "a\\..\\b",
        "C:/evil",
        "machines/../../evil",
        "machines/shop/../../../evil",
    ] {
        assert!(
            setup_path(name).is_none(),
            "{name} must not be a path of a setup"
        );
    }
    // the whole file is refused, not just the one entry
    let mut b = bundle();
    b.files.insert("../evil".into(), "x".into());
    let zip = b.encode_zip().unwrap();
    assert!(
        Bundle::from_zip(&zip).is_err(),
        "a file with a path outside the config folder is refused as a whole"
    );
}

#[test]
fn an_unknown_name_is_refused() {
    for name in [
        "notes.txt",
        "machines/shop/other.toml",
        "machines/shop/machine.json.bak",
        "settings2.json",
        "machines//machine.json",
    ] {
        assert!(
            setup_path(name).is_none(),
            "{name} must not be a path of a setup"
        );
    }
    for name in [
        MANIFEST,
        SETTINGS,
        TOOL_LIBS,
        WORKSPACES,
        "machines/index.json",
        "machines/shop/machine.json",
        "machines/shop/post.toml",
        "machines/shop/post.rhai",
    ] {
        assert!(
            setup_path(name).is_some(),
            "{name} must be a path of a setup"
        );
    }
}

#[test]
fn a_file_that_is_not_a_setup_backup_is_refused() {
    assert!(Bundle::from_zip(b"not a zip").is_err());
    // a zip without a manifest
    let mut b = Bundle::new();
    b.put(SETTINGS, "{}");
    assert!(Bundle::from_zip(&b.encode_zip().unwrap()).is_err());
    // another app's file
    let mut b = Bundle::new();
    b.put(
        MANIFEST,
        r#"{"app":"something-else","v":1,"created":0,"app_version":"0.8.0"}"#,
    );
    assert!(Bundle::from_zip(&b.encode_zip().unwrap()).is_err());
    // a newer version
    let mut b = Bundle::new();
    b.put(
        MANIFEST,
        r#"{"app":"patiocnc-setup","v":99,"created":0,"app_version":"9.9.9"}"#,
    );
    assert!(Bundle::from_zip(&b.encode_zip().unwrap()).is_err());
}

#[test]
fn too_many_entries_are_refused() {
    let mut b = Bundle::new();
    b.put(MANIFEST, &Manifest::now("0.8.0").to_json());
    for i in 0..(MAX_ENTRIES + 5) {
        b.put(&format!("machines/m{i}/machine.json"), "{}");
    }
    assert!(Bundle::from_zip(&b.encode_zip().unwrap()).is_err());
}

#[test]
fn collect_reads_the_setup_and_leaves_the_rest_out() {
    let dir = temp("collect");
    std::fs::write(dir.join(SETTINGS), r#"{"update_check":true}"#).unwrap();
    std::fs::write(dir.join(TOOL_LIBS), r#"{"app":"patio-cnc-toollibs"}"#).unwrap();
    std::fs::write(dir.join(WORKSPACES), r#"{"projects":{}}"#).unwrap();
    std::fs::create_dir_all(dir.join("machines/shop")).unwrap();
    std::fs::write(dir.join("machines/index.json"), r#"{"v":2}"#).unwrap();
    std::fs::write(dir.join("machines/shop/machine.json"), r#"{"id":"m1"}"#).unwrap();
    std::fs::write(dir.join("machines/shop/post.toml"), "[post]\n").unwrap();
    // not part of the setup
    std::fs::create_dir_all(dir.join("recovery")).unwrap();
    std::fs::write(dir.join("recovery/x.patio-recovery"), "x").unwrap();
    std::fs::write(dir.join("crash-1.txt"), "x").unwrap();
    std::fs::write(dir.join("last-crash.txt"), "x").unwrap();
    std::fs::create_dir_all(dir.join("machines/.deleted/old")).unwrap();
    std::fs::write(dir.join("machines/.deleted/old/machine.json"), "{}").unwrap();

    let b = collect(&dir).unwrap();
    assert!(b.has(SETTINGS) && b.has(TOOL_LIBS) && b.has(WORKSPACES));
    assert!(
        b.has("machines/index.json")
            && b.has("machines/shop/machine.json")
            && b.has("machines/shop/post.toml")
    );
    assert!(
        !b.files
            .keys()
            .any(|k| k.contains("recovery") || k.contains("crash") || k.contains(".deleted")),
        "{:?}",
        b.files.keys()
    );
    assert_eq!(b.files.len(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restore_writes_the_parts_and_keeps_the_old_ones_aside() {
    let dir = temp("restore");
    std::fs::write(dir.join(SETTINGS), r#"{"old":true}"#).unwrap();
    std::fs::create_dir_all(dir.join("machines/old")).unwrap();
    std::fs::write(dir.join("machines/old/machine.json"), r#"{"id":"old"}"#).unwrap();

    let b = bundle();
    let r = restore(&b, &dir).unwrap();
    assert!(r.written.iter().any(|p| p.ends_with("settings.json")));
    assert_eq!(
        std::fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        r#"{"update_check":true}"#
    );
    // the old settings are still there, next to the new ones
    let aside = r
        .kept
        .iter()
        .find(|p| p.ends_with(SETTINGS))
        .expect("the old settings are kept aside");
    assert_eq!(std::fs::read_to_string(aside).unwrap(), r#"{"old":true}"#);
    // the old machine folder is kept as a whole
    assert!(
        r.kept
            .iter()
            .any(|p| p.contains("setup-replaced-") && p.ends_with(MACHINES)),
        "{:?}",
        r.kept
    );
    assert!(dir.join("machines/shop/machine.json").is_file());
    // nothing is deleted
    let kept = std::fs::read_to_string(
        r.recovery_dir
            .unwrap()
            .join("previous/machines/old/machine.json"),
    )
    .unwrap();
    assert_eq!(kept, r#"{"id":"old"}"#);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restore_into_an_empty_folder_works() {
    let dir = temp("empty");
    let r = restore(&bundle(), &dir).unwrap();
    assert!(
        r.kept.is_empty(),
        "nothing was there to keep aside: {:?}",
        r.kept
    );
    assert!(dir.join(SETTINGS).is_file() && dir.join("machines/shop/machine.json").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bundle_that_is_not_ours_is_refused_before_anything_is_written() {
    let dir = temp("refuse");
    std::fs::write(dir.join(SETTINGS), "keep me").unwrap();
    let mut b = Bundle::new();
    b.put(SETTINGS, "new");
    assert!(
        restore(&b, &dir).is_err(),
        "a bundle without a manifest is refused"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "keep me",
        "nothing was written"
    );
    let mut b = Bundle::new();
    b.put(MANIFEST, &Manifest::now("0.8.0").to_json());
    b.put("../evil", "x");
    assert!(
        restore(&b, &dir).is_err(),
        "a bundle with a bad path is refused"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "keep me",
        "nothing was written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rejects_every_malformed_core_component() {
    for (name, value) in [
        (SETTINGS, "[]"),
        (TOOL_LIBS, r#"{"app":"other"}"#),
        (
            TOOL_LIBS,
            r#"{"app":"patio-cnc-toollibs","v":1,"cur":"missing","libs":[]}"#,
        ),
        (WORKSPACES, r#"{"projects":false}"#),
        (MACHINE_INDEX, r#"{"v":2,"order":["missing"]}"#),
        ("machines/shop/machine.json", "{"),
        ("machines/shop/post.toml", "[post]"),
        ("machines/shop/post.rhai", "fn {"),
    ] {
        let mut candidate = bundle();
        candidate.put(name, value);
        assert!(candidate.to_zip().is_err(), "{name}");
        assert!(
            Bundle::from_zip(&candidate.encode_zip().unwrap()).is_err(),
            "{name}"
        );
    }
}

#[test]
fn refuses_zip_entries_that_collide_or_are_not_regular_files() {
    use std::io::Write;
    let opts = zip::write::SimpleFileOptions::default();
    for name in [
        "./settings.json",
        "machines/./machine.json",
        "machines/SHOP/post.toml",
        "machines/index.json/machine.json",
    ] {
        let mut b = bundle();
        b.put(name, "{}");
        assert!(b.to_zip().is_err(), "{name}");
        assert!(
            Bundle::from_zip(&b.encode_zip().unwrap()).is_err(),
            "{name}"
        );
    }
    let mut b = bundle();
    b.put("settings.jsox", "{}");
    let mut bytes = b.encode_zip().unwrap();
    for offset in 0..bytes.len() {
        if bytes[offset..].starts_with(b"settings.jsox") {
            bytes[offset..offset + SETTINGS.len()].copy_from_slice(SETTINGS.as_bytes());
        }
    }
    assert!(Bundle::from_zip(&bytes).unwrap_err().contains("duplicate"));

    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.add_directory("../unexpected/", opts).unwrap();
    assert!(Bundle::from_zip(&zip.finish().unwrap().into_inner())
        .unwrap_err()
        .contains("regular file"));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.add_symlink(SETTINGS, "target", opts).unwrap();
    zip.start_file(MANIFEST, opts).unwrap();
    zip.write_all(Manifest::now("0.8.0").to_json().as_bytes())
        .unwrap();
    assert!(Bundle::from_zip(&zip.finish().unwrap().into_inner())
        .unwrap_err()
        .contains("regular file"));
}

#[test]
fn aggregate_and_per_file_limits_match_for_import_and_export() {
    let mut b = bundle();
    let limit = MAX_FILE as usize;
    b.put(SETTINGS, &format!("{{}}{}", " ".repeat(limit - 2)));
    assert!(Bundle::from_zip(&b.to_zip().unwrap()).is_ok());
    b.files.get_mut(SETTINGS).unwrap().push(' ');
    assert!(b.to_zip().is_err());
    assert!(Bundle::from_zip(&b.encode_zip().unwrap()).is_err());

    b.put(SETTINGS, "{}");
    let padding = format!("{{}}{}", " ".repeat(limit - 2));
    for n in 0..MAX_TOTAL / MAX_FILE {
        b.put(&format!("machines/extra-{n}/machine.json"), &padding);
    }
    assert!(b.to_zip().unwrap_err().contains("size limit"));
    assert!(Bundle::from_zip(&b.encode_zip().unwrap())
        .unwrap_err()
        .contains("size limit"));
    assert!(Bundle::from_zip(&vec![0; MAX_ARCHIVE as usize + 1])
        .unwrap_err()
        .contains("size limit"));
}

#[test]
fn collection_reports_read_errors_instead_of_skipping_a_component() {
    let dir = temp("read-failure");
    fs::write(dir.join(SETTINGS), "{}").unwrap();
    fs::create_dir(dir.join(TOOL_LIBS)).unwrap();
    assert!(collect(&dir).unwrap_err().contains(TOOL_LIBS));
    fs::remove_dir(dir.join(TOOL_LIBS)).unwrap();
    fs::write(dir.join(TOOL_LIBS), [0xff]).unwrap();
    assert!(collect(&dir).unwrap_err().contains(TOOL_LIBS));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn snapshot_failure_leaves_every_live_file_untouched() {
    let dir = temp("snapshot-failure");
    fs::write(dir.join(SETTINGS), "old settings").unwrap();
    fs::write(dir.join(TOOL_LIBS), "old libraries").unwrap();
    let error = restore_and_load(
        &bundle(),
        &dir,
        |snapshot| {
            fs::create_dir(snapshot.join(TOOL_LIBS)).unwrap();
            stage_file(&snapshot.join(SETTINGS), b"unsaved settings")?;
            stage_file(&snapshot.join(TOOL_LIBS), b"unsaved libraries")
        },
        |_, _| -> Result<(), String> { panic!("the snapshot failed") },
    )
    .unwrap_err();
    assert!(error.contains(TOOL_LIBS));
    assert_eq!(
        fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "old settings"
    );
    assert_eq!(
        fs::read_to_string(dir.join(TOOL_LIBS)).unwrap(),
        "old libraries"
    );
    assert!(!dir.join(JOURNAL).exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rolls_back_all_parts_when_loading_fails() {
    let dir = temp("rollback");
    fs::write(dir.join(SETTINGS), "old settings").unwrap();
    fs::create_dir(dir.join(MACHINES)).unwrap();
    fs::write(dir.join(MACHINES).join("other"), "original machine file").unwrap();
    let b = bundle();
    let error = restore_and_load(
        &b,
        &dir,
        |_| Ok(()),
        |path, _| {
            assert_eq!(
                fs::read_to_string(path.join(SETTINGS)).unwrap(),
                b.get(SETTINGS).unwrap()
            );
            assert!(path.join(TOOL_LIBS).is_file());
            Err::<(), _>("could not load restored setup".into())
        },
    )
    .unwrap_err();
    assert_eq!(error, "could not load restored setup");
    assert_eq!(
        fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "old settings"
    );
    assert_eq!(
        fs::read_to_string(dir.join(MACHINES).join("other")).unwrap(),
        "original machine file"
    );
    assert!(!dir.join(TOOL_LIBS).exists());
    assert!(recover(&dir).unwrap().is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn startup_recovers_an_interrupted_partial_promotion() {
    let dir = temp("interrupted");
    let journal = dir.join(JOURNAL);
    let stage = journal.join(STAGED);
    let previous = journal.join(PREVIOUS);
    fs::create_dir_all(&stage).unwrap();
    fs::create_dir_all(&previous).unwrap();
    fs::write(
        journal.join(PLAN),
        serde_json::to_vec(&[SETTINGS, TOOL_LIBS, WORKSPACES, MACHINES]).unwrap(),
    )
    .unwrap();
    fs::write(previous.join(SETTINGS), "old settings").unwrap();
    fs::write(dir.join(SETTINGS), "installed settings").unwrap();
    fs::write(
        dir.join(TOOL_LIBS),
        "installed libraries with no predecessor",
    )
    .unwrap();
    fs::write(previous.join(WORKSPACES), "old workspaces").unwrap();
    fs::write(stage.join(WORKSPACES), "staged workspaces").unwrap();
    fs::create_dir(stage.join(MACHINES)).unwrap();
    fs::create_dir(dir.join(MACHINES)).unwrap();

    assert!(recover(&dir).unwrap().is_some());
    assert!(recover(&dir).unwrap().is_none());
    assert_eq!(
        fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "old settings"
    );
    assert_eq!(
        fs::read_to_string(dir.join(WORKSPACES)).unwrap(),
        "old workspaces"
    );
    assert!(!dir.join(TOOL_LIBS).exists());
    assert!(dir.join(MACHINES).is_dir());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_blocked_rollback_can_be_retried_without_losing_the_previous_file() {
    let dir = temp("blocked-recovery");
    let journal = dir.join(JOURNAL);
    fs::create_dir_all(journal.join(STAGED)).unwrap();
    fs::create_dir_all(journal.join(PREVIOUS)).unwrap();
    fs::write(journal.join(PLAN), r#"["settings.json"]"#).unwrap();
    fs::write(journal.join(STAGED).join(SETTINGS), "staged").unwrap();
    fs::write(journal.join(PREVIOUS).join(SETTINGS), "previous").unwrap();
    fs::write(dir.join(SETTINGS), "conflicting write").unwrap();
    let error = recover(&dir).unwrap_err();
    assert!(error.contains(JOURNAL) && error.contains("restart"));
    assert_eq!(
        fs::read_to_string(journal.join(PREVIOUS).join(SETTINGS)).unwrap(),
        "previous"
    );

    fs::remove_file(dir.join(SETTINGS)).unwrap();
    assert!(recover(&dir).unwrap().is_some());
    assert_eq!(fs::read_to_string(dir.join(SETTINGS)).unwrap(), "previous");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_components_are_left_alone_even_if_unreadable() {
    let dir = temp("missing");
    fs::create_dir(dir.join(TOOL_LIBS)).unwrap();
    fs::write(dir.join(MACHINES), "leave it alone").unwrap();
    let mut b = Bundle::new();
    b.put(MANIFEST, &Manifest::now("0.8.0").to_json());
    b.put(SETTINGS, "{}");
    restore(&b, &dir).unwrap();
    assert!(dir.join(TOOL_LIBS).is_dir());
    assert_eq!(
        fs::read_to_string(dir.join(MACHINES)).unwrap(),
        "leave it alone"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_manifest_says_what_the_file_is() {
    let m = Manifest::now("1.2.3");
    assert_eq!(m.app, APP);
    assert!(m.created > 1_600_000_000, "the moment of the export");
    let back = Manifest::parse(&m.to_json()).unwrap();
    assert_eq!(back, m);
    assert!(Manifest::parse("{}").is_err());
    assert!(Manifest::parse("not json").is_err());
}

#[test]
fn stage_file_errors_when_path_has_no_parent() {
    for bad in [Path::new("/"), Path::new("settings.json")] {
        let err = stage_file(bad, b"{}").unwrap_err();
        assert!(err.contains("no parent directory"), "{err}");
    }
}

#[test]
fn restore_and_recover_respect_the_restore_lock() {
    let dir = temp("lock");
    fs::write(dir.join(SETTINGS), "live settings").unwrap();
    let guard = restore_lock(&dir).unwrap();

    let err = restore(&bundle(), &dir).unwrap_err();
    assert!(err.contains("could not lock setup restoration"), "{err}");
    assert_eq!(
        fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "live settings"
    );

    let journal = dir.join(JOURNAL);
    fs::create_dir_all(journal.join(STAGED)).unwrap();
    fs::create_dir_all(journal.join(PREVIOUS)).unwrap();
    fs::write(journal.join(PLAN), r#"["settings.json"]"#).unwrap();
    fs::write(journal.join(PREVIOUS).join(SETTINGS), "recovered settings").unwrap();

    let err = recover(&dir).unwrap_err();
    assert!(err.contains("could not lock setup restoration"), "{err}");
    assert!(
        journal.is_dir(),
        "locked recovery must leave the journal intact"
    );

    drop(guard);
    assert!(recover(&dir).unwrap().is_some());
    assert_eq!(
        fs::read_to_string(dir.join(SETTINGS)).unwrap(),
        "recovered settings"
    );
    assert!(restore(&bundle(), &dir).is_ok());
    fs::remove_dir_all(dir).unwrap();
}

/// A machine whose file is refused does not hold back the rest of the setup: it is left out and named, by an export and from a
/// PutiaCNC backup, which may hold a machine without a safe Z.
#[test]
fn a_refused_machine_is_left_out_and_named() {
    let old = r#"{"id":"m2","name":"Old","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"post":"builtin:grbl"}"#;
    let mut b = bundle();
    b.put("machines/old/machine.json", old);
    b.put("machines/old/post.toml", "a post of its own");
    b.put(
        "machines/index.json",
        r#"{"v":2,"def":"m2","order":["old","shop"]}"#,
    );
    // as this version makes it: refused as a whole
    let e = Bundle::from_zip(&b.encode_zip().unwrap()).unwrap_err();
    assert!(
        e.contains("machines/old") && e.contains("no safe height"),
        "{e}"
    );
    let mut own = b.clone();
    own.leave_out_refused_machines();
    let putia = b.get(MANIFEST).unwrap().replace(APP, "putiacnc-setup");
    b.put(MANIFEST, &putia);
    let read = Bundle::from_zip(&b.encode_zip().unwrap()).unwrap();
    for (tag, b) in [("own", own), ("putia", read)] {
        assert_eq!(b.left_out.len(), 1, "{:?}", b.left_out);
        assert!(b.left_out[0].contains("machines/old") && b.left_out[0].contains("no safe height"));
        assert!(!b.files.keys().any(|name| name.starts_with("machines/old")));
        let dir = temp(&format!("refused-{tag}"));
        restore(&b, &dir).unwrap();
        let loaded = crate::machines::Store::load(&dir);
        assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
        let ids: Vec<&str> = (loaded.machines.list.iter())
            .map(|m| m.id.as_str())
            .collect();
        assert_eq!((ids, loaded.machines.def.as_str()), (vec!["m1"], "m1"));
        std::fs::remove_dir_all(dir).unwrap();
    }
    // nothing left of the list: it is not put back
    b.files.retain(|name, _| !name.starts_with("machines/shop"));
    let b = Bundle::from_zip(&b.encode_zip().unwrap()).unwrap();
    assert!(b.left_out.len() == 1 && !b.includes(MACHINES) && b.has(SETTINGS));
}
