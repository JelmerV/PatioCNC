//! The reader of received usage bundles (`patio-gcode usage`, `patiocnc_core::usage::report`) on a small fixture: the
//! day files in `tests/data/usage/` (two installs, three bundles, a session past midnight, sessions of schema 1 and 2, one
//! of a newer schema and a damaged line), put into bundles here. Every number below is counted by hand from those files.

use patiocnc_core::usage::bundle::{self, Manifest};
use patiocnc_core::usage::report::{self, Loaded, Table};
use patiocnc_core::usage::{Code, Day};
use std::path::Path;
use std::process::Command;

fn day(d: u32) -> Day {
    Day::from_ymd(2026, 12, d).unwrap()
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/usage")
            .join(name),
    )
    .unwrap()
}

fn make(install: u64, days: &[(u32, &str)], crashes: usize) -> Vec<u8> {
    let files: Vec<(Day, Vec<u8>)> = days.iter().map(|(d, f)| (day(*d), fixture(f))).collect();
    let journal: Vec<(Day, &[u8])> = files.iter().map(|(d, b)| (*d, b.as_slice())).collect();
    let names: Vec<String> = (0..crashes).map(|i| format!("crash-{i}.txt")).collect();
    let crash: Vec<(&str, &[u8])> = names
        .iter()
        .map(|n| (n.as_str(), b"panicked".as_slice()))
        .collect();
    bundle::write(&Manifest::this_build(install, day(18)), &journal, &crash).unwrap()
}

/// Install 1 saved a bundle on the 16th and another on the 18th (holding the 16th and its crash report again); install 2
/// one bundle with one crash report; a bundle from a future version; and one whose manifest has a newer shape.
fn bundles() -> Vec<(&'static str, Vec<u8>)> {
    let mut future = Manifest::this_build(3, day(18));
    future.schema = 99;
    future.version = Code::new("9.0.0");
    vec![
        ("a1.zip", make(1, &[(16, "a-2026-12-16.jsonl")], 1)),
        (
            "a2.zip",
            make(
                1,
                &[
                    (16, "a-2026-12-16.jsonl"),
                    (17, "a-2026-12-17.jsonl"),
                    (18, "a-2026-12-18.jsonl"),
                ],
                1,
            ),
        ),
        (
            "b.zip",
            make(
                2,
                &[(17, "b-2026-12-17.jsonl"), (18, "b-2026-12-18.jsonl")],
                1,
            ),
        ),
        ("future.zip", bundle::write(&future, &[], &[]).unwrap()),
        ("reshaped.zip", reshaped()),
    ]
}

/// A bundle of a later schema whose manifest this build's `Manifest` cannot read (a field changed its type).
fn reshaped() -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    w.start_file(bundle::MANIFEST, zip::write::SimpleFileOptions::default())
        .unwrap();
    w.write_all(br#"{"app":"patiocnc-usage","schema":100,"install":"one","saved":[2027,1,1]}"#)
        .unwrap();
    w.finish().unwrap().into_inner()
}

fn loaded() -> Loaded {
    let b = bundles();
    report::load(b.iter().map(|(n, b)| (*n, b.as_slice()))).unwrap()
}

fn table<'a>(t: &'a [Table], name: &str) -> &'a Table {
    t.iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no report {name}"))
}

fn row<'a>(t: &'a Table, key: &str) -> Vec<&'a str> {
    t.find(key)
        .unwrap_or_else(|| panic!("no row {key} in {}", t.text()))
        .iter()
        .map(String::as_str)
        .collect()
}

#[test]
fn bundles_join_by_install_and_a_day_sent_twice_counts_once() {
    let l = loaded();
    assert_eq!(l.bundles, 3);
    assert_eq!(
        l.installs.len(),
        2,
        "two bundles with one id are one install"
    );
    assert_eq!(
        l.installs[&1].len(),
        2,
        "run 10, and run 11 joined across midnight"
    );
    assert_eq!(l.installs[&2].len(), 2, "runs 20 and 22");
    assert_eq!(
        l.crash_reports, 2,
        "install 1's report, sent twice, counts once"
    );
    assert_eq!(l.bad_lines, 1);
    assert_eq!(l.newer_sessions, vec![(3, Code::new("1.0.0"))]);
    assert_eq!(
        l.newer_bundles,
        vec![
            ("future.zip".to_string(), 99, Some(Code::new("9.0.0"))),
            ("reshaped.zip".to_string(), 100, None)
        ]
    );
    let run11 = &l.installs[&1][1];
    assert_eq!(run11.session.run, 11);
    assert_eq!(run11.events.len(), 5);
}

#[test]
fn each_report_matches_the_hand_counted_fixture() {
    let t = report::reports(&loaded(), &["Fit", "Array", "Nest"]);
    let o = table(&t, "overview");
    assert_eq!(row(o, "sessions"), ["sessions", "4"]);
    assert_eq!(row(o, "installs"), ["installs", "2"]);
    assert_eq!(
        row(o, "sessions ended cleanly"),
        ["sessions ended cleanly", "2"]
    );
    assert_eq!(row(o, "crash reports"), ["crash reports", "2"]);
    let skipped = row(o, "skipped, newer schema")[1];
    assert!(
        skipped.contains("future.zip (schema 99, 9.0.0)")
            && skipped.contains("reshaped.zip (schema 100)")
            && skipped.contains("1 session day file(s) (schema 3, 1.0.0)"),
        "{skipped}"
    );

    let v = table(&t, "sessions by version");
    assert_eq!(row(v, "0.8.0"), ["0.8.0", "linux", "1", "2"]);
    assert_eq!(row(v, "0.9.0"), ["0.9.0", "windows", "1", "1"]);

    // Fit: run in run 10 and run 11, refused once; Array: once in run 10, once in run 20, twice in run 22; Nest: never
    let a = table(&t, "actions");
    assert_eq!(row(a, "Fit"), ["Fit", "2", "1", "1"]);
    assert_eq!(row(a, "Array"), ["Array", "4", "0", "2"]);
    assert_eq!(row(a, "Nest"), ["Nest", "0", "0", "0"]);
    assert_eq!(
        a.rows.last().unwrap()[0],
        "Nest",
        "the actions nobody ran come last"
    );

    let p = table(&t, "palette");
    assert_eq!(row(p, "closed with Esc"), ["closed with Esc", "1"]);
    assert_eq!(row(p, "no match"), ["no match", "0"]);

    // run 10: design 0–6 s, operations 6–9 s, export 9–12 s
    let s = table(&t, "steps");
    assert_eq!(row(s, "design")[2], "50");
    assert_eq!(row(s, "operations")[2], "25");
    assert_eq!(row(s, "export")[2], "25");
    assert_eq!(row(s, "sessions that exported")[1], "1");
    assert_eq!(row(s, "minutes to first export (p50)")[1], "0.2");

    // an undo 2 s (runs 10 and 22) and 2.9 s (run 20) after Array, its own edit between: all count against it, an edit
    // that did nothing in between or not. Run 22's second Array is followed by a drag, which that undo takes back
    let u = table(&t, "undone within 5 s");
    assert_eq!(row(u, "Array"), ["Array", "3", "4", "75"]);
    assert!(u.find("Fit").is_none());

    // run 22 (schema 2) one per gesture; runs 10 and 20 (schema 1) sent one frame each
    assert_eq!(
        table(&t, "edits").rows,
        [
            ["changed", "3"],
            ["no change", "1"],
            ["refused", "1"],
            ["frames (schema 1)", "2"],
        ]
    );

    let e = table(&t, "errors and refusals");
    assert_eq!(
        row(e, "edit refused"),
        ["edit refused", "MissingId", "-", "1"]
    );
    assert_eq!(row(e, "message"), ["message", "warning", "Fit", "1"]);

    let perf = table(&t, "performance by version and platform");
    assert_eq!(
        row(perf, "0.8.0"),
        ["0.8.0", "linux", "gpu", "1", "300", "300", "0", "0", "-", "-", "1"]
    );
    assert_eq!(
        row(perf, "0.9.0"),
        ["0.9.0", "windows", "gpu", "0", "-", "-", "0", "10", "8.0", "16.7", "0"]
    );

    // run 20 is schema 1 (one preview, timed until it was collected), run 22 schema 2: the two are never mixed
    assert_eq!(
        table(&t, "background jobs").rows,
        [
            ["3d-preview", "finished", "2", "40", "60", "0"],
            ["checks", "finished", "1", "-", "-", "1"],
            [
                "3d-preview",
                "collected (schema 1)",
                "1",
                "2400",
                "2400",
                "0"
            ],
        ]
    );

    let tools = table(&t, "tools and tool windows");
    assert_eq!(row(tools, "array"), ["array", "window", "1", "1", "0"]);
    assert_eq!(
        row(table(&t, "interactions"), "canvas"),
        ["canvas", "click", "1"]
    );
    assert_eq!(
        row(table(&t, "files"), "export"),
        ["export", "gcode", "1", "20", "20", "0"]
    );
    assert_eq!(
        row(table(&t, "crashes"), "worker"),
        ["worker", "src/x.rs:3", "1"]
    );
}

#[test]
fn tables_print_as_text_and_csv() {
    let t = report::reports(&loaded(), &[]);
    let a = table(&t, "actions");
    assert!(
        a.text()
            .starts_with("== actions ==\naction  run  refused  installs\n"),
        "{}",
        a.text()
    );
    assert!(a.csv().starts_with("action,run,refused,installs\r\n"));
    let o = table(&t, "overview");
    assert!(
        o.csv().contains("\"skipped, newer schema\""),
        "a cell with a comma is quoted"
    );
}

#[test]
fn a_damaged_bundle_is_an_error_naming_it() {
    let mut b = bundles();
    let good = b[0].1.clone();
    let third = b[1].1.len() / 3;
    b[1].1.truncate(third);
    let e = report::load(b.iter().map(|(n, b)| (*n, b.as_slice()))).unwrap_err();
    assert_eq!(e.file, "a2.zip");
    assert!(report::load([("x", b"PK\x03\x04 not a zip".as_slice())]).is_err());
    assert!(report::load([("good", good.as_slice())]).is_ok());
}

#[test]
fn the_command_prints_the_reports_and_a_damaged_zip_is_a_message() {
    let dir = std::env::temp_dir().join(format!("patio-usage-report-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut paths = Vec::new();
    for (name, bytes) in bundles() {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        paths.push(p);
    }
    let cli = || Command::new(env!("CARGO_BIN_EXE_patio-gcode"));
    let out = cli().arg("usage").args(&paths).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("== performance by version and platform =="),
        "{text}"
    );

    let csv = dir.join("csv");
    let out = cli()
        .arg("usage")
        .args(&paths)
        .arg("--csv")
        .arg(&csv)
        .output()
        .unwrap();
    assert!(out.status.success());
    let actions = std::fs::read_to_string(csv.join("actions.csv")).unwrap();
    assert!(
        actions.starts_with("action,run,refused,installs"),
        "{actions}"
    );

    let broken = dir.join("broken.zip");
    std::fs::write(&broken, b"PK\x03\x04 cut short").unwrap();
    let out = cli()
        .arg("usage")
        .arg(&paths[0])
        .arg(&broken)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("broken.zip") && !err.contains("panicked"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
