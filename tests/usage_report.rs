//! The reader of received usage bundles (`patio-gcode usage`, `patiocnc_core::usage::report`) on a small fixture: the
//! day files in `tests/data/usage/` (two installs, three bundles, a session past midnight, a session of a newer schema
//! and a damaged line), put into bundles here. Every number below is counted by hand from those files.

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
        ("b.zip", make(2, &[(17, "b-2026-12-17.jsonl")], 1)),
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
    assert_eq!(l.installs[&2].len(), 1);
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
    assert_eq!(row(o, "sessions"), ["sessions", "3"]);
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

    // Fit: run in run 10 and run 11, refused once; Array: once in each install; Nest: never
    let a = table(&t, "actions");
    assert_eq!(row(a, "Fit"), ["Fit", "2", "1", "1"]);
    assert_eq!(row(a, "Array"), ["Array", "2", "0", "2"]);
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

    // run 20 (schema 2): two edits, one no-op, one refusal; run 10 (schema 1): one frame that changed something
    let edits = &table(&t, "edits").rows;
    assert_eq!(
        edits,
        &[
            ["changed", "2", "1"],
            ["nothing changed", "1", "0"],
            ["refused", "1", "0"],
        ]
    );

    // an undo 2 s and 2.9 s after Array, its own edit between: both count against it
    let u = table(&t, "undone within 5 s");
    assert_eq!(row(u, "Array"), ["Array", "2", "2", "100"]);
    assert!(u.find("Fit").is_none());

    let e = table(&t, "errors and refusals");
    assert_eq!(row(e, "message"), ["message", "warning", "Fit", "1"]);
    assert_eq!(
        row(e, "edit refused"),
        ["edit refused", "MissingId", "-", "1"]
    );

    let perf = table(&t, "performance by version and platform");
    assert_eq!(
        row(perf, "0.8.0"),
        ["0.8.0", "linux", "gpu", "1", "300", "300", "0", "0", "-", "-", "1"]
    );
    assert_eq!(
        row(perf, "0.9.0"),
        ["0.9.0", "windows", "gpu", "0", "-", "-", "0", "10", "8.0", "16.7", "0"]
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
    // one preview in run 10 (schema 1, timed until collected), one in run 20 (schema 2): never one row
    let jobs = &table(&t, "background jobs").rows;
    assert_eq!(
        jobs,
        &[
            [
                "3d-preview",
                "collected (schema 1)",
                "1",
                "1800",
                "1800",
                "0"
            ],
            ["3d-preview", "finished", "1", "40", "40", "0"],
            ["theme", "finished", "1", "-", "-", "1"],
        ]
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

/// Minimal strict RFC 4180 parser (CRLF record terminator) to verify `Table::csv` round-trips.
fn parse_rfc4180(input: &str) -> Vec<Vec<String>> {
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut rows = Vec::new();
    while i < bytes.len() {
        let mut row = Vec::new();
        loop {
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
                let mut cell = String::new();
                loop {
                    assert!(
                        i < bytes.len(),
                        "unterminated quoted field in CSV: {input:?}"
                    );
                    if bytes[i] == b'"' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                            cell.push('"');
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        let ch = input[i..].chars().next().unwrap();
                        cell.push(ch);
                        i += ch.len_utf8();
                    }
                }
                row.push(cell);
            } else {
                let start = i;
                while i < bytes.len() && bytes[i] != b',' && bytes[i] != b'\r' && bytes[i] != b'\n'
                {
                    assert_ne!(
                        bytes[i], b'"',
                        "unescaped quote in unquoted field in CSV: {input:?}"
                    );
                    i += 1;
                }
                row.push(input[start..i].to_string());
            }
            if i < bytes.len() && bytes[i] == b',' {
                i += 1;
                continue;
            }
            assert!(
                i + 1 < bytes.len() && bytes[i] == b'\r' && bytes[i + 1] == b'\n',
                "expected CRLF record terminator at byte {i} in CSV: {input:?}"
            );
            i += 2;
            break;
        }
        rows.push(row);
    }
    rows
}

#[test]
fn csv_escapes_commas_quotes_and_newlines() {
    let table = Table {
        name: "escaping",
        columns: vec!["plain", "has,comma", "has\"quote", "has\nnewline"],
        rows: vec![
            vec![
                "simple".into(),
                String::new(),
                "a,b".into(),
                "say \"hi\"".into(),
            ],
            vec![
                "\"quoted\"".into(),
                "\"\"".into(),
                "line1\nline2".into(),
                "line1\rline2".into(),
            ],
            vec![
                "win\r\nbreak".into(),
                "\"a, b\"\nc\r\nd".into(),
                "trailing\"".into(),
                "leading\n".into(),
            ],
        ],
    };

    let csv = table.csv();
    let expected = [
        r#"plain,"has,comma","has""quote","has"#,
        "\n",
        "newline\"\r\n",
        r#"simple,,"a,b","say ""hi""""#,
        "\r\n",
        r#""""quoted""","""""""#,
        ",\"line1\nline2\",\"line1\rline2\"\r\n",
        "\"win\r\nbreak\",\"\"\"a, b\"\"\nc\r\nd\",\"trailing\"\"\",\"leading\n\"\r\n",
    ]
    .concat();
    assert_eq!(csv, expected);

    let parsed = parse_rfc4180(&csv);
    let mut want_rows: Vec<Vec<String>> =
        vec![table.columns.iter().map(|s| (*s).to_string()).collect()];
    want_rows.extend(table.rows.clone());
    assert_eq!(parsed, want_rows);

    let empty = Table {
        name: "empty",
        columns: vec!["a,b", "c\"d"],
        rows: Vec::new(),
    };
    assert_eq!(empty.csv(), "\"a,b\",\"c\"\"d\"\r\n");
    assert_eq!(
        parse_rfc4180(&empty.csv()),
        vec![vec!["a,b".to_string(), "c\"d".to_string()]]
    );
}

#[test]
fn overview_csv_escapes_bundle_names_with_quotes_commas_and_newlines() {
    let mut future = Manifest::this_build(10, day(18));
    future.schema = 99;
    future.version = Code::new("9.0.0");
    let future_zip = bundle::write(&future, &[], &[]).unwrap();

    let quoted_name = "bundle \"alpha\", part 1.zip";
    let multiline_name = "line1\nline2\r\n\"quoted\".zip";
    let loaded = report::load([
        (quoted_name, future_zip.as_slice()),
        (multiline_name, reshaped().as_slice()),
    ])
    .unwrap();
    let tables = report::reports(&loaded, &[]);
    let overview = table(&tables, "overview");
    let csv = overview.csv();
    let parsed = parse_rfc4180(&csv);

    let skipped_row = parsed
        .iter()
        .find(|r| r.first().is_some_and(|c| c == "skipped, newer schema"))
        .expect("overview CSV has skipped, newer schema row");
    assert_eq!(
        skipped_row[1],
        format!("{quoted_name} (schema 99, 9.0.0); {multiline_name} (schema 100)")
    );
    assert!(
        csv.contains("\"bundle \"\"alpha\"\", part 1.zip (schema 99, 9.0.0); line1\nline2\r\n\"\"quoted\"\".zip (schema 100)\""),
        "expected RFC 4180 escaped cell in overview CSV:\n{csv}"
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

/// Writes a deflated zip with optional `manifest.json` bytes and named entries filled with `len` zero bytes.
fn zip_with_zero_entries(manifest: Option<&[u8]>, entries: &[(&str, u64)]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    if let Some(m) = manifest {
        w.start_file(bundle::MANIFEST, opts).unwrap();
        w.write_all(m).unwrap();
    }
    let chunk = [0u8; 64 * 1024];
    for &(name, len) in entries {
        w.start_file(name, opts).unwrap();
        let mut left = len;
        while left > 0 {
            let n = (left as usize).min(chunk.len());
            w.write_all(&chunk[..n]).unwrap();
            left -= n as u64;
        }
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn oversized_bundles_are_rejected_at_the_limit() {
    let manifest_bytes = serde_json::to_vec_pretty(&Manifest::this_build(1, day(18))).unwrap();
    let m_len = manifest_bytes.len() as u64;
    let room = bundle::MAX_READ - m_len;

    // Exact MAX_READ boundary: succeeds.
    let exact = zip_with_zero_entries(Some(&manifest_bytes), &[("crash/exact.txt", room)]);
    let contents = bundle::read(&exact).expect("bundle of exactly MAX_READ bytes should read");
    assert_eq!(contents.crashes.len(), 1);
    assert_eq!(contents.crashes[0].len() as u64, room);
    drop(contents);

    // One byte over MAX_READ: rejected as TooBig.
    let over_by_one = zip_with_zero_entries(Some(&manifest_bytes), &[("crash/over.txt", room + 1)]);
    assert_eq!(
        bundle::read(&over_by_one),
        Err(bundle::BundleError::TooBig),
        "manifest + crash exceeding MAX_READ by 1 byte must be rejected"
    );

    // Single entry larger than MAX_READ on its own.
    let single_huge = zip_with_zero_entries(
        Some(&manifest_bytes),
        &[("crash/huge.txt", bundle::MAX_READ + 1)],
    );
    assert_eq!(
        bundle::read(&single_huge),
        Err(bundle::BundleError::TooBig),
        "single entry over MAX_READ must be rejected"
    );

    // Multiple entries each below MAX_READ whose combined unpacked size exceeds MAX_READ.
    let half_plus = bundle::MAX_READ / 2 + 1;
    let cumulative = zip_with_zero_entries(
        Some(&manifest_bytes),
        &[
            ("journal/2026-12-17.jsonl", half_plus),
            ("journal/2026-12-18.jsonl", half_plus),
        ],
    );
    assert_eq!(
        bundle::read(&cumulative),
        Err(bundle::BundleError::TooBig),
        "cumulative unpacked entries exceeding MAX_READ must be rejected"
    );

    // Unrelated entries outside manifest/journal/crash are skipped without unpacking or tripping MAX_READ.
    let with_large_other = zip_with_zero_entries(
        Some(&manifest_bytes),
        &[("notes/extra.bin", bundle::MAX_READ + 1)],
    );
    let c = bundle::read(&with_large_other).expect("unrelated entries are not unpacked");
    assert_eq!(c.other, 1);

    // report::load propagates TooBig and names the offending bundle.
    let good = make(1, &[(16, "a-2026-12-16.jsonl")], 0);
    let err = report::load([
        ("good.zip", good.as_slice()),
        ("too-big.zip", cumulative.as_slice()),
    ])
    .unwrap_err();
    assert_eq!(err.file, "too-big.zip");
    assert_eq!(err.error, bundle::BundleError::TooBig);
}

#[test]
fn the_command_refuses_oversized_bundles() {
    let dir = std::env::temp_dir().join(format!("patio-usage-oversized-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cli = || Command::new(env!("CARGO_BIN_EXE_patio-gcode"));

    // 1. A file on disk larger than MAX_READ (sparse file, refused before reading into memory).
    let huge_file = dir.join("huge-on-disk.zip");
    std::fs::File::create(&huge_file)
        .unwrap()
        .set_len(bundle::MAX_READ + 1)
        .unwrap();
    let out = cli().arg("usage").arg(&huge_file).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("huge-on-disk.zip")
            && err.contains("larger than a usage bundle can be")
            && !err.contains("panicked"),
        "{err}"
    );

    // 2. A small compressed zip whose unpacked contents exceed MAX_READ.
    let manifest_bytes = serde_json::to_vec_pretty(&Manifest::this_build(1, day(18))).unwrap();
    let bomb_zip = zip_with_zero_entries(
        Some(&manifest_bytes),
        &[("crash/bomb.txt", bundle::MAX_READ + 1)],
    );
    assert!((bomb_zip.len() as u64) < bundle::MAX_READ);
    let bomb_path = dir.join("unpacked-too-big.zip");
    std::fs::write(&bomb_path, &bomb_zip).unwrap();
    let out = cli().arg("usage").arg(&bomb_path).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("unpacked-too-big.zip")
            && err.contains("larger than a usage bundle can be")
            && !err.contains("panicked"),
        "{err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_manifests_are_rejected() {
    // Missing manifest.json altogether (empty zip, or zip with only a journal file).
    let empty_zip = zip_with_zero_entries(None, &[]);
    assert_eq!(
        bundle::read(&empty_zip),
        Err(bundle::BundleError::NotABundle)
    );
    let journal_only = zip_with_zero_entries(None, &[("journal/2026-12-18.jsonl", 0)]);
    assert_eq!(
        bundle::read(&journal_only),
        Err(bundle::BundleError::NotABundle)
    );

    // Invalid JSON, non-UTF-8, non-object JSON, wrong app, missing/wrong-typed fields, invalid date, non-code text.
    let bad_manifests: &[(&str, &[u8])] = &[
        ("truncated json", br#"{"app":"patiocnc-usage","schema":2"#),
        ("plain text", b"not json at all"),
        ("invalid utf-8", &[0xff, 0xfe, 0x00]),
        ("json null", b"null"),
        ("json array", b"[]"),
        ("json string", br#""patiocnc-usage""#),
        ("json number", b"42"),
        (
            "wrong app with current schema",
            br#"{"app":"patiocnc-setup","schema":2,"version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":20261218}"#,
        ),
        (
            "wrong app with newer schema must not be treated as Newer",
            br#"{"app":"patiocnc-setup","schema":99,"future":true}"#,
        ),
        ("missing app with newer schema", br#"{"schema":99}"#),
        (
            "missing required fields at current schema",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1"}"#,
        ),
        (
            "missing install at schema 1",
            br#"{"app":"patiocnc-usage","schema":1,"version":"0.8.0","os":"linux","arch":"x86_64","saved":20261218}"#,
        ),
        (
            "wrong type for install",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux","arch":"x86_64","install":"1","saved":20261218}"#,
        ),
        (
            "wrong type for saved",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":"2026-12-18"}"#,
        ),
        (
            "string schema",
            br#"{"app":"patiocnc-usage","schema":"99","version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":20261218}"#,
        ),
        (
            "negative schema",
            br#"{"app":"patiocnc-usage","schema":-1,"version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":20261218}"#,
        ),
        (
            "non-integer schema",
            br#"{"app":"patiocnc-usage","schema":99.5}"#,
        ),
        (
            "invalid calendar date in saved",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":20260230}"#,
        ),
        (
            "zero date in saved",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux","arch":"x86_64","install":1,"saved":0}"#,
        ),
        (
            "non-code version with space",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1 dirty","os":"linux","arch":"x86_64","install":1,"saved":20261218}"#,
        ),
        (
            "non-code os with newline",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux\nfoo","arch":"x86_64","install":1,"saved":20261218}"#,
        ),
        (
            "non-code arch with backslash",
            br#"{"app":"patiocnc-usage","schema":2,"version":"0.9.1","os":"linux","arch":"C:\\path","install":1,"saved":20261218}"#,
        ),
    ];

    for &(label, bytes) in bad_manifests {
        let zip = zip_with_zero_entries(Some(bytes), &[]);
        assert_eq!(
            bundle::read(&zip),
            Err(bundle::BundleError::NotABundle),
            "case `{label}` must be rejected as NotABundle"
        );
    }

    // Newer reshaped schema beyond u32::MAX clamps cleanly to u32::MAX instead of overflowing or panicking.
    let huge_schema_zip = zip_with_zero_entries(
        Some(br#"{"app":"patiocnc-usage","schema":18446744073709551615,"reshaped":true}"#),
        &[],
    );
    assert_eq!(
        bundle::read(&huge_schema_zip),
        Err(bundle::BundleError::Newer(u32::MAX))
    );

    // report::load fails and names the offending bundle when a malformed manifest appears alongside valid bundles.
    let good = make(1, &[(16, "a-2026-12-16.jsonl")], 0);
    let bad = zip_with_zero_entries(Some(br#"{"app":"patiocnc-usage","schema":2}"#), &[]);
    let err = report::load([
        ("good.zip", good.as_slice()),
        ("bad-manifest.zip", bad.as_slice()),
    ])
    .unwrap_err();
    assert_eq!(err.file, "bad-manifest.zip");
    assert_eq!(err.error, bundle::BundleError::NotABundle);
}

#[test]
fn the_command_refuses_malformed_manifests() {
    let dir = std::env::temp_dir().join(format!("patio-usage-malformed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad_path = dir.join("bad-manifest.zip");
    let bad = zip_with_zero_entries(Some(br#"{"app":"patiocnc-usage","schema":2}"#), &[]);
    std::fs::write(&bad_path, &bad).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .arg("usage")
        .arg(&bad_path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("bad-manifest.zip")
            && err.contains("not a PatioCNC usage bundle")
            && !err.contains("panicked"),
        "{err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mixed_supported_and_unsupported_schemas_report_cleanly() {
    use patiocnc_core::usage::{wire, EditOutcome, Event, Renderer, Session, Stamped, SCHEMA};

    let st = |t, event| Stamped { t, event };
    let session = |schema, run, d, version: &'static str| Session {
        schema,
        run,
        date: day(d),
        version: Code::new(version),
        os: Code::new("linux"),
        arch: Code::new("x86_64"),
        renderer: Renderer::Gpu,
        language: Code::new("en"),
        units: Code::new("mm"),
        scale_pct: 100,
    };

    // 1. Schema 1 bundle (install 10) with a schema 1 session and 1 crash report.
    let mut m1 = Manifest::this_build(10, day(16));
    m1.schema = 1;
    m1.version = Code::new("0.8.0");
    let mut s1_day16 = Vec::new();
    wire::write_session(&mut s1_day16, &session(1, 101, 16, "0.8.0"));
    wire::write_events(
        &mut s1_day16,
        &[
            st(
                100,
                Event::Job {
                    name: Code::new("3d-preview"),
                    ms: 900,
                    lost: false,
                },
            ),
            st(
                200,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
        ],
    );
    let s1_zip = bundle::write(
        &m1,
        &[(day(16), s1_day16.as_slice())],
        &[("crash-10.txt", b"s1 crash".as_slice())],
    )
    .unwrap();

    // 2. Schema 2 bundle (install 20) mixing schema 1, schema 2 (spanning midnight), and schema 3 & 4 sessions.
    let mut s2_day17 = Vec::new();
    wire::write_session(&mut s2_day17, &session(1, 201, 17, "0.8.0"));
    wire::write_events(
        &mut s2_day17,
        &[
            st(
                100,
                Event::Job {
                    name: Code::new("3d-preview"),
                    ms: 700,
                    lost: false,
                },
            ),
            st(
                200,
                Event::Edit {
                    outcome: EditOutcome::Changed,
                },
            ),
        ],
    );
    s2_day17.extend_from_slice(
        b"{\"session\":{\"schema\":3,\"version\":\"2.0.0\"}}\n{\"t\":50,\"e\":\"undo\"}\n",
    );
    wire::write_session(&mut s2_day17, &session(SCHEMA, 202, 17, "0.9.1"));
    wire::write_events(
        &mut s2_day17,
        &[st(
            300,
            Event::Job {
                name: Code::new("3d-preview"),
                ms: 45,
                lost: false,
            },
        )],
    );

    let mut s2_day18 = Vec::new();
    wire::write_session(&mut s2_day18, &session(SCHEMA, 202, 18, "0.9.1"));
    wire::write_events(
        &mut s2_day18,
        &[st(
            400,
            Event::Edit {
                outcome: EditOutcome::Changed,
            },
        )],
    );
    s2_day18.extend_from_slice(
        b"{\"session\":{\"schema\":3,\"version\":\"2.0.0\"}}\n{\"t\":60,\"e\":\"future_event\"}\n",
    );
    s2_day18.extend_from_slice(
        b"{\"session\":{\"schema\":4,\"version\":\"3.0.0\"}}\n{\"t\":70,\"e\":\"redo\"}\n",
    );
    let s2_zip = bundle::write(
        &Manifest::this_build(20, day(18)),
        &[
            (day(17), s2_day17.as_slice()),
            (day(18), s2_day18.as_slice()),
        ],
        &[],
    )
    .unwrap();

    // 3. Schema 3 bundle (readable manifest) carrying a journal and crash report that must be skipped whole.
    let mut m3 = Manifest::this_build(30, day(18));
    m3.schema = 3;
    m3.version = Code::new("2.0.0");
    let s3_zip = bundle::write(
        &m3,
        &[(day(18), s1_day16.as_slice())],
        &[("crash-30.txt", b"newer bundle crash".as_slice())],
    )
    .unwrap();

    // 4. Schema 100 bundle (reshaped manifest) carrying a crash report that must also be skipped whole.
    let s100_zip = zip_with_zero_entries(
        Some(br#"{"app":"patiocnc-usage","schema":100,"install":"thirty"}"#),
        &[("crash/crash-100.txt", 32)],
    );

    let loaded = report::load([
        ("s1.zip", s1_zip.as_slice()),
        ("s2-mixed.zip", s2_zip.as_slice()),
        ("s3-readable.zip", s3_zip.as_slice()),
        ("s100-reshaped.zip", s100_zip.as_slice()),
    ])
    .unwrap();

    assert_eq!(loaded.bundles, 2);
    assert_eq!(loaded.installs.len(), 2);
    assert!(!loaded.installs.contains_key(&30));
    assert_eq!(loaded.crash_reports, 1);
    assert_eq!(loaded.bad_lines, 0);
    assert_eq!(
        loaded.newer_bundles,
        vec![
            ("s3-readable.zip".to_string(), 3, Some(Code::new("2.0.0"))),
            ("s100-reshaped.zip".to_string(), 100, None),
        ]
    );
    assert_eq!(
        loaded.newer_sessions,
        vec![
            (3, Code::new("2.0.0")),
            (3, Code::new("2.0.0")),
            (4, Code::new("3.0.0")),
        ]
    );

    let tables = report::reports(&loaded, &[]);
    let overview = table(&tables, "overview");
    assert_eq!(row(overview, "bundles"), ["bundles", "2"]);
    assert_eq!(row(overview, "installs"), ["installs", "2"]);
    assert_eq!(row(overview, "sessions"), ["sessions", "3"]);
    assert_eq!(row(overview, "crash reports"), ["crash reports", "1"]);
    assert_eq!(row(overview, "lines not read"), ["lines not read", "0"]);
    let skipped = row(overview, "skipped, newer schema")[1];
    assert_eq!(
        skipped,
        "s3-readable.zip (schema 3, 2.0.0); s100-reshaped.zip (schema 100); 2 session day file(s) (schema 3, 2.0.0); 1 session day file(s) (schema 4, 3.0.0)"
    );

    // Schema 2 edits and schema 1 edit frames remain separated.
    assert_eq!(
        table(&tables, "edits").rows,
        vec![
            vec!["changed", "1", "2"],
            vec!["nothing changed", "0", "0"],
            vec!["refused", "0", "0"],
        ]
    );

    // Schema 1 and schema 2 job timings remain separated.
    assert_eq!(
        table(&tables, "background jobs").rows,
        vec![
            vec!["3d-preview", "collected (schema 1)", "2", "700", "900", "0"],
            vec!["3d-preview", "finished", "1", "45", "45", "0"],
        ]
    );
}

#[test]
fn only_unsupported_schema_bundles_still_produce_valid_reports() {
    let mut m3 = Manifest::this_build(30, day(18));
    m3.schema = 3;
    m3.version = Code::new("2.0.0");
    let s3_zip = bundle::write(&m3, &[], &[("crash-30.txt", b"x".as_slice())]).unwrap();

    let loaded = report::load([
        ("future.zip", s3_zip.as_slice()),
        ("reshaped.zip", reshaped().as_slice()),
    ])
    .unwrap();
    assert_eq!(loaded.bundles, 0);
    assert!(loaded.installs.is_empty());
    assert_eq!(loaded.crash_reports, 0);

    let tables = report::reports(&loaded, &[]);
    let overview = table(&tables, "overview");
    assert_eq!(row(overview, "bundles"), ["bundles", "0"]);
    assert_eq!(row(overview, "installs"), ["installs", "0"]);
    assert_eq!(row(overview, "sessions"), ["sessions", "0"]);
    assert_eq!(
        row(overview, "skipped, newer schema")[1],
        "future.zip (schema 3, 2.0.0); reshaped.zip (schema 100)"
    );

    let actions = table(&tables, "actions");
    assert!(actions.text().ends_with("(none)\n"));
    assert_eq!(
        parse_rfc4180(&actions.csv()),
        vec![vec!["action", "run", "refused", "installs"]]
    );
}
