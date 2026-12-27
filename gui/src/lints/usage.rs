//! The usage recorder stays at its choke points ([plan](../../../docs/plans/usage.md#how-it-stays-out-of-the-code)): only
//! the files of the plan's table call the recorder, so no window, panel or tool records on its own, and the recorder has
//! no network code. A new way to change state is caught by the state sampler (`usage::sample`), not by a new call.

use super::app::{collect_rs, gui_src, is_test_only, prod_code, GUI_TEST_ONLY};

/// Each entry point of the recorder and the production files that may call it. A call anywhere else fails. The name is
/// matched without its `(`, so a function pointer (`.map(usage::record)`) counts as a call.
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "usage::record(",
        &["app/chrome.rs", "app/edit.rs", "app/generate.rs", "jobs.rs"],
    ),
    ("usage::edit(", &["app/edit.rs"]),
    (
        "usage::gestures_ended(",
        &["app/edit.rs", "app/part_edit.rs"],
    ),
    ("usage::edits_settled(", &["app/edit.rs"]),
    (
        "usage::action(",
        &["app/actions.rs", "app/actions/controls.rs"],
    ),
    ("usage::start(", &["main.rs"]),
    ("usage::flush(", &["main.rs"]),
    ("usage::finish(", &["main.rs"]),
    ("usage::set_recording(", &["prefwin.rs"]),
    ("usage::delete_journal(", &["usageui.rs"]),
    ("usage::input(", &["main.rs"]),
    ("usage::set_areas(", &["main.rs"]),
    ("usage::sample(", &["main.rs"]),
    ("usage::frame(", &["main.rs"]),
    ("usage::cache_hit(", &["app/generate.rs"]),
    ("usage::file(", &["app/files.rs"]),
    ("usage::post(", &["app/files.rs"]),
    ("usage::take_crashes(", &["main.rs"]),
    ("usage::crash(", &["crash.rs"]),
    // names read from text: only for a panic's source location
    ("Code::intern(", &[]),
    ("Code::source_location(", &["crash.rs"]),
];

#[test]
fn the_recorder_is_called_only_from_its_choke_points() {
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    files.sort();
    let mut bad = Vec::new();
    let mut seen = vec![0usize; ALLOWED.len()];
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "usage.rs" || is_test_only(GUI_TEST_ONLY, &root, &rel) {
            continue;
        }
        let clean = prod_code(&std::fs::read_to_string(&f).unwrap());
        for (line, text) in clean.lines().enumerate() {
            // an import would hide the calls from the lint below: name the module at each call
            for hidden in [
                "crate::usage::{",
                "crate::usage::*",
                "use crate::usage::",
                "use super::usage::",
            ] {
                // the journal's files are no recorder entry point: the Usage data window reads them
                if text.contains(hidden)
                    && !text.trim_start().starts_with("use crate::usage::journal::")
                {
                    bad.push(format!("gui/src/{rel}:{}: `{hidden}`", line + 1));
                }
            }
            // a name made at run time would get past the closed list of names
            if text.contains(".leak(") || text.contains("Box::leak") {
                bad.push(format!("gui/src/{rel}:{}: leaked string", line + 1));
            }
        }
        for (k, (call, files)) in ALLOWED.iter().enumerate() {
            let name = call.trim_end_matches('(');
            for (line, text) in clean.lines().enumerate() {
                if !names(text, name) {
                    continue;
                }
                seen[k] += 1;
                if !files.contains(&rel.as_str()) {
                    bad.push(format!("gui/src/{rel}:{}: `{call}`", line + 1));
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "the usage recorder is called only from the choke points of docs/plans/usage.md#how-it-stays-out-of-the-code \
         (the state sampler sees everything else; add a field to `usage::Snapshot` instead of a call):\n{}",
        bad.join("\n")
    );
    // the lint is reading what it means to: every allowed entry point is used
    for ((call, files), n) in ALLOWED.iter().zip(seen) {
        assert!(
            files.is_empty() || n > 0,
            "`{call}` is allowed but never called: the lint has gone stale"
        );
    }
}

/// Whether `text` names `name` as a whole path (not `usage::record_x`).
fn names(text: &str, name: &str) -> bool {
    text.match_indices(name).any(|(i, _)| {
        !text[i + name.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

#[test]
fn the_lint_sees_a_call_without_its_paren() {
    assert!(names("    .map(usage::record);", "usage::record"));
    assert!(names("usage::record(e)", "usage::record"));
    assert!(!names("usage::recorder()", "usage::record"));
}

#[test]
fn the_recorder_has_no_network_code() {
    let root = gui_src();
    let mut files = Vec::new();
    collect_rs(&root, &mut files);
    let mut checked = 0;
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if !rel.starts_with("usage") {
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&f).unwrap();
        for banned in [
            "ureq",
            "std::net",
            "TcpStream",
            "UdpSocket",
            "reqwest",
            "http://",
            "https://",
        ] {
            assert!(
                !text.contains(banned),
                "gui/src/{rel} names `{banned}`: the app never sends usage data (docs/plans/usage.md#it-stays-on-the-computer)"
            );
        }
    }
    assert!(checked >= 1, "no gui/src/usage*.rs file was read");
}
