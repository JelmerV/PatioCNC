# Compatibility at import

Apply supported migrations once, centrally at import. Translate names in [src/legacy.rs](../src/legacy.rs), validate with current loaders and write only current formats. Keep compatibility out of editing, planning and export. Document each supported decision here with a regression test. The persistence plan covers remaining scattered field aliases.

Pre-0.8 projects require machine reselection. Do not silently interpret machines.json or guess a post. Preserve the project-wide air-cut conversion so a dry run cannot become a cut.

## PutiaCNC names (rebrand decision D2 and D5)

Supported PutiaCNC names map to PatioCNC in [src/legacy.rs](../src/legacy.rs). Name translation does not bypass format validation. The project loader in [src/lib.rs](../src/lib.rs) rejects missing or unknown operation types and zero or duplicate operation IDs. It normalizes IDs before repairing references. If obsolete positional tab anchors leave an empty manual list, it uses evenly spaced tabs and advises checking placement. Preserve this across save and reload (tests/arch_persistence.rs).

| id | Family | Old name | Read as | Where | Test |
|---|---|---|---|---|---|
| L-PUTIA-01 | Project | `"app": "putia-cnc"`; `.putia`, `.putiacnc` | `"patio-cnc"`; Save asks for a new `.patio` name and never overwrites the old file | `src/lib.rs` `load_project`; `gui/src/app/files.rs` | `tests/legacy_names.rs`; `files::saved_project_tests::a_putiacnc_project_opens_and_save_does_not_overwrite_it` |
| L-PUTIA-02 | Recovery snapshot | `"putia-recovery-v1"`, `*.putia-recovery` | `"patio-recovery-v1"` | `gui/src/recovery.rs` | `recovery::tests::a_putiacnc_recovery_snapshot_is_offered` |
| L-PUTIA-03 | Tool library export | `"putia-cnc-tools"` | `"patio-cnc-tools"` | `src/toollib.rs` `ToolLibs::import` | `tests/legacy_names.rs` |
| L-PUTIA-04 | Tool library store | `"putia-cnc-toollibs"` | `"patio-cnc-toollibs"` (written back new) | `src/toollib.rs` `ToolLibs::parse_json` | `tests/legacy_names.rs` |
| L-PUTIA-05 | Machine file | `*.putiamachine` | the same zip as a `.patiomachine` (offered by Import machine) | `gui/src/machmgr.rs` | the zip reader is extension-blind (`machines::store` tests) |
| L-PUTIA-06 | Setup backup | `"app": "putiacnc-setup"`, `*.putiabackup` | `"patiocnc-setup"` | `src/backup.rs` `Manifest::parse`; `gui/src/backup.rs` | `tests/legacy_names.rs` |
| L-PUTIA-07 | Config folder | `~/.config/putiacnc`, `%APPDATA%\PutiaCNC`, `~/Library/Application Support/PutiaCNC` | imported once, on the first start, into PatioCNC's folder; the old folder is never changed | `src/legacy.rs` `import_config_on_first_start`; `gui/src/main.rs` | `legacy::tests::a_putiacnc_config_folder_is_imported_and_left_untouched` |

Not translated: the old binaries (`putiacnc`, `putia-gcode`, `putia-i18n`), the `PUTIACNC_*` and `PUTIA_*` environment
variables, the old desktop id and the old MIME type (PatioCNC lists it in its `.desktop` file without defining it).
