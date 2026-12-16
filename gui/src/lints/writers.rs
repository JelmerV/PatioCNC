//! Who may write a project (Ext 2d, Ext 2b-1): production code has no closure writer, the GUI names the core's closure
//! entry points and takes a `&mut ProjectData` only where the lists below allow, and the history keeps no snapshot.

use super::app::{
    collect_rs, core_src, find_pattern, gui_src, is_test_only, prod_code, CORE_TEST_ONLY,
    GUI_TEST_ONLY,
};

/// The core's closure entry points over a whole project, and the GUI files allowed to name them: `scripted` (closure
/// edits for tests, benchmarks and scenes) is for the scripted screenshot scenes only. Everything else in the GUI calls
/// named commands; the project panel's cards return intents (`commands::panel`). A name is matched as a whole word
/// anywhere in the code, so an import, an alias or a turbofish names it too.
const CLOSURE_WRITERS: &[(&str, &[&str])] = &[("scripted", &["gui/src/scenes.rs"])];

/// GUI production files that may take a project to write to: the layer dialog tries a change on a scratch copy to say
/// what it would do to the machining, and the screenshot scenes script their edits ([`CLOSURE_WRITERS`]). Nothing else
/// in the GUI gets one (Ext 2b-1): it draws from `&ProjectData` and returns what was asked for.
const PROJECT_WRITERS: &[&str] = &["gui/src/layers.rs", "gui/src/scenes.rs"];

/// The lines of `clean` that name a mutable borrow of a project: `&mut ProjectData`, with a lifetime (`&'a mut`) or a
/// path (`&mut patiocnc_core::model::ProjectData`) too.
fn writable_projects(clean: &str) -> Vec<usize> {
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    // whether the text before a type name ends in `&mut`, `&'a mut` and any path of the type
    let mut_borrow = |before: &str| {
        let mut b = before;
        while let Some(path) = b.strip_suffix("::") {
            b = path.trim_end_matches(ident);
        }
        let Some(b) = b.trim_end().strip_suffix("mut") else {
            return false;
        };
        if b.chars().next_back().is_some_and(ident) {
            return false;
        }
        let b = b.trim_end();
        let name = b.trim_end_matches(ident);
        match name.strip_suffix('\'') {
            Some(lifetime) if name.len() < b.len() => lifetime.trim_end().ends_with('&'),
            _ => b.ends_with('&'),
        }
    };
    let mut lines = Vec::new();
    for (n, text) in clean.lines().enumerate() {
        let word = "ProjectData";
        let hit = text.match_indices(word).any(|(at, _)| {
            !text[at + word.len()..].chars().next().is_some_and(ident) && mut_borrow(&text[..at])
        });
        if hit {
            lines.push(n + 1);
        }
    }
    lines
}

#[test]
fn the_writable_project_lint_sees_lifetimes_and_paths() {
    let src = "fn a(d: &mut ProjectData) {}\nstruct R<'a> { d: &'a mut ProjectData }\n\
               fn b(d: &mut patiocnc_core::model::ProjectData) {}\nfn c(f: impl FnOnce(& mut model::ProjectData)) {}\n\
               fn ok(d: &ProjectData, e: &'a ProjectData, mut w: ProjectData, x: &mut ProjectDataView) {}\n\
               fn also_ok(v: &mut Vec<Intent>, d: &ProjectData) {}\n";
    assert_eq!(writable_projects(&prod_code(src)), [1, 2, 3, 4]);
}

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
/// and takes no project to write to (Ext 2b-1, [`PROJECT_WRITERS`]), and the history stores no project snapshot.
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
                if !PROJECT_WRITERS.contains(&path.as_str()) {
                    writable.extend(
                        writable_projects(&clean)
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

/// Ext 5 gate: generated shapes change only inside a command (`commands::regen`, the stock commands, the edits they follow), each one step, never
/// from a frame callback. GUI production code does not name the generator module (it calls named commands), and the
/// document and its history know no generator (undo and redo replay recorded changes).
#[test]
fn generators_run_only_inside_commands() {
    let mut hits = Vec::new();
    let mut check = |root: std::path::PathBuf, prefix: &str, test_only: &[&str]| {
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
            hits.extend(
                find_word(&clean, "generators")
                    .into_iter()
                    .map(|line| format!("{prefix}{rel}:{line}")),
            );
        }
    };
    check(gui_src(), "gui/src/", GUI_TEST_ONLY);
    check(core_src().join("document"), "src/document/", CORE_TEST_ONLY);
    check(core_src().join("history"), "src/history/", CORE_TEST_ONLY);
    let clean = prod_code(&std::fs::read_to_string(core_src().join("history.rs")).unwrap());
    hits.extend(
        find_word(&clean, "generators")
            .into_iter()
            .map(|line| format!("src/history.rs:{line}")),
    );
    assert!(
        hits.is_empty(),
        "generators run inside named commands only (`commands::regen`), never from the GUI's frames or the history: {hits:?}"
    );
}
