//! Architecture lints for `App` (the GUI's shared state).
//!
//! Each check records today's baseline ceiling in Phase 0 and tightens as its phase lands:
//! - `thread::spawn` / `thread::Builder`: tightened in Phase 2a to `gui/src/jobs.rs` only.
//! - `env::var` / `env::var_os` under `gui/src/app/`: tightened in Phase 4 to 0.
//! - `&mut App` function signatures outside `gui/src/app/`: converted to a shrinking allowlist in Phase 5a–5e.
//! - `.unwrap()` / `.expect()` outside tests: replaced by `#![deny(clippy::unwrap_used, clippy::expect_used)]` in Phase 6.
//!
//! `.unwrap_or()`, `.unwrap_or_default()` and `.unwrap_or_else()` are deliberately *not* linted: they cannot panic,
//! they are how `get`/`entry` results are consumed, and there are several hundred of them. Production code uses
//! `Result`/`Option` combinators or safe fallbacks instead of `.unwrap()`/`.expect()` — see `clippy.toml`.

use std::path::{Path, PathBuf};

const GUI_TEST_ONLY: &[&str] = &[
    "app/shared_geometry_tests.rs",
    "audit.rs",
    "fuzz.rs",
    "lints/app.rs",
    "lints/disabled.rs",
    "perf.rs",
    "tips.rs",
    "walkthrough.rs",
    "walkthrough/panel_intents.rs",
];

const CORE_TEST_ONLY: &[&str] = &[];

/// Whether `rel` (relative to `root`) is test-only code: listed, or a file only tests compile ([`super::is_test_file`]).
fn is_test_only(list: &[&str], root: &Path, rel: &str) -> bool {
    list.contains(&rel) || super::is_test_file(root, rel)
}

fn gui_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn core_src() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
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

/// Replaces comments and string literals with spaces while preserving line numbers.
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

/// Drops `#[cfg(test)]` items from cleaned source, keeping newlines intact.
fn strip_cfg_test(clean: &str) -> String {
    let b = clean.as_bytes();
    let mut out = b.to_vec();
    let mut from = 0;
    while let Some(rel) = clean[from..].find("#[cfg(test)]") {
        let start = from + rel;
        let mut i = start + "#[cfg(test)]".len();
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

fn prod_code(src: &str) -> String {
    strip_cfg_test(&strip_comments_and_strings(src))
}

/// Every crate root in the workspace, read from the two `Cargo.toml` manifests rather than hard-coded, so a new
/// binary or library cannot slip past the deny-attribute check by not being in a list someone forgot to update.
fn crate_roots(repo_root: &Path) -> Vec<String> {
    let mut roots = Vec::new();
    for (manifest, prefix) in [
        (repo_root.join("Cargo.toml"), ""),
        (repo_root.join("gui/Cargo.toml"), "gui/"),
    ] {
        let Ok(src) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        // a `[[bin]]`/`[lib]` block names its entry point; a bare package has `src/main.rs` or `src/lib.rs` as its target.
        // A `[[test]]` block is a test binary, not a production crate root.
        let mut in_test = false;
        for line in src.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_test = line == "[[test]]";
            }
            if in_test {
                continue;
            }
            if let Some(path) = line.strip_prefix("path = ") {
                let path = path.trim().trim_matches('"');
                if path.ends_with(".rs") {
                    roots.push(format!("{prefix}{path}"));
                }
            }
        }
        let src_dir = manifest.parent().unwrap();
        let (main, lib) = (src_dir.join("src/main.rs"), src_dir.join("src/lib.rs"));
        let main_rel = format!("{prefix}src/main.rs");
        let lib_rel = format!("{prefix}src/lib.rs");
        if main.is_file() && !roots.iter().any(|r| r == &main_rel) {
            roots.push(main_rel);
        }
        if lib.is_file() && !roots.iter().any(|r| r == &lib_rel) {
            roots.push(lib_rel);
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

fn find_pattern(clean: &str, pat: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut from = 0;
    while let Some(k) = clean[from..].find(pat) {
        let pos = from + k;
        from = pos + pat.len();
        let line = clean[..pos].matches('\n').count() + 1;
        lines.push(line);
    }
    lines
}

/// Finds non-test `fn <name>(... &mut App ...)` signatures in `clean`.
fn mut_app_fns(clean: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let b = clean.as_bytes();
    let mut from = 0;
    while let Some(k) = clean[from..].find("fn ") {
        let pos = from + k;
        from = pos + 3;
        let before = if pos == 0 { b' ' } else { b[pos - 1] };
        if before.is_ascii_alphanumeric() || before == b'_' {
            continue;
        }
        let mut i = pos + 3;
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
            i += 1;
        }
        if i == name_start {
            continue;
        }
        let name = &clean[name_start..i];
        // Skip optional generics <...>
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == b'<' {
            let mut depth = 1usize;
            i += 1;
            while i < b.len() && depth > 0 {
                if b[i] == b'<' {
                    depth += 1;
                } else if b[i] == b'>' {
                    depth -= 1;
                }
                i += 1;
            }
        }
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'(' {
            continue;
        }
        let open = i;
        let mut depth = 1usize;
        i += 1;
        while i < b.len() && depth > 0 {
            if b[i] == b'(' {
                depth += 1;
            } else if b[i] == b')' {
                depth -= 1;
            }
            i += 1;
        }
        let params = &clean[open..i];
        let compact: String = params.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.contains("&mutApp")
            || compact.contains("&mutcrate::app::App")
            || compact.contains("&mutapp::App")
        {
            let line = clean[..pos].matches('\n').count() + 1;
            out.push((line, name.to_string()));
        }
    }
    out
}

#[test]
fn threads_only_in_jobs() {
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    files.sort();
    let mut stray = Vec::new();
    let mut in_jobs = 0usize;
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_only(GUI_TEST_ONLY, &gui_src(), &rel) {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for pat in ["thread::spawn", "thread::Builder"] {
            for line in find_pattern(&clean, pat) {
                if rel == "jobs.rs" {
                    in_jobs += 1;
                } else {
                    stray.push(format!("gui/src/{rel}:{line}: {pat}"));
                }
            }
        }
    }
    assert!(
        in_jobs >= 1,
        "expected gui/src/jobs.rs to own thread creation"
    );
    assert!(
        stray.is_empty(),
        "direct thread creation outside gui/src/jobs.rs:\n{}",
        stray.join("\n")
    );
}

#[test]
fn no_env_reads_in_app() {
    let root = gui_src().join("app");
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    files.sort();
    let mut found = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "shared_geometry_tests.rs" {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for pat in ["env::var(", "env::var_os("] {
            for line in find_pattern(&clean, pat) {
                found.push(format!("gui/src/app/{rel}:{line}: {pat}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "env reads in gui/src/app/ (move to gui/src/scenes.rs):\n{}",
        found.join("\n")
    );
}

/// The document is `patiocnc_core::document::Document` (the core has no egui, so the compiler keeps it free of the interface): the
/// GUI does not grow a document of its own again.
#[test]
fn the_document_lives_in_the_core() {
    assert!(
        !gui_src().join("app/document.rs").exists(),
        "gui/src/app/document.rs is back: the document lives in src/document.rs"
    );
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    let mut found = vec![];
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        for line in find_pattern(
            &prod_code(&std::fs::read_to_string(&f).unwrap()),
            "struct Document",
        ) {
            found.push(format!("gui/src/{rel}:{line}"));
        }
    }
    assert!(
        found.is_empty(),
        "a Document type in the GUI:
{}",
        found.join(
            "
"
        )
    );
}

#[test]
fn mut_app_functions_allowlist() {
    const ALLOWED: &[(&str, &str)] = &[
        ("app/edit.rs", "run_tool"),
        ("array.rs", "dialog"),
        ("backup.rs", "window"),
        ("boxgen.rs", "dialog"),
        ("canvas/backdrop.rs", "bd_press"),
        ("canvas/backdrop.rs", "scale_dialog"),
        ("canvas/draw.rs", "commit_draw"),
        ("canvas/handles.rs", "rotate_popup"),
        ("canvas/handles.rs", "selection_bar"),
        ("canvas/mod.rs", "canvas"),
        ("canvas/mod.rs", "finish_poly"),
        ("canvas/mod.rs", "handle_keys"),
        ("canvas/nodes.rs", "enter_node_edit"),
        ("canvas/nodes.rs", "node_interaction"),
        ("canvas/nodes.rs", "node_keys"),
        ("canvas/nodes.rs", "set_mode"),
        ("canvas/palette.rs", "overlays"),
        ("canvas/palette.rs", "palette_group"),
        ("canvas/palette.rs", "selection_menu"),
        ("canvas/palette.rs", "tool_options_bar"),
        ("canvas/snap.rs", "read"),
        ("canvas/tabs.rs", "tab_bar"),
        ("canvas/tabs.rs", "tab_interaction"),
        ("checkui.rs", "export_gate"),
        ("cleanup.rs", "dialog"),
        ("combine.rs", "dialog"),
        ("commands.rs", "window"),
        ("compareui.rs", "window"),
        ("corners.rs", "dialog"),
        ("csd.rs", "header"),
        ("dynin.rs", "add_points"),
        ("dynin.rs", "drive"),
        ("editpoints.rs", "dialog"),
        ("exportui.rs", "window"),
        ("fingers.rs", "dialog"),
        ("histui.rs", "window"),
        ("machmgr.rs", "body"),
        ("machmgr.rs", "footer"),
        ("machmgr.rs", "form"),
        ("machmgr.rs", "machine_manager"),
        ("nest.rs", "dialog"),
        ("offset.rs", "dialog"),
        ("panels/dialogs.rs", "confirm_dialog"),
        ("panels/dialogs.rs", "status_bar"),
        ("panels/menu.rs", "menu_bar"),
        ("panels/mod.rs", "right_panel"),
        ("panels/project/mod.rs", "left_panel"),
        ("panels/project/mod.rs", "ops_panel"),
        ("panels/project/mod.rs", "project_panel"),
        ("posttab.rs", "act"),
        ("posttab.rs", "post_tab"),
        ("prefwin.rs", "dialog"),
        ("presetui.rs", "panel"),
        ("preview.rs", "preview"),
        ("recovery.rs", "dialog"),
        ("setup.rs", "window"),
        ("text.rs", "begin_edit"),
        ("text.rs", "dialog"),
        ("text.rs", "place"),
        ("toolmgr.rs", "body"),
        ("toolmgr.rs", "tool_buttons"),
        ("toolmgr.rs", "tool_form"),
        ("toolmgr.rs", "tool_list"),
        ("toolmgr.rs", "tool_manager"),
        ("view3d.rs", "ensure_prep"),
        ("view3d.rs", "prepare"),
        ("view3d.rs", "preview"),
        ("view3d.rs", "sync"),
        ("viewcube.rs", "show"),
    ];
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    files.sort();
    let mut found: Vec<(String, String)> = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_only(GUI_TEST_ONLY, &gui_src(), &rel) {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for (_line, name) in mut_app_fns(&clean) {
            found.push((rel.clone(), name));
        }
    }
    found.sort();
    let allowed: Vec<(String, String)> = ALLOWED
        .iter()
        .map(|(f, n)| ((*f).to_string(), (*n).to_string()))
        .collect();
    let unexpected: Vec<_> = found
        .iter()
        .filter(|x| !allowed.contains(x))
        .map(|(f, n)| format!("gui/src/{f}: {n}"))
        .collect();
    let stale: Vec<_> = allowed
        .iter()
        .filter(|x| !found.contains(x))
        .map(|(f, n)| format!("gui/src/{f}: {n}"))
        .collect();
    assert!(
        unexpected.is_empty(),
        "new &mut App functions not in allowlist:\n{}",
        unexpected.join("\n")
    );
    assert!(
        stale.is_empty(),
        "stale entries in &mut App allowlist (remove them!):\n{}",
        stale.join("\n")
    );
}

#[test]
fn no_unwrap_outside_tests_and_toolpath() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let clippy_toml = std::fs::read_to_string(repo_root.join("clippy.toml"))
        .expect("clippy.toml must exist at workspace root");
    assert!(
        clippy_toml.contains("allow-unwrap-in-tests = true"),
        "clippy.toml must enable allow-unwrap-in-tests = true"
    );
    assert!(
        clippy_toml.contains("allow-expect-in-tests = true"),
        "clippy.toml must enable allow-expect-in-tests = true"
    );

    for crate_root in crate_roots(&repo_root) {
        let src = std::fs::read_to_string(repo_root.join(&crate_root))
            .unwrap_or_else(|e| panic!("cannot read {crate_root}: {e}"));
        assert!(
            src.contains("#![deny(clippy::unwrap_used, clippy::expect_used)]"),
            "{crate_root} must declare #![deny(clippy::unwrap_used, clippy::expect_used)]"
        );
        assert!(
            !src.contains("clippy::too_many_arguments") && !src.contains("clippy::type_complexity"),
            "{crate_root} must not keep crate-wide too_many_arguments or type_complexity allows"
        );
    }

    let mut core_hits = Vec::new();
    let mut core_files = Vec::new();
    collect_rs(&core_src(), &mut core_files);
    core_files.sort();
    for f in core_files {
        let rel = f
            .strip_prefix(core_src())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "toolpath.rs"
            || rel.starts_with("toolpath/")
            || is_test_only(CORE_TEST_ONLY, &core_src(), &rel)
        {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for line in find_pattern(&clean, ".unwrap()") {
            core_hits.push(format!("src/{rel}:{line}"));
        }
    }

    let mut gui_hits = Vec::new();
    let mut gui_files = Vec::new();
    collect_rs(&gui_src(), &mut gui_files);
    gui_files.sort();
    for f in gui_files {
        let rel = f
            .strip_prefix(gui_src())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_only(GUI_TEST_ONLY, &gui_src(), &rel) {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for line in find_pattern(&clean, ".unwrap()") {
            gui_hits.push(format!("gui/src/{rel}:{line}"));
        }
    }

    assert!(
        core_hits.is_empty(),
        "production .unwrap() in core outside src/toolpath.rs:\n{}",
        core_hits.join("\n")
    );
    assert!(
        gui_hits.is_empty(),
        "production .unwrap() in gui:\n{}",
        gui_hits.join("\n")
    );
}

/// The `expect_used` half of [`no_unwrap_outside_tests_and_toolpath`]. The lint attributes are asserted above, but a
/// `#[allow(clippy::expect_used)]` on a module, or a crate root that loses the attribute, would quietly restore the
/// panics this sprint removed, so the source is scanned as well. `.expect("reason")` stays legal in tests, and
/// `toolpath/` keeps its `unwrap_used` exemption from the toolpath-pipeline sprint — but not an `expect_used` one.
#[test]
fn no_expect_outside_tests() {
    let mut hits = Vec::new();
    for (root, test_only) in [(core_src(), CORE_TEST_ONLY), (gui_src(), GUI_TEST_ONLY)] {
        let mut files = Vec::new();
        collect_rs(&root, &mut files);
        files.sort();
        for f in files {
            let rel = f
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if is_test_only(test_only, &root, &rel) {
                continue;
            }
            let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
            for line in find_pattern(&clean, ".expect(") {
                hits.push(format!("{rel}:{line}"));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "production .expect() (a panic) in:\n{}\nuse Result/Option combinators, or `unwrap_or*` when there is a sensible value",
        hits.join("\n")
    );
}

/// Finding 2c: [`crate::app::Chrome::new`] is a long field-by-field initializer.
///
/// The compiler already rejects a *missing* field in a struct literal, but it accepts a field whose value is
/// `Default::default()` — which is what a contributor writes when copying the neighbouring lines and then forgets to
/// give the new field a real value. This fails on any field the constructor leaves at its default while its siblings
/// are given real values, so a new field shows up in the diff of *this test* rather than in a bug report.
///
/// The check is source-level on purpose: it needs to see *how* each field was initialised, which a round-trip through
/// `Serialize`/`Deserialize` cannot show.
#[test]
fn every_part_constructor_sets_the_fields_it_names() {
    fn is_silent(value: &str) -> bool {
        let v = value.trim();
        v.starts_with("Default::default()")
    }
    let src = std::fs::read_to_string(gui_src().join("app/chrome.rs")).unwrap();
    let clean = prod_code(&src);
    let body = clean
        .split("pub fn new() -> Self {")
        .nth(1)
        .expect("Chrome::new is where the review says it is")
        .split("    }\n")
        .next()
        .unwrap();
    let silent: Vec<&str> = body
        .lines()
        .filter_map(|l| {
            l.split_once(':')
                .map(|(name, value)| (name.trim(), value.trim()))
        })
        .filter(|(name, _)| !name.is_empty() && !name.contains(' ') && !name.starts_with('<'))
        .filter(|(_, value)| is_silent(value))
        .map(|(name, _)| name)
        .collect();
    // Fields that really are at their default in a fresh window, each with the reason. A new name appearing in the
    // failure list is the "did you mean to leave it unset?" question this test exists to ask.
    const ALLOWED_DEFAULT: &[&str] = &[
        "prefs",        // no preferences loaded yet
        "prefs_saved",  // the on-disk copy, filled by apply_prefs
        "v3",           // the 3D view state, default until the tab is shown
        "export_split", // the split choice, set from preferences
        "commands",     // the command palette, closed
        "setup",        // the setup wizard, not started
        "tour",         // the first-run tour, not started
        "recovery",     // no recovery scan yet
        "win",          // every window starts closed
    ];
    let unexpected: Vec<&&str> = silent
        .iter()
        .filter(|n| !ALLOWED_DEFAULT.contains(n))
        .collect();
    assert!(
        unexpected.is_empty(),
        "Chrome::new leaves these fields at Default::default() — give each a real value or add it to ALLOWED_DEFAULT \
         with a note saying why the default is correct:\n{unexpected:#?}"
    );
}

/// The §4 split moved `Toolpaths`' fields into `ToolpathState` / `ToolpathJobs` / `ExportJobs`. `Toolpaths::new` used to
/// name every field, so a new one showed up in `every_part_constructor_sets_the_fields_it_names`. It now delegates, and
/// `ToolpathState::new` fills its two non-default fields with `..Self::default()` — which means a field added there is
/// silently zero, and nothing fails. This asks the same question one level down: the struct's own `new` must name every
/// field it means to differ from `Default`, and the test pins the fields of each group so a new one is noticed even
/// though the compiler would accept it.
#[test]
fn the_toolpath_groups_are_built_field_by_field() {
    const EXPECTED: &[(&str, &[&str])] = &[
        (
            "ToolpathState",
            &[
                "output",
                "pieces",
                "out_ver",
                "summary",
                "gcode_seen",
                "gcode_part",
                "gen_pending",
                "gen_cache",
                "gen_error",
                "gen_ms",
                "gen_from",
                "out_from",
                "checks",
                "checks_ver",
                "clamp_hits",
            ],
        ),
        (
            "ToolpathJobs",
            &[
                "design_idle",
                "gen_cancel",
                "gen_job",
                "gen_started",
                "checks_job",
                "summary_job",
            ],
        ),
        (
            "ExportJobs",
            &[
                "export_snap",
                "export_job",
                "export_cancel",
                "export_progress",
            ],
        ),
    ];
    let src = std::fs::read_to_string(gui_src().join("app/toolpaths.rs")).unwrap();
    let clean = prod_code(&src);
    for &(group, expected_fields) in EXPECTED {
        let body = clean
            .split(&format!("pub struct {group} {{"))
            .nth(1)
            .unwrap_or_else(|| panic!("{group} is where the split put it"))
            .split('}')
            .next()
            .unwrap();
        let fields: Vec<&str> = body
            .lines()
            .filter_map(|l| l.trim().strip_prefix("pub "))
            .filter_map(|l| l.split_once(':'))
            .map(|(n, _)| n.trim())
            .filter(|n| !n.is_empty() && !n.contains(' '))
            .collect();
        assert_eq!(
            fields, expected_fields,
            "{group}'s fields changed — check whether any new field needs a non-default initial value in `{group}::new` \
             and update EXPECTED"
        );
        // `Default` is only safe when the group's own `new` names the fields that are not zero, and nothing else. A group
        // with no `new` is all-default, which is fine only while every field is genuinely zero in a fresh app.
        let has_new = clean.contains(&format!("impl {group} {{"));
        if group == "ToolpathState" {
            assert!(
                has_new,
                "ToolpathState::new sets gen_pending and gen_cache; it cannot be all-default"
            );
            let new_body = clean
                .split(&format!("impl {group} {{"))
                .nth(1)
                .unwrap()
                .split('}')
                .next()
                .unwrap();
            for named in ["gen_pending", "gen_cache"] {
                assert!(
                    new_body.contains(named),
                    "{group}::new must name {named}, not inherit it from Default"
                );
            }
        } else {
            assert!(!has_new, "{group} is all-default; a `new` that only forwards to Default is a place to forget a field");
        }
    }
}

/// Every production `Job::spawn(..., "<name>", ...)` call must pass a static string literal that fits within Linux's
/// 15-byte `PR_SET_NAME` limit (`crate::jobs::THREAD_NAME_MAX`), rather than checking a hand-maintained list that can
/// drift from actual callsites.
#[test]
fn job_thread_names_fit_the_kernel_limit() {
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    files.sort();
    let mut seen = Vec::new();
    let mut bad = Vec::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if is_test_only(GUI_TEST_ONLY, &gui_src(), &rel) {
            continue;
        }
        let raw = std::fs::read_to_string(&f).unwrap();
        let clean = prod_code(&raw);
        assert_eq!(
            clean.len(),
            raw.len(),
            "prod_code must preserve byte offsets for {rel}"
        );
        let mut from = 0;
        while let Some(k) = clean[from..].find("Job::spawn(") {
            let pos = from + k;
            from = pos + "Job::spawn(".len();
            let line = clean[..pos].matches('\n').count() + 1;
            let after_args = &raw[from..];
            let Some((_, rest)) = after_args.split_once(',') else {
                bad.push(format!(
                    "gui/src/{rel}:{line}: could not parse Job::spawn arguments"
                ));
                continue;
            };
            let trimmed = rest.trim_start();
            if let Some(after_quote) = trimmed.strip_prefix('"') {
                if let Some((name, _)) = after_quote.split_once('"') {
                    seen.push((rel.clone(), name.to_string()));
                    if name.len() > crate::jobs::THREAD_NAME_MAX {
                        bad.push(format!(
                            "gui/src/{rel}:{line}: thread name {name:?} is {} bytes (max {})",
                            name.len(),
                            crate::jobs::THREAD_NAME_MAX,
                        ));
                    }
                } else {
                    bad.push(format!(
                        "gui/src/{rel}:{line}: unterminated thread name literal"
                    ));
                }
            } else {
                bad.push(format!(
                    "gui/src/{rel}:{line}: Job::spawn thread name must be a static string literal"
                ));
            }
        }
    }
    assert!(
        seen.len() >= 10,
        "expected to scan all Job::spawn callsites, only found {seen:?}"
    );
    assert!(
        bad.is_empty(),
        "invalid Job::spawn thread names:\n{}",
        bad.join("\n")
    );
}

/// Finding 3d: the deny-attribute check used a hard-coded list of four paths. It now reads the manifests, so this
/// pins the result: every declared binary plus the two crate roots, and nothing that does not exist.
#[test]
fn the_deny_attribute_covers_every_crate_root() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let roots = crate_roots(&repo_root);
    for expected in [
        "src/lib.rs",
        "src/bin/patio-gcode.rs",
        "src/bin/patio-i18n.rs",
        "gui/src/main.rs",
    ] {
        assert!(
            roots.iter().any(|r| r == expected),
            "crate root {expected} is not checked; found {roots:?}"
        );
        assert!(
            repo_root.join(expected).is_file(),
            "{expected} does not exist"
        );
    }
    assert!(
        roots.iter().all(|r| repo_root.join(r).is_file()),
        "crate_roots invented a path: {roots:?}"
    );
}

/// The menus and the command palette take every item from the action list (`app::actions`): `menu.rs` builds its rows with
/// `App::menu_item` (the list of recent projects is the one exception), and `commands.rs` lists only `ACTIONS`.
#[test]
fn menus_and_the_palette_are_built_from_actions() {
    let menu = prod_code(&std::fs::read_to_string(gui_src().join("panels/menu.rs")).unwrap());
    // the recent projects (each file, and "Clear list") and the greyed row of a submenu that does not apply
    assert_eq!(
        find_pattern(&menu, "ui.button(").len(),
        2,
        "panels/menu.rs: a menu row that is not an action"
    );
    assert_eq!(
        find_pattern(&menu, "Button::new(").len(),
        1,
        "panels/menu.rs: a menu row that is not an action"
    );
    for pat in ["shortcut_text(", "widgets::check(", ".clicked()"] {
        let lines = find_pattern(&menu, pat);
        let allowed = if pat == ".clicked()" { 2 } else { 0 };
        assert_eq!(
            lines.len(),
            allowed,
            "panels/menu.rs: `{pat}` outside the action list (lines {lines:?})"
        );
    }
    let palette = prod_code(&std::fs::read_to_string(gui_src().join("commands.rs")).unwrap());
    for pat in [
        "enum Command",
        "fn execute",
        "Button::new(",
        "shortcut_text(",
    ] {
        assert!(
            find_pattern(&palette, pat).is_empty(),
            "commands.rs: `{pat}`: the palette lists the action list only"
        );
    }
    assert!(
        !find_pattern(&palette, "ACTIONS").is_empty(),
        "commands.rs reads the action list"
    );
}

/// The core's closure entry points over a whole project, and the GUI files allowed to name them: `scripted` (closure
/// edits for tests, benchmarks and scenes) is for the scripted screenshot scenes only. Everything else in the GUI calls
/// named commands; the project panel's cards return intents (`commands::panel`). A name is matched as a whole word
/// anywhere in the code, so an import, an alias or a turbofish names it too.
const CLOSURE_WRITERS: &[(&str, &[&str])] = &[("scripted", &["gui/src/scenes.rs"])];

/// GUI production files that may name `&mut ProjectData`: the layer dialog tries a change on a scratch copy to say
/// what it would do to the machining. Nothing else in the GUI gets a project to write to (Ext 2b-1).
const SCRATCH_PROJECT_WRITERS: &[&str] = &["gui/src/layers.rs"];

/// Whole-word occurrences of `word` in `clean` (code with comments and strings removed): the lines it is on.
fn find_word(clean: &str, word: &str) -> Vec<usize> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    clean
        .match_indices(word)
        .filter(|(at, _)| {
            let before = clean[..*at].chars().next_back();
            let after = clean[at + word.len()..].chars().next();
            !before.is_some_and(ident) && !after.is_some_and(ident)
        })
        .map(|(at, _)| clean[..at].matches('\n').count() + 1)
        .collect()
}

/// The closure entry points `path` names but may not ([`CLOSURE_WRITERS`]).
fn closure_writers_in(path: &str, clean: &str) -> Vec<String> {
    CLOSURE_WRITERS
        .iter()
        .filter(|(_, allowed)| !allowed.contains(&path))
        .flat_map(|(name, _)| {
            find_word(clean, name)
                .into_iter()
                .map(move |line| format!("{path}:{line}: `{name}`"))
        })
        .collect()
}

#[test]
fn the_closure_writer_lint_sees_imports_aliases_and_turbofish() {
    let src = "use patiocnc_core::commands::scripted::run as r;\nfn a() { patiocnc_core::commands::scripted::run::<()>(d, None, |_| ()); }\nuse patiocnc_core::commands::{scripted};\nfn unscripted_name() {}\n";
    let hits = closure_writers_in("gui/src/x.rs", &prod_code(src));
    assert_eq!(hits.len(), 3, "{hits:?}");
    assert!(closure_writers_in(
        "gui/src/scenes.rs",
        &prod_code("use patiocnc_core::commands::scripted;")
    )
    .is_empty());
}

/// Ext 2d architecture lint. Production code has no closure writer over a project (`.edit(`/`.edit_continuous(` reached
/// zero in Ext 2c and stays there), the GUI names the core's closure entry points only where [`CLOSURE_WRITERS`] allows
/// and takes no project to write to (Ext 2b-1, [`SCRATCH_PROJECT_WRITERS`]), and the history stores no project snapshot.
#[test]
fn no_raw_project_mutation_and_no_snapshot_history() {
    let mut closures: Vec<String> = Vec::new();
    let mut derived: Vec<String> = Vec::new();
    let mut writable: Vec<String> = Vec::new();
    for (root, prefix, test_only) in [
        (gui_src(), "gui/src/", GUI_TEST_ONLY),
        (core_src(), "src/", CORE_TEST_ONLY),
    ] {
        let mut files = Vec::new();
        collect_rs(&root, &mut files);
        files.sort();
        for f in files {
            let rel = f
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if is_test_only(test_only, &root, &rel) {
                continue;
            }
            let path = format!("{prefix}{rel}");
            let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
            if !find_pattern(&clean, ".edit(").is_empty()
                || !find_pattern(&clean, ".edit_continuous(").is_empty()
            {
                closures.push(path.clone());
            }
            if prefix == "gui/src/" {
                derived.extend(closure_writers_in(&path, &clean));
                if !SCRATCH_PROJECT_WRITERS.contains(&path.as_str()) {
                    writable.extend(
                        find_pattern(&clean, "&mut ProjectData")
                            .into_iter()
                            .map(|line| format!("{path}:{line}")),
                    );
                }
            }
        }
    }
    assert!(
        closures.is_empty(),
        "closure writers in production code: {closures:?}"
    );
    assert!(
        derived.is_empty(),
        "GUI code names a closure entry point of the core instead of a named command: {derived:?}"
    );
    assert!(
        writable.is_empty(),
        "GUI code takes a project to write to: draw from `&ProjectData` and return what was asked for (an intent or a \
         named command): {writable:?}"
    );
    let mut hist = Vec::new();
    collect_rs(&core_src().join("history"), &mut hist);
    hist.push(core_src().join("history.rs"));
    for f in hist {
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for pat in [
            "Arc<ProjectData>",
            "Vec<ProjectData>",
            "Box<ProjectData>",
            "before: ProjectData",
            "snapshot: ProjectData",
        ] {
            assert!(
                find_pattern(&clean, pat).is_empty(),
                "{}: `{pat}`: history steps keep typed inverses, never a project snapshot",
                f.display()
            );
        }
    }
}
