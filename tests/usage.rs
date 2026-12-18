//! The usage recorder's contract at the source level ([plan](../docs/plans/usage.md#the-event-carries-no-text)): the core
//! module that defines what is recorded holds no owned text, so no event can ever carry a file name, a path or typed text.

use std::path::Path;

/// Types that hold text or paths. None may appear in `src/usage/` outside the offline reader and the tests.
const TEXT_TYPES: [&str; 6] = [
    "String", "PathBuf", "OsString", "Box<str>", "Cow<", "&'a str",
];

/// Files of `src/usage/` that may hold text: the offline reader writes reports, the tests build fixtures.
const ALLOWED: [&str; 2] = ["report.rs", "tests.rs"];

#[test]
fn the_usage_module_holds_no_owned_text() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/usage");
    let mut checked = 0;
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".rs") || ALLOWED.contains(&name.as_str()) {
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        for (i, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for t in TEXT_TYPES {
                if code.contains(t) {
                    found.push(format!(
                        "src/usage/{name}:{}: `{t}` in `{}`",
                        i + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(checked >= 5, "the lint read {checked} files of src/usage/");
    assert!(
        found.is_empty(),
        "src/usage/ must not hold owned text or paths: an event may only carry a `Code` (a `&'static str` from the \
         source), see docs/plans/usage.md#the-event-carries-no-text\n{}",
        found.join("\n")
    );
}

#[test]
fn the_usage_module_has_no_network_or_clock() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/usage");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for banned in [
            "std::net",
            "ureq",
            "TcpStream",
            "SystemTime::now",
            "Instant::now",
            "std::fs",
        ] {
            assert!(
                !text.contains(banned),
                "{} uses `{banned}`: core usage code decides, the GUI owns time and files, and nothing sends",
                path.display()
            );
        }
    }
}
