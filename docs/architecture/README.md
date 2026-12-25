# How PatioCNC is put together

Three Rust crates in one workspace.

| Crate | Folder | What it is |
|---|---|---|
| `patio-verify` | `crates/patio-verify/src/` | Zero-dependency independent G-code verification, replay, motion cross-check, read-side text summary, and neutral program/move IR. Cannot depend on `patiocnc-core`, `toolpath`, `post`, or any external crate. |
| `patiocnc-core` | `src/` | Everything else that is not a window: the project model, geometry, toolpaths, post-processors, checks, undo history, selection rules, and localized facades re-exporting `patio-verify`. Binary `patio-gcode` (project JSON in, G-code out with the machine's post; `--check-post` lints a post), and `patio-i18n` for translators (`i18n_tools`). |
| `patiocnc-gui` | `gui/src/` | The egui/eframe window. Binary `patiocnc`. |

The rule that keeps this manageable: **anything that decides something lives in the core crate, with a test.**
The GUI draws, reads the mouse and keyboard, and calls core functions. If you find yourself writing an `if` that
changes the project inside a drawing function, it probably belongs in core.


Follow a change through [document and geometry](document.md), [planning and independent verification](cam.md) (what generation reports and how it stops: [diagnostics and cancellation](diagnostics.md)), then the [core and GUI module map](modules.md).

## How a change reaches the machine

1. A core command (`patiocnc_core::commands`) builds a typed batch and applies it through the `Document`, which validates it, records its inverse in the journal, bumps the edit version and returns drawing/rest `Changed` flags; `App::command` runs the GUI's reactions.
2. `App::after_edit` marks the toolpath stale when those flags report a change. `generate.rs` cancels any running worker (`Cancel`), shares the toolpath state's `Cache` (disabled with `PATIOCNC_NO_CACHE=1`), and starts `sheets::generate_cached` on a shared document snapshot so only edited operations are prepared again.
3. When the result arrives, `checks::run_sheet` is started for each sheet in another thread on the same data.
4. The G-code panel, the 3D preview and Export all use that `Output`. Saving or exporting never uses an old one.
