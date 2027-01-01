//! Machine manager decisions: post selection, local post customisation/reload, project-vs-installed comparison, and import preview.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::i18n::{tr, tr_f};
use crate::model::{Machine, PostPackage, ProjectData};
use crate::post::machine::{PostChoice, MANIFEST};

use super::store::{
    folder_label, read_post_files, unzip_folder, Imported, Store, MACHINE_JSON, POST_FILES,
};
use super::{apply_to_project, normalize, Machines};

/// The safe Z a new machine starts with (mm). Never given to a machine that was saved without one: that is refused (`store::no_safe_z`).
pub const DEFAULT_SAFE_Z: f64 = 5.0;

/// Changes a machine's post (`"builtin:<name>"` or `"local"`) and keeps the property values the new post shares (of a kind it accepts,
/// and not its default, which is not stored); the others are dropped, and their names returned. When the new post does not load (a broken
/// post of its own) the values stay as they are: nothing can be said about them.
pub fn set_post(m: &mut Machine, post: &str) -> Vec<String> {
    m.post = Some(post.to_string());
    match crate::post::for_machine(m) {
        Ok(p) => {
            let (kept, dropped) = crate::post::props::carry_over(&m.post_props, &p);
            m.post_props = kept;
            dropped
        }
        Err(_) => vec![],
    }
}

/// Something that stops a machine from exporting, for the Post tab: where (the post's file and line, when known) and what is wrong, with the
/// fix.
#[derive(Debug, Clone, PartialEq)]
pub struct PostIssue {
    pub file: Option<String>,
    pub line: Option<usize>,
    pub message: String,
}

/// What stops a machine from exporting: its post does not load (the load error with its file, line and fix; a missing or changed copy; an
/// unknown built-in), or a property value its post does not accept (the check the export makes). Empty when it can export.
pub fn post_issues(m: &Machine) -> Vec<PostIssue> {
    if crate::post::machine::choice(m.post.as_deref()) == PostChoice::Local {
        if let Some(pkg) = &m.post_package {
            if pkg.files.contains_key(MANIFEST) && crate::post::package_hash(&pkg.files) == pkg.hash
            {
                if let Err(e) = crate::post::machine::load_package(pkg) {
                    return vec![PostIssue {
                        file: Some(e.file),
                        line: e.line,
                        message: e.message,
                    }];
                }
            }
        }
    }
    let post = match crate::post::for_machine(m) {
        Ok(p) => p,
        Err(e) => {
            return vec![PostIssue {
                file: None,
                line: None,
                message: e,
            }]
        }
    };
    m.post_props
        .iter()
        .filter_map(|(k, v)| {
            post.check_prop(k, v).err().map(|p| PostIssue {
                file: None,
                line: None,
                message: tr_f(
                    "Setting {key} = {value}: {problem}",
                    &[
                        ("key", k),
                        ("value", &v.to_string()),
                        ("problem", &p.message()),
                    ],
                ),
            })
        })
        .collect()
}

/// What `Store::customise` did.
#[derive(Debug, Clone, PartialEq)]
pub enum Customised {
    /// The built-in is now the machine's own post; the property values the copy does not take (none: it has the built-in's).
    Done { dropped: Vec<String> },
    /// The machine's folder has a `post.toml` already: nothing was written. Ask whether to replace it, or use it (`Store::use_own_post`).
    Exists,
}

impl Store {
    /// The name of a machine's folder, giving it one first (a `save`) when it has none yet.
    fn folder_for(&mut self, ms: &mut Machines, id: &str) -> Result<(PathBuf, String), String> {
        if self.root.is_none() {
            return Err(tr("PatioCNC has no settings folder on this computer, so a machine has no folder for a post of its own.").into());
        }
        if !self.folders.contains_key(id) {
            self.save(ms)?;
        }
        let f = self
            .folders
            .get(id)
            .cloned()
            .ok_or_else(|| tr("The machine has no folder yet.").to_string())?;
        Ok((
            self.root.as_ref().map(|r| r.join(&f)).unwrap_or_default(),
            f,
        ))
    }

    /// "Customise": the machine's built-in post copied into its folder as a post of its own (`post.toml`), and the machine switched to it
    /// (`"post": "local"`). The copy is the built-in's text, name included, so the G-code stays the same until the file is edited.
    /// `Store::save` never overwrites a `post.toml` (the folder is where the post is edited), so this writes it itself, and replaces one that
    /// is there only with `replace` (else nothing is written: `Customised::Exists`).
    pub fn customise(
        &mut self,
        ms: &mut Machines,
        id: &str,
        replace: bool,
    ) -> Result<Customised, String> {
        let m = ms
            .get(id)
            .ok_or_else(|| tr("No such machine.").to_string())?;
        let PostChoice::Builtin(d) = crate::post::machine::choice(m.post.as_deref()) else {
            return Err(tr("Only a built-in post can be customised: this machine already has a post of its own.").into());
        };
        let (dir, folder) = self.folder_for(ms, id)?;
        let file = dir.join(MANIFEST);
        if file.exists() && !replace {
            return Ok(Customised::Exists);
        }
        crate::persist::write_atomic(&file, d.source().as_bytes())
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let files = read_post_files(&dir)?;
        let m = ms
            .get_mut(id)
            .ok_or_else(|| tr("No such machine.").to_string())?;
        m.post_package = Some(PostPackage::new(&folder_label(&folder), files));
        Ok(Customised::Done {
            dropped: set_post(m, "local"),
        })
    }

    /// "Reload": the post files read again from the machine's folder (after `post.toml` was edited there) onto the list machine; the
    /// project's copy follows through `apply_to_project`. The notes say when a machine that uses its own post has none in its folder.
    pub fn reload(&mut self, ms: &mut Machines, id: &str) -> Result<Vec<String>, String> {
        let (dir, folder) = self.folder_for(ms, id)?;
        let files = read_post_files(&dir)?;
        let m = ms
            .get_mut(id)
            .ok_or_else(|| tr("No such machine.").to_string())?;
        m.post_package = if files.is_empty() {
            None
        } else {
            Some(PostPackage::new(&folder_label(&folder), files))
        };
        let mut notes = vec![];
        if crate::post::machine::choice(m.post.as_deref()) == PostChoice::Local
            && m.post_package
                .as_ref()
                .is_none_or(|p| !p.files.contains_key(MANIFEST))
        {
            notes.push(tr_f("{machine} uses its own post, but {folder} has no {file}: it cannot export until the file is there.", &[("machine", &crate::post::machine::machine_label(m)), ("folder", &folder_label(&folder)), ("file", &MANIFEST)]));
        }
        Ok(notes)
    }

    /// The `post.toml` already in the machine's folder as its post (Customise found one there and the person keeps it): read, and the
    /// machine switched to it. Returns the property values dropped.
    pub fn use_own_post(&mut self, ms: &mut Machines, id: &str) -> Result<Vec<String>, String> {
        self.reload(ms, id)?;
        let m = ms
            .get_mut(id)
            .ok_or_else(|| tr("No such machine.").to_string())?;
        if m.post_package
            .as_ref()
            .is_none_or(|p| !p.files.contains_key(MANIFEST))
        {
            return Err(tr_f(
                "The machine's folder has no {file}.",
                &[("file", &MANIFEST)],
            ));
        }
        Ok(set_post(m, "local"))
    }
}

/// A project's copy of its machine's own post against the installed machine of the same id: the facts the question "Use the machine's
/// current post / Keep the project's post" shows when such a project opens, and that `installed_post_note` says on the command line.
#[derive(Debug, Clone, PartialEq)]
pub struct PostDifference {
    /// The machine's name.
    pub machine: String,
    /// The post in the project's copy: its name (as its manifest says) and the first 12 characters of its hash.
    pub project_post: String,
    pub project_hash: String,
    /// What the installed machine selects (`"local"`, `"builtin:mach"`), the name of that post, its hash (12 characters, empty for a
    /// built-in) and its folder label.
    pub installed_ref: String,
    pub installed_post: String,
    pub installed_hash: String,
    pub installed_folder: String,
    /// What differs, in a few words each: the built-in now selected, the post's name, the lines of each file, the property values.
    pub summary: Vec<String>,
}

/// Lines removed from `a` and added in `b` (a longest common subsequence of the lines; both texts are a few hundred lines).
fn line_changes(a: &str, b: &str) -> (usize, usize) {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    if a.len() * b.len() > 16_000_000 {
        return (
            a.iter().filter(|l| !b.contains(l)).count(),
            b.iter().filter(|l| !a.contains(l)).count(),
        );
    }
    let mut row = vec![0usize; b.len() + 1];
    for x in &a {
        let mut prev = 0;
        for (j, y) in b.iter().enumerate() {
            let keep = row[j + 1];
            row[j + 1] = if x == y {
                prev + 1
            } else {
                row[j + 1].max(row[j])
            };
            prev = keep;
        }
    }
    let common = row[b.len()];
    (a.len() - common, b.len() - common)
}

/// The name a machine's post gives itself, or "?" when it does not load.
fn post_name_of(m: &Machine) -> String {
    crate::post::for_machine(m)
        .map(|p| {
            use crate::post::Post;
            p.name().to_string()
        })
        .unwrap_or_else(|_| "?".into())
}

/// When a project's machine copy has its own post and the installed machine of the same id (in `installed`) selects another post (a
/// built-in, or a post of its own with other files), what differs. `None` when they are the same, when the copy uses a built-in, or when
/// the machine is not installed.
pub fn post_difference(copy: &Machine, installed: &Machines) -> Option<PostDifference> {
    let mine = copy
        .post_package
        .as_ref()
        .filter(|_| crate::post::machine::choice(copy.post.as_deref()) == PostChoice::Local)?;
    let other = installed.get(&copy.id)?;
    let local = crate::post::machine::choice(other.post.as_deref()) == PostChoice::Local;
    // a built-in can have unused post.toml files beside it: their hash does not identify the post the machine uses
    let theirs = other.post_package.as_ref().filter(|_| local);
    if theirs.is_some_and(|p| p.hash == mine.hash) {
        return None;
    }
    let short = |h: &str| -> String { h.chars().take(12).collect() };
    let (project_post, installed_post) = (post_name_of(copy), post_name_of(other));
    let mut summary = vec![];
    match theirs {
        None => summary.push(tr_f(
            "The installed machine now uses the built-in post {name}.",
            &[("name", &installed_post)],
        )),
        Some(p) => {
            if project_post != installed_post {
                summary.push(tr_f(
                    "Post name: {a} in the project, {b} installed.",
                    &[("a", &project_post), ("b", &installed_post)],
                ));
            }
            let names: std::collections::BTreeSet<&String> =
                mine.files.keys().chain(p.files.keys()).collect();
            for f in names {
                match (mine.files.get(f), p.files.get(f)) {
                    (Some(a), Some(b)) if a != b => {
                        let (removed, added) = line_changes(a, b);
                        summary.push(tr_f("{file}: {removed} lines of the project's copy differ from {added} lines of the installed one.", &[("file", f), ("removed", &removed), ("added", &added)]));
                    }
                    (Some(_), None) => {
                        summary.push(tr_f("{file}: only in the project's copy.", &[("file", f)]))
                    }
                    (None, Some(_)) => summary.push(tr_f(
                        "{file}: only in the installed folder.",
                        &[("file", f)],
                    )),
                    _ => {}
                }
            }
        }
    }
    let keys: std::collections::BTreeSet<&String> = copy
        .post_props
        .keys()
        .chain(other.post_props.keys())
        .filter(|k| copy.post_props.get(*k) != other.post_props.get(*k))
        .collect();
    if !keys.is_empty() {
        summary.push(tr_f(
            "Settings that differ: {keys}.",
            &[(
                "keys",
                &keys.into_iter().cloned().collect::<Vec<_>>().join(", "),
            )],
        ));
    }
    Some(PostDifference {
        machine: copy.name.clone(),
        project_post,
        project_hash: short(&mine.hash),
        installed_ref: other.post.clone().unwrap_or_default(),
        installed_post,
        installed_hash: theirs.map(|p| short(&p.hash)).unwrap_or_default(),
        installed_folder: theirs.map(|p| p.folder.clone()).unwrap_or_default(),
        summary,
    })
}

/// Puts machine `m` on a project but keeps the post of the project's own copy `keep` (the post, its property values and its package):
/// "Keep the project's post". Everything else (the tool rack, the safe Z, the rates) is the machine's.
pub fn apply_keeping_post(d: &mut ProjectData, m: &Machine, keep: &Machine) {
    let mut c = m.clone();
    c.post = keep.post.clone();
    c.post_props = keep.post_props.clone();
    c.post_package = keep.post_package.clone();
    apply_to_project(d, &c);
}

/// What a `.patiomachine` holds, read before anything is imported, for the import window: the machine, its post (and whether it loads), its
/// property values and its tool rack, and the machine of the list that has the same id (importing would replace it, if the person says so).
#[derive(Debug, Clone, PartialEq)]
pub struct ImportPreview {
    pub name: String,
    pub id: String,
    /// `"local"` or `"builtin:<name>"`.
    pub post_ref: String,
    /// The post's name when it loads.
    pub post_name: Option<String>,
    /// Why the post does not load (file, line, fix): it is imported as it is, and the machine cannot export until it is fixed.
    pub post_error: Option<String>,
    /// The property values, as `key = value`.
    pub props: Vec<(String, String)>,
    /// The tool rack (tool ids: the window shows the tools' names from the library).
    pub rack: Vec<crate::model::ToolSlot>,
    /// The files that will be imported.
    pub files: Vec<String>,
    /// The name of the machine in the list with the same id.
    pub same_id: Option<String>,
    /// Files left out and the like.
    pub notes: Vec<String>,
}

/// Reads a `.patiomachine` without importing it (the same checks as `Store::import`: a path outside the folder, not a machine, ...).
pub fn preview_import(bytes: &[u8], ms: &Machines) -> Result<ImportPreview, String> {
    let u = unzip_folder(bytes)?;
    let json = u.files.get(MACHINE_JSON).ok_or_else(|| {
        tr_f(
            "This is not a machine file: it has no {file}.",
            &[("file", &MACHINE_JSON)],
        )
    })?;
    let mut m: Machine = serde_json::from_str(json).map_err(|e| {
        tr_f(
            "{file} is not a machine ({e}).",
            &[("file", &MACHINE_JSON), ("e", &e)],
        )
    })?;
    if let Some(e) = crate::post::machine::invalid_post(&m) {
        return Err(e);
    }
    // all that `Store::import` refuses is refused here, before `import_replacing` takes the old machine away
    if let Some(e) = super::store::no_safe_z(&m) {
        return Err(format!("{MACHINE_JSON}: {e}"));
    }
    let id = m.id.clone();
    normalize(&mut m);
    let files: BTreeMap<String, String> = u
        .files
        .iter()
        .filter(|(k, _)| POST_FILES.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    m.post_package = if files.is_empty() {
        None
    } else {
        Some(PostPackage::new("", files))
    };
    let (post_name, post_error) = match crate::post::for_machine(&m) {
        Ok(p) => {
            use crate::post::Post;
            (Some(p.name().to_string()), None)
        }
        Err(e) => (None, Some(e)),
    };
    Ok(ImportPreview {
        name: m.name.clone(),
        id: id.clone(),
        post_ref: m.post.clone().unwrap_or_default(),
        post_name,
        post_error,
        props: m
            .post_props
            .iter()
            .map(|(k, v)| (k.clone(), v.to_string()))
            .collect(),
        rack: m.tool_table.clone(),
        files: u.files.keys().cloned().collect(),
        same_id: if id.trim().is_empty() {
            None
        } else {
            ms.get(&id).map(|o| o.name.clone())
        },
        notes: u.notes,
    })
}

impl Store {
    /// Imports a `.patiomachine` in place of the machine of the list with the same id (the person said so): that machine's folder goes to
    /// `machines/.deleted/` (as a deleted machine's does) and the imported one keeps the id. Without such a machine, a plain `import`.
    pub fn import_replacing(
        &mut self,
        ms: &mut Machines,
        bytes: &[u8],
        name_hint: &str,
    ) -> Result<Imported, String> {
        let p = preview_import(bytes, ms)?;
        if p.same_id.is_some() {
            let def = ms.def == p.id;
            ms.list.retain(|m| m.id != p.id);
            self.save(ms)?;
            let r = self.import(ms, bytes, name_hint)?;
            if def {
                ms.def = r.id.clone();
                self.save(ms)?;
            }
            return Ok(r);
        }
        self.import(ms, bytes, name_hint)
    }
}

#[cfg(test)]
mod tests_4c {
    use super::*;
    use crate::machines::*;
    use std::path::Path;

    fn temp(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("patio-machines4c-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn tx35_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/machines/tx35")
    }
    const GRBL: &str = include_str!("../post/builtin/grbl/post.toml");

    /// No height is made up for a machine: its folder is left alone and its file imports nothing.
    #[test]
    fn a_machine_without_a_safe_z_is_refused() {
        let cfg = temp("safe");
        let dir = cfg.join("machines/old");
        std::fs::create_dir_all(&dir).unwrap();
        for safe in ["", r#","safe":0"#, r#","safe":-4"#] {
            let old = format!(
                r#"{{"id":"old","name":"Old","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"post":"builtin:grbl"{safe}}}"#
            );
            std::fs::write(dir.join(MACHINE_JSON), &old).unwrap();
            let mut l = Store::load(&cfg);
            assert!(l.machines.get("old").is_none());
            assert_eq!(l.notes.len(), 1, "{:?}", l.notes);
            assert!(l.notes[0].contains("machines/old") && l.notes[0].contains("no safe height"));
            // what is saved then does not touch it
            l.store.save(&mut l.machines).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join(MACHINE_JSON)).unwrap(),
                old
            );
            let files = BTreeMap::from([(MACHINE_JSON.to_string(), old)]);
            let zip = zip_files(&files).unwrap();
            let mut ms = Machines::default();
            let e = Store::none().import(&mut ms, &zip, "x").unwrap_err();
            assert!(e.contains("no safe height") && ms.list.len() == 1, "{e}");
            let _ = std::fs::remove_dir_all(&cfg);
            std::fs::create_dir_all(&dir).unwrap();
        }
        // a project's own machine without one keeps that project's safe Z (the project it came with)
        let mut ms = Machines::default();
        let mut d = crate::shapes::blank_project().data;
        d.job.safe = 9.0;
        d.machine = Some(Machine {
            id: "proj".into(),
            safe: None,
            ..Machine::default()
        });
        assert!(ms.adopt_from_project(&d));
        assert_eq!(ms.get("proj").unwrap().safe, Some(9.0));
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn customise_copies_the_built_in_and_asks_before_replacing() {
        let cfg = temp("customise");
        let mut l = Store::load(&cfg);
        let id = l.machines.list[0].id.clone();
        set_prop(
            l.machines.get_mut(&id).unwrap(),
            crate::post::LINE_NUMBERS,
            PropValue::Bool(true),
        );
        let before = {
            let mut d = crate::shapes::blank_project().data;
            d.loops
                .push(crate::shapes::new_rect([5.0, 5.0], [20.0, 15.0], 0.0, None));
            crate::ids::normalize(&mut d);
            let sel = [d.loops[0].id].into_iter().collect();
            crate::shapes::add_operation(&mut d, &sel, crate::opkind::OpKind::Outside);
            d
        };
        let gcode = |m: &Machine| {
            let mut d = before.clone();
            apply_to_project(&mut d, m);
            crate::generate(&d, crate::Units::Metric).unwrap().lines
        };
        let was = gcode(l.machines.get(&id).unwrap());
        // the machine has no folder yet: customising gives it one, writes post.toml and switches to it, with the same G-code
        assert_eq!(
            l.store.customise(&mut l.machines, &id, false).unwrap(),
            Customised::Done { dropped: vec![] }
        );
        let dir = l.store.folder_of(&id).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(MANIFEST)).unwrap(), GRBL);
        let m = l.machines.get(&id).unwrap().clone();
        assert_eq!((m.post.as_deref(), m.post_props.len()), (Some("local"), 1));
        assert_eq!(gcode(&m), was, "the copy writes what the built-in wrote");
        assert!(post_issues(&m).is_empty());
        // a built-in again, then Customise: the folder's post.toml is not replaced without asking
        set_post(l.machines.get_mut(&id).unwrap(), "builtin:mach");
        std::fs::write(
            dir.join(MANIFEST),
            GRBL.replace("name = \"GRBL\"", "name = \"Mine\""),
        )
        .unwrap();
        assert_eq!(
            l.store.customise(&mut l.machines, &id, false).unwrap(),
            Customised::Exists
        );
        assert!(std::fs::read_to_string(dir.join(MANIFEST))
            .unwrap()
            .contains("Mine"));
        // keep it: the machine uses the folder's post
        l.store.use_own_post(&mut l.machines, &id).unwrap();
        assert_eq!(post_name_of(l.machines.get(&id).unwrap()), "Mine");
        // or replace it with a fresh copy of the built-in
        set_post(l.machines.get_mut(&id).unwrap(), "builtin:mach");
        assert!(matches!(
            l.store.customise(&mut l.machines, &id, true).unwrap(),
            Customised::Done { .. }
        ));
        assert_eq!(
            post_name_of(l.machines.get(&id).unwrap()),
            "Mach3 / LinuxCNC"
        );
        // a machine with its own post cannot be customised again
        assert!(l.store.customise(&mut l.machines, &id, true).is_err());
        // a store with no folder cannot customise
        let mut none = Store::none();
        let mut ms = Machines::default();
        let mid = ms.list[0].id.clone();
        assert!(none.customise(&mut ms, &mid, false).is_err());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn reload_reads_the_edited_post_and_issues_name_file_line_and_fix() {
        let cfg = temp("reload");
        let mut l = Store::load(&cfg);
        let id = l.machines.list[0].id.clone();
        l.store.customise(&mut l.machines, &id, false).unwrap();
        let dir = l.store.folder_of(&id).unwrap();
        // edited in the folder: the list machine has the old copy until Reload
        std::fs::write(
            dir.join(MANIFEST),
            GRBL.replace("name = \"GRBL\"", "name = \"Edited\""),
        )
        .unwrap();
        assert_eq!(post_name_of(l.machines.get(&id).unwrap()), "GRBL");
        assert!(l.store.reload(&mut l.machines, &id).unwrap().is_empty());
        assert_eq!(post_name_of(l.machines.get(&id).unwrap()), "Edited");
        // a broken edit: the issue has the file, the line and the fix
        std::fs::write(
            dir.join(MANIFEST),
            "[post]\nformat_version = 1\nname = \"B\"\n[caps]\narcs = \"spiral\"\n",
        )
        .unwrap();
        l.store.reload(&mut l.machines, &id).unwrap();
        let issues = post_issues(l.machines.get(&id).unwrap());
        assert_eq!(issues.len(), 1);
        assert!(
            issues[0]
                .file
                .as_deref()
                .is_some_and(|f| f.ends_with("/post.toml"))
                && issues[0].line == Some(5),
            "{issues:?}"
        );
        // the file gone: a note, and the issue
        std::fs::remove_file(dir.join(MANIFEST)).unwrap();
        assert!(l.store.reload(&mut l.machines, &id).unwrap()[0].contains("has no post.toml"));
        assert!(post_issues(l.machines.get(&id).unwrap())[0]
            .message
            .contains("carries no copy"));
        // a property value the post does not accept
        let mut m = Machine::default();
        m.post_props
            .insert(crate::post::ARCS.into(), PropValue::Text("yes".into()));
        m.post_props.insert("park_z".into(), PropValue::Number(3.0));
        let i = post_issues(&m);
        assert_eq!(i.len(), 2, "{i:?}");
        assert!(
            i[0].message
                .starts_with("Setting arcs = yes: Must be true or false.")
                && i[1].message.contains("no such setting"),
            "{i:?}"
        );
        // set_post on the same post drops them
        assert_eq!(
            set_post(&mut m, "builtin:grbl"),
            vec!["arcs".to_string(), "park_z".to_string()]
        );
        assert!(post_issues(&m).is_empty());
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn the_difference_between_the_projects_post_and_the_installed_one() {
        let tx = std::fs::read_to_string(tx35_dir().join(MANIFEST)).unwrap();
        let own = |src: &str| {
            let mut m = Machine {
                name: "TX-35 ATC".into(),
                post: Some("local".into()),
                ..Machine::default()
            };
            m.id = "tx35".into();
            m.post_package = Some(PostPackage::new(
                "machines/tx35",
                BTreeMap::from([(MANIFEST.to_string(), src.to_string())]),
            ));
            m
        };
        let installed = Machines {
            def: "tx35".into(),
            list: vec![own(&tx)],
        };
        assert_eq!(post_difference(&own(&tx), &installed), None);
        let edited = tx
            .replace(
                "park_z = { type = \"number\", default = 29.52",
                "park_z = { type = \"number\", default = 40.0",
            )
            .replace("name = \"TX-35 ATC\"", "name = \"TX-35 old\"");
        let mut copy = own(&edited);
        copy.post_props
            .insert("park_z".into(), PropValue::Number(31.0));
        let d = post_difference(&copy, &installed).unwrap();
        assert_eq!(
            (
                d.machine.as_str(),
                d.project_post.as_str(),
                d.installed_post.as_str(),
                d.installed_ref.as_str(),
                d.installed_folder.as_str()
            ),
            (
                "TX-35 ATC",
                "TX-35 old",
                "TX-35 ATC",
                "local",
                "machines/tx35"
            )
        );
        assert_eq!((d.project_hash.len(), d.installed_hash.len()), (12, 12));
        assert_eq!(d.summary, vec!["Post name: TX-35 old in the project, TX-35 ATC installed.".to_string(),
                                   "post.toml: 2 lines of the project's copy differ from 2 lines of the installed one.".to_string(), "Settings that differ: park_z.".to_string()]);
        // the command line's note says the same facts
        let n = installed_post_note(&copy, &installed).unwrap();
        assert!(
            n.contains(&format!("hash {}", d.project_hash))
                && n.contains(&format!("hash {}, machines/tx35", d.installed_hash)),
            "{n}"
        );
        // the installed machine on a built-in now
        let mut b = installed.clone();
        b.list[0].post = Some("builtin:mach".into());
        let d = post_difference(&own(&tx), &b).unwrap();
        assert_eq!(
            (d.installed_hash.as_str(), d.summary[0].as_str()),
            (
                "",
                "The installed machine now uses the built-in post Mach3 / LinuxCNC."
            )
        );
        // keeping the project's post: the rest of the machine is the installed one
        let mut proj = crate::shapes::blank_project().data;
        let mut inst = own(&tx);
        inst.tool_table = vec![crate::model::ToolSlot {
            tool_id: "a".into(),
            number: 3,
            length_offset: None,
            note: String::new(),
        }];
        inst.safe = Some(12.0);
        apply_keeping_post(&mut proj, &inst, &copy);
        let c = proj.machine.as_ref().unwrap();
        assert_eq!(
            (
                c.post_package.as_ref().unwrap().hash.as_str(),
                c.post_props.get("park_z"),
                c.tool_table.len(),
                proj.job.safe
            ),
            (
                copy.post_package.as_ref().unwrap().hash.as_str(),
                Some(&PropValue::Number(31.0)),
                1,
                12.0
            )
        );
        assert_eq!(line_changes("a\nb\nc", "a\nx\nc\nd"), (1, 2));
    }

    #[test]
    fn the_import_window_shows_what_a_machine_file_holds_and_can_replace_a_machine() {
        let zip = export_folder(&tx35_dir()).unwrap();
        let cfg = temp("import");
        let mut l = Store::load(&cfg);
        let p = preview_import(&zip, &l.machines).unwrap();
        assert_eq!(
            (
                p.name.as_str(),
                p.id.as_str(),
                p.post_ref.as_str(),
                p.post_name.as_deref(),
                p.post_error.as_ref(),
                p.same_id.as_ref()
            ),
            ("TX-35 ATC", "tx35", "local", Some("TX-35 ATC"), None, None)
        );
        assert_eq!(
            p.props,
            vec![
                ("preselect_next_tool".to_string(), "false".to_string()),
                (
                    "stop_spindle_before_tool_change".to_string(),
                    "true".to_string()
                )
            ]
        );
        assert_eq!(
            p.rack.iter().map(|s| s.number).collect::<Vec<_>>(),
            vec![11, 10]
        );
        assert_eq!(
            p.files,
            vec![MACHINE_JSON.to_string(), MANIFEST.to_string()]
        );
        l.store.import(&mut l.machines, &zip, "tx35").unwrap();
        // again: the same id is in the list now
        let p = preview_import(&zip, &l.machines).unwrap();
        assert_eq!(p.same_id.as_deref(), Some("TX-35 ATC"));
        // replacing it: one TX-35, the id kept, the old folder set aside
        l.machines.get_mut("tx35").unwrap().rapid = 1234.0;
        l.store.save(&mut l.machines).unwrap();
        let r = l
            .store
            .import_replacing(&mut l.machines, &zip, "tx35")
            .unwrap();
        assert_eq!(r.id, "tx35");
        assert_eq!(
            l.machines
                .list
                .iter()
                .filter(|m| m.name.starts_with("TX-35"))
                .count(),
            1
        );
        assert_eq!(l.machines.get("tx35").unwrap().rapid, 25000.0);
        assert!(cfg.join("machines/.deleted/tx35").exists());
        assert_eq!(Store::load(&cfg).machines.list.len(), 2);
        // a broken post is shown, and imported as it is
        let broken = zip_files(&BTreeMap::from([
            (
                MACHINE_JSON.to_string(),
                std::fs::read_to_string(tx35_dir().join(MACHINE_JSON)).unwrap(),
            ),
            (
                MANIFEST.to_string(),
                "[post]\nformat_version = 1\nname = \"B\"\n[caps]\narcs = \"spiral\"\n".to_string(),
            ),
        ]))
        .unwrap();
        let p = preview_import(&broken, &l.machines).unwrap();
        assert!(
            p.post_name.is_none()
                && p.post_error
                    .as_deref()
                    .is_some_and(|e| e.contains("post.toml:5")),
            "{p:?}"
        );
        assert!(preview_import(b"nonsense", &l.machines).is_err());
        let _ = std::fs::remove_dir_all(&cfg);
    }
}
