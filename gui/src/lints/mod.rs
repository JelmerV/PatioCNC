//! Source lints run as tests: each reads the GUI's (and for `app`, the core's) code and fails on a pattern the architecture
//! rules forbid. `app`: `App` structure, threads, environment reads, `.unwrap()`/`.expect()` outside tests; `colour` and
//! `style`: colours, shapes and sizes come from the theme; `disabled`: a greyed-out control says why.
/// Test-only source by its path (relative to a crate's `src/`): a module's tests moved out of the file into `tests.rs`
/// next to it, or anything under a `tests/` folder. Lints skip these as they skip `#[cfg(test)] mod` blocks inside a file.
pub(crate) fn is_test_file(rel: &str) -> bool {
    rel == "tests.rs"
        || rel.ends_with("/tests.rs")
        || rel.starts_with("tests/")
        || rel.contains("/tests/")
}

mod app;
pub(crate) mod colour;
mod disabled;
mod style;
