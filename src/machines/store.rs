//! Machine folder persistence (`<config dir>/machines/`) and `.patiomachine` zip import/export.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::tr_f;
use crate::model::{Machine, PostPackage};
use crate::post::machine::{PostChoice, MANIFEST};
use crate::toollib::new_id;

use super::manager::{fill_list_defaults, DEFAULT_SAFE_Z};
use super::{normalize, Machines};

/// The folder of the machine folders, under the config dir.
pub const MACHINES_DIR: &str = "machines";
/// The order of the list and the default machine, in `MACHINES_DIR`.
pub const INDEX: &str = "index.json";
/// A machine's settings, in its folder.
pub const MACHINE_JSON: &str = "machine.json";
/// The machine list of versions before 0.8.0, in the config dir. It is not read: [`Store::load`] says so once and leaves it alone.
pub const OLD_LIST: &str = "machines.json";
/// The files of a post package a machine folder may hold.
pub const POST_FILES: [&str; 2] = [MANIFEST, crate::post::machine::SCRIPT];
/// The extension of a machine exported as one file.
pub const EXTENSION: &str = "patiomachine";

/// Where PatioCNC keeps its settings (machines, tool libraries, preferences): `PATIOCNC_CONFIG_DIR` when set, else the system's
/// config folder (`$XDG_CONFIG_HOME/patiocnc`, `~/.config/patiocnc`, `%APPDATA%\PatioCNC`, `~/Library/Application Support/PatioCNC`).
/// The first start imports PutiaCNC's folder into it (`legacy::import_config_on_first_start`).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("PATIOCNC_CONFIG_DIR") {
        return Some(PathBuf::from(d));
    }
    config_dir_named("patiocnc", "PatioCNC")
}

/// The system's config folder for an app called `lower` (Linux) or `title` (Windows, macOS), ignoring `PATIOCNC_CONFIG_DIR`.
pub(crate) fn config_dir_named(lower: &str, title: &str) -> Option<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(x).join(lower));
    }
    if cfg!(windows) {
        return std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(title));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(title)
    } else {
        home.join(".config").join(lower)
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Index {
    #[serde(default)]
    pub(crate) v: u32,
    /// The default machine's id.
    #[serde(default)]
    pub(crate) def: String,
    /// The folders in the order of the list.
    #[serde(default)]
    pub(crate) order: Vec<String>,
}

/// The machine folders on disk and which folder holds which machine.
#[derive(Debug, Clone, Default)]
pub struct Store {
    /// `<config dir>/machines`; `None`: nothing is read or written (no config dir).
    pub(super) root: Option<PathBuf>,
    /// Machine id → folder name.
    pub(super) folders: BTreeMap<String, String>,
}

/// What `Store::load` found.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub machines: Machines,
    pub store: Store,
    /// What the person should know: an old machine list that is not read, a folder that could not be read (it is left alone), a machine
    /// whose own post is missing.
    pub notes: Vec<String>,
}

/// A folder name from any text: letters, digits, `.`, `-` and `_` (others become `_`), not starting with a dot, at most 60 long.
pub(super) fn folder_name(s: &str) -> String {
    let t: String = s
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .take(60)
        .collect();
    let t = t.trim_start_matches('.').to_string();
    if t.is_empty() {
        "machine".into()
    } else {
        t
    }
}

/// How a machine's folder is named in messages and in `PostPackage.folder`: `machines/<folder>`.
pub(super) fn folder_label(folder: &str) -> String {
    format!("{MACHINES_DIR}/{folder}")
}

pub(super) fn read_opt(p: &Path) -> Result<Option<String>, String> {
    match std::fs::read(p) {
        Ok(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| format!("{}: not a text file (UTF-8)", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// Writes `text` to `p` atomically unless the file already holds exactly that.
pub(super) fn write_if_changed(p: &Path, text: &str) -> Result<(), String> {
    crate::persist::write_if_changed(p, text.as_bytes())
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", p.display()))
}

/// `machine.json` of a machine: its settings, without the post package (its files are beside it in the folder).
pub fn machine_json(m: &Machine) -> String {
    let mut c = m.clone();
    c.post_package = None;
    serde_json::to_string_pretty(&c).unwrap_or_default() + "\n"
}

/// The post files in a machine folder (`post.toml`, `post.rhai`), by name; none when it has none.
pub(super) fn read_post_files(dir: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    for f in POST_FILES {
        if let Some(t) = read_opt(&dir.join(f))? {
            files.insert(f.to_string(), t);
        }
    }
    Ok(files)
}

/// Reads one machine folder: `machine.json` and the post files. `label` names the folder in messages and in the machine's
/// `PostPackage.folder` ("machines/tx35", or the path given to `patio-gcode --machine`). Notes: the machine uses its own post but
/// the folder has none.
pub fn read_folder(dir: &Path, label: &str) -> Result<(Machine, Vec<String>), String> {
    let json = read_opt(&dir.join(MACHINE_JSON))?.ok_or_else(|| format!("{label}: no {MACHINE_JSON} (a machine folder holds {MACHINE_JSON}, and {MANIFEST} for a post of its own)"))?;
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    parse_folder(&json, folder, label, read_post_files(dir)?)
}

pub(crate) fn parse_folder(
    json: &str,
    folder: &str,
    label: &str,
    files: BTreeMap<String, String>,
) -> Result<(Machine, Vec<String>), String> {
    let mut notes = vec![];
    let mut m: Machine = serde_json::from_str(json)
        .map_err(|e| format!("{label}/{MACHINE_JSON}: not a machine ({e})"))?;
    if let Some(e) = crate::post::machine::invalid_post(&m) {
        return Err(format!("{label}/{MACHINE_JSON}: {e}"));
    }
    if m.id.trim().is_empty() {
        m.id = format!("m-{}", folder_name(folder));
    }
    normalize(&mut m);
    m.post_package = if files.is_empty() {
        None
    } else {
        Some(PostPackage::new(label, files))
    };
    if crate::post::machine::choice(m.post.as_deref()) == PostChoice::Local
        && m.post_package
            .as_ref()
            .is_none_or(|p| !p.files.contains_key(MANIFEST))
    {
        notes.push(tr_f("{machine} uses its own post, but {folder} has no {file}: it cannot export until the file is there.", &[("machine", &crate::post::machine::machine_label(&m)), ("folder", &label), ("file", &MANIFEST)]));
    }
    Ok((m, notes))
}

impl Store {
    /// A store that reads and writes nothing (no config dir).
    pub fn none() -> Store {
        Store::default()
    }

    pub(crate) fn relocate(&mut self, config: &Path) {
        self.root = Some(config.join(MACHINES_DIR));
    }

    /// The folder of the machine folders (`<config dir>/machines`).
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The folder of a machine, once it has one.
    pub fn folder_of(&self, id: &str) -> Option<PathBuf> {
        Some(self.root.as_ref()?.join(self.folders.get(id)?))
    }

    /// Reads the machine folders under `config` (`<config>/machines/`). A folder that cannot be read (also one whose machine names no
    /// post reference) is left alone and noted. No machine at all gives the default list (written by the first `save`). The machine list
    /// of a version before 0.8.0 (`<config>/machines.json`) is not read: while there are no machine folders yet, one note names it, and
    /// the file is never changed.
    pub fn load(config: &Path) -> Loaded {
        let root = config.join(MACHINES_DIR);
        let mut store = Store {
            root: Some(root.clone()),
            folders: BTreeMap::new(),
        };
        let mut notes: Vec<String> = vec![];
        if !root.join(INDEX).exists()
            && !has_machine_folders(&root)
            && config.join(OLD_LIST).is_file()
        {
            notes.push(tr_f("The machine list of an older version of PutiaCNC ({file}) is not read: this version keeps each machine in a folder of its own. \
                             The list starts with the default machine; set your machines up again in File → Machines. The file is left as it is.",
                            &[("file", &config.join(OLD_LIST).display())]));
        }
        let index: Index = std::fs::read_to_string(root.join(INDEX))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let mut dirs: Vec<String> = std::fs::read_dir(&root)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| e.path().is_dir())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort();
        // the index's order first, then folders it does not list (added by hand) by name
        let mut order: Vec<String> = index
            .order
            .iter()
            .filter(|f| dirs.contains(f))
            .cloned()
            .collect();
        order.extend(dirs.into_iter().filter(|d| !index.order.contains(d)));
        let mut list: Vec<Machine> = vec![];
        for f in order {
            let dir = root.join(&f);
            if !dir.join(MACHINE_JSON).exists() {
                continue;
            }
            match read_folder(&dir, &folder_label(&f)) {
                Ok((mut m, n)) => {
                    notes.extend(n);
                    if list.iter().any(|o| o.id == m.id) {
                        let old = std::mem::replace(&mut m.id, new_id("m"));
                        notes.push(tr_f("{folder}: the machine id {id} is also another folder's: this machine gets a new one.", &[("folder", &folder_label(&f)), ("id", &old)]));
                    }
                    store.folders.insert(m.id.clone(), f);
                    list.push(m);
                }
                Err(e) => notes.push(tr_f("Machine folder left out: {e}", &[("e", &e)])),
            }
        }
        let mut machines = if list.is_empty() {
            Machines::default()
        } else {
            Machines {
                v: 1,
                def: index.def,
                list,
            }
        };
        let ids: Vec<String> = machines.list.iter().map(|m| m.id.clone()).collect();
        machines.repair();
        fill_list_defaults(&mut machines);
        // `repair` keeps the ids it was given (they are unique by now); if it made a new list, no folder belongs to it yet
        if machines
            .list
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>()
            != ids
        {
            store.folders.clear();
        }
        Loaded {
            machines,
            store,
            notes,
        }
    }

    /// Writes the list: each machine's `machine.json` (only when it changed), its post files when its folder has none yet (a copy of
    /// a machine with its own post, an import; an existing `post.toml` is never overwritten: the folder is where the post is edited),
    /// and `index.json`. A machine without a folder gets one named after its id. The folder of a machine no longer in the list is moved
    /// to `machines/.deleted/` (never deleted). The machines' `PostPackage.folder` is set to their folder.
    pub fn save(&mut self, ms: &mut Machines) -> Result<(), String> {
        let Some(root) = self.root.clone() else {
            return Ok(());
        };
        std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        let mut first_err: Option<String> = None;
        let mut keep = |r: Result<(), String>| {
            if let Err(e) = r {
                first_err.get_or_insert(e);
            }
        };
        let mut order = vec![];
        for m in ms.list.iter_mut() {
            let f = match self.folders.get(&m.id) {
                Some(f) => f.clone(),
                None => {
                    let f = self.free_folder(&root, &folder_name(&m.id));
                    self.folders.insert(m.id.clone(), f.clone());
                    f
                }
            };
            let dir = root.join(&f);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                keep(Err(format!("{}: {e}", dir.display())));
                continue;
            }
            if let Some(pkg) = m.post_package.as_mut() {
                if !dir.join(MANIFEST).exists() {
                    for (name, text) in &pkg.files {
                        if POST_FILES.contains(&name.as_str()) && !dir.join(name).exists() {
                            keep(write_if_changed(&dir.join(name), text));
                        }
                    }
                }
                pkg.folder = folder_label(&f);
            }
            keep(write_if_changed(&dir.join(MACHINE_JSON), &machine_json(m)));
            order.push(f);
        }
        let index = Index {
            v: 2,
            def: ms.def.clone(),
            order,
        };
        keep(write_if_changed(
            &root.join(INDEX),
            &(serde_json::to_string_pretty(&index).unwrap_or_default() + "\n"),
        ));
        // machines that left the list: their folders go aside, with everything in them
        let gone: Vec<String> = self
            .folders
            .keys()
            .filter(|id| !ms.list.iter().any(|m| &m.id == *id))
            .cloned()
            .collect();
        for id in gone {
            let Some(f) = self.folders.remove(&id) else {
                continue;
            };
            let from = root.join(&f);
            if !from.exists() {
                continue;
            }
            let bin = root.join(".deleted");
            keep(std::fs::create_dir_all(&bin).map_err(|e| format!("{}: {e}", bin.display())));
            let mut to = bin.join(&f);
            let mut n = 2;
            while to.exists() {
                to = bin.join(format!("{f}-{n}"));
                n += 1;
            }
            keep(std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", from.display())));
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// A folder name not taken on disk or by another machine: `base`, `base-2`, `base-3`...
    pub(super) fn free_folder(&self, root: &Path, base: &str) -> String {
        let taken = |f: &str| root.join(f).exists() || self.folders.values().any(|v| v == f);
        let mut f = base.to_string();
        let mut n = 2;
        while taken(&f) {
            f = format!("{base}-{n}");
            n += 1;
        }
        f
    }

    /// Adds the machine of a `.patiomachine` file (`bytes`) to the list and writes its folder. Its id and name are kept unless another
    /// machine has them (then a new id, a numbered name); the folder is named after the zip's own folder or `name_hint` (the file name),
    /// numbered when taken. A zip with a path outside the machine's folder imports nothing. A post that does not load is imported as it
    /// is and reported in the notes (fix it in the folder; the machine cannot export until then).
    pub fn import(
        &mut self,
        ms: &mut Machines,
        bytes: &[u8],
        name_hint: &str,
    ) -> Result<Imported, String> {
        let unzipped = unzip_folder(bytes)?;
        let mut notes = unzipped.notes;
        let json = unzipped.files.get(MACHINE_JSON).ok_or_else(|| {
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
        if m.id.trim().is_empty() || ms.get(&m.id).is_some() {
            if let Some(o) = ms.get(&m.id) {
                notes.push(tr_f(
                    "Machine \"{name}\" has the same id: the imported machine gets a new one.",
                    &[("name", &o.name)],
                ));
            }
            m.id = new_id("m");
        }
        normalize(&mut m);
        if m.safe.is_none() {
            m.safe = Some(DEFAULT_SAFE_Z);
        }
        let name = ms.unique_name(&m.name, None);
        if name != m.name {
            notes.push(tr_f(
                "Another machine is called \"{old}\": the imported one is \"{new}\".",
                &[("old", &m.name), ("new", &name)],
            ));
            m.name = name;
        }
        let files: BTreeMap<String, String> = unzipped
            .files
            .iter()
            .filter(|(k, _)| POST_FILES.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let base = folder_name(unzipped.folder.as_deref().unwrap_or(
            if name_hint.trim().is_empty() {
                &m.id
            } else {
                name_hint
            },
        ));
        let folder = match &self.root {
            Some(r) => self.free_folder(r, &base),
            None => base,
        };
        m.post_package = if files.is_empty() {
            None
        } else {
            Some(PostPackage::new(&folder_label(&folder), files))
        };
        if let Some(pkg) = m
            .post_package
            .as_ref()
            .filter(|p| p.files.contains_key(MANIFEST))
        {
            if let Err(e) = crate::post::machine::load_package(pkg) {
                let file = e.file.rsplit('/').next().unwrap_or(MANIFEST);
                notes.push(tr_f("Imported, but its post does not load: {e}. Fix {file} in its folder; until then the machine cannot export or be exported.", &[("e", &e), ("file", &file)]));
            }
        }
        if crate::post::machine::choice(m.post.as_deref()) == PostChoice::Local
            && m.post_package
                .as_ref()
                .is_none_or(|p| !p.files.contains_key(MANIFEST))
        {
            notes.push(tr_f(
                "Imported, but the machine uses its own post and the file has no {file}.",
                &[("file", &MANIFEST)],
            ));
        }
        let id = m.id.clone();
        self.folders.insert(id.clone(), folder.clone());
        ms.list.push(m);
        self.save(ms)?;
        Ok(Imported { id, folder, notes })
    }
}

/// The installed machines under `config`, read only (nothing is moved or written): `None` while the machine list has no folders yet.
/// For `patio-gcode`, which compares a project's copy of a machine's own post with the installed one.
pub fn installed(config: &Path) -> Option<Machines> {
    let root = config.join(MACHINES_DIR);
    if !root.join(INDEX).exists() && !has_machine_folders(&root) {
        return None;
    }
    Some(Store::load(config).machines)
}

fn has_machine_folders(root: &Path) -> bool {
    std::fs::read_dir(root)
        .map(|rd| rd.flatten().any(|e| e.path().join(MACHINE_JSON).is_file()))
        .unwrap_or(false)
}

/// What `Store::import` did.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub id: String,
    /// The folder's name under `machines/`.
    pub folder: String,
    pub notes: Vec<String>,
}

/// The largest file a `.patiomachine` may hold, and the most entries: a machine file is a few kilobytes.
const MAX_FILE: u64 = 4 << 20;
const MAX_ENTRIES: usize = 64;

/// One machine folder as a `.patiomachine` (a zip): `machine.json` and the post files at the top level, as they are on disk. Refused
/// when `machine.json` is not a machine, or when the folder's post does not load or the machine uses its own post and has none: a
/// file someone else imports must work.
pub fn export_folder(dir: &Path) -> Result<Vec<u8>, String> {
    let label = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.display().to_string());
    let (m, _) = read_folder(dir, &label)?;
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    files.insert(
        MACHINE_JSON.into(),
        read_opt(&dir.join(MACHINE_JSON))?.unwrap_or_default(),
    );
    if let Some(p) = &m.post_package {
        if p.files.contains_key(MANIFEST) {
            crate::post::machine::load_package(p)
                .map_err(|e| tr_f("Not exported: its post does not load: {e}", &[("e", &e)]))?;
        }
        files.extend(p.files.clone());
    }
    if crate::post::machine::choice(m.post.as_deref()) == PostChoice::Local
        && !files.contains_key(MANIFEST)
    {
        return Err(tr_f(
            "Not exported: the machine uses its own post, but its folder has no {file}.",
            &[("file", &MANIFEST)],
        ));
    }
    zip_files(&files)
}

/// The files as a zip, at the top level, deflated, with a fixed date (the same files give the same bytes).
pub fn zip_files(files: &BTreeMap<String, String>) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    for (name, text) in files {
        w.start_file(name.as_str(), opts)
            .map_err(|e| e.to_string())?;
        w.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// What a `.patiomachine` holds, read and checked.
pub(super) struct Unzipped {
    /// By name, at the folder's top level.
    pub(super) files: BTreeMap<String, String>,
    /// The zip's own top folder, when every file is in one.
    pub(super) folder: Option<String>,
    pub(super) notes: Vec<String>,
}

/// Reads a `.patiomachine`. Every path must stay inside the folder: an absolute path, a drive, `..`, a backslash or a link refuses the
/// whole file. The files may sit at the top level or all in one folder; anything but `machine.json` and the post files is left out
/// (and noted).
pub(super) fn unzip_folder(bytes: &[u8]) -> Result<Unzipped, String> {
    use std::io::Read;
    let not_zip =
        |e: &dyn std::fmt::Display| tr_f("This is not a machine file ({e}).", &[("e", &e)]);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| not_zip(&e))?;
    if z.len() > MAX_ENTRIES {
        return Err(not_zip(&format!("{} entries", z.len())));
    }
    let mut raw: Vec<(String, String)> = vec![];
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| not_zip(&e))?;
        let name = f.name().map_err(|e| not_zip(&e))?.to_string();
        let outside = name.starts_with('/')
            || name.contains('\\')
            || name.contains(':')
            || name.split('/').any(|c| c == "..")
            || f.enclosed_name().is_none();
        if outside || f.is_symlink() {
            return Err(tr_f(
                "{name}: a path outside the machine's folder; nothing was imported.",
                &[("name", &name)],
            ));
        }
        if f.is_dir() {
            continue;
        }
        if f.size() > MAX_FILE {
            return Err(not_zip(&format!("{name} is too large")));
        }
        let mut b = Vec::new();
        f.by_ref()
            .take(MAX_FILE + 1)
            .read_to_end(&mut b)
            .map_err(|e| not_zip(&e))?;
        if b.len() as u64 > MAX_FILE {
            return Err(not_zip(&format!("{name} is too large")));
        }
        let text = String::from_utf8(b).map_err(|_| not_zip(&format!("{name} is not text")))?;
        raw.push((name.trim_start_matches("./").to_string(), text));
    }
    // all in one folder: that folder is the machine's
    let top = |n: &str| n.split_once('/').map(|(a, _)| a.to_string());
    let folder = match raw.first().and_then(|(n, _)| top(n)) {
        Some(t)
            if raw
                .iter()
                .all(|(n, _)| top(n).as_deref() == Some(t.as_str())) =>
        {
            Some(t)
        }
        _ => None,
    };
    let mut files = BTreeMap::new();
    let mut notes = vec![];
    for (n, t) in raw {
        let name = match &folder {
            Some(f) => n[f.len() + 1..].to_string(),
            None => n,
        };
        if name == MACHINE_JSON || POST_FILES.contains(&name.as_str()) {
            files.insert(name, t);
        } else {
            notes.push(tr_f(
                "{name} left out: a machine folder holds {files}.",
                &[
                    ("name", &name),
                    (
                        "files",
                        &format!("{MACHINE_JSON}, {}", POST_FILES.join(", ")),
                    ),
                ],
            ));
        }
    }
    Ok(Unzipped {
        files,
        folder,
        notes,
    })
}

#[cfg(test)]
mod folder_tests {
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
    const GRBL: &str = include_str!("../post/builtin/grbl/post.toml");

    #[test]
    fn an_old_machine_list_is_ignored_with_one_note_and_left_untouched() {
        let cfg = temp("old-list");
        let old = r#"{"v":1,"def":"m1","list":[{"id":"m1","name":"Router","rapid":3000,"tsc":1.1,"x":400,"y":300,"z":80,"post":"mach","numbered":true}]}"#;
        std::fs::write(cfg.join(OLD_LIST), old).unwrap();
        let mut l = Store::load(&cfg);
        // the default machine, not the old list's
        assert_eq!(l.machines.list.len(), 1);
        assert_eq!(
            (
                l.machines.list[0].name.as_str(),
                l.machines.list[0].post.as_deref()
            ),
            ("My CNC machine", Some("builtin:grbl"))
        );
        assert!(l.machines.get("m1").is_none());
        assert_eq!(l.notes.len(), 1, "{:?}", l.notes);
        assert!(
            l.notes[0].contains(&cfg.join(OLD_LIST).display().to_string())
                && l.notes[0].contains("is not read"),
            "{:?}",
            l.notes
        );
        // saved: the folders are written, the old file is not touched, and the note is not said again
        l.store.save(&mut l.machines).unwrap();
        assert_eq!(std::fs::read_to_string(cfg.join(OLD_LIST)).unwrap(), old);
        let files = snapshot(&cfg);
        assert!(
            files
                .keys()
                .all(|k| k == OLD_LIST || k.starts_with("machines/"))
                && !files.keys().any(|k| k.contains(".bak")),
            "{:?}",
            files.keys()
        );
        let l2 = Store::load(&cfg);
        assert!(l2.notes.is_empty(), "{:?}", l2.notes);
        assert_eq!(l2.machines.list, l.machines.list);
        let _ = std::fs::remove_dir_all(&cfg);
    }

    #[test]
    fn a_machine_folder_with_an_old_post_value_is_left_out_naming_it() {
        let cfg = temp("old-folder");
        let dir = cfg.join("machines/old");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MACHINE_JSON), r#"{"id":"old","name":"Old","rapid":3000,"tsc":1,"x":400,"y":300,"z":80,"post":"grblhal"}"#).unwrap();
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
            let sel = [d.loops[0].id.get()].into_iter().collect();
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
            r.notes.iter().any(|n| n.contains("its post does not load")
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
            v: 1,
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
            project_copy(&b).post_package.is_none()
                && project_copy(&own("x")).post_package.is_some()
        );
    }
}
