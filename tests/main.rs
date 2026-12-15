//! The integration tests as one test binary: linking one executable instead of one per file is most of the time
//! `cargo test` spends on them. Each file in `tests/` is a module here; run one with `cargo test --test integration <file>::`.
//! `tests/i18n.rs` is its own test binary (see `Cargo.toml`): it changes the language of the whole process.
//!
//! `Cargo.toml` sets `autotests = false`, so a new file in `tests/` runs only once it is listed below (sorted).
//! `test_registration::every_integration_test_file_is_registered` fails, naming the file, when one is missing.

mod common;

mod accuracy;
mod adaptive;
mod air;
mod arch_history;
mod arch_ids;
mod arch_persistence;
mod arch_settings;
mod arch_settings_keys;
mod arch_settings_literals;
mod arcs;
mod axis_speed;
mod bore;
mod cache;
mod checks_samples;
mod checks_sweep;
mod cli;
mod coincident;
mod corner_relief;
mod corner_slow;
mod custom_feeds;
mod docs_links;
mod document_lint;
mod draw;
mod feeds;
mod finish_pass;
mod flute;
mod golden;
mod hardware_m0;
mod helix;
mod history_fields;
mod history_memory;
mod history_props;
mod hostile;
mod ids;
mod independence;
mod joints;
mod layers;
mod lead;
mod legacy_names;
mod lift;
mod limits;
mod mirror_copy;
mod motion;
mod open_lines;
mod operation_names;
mod opkind_cards;
mod ordering;
mod parts;
mod pause;
mod persist_lint;
mod photo_vcarve;
mod pocket_ramp;
mod post_exports;
mod r5_properties;
mod random_projects;
mod relief;
mod relief_rapids;
mod replay;
mod ring_link;
mod save_tools;
mod shared_geometry;
mod spindle;
mod split;
mod start_points;
mod step_down;
mod tabs;
mod test_registration;
mod timing;
mod tool_ports;
mod tool_ports_layout;
mod tool_rack;
mod tools;
mod trochoidal;
mod tx35;
mod vcarve_flat;
mod vcarve_limits;
mod vcarve_optimization;
mod verify_programs;
mod wcs;
