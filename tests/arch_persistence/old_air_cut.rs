//! G1 of the persistence characterization ([model plan R2.4](../../docs/plans/model.md#r24-persistence)): a project that still
//! carries the project-wide air-cut switch (`tests/fixtures/old-project/air_cut_job.project.json`, `outside_holes` with
//! `job.air: true`). Loading moves the switch onto every operation and clears it (P04); CAM still reads `job.air` (C01), so these
//! tests distinguish imported jobs from in-memory overrides. The GUI half (G1(e)) is in
//! `gui/src/app/tests/persistence.rs`.
use super::{root, value};
use patiocnc_core::model::ProjectFile;
use patiocnc_core::pieces::generate_parts;
use patiocnc_core::replay::replay;
use patiocnc_core::setupsheet::{html, SheetInfo};
use patiocnc_core::toolpath::{generate_cached, Cache, Cancel};
use patiocnc_core::{generate, load_project, save_project, Units};
use serde_json::json;
use std::process::Command;

fn fixture_path() -> std::path::PathBuf {
    root().join("tests/fixtures/old-project/air_cut_job.project.json")
}

fn fixture_text() -> String {
    std::fs::read_to_string(fixture_path()).unwrap()
}

/// The current project the fixture was made from, with `air: true` written on each operation by hand (and the job switch off).
fn per_operation_twin() -> ProjectFile {
    let mut v = value(
        &std::fs::read_to_string(root().join("tests/data/outside_holes.project.json")).unwrap(),
    );
    assert_eq!(v["data"]["job"]["air"], json!(false));
    for op in v["data"]["ops"].as_array_mut().unwrap() {
        op["p"]["air"] = json!(true);
    }
    load_project(&v.to_string()).unwrap()
}

/// The Z words of the feed moves (`G1`, `G2`, `G3`, also when the motion word is modal) of a G-code program.
fn feed_z(gcode: &str) -> Vec<f64> {
    let mut feed = false;
    let mut out = Vec::new();
    for line in gcode.lines() {
        let code = line.split(['(', ';']).next().unwrap_or("");
        for w in code.split_whitespace() {
            match w {
                "G0" | "G00" => feed = false,
                "G1" | "G01" | "G2" | "G02" | "G3" | "G03" => feed = true,
                _ => {}
            }
        }
        if feed {
            out.extend(
                code.split_whitespace()
                    .filter_map(|w| w.strip_prefix('Z'))
                    .filter_map(|z| z.parse::<f64>().ok()),
            );
        }
    }
    out
}

#[test]
fn g1a_the_job_switch_moves_onto_every_operation_and_is_cleared() {
    let raw = value(&fixture_text());
    assert_eq!(raw["data"]["job"]["air"], json!(true), "the fixture is old");
    assert!(
        raw["data"]["ops"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["p"].get("air").is_none()),
        "the fixture's operations do not say air themselves"
    );
    let f = load_project(&fixture_text()).unwrap();
    assert!(!f.data.ops.is_empty());
    assert!(f.data.ops.iter().all(|o| o.p.air));
    assert!(!f.data.job.air);
}

#[test]
fn g1b_the_program_is_the_one_of_per_operation_air_cut() {
    let old = load_project(&fixture_text()).unwrap();
    let twin = per_operation_twin();
    // equal data makes the same program (generation is deterministic), so this is the whole of (b): the cleared switch leaves
    // no trace for CAM to read
    assert_eq!(
        old.data, twin.data,
        "after load the two projects are the same data"
    );
    let a = generate(&old.data, Units::Metric).unwrap().gcode();
    // characterization: C01. Even with identical air operations, an in-memory override raises
    // the initial lift. Silently ignoring the flag could also turn a dry run into a cut.
    let mut direct = old.data.clone();
    direct.job.air = true;
    let c = generate(&direct, Units::Metric).unwrap().gcode();
    assert_eq!(a.lines().find(|l| l.starts_with("G0 Z")), Some("G0 Z5"));
    assert_eq!(c.lines().find(|l| l.starts_with("G0 Z")), Some("G0 Z15"));
    direct.ops[0].p.air = false;
    let parts = generate_parts(&direct, Units::Metric).unwrap();
    let export = parts[0].out.gcode();
    assert!(
        export.contains("Air cut"),
        "the exported header warns of the air cut"
    );
    assert!(
        export.ends_with(&c),
        "an operation without the flag cuts in air under job.air"
    );
    let sheet = html(
        &direct,
        &parts,
        Units::Metric,
        &SheetInfo {
            version: "0".into(),
        },
        "G1",
    );
    assert!(
        sheet.contains("air cut: nothing is cut"),
        "the setup sheet flags the air cut"
    );
}

#[test]
fn g1c_a_save_keeps_the_per_operation_air_cut() {
    let f = load_project(&fixture_text()).unwrap();
    let text = save_project(&f).unwrap();
    let saved = value(&text);
    // `Job.air` has no skip: the cleared switch is written as `false`
    assert_eq!(saved["data"]["job"]["air"], json!(false));
    assert!(saved["data"]["ops"]
        .as_array()
        .unwrap()
        .iter()
        .all(|o| o["p"]["air"] == json!(true)));
    let back = load_project(&text).unwrap();
    assert_eq!(back, f);
    assert_eq!(save_project(&back).unwrap(), text);
}

#[test]
fn imported_air_cuts_regenerate_above_stock_even_after_a_cached_cut() {
    let cache = Cache::with_budget(16 << 20, 8 << 20);
    let cancel = Cancel::never();
    for depth in [3.0, 7.999, 8.0, 8.001, 12.0] {
        let mut raw = value(&fixture_text());
        raw["data"]["ops"][0]["p"]["depth"] = json!(depth);
        let imported = load_project(&raw.to_string()).unwrap();
        let reopened = load_project(&save_project(&imported).unwrap()).unwrap();
        let mut cutting = imported.data.clone();
        cutting.ops[0].p.air = false;
        let cached = |d| generate_cached(d, Units::Metric, &cache, &cancel).unwrap();
        let low = |d: &patiocnc_core::ProjectData, lines: &[String]| {
            replay(lines, d)
                .moves
                .into_iter()
                .filter(|m| m.cut)
                .map(|m| m.to[2])
                .reduce(f64::min)
                .expect("feed motion")
        };
        assert!((low(&cutting, &cached(&cutting).lines) + depth).abs() < 1e-6);
        let expected = generate(&imported.data, Units::Metric).unwrap();
        for d in [&imported.data, &reopened.data] {
            let out = cached(d);
            assert_eq!(out.gcode(), expected.gcode());
            let z = low(d, &out.lines);
            assert!(
                (z - (10.0 - depth).max(2.0)).abs() < 1e-6,
                "depth {depth}, Z{z}"
            );
        }
    }
}

#[test]
fn g1d_the_cli_exports_it_as_an_air_cut() {
    let cfg = std::env::temp_dir().join(format!("patio-g1d-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cfg);
    std::fs::create_dir_all(&cfg).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_patio-gcode"))
        .arg(fixture_path())
        .env("PATIOCNC_CONFIG_DIR", &cfg)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&cfg);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{err}");
    let gcode = String::from_utf8(o.stdout).unwrap();
    let f = load_project(&fixture_text()).unwrap();
    let (safe, depth) = (f.data.job.safe, f.data.ops[0].p.depth);
    assert_eq!((safe, depth), (5.0, 3.0));
    let feeds = feed_z(&gcode);
    assert!(!feeds.is_empty(), "the program has feed moves");
    let lowest = feeds.iter().copied().fold(f64::MAX, f64::min);
    let highest = feeds.iter().copied().fold(f64::MIN, f64::max);
    let all_z: Vec<f64> = gcode
        .lines()
        .flat_map(|l| l.split(['(', ';']).next().unwrap_or("").split_whitespace())
        .filter_map(|w| w.strip_prefix('Z')?.parse::<f64>().ok())
        .collect();
    // characterization: current behaviour, see `ops[].p.air` in the toolpath strategies and C01 in the model plan. The plan expected
    // every cutting move at safe + 10 or above; an air cut instead lifts the whole operation by 10 mm: the 3 mm cut runs from
    // Z10 down to Z7, above the stock top (Z0) but below safe + 10, and the rapids rise to safe + 10. The first move of the
    // program goes to plain safe height (Z5): `Job::initial_safe_z` sees the cleared switch.
    assert!(
        lowest > 0.0,
        "a feed move reaches into the stock: Z{lowest}"
    );
    assert!((lowest - (10.0 - depth)).abs() < 1e-9, "Z{lowest}");
    assert!((highest - 10.0).abs() < 1e-9, "Z{highest}");
    let top = all_z.iter().copied().fold(f64::MIN, f64::max);
    assert!((top - (safe + 10.0)).abs() < 1e-9, "Z{top}");
    assert_eq!(
        all_z.first().copied(),
        Some(safe),
        "the program starts at plain safe height"
    );
    assert!(gcode.contains("Air cut"), "the summary says so");
    // and after its summary block the CLI writes what the core makes of the loaded project
    let core = generate(&f.data, Units::Metric).unwrap().gcode();
    assert!(gcode.starts_with("(Summary") && gcode.ends_with(&format!("{core}\n")));
}
