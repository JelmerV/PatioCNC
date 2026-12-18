//! The usage recorder stays at its choke points ([plan](../../../docs/plans/usage.md#how-it-stays-out-of-the-code)): only
//! the files of the plan's table call the recorder, so no window, panel or tool records on its own, and the recorder has
//! no network code. A new way to change state is caught by the state sampler (`usage::sample`), not by a new call.

use super::app::{collect_rs, gui_src, is_test_only, prod_code, GUI_TEST_ONLY};

/// Each entry point of the recorder and the production files that may call it. A call anywhere else fails.
const ALLOWED: &[(&str, &[&str])] = &[
    (
        "usage::record(",
        &["app/chrome.rs", "app/edit.rs", "app/generate.rs", "jobs.rs"],
    ),
    ("usage::action(", &["app/actions.rs"]),
    ("usage::start(", &["main.rs"]),
    ("usage::input(", &["main.rs"]),
    ("usage::sample(", &["main.rs"]),
    ("usage::frame(", &["main.rs"]),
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
        for (k, (call, files)) in ALLOWED.iter().enumerate() {
            for (line, text) in clean.lines().enumerate() {
                if !text.contains(call) {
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
