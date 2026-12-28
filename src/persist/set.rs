//! Several files that belong together: all of them are written, or none is changed.
use super::{create_temp, dir_of, name_of, replace_file, resolve_target};
use crate::i18n::tr_f;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// Why the files were not written.
#[derive(Debug)]
pub struct SetError {
    /// The file it went wrong with.
    pub file: PathBuf,
    pub error: io::Error,
    /// The files that are new and could not be put back as they were. Nearly always none.
    pub changed: Vec<PathBuf>,
}

impl SetError {
    /// What to tell the person: which file, why, and what is in the folder now.
    pub fn note(&self) -> String {
        let file = self.file.display();
        if self.changed.is_empty() {
            return tr_f(
                "{file}: {e}. No file was written or changed.",
                &[("file", &file), ("e", &self.error)],
            );
        }
        let names: Vec<_> = self.changed.iter().map(|p| name_of(p)).collect();
        tr_f(
            "{file}: {e}. These files are new and could not be put back, so do not use them with the others: {names}.",
            &[("file", &file), ("e", &self.error), ("names", &names.join(", "))],
        )
    }
}

/// A file on its way: written beside its target, and what stood there before.
struct Staged<'a> {
    path: &'a Path,
    target: PathBuf,
    new: PathBuf,
    /// The old file under another name; none when there was none.
    old: Option<PathBuf>,
}

/// Writes `files` with `write`, all of them or none: each goes to a temporary file in its folder first, and only when all are
/// complete do they take their places. When one cannot, those that did are put back as they were. (A computer that stops
/// between two of those renames is not covered.) The same as [`super::write_atomic_with`] for symlinks and permissions.
pub fn write_all<T>(
    files: &[(PathBuf, T)],
    mut write: impl FnMut(usize, &T, &mut File) -> io::Result<()>,
) -> Result<(), SetError> {
    let mut staged: Vec<Staged> = Vec::with_capacity(files.len());
    let done = (files.iter().enumerate())
        .try_for_each(|(i, (path, what))| {
            stage(path, |f| write(i, what, f))
                .map(|s| staged.push(s))
                .map_err(|error| failed(path, error, vec![]))
        })
        .and_then(|()| match staged.len() {
            // one file takes its place in one step
            1 => Ok(()),
            _ => keep_old(&mut staged),
        })
        .and_then(|()| place(&staged));
    for s in &staged {
        // what is still there: the new ones after a failure, the old ones after a success
        let _ = fs::remove_file(&s.new);
        if let Some(old) = &s.old {
            // the only copy of a file that could not be put back stays
            let stuck =
                (done.as_ref().err()).is_some_and(|e| e.changed.iter().any(|p| p == s.path));
            if !stuck {
                let _ = fs::remove_file(old);
            }
        }
    }
    done
}

fn failed(path: &Path, error: io::Error, changed: Vec<PathBuf>) -> SetError {
    SetError {
        file: path.to_path_buf(),
        error,
        changed,
    }
}

fn stage(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<Staged<'_>> {
    let target = resolve_target(path)?;
    let (new, mut file) = create_temp(dir_of(&target), &name_of(&target))?;
    let written = (|| {
        if let Ok(old) = fs::metadata(&target) {
            let _ = file.set_permissions(old.permissions());
        }
        write(&mut file)?;
        file.sync_all()
    })();
    drop(file);
    if let Err(e) = written {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    Ok(Staged {
        path,
        target,
        new,
        old: None,
    })
}

/// Gives every file that is about to be replaced a second name, so that it can be put back.
fn keep_old(staged: &mut [Staged]) -> Result<(), SetError> {
    for s in staged {
        let kept = (|| {
            if !s.target.try_exists()? {
                return Ok(None);
            }
            let (old, file) = create_temp(dir_of(&s.target), &name_of(&s.target))?;
            drop(file);
            // a second name for the same file where the disk knows that, else a copy
            let linked = fs::remove_file(&old).and_then(|()| fs::hard_link(&s.target, &old));
            if let Err(e) = linked.or_else(|_| fs::copy(&s.target, &old).map(|_| ())) {
                let _ = fs::remove_file(&old);
                return Err(e);
            }
            Ok(Some(old))
        })();
        s.old = kept.map_err(|e| failed(s.path, e, vec![]))?;
    }
    Ok(())
}

fn place(staged: &[Staged]) -> Result<(), SetError> {
    for (i, s) in staged.iter().enumerate() {
        if let Err(error) = replace_file(&s.new, &s.target) {
            let stuck = staged[..i].iter().rev().filter(|s| {
                let back = match &s.old {
                    Some(old) => replace_file(old, &s.target),
                    None => fs::remove_file(&s.target),
                };
                back.is_err()
            });
            let changed = stuck.map(|s| s.path.to_path_buf()).collect();
            return Err(failed(s.path, error, changed));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("patio-set-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn content(dir: &Path) -> Vec<(String, String)> {
        let mut v: Vec<_> = (fs::read_dir(dir).unwrap())
            .map(|e| e.unwrap().path())
            .map(|p| {
                (
                    name_of(&p),
                    fs::read_to_string(&p).unwrap_or("a folder".into()),
                )
            })
            .collect();
        v.sort();
        v
    }

    fn all(dir: &Path, names: &[&'static str]) -> Result<(), SetError> {
        let files: Vec<_> = names.iter().map(|n| (dir.join(n), *n)).collect();
        write_all(&files, |_, text, f| match *text {
            "full" => Err(io::Error::other("no space left")),
            text => write!(f, "new {text}"),
        })
    }

    #[test]
    fn all_files_are_written_and_nothing_else_stays() {
        let d = folder("all");
        fs::write(d.join("b"), "old b").unwrap();
        all(&d, &["a", "b", "c"]).unwrap();
        all(&d, &["a"]).unwrap();
        let want = ["a", "b", "c"].map(|n| (n.to_owned(), format!("new {n}")));
        assert_eq!(content(&d), want);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Whether writing fails (a full disk) or a file cannot take its place (a folder of that name), first, between or last: the
    /// folder is as it was, and the message names the file.
    #[test]
    fn a_failure_leaves_the_folder_as_it_was() {
        let d = folder("none");
        fs::write(d.join("a"), "old a").unwrap();
        fs::write(d.join("c"), "old c").unwrap();
        fs::create_dir(d.join("taken")).unwrap();
        let before = content(&d);
        for bad in ["full", "taken"] {
            for names in [[bad, "a", "b"], ["a", bad, "b"], ["b", "c", bad]] {
                let e = all(&d, &names).unwrap_err();
                assert_eq!((name_of(&e.file).as_str(), e.changed.len()), (bad, 0));
                assert!(e.note().contains(bad) && e.note().contains("No file was written"));
                assert_eq!(content(&d), before, "{names:?}");
            }
        }
        fs::remove_dir_all(&d).unwrap();
    }

    /// The last rename itself fails, after the others took their places.
    #[test]
    fn files_that_took_their_places_are_put_back() {
        let d = folder("back");
        fs::write(d.join("a"), "old a").unwrap();
        let before = content(&d);
        let made = |n: &str| stage(&d.join(n), |f| f.write_all(b"new")).map(|s| (s.target, s.new));
        let (a, b, c) = (made("a").unwrap(), made("b").unwrap(), made("c").unwrap());
        fs::remove_file(&c.1).unwrap();
        let paths = [d.join("a"), d.join("b"), d.join("c")];
        let mut staged: Vec<_> = (paths.iter().zip([a, b, c]))
            .map(|(path, (target, new))| Staged {
                path,
                target,
                new,
                old: None,
            })
            .collect();
        keep_old(&mut staged).unwrap();
        let e = place(&staged).unwrap_err();
        assert_eq!((name_of(&e.file).as_str(), e.changed.len()), ("c", 0));
        assert_eq!(content(&d), before);
        fs::remove_dir_all(&d).unwrap();
    }
}
