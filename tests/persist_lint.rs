//! Every file the app and `patio-gcode` write goes through `patiocnc_core::persist` (atomic temp-file + sync + rename).
//! This test scans `src/` and `gui/src/` outside tests for direct `fs::write`, `File::create`, and writing `OpenOptions`.
//!
//! Allowlist:
//! - `src/persist.rs`: the atomic writer itself.
//! - `src/bin/patio-i18n.rs`: maintainer-only locale extraction tool.
//! - `gui/src/recovery.rs` lock file (`lock_path`): OS advisory lock, never holds user data.
//! - `gui/src/usage/journal.rs` day file (`append`): the usage journal is append-only by design. Rewriting
//!   up to 50 MB atomically every few minutes would cost more than the record is worth, and the reader counts
//!   a torn last line as one bad line ([usage plan](../docs/plans/usage.md)).
//! - `gui/src/scenes/showcase.rs` frames (`pipe`): a named pipe to ffmpeg while a video is recorded, not a file.

use std::path::{Path, PathBuf};

/// Test-only modules in `gui/src/` (compiled under `#[cfg(test)]`).
const GUI_TEST_ONLY: &[&str] = &[
    "gui/src/app/shared_geometry_tests.rs",
    "gui/src/audit.rs",
    "gui/src/fuzz.rs",
    "gui/src/lints/app.rs",
    "gui/src/lints/disabled.rs",
    "gui/src/lints/writers.rs",
    "gui/src/perf.rs",
    "gui/src/tips.rs",
    "gui/src/walkthrough.rs",
    "gui/src/walkthrough/panel_intents.rs",
    "gui/src/workspace_gates.rs",
];

/// Whether `rel` (from the repository root, under `src/` or `gui/src/`) is compiled only for tests: it is a `tests.rs` or
/// under a `tests/` folder, and its parent module declares `#[cfg(test)] mod tests;`. The same rule as
/// `gui/src/lints/mod.rs::is_test_file`; a name alone never exempts code.
fn is_test_file(repo: &Path, rel: &str) -> bool {
    let Some((src, inner)) = ["gui/src/", "src/"]
        .iter()
        .find_map(|p| rel.strip_prefix(p).map(|inner| (repo.join(p), inner)))
    else {
        return false;
    };
    let parts: Vec<&str> = inner.split('/').collect();
    let Some(k) = parts.iter().enumerate().position(|(i, p)| {
        (*p == "tests.rs" && i + 1 == parts.len()) || (*p == "tests" && i + 1 < parts.len())
    }) else {
        return false;
    };
    let parents = if k == 0 {
        vec!["main.rs".to_string(), "lib.rs".to_string()]
    } else {
        let dir = parts[..k].join("/");
        vec![format!("{dir}.rs"), format!("{dir}/mod.rs")]
    };
    parents
        .iter()
        .filter_map(|p| std::fs::read_to_string(src.join(p)).ok())
        .any(|text| {
            let lines: Vec<&str> = text.lines().map(str::trim).collect();
            lines.iter().enumerate().any(|(i, l)| {
                let decl = l.rsplit(']').next().unwrap_or(l).trim();
                let decl = decl
                    .strip_prefix("pub(crate) ")
                    .or_else(|| decl.strip_prefix("pub "))
                    .unwrap_or(decl);
                decl == "mod tests;"
                    && (l.starts_with("#[cfg(test)]")
                        || lines[..i]
                            .iter()
                            .rev()
                            .take_while(|a| a.starts_with("#["))
                            .any(|a| *a == "#[cfg(test)]"))
            })
        })
}

#[test]
fn a_tests_file_is_exempt_only_when_declared_under_cfg_test() {
    let repo = std::env::temp_dir().join(format!("patiocnc-persist-lint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&repo);
    for (path, text) in [
        ("src/a.rs", "#[cfg(test)]\nmod tests;\n"),
        ("src/a/tests.rs", ""),
        ("src/b.rs", "mod tests;\n"),
        ("src/b/tests.rs", ""),
        ("gui/src/c/mod.rs", "#[cfg(not(test))]\nmod tests;\n"),
        ("gui/src/c/tests/x.rs", ""),
    ] {
        let p = repo.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    assert!(is_test_file(&repo, "src/a/tests.rs"));
    assert!(
        !is_test_file(&repo, "src/b/tests.rs"),
        "compiled in production"
    );
    assert!(
        !is_test_file(&repo, "gui/src/c/tests/x.rs"),
        "not cfg(test)"
    );
    assert!(!is_test_file(&repo, "src/contests.rs"));
    let _ = std::fs::remove_dir_all(&repo);
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

/// Replaces comments and string literals with spaces (keeping newlines) so substring checks never hit comments or strings.
fn strip_comments_and_strings(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
            while i < b.len() && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
            continue;
        }
        if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let mut depth = 1usize;
            out.extend_from_slice(b"  ");
            i += 2;
            while i < b.len() && depth > 0 {
                if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
                    depth += 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else if b[i] == b'*' && i + 1 < b.len() && b[i + 1] == b'/' {
                    depth -= 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        // Raw string literal: r"...", r#"..."#
        if b[i] == b'r' && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
            let mut j = i + 1;
            while j < b.len() && b[j] == b'#' {
                j += 1;
            }
            if j < b.len() && b[j] == b'"' {
                let hashes = j - (i + 1);
                while i <= j {
                    out.push(b' ');
                    i += 1;
                }
                while i < b.len() {
                    if b[i] == b'"' && b[i + 1..].starts_with(&vec![b'#'; hashes]) {
                        out.extend(std::iter::repeat_n(b' ', hashes + 1));
                        i += hashes + 1;
                        break;
                    }
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
                continue;
            }
        }
        // Normal string literal
        if b[i] == b'"' {
            out.push(b' ');
            i += 1;
            while i < b.len() {
                if b[i] == b'\\' && i + 1 < b.len() {
                    out.push(b' ');
                    out.push(if b[i + 1] == b'\n' { b'\n' } else { b' ' });
                    i += 2;
                } else if b[i] == b'"' {
                    out.push(b' ');
                    i += 1;
                    break;
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
            continue;
        }
        // Char literal (avoid confusing '"' with a string opener)
        if b[i] == b'\'' && i + 2 < b.len() {
            if b[i + 1] == b'\\' && i + 3 < b.len() && b[i + 3] == b'\'' {
                out.extend_from_slice(b"    ");
                i += 4;
                continue;
            } else if b[i + 1] != b'\'' && b[i + 2] == b'\'' {
                out.extend_from_slice(b"   ");
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Drops `#[cfg(test)]` items (modules or functions) from cleaned source, keeping newlines intact.
fn strip_cfg_test(clean: &str) -> String {
    let b = clean.as_bytes();
    let mut out = b.to_vec();
    let mut from = 0;
    while let Some(rel) = clean[from..].find("#[cfg(test)]") {
        let start = from + rel;
        let mut i = start + "#[cfg(test)]".len();
        // Find opening `{` or `;` of the item annotated with `#[cfg(test)]`
        let mut brace = None;
        while i < b.len() {
            if b[i] == b'{' {
                brace = Some(i);
                break;
            }
            if b[i] == b';' {
                i += 1;
                break;
            }
            i += 1;
        }
        if let Some(open) = brace {
            let mut depth = 1usize;
            i = open + 1;
            while i < b.len() && depth > 0 {
                if b[i] == b'{' {
                    depth += 1;
                } else if b[i] == b'}' {
                    depth -= 1;
                }
                i += 1;
            }
        }
        for slot in &mut out[start..i] {
            if *slot != b'\n' {
                *slot = b' ';
            }
        }
        from = i;
    }
    String::from_utf8(out).unwrap_or_default()
}

fn direct_writes_in(rel: &str, src: &str) -> Vec<(usize, &'static str)> {
    let clean = strip_cfg_test(&strip_comments_and_strings(src));
    let mut hits = Vec::new();
    let line_of = |pos: usize| clean[..pos].matches('\n').count() + 1;

    for (pat, label) in [
        ("fs::write(", "fs::write"),
        ("File::create(", "File::create"),
    ] {
        let mut from = 0;
        while let Some(k) = clean[from..].find(pat) {
            let pos = from + k;
            from = pos + pat.len();
            let before = if pos == 0 {
                b' '
            } else {
                clean.as_bytes()[pos - 1]
            };
            if before.is_ascii_alphanumeric() || before == b'_' {
                continue;
            }
            hits.push((line_of(pos), label));
        }
    }

    let mut from = 0;
    while let Some(k) = clean[from..].find("OpenOptions::new()") {
        let pos = from + k;
        from = pos + "OpenOptions::new()".len();
        let stmt_end = clean[pos..].find(';').map_or(clean.len(), |d| pos + d);
        let stmt = &clean[pos..stmt_end];
        let writes = [
            ".write(true)",
            ".create(true)",
            ".append(true)",
            ".truncate(true)",
        ]
        .iter()
        .any(|m| stmt.contains(m));
        if !writes {
            continue;
        }
        // Allowlist: recovery advisory lock file
        if rel == "gui/src/recovery.rs" && stmt.contains("lock_path") {
            continue;
        }
        // Allowlist: append-only usage journal day file
        if rel == "gui/src/usage/journal.rs"
            && stmt.contains(".append(true)")
            && !stmt.contains(".truncate(")
        {
            continue;
        }
        // Allowlist: the named pipe a recorded video goes through
        if rel == "gui/src/scenes/showcase.rs" && stmt.contains("open(&pipe)") {
            continue;
        }
        hits.push((line_of(pos), "OpenOptions(write)"));
    }

    hits.sort_by_key(|h| h.0);
    hits
}

fn all_direct_writes() -> Vec<String> {
    let r = root();
    let mut files = Vec::new();
    collect_rs(&r.join("src"), &mut files);
    collect_rs(&r.join("gui/src"), &mut files);
    // the workspace's other crates (patio-verify) may not write files either
    collect_rs(&r.join("crates"), &mut files);
    assert!(
        files
            .iter()
            .any(|f| f.starts_with(r.join("crates/patio-verify/src"))),
        "patio-verify is scanned"
    );
    files.sort();
    let mut found = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&r)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "src/persist.rs"
            || rel == "src/bin/patio-i18n.rs"
            || GUI_TEST_ONLY.contains(&rel.as_str())
            || is_test_file(&r, &rel)
        {
            continue;
        }
        let src = std::fs::read_to_string(&f).unwrap();
        for (line, what) in direct_writes_in(&rel, &src) {
            found.push(format!("{rel}:{line}: {what}"));
        }
    }
    found
}

#[test]
fn every_file_write_goes_through_persist() {
    let found = all_direct_writes();
    assert!(
        found.is_empty(),
        "{} direct file write(s) bypass patiocnc_core::persist:\n{}",
        found.len(),
        found.join("\n")
    );
}

#[test]
fn persist_lint_catches_writes_and_skips_comments_and_tests() {
    let sample = r#"
        // std::fs::write("ignored", b"x");
        fn a() { std::fs::write("x", b"y").unwrap(); }
        fn b() { let _ = std::fs::File::create("x"); }
        fn c() { let _ = std::fs::OpenOptions::new().write(true).open("x"); }
        fn d() { let _ = std::fs::OpenOptions::new().read(true).open("x"); }
        #[cfg(test)]
        mod tests {
            fn t() { std::fs::write("ok_in_test", b"z").unwrap(); }
        }
    "#;
    let hits = direct_writes_in("src/example.rs", sample);
    assert_eq!(hits.len(), 3, "{hits:?}");
}
