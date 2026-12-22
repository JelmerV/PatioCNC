# Rust Engineering Standards

Concise, enforceable standards for `patiocnc-core` and `patiocnc-gui`. For system architecture see [architecture](../architecture/README.md); for test workflows and benchmarks see [`testing-and-performance.md`](testing-and-performance.md).

## 1. Formatting and toolchain

- **Formatter.** The workspace uses standard `rustfmt` with Rust 2021 settings. The required CI check runs `cargo fmt --all -- --check`.
- **MSRV and CI toolchain:** `rust-version` is `1.89` for the core (`Cargo.toml`) and the verifier crate (`crates/patio-verify/Cargo.toml`) and `1.95` for the desktop app (`gui/Cargo.toml`, the minimum of egui/eframe 0.38). CI, release and screenshot jobs run `stable` on every platform. Update `rust-version` only intentionally and verify CI/packaging together.
- **Locked builds:** Always run CI-equivalent checks with `--locked` so `Cargo.lock` stays authoritative.

## 2. Module boundaries and visibility

- **Core decides; GUI displays and edits.** Any rule that affects G-code, geometry, tool numbers, post behaviour, selection semantics, or validation belongs in `patiocnc-core` with unit/integration tests.
- **Narrow visibility by default:** Prefer private items, `pub(super)`, and `pub(crate)`. Expose `pub` items only when consumed across crate boundaries (`patiocnc-gui`, CLI binaries, integration tests) or part of an intentional core API.
- **Document is the sole writer:** Never expose `&mut ProjectData`, `&mut ProjectFile`, or an unrestricted mutation closure from `src/document/` (enforced by `tests/document_lint.rs`).
- **Independent verification boundary:** `verify`, `replay`, `crosscheck`, and `moves` (in `crates/patio-verify`, with facades in core) must never import or call `toolpath` or `post` (enforced by `tests/independence.rs`); `patio-verify` has no dependencies at all (`tests/dependency_boundary.rs`). Do not share number parsers, coordinate helpers, or post logic across this boundary.
- **Single authorities:** Keep one settings catalogue (`src/opkind.rs`), one action catalogue (`gui/src/app/actions.rs`), one expansion stage (`src/expand.rs`), and one thread launcher (`gui/src/jobs.rs`). Architectural lints (`tests/opkind_cards.rs`, `gui/src/lints/app.rs`, `gui/src/lints/disabled.rs`) enforce these invariants.
- **Shrinking `&mut App` surface:** Pass narrow borrowed/mutable slices of `App` (`Document`, `CanvasState`, `UiState`, etc.) to child modules rather than adding new `&mut App` functions to `gui/src/lints/app.rs::mut_app_functions_allowlist`.
- **File and function size:** Aim for files under 25 KB so an agent can read and edit one whole. CI (`.github/ci/check-sizes.py`) refuses new `.rs`, `.md` or `.py` files over 40 KB and lets the files in `.github/ci/large-files.txt` grow at most 10 %. Split by clear responsibility, not by scattering tiny wrappers; the [structure plan](../plans/structure.md) lists the proposed splits.
- **Tests beside the module:** when a module's tests grow large, move the `#[cfg(test)] mod tests { … }` block to `<module>/tests.rs`, leaving `#[cfg(test)]` and `mod tests;` in the file. The source lints skip such a file only when its parent declares it under exactly `#[cfg(test)]` (`gui/src/lints/mod.rs::is_test_file`, `tests/persist_lint.rs`); a production file named `tests.rs` is linted like any other, and `lints::tests::every_test_named_file_is_compiled_only_for_tests` fails on one. A file in `<module>/tests/` counts only when `<module>/tests.rs` declares it: a `mod x;` inside an inline `#[cfg(test)] mod tests { … }` block compiles but fails both that lint and `no_expect_outside_tests`, so move the block out first. Before moving tests out of a folder another source scanner reads (`src/toolpath/`, `src/post/`, the readers in `tests/independence.rs`), give that scanner the same rule.

## 3. Error handling, safety, and lints

- **No production panics:** Workspace crate roots enforce `#![deny(clippy::unwrap_used, clippy::expect_used)]`, while `clippy.toml` permits `.unwrap()`/`.expect()` in tests.
  - Do not add new `#[allow(clippy::unwrap_used)]` or `#[allow(clippy::expect_used)]` exemptions.
  - The legacy module-level `#[allow(clippy::unwrap_used)]` on `src/toolpath` is slated for incremental removal (8 production `.unwrap()` calls remain at baseline `0cf87c4`).
  - Use `Result`/`Option` combinators, explicit error types, or safe fallbacks (`unwrap_or*`).
- **Local, documented Clippy allows only:** Never add blanket crate-wide lint suppressions. Keep existing `#[allow(clippy::too_many_arguments)]` local and commented where justified, and prefer small parameter structs over adding new `too_many_arguments` allows.
- **Geometry loops:** Existing index-based geometry loops over flat coordinate slices (`chunks_exact(2)`, parallel arrays) may stay when clearer and measurably safe; do not rewrite them solely to satisfy pedantic lints.
- **`unsafe`:** Keep `unsafe` strictly confined to required FFI/graphics boundaries (currently 3 OpenGL `glow` blocks in `gui/src/about.rs` and `gui/src/view3d.rs`). Every `unsafe` block must document its safety invariant. Never introduce `unsafe` for optimization without measured need and review.

## 4. Ownership, naming, and domain semantics

- **Express units and frames in names:** Make millimetres (`_mm`), inches (`_in`), radians/degrees (`_rad`/`_deg`), screen pixels (`_px`), and coordinate frames (stock vs part-local vs work-zero) explicit in field/parameter names or types.
- **Intentional borrowing:** Avoid cloning `ProjectData`, `Output`, relief height maps, or large geometry buffers solely to satisfy the borrow checker. Reuse `Arc` snapshots and borrowed slices.
- **Fail closed:** Reject invalid geometry, unsupported settings, unknown operation kinds, and broken posts explicitly rather than substituting silent default cuts.
- **Centralized import:** Follow the [compatibility policy](../legacy.md). Browser parity is not required. When touching code with stale comments that imply browser-app parity is a requirement, update the comment to state the actual numerical/machining invariant without changing numerical behavior.

## 5. Dependencies

- **Justify every dependency:** Do not add new crates when `std` or existing workspace dependencies suffice. Check license compatibility (`GPL-3.0-or-later`), maintenance health, transitive footprint, and platform support (Linux, Windows, macOS).
- **Sandbox-sensitive pins:** `rhai = "=1.27.0"` is pinned intentionally so AST validation and post-processor sandbox invariants are audited before any upgrade. Never bump it casually.
- **No speculative abstractions:** Extract traits, registries, or crates only for concrete, tested consumers and proven dependency boundaries.
