//! The usage journal on disk: `usage/` in the config folder, one JSON-lines file per day (`YYYY-MM-DD.jsonl`), the install
//! id in `usage/install-id`, and the bundle a person saves to send by hand. The rules (what a line holds, which day files
//! go) are the core's (`patiocnc_core::usage`); this module only lists, appends, deletes and zips.
//!
//! Nothing here sends anything. A write that fails is let go without a word: recording must never bother the person.
use patiocnc_core::usage::{bundle, journal, wire, Day, Session, Stamped};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The journal's folder inside the config folder.
pub const FOLDER: &str = "usage";
/// The install id's file inside the journal's folder. It is not part of an exported app setup (`backup`).
pub const INSTALL_ID: &str = "install-id";
/// The most lines the Usage data window shows.
pub const SHOWN_LINES: usize = 2_000;

/// The journal's folder of the config folder `config`.
pub fn folder(config: &Path) -> PathBuf {
    config.join(FOLDER)
}

/// Today, by the computer's clock (UTC).
pub fn today() -> Day {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Day::from_unix_secs(secs)
}

/// A random number from the operating system's hash seed (no new dependency): not derived from the computer.
pub fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

/// The journal's day files with their sizes, oldest first. Other files (the install id, anything put there by hand) are
/// left out.
pub fn day_files(dir: &Path) -> Vec<(Day, u64, PathBuf)> {
    let mut out: Vec<(Day, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let day = Day::parse_file_name(e.file_name().to_str()?)?;
            let size = e.metadata().ok()?.len();
            Some((day, size, e.path()))
        })
        .collect();
    out.sort_by_key(|(d, _, _)| *d);
    out
}

/// Deletes the day files the core's rule lets go: older than 90 days, then the oldest until the rest fits in 50 MB.
pub fn prune(dir: &Path, today: Day) {
    let files = day_files(dir);
    let sizes: Vec<(Day, u64)> = files.iter().map(|(d, s, _)| (*d, *s)).collect();
    for gone in journal::to_delete(&sizes, today) {
        if let Some((_, _, p)) = files.iter().find(|(d, _, _)| *d == gone) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Appends `events` to today's file, with `header` first when given (the session's first lines in this day file). Prunes
/// first, and writes nothing once today's file has reached the journal's limit.
pub fn append(
    dir: &Path,
    today: Day,
    header: Option<&Session>,
    events: &[Stamped],
) -> std::io::Result<()> {
    if header.is_none() && events.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    prune(dir, today);
    let path = dir.join(today.file_name().to_string());
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    if !journal::room_today(size) {
        return Ok(());
    }
    let mut bytes = Vec::with_capacity(events.len() * 64 + 256);
    if let Some(h) = header {
        wire::write_session(&mut bytes, h);
    }
    wire::write_events(&mut bytes, events);
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    f.write_all(&bytes)
}

/// The install id kept in `dir`, made (and written) now when there is none or it cannot be read.
pub fn install_id(dir: &Path) -> u64 {
    let path = dir.join(INSTALL_ID);
    if let Some(id) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| bundle::parse_install_id(&t))
    {
        return id;
    }
    new_install_id(dir)
}

fn new_install_id(dir: &Path) -> u64 {
    let id = bundle::install_id(random());
    let _ = std::fs::create_dir_all(dir);
    let _ =
        patiocnc_core::persist::write_atomic(&dir.join(INSTALL_ID), format!("{id:x}\n").as_bytes());
    id
}

/// *Delete*: every day file and the install id go, and a new id is made, so what is recorded from now on cannot be joined
/// to what was deleted.
pub fn delete_all(dir: &Path) -> u64 {
    for (_, _, p) in day_files(dir) {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_file(dir.join(INSTALL_ID));
    new_install_id(dir)
}

/// What the Usage data window shows: the newest lines first, and how much there is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    /// Up to [`SHOWN_LINES`] lines, newest first, exactly as they are in the files.
    pub lines: Vec<String>,
    pub total_lines: usize,
    pub bytes: u64,
    pub days: usize,
    pub install: Option<u64>,
}

/// Reads the journal for the window (on a job: a full journal is 50 MB).
pub fn listing(dir: &Path) -> Listing {
    let files = day_files(dir);
    let mut l = Listing {
        bytes: files.iter().map(|(_, s, _)| *s).sum(),
        days: files.len(),
        install: std::fs::read_to_string(dir.join(INSTALL_ID))
            .ok()
            .and_then(|t| bundle::parse_install_id(&t)),
        ..Default::default()
    };
    for (_, _, p) in files.iter().rev() {
        let Ok(text) = std::fs::read_to_string(p) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().filter(|s| !s.trim().is_empty()).collect();
        l.total_lines += lines.len();
        for line in lines.iter().rev() {
            if l.lines.len() < SHOWN_LINES {
                l.lines.push((*line).to_string());
            }
        }
    }
    l
}

/// Writes the bundle to `dest`: the day files, this build and install, and the crash reports of the config folder.
pub fn save_bundle(config: &Path, dest: &Path) -> std::io::Result<()> {
    let dir = folder(config);
    let id = install_id(&dir);
    let days: Vec<(Day, Vec<u8>)> = day_files(&dir)
        .into_iter()
        .filter_map(|(d, _, p)| Some((d, std::fs::read(p).ok()?)))
        .collect();
    let crashes: Vec<(String, Vec<u8>)> = std::fs::read_dir(config)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            (name.starts_with("crash-") && name.ends_with(".txt"))
                .then(|| Some((name, std::fs::read(e.path()).ok()?)))
                .flatten()
        })
        .collect();
    let journal: Vec<(Day, &[u8])> = days.iter().map(|(d, b)| (*d, b.as_slice())).collect();
    let crash: Vec<(&str, &[u8])> = crashes
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let zip = bundle::write(&bundle::Manifest::this_build(id, today()), &journal, &crash)
        .map_err(std::io::Error::other)?;
    patiocnc_core::persist::write_atomic(dest, &zip)
}

#[cfg(test)]
mod tests;
