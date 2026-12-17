//! Atomic file writes: every file written by PatioCNC or `patio-gcode` is staged in a temporary
//! file in the same folder, flushed and synced to disk, and renamed over the target. A failed or
//! interrupted write leaves the previous file intact and cleans up its temporary file.
use crate::i18n::tr_f;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves symlinks so replacing writes to the link target instead of replacing the symlink itself.
fn resolve_target(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => match fs::canonicalize(path) {
            Ok(real) => Ok(real),
            // Dangling symlink: follow the link relative to its parent folder.
            Err(_) => {
                let link = fs::read_link(path)?;
                if link.is_absolute() {
                    Ok(link)
                } else {
                    Ok(path.parent().unwrap_or_else(|| Path::new(".")).join(link))
                }
            }
        },
        _ => Ok(path.to_path_buf()),
    }
}

/// Creates a uniquely named temporary file in `dir` next to `file_name`.
fn create_temp(dir: &Path, file_name: &str) -> io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{file_name}.patio-tmp-{pid}-{seq}"));
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a unique temporary file",
    ))
}

/// Atomically replaces `to` with `from`. On Windows retries three times, 50 ms apart, in case
/// another program (virus scanner, indexer) briefly holds the target file. On Unix syncs the
/// parent folder so the rename is durable across power loss.
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut last = None;
        for attempt in 0..4 {
            match fs::rename(from, to) {
                Ok(()) => return Ok(()),
                Err(e) => {
                    last = Some(e);
                    if attempt < 3 {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                }
            }
        }
        let err = last.unwrap_or_else(|| io::Error::other("rename failed"));
        Err(io::Error::new(
            err.kind(),
            format!("{err} (the file may be open in another program)"),
        ))
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)?;
        if let Some(dir) = to.parent().filter(|d| !d.as_os_str().is_empty()) {
            if let Ok(d) = File::open(dir) {
                let _ = d.sync_all();
            }
        }
        Ok(())
    }
}

/// Writes `bytes` to `path` atomically (temporary file in the same folder, `sync_all`, rename).
/// Symlinks are followed and existing permissions are kept.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, |f| f.write_all(bytes))
}

/// Writes `bytes` to `path` atomically only when the file does not already contain those exact bytes.
/// Returns `Ok(true)` if the file was written, `Ok(false)` if it was already up to date.
pub fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    let target = resolve_target(path)?;
    if fs::read(&target).ok().as_deref() == Some(bytes) {
        return Ok(false);
    }
    write_atomic(&target, bytes)?;
    Ok(true)
}

/// Streams into a temporary file next to `path`, syncs it, and renames it over `path` when `f`
/// succeeds. Existing permissions are copied onto the temporary file before `f` runs (so `f` may
/// override them, e.g. setting executable bits). On any error the temporary file is removed and
/// `path` is untouched.
pub fn write_atomic_with<T, E, F>(path: &Path, f: F) -> Result<T, E>
where
    F: FnOnce(&mut File) -> Result<T, E>,
    E: From<io::Error>,
{
    let target = resolve_target(path)?;
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let existing_perms = fs::metadata(&target).ok().map(|m| m.permissions());
    let (tmp, mut file) = create_temp(dir, &name)?;
    let res = (|| -> Result<T, E> {
        if let Some(perms) = existing_perms {
            let _ = file.set_permissions(perms);
        }
        let val = f(&mut file)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        replace_file(&tmp, &target)?;
        Ok(val)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Like `write_atomic`, but checks `should_commit()` right before renaming so a stale background
/// writer (such as recovery autosave after a manual Save) can abort without touching `path`.
/// Returns `Ok(true)` if committed, `Ok(false)` if aborted.
pub fn write_atomic_checked(
    path: &Path,
    bytes: &[u8],
    should_commit: impl FnOnce() -> bool,
) -> io::Result<bool> {
    let target = resolve_target(path)?;
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let existing_perms = fs::metadata(&target).ok().map(|m| m.permissions());
    let (tmp, mut file) = create_temp(dir, &name)?;
    let res = (|| -> io::Result<bool> {
        if let Some(perms) = existing_perms {
            let _ = file.set_permissions(perms);
        }
        file.write_all(bytes)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        if !should_commit() {
            let _ = fs::remove_file(&tmp);
            return Ok(false);
        }
        replace_file(&tmp, &target)?;
        Ok(true)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// An open OS advisory lock on a lock file. The lock is released when this guard is dropped.
#[derive(Debug)]
pub struct FileLock {
    _file: File,
}

/// Opens or creates an advisory lock file at `path` without truncating it and acquires a
/// non-blocking exclusive OS lock.
///
/// The lock file is only used for OS-level mutual exclusion and never holds user data. Holding the
/// returned [`FileLock`] keeps the lock active until it is dropped.
pub fn try_lock_file(path: &Path) -> Result<FileLock, fs::TryLockError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(fs::TryLockError::Error)?;
    file.try_lock()?;
    Ok(FileLock { _file: file })
}

/// A config file that is there but could not be read: where it was put aside, so that the next save does not overwrite it, and why.
#[derive(Debug)]
pub struct SetAside {
    /// The config file.
    pub file: PathBuf,
    /// Where it is now; `None` when it could not be moved or copied either (the next save then replaces it).
    pub kept: Option<PathBuf>,
    /// Why it could not be read.
    pub error: String,
}

impl SetAside {
    /// What to tell the person: the file could not be read, and either where it was kept (PatioCNC starts from the defaults) or,
    /// when it could not be moved or copied, that the next save replaces it with the defaults. The app shows it once it runs.
    pub fn note(&self) -> String {
        let file = self.file.display().to_string();
        match &self.kept {
            Some(k) => tr_f(
                "{file} could not be read ({e}): it was kept as {kept} and PatioCNC starts from the defaults.",
                &[("file", &file), ("e", &self.error), ("kept", &k.display())],
            ),
            None => tr_f(
                "{file} could not be read ({e}), nor kept aside: it will be replaced by the defaults.",
                &[("file", &file), ("e", &self.error)],
            ),
        }
    }
}

/// Reads the config file at `path` with `parse`. `Ok(None)` when there is no file. A file that cannot be read or parsed is not
/// left for the next save to overwrite with defaults: it is renamed to `<name>.unreadable` (`<name>.unreadable-2` and so on when
/// that is taken), and the error says where it went ([`SetAside::note`] words it; when it could be neither moved nor copied, the
/// note says the next save replaces it).
pub fn read_config<T>(
    path: &Path,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<Option<T>, SetAside> {
    let error = match fs::read_to_string(path) {
        Ok(s) => match parse(&s) {
            Ok(v) => return Ok(Some(v)),
            Err(e) => e,
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => e.to_string(),
    };
    Err(SetAside {
        file: path.to_path_buf(),
        kept: set_aside(path),
        error,
    })
}

/// Moves `path` to the first free `<name>.unreadable[-n]` next to it (copies it when it cannot be moved).
fn set_aside(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let to = (1..1000)
        .map(|n| {
            if n == 1 {
                format!("{name}.unreadable")
            } else {
                format!("{name}.unreadable-{n}")
            }
        })
        .map(|f| path.with_file_name(f))
        .find(|p| fs::symlink_metadata(p).is_err())?;
    if fs::rename(path, &to).is_ok() || fs::copy(path, &to).is_ok() {
        Some(to)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d =
            std::env::temp_dir().join(format!("patio-persist-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn an_unreadable_config_file_is_set_aside_and_never_overwritten() {
        let d = temp_dir("config");
        let p = d.join("settings.json");
        let parse =
            |s: &str| serde_json::from_str::<serde_json::Value>(s).map_err(|e| e.to_string());
        assert!(
            matches!(read_config(&p, parse), Ok(None)),
            "no file is no error"
        );
        fs::write(&p, "{\"ok\": true}").unwrap();
        assert!(matches!(read_config(&p, parse), Ok(Some(_))));
        fs::write(&p, "{ broken").unwrap();
        let e = read_config(&p, parse).unwrap_err();
        assert_eq!(
            e.kept.as_deref(),
            Some(d.join("settings.json.unreadable").as_path())
        );
        assert!(!e.error.is_empty());
        assert_eq!(
            fs::read_to_string(d.join("settings.json.unreadable")).unwrap(),
            "{ broken"
        );
        assert!(
            !p.exists(),
            "the next save writes a new file and the old one stays aside"
        );
        // a second bad file does not replace the first one set aside
        fs::write(&p, "also broken").unwrap();
        let e = read_config(&p, parse).unwrap_err();
        assert_eq!(
            e.kept.as_deref(),
            Some(d.join("settings.json.unreadable-2").as_path())
        );
        assert_eq!(
            entries(&d),
            vec!["settings.json.unreadable", "settings.json.unreadable-2"]
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_note_says_where_the_file_was_kept() {
        let d = temp_dir("note-kept");
        let p = d.join("tool-libraries.json");
        fs::write(&p, "{ broken").unwrap();
        let e = read_config(&p, |_| Err::<(), _>("bad".to_string())).unwrap_err();
        let kept = d.join("tool-libraries.json.unreadable");
        assert_eq!(
            e.note(),
            format!(
                "{} could not be read (bad): it was kept as {} and PatioCNC starts from the defaults.",
                p.display(),
                kept.display()
            )
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_cannot_be_kept_aside_stays_and_the_note_says_the_next_save_replaces_it() {
        // a rename and a copy cannot be made to fail portably (permissions do not bind root), so every name `set_aside` would
        // keep the file under is taken: the same report
        let d = temp_dir("note-lost");
        let p = d.join("settings.json");
        fs::write(&p, "{ broken").unwrap();
        fs::write(d.join("settings.json.unreadable"), "").unwrap();
        for n in 2..1000 {
            fs::write(d.join(format!("settings.json.unreadable-{n}")), "").unwrap();
        }
        let e = read_config(&p, |_| Err::<(), _>("bad".to_string())).unwrap_err();
        assert_eq!(e.kept, None);
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "{ broken",
            "left where it is"
        );
        assert_eq!(
            e.note(),
            format!(
                "{} could not be read (bad), nor kept aside: it will be replaced by the defaults.",
                p.display()
            )
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_readable_config_file_is_left_exactly_as_it_is() {
        let d = temp_dir("valid");
        let p = d.join("settings.json");
        fs::write(&p, "{\"ok\": true}").unwrap();
        let before = fs::metadata(&p).unwrap().modified().unwrap();
        for _ in 0..3 {
            let v = read_config(&p, |s| {
                serde_json::from_str::<serde_json::Value>(s).map_err(|e| e.to_string())
            });
            assert!(matches!(v, Ok(Some(_))));
        }
        assert_eq!(fs::read_to_string(&p).unwrap(), "{\"ok\": true}");
        assert_eq!(fs::metadata(&p).unwrap().modified().unwrap(), before);
        assert_eq!(entries(&d), ["settings.json"], "nothing set aside");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp_file() {
        let dir = temp_dir("replace");
        let p = dir.join("project.patio");
        write_atomic(&p, b"first version").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"first version");
        assert_eq!(entries(&dir), ["project.patio"]);

        write_atomic(&p, b"second version").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"second version");
        assert_eq!(entries(&dir), ["project.patio"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_write_keeps_old_file_and_cleans_up_temp() {
        let dir = temp_dir("fail");
        let p = dir.join("project.patio");
        write_atomic(&p, b"precious work").unwrap();

        let err: Result<(), io::Error> = write_atomic_with(&p, |f| {
            f.write_all(b"half written")?;
            Err(io::Error::other("simulated disk full"))
        });
        assert!(err.is_err());
        assert_eq!(fs::read(&p).unwrap(), b"precious work");
        assert_eq!(
            entries(&dir),
            ["project.patio"],
            "no temporary file left behind"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_if_changed_skips_identical_content() {
        let dir = temp_dir("unchanged");
        let p = dir.join("tools.json");
        assert!(write_if_changed(&p, b"{\"v\":1}").unwrap());
        assert!(!write_if_changed(&p, b"{\"v\":1}").unwrap());
        assert!(write_if_changed(&p, b"{\"v\":2}").unwrap());
        assert_eq!(fs::read(&p).unwrap(), b"{\"v\":2}");
        assert_eq!(entries(&dir), ["tools.json"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_checked_aborts_cleanly_when_stale() {
        let dir = temp_dir("checked");
        let p = dir.join("recovery.patio-recovery");
        write_atomic(&p, b"original").unwrap();
        assert!(!write_atomic_checked(&p, b"stale", || false).unwrap());
        assert_eq!(fs::read(&p).unwrap(), b"original");
        assert_eq!(entries(&dir), ["recovery.patio-recovery"]);
        assert!(write_atomic_checked(&p, b"fresh", || true).unwrap());
        assert_eq!(fs::read(&p).unwrap(), b"fresh");
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_followed_and_permissions_are_kept() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = temp_dir("unix");
        let real = dir.join("real.json");
        let link = dir.join("link.json");
        write_atomic(&real, b"v1").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        symlink(&real, &link).unwrap();

        write_atomic(&link, b"v2").unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "symlink preserved"
        );
        assert_eq!(fs::read(&real).unwrap(), b"v2");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o640,
            "permissions preserved"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn measure_fsync_write_times() {
        let dir = temp_dir("bench");
        for (label, size) in [
            ("settings (1 KB)", 1024),
            ("tool-libs (20 KB)", 20 * 1024),
            ("project (250 KB)", 250 * 1024),
            ("export (2 MB)", 2 * 1024 * 1024),
        ] {
            let p = dir.join("sample.dat");
            let data = vec![b'x'; size];
            let mut times = Vec::with_capacity(20);
            for _ in 0..20 {
                let t0 = Instant::now();
                write_atomic(&p, &data).unwrap();
                times.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let med = times[times.len() / 2];
            let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
            eprintln!("persist fsync {label:<18}: median {med:.2} ms, p95 {p95:.2} ms");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_lock_file_is_exclusive_until_dropped_and_does_not_truncate() {
        let dir = temp_dir("lock");
        let p = dir.join(".restore.lock");
        write_atomic(&p, b"keep").unwrap();

        let guard = try_lock_file(&p).unwrap();
        assert!(matches!(
            try_lock_file(&p),
            Err(fs::TryLockError::WouldBlock)
        ));
        drop(guard);

        let guard2 = try_lock_file(&p).unwrap();
        drop(guard2);
        assert_eq!(fs::read(&p).unwrap(), b"keep");
        let _ = fs::remove_dir_all(&dir);
    }
}
