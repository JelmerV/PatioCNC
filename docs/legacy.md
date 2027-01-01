# Compatibility at import

**Policy (maintainer, 23 December 2026): only projects of upstream PutiaCNC must still open.** PatioCNC has no release to support yet, so files of earlier PatioCNC versions are not supported. Do not add compatibility code for them until the maintainer says there is a release to support. There is one project format (decisions [G20 to G22](plans/groups-and-layers-decisions.md#no-compatibility-with-earlier-patiocnc-versions)); another PatioCNC format is refused with a message that names it.

**Machine and settings files (maintainer, 24 December 2026, decision [G23](plans/groups-and-layers-decisions.md#no-compatibility-with-earlier-patiocnc-versions)): the same.** Those of earlier PatioCNC versions are refused with a message, or reset. A refused machine file is never overwritten or deleted without a copy next to it, and no safe Z or units are made up for a machine. What PutiaCNC's folder needs is translated while it is imported (L-PUTIA-07).

Apply supported migrations once, centrally at import. Translate names in [src/legacy.rs](../src/legacy.rs), validate with current loaders and write only current formats. Keep compatibility out of editing, planning and export. Document each supported decision here with a regression test. Each id in the tables below is marked `compat(<id>)` where the code applies it, and `tests/legacy_markers.rs` fails when a marker has no row or a row no marker. The persistence plan covers remaining scattered field aliases.

Pre-0.8 projects require machine reselection. Do not guess a post. Preserve the project-wide air-cut conversion so a dry run cannot become a cut.

## PutiaCNC names (rebrand decision D2 and D5)

Supported PutiaCNC names map to PatioCNC in [src/legacy.rs](../src/legacy.rs). Name translation does not bypass format validation. The project loader, `load_project_with_report` in [src/persistence/](../src/persistence/mod.rs) (`load_project` is the same without its notes), rejects missing or unknown operation types and zero or duplicate operation IDs. Its current-format stage, `persistence::validate_and_normalize`, normalizes IDs before repairing references; `Document::new` runs the same stage, a no-op on a loaded project. If obsolete positional tab anchors leave an empty manual list, it uses evenly spaced tabs and its load report advises checking placement (the CLI prints it as a note, the app as a warning). Preserve this across save and reload (tests/arch_persistence.rs).

| id | Family | Old name | Read as | Where | Test |
|---|---|---|---|---|---|
| L-PUTIA-01 | Project | `"app": "putia-cnc"`; `.putia`, `.putiacnc`, `.json` | `"patio-cnc"`; Save asks for a new `.patio` name and never overwrites the old file | `src/persistence/mod.rs` `load_project_with_report`; `gui/src/app/files.rs` | `tests/legacy_names.rs`; `files::saved_project_tests::a_putiacnc_project_opens_and_save_does_not_overwrite_it`, `a_putiacnc_project_named_json_is_not_overwritten_either` |
| L-PUTIA-02 | Recovery snapshot | `"putia-recovery-v1"`, `*.putia-recovery` | `"patio-recovery-v1"` | `gui/src/recovery.rs` | `recovery::tests::a_putiacnc_recovery_snapshot_is_offered` |
| L-PUTIA-03 | Tool library export | `"putia-cnc-tools"` | `"patio-cnc-tools"` | `src/toollib.rs` `ToolLibs::import` | `tests/legacy_names.rs` |
| L-PUTIA-04 | Tool library store | `"putia-cnc-toollibs"` | `"patio-cnc-toollibs"` (written back new) | `src/toollib.rs` `ToolLibs::parse_json` | `tests/legacy_names.rs` |
| L-PUTIA-05 | Machine file | `*.putiamachine` | the same zip as a `.patiomachine` (offered by Import machine) | `gui/src/machmgr.rs` | the zip reader is extension-blind (`machines::store` tests) |
| L-PUTIA-06 | Setup backup | `"app": "putiacnc-setup"`, `*.putiabackup` | `"patiocnc-setup"`; a machine whose file is refused, as one without a safe Z, is left out and named | `src/backup.rs` `Manifest::parse`, `Bundle::from_zip`; `gui/src/backup.rs` | `tests/legacy_names.rs`; `backup::tests::a_refused_machine_is_left_out_and_named` |
| L-PUTIA-07 | Config folder | `~/.config/putiacnc`, `%APPDATA%\PutiaCNC`, `~/Library/Application Support/PutiaCNC` | imported once, on the first start, into PatioCNC's folder; the old folder is never changed. An older `machines/index.json` gets the current version. `machines.json`, and a machine without a safe Z or a post reference, are left out and named | `src/legacy.rs` `import_config_on_first_start`; `gui/src/main.rs` | `legacy::tests::a_putiacnc_config_folder_is_imported_and_left_untouched` |

Not translated: the old binaries (`putiacnc`, `putia-gcode`, `putia-i18n`), the `PUTIACNC_*` and `PUTIA_*` environment
variables, the old desktop id and the old MIME type (PatioCNC lists it in its `.desktop` file without defining it).

A recovery copy is read as a file of its project is, by the same rules. One of another format is listed with the reason
and not deleted; *Do not show again* renames it to `*.refused`. Copies written now say `"patio-recovery-v2"`: earlier versions check only
that tag, and would restore a project format they do not know with parts missing. They leave such a copy alone.

## Project format at import

The loader's rules for the project shapes only PutiaCNC wrote. They run for a file that says it is from PutiaCNC, and for no other: a
PatioCNC file with one of these shapes is damaged or was changed by another program, and is refused (`persistence::compat::foreign`),
because passing one over could change what is cut. A PutiaCNC file that holds what PutiaCNC never had (curves, groups in groups, linked
or generated shapes) is refused too. Each rule that translates an old shape lives in `persistence::compat` (the `ops`
alias in its serde attribute), tagged with its id as `compat(L-xx)`, and runs once in the loader, `load_project_with_report`. The
rules that read the file's text (air cut, P05, tab anchors, groups) read it through one `compat::Probe`, which keeps only the parts they
need and lets each rule parse its own. Codes (P04, C01, M06) are the plan's [inventory codes](plans/persistence.md#inventory-codes).
Core tests are in `tests/arch_persistence.rs` and its submodules; app tests in `gui/src/app/tests/persistence.rs`.

| id | Rule | Old shape | Read as | Where | Test |
|---|---|---|---|---|---|
| L-PROJ-01 | Air cut (P04) | `job.air: true` | `air` on every operation, read from the file's text; the model has no project switch and saving writes no `job.air` (M21); one that is not a flag, or is given twice, refuses the file | `persistence::compat::air_cut_onto_operations` | `arch_persistence::old_air_cut`, `arch_persistence::damaged` (G1, fixture `tests/fixtures/old-project/air_cut_job.project.json`); `app::tests::persistence::g1e_*` |
| L-PROJ-02 | Job dialect (P05) | no `data.machine`, `job.post` or `job.numbered` (any value but `null`; a job whose old keys cannot be read, such as a key given twice, counts too: the rule fails closed) | a machine copy without a post: export is refused until a machine is chosen | `persistence::compat::machine_for_job_dialect` (`Probe::job_names_a_dialect`) | `arch_persistence::a_job_dialect_*`; `arch_persistence::compat::*`; `app::tests::persistence::g7_*` |
| L-PROJ-03 | Tab anchors by shape index | `tabPts[].l` without the id `s` (or with 0) | evenly spaced tabs, with a note naming the operation in the load report (`persistence::Note::OldTabs`) | `persistence::compat` (`even_tabs_for_lost_anchors`, `Probe::old_tab_ops`, `old_tab_note`; `machines` re-exports the last two) | `arch_persistence::old_positional_tabs_*` (G2); `arch_persistence::report::*`, `arch_persistence::damaged` |
| L-PROJ-04 | `ops` alias (kept: decision M17) | a shape's `"ops"` | `"op"`, written back as `"op"`; a shape with both is refused | `model::LoopData::ops` | `arch_persistence::gaps::g4_*` |
| L-PROJ-05 | Groups | a shape's `ug` (Ctrl+G), on the drawing or in a Part; a `ShapeGroup` without a text (an imported drawing) | a group, made by the code of Edit → Group (`commands::groups`) at the same place; in a Part, a group in that Part. The rest of a text goes with a letter of it. One whose shapes cannot be in one group (some of them on a live array, or an inlay on one) stays loose shapes, and so do all of them if anything would then be cut differently; the load report has one note for the file (`persistence::Note::LooseGroups`). An imported drawing is its shapes, locked when it was. `ug` is read from the file's text and is no field of the model; one that is not a whole number refuses the file, as does any part of the text a rule cannot read (`persistence::compat::Unreadable`) | `persistence::compat::groups` | `putia_groups::`, `arch_persistence::damaged`; `recovery::tests::a_putiacnc_recovery_snapshot_keeps_its_air_cut_and_groups` |
| L-PROJ-06 | An inlay plug's own piece of stock (MS2) | `ops[].p.piece` on a plug: the piece's place, size, material and zero, or `same: true` for one that replaced the main stock (with its size and zero) | a [sheet](architecture/document.md#sheets) named "Plug" (then "Plug 2" and so on) and `ops[].p.sheet`, read from the file's text; the model has no `piece` and saving writes none. The sheet goes where the piece was when that place is free, else to a new one, and the plug moves with it: what the plug cuts on its board does not change. Two pieces at one place become two sheets. A sheet has its own clamps when the piece had others than the first sheet (a piece beside the stock: those drawn under it). A shape the plug shared with another operation is copied for it, on the drawing or in its group, as both boards had it; what it cut by layer, and what another operation cut of its shapes that way, becomes links. In a turned group a point can move 1/1000 mm. A piece that cannot be read refuses the file. Notes name a plug whose piece cannot be a sheet, and which stays where it was drawn (`persistence::Note::LostBlanks`), one that sticks out of its sheet (`PlugsOffSheets`), and operations with shapes beside the first sheet, which are no longer cut now that there are two (`BesideSheets`) | `persistence::compat::blanks` | `plug_sheets::` (conversion half) |
| L-PROJ-07 | Places of tabs and starts | a manual tab as `u`, `v` in the box of its shape (in a Part `x`, `y` in mm), a chosen start as the part of the way round (a number) | the place on the outline nearest to it, as `n` and `at`: the point its edge leaves from and how far along that edge; a tab on a shape without an outline goes. Read once from the file's text, before anything changes its lists | `persistence::compat::places` | `arch_persistence::places::*` |
| — | Project format (P11, G21) | PatioCNC: `v` is 8 (`persistence::CURRENT_VERSION`). PutiaCNC: 1, 2 or none | every save writes 8. A PatioCNC file with another number, or none, is refused with the number it has, before the rest is read; so is a PutiaCNC file above 2, which it never wrote. `data.v` is dropped. A change of the format raises the one number, the samples and fixtures are saved again in it, and the gallery generators that write projects themselves (`website/gallery/*/project.mjs`) get it by hand | `persistence::load_project_with_report`, `save_project` | `arch_persistence::format::*` |

**Generated records** (`ShapeGroup.generated`) have a version of their own for each kind. One of another kind or version is dropped on
load and the shapes stay ordinary shapes (`model::generated::lenient`). For a fitted set (`fit_joints`) the record is the only copy of
the design as drawn.

Pinned as they are, to decide in later slices (each a `// characterization:` comment in its test):

- **Settings presets** (G9). One invalid operation preset makes the whole `settings.json` unreadable: it is kept aside and every
  setting falls back to its default.
- **A `null` operation type** (G13) gets the generic malformed-file message, not "Operation n has no type".
