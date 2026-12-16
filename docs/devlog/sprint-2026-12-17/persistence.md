# Sprint 2026-12-17: persistence boundary (Ext 8)

An unattended sprint through the slices of the [persistence plan](../../plans/persistence.md): 8.1, 8.2, 8.3, 8.5, 8.6 and 8.7, in
that order, one stacked pull request per slice (each based on the previous slice's branch, the first on `main`). Nothing is merged
by the sprint. 8.4 (removing the `job.air` reads, C01) is skipped: it edits `src/toolpath/`, where another sprint works. It is the
next slice to take once that lane is free; it needs 8.2 (done here) and the G1(b) result (recorded in [legacy.md](../../legacy.md#project-format-at-import)).

Out of scope throughout: `src/opsettings.rs`, `src/toolpath/` and the generators work (Ext 5a).

## Gates for every slice

Before each pull request: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`,
`cargo nextest run --locked --workspace --no-fail-fast`, and the slice's gates: the 8.0 characterization tests
(`arch_persistence::*`, `app::tests::persistence::*`) still pass, identical CLI stderr and GUI banner text, goldens and
`tests/data/tx35/` untouched.

CLI stderr is compared with a baseline taken on `main` (d9adf7a): `patio-gcode` run on every checked-in project (`tests/data`,
`tests/fixtures/old-project`, `examples/projects`) and on 20 historical and malformed variants (missing, unknown, numeric and
null operation types, `job.air`, `job.post`, `job.numbered`, a duplicated `job.post`, versions 0 and 99, broken JSON, another
app, a PutiaCNC tag, operation id 0 and duplicated ids, old tab anchors on unnamed and on three operations, the `ops` alias, no
`data`), each with an empty config folder: exit code, a hash of stdout and the full stderr. The same files go through
`load_project`, `save_project`, `project_for_save` and `Document::new` for a hash of the saved bytes. The harness lives outside
the repository; its results are quoted in each slice's section. Until the version change in 8.3, the load-and-save half saw only
the 20 variants: it was given repository paths relative to its own folder. Rerun over all 43 inputs at main and at every slice
head, it gives the results quoted below.

Two fixes were decided by the maintainer during review and land in the slice that owns the rule: the old-tab note's label for
an unnamed operation (8.1) and the job-dialect rule failing closed (8.2). The comparison differs from `main` in each fix's own
input and nowhere else, and every later slice carries those two differences; "identical" below means identical but for them.

## Slices

### 8.1 Load report

`persistence::load_project_with_report(json) -> Result<(ProjectFile, Vec<Note>), String>` is the one loader; `load_project` is it
without the notes. The loader moved from `src/lib.rs` into `src/persistence/mod.rs` unchanged, and the tab-anchor rule
(`old_tab_ops`, `old_tab_note`) into `src/persistence/compat.rs`, re-exported by `machines` under its old path. The CLI and the app
print the report (`note: ...` on stderr; a warning banner) instead of reading the tab note from the text themselves.
`old_machine_note` stays a question about the data, outside the report.

Gates: baseline comparison identical (CLI exit codes, stdout hashes and stderr for all 43 inputs; load errors and saved-byte
hashes) but for the label fix below; 8.0 tests pass; the GUI test of the old-tab banner now compares the banner with `machines::old_tab_note` word for word;
goldens and `tests/data/` untouched.

Found on `main`, kept as they are (each would change output the gates pin), for the maintainer:

- **An unnamed operation's label in the old-tab note was " 1"** (`compat::old_tab_ops` read the kind from `p.kind`; files keep it
  in `p.type`, every one of them, the pre-0.8.0 fixtures included), so the note said "Manual tabs of  1 were placed ...".
  **Fixed in this slice on your decision:** the label reads `p.type`, so the note says "Manual tabs of Profile outside 1 were
  placed ...". The baseline comparison differs in exactly that line, for the one input with an unnamed operation; saved bytes and
  everything else are unchanged. `machines::tests::old_tab_note_names_operations_with_index_anchored_tabs_only` had been written
  with `"kind"` keys (which only the bug read); it now uses `"type"`, as files do. Pinned by
  `arch_persistence::report::an_unnamed_operation_with_old_tabs_is_named_by_its_kind_and_number`.
- **A duplicated `job.post` key switches the dialect rule off** (P05): the rule's own parse of the text fails on the duplicate, the
  project gets no machine copy and exports as GRBL (CLI exit 0) where a single `job.post` refuses the export. No version of the
  app writes a duplicate key. Pinned in 8.2, where the rule moves.

### 8.2 Compat module

The air cut (P04) and the job dialect (P05) moved verbatim into `persistence::compat` (`air_cut_onto_operations`,
`machine_for_job_dialect`), beside the tab-anchor rule; each rule is tagged `compat(L-PROJ-01..04)` (the `ops` alias in
`model::LoopData::ops` included) with its row in `docs/legacy.md`. The dialect rule's own full parse of the text is gone: one
`compat::Probe` reads the text once, keeping `data.job` and `data.ops` as raw slices (serde_json's `raw_value` feature, no new
crate, `Cargo.lock` unchanged), and each text rule parses only its slice with the same types as before. That keeps every rule's
behaviour exact, even on input that makes another rule's parse fail (pinned by `arch_persistence::compat`). The air rule needs no
text. No old machine is converted, no post is set, and there is no `legacy` feature.

Gates: baseline comparison identical (all 43 inputs) but for the two decided fixes; 8.0 tests pass; goldens and `tests/data/`
untouched; the same errors.

The duplicated `job.post` finding of 8.1: **fixed in this slice on your decision**, the dialect rule fails closed. A job whose
old keys cannot be read (a key given twice, the only way that parse fails once the file has loaded) counts as naming a dialect: the
project gets a machine copy without a post and cannot export, exactly like the same project with the key once (same saved bytes,
same CLI note and error). The baseline comparison differs in that input alone (and in the 8.1 label fix). Pinned by
`arch_persistence::compat::a_job_whose_old_keys_cannot_be_read_names_a_dialect` and
`the_cli_refuses_to_export_a_project_whose_job_has_its_post_twice`.

### 8.3 Current-format validate stage

`persistence::validate_and_normalize(&mut ProjectData)` is `ids::normalize` then `shapes::repair_refs`, in that order. The loader
and `Document::new` both call it (new projects, samples and recoveries go through `Document::new` only). On a loaded project it is
a fixed point (`arch_persistence::normalize`, G12). The missing-type refusal (G3) is unchanged and still decided on the file,
before this stage.

Gates for the validate stage: baseline comparison identical (all 43 inputs); 8.0 tests pass; goldens and `tests/data/` untouched;
no behaviour change. The version policy below changes behaviour on purpose.

**Version policy (M14), decided in review: the current version is 2, stamped on save.** `persistence::CURRENT_VERSION = 2`. A
file of version 0 (or none), 1 or 2 loads as before, with its `v` as read; a file save (`project_for_save`, so the app's Save and
Save As) writes 2; `save_project` alone, which the recovery snapshot uses, passes `v` through; `shapes::blank_project` starts at 2.
A `v` above 2 is refused, also when the rest of the file no longer decodes as this version's:
"This project was saved by a newer version of PatioCNC (project format {v}; this version reads formats up to {current}). Open it
with that version or a newer one." The wording is mine: change it if you prefer another. A negative or text `v` stays a malformed
file. G5 is re-pinned under the recorded decision (`docs/plans/model.md`, M14). Baseline: the only CLI difference is the
version-99 variant, now refused (exit 1, the message above); the `project_for_save` hash changes for the 9 inputs whose `v` is
not 2 (the 8 version-1 files and the version-0 variant), and every other hash is identical.

### 8.5 Save adapter in core

Most of the save transform was already in core (`project_for_save`, #100); what the app still did itself, taking the name from the
path's stem and writing atomically, moved too. `persistence::save_to(path, &ProjectFile)` is the whole save:
`persistence::to_wire(p, stem)` (`save_project(&project_for_save(p, stem))`) written with `persist::write_atomic`. The app's
`write_project` calls it and keeps only its own state (recovery, saved mark, recent files). `project_for_save` moved into
`persistence` and stays re-exported at the crate root. Nothing is pruned that was kept before (tool, tool2, rest; G6).

Gates: baseline comparison identical; `arch_persistence::save` checks `save_to` writes the pre-8.5 bytes for every checked-in
project, and a GUI test checks Save writes the same bytes; 8.0 tests (G6 included) pass; goldens and `tests/data/` untouched.

### 8.6 Config protection

The protection itself was in place (#99, M12): `persist::read_config` sets an unreadable settings or tool-library file aside as
`<name>.unreadable[-n]`, and the app reports it; 8.0 pinned it from the app (G9, G10). What the app still decided, the wording of
the report and whether it says the file was kept or will be replaced, moved into core as `SetAside::note()` (same strings, so no
translation changes); `prefs::read_config` only collects the notes. New core tests: the note names where the file was kept; when no
name is free (the portable stand-in for a failing rename and copy) the file stays where it is and the note says the next save
replaces it; a readable file is never touched (bytes, modified time, no file set aside).

Gates: baseline comparison identical; 8.0 tests (G9, G10) pass; goldens and `tests/data/` untouched; no change to valid files.

### 8.7 Dead code and the markers lint

`machines::Machines` lost its serde derives and its `v` field, and `fn one` went with them: the compiler agreed (the struct is the
in-memory list `Store` reads from the machine folders and `machines/index.json`; nothing serializes it, and the pre-0.8
`machines.json` it once was is not read). `tests/legacy_markers.rs` checks that every `compat(L-XX-NN)` marker in `src/` and
`gui/src/` names a row of `docs/legacy.md` and every row is marked; both failure directions were tried by hand (a stray
`compat(L-PROJ-99)`, an unmarked L-PROJ-04) and fail with the id named. `src/AGENTS.md` now points at the loader in `persistence/`
(it still said `lib.rs`).

Gates: baseline comparison identical; 8.0 tests pass; goldens and `tests/data/` untouched. Being the top of the stack, this slice
also ran the shared-process `cargo test --locked --workspace --no-fail-fast` (passes) for the cumulative diff.

**Stopped part, waiting for you: the `ops` alias (G4, L-PROJ-04).** K11 keeps it "until explicitly reviewed", and removing it would
refuse files that load today, so it stays: a shape's `"ops"` is read as `"op"` and written back as `"op"`; a shape with both is
refused with serde's duplicate-field message. Decide whether to keep reading it (then nothing to do) or to retire it (then a
version or a refusal message is needed, which ties it to the M14 question of 8.3). The markers lint does not depend on it.

## Summary

| Slice | PR | Base | Waiting for you |
|---|---|---|---|
| 8.1 load report | #162 | `main` | — (the old-tab label fixed on your decision) |
| 8.2 compat module | #165 | #162 | — (the dialect rule fails closed, on your decision) |
| 8.3 validate stage | #167 | #165 | the version policy (M14): current number, stamping on save, wording |
| 8.4 `job.air` leak | — | — | skipped: edits `src/toolpath/`; next once that lane is free (needs 8.2 and the G1(b) result) |
| 8.5 save adapter | #170 | #167 | — |
| 8.6 config protection | #172 | #170 | — |
| 8.7 dead code, markers lint | #174 | #172 | the `ops` alias (G4) |
