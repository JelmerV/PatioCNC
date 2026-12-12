//! Negative controls for the test-file rule: a name alone never exempts code from the lints.
use super::{declares_tests_under_cfg_test, is_test_file};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static TREES: AtomicUsize = AtomicUsize::new(0);

#[test]
fn only_an_exact_cfg_test_declaration_counts() {
    assert!(declares_tests_under_cfg_test(
        "fn a() {}\n#[cfg(test)]\nmod tests;\n"
    ));
    assert!(declares_tests_under_cfg_test("#[cfg(test)] mod tests;"));
    assert!(declares_tests_under_cfg_test(
        "#[cfg(test)]\n#[allow(clippy::unwrap_used)]\npub(crate) mod tests;"
    ));
    assert!(
        !declares_tests_under_cfg_test("mod tests;"),
        "no cfg at all"
    );
    assert!(!declares_tests_under_cfg_test("pub mod tests;"));
    assert!(!declares_tests_under_cfg_test(
        "#[cfg(not(test))]\nmod tests;"
    ));
    assert!(!declares_tests_under_cfg_test(
        "#[cfg(any(test, feature = \"x\"))]\nmod tests;"
    ));
    assert!(
        !declares_tests_under_cfg_test("#[cfg(test)]\nfn helper() {}\nmod tests;"),
        "the cfg belongs to another item"
    );
    assert!(
        !declares_tests_under_cfg_test("#[cfg(test)]\nmod tests {\n}"),
        "an inline module is not a file"
    );
    assert!(!declares_tests_under_cfg_test("#[cfg(test)]\nmod other;"));
}

/// A throwaway `src/` with the given files.
fn tree(files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "patiocnc-lint-tree-{}-{}",
        std::process::id(),
        TREES.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    root
}

fn check(root: &Path, rel: &str) -> bool {
    is_test_file(root, rel)
}

#[test]
fn a_tests_file_is_test_only_only_when_its_parent_says_so() {
    let ok = tree(&[
        ("foo.rs", "#[cfg(test)]\nmod tests;\n"),
        ("foo/tests.rs", ""),
    ]);
    assert!(check(&ok, "foo/tests.rs"));
    let prod = tree(&[
        ("bar.rs", "mod tests;\n"),
        ("bar/tests.rs", "pub fn shipped() {}\n"),
    ]);
    assert!(
        !check(&prod, "bar/tests.rs"),
        "compiled in production: must be linted"
    );
    let missing = tree(&[("baz/tests.rs", "")]);
    assert!(!check(&missing, "baz/tests.rs"), "no parent declaration");
    let modrs = tree(&[
        ("qux/mod.rs", "#[cfg(test)]\nmod tests;\n"),
        ("qux/tests.rs", ""),
    ]);
    assert!(check(&modrs, "qux/tests.rs"));
}

#[test]
fn a_tests_folder_inherits_its_declaration() {
    let ok = tree(&[
        ("post/mod.rs", "#[cfg(test)]\nmod tests;\n"),
        ("post/tests/mod.rs", "mod a;\n"),
        ("post/tests/a.rs", ""),
    ]);
    assert!(check(&ok, "post/tests/a.rs"));
    let prod = tree(&[
        ("post2/mod.rs", "pub mod tests;\n"),
        ("post2/tests/a.rs", ""),
    ]);
    assert!(!check(&prod, "post2/tests/a.rs"));
}

#[test]
fn ordinary_names_are_never_test_only() {
    let root = tree(&[("contests.rs", ""), ("tests_helper.rs", "")]);
    for rel in [
        "contests.rs",
        "tests_helper.rs",
        "a/latests.rs",
        "testsuite/x.rs",
    ] {
        assert!(!check(&root, rel), "{rel}");
    }
}

/// Every file named like test code in both crates is declared under `#[cfg(test)]`, so no production code sits in one.
#[test]
fn every_test_named_file_is_compiled_only_for_tests() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut bad = Vec::new();
    for root in [manifest.join("src"), manifest.join("../src")] {
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let rel = p
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let named = rel == "tests.rs"
                    || rel.ends_with("/tests.rs")
                    || rel.starts_with("tests/")
                    || rel.contains("/tests/");
                if named && p.extension().is_some_and(|x| x == "rs") && !is_test_file(&root, &rel) {
                    bad.push(format!("{}", p.display()));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "files named like tests but compiled in production (declare them `#[cfg(test)] mod tests;`, or rename them):\n{}",
        bad.join("\n")
    );
}
