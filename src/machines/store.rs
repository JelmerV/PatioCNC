//! Machine folder persistence (`<config dir>/machines/`) and `.patiomachine` zip import/export.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::{tr, tr_f};
use crate::model::{Machine, PostPackage};
use crate::post::machine::{PostChoice, MANIFEST};
use crate::toollib::new_id;

use super::{normalize, Machines};

/// The folder of the machine folders, under the config dir.
pub const MACHINES_DIR: &str = "machines";
/// The order of the list and the default machine, in `MACHINES_DIR`.
pub const INDEX: &str = "index.json";
/// A machine's settings, in its folder.
pub const MACHINE_JSON: &str = "machine.json";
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

impl Index {
    /// The version every save writes, and the only one that is read.
    pub(crate) const V: u32 = 2;

    fn parse(text: &str) -> Result<Index, String> {
        let index: Index = serde_json::from_str(text).map_err(|e| e.to_string())?;
        match index.v {
            Self::V => Ok(index),
            v => Err(tr_f(
                "version {v} of the machine list, and this PatioCNC reads version {now} only",
                &[("v", &v), ("now", &Self::V)],
            )),
        }
    }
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
    /// What the person should know: an index that is not read and was set aside, a folder that could not be read (it is left alone), a machine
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

/// Why a machine that does not say its safe Z is not read: a height is never made up for it.
pub(super) fn no_safe_z(m: &Machine) -> Option<String> {
    let known = m.safe.is_some_and(|z| z.is_finite() && z > 0.0);
    (!known).then(|| {
        tr("the machine has no safe height. Write it as \"safe\", in mm, or add the machine again.")
            .into()
    })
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
    if let Some(e) = no_safe_z(&m) {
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
    /// post reference, or has no safe Z) is left alone and noted. No machine at all gives the default list (written by the first `save`).
    /// An index that cannot be read, or is of another version, is set aside next to it and noted.
    pub fn load(config: &Path) -> Loaded {
        let mut note = None;
        let read =
            crate::persist::read_config(&config.join(MACHINES_DIR).join(INDEX), Index::parse);
        let index = read.unwrap_or_else(|e| {
            note = Some(e.note());
            None
        });
        let mut out = Self::load_with(config, index.unwrap_or_default());
        out.notes.splice(0..0, note);
        out
    }

    /// [`Store::load`] with the index already read. Changes nothing on disk.
    fn load_with(config: &Path, index: Index) -> Loaded {
        let root = config.join(MACHINES_DIR);
        let mut store = Store {
            root: Some(root.clone()),
            folders: BTreeMap::new(),
        };
        let mut notes: Vec<String> = vec![];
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
                def: index.def,
                list,
            }
        };
        let ids: Vec<String> = machines.list.iter().map(|m| m.id.clone()).collect();
        machines.repair();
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
            v: Index::V,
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
        if let Some(e) = no_safe_z(&m) {
            return Err(format!("{MACHINE_JSON}: {e}"));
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
    let index = std::fs::read_to_string(root.join(INDEX)).ok();
    let index = index.and_then(|text| Index::parse(&text).ok());
    Some(Store::load_with(config, index.unwrap_or_default()).machines)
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
mod tests;
