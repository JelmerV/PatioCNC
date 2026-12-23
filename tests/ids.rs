//! Integration tests for stable shape ids (phase 1 of three-step-workflow):
//! - random edits through core functions keep ids unique and strictly in `1..EXPANDED_ID` (and `sid < EXPANDED_ID`);
//! - loading JSON with reserved or duplicate ids (`0`, `EXPANDED_ID`, `u64::MAX`, duplicates, `sid >= EXPANDED_ID`) normalizes cleanly;
//! - every sample project and every file in `examples/projects/` round-trips preserving exact shape ids;
//! - `tests/data/old_tab_anchors.project.json` drops its legacy index-anchored tabs on load, reports them via `machines::old_tab_note`,
//!   and `patio-gcode` prints the `note:` line and exits 0.

use patiocnc_core::ids::ObjectId;
use patiocnc_core::ids::{self, EXPANDED_ID};
use patiocnc_core::model::{GridArray, LoopData, ProjectData, ProjectFile};
use patiocnc_core::{arrays, load_project, machines, sample, save_project, shapes};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn assert_valid_ids(d: &ProjectData, ctx: &str) {
    assert!(
        d.sid < EXPANDED_ID,
        "{ctx}: sid {} must stay below EXPANDED_ID",
        d.sid
    );
    let mut seen = HashSet::with_capacity(d.loops.len());
    for (i, l) in d.loops.iter().enumerate() {
        assert!(
            l.id > ObjectId::NONE && l.id.get() < EXPANDED_ID,
            "{ctx}: loop[{i}] has invalid id {}",
            l.id
        );
        assert!(
            seen.insert(l.id),
            "{ctx}: duplicate shape id {} at loop[{i}]",
            l.id
        );
        assert!(
            l.id <= ObjectId::from_wire(d.sid),
            "{ctx}: loop[{i}] id {} exceeds sid {}",
            l.id,
            d.sid
        );
    }
    for o in &d.ops {
        if let Some(tabs) = &o.p.tab_pts {
            for t in tabs {
                assert!(
                    t.s > ObjectId::NONE && t.s.get() < EXPANDED_ID && seen.contains(&t.s),
                    "{ctx}: op {} has tab pointing to missing/invalid shape {}",
                    o.id,
                    t.s
                );
            }
        }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() % 100_000) as f64 / 100_000.0 * (hi - lo)
    }
}

#[test]
fn random_core_edits_keep_ids_unique_and_below_expanded() {
    for seed in 1u64..=12 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut d = shapes::blank_project().data;
        d.loops.clear();
        ids::normalize(&mut d);

        for step in 0..80 {
            let act = r.below(10);
            match act {
                // Add a new shape with a fresh id
                0..=2 => {
                    let x = r.f(5.0, 120.0);
                    let y = r.f(5.0, 80.0);
                    let mut l = if r.below(2) == 0 {
                        shapes::new_rect(
                            [x, y],
                            [x + r.f(5.0, 25.0), y + r.f(5.0, 25.0)],
                            0.0,
                            None,
                        )
                    } else {
                        shapes::new_circle([x, y], r.f(3.0, 15.0), None)
                    };
                    l.id = ids::fresh(&mut d);
                    d.loops.push(l);
                }
                // Duplicate a random subset of shapes with GroupCopies + fresh ids + tab copy
                3 if !d.loops.is_empty() => {
                    let mut gc = shapes::GroupCopies::new(&d.loops);
                    let k = 1 + r.below(d.loops.len().min(3));
                    let mut src_ids = Vec::new();
                    for _ in 0..k {
                        let id = d.loops[r.below(d.loops.len())].id;
                        if !src_ids.contains(&id) {
                            src_ids.push(id);
                        }
                    }
                    let pos = ids::positions(&d, &src_ids.iter().copied().collect());
                    let copies: Vec<(ObjectId, LoopData)> = pos
                        .into_iter()
                        .map(|i| {
                            let orig = d.loops[i].id;
                            let mut cp = d.loops[i].clone();
                            gc.apply(&mut cp);
                            shapes::translate(&mut cp, 4.0, 4.0);
                            (orig, cp)
                        })
                        .collect();
                    for (orig, mut cp) in copies {
                        let new_id = ids::fresh(&mut d);
                        cp.id = new_id;
                        d.loops.push(cp);
                        shapes::tabs_copy(&mut d.ops, orig, new_id);
                    }
                }
                // Delete a random subset
                4 if !d.loops.is_empty() => {
                    let id = d.loops[r.below(d.loops.len())].id;
                    shapes::delete_shapes(&mut d, &patiocnc_core::selection::Selection::from([id]));
                }
                // Create an outside operation and place a manual tab on a shape
                5 if !d.loops.is_empty() => {
                    let id = d.loops[r.below(d.loops.len())].id;
                    shapes::add_operation(
                        &mut d,
                        &patiocnc_core::selection::Selection::from([id]),
                        patiocnc_core::opkind::OpKind::Outside,
                    );
                    if let Some(op) = d.ops.last_mut() {
                        op.p.tabs = true;
                        let b = shapes::bbox(d.loops.iter().find(|l| l.id == id).unwrap()).unwrap();
                        if let Some(t) =
                            shapes::tab_anchor(&d.loops, id, [(b[0] + b[2]) / 2.0, b[1]])
                        {
                            op.p.tab_pts = Some(vec![t]);
                        }
                    }
                }
                // Create or flatten a live grid array
                6 if !d.loops.is_empty() => {
                    if let Some(arr) = d.arrays.first().map(|a| a.id) {
                        let added = arrays::flatten(&mut d, arr);
                        assert!(added
                            .iter()
                            .all(|&id| id.get() > 0 && id.get() < EXPANDED_ID));
                    } else {
                        let i = r.below(d.loops.len());
                        let g = GridArray {
                            cols: 2,
                            rows: 2,
                            sx: 4.0,
                            sy: 4.0,
                            ..GridArray::default()
                        };
                        arrays::create(&mut d, &[i], g);
                    }
                }
                // Mirror or rotate a selection
                7 if !d.loops.is_empty() => {
                    let id = d.loops[r.below(d.loops.len())].id;
                    let sel = BTreeSet::from([id]);
                    let tabs0 = shapes::tab_positions(&d.loops, &d.ops, &sel);
                    if r.below(2) == 0 {
                        shapes::mirror_selection(&mut d.loops, &mut d.ops, &sel, true, &tabs0);
                    } else {
                        shapes::rotate_selection(
                            &mut d.loops,
                            &mut d.ops,
                            &sel,
                            [50.0, 50.0],
                            30.0,
                            &tabs0,
                        );
                    }
                }
                // Reorder loops
                8 if d.loops.len() >= 2 => {
                    let a = r.below(d.loops.len());
                    let b = r.below(d.loops.len());
                    d.loops.swap(a, b);
                }
                // Expand live arrays and verify expanded ids are in the reserved range while project stays clean
                _ => {
                    let exp = patiocnc_core::expand::cutting(&d);
                    for l in &exp.loops[d.loops.len()..] {
                        assert!(
                            l.id.get() >= EXPANDED_ID,
                            "seed {seed} step {step}: expanded shape id must be >= EXPANDED_ID"
                        );
                    }
                }
            }
            shapes::repair_refs(&mut d);
            assert_valid_ids(&d, &format!("seed {seed} step {step} act {act}"));
        }
    }
}

#[test]
fn loading_json_with_reserved_or_duplicate_ids_normalizes_cleanly() {
    let mut f = shapes::blank_project();
    let mut a = shapes::new_rect([0.0, 0.0], [10.0, 10.0], 0.0, None);
    let mut b = shapes::new_rect([20.0, 0.0], [30.0, 10.0], 0.0, None);
    let mut c = shapes::new_rect([40.0, 0.0], [50.0, 10.0], 0.0, None);
    let mut d = shapes::new_rect([60.0, 0.0], [70.0, 10.0], 0.0, None);
    let mut e = shapes::new_rect([80.0, 0.0], [90.0, 10.0], 0.0, None);
    a.id = ObjectId::NONE;
    b.id = ObjectId::from_wire(EXPANDED_ID);
    c.id = ObjectId::from_wire(u64::MAX);
    d.id = ObjectId::from_wire(7);
    e.id = ObjectId::from_wire(7); // duplicate of d
    f.data.loops = vec![a, b, c, d, e];
    f.data.sid = u64::MAX;

    let json = save_project(&f).unwrap();
    let loaded = load_project(&json).unwrap();
    assert_valid_ids(&loaded.data, "normalized corrupt json");
    assert_eq!(
        loaded.data.loops[3].id,
        ObjectId::from_wire(7),
        "the first valid occurrence of 7 keeps its id"
    );
    assert_ne!(
        loaded.data.loops[4].id.get(),
        7,
        "the duplicate is reassigned"
    );

    // Deterministic: loading the same corrupt JSON a second time gives identical ids.
    let loaded2 = load_project(&json).unwrap();
    let ids1: Vec<u64> = loaded.data.loops.iter().map(|l| l.id.get()).collect();
    let ids2: Vec<u64> = loaded2.data.loops.iter().map(|l| l.id.get()).collect();
    assert_eq!(ids1, ids2);
    assert_eq!(loaded.data.sid, loaded2.data.sid);
}

#[test]
fn samples_and_example_projects_round_trip_with_exact_ids() {
    for kind in [
        sample::Kind::NamePlate,
        sample::Kind::Box,
        sample::Kind::Relief,
        sample::Kind::ShapedRelief,
        sample::Kind::Oval,
        sample::Kind::FlutedColumn,
    ] {
        let mut f = shapes::blank_project();
        sample::fill_kind(&mut f.data, false, kind).unwrap();
        assert_valid_ids(&f.data, &format!("sample {kind:?}"));
        let before: Vec<u64> = f.data.loops.iter().map(|l| l.id.get()).collect();
        let before_sid = f.data.sid;
        let json = save_project(&f).unwrap();
        let back = load_project(&json).unwrap();
        let after: Vec<u64> = back.data.loops.iter().map(|l| l.id.get()).collect();
        assert_eq!(
            after, before,
            "sample {kind:?} ids changed across round trip"
        );
        assert_eq!(
            back.data.sid, before_sid,
            "sample {kind:?} sid changed across round trip"
        );
    }

    let dir = root().join("examples/projects");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".project.json"))
        {
            continue;
        }
        count += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let loaded: ProjectFile = load_project(&text).unwrap();
        assert_valid_ids(&loaded.data, &path.display().to_string());
        let before: Vec<u64> = loaded.data.loops.iter().map(|l| l.id.get()).collect();
        let before_sid = loaded.data.sid;
        let saved = save_project(&loaded).unwrap();
        let again = load_project(&saved).unwrap();
        let after: Vec<u64> = again.data.loops.iter().map(|l| l.id.get()).collect();
        assert_eq!(
            after,
            before,
            "{} ids changed across round trip",
            path.display()
        );
        assert_eq!(
            again.data.sid,
            before_sid,
            "{} sid changed across round trip",
            path.display()
        );
    }
    assert!(count > 0, "expected example projects in {}", dir.display());
}

#[test]
fn old_tab_anchors_fixture_falls_back_to_even_tabs_reports_note_and_cli_exits_zero() {
    let path = root().join("tests/data/old_tab_anchors.project.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let note = machines::old_tab_note(&text).expect("old_tab_note should report legacy tabs");
    assert!(
        note.contains("Outer profile"),
        "note should name the operation: {note}"
    );

    let proj = load_project(&text).unwrap();
    assert_valid_ids(&proj.data, "old_tab_anchors");
    assert_eq!(
        proj.data.ops[0].p.tab_pts, None,
        "legacy index-anchored tabs cannot be kept: evenly spaced tabs hold the part instead"
    );

    let bin = env!("CARGO_BIN_EXE_patio-gcode");
    let out = Command::new(bin).arg(&path).output().unwrap();
    assert!(
        out.status.success(),
        "patio-gcode failed ({:?}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("note:") && stderr.contains("Outer profile"),
        "expected note naming Outer profile on stderr, got:\n{stderr}"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("G21"), "expected valid G-code on stdout");
}
