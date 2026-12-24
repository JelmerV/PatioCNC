# Compatibility at import

Apply supported migrations once, centrally at import. Translate names in [src/legacy.rs](../src/legacy.rs), validate with current loaders and write only current formats. Keep compatibility out of editing, planning and export. Document each supported decision here with a regression test. Each id in the tables below is marked `compat(<id>)` where the code applies it, and `tests/legacy_markers.rs` fails when a marker has no row or a row no marker. The persistence plan covers remaining scattered field aliases.

Pre-0.8 projects require machine reselection. Do not silently interpret machines.json or guess a post. Preserve the project-wide air-cut conversion so a dry run cannot become a cut.

## PutiaCNC names (rebrand decision D2 and D5)

Supported PutiaCNC names map to PatioCNC in [src/legacy.rs](../src/legacy.rs). Name translation does not bypass format validation. The project loader, `load_project_with_report` in [src/persistence/](../src/persistence/mod.rs) (`load_project` is the same without its notes), rejects missing or unknown operation types and zero or duplicate operation IDs. Its current-format stage, `persistence::validate_and_normalize`, normalizes IDs before repairing references; `Document::new` runs the same stage, a no-op on a loaded project. If obsolete positional tab anchors leave an empty manual list, it uses evenly spaced tabs and its load report advises checking placement (the CLI prints it as a note, the app as a warning). Preserve this across save and reload (tests/arch_persistence.rs).

| id | Family | Old name | Read as | Where | Test |
|---|---|---|---|---|---|
| L-PUTIA-01 | Project | `"app": "putia-cnc"`; `.putia`, `.putiacnc` | `"patio-cnc"`; Save asks for a new `.patio` name and never overwrites the old file | `src/persistence/mod.rs` `load_project_with_report`; `gui/src/app/files.rs` | `tests/legacy_names.rs`; `files::saved_project_tests::a_putiacnc_project_opens_and_save_does_not_overwrite_it` |
| L-PUTIA-02 | Recovery snapshot | `"putia-recovery-v1"`, `*.putia-recovery` | `"patio-recovery-v1"` | `gui/src/recovery.rs` | `recovery::tests::a_putiacnc_recovery_snapshot_is_offered` |
| L-PUTIA-03 | Tool library export | `"putia-cnc-tools"` | `"patio-cnc-tools"` | `src/toollib.rs` `ToolLibs::import` | `tests/legacy_names.rs` |
| L-PUTIA-04 | Tool library store | `"putia-cnc-toollibs"` | `"patio-cnc-toollibs"` (written back new) | `src/toollib.rs` `ToolLibs::parse_json` | `tests/legacy_names.rs` |
| L-PUTIA-05 | Machine file | `*.putiamachine` | the same zip as a `.patiomachine` (offered by Import machine) | `gui/src/machmgr.rs` | the zip reader is extension-blind (`machines::store` tests) |
| L-PUTIA-06 | Setup backup | `"app": "putiacnc-setup"`, `*.putiabackup` | `"patiocnc-setup"` | `src/backup.rs` `Manifest::parse`; `gui/src/backup.rs` | `tests/legacy_names.rs` |
| L-PUTIA-07 | Config folder | `~/.config/putiacnc`, `%APPDATA%\PutiaCNC`, `~/Library/Application Support/PutiaCNC` | imported once, on the first start, into PatioCNC's folder; the old folder is never changed | `src/legacy.rs` `import_config_on_first_start`; `gui/src/main.rs` | `legacy::tests::a_putiacnc_config_folder_is_imported_and_left_untouched` |

Not translated: the old binaries (`putiacnc`, `putia-gcode`, `putia-i18n`), the `PUTIACNC_*` and `PUTIA_*` environment
variables, the old desktop id and the old MIME type (PatioCNC lists it in its `.desktop` file without defining it).

## Project format at import

The loader's rules for older project shapes. Each one that translates an old shape lives in `persistence::compat` (the `ops`
alias in its serde attribute), tagged with its id as `compat(L-xx)`, and runs once in the loader, `load_project_with_report`. The
rules that read the file's text (P05, tab anchors) read it through one `compat::Probe`, which keeps only `data.job` and `data.ops`
and lets each rule parse its own part. Codes (P04, C01, M06) are the plan's [inventory codes](plans/persistence.md#inventory-codes).
Core tests are in `tests/arch_persistence.rs` and its submodules; app tests in `gui/src/app/tests/persistence.rs`.

| id | Rule | Old shape | Read as | Where | Test |
|---|---|---|---|---|---|
| L-PROJ-01 | Air cut (P04) | `job.air: true` | `air` on every operation, read from the file's text; the model has no project switch and saving writes no `job.air` (M21) | `persistence::compat::air_cut_onto_operations` | `arch_persistence::old_air_cut` (G1, fixture `tests/fixtures/old-project/air_cut_job.project.json`); `app::tests::persistence::g1e_*` |
| L-PROJ-02 | Job dialect (P05) | no `data.machine`, `job.post` or `job.numbered` (any value but `null`; a job whose old keys cannot be read, such as a key given twice, counts too: the rule fails closed) | a machine copy without a post: export is refused until a machine is chosen | `persistence::compat::machine_for_job_dialect` (`Probe::job_names_a_dialect`) | `arch_persistence::a_job_dialect_*`; `arch_persistence::compat::*`; `app::tests::persistence::g7_*` |
| L-PROJ-03 | Tab anchors by shape index | `tabPts[].l` without `s` | evenly spaced tabs, with a note naming the operation in the load report (`persistence::Note::OldTabs`) | `persistence::compat` (`even_tabs_for_lost_anchors`, `Probe::old_tab_ops`, `old_tab_note`; `machines` re-exports the last two) | `arch_persistence::old_positional_tabs_*` (G2); `arch_persistence::report::*` |
| L-PROJ-04 | `ops` alias (kept: decision M17) | a shape's `"ops"` | `"op"`, written back as `"op"`; a shape with both is refused | `model::LoopData::ops` | `arch_persistence::gaps::g4_*` |
| L-PROJ-05 | Old groups | a shape's `ug` (Ctrl+G), on the drawing or in a Part; a `ShapeGroup` with no text, linked feature or generated record (an imported drawing) | a Part with one instance, or a group inside its Part, at the same place in the cutting order (`cut_order`), with its name. An eye or lock all its shapes have moves to the instance, one that some have stays on those. One locked shape (by itself, its layer or its text) locks the instance too, which stays locked when that layer is unlocked; the bare group goes and its shapes are locked when it was. Runs last, and compares the shapes as they are cut before and after. A group that would change them, or be separated from what it belongs to (part of a linked feature and its sources, an inlay whose pocket also cuts another group, part of a text or generated set, a relief's source, part of a live array, an inlay in one, or tabs that take too long to measure), keeps `ug` and is named in the load report (`persistence::Note::OldGroups`). `ug` is still written for these and by Ctrl+G until plan step GL4a | `persistence::compat::old_groups` | `old_groups::`; `recovery::tests::a_recovery_copy_with_old_groups_restores_as_parts` |
| L-PROJ-06 | Features made in the Part editor | a linked feature in a Part whose settings do not make its outlines: older versions kept them for the stock, and refused to cut such a Part | the outlines never change. Settings that make exactly those outlines when read from one of the places the Part is in are converted to the Part's own coordinates; settings already in those are up to date within `linked::kept`'s tolerance. The search has one work budget for a file; a feature after that is tried at one place. Without such settings the feature becomes plain shapes; an inlay stays linked but is not cut until its plug is placed again (`center_mm` out of range). One that cannot be made at all (a source or setting is wrong, or tabs or operations hold it) is kept and not cut. A note names each of the last three (`persistence::Note::OldFeatures`, `OldPlugs`, `HeldFeatures`; a plug that still waits is named again at every opening) | `persistence::compat::features_in_parts` (`shapes::linked::old`) | `tests/old_part_features.rs` (fixtures `tests/fixtures/old-part-features`); `recovery::tests::a_recovery_copy_says_what_changed` |
| L-PROJ-07 | An inlay plug's own piece of stock (MS2) | `ops[].p.piece` on a plug: the piece's place, size, material and zero, or `same: true` for one that replaced the main stock (with its size and zero) | a [sheet](architecture/document.md#sheets) named "Plug" (then "Plug 2" and so on) and `ops[].p.sheet`, read from the file's text; the model has no `piece` and saving writes none. The sheet goes where the piece was when that place is free, else to a new one, and the plug moves with it: what the plug cuts on its board does not change. Two pieces at one place become two sheets. A sheet has its own clamps when the piece had others than the first sheet (a piece beside the stock: those drawn under it). A shape the plug shared with another operation is copied for it, on the drawing or in its group, as both boards had it; what it cut by layer, and what another operation cut of its shapes that way, becomes links. In a turned group a point can move 1/1000 mm. Notes name a plug whose piece cannot be read or be a sheet, and which stays where it was drawn (`persistence::Note::LostBlanks`), one that sticks out of its sheet (`PlugsOffSheets`), and operations with shapes beside the first sheet, which are no longer cut now that there are two (`BesideSheets`) | `persistence::compat::blanks` | `plug_sheets::` (conversion half) |
| — | Project version (P11, M14, CV2a, G11, MS1) | `v` 0 (or absent), 1, 2, 3, 4 or 5 | read as it is, no migration; a write stamps the lowest version that holds the project: 5 when it has a second sheet (`ProjectData::sheets`), 4 when a group holds a group (`PartDef.children`), 3 when a shape has native curve geometry (`cv`), otherwise 2 (`project_for_save`; `save_project` also lifts a project to 3, 4 or 5 and writes one stamped 3, 4 or 5 that no longer needs it lower). A `v` above 5 is refused as a newer version's file, also when the rest of it does not decode; native geometry in a file below 3, `children` in one below 4 and `sheets` in one below 5 are refused, and so is a shape with `ce` but no `cv`; `data.v` is dropped | `persistence::CURRENT_VERSION`, `model::native` | `arch_persistence::gaps::g5_*`, `model::native::tests`, `nested_groups::`, `sheets::` |

**Generated records and older builds** (decision: maintainer, 2026-12-17). A build reads the saved records of generated
sets (`ShapeGroup.generated`) leniently: a record of a kind or a version it does not know is dropped on load, the file still
opens, and the shapes stay as ordinary shapes (`model::generated::lenient`). Saving from that build then writes the project
without the record. For a fitted set (kind `fit_joints`) the record is the only copy of the design as drawn, so a build
without that kind, or without its version 2, loses the drawing with it: the fitted shapes remain. This loss is accepted;
the project version (`CURRENT_VERSION`) is not raised to make older builds refuse such a file. Within this build, the
`fit_joints` record is read in both shapes it has had, neither of which a release has written: version 1 (no `last`
shapes; fingerprint and feature keys as numbers) and version 2 (with `last`; those as hex digits). Version 2 is what is
written; a version 1 record becomes version 2 at the first refit that finds its set.

Pinned as they are, to decide in later slices (each a `// characterization:` comment in its test):

- **Recovery skips the text rules** (G7). A recovery snapshot holds its project as a `ProjectFile`, so the rules that read the file's
  text (P05, tab anchors) never see it. A snapshot whose project keeps the dialect in `job.post` recovers with the default machine
  (GRBL) and no note, while the same project opened as a file cannot export. Snapshots this version writes are not affected.
- **Machine index versions** (M06, G11). `Store::load` reads a `v: 1` index; a backup holding it is refused on restore.
- **Settings presets** (G9). One invalid operation preset makes the whole `settings.json` unreadable: it is kept aside and every
  setting falls back to its default.
- **A `null` operation type** (G13) gets the generic malformed-file message, not "Operation n has no type".
