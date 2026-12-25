//! The names PutiaCNC used, read as PatioCNC's: the rebrand's compat rules (decisions D2 and D5,
//! rows L-PUTIA-01 to L-PUTIA-07 of `docs/legacy.md`).
//!
//! Every old format tag, file extension and the old config folder are translated here, in one step, when a file is read. The
//! loaders then see only current names, and nothing ever writes an old one. Only names are translated: a file whose *shape* is
//! older than 0.8.0 gets the refusals and notes the current loaders give it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::i18n::tr_f;
use crate::machines::{read_folder, Index, INDEX, MACHINES_DIR, MACHINE_JSON, POST_FILES};
use crate::persist::write_atomic;

/// Old format tags and the current tags they are read as.
const TAGS: [(&str, &str); 5] = [
    ("putia-cnc", "patio-cnc"), // compat(L-PUTIA-01): project files
    ("putia-recovery-v1", "patio-recovery-v1"), // compat(L-PUTIA-02): recovery snapshots
    ("putia-cnc-tools", "patio-cnc-tools"), // compat(L-PUTIA-03): exported tool libraries
    ("putia-cnc-toollibs", "patio-cnc-toollibs"), // compat(L-PUTIA-04): the tool library store
    ("putiacnc-setup", "patiocnc-setup"), // compat(L-PUTIA-06): setup backups
];

/// The current format tag for `tag`: an old PutiaCNC tag becomes PatioCNC's, any other tag is returned as it is.
pub fn current_tag(tag: &str) -> &str {
    TAGS.iter()
        .find(|(old, _)| *old == tag)
        .map_or(tag, |(_, new)| new)
}

/// Project file extensions of PutiaCNC (compat(L-PUTIA-01)). They open; a project opened from one is saved under a new name.
pub const PROJECT_EXTENSIONS: [&str; 2] = ["putia", "putiacnc"];
/// The extension of a PutiaCNC recovery snapshot (compat(L-PUTIA-02)).
pub const RECOVERY_EXTENSION: &str = "putia-recovery";
/// The extension of a machine exported by PutiaCNC (compat(L-PUTIA-05)): the same zip as a `.patiomachine`.
pub const MACHINE_EXTENSION: &str = "putiamachine";
/// The extension of a PutiaCNC setup backup (compat(L-PUTIA-06)).
pub const BACKUP_EXTENSION: &str = "putiabackup";

/// Whether `path` names a PutiaCNC project file by its extension (`.putia`, `.putiacnc`, any case).
pub fn is_project_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PROJECT_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The machine list of a PutiaCNC before 0.8.0, in its config folder. It is not read.
const OLD_LIST: &str = "machines.json";

/// PutiaCNC's config folder on this system (compat(L-PUTIA-07)): `$XDG_CONFIG_HOME/putiacnc`, `~/.config/putiacnc`,
/// `%APPDATA%\PutiaCNC` or `~/Library/Application Support/PutiaCNC`. It may not exist.
pub fn config_dir() -> Option<PathBuf> {
    crate::machines::config_dir_named("putiacnc", "PutiaCNC")
}

/// What [`import_config`] did.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigImport {
    /// The PutiaCNC folder the setup came from (never changed).
    pub from: PathBuf,
    /// What was not imported, and why, one sentence each.
    pub left_out: Vec<String>,
}

/// Imports PutiaCNC's config folder into PatioCNC's the first time PatioCNC starts (decision D5): only when `PATIOCNC_CONFIG_DIR`
/// is not set, PatioCNC's folder does not exist yet and PutiaCNC's does. `None` when there is nothing to do.
pub fn import_config_on_first_start() -> Option<Result<ConfigImport, String>> {
    if std::env::var_os("PATIOCNC_CONFIG_DIR").is_some() {
        return None;
    }
    let new = crate::machines::config_dir()?;
    let old = config_dir()?;
    if new.exists() || !old.is_dir() || old == new {
        return None;
    }
    Some(import_config(&old, &new))
}

/// Writes PatioCNC's config folder `new` from PutiaCNC's folder `old`, which is only read. The files are translated to the current
/// format (their tags and extensions) and written to a hidden folder beside `new`, which is then renamed to `new`, so a half-done
/// import never looks like a setup. Imported: `settings.json`, `workspaces.json`, `tool-libraries.json`, each machine folder that
/// the current loader accepts (with `machines/index.json`) and the recovery snapshots. A file that cannot be read, a machine folder
/// the loader refuses and the machine list of a version before 0.8.0 are left out and named in [`ConfigImport::left_out`].
pub fn import_config(old: &Path, new: &Path) -> Result<ConfigImport, String> {
    let parent = new
        .parent()
        .ok_or_else(|| format!("{}: no parent folder", new.display()))?;
    let name = new
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stage = parent.join(format!(".{name}.import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    let mut left_out = vec![];
    let r = stage_config(old, &stage, &mut left_out).and_then(|()| {
        if new.exists() {
            return Err(format!("{} appeared during the import", new.display()));
        }
        std::fs::rename(&stage, new).map_err(|e| format!("{}: {e}", new.display()))
    });
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&stage);
    }
    r.map(|()| ConfigImport {
        from: old.to_path_buf(),
        left_out,
    })
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    write_atomic(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// A JSON file of `old`, with its format tag (the string under `key`) translated; `None` when it is missing.
fn read_json(old: &Path, file: &str, key: &str) -> Option<Result<String, String>> {
    let path = old.join(file);
    if !path.is_file() {
        return None;
    }
    Some(
        std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let mut v: serde_json::Value =
                    serde_json::from_str(&text).map_err(|e| e.to_string())?;
                if let Some(tag) = v.get(key).and_then(|t| t.as_str()).map(str::to_owned) {
                    v[key] = serde_json::Value::String(current_tag(&tag).to_owned());
                    serde_json::to_string_pretty(&v).map_err(|e| e.to_string())
                } else {
                    Ok(text)
                }
            })
            .map_err(|e| format!("{}: {e}", path.display())),
    )
}

fn stage_config(old: &Path, stage: &Path, left_out: &mut Vec<String>) -> Result<(), String> {
    std::fs::create_dir_all(stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    for (file, key) in [
        ("settings.json", ""),
        ("workspaces.json", ""),
        ("tool-libraries.json", "app"),
    ] {
        match read_json(old, file, key) {
            None => {}
            Some(Ok(text)) => write(&stage.join(file), text.as_bytes())?,
            Some(Err(e)) => left_out.push(tr_f(
                "{file} could not be read ({e}).",
                &[("file", &file), ("e", &e)],
            )),
        }
    }
    // machine folders: only those the current loader reads, with their post files as they are on disk
    let machines = old.join(MACHINES_DIR);
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&machines)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.join(MACHINE_JSON).is_file())
                .filter(|p| {
                    !p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect()
        })
        .unwrap_or_default();
    folders.sort();
    for dir in folders {
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let label = format!("{MACHINES_DIR}/{folder}");
        match read_folder(&dir, &label) {
            Ok(_) => {
                let mut files: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
                for f in std::iter::once(MACHINE_JSON).chain(POST_FILES) {
                    if let Ok(bytes) = std::fs::read(dir.join(f)) {
                        files.insert(f, bytes);
                    }
                }
                for (f, bytes) in files {
                    write(&stage.join(MACHINES_DIR).join(&folder).join(f), &bytes)?;
                }
            }
            Err(e) => left_out.push(tr_f("Machine folder left out: {e}", &[("e", &e)])),
        }
    }
    // compat(L-PUTIA-07): the order of the machines and the default one, in the version PatioCNC writes
    if let Ok(text) = std::fs::read_to_string(machines.join(INDEX)) {
        let index = serde_json::from_str::<Index>(&text).map(|mut index| {
            index.v = index.v.max(Index::V);
            index
        });
        match index.and_then(|index| serde_json::to_string_pretty(&index)) {
            Ok(text) => write(&stage.join(MACHINES_DIR).join(INDEX), text.as_bytes())?,
            Err(e) => left_out.push(tr_f(
                "{file} could not be read ({e}).",
                &[("file", &INDEX), ("e", &e)],
            )),
        }
    }
    if old.join(OLD_LIST).is_file() {
        left_out.push(tr_f(
            "{file} is the machine list of a version before 0.8.0 and is not read.",
            &[("file", &OLD_LIST)],
        ));
    }
    // recovery snapshots of projects that were never saved (compat(L-PUTIA-02))
    let recovery = old.join("recovery");
    let snapshots: Vec<PathBuf> = std::fs::read_dir(&recovery)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == RECOVERY_EXTENSION))
                .collect()
        })
        .unwrap_or_default();
    for path in snapshots {
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match read_json(&recovery, &file, "format") {
            Some(Ok(text)) => {
                let stem = path
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                write(
                    &stage
                        .join("recovery")
                        .join(format!("{stem}.patio-recovery")),
                    text.as_bytes(),
                )?;
            }
            Some(Err(e)) => left_out.push(tr_f(
                "{file} could not be read ({e}).",
                &[("file", &file), ("e", &e)],
            )),
            None => {}
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("patiocnc-legacy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn snapshot(d: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, d: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(base, &p, out);
                } else {
                    let rel = p
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(rel, std::fs::read(&p).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(d, d, &mut out);
        out
    }

    #[test]
    fn old_tags_read_as_current_ones_and_others_pass_through() {
        assert_eq!(current_tag("putia-cnc"), "patio-cnc");
        assert_eq!(current_tag("putia-cnc-tools"), "patio-cnc-tools");
        assert_eq!(current_tag("putia-cnc-toollibs"), "patio-cnc-toollibs");
        assert_eq!(current_tag("putia-recovery-v1"), "patio-recovery-v1");
        assert_eq!(current_tag("putiacnc-setup"), "patiocnc-setup");
        assert_eq!(current_tag("patio-cnc"), "patio-cnc");
        assert_eq!(current_tag("something-else"), "something-else");
        assert!(is_project_path(Path::new("/a/b.putia")));
        assert!(is_project_path(Path::new("b.PUTIACNC")));
        assert!(!is_project_path(Path::new("b.patio")));
        assert!(!is_project_path(Path::new("b.json")));
    }

    /// A PutiaCNC folder (with an upstream machine list from before 0.8.0 and a machine the loader refuses) becomes a PatioCNC folder
    /// with current tags and names; the old folder is byte for byte as it was.
    #[test]
    fn a_putiacnc_config_folder_is_imported_and_left_untouched() {
        let base = temp("import");
        let old = base.join("putiacnc");
        std::fs::create_dir_all(&old).unwrap();
        // a valid machine folder, written by the store itself
        let mut l = crate::machines::Store::load(&old);
        l.store.save(&mut l.machines).unwrap();
        std::fs::create_dir_all(old.join("machines/broken")).unwrap();
        std::fs::write(
            old.join("machines/broken/machine.json"),
            r#"{"id":"b","name":"Old","post":"mach"}"#,
        )
        .unwrap();
        std::fs::write(
            old.join("settings.json"),
            r#"{"recent":["/home/a/sign.putia"]}"#,
        )
        .unwrap();
        std::fs::write(old.join("workspaces.json"), "{not json").unwrap();
        std::fs::write(
            old.join("tool-libraries.json"),
            r#"{"app":"putia-cnc-toollibs","v":1,"cur":"l","libs":[]}"#,
        )
        .unwrap();
        std::fs::write(old.join(OLD_LIST), r#"{"v":1,"list":[]}"#).unwrap();
        // an index of version 1, with the default machine second
        let first = &l.machines.list[0];
        let second = crate::model::Machine {
            id: "second".into(),
            name: "Second".into(),
            ..first.clone()
        };
        std::fs::create_dir_all(old.join("machines/second")).unwrap();
        let json = crate::machines::machine_json(&second);
        std::fs::write(old.join("machines/second/machine.json"), json).unwrap();
        let index = r#"{"v":1,"def":"second","order":["second"]}"#;
        std::fs::write(old.join("machines/index.json"), index).unwrap();
        std::fs::create_dir_all(old.join("recovery")).unwrap();
        std::fs::write(
            old.join("recovery/1-2.putia-recovery"),
            r#"{"format":"putia-recovery-v1","x":1}"#,
        )
        .unwrap();
        let before = snapshot(&old);

        let new = base.join("patiocnc");
        let r = import_config(&old, &new).unwrap();
        assert_eq!(
            snapshot(&old),
            before,
            "the PutiaCNC folder must not change"
        );
        assert_eq!(r.from, old);
        let after = snapshot(&new);
        let text = |f: &str| String::from_utf8(after[f].clone()).unwrap();
        assert_eq!(
            text("settings.json"),
            r#"{"recent":["/home/a/sign.putia"]}"#
        );
        assert!(text("tool-libraries.json").contains(r#""app": "patio-cnc-toollibs""#));
        assert!(text("recovery/1-2.patio-recovery").contains(r#""format": "patio-recovery-v1""#));
        assert!(after
            .keys()
            .any(|k| k.starts_with("machines/") && k.ends_with("/machine.json")));
        assert!(
            !after.keys().any(|k| k.contains("broken")),
            "{:?}",
            after.keys()
        );
        assert!(!after.contains_key(OLD_LIST) && !after.contains_key("workspaces.json"));
        assert_eq!(r.left_out.len(), 3, "{:?}", r.left_out);
        assert!(r.left_out.iter().any(|n| n.contains("broken")));
        assert!(r.left_out.iter().any(|n| n.contains("workspaces.json")));
        assert!(r.left_out.iter().any(|n| n.contains(OLD_LIST)));
        // the imported folder loads cleanly
        let loaded = crate::machines::Store::load(&new);
        assert!(loaded.notes.is_empty(), "{:?}", loaded.notes);
        assert_eq!(loaded.machines.def, "second");
        assert_eq!(loaded.machines.list[0].id, "second");
        assert_eq!(loaded.machines.list.len(), 2);
        // no staging folder is left behind, and a second import refuses to overwrite
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 2);
        assert!(import_config(&old, &new).is_err());
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 2);
    }
}
