//! G1 of the persistence characterization ([model plan R2.4](../../docs/plans/model.md#r24-persistence)): a project that still
//! carries the project-wide air-cut switch (`tests/fixtures/old-project/air_cut_job.project.json`, `outside_holes` with
//! `job.air: true`). Loading moves the switch onto every operation and clears it (P04); CAM still reads `job.air` (C01), so these
//! tests pin what the program is before slice 8.4 removes that read. The GUI half (G1(e)) is in
//! `gui/src/app/persistence_tests.rs`.
use super::{root, value};
use patiocnc_core::model::ProjectFile;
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
    assert_eq!(
        old.data, twin.data,
        "after load the two projects are the same data"
    );
    let a = generate(&old.data, Units::Metric).unwrap().gcode();
    let b = generate(&twin.data, Units::Metric).unwrap().gcode();
    assert_eq!(
        a, b,
        "C01: the cleared switch leaves no trace in the program"
    );
    // C01 for slice 8.4: a project whose `job.air` were still set when it reaches CAM (only possible by building one in memory,
    // since load clears it) starts 10 mm higher (`sz_init`) and raises the strategies that read the switch.
    let mut leaked = old.data.clone();
    leaked.job.air = true;
    let c = generate(&leaked, Units::Metric).unwrap().gcode();
    // characterization: current behaviour, see `toolpath::pipeline::new_emitter` (`sz_init`) and C01 in the model plan: CAM
    // still reads `job.air`, so the same operations with the old switch left on make a different program. Load is what keeps
    // the two from meeting today; slice 8.4 removes the read.
    assert_ne!(a, c, "the C01 read of job.air still changes the program");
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
    // program goes to plain safe height (Z5): `sz_init` reads the `job.air` that load cleared.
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
