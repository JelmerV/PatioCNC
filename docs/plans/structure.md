# Code structure for smaller files and faster agent loops

In progress: the baseline, part of S1 and the first four splits of S2 are done; the rest is proposed. Goal: files an agent can read and edit whole, folders that show which domain
owns a file, and an edit → check → test loop that rebuilds less. **No behaviour change in any step**: moves and splits only,
goldens byte-identical, the same tests passing in the same numbers.

Rules for every step:

- One file (S1, S2) or one folder (S3) per PR; or, when the maintainer asks for it, several files in one PR with a commit per file. Move code with `git mv` where a file keeps its role, so `git log --follow` works.
  A move commit has no logic edit; follow-up fixes go in their own commit.
- Keep public paths: a moved module is re-exported where it used to be (`pub use`), and the re-exports go in a separate,
  later sweep. New items get the narrowest visibility (`pub(super)`, `pub(crate)`).
- Update in the same PR: the [module map](../architecture/modules.md), the folder `AGENTS.md`, path-based test lists
  (`gui/src/lints/app.rs`, `gui/src/lints/disabled.rs`, `tests/persist_lint.rs`, `tests/independence.rs`) and
  `python3 .github/ci/check-sizes.py --update`. That command also lowers the recorded size of every other file that shrank: keep only
  the lines of the files you moved while other work is open on the rest.
- Verification: the full gate for `src/` changes to shared contracts, CAM or persistence ([verification matrix](../engineering/testing-and-performance.md#verification-matrix)); focused checks plus CI otherwise.
- Work contract per PR, with `Owns` listing every moved file. Never move a file that an open PR edits.

## Baseline (done in #110)

- `.ignore` keeps golden G-code, locales, libraries and other bulk data out of ripgrep-based search (86 MB → 15 MB searched).
- `docs/features.md` is an index over nine pages in `docs/features/`.
- `src/post/tests.rs` (90 KB) is ten topic files in `src/post/tests/`; the four GUI source lints are in `gui/src/lints/`.
- Inline test modules moved to `<module>/tests.rs` for `shapes/ops`, `text`, `document`, `backup`, `joints`, `sample`, `checks`,
  `parts`, `objects`, `relief` (core) and `gui/src/text.rs`. The lints skip a `tests.rs` file or `tests/` folder only when
  the parent declares it under `#[cfg(test)]` (`gui/src/lints/mod.rs::is_test_file`, `tests/persist_lint.rs`, with negative
  controls in `gui/src/lints/tests.rs`); a production file with such a name is linted and flagged.
- `check-sizes.py` in CI: no new `.rs`/`.md`/`.py` file over 40 KB; the 36 files over it at #110, listed in `.github/ci/large-files.txt`,
  may not grow more than 10 %. Target size is 25 KB.

## S1 — Finish moving tests out of large files (S, any time)

Files where tests are a large share (measured at #110). Moving them is test-only and drops most of these under 40 KB. Moved since: `src/toolpath/cache.rs` (to `cache/tests.rs`, with Ext 7c; no source scanner reads `src/toolpath/cache/`).

| File | Size | Tests | Note |
|---|---:|---:|---|
| `gui/src/app/mod.rs` | 42 KB | 71 % | several test modules; next to `app/shared_geometry_tests.rs` |
| `src/toolpath/mod.rs` | 51 KB | 54 % | holds the source scanners themselves |
| `src/toolpath/strategy/vcarve/arc_guard.rs` | 43 KB | 42 % | needs the scanners below |
| `gui/src/widgets.rs` | 84 KB | 37 % | then S2 |
| `src/shapes/ops.rs` | 42 KB | 34 % | the remaining test modules |
| `gui/src/view3d.rs` | 128 KB | 28 % | then S2 |
| `gui/src/csd.rs` | 70 KB | 27 % | five test modules |

Prerequisites for every move: the parent keeps `#[cfg(test)]` on `mod tests;` (checked by
`lints::tests::every_test_named_file_is_compiled_only_for_tests`), and every source scanner that reads the folder knows the
rule. `gui/src/lints/` and `tests/persist_lint.rs` do; before moving tests under `src/toolpath/` or `src/post/`,
give the same rule to the `toolpath::tests` scanners (`strategies_read_only_their_resolved_inputs`, `no_prepare_reads_the_planning_inputs`, the
dressup and strategy walks). `tests/independence.rs` reads a reader's module folder with its file (`src/verify.rs` with
`src/verify/`), tests included, so the readers' tests stay under the independence rule. Gate: per-file test counts equal before
and after; lints green. In the moved file, `include_str!`/`include_bytes!` paths are relative to it and gain one `../`, and
`cargo fmt` rewraps lines after the dedent: commit that rewrap separately.

Done since: `src/verify.rs` (tests in `src/verify/tests.rs`); `src/machines/store.rs` (`store/tests.rs`; 26 KB of production code stays).

## S2 — Split oversized production modules (M each, one file per PR)

Proposed boundaries, from each module's doc comment and top-level items; confirm against the code before splitting. Sizes are
without tests.

| File | Size | Proposed split | When |
|---|---:|---|---|
| `gui/src/view3d.rs` | 92 KB | `view3d/`: camera and input, stock height-field mesh, toolpath and rapid lines, shader and uniforms, replay slicing, markers | any time |
| `src/toolpath/strategy/vcarve/route.rs` | 81 KB | by route stage (graph traversal, linking, ordering, arc-guard hand-off) | with the R4 lane only ([CAM plan](cam.md)) |
| `gui/src/objlist.rs` | 65 KB | tree and rows, search, drag and drop, context menus | any time |
| `src/model.rs` | 64 KB | `model/`: file and project, shapes and groups, operations (`OpParams`), tools and machine, stock and clamps; `pub use` keeps `crate::model::X` | right after [R2.1b-core](model.md#r21b-core-first), which edits its id fields |
| `gui/src/panels/project/cards/mod.rs` | 61 KB | one file per card family, sharing the `opkind` row renderer | with or before [editing phase 7d](model.md#r23-settings-and-resolved-operations) (form reuse) |
| `gui/src/machmgr.rs` | 47 KB | list and search, editor form, import/export | any time |
| `gui/src/text.rs` | 56 KB | font list and menu, layout options, along-path, preview | any time |
| `gui/src/widgets.rs`, `gui/src/csd.rs` | 52, 50 KB | widgets by family (number fields, buttons and toggles, cards, lists); header layout, window controls, resize edges | any time |
| `src/changes.rs`, `src/parts.rs` | 48, 45 KB | diff matching, labels, summary; transforms, edit session, instances, picking, features | `parts` after R2.1b-core |
| Test files `tests/vcarve_optimization.rs`, `tests/golden.rs`, `tests/r5_properties.rs` | 181, 75, 66 KB | folder modules by topic (`tests/vcarve_optimization/…`), registered as one `mod` in `tests/main.rs` | teach `test_registration.rs` folder modules first |

Done, each file now under 20 KB, with the old paths re-exported:

| File | Split into |
|---|---|
| `src/relief.rs` | `relief/`: `b64`, `mesh`, `picture`, `field`, `finish` (finishing lines, leftover and detail pass), `rough` |
| `src/text.rs` | `text/`: `outline`, `along`, `affine`, `relay` |
| `src/post/engine.rs` | `engine/`: `fit` (arcs), `events`, `handlers`, `words`; the shared state and the render stay in `engine.rs` |
| `gui/src/toolmgr.rs` | `toolmgr/`: `config`, `library`, `list`, `form`; the window stays in `toolmgr.rs` |

A child module sees its ancestors' private items: leaving the structs that the parts share in the parent file keeps their fields private.

## S3 — Group flat folders by domain (M, one folder per PR)

`src/` has 67 top-level files, `gui/src/` 82. Proposed folders (re-export at the old path during the transition):

- `src/geometry/`: `clip`, `arcs`, `trim`, `cleanup`, `nest`, `rest`, and the R2.2 geometry vocabulary.
- `src/import/`: `svg`, `dxf`, `bitmap`, `text`, `linetext`, `backdrop`, `drawing_export`.
- `src/cam/`: `toolpath`, `program`, `post`, `toolnum`, `moves`, `motion`, `sim`, `relief`, `photo`, `flute`, `feeds`, `pieces`,
  `split`, `checks`, `stale`, `gcodelink`, `path_cues`, `reliefshapes`.
- `src/readback/`: `verify`, `replay`, `crosscheck`, `summary`: the future `patio-verify` crate ([editing phase 9](editing.md#phase-9--compile-time-dependency-boundaries-l)).
- `src/machine/`: `machines`, `grblsettings`, `toollib`, `setup`, `sample`, `setupsheet`, `backup`, `persist`, `legacy`, `sha256`.
- Project model and editing (`model`, `ids`, `document`, `history`, `fingerprint`, `changes`, `selection`, `expand`, `arrays`,
  `parts`, `deps`): group with [editing phase 1](editing.md#phase-1--typed-edit-engine-and-journal-l), which creates `src/document/`.
- `gui/src/dialogs/` (the dialogs and the tools' own fields), `gui/src/managers/` (tool and machine managers, post and rack tabs), `gui/src/viewport/`
  (3D view, view cube, zoom card, cut cues, snapping and typed input), `gui/src/shell/` (header, icons, widgets, messages,
  preferences, updates, recovery), `gui/src/testing/` (audit, fuzz, perf, walkthrough, tips, gallery) next to `lints/`.

Each folder move changes `mod`/`use` lines and path lists only. `tests/independence.rs` checks the crate root's re-exports and
must be updated with them. S3 conflicts with almost every open PR: schedule each move in a window with no other open work
on those files.

## S4 — Crates for build speed (L, evidence first)

[Editing phase 9](editing.md#phase-9--compile-time-dependency-boundaries-l) already owns extracting the independent reader
(`patio-verify`) and evaluating a geometry crate. This step adds measurement and the order after it:

1. Measure the loop agents run most: `cargo test --lib <module>` and `cargo check` after a one-line edit in `clip`,
   `post/engine.rs`, a toolpath strategy and `model.rs` (`cargo build --timings`), on a recorded host. Keep the numbers in
   [benchmarks](../reference/benchmarks/README.md). **Done** (2026-12-23, [build and test loop](../reference/benchmarks/build-loop.md),
   repeatable with `scripts/measure-build.py`): a check costs 4 to 5 s and one test 7 to 10 s after an edit anywhere in the
   core that moves no line. An edit that moves lines cost 51 to 84 s for one test, because of link-time optimisation between
   the units of the crate and not because of the crate's size; `lto = "off"` in the dev profile brought that to 17 to 37 s.
   Linking is half a second.
2. Candidates by dependency direction (`scripts/modgraph.py`): geometry (after R2.2), the reader (phase 9), the post engine
   and IR (after R4.1), the model last (everything depends on it). `patiocnc-core` stays as a facade re-exporting them.
   After step 1 only one has evidence: the clipping module (`src/clip.rs`, the only user of `i_overlay`, which is most of
   the heavy tests' time and about a fifth of the core's build). Its expected gain is under the bar of step 3 for edits
   ([numbers](../reference/benchmarks/build-loop.md#crates-s4-measured-not-proposed-for-now)), so no crate is proposed now.
3. Adopt a crate only when it shortens the measured loop clearly (proposed: at least 25 % for the edits it covers) and adds no
   cycle; regenerate `packaging/cargo-sources.json` for Flatpak. Measure a prototype with the script of step 1 first.

## Order

S1 any time, file by file. S2 per the "When" column. S3 after S1/S2 for the files it moves, in quiet windows. S4 after S3,
together with editing phase 9.
