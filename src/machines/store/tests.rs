use super::*;
use crate::machines::*;
// ---------- machine folders ----------

/// A fresh, empty folder of its own for one test.
fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("patio-machines-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Every file under `d` with its bytes, by path relative to `d`.
fn snapshot(d: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(d, d, &mut out);
    out
}
const GRBL: &str = include_str!("../../post/builtin/grbl/post.toml");

/// An index of another version, or one that is no index, is kept next to where it was, with a note, before a save writes a new one. The
/// machines are read, as folders the index does not list. Looking at the installed machines changes nothing.
#[test]
fn an_index_of_another_version_is_set_aside_with_a_note() {
    let cfg = temp("old-index");
    let root = cfg.join(MACHINES_DIR);
    for id in ["a", "b"] {
        let m = Machine {
            id: id.into(),
            name: id.into(),
            ..Machine::default()
        };
        std::fs::create_dir_all(root.join(id)).unwrap();
        std::fs::write(root.join(id).join(MACHINE_JSON), machine_json(&m)).unwrap();
    }
    for old in [
        r#"{"v":1,"def":"b","order":["b","a"]}"#,
        r#"{"v":3,"def":"b","order":["b","a"]}"#,
        r#"{"def":"b"}"#,
        "nothing",
    ] {
        std::fs::write(root.join(INDEX), old).unwrap();
        let before = snapshot(&cfg);
        assert_eq!(installed(&cfg).unwrap().list.len(), 2);
        assert_eq!(snapshot(&cfg), before);
        let mut l = Store::load(&cfg);
        assert_eq!(l.machines.list.len(), 2, "{old}");
        assert_eq!(l.machines.def, "a", "{old}");
        let kept = root.join(format!("{INDEX}.unreadable"));
        assert_eq!(l.notes.len(), 1, "{:?}", l.notes);
        assert!(l.notes[0].contains(&kept.display().to_string()));
        l.store.save(&mut l.machines).unwrap();
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), old);
        std::fs::remove_file(&kept).unwrap();
        assert!(Store::load(&cfg).notes.is_empty());
    }
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_machine_folder_with_an_old_post_value_is_left_out_naming_it() {
    let cfg = temp("old-folder");
    let dir = cfg.join("machines/old");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(MACHINE_JSON),
        r#"{"id":"old","name":"Old","rapid":3000,"tsc":1,"x":400,"y":300,"z":80,"post":"grblhal"}"#,
    )
    .unwrap();
    let l = Store::load(&cfg);
    assert!(l.machines.get("old").is_none());
    assert!(
        l.notes
            .iter()
            .any(|n| n.contains("machines/old/machine.json")
                && n.contains("its post \"grblhal\" is not a post")),
        "{:?}",
        l.notes
    );
    // patio-gcode --machine and an import say the same
    assert!(read_folder(&dir, "old")
        .unwrap_err()
        .contains("\"grblhal\""));
    let zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        std::fs::read_to_string(dir.join(MACHINE_JSON)).unwrap(),
    )]))
    .unwrap();
    let mut ms = Machines::default();
    assert!(Store::none()
        .import(&mut ms, &zip, "old")
        .unwrap_err()
        .contains("\"grblhal\""));
    assert!(preview_import(&zip, &ms)
        .unwrap_err()
        .contains("\"grblhal\""));
    assert_eq!(ms.list.len(), 1);
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn folders_are_saved_read_ordered_and_deleted_aside() {
    let cfg = temp("folders");
    let mut l = Store::load(&cfg);
    assert_eq!(l.machines.list.len(), 1, "no list yet: the default machine");
    let first = l.machines.list[0].id.clone();
    let copy = l.machines.add(Some(&first), true);
    // a machine with its own post: its files go into its folder with it
    let mut own = Machine {
        name: "Own".into(),
        post: Some("local".into()),
        ..Machine::default()
    };
    own.id = "own/../x".into();
    own.post_package = Some(PostPackage::new(
        "elsewhere",
        BTreeMap::from([(MANIFEST.to_string(), GRBL.to_string())]),
    ));
    l.machines.list.push(own);
    l.store.save(&mut l.machines).unwrap();
    let own_dir = l.store.folder_of("own/../x").unwrap();
    assert_eq!(
        own_dir.file_name().unwrap(),
        "own_.._x",
        "a safe folder name from any id"
    );
    assert_eq!(
        std::fs::read_to_string(own_dir.join(MANIFEST)).unwrap(),
        GRBL
    );
    assert!(
        !std::fs::read_to_string(own_dir.join(MACHINE_JSON))
            .unwrap()
            .contains("post_package"),
        "the package is beside machine.json, not in it"
    );
    assert_eq!(
        l.machines.list[2].post_package.as_ref().unwrap().folder,
        "machines/own_.._x"
    );
    // the folder's post.toml is where the post is edited: a save never overwrites it
    std::fs::write(own_dir.join(MANIFEST), "edited").unwrap();
    l.store.save(&mut l.machines).unwrap();
    assert_eq!(
        std::fs::read_to_string(own_dir.join(MANIFEST)).unwrap(),
        "edited"
    );
    // read back in the list's order, with the files of the folder
    let back = Store::load(&cfg);
    assert_eq!(
        back.machines
            .list
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>(),
        [first.clone(), copy.clone(), "own/../x".into()]
    );
    assert_eq!(
        back.machines.list[2].post_package.as_ref().unwrap().files[MANIFEST],
        "edited"
    );
    // a folder added by hand comes after the listed ones; one that is not a machine is left out and said
    std::fs::create_dir_all(cfg.join("machines/aaa")).unwrap();
    std::fs::write(
        cfg.join("machines/aaa/machine.json"),
        machine_json(&Machine {
            name: "By hand".into(),
            ..Machine::default()
        }),
    )
    .unwrap();
    std::fs::create_dir_all(cfg.join("machines/bad")).unwrap();
    std::fs::write(cfg.join("machines/bad/machine.json"), "[1, 2]").unwrap();
    let back = Store::load(&cfg);
    assert_eq!(
        back.machines
            .list
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["My CNC machine", "My CNC machine copy", "Own", "By hand"]
    );
    assert_eq!(
        back.machines.list[3].id, "m-aaa",
        "an id from the folder when machine.json has none"
    );
    assert!(
        back.notes
            .iter()
            .any(|n| n.contains("machines/bad/machine.json: not a machine")),
        "{:?}",
        back.notes
    );
    assert_eq!(
        std::fs::read_to_string(cfg.join("machines/bad/machine.json")).unwrap(),
        "[1, 2]",
        "left alone"
    );
    // deleting a machine moves its folder aside, with its post
    let mut l = back;
    l.machines.delete("own/../x").unwrap();
    l.store.save(&mut l.machines).unwrap();
    assert!(!own_dir.exists());
    assert_eq!(
        std::fs::read_to_string(cfg.join("machines/.deleted/own_.._x").join(MANIFEST)).unwrap(),
        "edited"
    );
    assert_eq!(Store::load(&cfg).machines.list.len(), 3);
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_patiomachine_round_trips_with_its_post() {
    let cfg = temp("zip");
    let mut l = Store::load(&cfg);
    let mut m = Machine {
        name: "TX-35".into(),
        post: Some("local".into()),
        rapid: 5000.0,
        ..Machine::default()
    };
    m.id = "tx35".into();
    m.post_props
        .insert("line_numbers".into(), PropValue::Bool(true));
    m.post_package = Some(PostPackage::new(
        "",
        BTreeMap::from([(MANIFEST.to_string(), GRBL.to_string())]),
    ));
    l.machines.list.push(m);
    l.store.save(&mut l.machines).unwrap();
    let zip = export_folder(&l.store.folder_of("tx35").unwrap()).unwrap();
    assert_eq!(
        export_folder(&l.store.folder_of("tx35").unwrap()).unwrap(),
        zip,
        "the same folder, the same bytes"
    );
    // on another computer
    let other = temp("zip-other");
    let mut o = Store::load(&other);
    let r = o
        .store
        .import(&mut o.machines, &zip, "tx35-machine")
        .unwrap();
    assert_eq!(
        (r.id.as_str(), r.folder.as_str(), r.notes.len()),
        ("tx35", "tx35-machine", 0),
        "{r:?}"
    );
    let got = o.machines.get("tx35").unwrap();
    assert_eq!(
        (
            got.name.as_str(),
            got.rapid,
            got.post.as_deref(),
            got.post_props.len()
        ),
        ("TX-35", 5000.0, Some("local"), 1)
    );
    assert_eq!(
        got.post_package.as_ref().unwrap().hash,
        l.machines
            .get("tx35")
            .unwrap()
            .post_package
            .as_ref()
            .unwrap()
            .hash,
        "the same post"
    );
    assert_eq!(
        std::fs::read_to_string(other.join("machines/tx35-machine").join(MANIFEST)).unwrap(),
        GRBL
    );
    // the same G-code with the copy as with the original
    let out = |m: &Machine| {
        let mut d = crate::shapes::blank_project().data;
        d.loops
            .push(crate::shapes::new_rect([5.0, 5.0], [20.0, 15.0], 0.0, None));
        crate::ids::normalize(&mut d);
        let sel = [d.loops[0].id].into_iter().collect();
        crate::shapes::add_operation(&mut d, &sel, crate::opkind::OpKind::Outside);
        apply_to_project(&mut d, m);
        crate::generate(&d, crate::Units::Metric).unwrap().lines
    };
    assert_eq!(out(got), out(l.machines.get("tx35").unwrap()));
    // imported again: the id and the folder are taken, so both are new, and the name gets a number
    let r2 = o
        .store
        .import(&mut o.machines, &zip, "tx35-machine")
        .unwrap();
    assert_ne!(r2.id, "tx35");
    assert_eq!(r2.folder, "tx35-machine-2");
    assert_eq!(o.machines.get(&r2.id).unwrap().name, "TX-35 (2)");
    assert!(
        r2.notes.iter().any(|n| n.contains("same id"))
            && r2.notes.iter().any(|n| n.contains("TX-35 (2)")),
        "{:?}",
        r2.notes
    );
    // and both are there after a restart
    assert_eq!(Store::load(&other).machines.list.len(), 3);
    let _ = std::fs::remove_dir_all(&cfg);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn a_patiomachine_with_a_path_outside_its_folder_imports_nothing() {
    let cfg = temp("evil");
    let mut l = Store::load(&cfg);
    let json = machine_json(&Machine {
        name: "Evil".into(),
        ..Machine::default()
    });
    for bad in [
        "../post.toml",
        "/etc/post.toml",
        "a/../../post.toml",
        "C:/post.toml",
        "..\\post.toml",
    ] {
        let zip = zip_files(&BTreeMap::from([
            (MACHINE_JSON.to_string(), json.clone()),
            (bad.to_string(), "x".to_string()),
        ]))
        .unwrap();
        let e = l.store.import(&mut l.machines, &zip, "evil").unwrap_err();
        assert!(
            e.contains("outside the machine's folder") && e.contains("nothing was imported"),
            "{bad}: {e}"
        );
    }
    assert_eq!(l.machines.list.len(), 1);
    assert!(!cfg.join("machines/evil").exists() && !cfg.join("post.toml").exists());
    // not a zip, no machine.json, a machine.json that is not a machine
    assert!(l
        .store
        .import(&mut l.machines, b"PK nonsense", "x")
        .unwrap_err()
        .contains("not a machine file"));
    let zip = zip_files(&BTreeMap::from([(MANIFEST.to_string(), GRBL.to_string())])).unwrap();
    assert!(l
        .store
        .import(&mut l.machines, &zip, "x")
        .unwrap_err()
        .contains("no machine.json"));
    let zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        "{\"x\": 1}".to_string(),
    )]))
    .unwrap();
    assert!(l
        .store
        .import(&mut l.machines, &zip, "x")
        .unwrap_err()
        .contains("machine.json is not a machine"));
    // all in one folder (a folder zipped by hand) is fine, and other files are left out with a note
    let zip = zip_files(&BTreeMap::from([
        ("shop/machine.json".to_string(), json.clone()),
        ("shop/readme.txt".to_string(), "hi".to_string()),
    ]))
    .unwrap();
    let r = l.store.import(&mut l.machines, &zip, "ignored").unwrap();
    assert_eq!(r.folder, "shop");
    assert!(
        r.notes.iter().any(|n| n.contains("readme.txt left out")),
        "{:?}",
        r.notes
    );
    assert!(!cfg.join("machines/shop/readme.txt").exists());
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_broken_post_is_imported_and_reported_but_not_exported() {
    let cfg = temp("brokenpost");
    let mut l = Store::load(&cfg);
    let mut m = Machine {
        name: "Broken".into(),
        post: Some("local".into()),
        ..Machine::default()
    };
    m.id = "b".into();
    let broken = "[post]\nformat_version = 1\nname = \"B\"\n[caps]\narcs = \"spiral\"\n";
    let zip = zip_files(&BTreeMap::from([
        (MACHINE_JSON.to_string(), machine_json(&m)),
        (MANIFEST.to_string(), broken.to_string()),
    ]))
    .unwrap();
    let r = l.store.import(&mut l.machines, &zip, "broken").unwrap();
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("its post does not load")
                && n.contains("machines/broken/post.toml:5")),
        "{:?}",
        r.notes
    );
    let dir = l.store.folder_of("b").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join(MANIFEST)).unwrap(),
        broken,
        "imported as it is, to be fixed there"
    );
    let e = export_folder(&dir).unwrap_err();
    assert!(
        e.contains("Not exported") && e.contains("post.toml:5"),
        "{e}"
    );
    // the export of the project names the machine and the folder
    let e = crate::post::for_machine(l.machines.get("b").unwrap()).unwrap_err();
    assert!(
        e.contains("machine \"Broken\" (folder machines/broken)"),
        "{e}"
    );
    // no post.toml at all: not exported either
    std::fs::remove_file(dir.join(MANIFEST)).unwrap();
    assert!(export_folder(&dir)
        .unwrap_err()
        .contains("has no post.toml"));
    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_project_copy_that_differs_from_the_installed_post_is_noted() {
    let src = |name: &str| GRBL.replace("name = \"GRBL\"", &format!("name = \"{name}\""));
    let own = |s: &str| {
        let mut m = Machine {
            name: "TX".into(),
            post: Some("local".into()),
            ..Machine::default()
        };
        m.id = "tx".into();
        m.post_package = Some(PostPackage::new(
            "machines/tx",
            BTreeMap::from([(MANIFEST.to_string(), s.to_string())]),
        ));
        m
    };
    let installed = Machines {
        def: "tx".into(),
        list: vec![own(&src("A"))],
    };
    assert_eq!(installed_post_note(&own(&src("A")), &installed), None);
    let n = installed_post_note(&own(&src("B")), &installed).unwrap();
    assert!(
        n.contains("machine \"TX\"")
            && n.contains("machines/tx")
            && n.contains("project's copy is used"),
        "{n}"
    );
    // Selecting a built-in leaves the local files on disk, but it changes the effective post even with an identical hash.
    let mut switched = installed.clone();
    switched.list[0].post = Some("builtin:mach".into());
    let n = installed_post_note(&own(&src("A")), &switched).unwrap();
    assert!(
        n.contains("post builtin:mach, hash none") && n.contains("project's copy is used"),
        "{n}"
    );
    // a built-in post, or a machine that is not installed: nothing to say
    assert_eq!(
        installed_post_note(
            &Machine {
                id: "tx".into(),
                ..Machine::default()
            },
            &installed
        ),
        None
    );
    assert_eq!(
        installed_post_note(
            &Machine {
                id: "other".into(),
                ..own(&src("B"))
            },
            &installed
        ),
        None
    );
    // the project copy carries the package only when the machine uses it
    let mut b = own(&src("A"));
    b.post = Some("builtin:grbl".into());
    assert!(
        project_copy(&b).post_package.is_none() && project_copy(&own("x")).post_package.is_some()
    );
}

/// Patches the uncompressed-size field of every local file header and central directory header
/// matching `target_size` so `f.size()` reports `fake_size` while the deflate stream still
/// decompresses to `target_size` bytes.
fn spoof_zip_uncompressed_size(zip: &mut [u8], target_size: u32, fake_size: u32) -> usize {
    let target = target_size.to_le_bytes();
    let fake = fake_size.to_le_bytes();
    let mut patched = 0;
    for i in 0..zip.len().saturating_sub(28) {
        if &zip[i..i + 4] == b"PK\x03\x04" && zip[i + 22..i + 26] == target {
            zip[i + 22..i + 26].copy_from_slice(&fake);
            patched += 1;
        } else if &zip[i..i + 4] == b"PK\x01\x02" && zip[i + 24..i + 28] == target {
            zip[i + 24..i + 28].copy_from_slice(&fake);
            patched += 1;
        }
    }
    patched
}

#[test]
fn a_patiomachine_at_the_entry_limit_imports_and_one_more_is_refused() {
    let cfg = temp("entry-limit");
    let mut l = Store::load(&cfg);
    l.store.save(&mut l.machines).unwrap();

    let json = machine_json(&Machine {
        id: "at-limit".into(),
        name: "At Limit".into(),
        ..Machine::default()
    });

    // Exactly MAX_ENTRIES (64): machine.json + 63 extra files is accepted.
    let mut at_limit = BTreeMap::from([(MACHINE_JSON.to_string(), json.clone())]);
    for i in 0..(MAX_ENTRIES - 1) {
        at_limit.insert(format!("extra-{i:02}.txt"), "x".into());
    }
    assert_eq!(at_limit.len(), MAX_ENTRIES);
    let zip_ok = zip_files(&at_limit).unwrap();

    let preview = preview_import(&zip_ok, &l.machines).unwrap();
    assert_eq!(preview.name, "At Limit");
    assert_eq!(preview.files, vec![MACHINE_JSON.to_string()]);
    assert_eq!(preview.notes.len(), MAX_ENTRIES - 1);

    let imported = l
        .store
        .import(&mut l.machines, &zip_ok, "at-limit")
        .unwrap();
    assert_eq!(imported.id, "at-limit");
    assert_eq!(imported.notes.len(), MAX_ENTRIES - 1);
    assert!(l.machines.get("at-limit").is_some());

    // MAX_ENTRIES + 1 (65): refused by both preview and import, leaving store and disk unchanged.
    let before_list = l.machines.list.clone();
    let before_disk = snapshot(&cfg);
    let mut over_limit = at_limit;
    over_limit.insert("extra-overflow.txt".into(), "x".into());
    assert_eq!(over_limit.len(), MAX_ENTRIES + 1);
    let zip_over = zip_files(&over_limit).unwrap();

    let err_preview = preview_import(&zip_over, &l.machines).unwrap_err();
    assert!(
        err_preview.contains("not a machine file")
            && err_preview.contains(&format!("{} entries", MAX_ENTRIES + 1)),
        "{err_preview}"
    );
    let err_import = l
        .store
        .import(&mut l.machines, &zip_over, "over-limit")
        .unwrap_err();
    assert!(
        err_import.contains("not a machine file")
            && err_import.contains(&format!("{} entries", MAX_ENTRIES + 1)),
        "{err_import}"
    );
    assert_eq!(l.machines.list, before_list);
    assert_eq!(snapshot(&cfg), before_disk);

    // Directory entries count toward MAX_ENTRIES as well (1 dir + 64 files = 65 entries).
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.add_directory("shop/", opts).unwrap();
    w.start_file("shop/machine.json", opts).unwrap();
    std::io::Write::write_all(&mut w, json.as_bytes()).unwrap();
    for i in 0..(MAX_ENTRIES - 1) {
        w.start_file(format!("shop/extra-{i:02}.txt"), opts)
            .unwrap();
        std::io::Write::write_all(&mut w, b"x").unwrap();
    }
    let zip_with_dir = w.finish().unwrap().into_inner();
    let err_dir = l
        .store
        .import(&mut l.machines, &zip_with_dir, "over-dir")
        .unwrap_err();
    assert!(
        err_dir.contains("not a machine file")
            && err_dir.contains(&format!("{} entries", MAX_ENTRIES + 1)),
        "{err_dir}"
    );
    assert_eq!(l.machines.list, before_list);
    assert_eq!(snapshot(&cfg), before_disk);

    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn a_patiomachine_at_the_file_size_limit_imports_and_one_byte_more_is_refused() {
    let cfg = temp("size-limit");
    let mut l = Store::load(&cfg);
    l.store.save(&mut l.machines).unwrap();

    let base_json = machine_json(&Machine {
        id: "at-size".into(),
        name: "At Size".into(),
        ..Machine::default()
    });
    let max_len = MAX_FILE as usize;
    assert!(base_json.len() < max_len);

    // Exactly MAX_FILE (4 MiB): trailing JSON whitespace pads machine.json to 4 MiB.
    let mut exact_json = base_json.clone();
    exact_json.push_str(&" ".repeat(max_len - base_json.len()));
    assert_eq!(exact_json.len() as u64, MAX_FILE);
    let zip_ok = zip_files(&BTreeMap::from([(MACHINE_JSON.to_string(), exact_json)])).unwrap();

    let preview = preview_import(&zip_ok, &l.machines).unwrap();
    assert_eq!(preview.name, "At Size");
    let imported = l.store.import(&mut l.machines, &zip_ok, "at-size").unwrap();
    assert_eq!(imported.id, "at-size");
    assert!(l.machines.get("at-size").is_some());

    let before_list = l.machines.list.clone();
    let before_disk = snapshot(&cfg);

    // MAX_FILE + 1 (4 MiB + 1 byte) in machine.json is refused.
    let mut oversized_json = base_json.clone();
    oversized_json.push_str(&" ".repeat(max_len + 1 - base_json.len()));
    assert_eq!(oversized_json.len() as u64, MAX_FILE + 1);
    let zip_big_json = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        oversized_json,
    )]))
    .unwrap();
    for res in [
        preview_import(&zip_big_json, &l.machines).map(|_| ()),
        l.store
            .import(&mut l.machines, &zip_big_json, "big-json")
            .map(|_| ()),
    ] {
        let e = res.unwrap_err();
        assert!(
            e.contains("not a machine file") && e.contains("machine.json is too large"),
            "{e}"
        );
    }

    // MAX_FILE + 1 in a non-manifest entry is refused as well.
    let zip_big_post = zip_files(&BTreeMap::from([
        (MACHINE_JSON.to_string(), base_json.clone()),
        (MANIFEST.to_string(), "a".repeat(max_len + 1)),
    ]))
    .unwrap();
    for res in [
        preview_import(&zip_big_post, &l.machines).map(|_| ()),
        l.store
            .import(&mut l.machines, &zip_big_post, "big-post")
            .map(|_| ()),
    ] {
        let e = res.unwrap_err();
        assert!(
            e.contains("not a machine file") && e.contains("post.toml is too large"),
            "{e}"
        );
    }

    // A forged ZIP header claiming a tiny uncompressed size is still caught while streaming.
    let mut zip_spoofed = zip_big_post;
    assert_eq!(
        spoof_zip_uncompressed_size(&mut zip_spoofed, (MAX_FILE + 1) as u32, 16),
        2,
        "local and central headers for the oversized entry should be patched"
    );
    for res in [
        preview_import(&zip_spoofed, &l.machines).map(|_| ()),
        l.store
            .import(&mut l.machines, &zip_spoofed, "spoofed")
            .map(|_| ()),
    ] {
        let e = res.unwrap_err();
        assert!(
            e.contains("not a machine file")
                && (e.contains("post.toml is too large")
                    || e.contains("declared uncompressed size")),
            "{e}"
        );
    }

    assert_eq!(l.machines.list, before_list);
    assert_eq!(snapshot(&cfg), before_disk);

    let _ = std::fs::remove_dir_all(&cfg);
}

/// Builds a deflated ZIP from raw byte entries (allowing non-UTF-8 or empty archives).
fn zip_raw_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, data) in entries {
        w.start_file(*name, opts).unwrap();
        std::io::Write::write_all(&mut w, data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// Flips bytes in the compressed payload of the first entry of a valid ZIP.
fn corrupt_first_zip_payload(zip: &[u8]) -> Vec<u8> {
    let mut bad = zip.to_vec();
    assert_eq!(&bad[0..4], b"PK\x03\x04");
    let compressed_size = u32::from_le_bytes(bad[18..22].try_into().unwrap()) as usize;
    let name_len = u16::from_le_bytes(bad[26..28].try_into().unwrap()) as usize;
    let extra_len = u16::from_le_bytes(bad[28..30].try_into().unwrap()) as usize;
    let start = 30 + name_len + extra_len;
    assert!(compressed_size > 2 && start + compressed_size <= bad.len());
    for b in &mut bad[start..start + compressed_size.min(8)] {
        *b ^= 0xff;
    }
    bad
}

#[test]
fn corrupted_patiomachine_packages_are_refused_without_changing_store() {
    let cfg = temp("corrupt-pkg");
    let mut l = Store::load(&cfg);
    l.store.save(&mut l.machines).unwrap();

    let valid_json = machine_json(&Machine {
        id: "valid".into(),
        name: "Valid".into(),
        ..Machine::default()
    });
    let valid_zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        valid_json.clone(),
    )]))
    .unwrap();

    let truncated_half = valid_zip[..valid_zip.len() / 2].to_vec();
    let truncated_eocd = valid_zip[..valid_zip.len() - 10].to_vec();
    let corrupt_payload = corrupt_first_zip_payload(&valid_zip);
    let non_utf8_machine = zip_raw_entries(&[(MACHINE_JSON, &[0xff, 0xfe, 0x00, 0x80])]);
    let non_utf8_post = zip_raw_entries(&[
        (MACHINE_JSON, valid_json.as_bytes()),
        (MANIFEST, &[0xff, 0xfe, 0xfd]),
    ]);
    let symlink_zip = {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        w.start_file(MACHINE_JSON, opts).unwrap();
        std::io::Write::write_all(&mut w, valid_json.as_bytes()).unwrap();
        w.add_symlink(MANIFEST, "/etc/passwd", opts).unwrap();
        w.finish().unwrap().into_inner()
    };

    let before_list = l.machines.list.clone();
    let before_def = l.machines.def.clone();
    let before_disk = snapshot(&cfg);

    let cases: [(&str, Vec<u8>, &str); 7] = [
        ("empty bytes", Vec::new(), "not a machine file"),
        ("truncated half", truncated_half, "not a machine file"),
        ("truncated eocd", truncated_eocd, "not a machine file"),
        (
            "corrupt deflate payload",
            corrupt_payload,
            "not a machine file",
        ),
        (
            "non-utf8 machine.json",
            non_utf8_machine,
            "machine.json is not text",
        ),
        ("non-utf8 post.toml", non_utf8_post, "post.toml is not text"),
        ("symlink entry", symlink_zip, "outside the machine's folder"),
    ];

    for (label, bytes, expected) in cases {
        let ep = preview_import(&bytes, &l.machines).unwrap_err();
        assert!(ep.contains(expected), "{label} preview: {ep}");

        let ei = l
            .store
            .import(&mut l.machines, &bytes, "corrupt")
            .unwrap_err();
        assert!(ei.contains(expected), "{label} import: {ei}");

        let er = l
            .store
            .import_replacing(&mut l.machines, &bytes, "corrupt")
            .unwrap_err();
        assert!(er.contains(expected), "{label} import_replacing: {er}");

        assert_eq!(l.machines.list, before_list, "{label}");
        assert_eq!(l.machines.def, before_def, "{label}");
        assert_eq!(snapshot(&cfg), before_disk, "{label}");
    }

    let _ = std::fs::remove_dir_all(&cfg);
}

#[test]
fn failed_machine_imports_leave_existing_machines_and_folders_untouched() {
    let cfg = temp("failed-import");
    let mut l = Store::load(&cfg);
    let mut existing = Machine {
        id: "shop".into(),
        name: "Shop".into(),
        post: Some("local".into()),
        rapid: 4200.0,
        ..Machine::default()
    };
    existing.post_package = Some(PostPackage::new(
        "",
        BTreeMap::from([(MANIFEST.to_string(), GRBL.to_string())]),
    ));
    l.machines.list.push(existing);
    l.machines.def = "shop".into();
    l.store.save(&mut l.machines).unwrap();

    let before_list = l.machines.list.clone();
    let before_def = l.machines.def.clone();
    let before_disk = snapshot(&cfg);

    let empty_zip = zip_raw_entries(&[]);
    let dir_only_zip = {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        w.add_directory("shop/", opts).unwrap();
        w.finish().unwrap().into_inner()
    };
    let multi_root_zip = zip_files(&BTreeMap::from([
        (
            "a/machine.json".to_string(),
            machine_json(&Machine {
                id: "shop".into(),
                name: "Split".into(),
                ..Machine::default()
            }),
        ),
        ("b/post.toml".to_string(), GRBL.to_string()),
    ]))
    .unwrap();
    let truncated_json_zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        r#"{"id":"shop","name":"Broken""#.to_string(),
    )]))
    .unwrap();
    let wrong_type_json_zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        "[]".to_string(),
    )]))
    .unwrap();
    let invalid_post_zip = zip_files(&BTreeMap::from([(
        MACHINE_JSON.to_string(),
        r#"{"id":"shop","name":"Shop","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"safe":5,"post":"not-a-post"}"#
            .to_string(),
    )]))
    .unwrap();

    let cases: [(&str, Vec<u8>, &str); 6] = [
        ("empty zip", empty_zip, "no machine.json"),
        ("directory-only zip", dir_only_zip, "no machine.json"),
        ("multi-root zip", multi_root_zip, "no machine.json"),
        (
            "truncated machine.json",
            truncated_json_zip,
            "machine.json is not a machine",
        ),
        (
            "wrong JSON type",
            wrong_type_json_zip,
            "machine.json is not a machine",
        ),
        ("invalid post value", invalid_post_zip, "not-a-post"),
    ];

    for (label, bytes, expected) in cases {
        let ep = preview_import(&bytes, &l.machines).unwrap_err();
        assert!(ep.contains(expected), "{label} preview: {ep}");

        let ei = l.store.import(&mut l.machines, &bytes, "shop").unwrap_err();
        assert!(ei.contains(expected), "{label} import: {ei}");

        let er = l
            .store
            .import_replacing(&mut l.machines, &bytes, "shop")
            .unwrap_err();
        assert!(er.contains(expected), "{label} import_replacing: {er}");

        assert_eq!(l.machines.list, before_list, "{label}");
        assert_eq!(l.machines.def, before_def, "{label}");
        assert_eq!(snapshot(&cfg), before_disk, "{label}");
    }

    // a safe Z that is missing or no height: refused before the old machine is taken away
    for safe in ["", r#","safe":0"#, r#","safe":-3"#] {
        let json = format!(
            r#"{{"id":"shop","name":"Shop","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"post":"builtin:grbl"{safe}}}"#
        );
        let zip = zip_files(&BTreeMap::from([(MACHINE_JSON.to_string(), json)])).unwrap();
        for e in [
            preview_import(&zip, &l.machines).unwrap_err(),
            l.store.import(&mut l.machines, &zip, "shop").unwrap_err(),
            l.store
                .import_replacing(&mut l.machines, &zip, "shop")
                .unwrap_err(),
        ] {
            assert!(e.contains("no safe height"), "{safe}: {e}");
        }
        assert_eq!(l.machines.list, before_list, "{safe}");
    }
    assert_eq!(l.machines.list, before_list);
    assert_eq!(l.machines.def, before_def);
    assert_eq!(snapshot(&cfg), before_disk);
    assert!(!cfg.join("machines/.deleted").exists());

    // Reloading from disk confirms the existing machine and its local post are intact.
    let reloaded = Store::load(&cfg);
    assert_eq!(reloaded.machines.list, before_list);
    assert_eq!(reloaded.machines.def, before_def);

    let _ = std::fs::remove_dir_all(&cfg);
}
