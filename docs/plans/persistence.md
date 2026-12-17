# Persistence plan (R2.4)

Split from the [model plan](model.md#r24-persistence), which keeps the owners, decisions and gates this plan follows.

Follow [centralized import](../legacy.md). Extend the existing matrix in place. All supported translations run once at import. Keep name translation in src/legacy.rs. The following fixture and slice definitions use inventory labels from #99, defined in [inventory codes](#inventory-codes). Check existing tests/arch_persistence.rs before adding missing coverage. Preserve subsequent fixes above as regression tests. Historical line numbers are hints only.

### Characterization gaps (pinned by Ext 8.0; findings in [legacy.md](../legacy.md#project-format-at-import))

Already covered by `tests/arch_persistence.rs`: round trip and byte-idempotent save for every checked-in
project, unknown keys dropped, `op` wire forms, dangling repair, air on load, job dialect → machine without post, save does not normalize,
old fixtures unconverted. Check this matrix for remaining coverage gaps.

| # | fixture / input | assertion |
|---|---|---|
| G1 | **New fixture** `tests/fixtures/old-project/air_cut_job.project.json` (outside_holes with `job.air:true`; do not edit tests/data) | (a) `load_project` → all `ops[].p.air`, `job.air==false`. (b) `generate` G-code == G-code of the same project with per-op air set by hand (pins C01 `sz_init`; **if it differs, record it, do not fix**). (c) save→load keeps per-op air. (d) CLI `patio-gcode` exit 0; feeds above the stock, rapids at safe+10. (e) a GUI test: open → `doc.data().ops` all air, not dirty, or dirty as observed. |
| G2 | Old positional tabs | Preserve evenly spaced fallback after save/reload and check the warning on import (arch_persistence). |
| G3 | an inline op with `"type"` missing | P12 is decided (refused) and pinned by `arch_persistence::an_operation_without_a_type_refuses_the_file_and_names_it`; a fixture is no longer needed. |
| G4 | an inline loop with `"ops":[1,2]` (alias) | Loads like `"op":[1,2]` and saves as `"op"` (pins the alias before any removal decision). |
| G5 | outside_holes with `"v":99` and `"v":0` | Both load (pins "no version policy", P11). |
| G6 | GUI save with secondary or rest tools | Both tool2 and rest must remain in data.tools after pruning (#100). |
| G7 | rack_two_tools-v0.7.6 through **recovery** (`Snapshot` with that project embedded) | Restore keeps `post:"mach"`; `old_machine_note` is Some after `Action::Recover`. |
| G8 | tx35_two_tools.project.json | load→save→load: `machine.post_package.hash == package_hash(files)` and is unchanged; CLI output bytes are identical before and after the round trip (snapshot portability). |
| G9 | Invalid preset in settings.json | Check warning and preserved unreadable file before fallback. |
| G10 | Malformed tool-libraries.json | Check fallback and retained original. `kept: None` is reached by taking every `.unreadable-N` name: root ignores permissions, so rename/copy cannot portably fail. |
| G11 | a `.patiobackup` whose `machines/index.json` has `v:1` | Refused (backup.rs:254), while `Store::load` accepts the same index (M06). |
| G12 | every tests/data project: `load_project(text)` vs `Document::new(load_project(text))` | Equal data (P19: the double normalize is a no-op on loaded data). |
| G13 | outside_holes with an op `"type": 5` (non-string) | Error text is `Operation 1 has an unknown type "5".` (opkind.rs:208). |

### Inventory codes

Labels from the persistence inventory (#99) that the slices use. Line numbers are hints; check the code.

| Code | Meaning |
|---|---|
| HIST | A rule that exists only to read historical files. Each one moves into `persistence::compat` with a `compat(L-xx)` marker and a row in [legacy.md](../legacy.md). |
| P04 | Air cut: when `job.air` is true at load, every operation gets `p.air = true`, then `job.air = false` (`src/lib.rs`). Safety: losing it makes an old air-cut project cut stock. |
| P05 | A file with no `data.machine` whose raw `job` has `post` or `numbered` gets a machine without a post, so it fails closed at export and is never read as GRBL. Done by an extra raw parse. |
| P11 | No version policy: the project `v` field is passed through and never checked. |
| P12 | An operation with a missing `type` used to become Profile outside; it is now refused (see G3). |
| P19 | `Document::new` repeats `ids::normalize` and `repair_refs` that load already ran. |
| C01 | CAM, the summary and the setup sheet still read `job.air` after load has cleared it. Since [#201](https://github.com/JelmerV/PatioCNC/pull/201) every read goes through `OpParams::runs_in_air`, `Job::runs_in_air` and `Job::initial_safe_z` (resolver, emitter start, cache key, summary, setup sheet). Removing those reads is the rest of slice 8.4. |
| M06 | Machine index versions disagree: `Store::load` accepts any `v`, a backup restore requires `v == 2`. Not decision M6 above. |

---

### Implementation slices (Ext 8)

| slice | goal | files | steps | tests | gate | must NOT do |
|---|---|---|---|---|---|---|
| **8.0 Inventory + characterization** | Pin behaviour before moving anything | `docs/legacy.md`, tests G1-G13 (extend arch_persistence.rs) | Add fixture G1 under tests/fixtures/old-project with a README row. Write the tests. Record surprising results as `// characterization:` comments. | G1-G13 | all pass on unchanged main; no golden diff | change production code; edit tests/data or tx35 |
| **8.1 Load report (diagnostics into the loader)** | One place produces the old-shape notes | src/lib.rs, new `src/persistence/{mod,compat}.rs` (or `project_format`), callers gui/src/app/files.rs:16, patio-gcode.rs:64 | Add `pub fn load_project_with_report(json) -> Result<(ProjectFile, Vec<Note>), String>`. Keep `load_project` as `.map(|r| r.0)`. Move `old_tab_note` detection into compat (keep `machines::old_tab_note` as a re-export or delegate). `old_machine_note` stays a data query (it is valid on saved data). | the existing ids.rs:259 and files.rs:765 unchanged; new: report contains the tab note | identical CLI stderr and GUI banner text | add a second public loader that skips migrations; change note wording |
| **8.2 Compat module** | Isolate HIST rules with markers | src/lib.rs:83-104 → `persistence/compat.rs` | Move air (P04) and dialect detection (P05) verbatim. Replace the second raw parse with a raw `serde_json::Value` probe (or a wire `JobDto` with optional `post`/`numbered`), done once. Tag each rule `// compat(L-xx): see docs/legacy.md`. | G1, machines/mod.rs:518, cli.rs:254, air.rs | goldens byte-identical; the same errors | convert old machines; set any `post`; add a `legacy` feature |
| **8.3 Current-format validate stage** | One normalizer | `persistence/mod.rs`, `src/document/mod.rs` | `validate_and_normalize(&mut ProjectData)` = `ids::normalize` + `repair_refs` in that order. `Document::new` calls it, or asserts that it was already applied (debug). Preserve missing-type refusal and decide version policy with the maintainer, and record the decisions in legacy.md. | G3, G5, G12, tests/ids.rs | no behaviour change unless a decision is approved | reorder normalize and repair; silently refuse files that load today |
| **8.4 Remove the `job.air` leak** | CAM never sees the historical flag | toolpath/** (check open PRs touching `src/toolpath/` first), `Job::runs_in_air`, `Job::initial_safe_z` (src/model.rs) and their callers in summary.rs and setupsheet.rs |  After 8.2 guarantees `job.air==false` post-load, delete the reads (C01), or keep `Job.air` only in the wire DTO. Needs the G1(b) result first: if the G-code differs, decide which is correct. | G1, golden, cache tests | goldens identical | touch toolpath while another open PR edits it; change saved bytes (`"air":false` is always written: Job.air has no skip, model.rs:376) |
| **8.5 Save adapter in core** | The save transform belongs to core | gui/src/app/files.rs:603-610 → `persistence::to_wire(&ProjectFile, path_stem)` | Move the name-from-stem and tool pruning to core. Keep secondary and rest tools (#100). | G6, files.rs tests | save bytes identical to the baseline | change the format; prune more |
| **8.6 Config protection** | Regression coverage (#99, M12) | src/persist.rs, gui/src/prefs.rs, gui/src/toolmgr.rs | Preserve read_config set-aside and warning. If neither rename nor copy works, report the risk of replacement. | G9, G10 | no change to valid files | silently overwrite |
| **8.7 Dead code + markers lint** | Clean up | machines/mod.rs:34-46, model.rs:825, `tests/legacy_markers.rs` | Remove the `Machines` serde derive and `v` if the compiler agrees. Decide the `ops` alias (G4). Add a test that every `compat(L-xx)` marker matches a row in docs/legacy.md and the reverse. | new lint test | clippy + tests | remove the `op` scalar form (current) |
