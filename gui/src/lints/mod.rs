//! Source lints run as tests: each reads the GUI's (and for `app`, the core's) code and fails on a pattern the architecture
//! rules forbid. `app`: `App` structure, threads, environment reads, `.unwrap()`/`.expect()` outside tests; `colour` and
//! `style`: colours, shapes and sizes come from the theme; `disabled`: a greyed-out control says why; `writers`: who may
//! write a project.
//!
//! The lints skip test code: `#[cfg(test)] mod … { }` blocks inside a file, and files that only tests compile (a module's
//! tests moved to `<module>/tests.rs`, or a `tests/` folder). A file counts as test-only by [`is_test_file`] only when its
//! parent declares the `tests` module under exactly `#[cfg(test)]`; the name alone never exempts code.
//! `every_test_named_file_is_compiled_only_for_tests` fails on a `tests.rs` or `tests/` file that production compiles.

use std::path::Path;

/// Whether `rel` (a path relative to a crate's `src/`, with `/`) is compiled only for tests: it is `tests.rs` or lies under a
/// `tests/` folder, and the parent module declares that `tests` module under `#[cfg(test)]`.
pub(crate) fn is_test_file(src_root: &Path, rel: &str) -> bool {
    let Some(parent) = tests_parent(rel) else {
        return false;
    };
    parent
        .iter()
        .filter_map(|p| std::fs::read_to_string(src_root.join(p)).ok())
        .any(|text| declares_tests_under_cfg_test(&text))
}

/// The files that may declare the `tests` module that `rel` belongs to (`a/b/tests.rs` or `a/b/tests/…` → `a/b.rs` or
/// `a/b/mod.rs`; at the crate root `main.rs` or `lib.rs`), or `None` when `rel` is not named like test code.
fn tests_parent(rel: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = rel.split('/').collect();
    let k = parts.iter().enumerate().position(|(i, p)| {
        (*p == "tests.rs" && i + 1 == parts.len()) || (*p == "tests" && i + 1 < parts.len())
    })?;
    if k == 0 {
        return Some(vec!["main.rs".into(), "lib.rs".into()]);
    }
    let dir = parts[..k].join("/");
    Some(vec![format!("{dir}.rs"), format!("{dir}/mod.rs")])
}

/// Whether `src` declares `mod tests;` (any visibility) with `#[cfg(test)]` among its attributes, on the same line or the
/// attribute lines just above. `#[cfg(not(test))]`, `#[cfg(any(test, …))]` and an inline `mod tests { … }` do not count.
pub(crate) fn declares_tests_under_cfg_test(src: &str) -> bool {
    let lines: Vec<&str> = src.lines().map(str::trim).collect();
    for (i, line) in lines.iter().enumerate() {
        let decl = line.rsplit(']').next().unwrap_or(line).trim();
        let decl = decl
            .strip_prefix("pub(crate) ")
            .or_else(|| decl.strip_prefix("pub(super) "))
            .or_else(|| decl.strip_prefix("pub "))
            .unwrap_or(decl);
        if decl != "mod tests;" {
            continue;
        }
        if line.starts_with("#[cfg(test)]") {
            return true;
        }
        let mut j = i;
        while j > 0 && lines[j - 1].starts_with("#[") {
            j -= 1;
            if lines[j] == "#[cfg(test)]" {
                return true;
            }
        }
    }
    false
}

mod app;
pub(crate) mod colour;
mod disabled;
mod style;
mod usage;
mod writers;

#[cfg(test)]
mod tests;
