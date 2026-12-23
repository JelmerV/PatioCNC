//! The one place that picks a machine's post: its built-in (`"post": "builtin:<name>"`), or its own package
//! (`"post": "local"`), which the machine copy carries (`Machine.post_package`: the files and their hash). `toolpath::generate` asks
//! here, so the whole program, the split files, every sheet, the GUI's generator and the checks all write with the same post.
//!
//! A machine whose own post is missing or does not load cannot export: the error names the machine, the folder and the problem.
//! A `post` value that is neither (none at all, or a dialect name as versions before 0.8.0 wrote it: "", "mach") is refused the same
//! way, naming the value. There is never a silent fall back to a built-in.
use super::{builtin, Dialect, Package, Post, PostError};
use crate::model::{Machine, PostPackage};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

/// The manifest's file name in a package (and in a machine folder).
pub const MANIFEST: &str = "post.toml";
pub(crate) const SCRIPT: &str = "post.rhai";

/// A machine's post, ready to render.
#[derive(Clone)]
pub enum MachinePost {
    Builtin(&'static Package),
    /// The machine's own package, loaded from the machine copy's files (shared: loaded once per content).
    Local(Arc<Package>),
}

impl std::ops::Deref for MachinePost {
    type Target = Package;
    fn deref(&self) -> &Package {
        match self {
            MachinePost::Builtin(p) => p,
            MachinePost::Local(p) => p,
        }
    }
}

impl std::fmt::Debug for MachinePost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MachinePost::Builtin(p) => write!(f, "Builtin({})", p.name()),
            MachinePost::Local(p) => write!(f, "Local({})", p.name()),
        }
    }
}

/// What a machine's `post` value names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostChoice<'a> {
    Builtin(Dialect),
    /// `"local"`: the machine's own package.
    Local,
    /// `"builtin:<name>"` with a name this build has no post for.
    UnknownBuiltin(&'a str),
    /// Not a post reference: no value (`None`), or anything else, such as the dialect names of versions before 0.8.0 ("", "mach").
    Invalid(Option<&'a str>),
}

/// What a machine's `post` names: `"builtin:<name>"` or `"local"`; anything else is `Invalid` and cannot export.
pub fn choice(post: Option<&str>) -> PostChoice<'_> {
    match post {
        Some("local") => PostChoice::Local,
        Some(p) => match p.strip_prefix("builtin:") {
            Some(k) => {
                Dialect::from_key(k).map_or(PostChoice::UnknownBuiltin(k), PostChoice::Builtin)
            }
            None => PostChoice::Invalid(Some(p)),
        },
        None => PostChoice::Invalid(None),
    }
}

/// Why a machine's `post` value is not a post reference, naming the value; `None` when it is one (`"builtin:<name>"`, also a name
/// this build does not have, or `"local"`). The words of a machine folder that does not load, an import that is refused and an
/// export that fails.
pub fn invalid_post(m: &Machine) -> Option<String> {
    let PostChoice::Invalid(v) = choice(m.post.as_deref()) else {
        return None;
    };
    let what = match v {
        Some(v) => format!("its post \"{v}\" is not a post of this PatioCNC"),
        None => "it names no post".to_string(),
    };
    Some(format!("{}: {what} (a machine's post is \"builtin:<name>\", one of {}, or \"local\" for its own post.toml). It was made with a version \
                  of PutiaCNC older than 0.8.0: choose the machine again in File → Machines, or give a machine folder with patio-gcode --machine.",
                 machine_label(m), Dialect::ALL.map(|d| d.post_ref()).join(", ")))
}

/// How a message names a machine: `machine "Shop router"`.
pub fn machine_label(m: &Machine) -> String {
    format!(
        "machine \"{}\"",
        if m.name.trim().is_empty() {
            "?"
        } else {
            m.name.trim()
        }
    )
}

/// The SHA-256 of a package's files: each file's name, its length and its text, in name order (so a file moved from one name to
/// another, or text moved between files, changes it).
pub fn package_hash(files: &BTreeMap<String, String>) -> String {
    let mut buf = Vec::new();
    for (name, text) in files {
        buf.extend_from_slice(name.as_bytes());
        buf.push(0);
        buf.extend_from_slice(text.len().to_string().as_bytes());
        buf.push(0);
        buf.extend_from_slice(text.as_bytes());
        buf.push(0);
    }
    crate::sha256::hex(&buf)
}

/// The file name a package's errors give for its manifest: `<folder>/post.toml`.
pub fn manifest_label(folder: &str) -> String {
    file_label(folder, MANIFEST)
}

/// Loads a package from its files (no file access), once per content: the same files give the same shared package.
pub fn load_package(pkg: &PostPackage) -> Result<Arc<Package>, PostError> {
    type PackageCache = HashMap<String, Result<Arc<Package>, PostError>>;
    static CACHE: OnceLock<Mutex<PackageCache>> = OnceLock::new();
    let file = manifest_label(&pkg.folder);
    let Some(src) = pkg.files.get(MANIFEST) else {
        return Err(PostError {
            file,
            line: None,
            message: format!(
                "the package has no {MANIFEST} (its files: {})",
                if pkg.files.is_empty() {
                    "none".to_string()
                } else {
                    pkg.files.keys().cloned().collect::<Vec<_>>().join(", ")
                }
            ),
        });
    };
    let key = format!("{}\0{}", package_hash(&pkg.files), file);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(r) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return r.clone();
    }
    let script = pkg
        .files
        .get(SCRIPT)
        .map(|src| (file_label(&pkg.folder, SCRIPT), src.as_str()));
    let r = Package::load_with_script(
        &file,
        src,
        script.as_ref().map(|(label, src)| (label.as_str(), *src)),
    )
    .map(Arc::new);
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    // a long session editing a post loads many versions; the cache never holds more than a handful
    if c.len() >= 32 {
        c.clear();
    }
    c.insert(key, r.clone());
    r
}

fn file_label(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{}/{name}", folder.trim_end_matches(['/', '\\']))
    }
}

/// The post a machine writes with. Errors (as text for the export) name the machine, the folder of its own post and what is wrong.
pub fn for_machine(m: &Machine) -> Result<MachinePost, String> {
    match choice(m.post.as_deref()) {
        PostChoice::Builtin(d) => Ok(MachinePost::Builtin(builtin(d))),
        PostChoice::Invalid(_) => Err(invalid_post(m).unwrap_or_default()),
        PostChoice::UnknownBuiltin(k) => Err(format!("{}: its post \"builtin:{k}\" is not a built-in post of this PatioCNC (the built-ins are {}); choose one in File → Machines.",
            machine_label(m), Dialect::ALL.map(|d| d.post_ref()).join(", "))),
        PostChoice::Local => {
            let Some(pkg) = &m.post_package else {
                return Err(format!("{} uses its own post (\"post\": \"local\"), but this project carries no copy of it: choose the machine again in File → Machines \
                                    (its folder must hold {MANIFEST}), or give its folder with patio-gcode --machine <folder>.", machine_label(m)));
            };
            let folder = if pkg.folder.is_empty() { String::new() } else { format!(" (folder {})", pkg.folder) };
            let hash = package_hash(&pkg.files);
            if hash != pkg.hash {
                return Err(format!("{}{folder}: the copy of its post in this project was changed after it was copied (its files no longer match their hash): \
                                    choose the machine again in File → Machines to copy the post from its folder.", machine_label(m)));
            }
            load_package(pkg).map(MachinePost::Local).map_err(|e| format!("{}{folder}: its post does not load: {e}", machine_label(m)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(folder: &str, src: &str) -> Machine {
        let mut m = Machine {
            name: "TX".into(),
            post: Some("local".into()),
            ..Machine::default()
        };
        m.post_package = Some(PostPackage::new(
            folder,
            BTreeMap::from([(MANIFEST.to_string(), src.to_string())]),
        ));
        m
    }

    #[test]
    fn a_machine_names_its_post() {
        assert_eq!(
            choice(Some("builtin:mach")),
            PostChoice::Builtin(Dialect::Mach)
        );
        assert_eq!(
            choice(Some("builtin:grbl")),
            PostChoice::Builtin(Dialect::Grbl)
        );
        assert_eq!(choice(Some("local")), PostChoice::Local);
        assert_eq!(
            choice(Some("builtin:fanuc")),
            PostChoice::UnknownBuiltin("fanuc")
        );
        for d in Dialect::ALL {
            assert_eq!(choice(Some(&d.post_ref())), PostChoice::Builtin(d));
            assert_eq!(Dialect::from_ref(&d.post_ref()), Some(d));
        }
        // nothing else is a post: no value, the dialect names of versions before 0.8.0, a bare name
        for v in [
            "",
            "mach",
            "grblhal",
            "marlin",
            "grbl",
            "weird",
            "Builtin:grbl",
        ] {
            assert_eq!(choice(Some(v)), PostChoice::Invalid(Some(v)), "{v}");
        }
        assert_eq!(choice(None), PostChoice::Invalid(None));
        assert_eq!(Dialect::from_ref("mach"), None);
    }

    #[test]
    fn an_old_post_value_is_refused_with_its_name_never_read_as_grbl() {
        for v in ["", "mach", "grblhal"] {
            let m = Machine {
                name: "Shop".into(),
                post: Some(v.into()),
                ..Machine::default()
            };
            let e = for_machine(&m).unwrap_err();
            assert!(
                e.starts_with(&format!(
                    "machine \"Shop\": its post \"{v}\" is not a post of this PatioCNC"
                )) && e.contains("older than 0.8.0")
                    && e.contains("builtin:grbl"),
                "{e}"
            );
            assert_eq!(invalid_post(&m).as_deref(), Some(e.as_str()));
        }
        let e = for_machine(&Machine {
            name: "Shop".into(),
            post: None,
            ..Machine::default()
        })
        .unwrap_err();
        assert!(e.starts_with("machine \"Shop\": it names no post"), "{e}");
        // a reference is not "invalid", also one this build does not have (that one fails as an unknown built-in)
        assert_eq!(
            invalid_post(&Machine {
                post: Some("builtin:fanuc".into()),
                ..Machine::default()
            }),
            None
        );
        assert_eq!(invalid_post(&Machine::default()), None);
    }

    #[test]
    fn the_built_in_or_the_machines_own_package() {
        let m = Machine {
            post: Some("builtin:marlin".into()),
            ..Machine::default()
        };
        assert_eq!(
            for_machine(&m).unwrap().name(),
            builtin(Dialect::Marlin).name()
        );
        let src = Dialect::Grbl
            .source()
            .replace("name = \"GRBL\"", "name = \"Shop\"");
        let p = for_machine(&local("machines/shop", &src)).unwrap();
        assert!(matches!(p, MachinePost::Local(_)) && p.name() == "Shop" && !p.builtin);
        // the same files: the same loaded package
        let (a, b) = (
            for_machine(&local("machines/shop", &src)).unwrap(),
            for_machine(&local("machines/shop", &src)).unwrap(),
        );
        match (a, b) {
            (MachinePost::Local(a), MachinePost::Local(b)) => assert!(Arc::ptr_eq(&a, &b)),
            _ => panic!(),
        }
    }

    #[test]
    fn a_missing_broken_or_changed_post_is_an_error_naming_machine_folder_and_problem() {
        let e = for_machine(&Machine {
            name: "TX".into(),
            post: Some("local".into()),
            ..Machine::default()
        })
        .unwrap_err();
        assert!(
            e.contains("machine \"TX\"")
                && e.contains("carries no copy")
                && e.contains("--machine"),
            "{e}"
        );
        let e = for_machine(&local(
            "machines/tx35",
            "[post]\nformat_version = 1\nname = \"TX\"\n[caps]\narcs = \"spiral\"\n",
        ))
        .unwrap_err();
        assert!(e.contains("machine \"TX\" (folder machines/tx35): its post does not load: machines/tx35/post.toml:5:"), "{e}");
        let mut m = local("machines/tx35", Dialect::Grbl.source());
        m.post_package
            .as_mut()
            .unwrap()
            .files
            .insert(MANIFEST.into(), "changed".into());
        let e = for_machine(&m).unwrap_err();
        assert!(e.contains("was changed after it was copied"), "{e}");
        let mut m = local("machines/tx35", "");
        m.post_package = Some(PostPackage::new(
            "machines/tx35",
            BTreeMap::from([("post.rhai".to_string(), String::new())]),
        ));
        let e = for_machine(&m).unwrap_err();
        assert!(
            e.contains(
                "machines/tx35/post.toml: the package has no post.toml (its files: post.rhai)"
            ),
            "{e}"
        );
        let e = for_machine(&Machine {
            name: "Old".into(),
            post: Some("builtin:fanuc".into()),
            ..Machine::default()
        })
        .unwrap_err();
        assert!(
            e.contains("\"builtin:fanuc\" is not a built-in") && e.contains("builtin:mach"),
            "{e}"
        );
    }

    #[test]
    fn the_hash_covers_names_lengths_and_text() {
        let f = |pairs: &[(&str, &str)]| {
            package_hash(
                &pairs
                    .iter()
                    .map(|(a, b)| (a.to_string(), b.to_string()))
                    .collect(),
            )
        };
        assert_eq!(f(&[("post.toml", "a")]), f(&[("post.toml", "a")]));
        assert_ne!(f(&[("post.toml", "a")]), f(&[("post.toml", "b")]));
        assert_ne!(
            f(&[("post.toml", "ab"), ("post.rhai", "")]),
            f(&[("post.toml", "a"), ("post.rhai", "b")])
        );
        assert_ne!(f(&[("post.toml", "a")]), f(&[("post.rhai", "a")]));
        assert_eq!(f(&[("post.toml", "a")]).len(), 64);
    }
}
