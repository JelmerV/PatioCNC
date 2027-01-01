# Maintainability sprint

A contributor should be able to find the owner of a behaviour, read its contract and run a test that demonstrates it without tracing through the whole application. Start with the path from generation to the file and preview. Preserve valid G-code, project formats and editing behaviour.

## How to use this plan

Read the row for the change, then its contract and the linked source. Each PR should make one common maintenance task easier. In the PR, give a before/after example of where a person or coding agent would look, what they would edit and which test would catch a mistake. Keep that information current in the owning module's short `//!` comment and, when an entry point moves, the [module map](../architecture/modules.md). Use names from the domain and explain units, indices, failure behaviour and ownership where ambiguity could cause mistakes.

The planning PR fixes failed stdout writes and strengthens [cached output comparisons](../../tests/cache.rs). Keep those checks throughout. No new framework, edition migration, blanket renaming, general geometry rewrite or new project format. [Document](../../src/document/mod.rs) stays the only writer. Keep the [final-text readers independent](../architecture/cam.md). A changed move can affect a real cut, a stale line reference can highlight the wrong move and a merged gesture can undo more work than intended. These are observable contracts.

## Order and ownership

| Step | Maintenance task | Start after | Merge order |
|---|---|---|---|
| M1 | Trace an invalid machining input to a controlled refusal | Planning PR | First CAM change |
| M2 | Insert a comment without breaking preview links | M1 | Second CAM change |
| M3 | Follow a generation error to its caller | M2 | Third CAM change |
| M4 | Change projection or mesh caching in isolation | Workspace and sheets owners clear preview overlap | Independent of M1, serialize with M2 |
| M5 | Find a numeric widget or machine import handler | GUI owners clear overlap | After M4 or independently on disjoint files |
| M6 | Change curve validation once for both edit paths | Curve owners clear overlap | Independent, conditional |

At planning time #353 and #324 touch preview, #324 touches CLI output, #356 and #360 cover curve work and #361 changes post behaviour. Recheck open PRs and merged code before claiming files. Coordinate any shared tests, module map and roadmap through one owner at a time. Leave the roadmap priority order intact. If a target has already been simplified, drop that extraction.

Use the [work contract](../engineering/development.md#work-contract) below each step. Replace BASE with the fetched target SHA, narrow Owns to actual paths, add any overlap resolution and append Evidence with the candidate SHA, commands, results and omissions. Default target is main. For an authorized sprint substitute its integration branch and require dependencies there. Follow the [verification matrix and review depth](../engineering/testing-and-performance.md#verification-matrix). Each increment must stand alone and revert cleanly. Revert dependents first. Keep regression tests when reverting a refactor.

## M1 — CAM failures

Start at [resolve_job](../../src/toolpath/pipeline.rs) and [sanity](../../src/toolpath/sanity.rs). Follow numeric limits, degenerate geometry, cancellation, post failures and cache publication through to the CLI and GUI. Classify production panic sites, including indexing, using actual preconditions. For example, [rollback](../../src/toolpath/strategy/vcarve/stock/traversed.rs) pops a length-checked log but also assumes node keys track nodes. Test nested rollback and reuse. Prefer a local proof or a narrowly documented exception over a silent fallback.

Remove the toolpath-wide exemption in [lib.rs](../../src/lib.rs) and update the [source lint](../../gui/src/lints/app.rs) with it. Keep test exemptions. Preserve the distinction between advisory notes, refused programs and cancelled work. Put any newly discovered behaviour correction in a separate tested fix before refactoring that path. Never silently substitute a cut. Capture a [benchmark baseline](../engineering/testing-and-performance.md#3-reproducible-benchmarks) for changed hot paths and compare on the same host.

```text
Target: main
Base: BASE
Scope: Explain or eliminate production panic paths and enforce the resulting lint boundary.
Owns: src/lib.rs, src/toolpath/, gui/src/lints/app.rs, tests/hostile.rs, tests/cancellation.rs
Depends on: planning PR
Plan: docs/plans/maintainability.md#m1--cam-failures
Acceptance: No blanket allowance. Exercise hostile inputs, rollback, cancellation and successful retry, golden and replay tests. No golden drift.
Verify: shared contract
```

## M2 — Output and source maps

Trace [Output](../../src/toolpath/mod.rs) through [summary numbering](../../src/summary.rs), [split comments](../../src/split.rs), pieces, readback and [line selection](../../src/gcodelink.rs). Inventory struct literals and direct mutations including test fixtures. Keep separate storage initially. Expose read-only slices, construct the pair together, and give annotation and renumbering a single owner. A malformed map must be caught at construction. Preserve intentional unmapped lines and shift one-based diagnostic references and quoted line numbers together.

Test insertion at the beginning, middle and end, including numbered programs, split files and plugs. Compare streamed and in-memory LF and CRLF bytes. Verify that selecting a line still finds the same event, including several lines from one event. Measure large-program runtime and peak memory. Reconsider storage only with evidence. Roll back the API and consumers together if linking, throughput or memory regresses.

```text
Target: main
Base: BASE
Scope: Protect text and source alignment while preserving the verifier interface and file bytes.
Owns: src/toolpath/, src/summary.rs, src/split.rs, src/pieces.rs, src/gcodelink.rs and enumerated output consumers in src/, gui/src/, examples/ and tests/
Depends on: M1
Plan: docs/plans/maintainability.md#m2--output-and-source-maps
Acceptance: No public mutation of either collection. Run gcodelink, cache, cache_inputs, cache_kinds, cancellation, golden, verify_programs and CLI tests. No golden drift.
Verify: shared contract
```

## M3 — Diagnostics and public boundaries

Trace [GenError](../../src/toolpath/oppath.rs) from post load, rendering and verification through [sheets](../../src/sheets/jobs.rs) and split generation to inspection, GUI and CLI. Locate callers that lose actionable codes or locations. Preserve structured data until those callers finish using it. Keep existing text-only entry points where they serve consumers. Classify touched exports by GUI, binary, example, test or external use. Narrow visibility only with evidence. No global API rewrite.

```text
Target: main
Base: BASE
Scope: Preserve needed failure context and restrict proven internal helpers in the same path.
Owns: src/toolpath/mod.rs, src/pieces.rs, src/split.rs, src/inspect.rs and named callers and tests identified before claim
Depends on: M2
Plan: docs/plans/maintainability.md#m3--diagnostics-and-public-boundaries
Acceptance: Assert codes and locations on a broken post, distinguish cancellation, preserve CLI text, JSON and exit status. Check all targets and verifier independence. No golden drift.
Verify: shared contract
```

## M4 — 3D preview

Start with [view3d](../../gui/src/view3d.rs). Extract camera projection and zoom using explicit viewport, stock and camera inputs. Separate mesh construction and its cache key from interaction and GL resource lifetime. Keep one public preview entry point and move focused tests with the functions. Avoid passing App into the extracted calculations. Leave worker cancellation and synchronization together unless their ownership can be made clearer and covered by stale-result tests.

```text
Target: main
Base: BASE
Scope: Isolate camera mathematics and mesh building without changing controls or rendering.
Owns: gui/src/view3d.rs, gui/src/view3d/ and its module map entry
Depends on: preview ownership clear, no simultaneous M2 consumer migration
Plan: docs/plans/maintainability.md#m4--3d-preview
Acceptance: Test zoom focus, mesh key inputs, pen replay equivalence and project replacement. Compare playback, line selection and memory on a large replay. Revert any extraction that rebuilds meshes per frame.
Verify: leaf
```

## M5 — Widgets and machine editing

Choose one family per change. In [widgets](../../gui/src/widgets.rs), follow numeric input through units, focus, commit and Esc. Keep the existing import path and group the implementation and tests around that lifecycle. In [machmgr](../../gui/src/machmgr.rs), separate import/export completion and post questions from form drawing. Keep validation in core and file work off the UI thread. Follow the [tool manager](../../gui/src/toolmgr.rs) example. Leave a family alone if a change would only move lines.

```text
Target: main
Base: BASE
Scope: Give one interaction a discoverable owner and focused tests, preserving labels and keyboard behaviour.
Owns: gui/src/widgets.rs and widgets/ or gui/src/machmgr.rs and machmgr/, plus the corresponding module map entry
Depends on: GUI ownership clear
Plan: docs/plans/maintainability.md#m5--widgets-and-machine-editing
Acceptance: Test unit changes and Esc or machine switch, failed import and project post retention. Run GUI walkthrough and source lints. Revert on focus loss or stale machine selection.
Verify: leaf for presentation, shared contract if persistence changes
```

## M6 — Document preparation

Compare [apply_selecting and apply_continuous](../../src/document/mod.rs) after curve work settles. Extract only duplicated stale-curve cleanup, point validation and loss detection if both paths still implement the same rule. Keep gesture boundaries, selection, version bumps, linked refresh and refusal handling explicit. An empty continuous frame must leave a drag open. Skip this step if sharing would require mode flags, new project clones or a second writer.

```text
Target: main
Base: BASE
Scope: Share identical curve preparation only, preserving journal and gesture semantics.
Owns: src/document/mod.rs, src/document/curves.rs and focused document tests
Depends on: curve ownership clear
Plan: docs/plans/maintainability.md#m6--document-preparation
Acceptance: Test empty frames, refused linked refresh, cancelled drag, undo and redo with selection. Run history_props and document_lint. Revert on extra undo steps, lost selection or changed dirty state.
Verify: shared contract
```

## Closeout

Ask a reviewer to locate the code and test for inserting a line, changing a camera calculation or validating an edit using only the module map and local comments. Fix misleading entry points in the owning PR. Record remaining risks in the PR and keep no second status list.

Two decisions are outside this sprint. Agree on downstream API commitments before removing a public entry point with unknown consumers. For dependency advisory checks, first establish who triages findings and which advisories block a merge. Trial a scheduled report separately before adding a required CI job.
