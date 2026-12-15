# Editing and extension points

Follow the [model plan](model.md) for prerequisites, contract decisions, assignments and [how to read the codes](model.md#owners-and-order). Phases 1–2 build typed edits and history (R3.1), 3–6 the extension registries (R3.3), 9 the independent verifier crate and 10 the extension proof (R3.4). Phases 7 and 8 are in the model plan as [R2.3](model.md#r23-settings-and-resolved-operations) and [R2.4](model.md#r24-persistence). Use the existing Setting vocabulary and resolved views from R2.3. Keep one history engine. Capture representative tool and card screenshots before UI work. Repeat history measurements over multiple processes including p95. Proposed budgets require measurements and approval.

Read the phase you are implementing, then only the design section it links: [history](#history-design-phases-12), [migration pilot](#migration-sequence-and-pilot), [registries](#extension-registries-phases-36), the [application API](#r32--shared-application-api-new-integration-contract) or the [acceptance matrix](#verification-and-acceptance-matrix).

## Phases

### Phase 1 — Typed edit engine and journal (L)

**1a — edit vocabulary and transactional apply**

- Add `src/edit.rs` (or `src/document/edit.rs`), typed changes, preconditions, inverse construction, validation and rollback. Reuse final stable IDs and `Changed`/selection types. Cover all persisted fields and Parts, arrays, manual tabs and reference repairs.
- Add headless unit tests for every change, duplicate/invalid IDs, invalid positions/references, rollback of partially staged changes, no-op detection and deterministic ordering.

The headless engine in `src/document/edit.rs` applies batches to detached `ProjectData`. It stages touched fields and validates references in the final state. Include reference repairs as changes in the batch so the inverse can restore them. The file envelope remains part of persistence. View fields and allocation counters have exact transaction inverses. The phase 2a adapter will apply the existing history policy to those fields and will replace the production snapshot path.

**1b — inverse history and scope safety**

- Add journal entries, inverse generation, memory accounting, footprints, scope conflict detection, safe eviction and redo rules under `src/history/` or equivalent.
- Add seeded property tests for undo-all/redo-all and random scoped undo/redo interleaved with edits, including mixed compound commands. Compare normalized persisted project and relevant selection; explicitly exclude monotonic counters/view fields from equality where required and assert them separately.
- Add tests for conflict/refusal behavior and history budget limits; record any UX decision necessary for conflicted scoped undo.

`history::journal` records inverse batches over detached projects. The drawing scope retains M1's refusal when a compound step would cross a project step. For undo and redo, an overlap with a skipped entry also refuses the step and identifies the intervening label. The history UI should direct users to the all-scope command in phase 2a. A refusal leaves the project, selection and both stacks intact. The journal validates the entire replay, including references in its final state.

The footprint uses stable IDs, whole-field keys for unkeyed changes, and order keys for positional edits. It covers both sides of a change so removing a reference does not hide a dependency. Fields whose final value equals their starting value contribute neither inverse writes nor footprint keys. A new edit clears same-scope redo and redo that depends on a discarded step. Disjoint opposite-scope redo survives. Selection metadata is retained only when selection changes. If replay prunes a later selection, the return step restores its live shape, instance and Part-shape IDs. Replay leaves allocation counters at their high-water marks and repairs the current operation view only when an operation disappears.

**1c — gesture and sync semantics**

`document::journaled::JournaledProject` owns the headless journal and its open gesture. It validates each frame atomically and commits one inverse for the net content change. A cancelled gesture restores pre-gesture content and selection while preserving allocation high-water marks. A gesture that returns to the original content leaves both history stacks intact. Starting a new gesture, making a discrete edit, or replaying history commits any open gesture. Replacing the project discards its pending gesture and syncs.

Tool and machine syncs received during a gesture wait until commit or cancellation, then apply in arrival order without history entries. A sync reports unsafe undo and redo entries it invalidated and retains compatible entries. Silent syncs apply to the clean comparison baseline and to pending save baselines as well as live content. Explicit dirty syncs apply to live content only.

M4 uses exact drawing and project content equality. Selection, preview view fields and allocation counters are outside the comparison. A successful save records the snapshot actually written, so subsequent edits stay dirty and a return to that snapshot counts as clean. A newer successful write or document replacement supersedes older completions. A save request retains its original snapshot for the writer even when a silent sync rebases its comparison baseline.

**Gate:** new core engine is tested without changing production GUI history yet; no regression in existing history or goldens. No public raw mutable document API added. Record the temporary coexistence plan and removal deadline (phase 2).

### Phase 2 — Migrate document writers and retire snapshots (L)

- 2a: integrate journal behind the existing `Document` entry point; migrate basic shape creation, editing, copy/delete, move/reorder and selection. Temporarily use the private delta adapter for unported families only.
- 2b: migrate operations, tabs, tools/machine choices, layers/groups, arrays, Parts, generators' existing edits, imports, presets and compound commands. Ensure reference repairs are journaled; retain existing history labels and comparison window behavior.
- 2c: migrate canvas gestures, property fields, GUI menu/palette, CLI/headless and fuzz paths. Remove temporary adapter, retained undo snapshots and broad edit closures. Update history UI to read journal labels/changes rather than reconstructing full snapshots.
- 2d: measure and optimize ID lookup, validation and journal retention. Add architecture lint prohibiting production raw project mutation and snapshot history fallback, allowing local read-only snapshot builders and approved constructors.

**Gate:** existing scope tests, random sequences, gesture tests, full GUI tests, and G-code goldens pass. Release measurements satisfy [memory and timing](#memory-and-timing) or explicitly revised approved budget. No whole-project snapshots in history; no unported adapter calls. Keep read-only worker/export and saved comparison snapshots. Verify UI undo/redo via screenshots and real project CLI output.

**Status (Ext 2a–2d done).** Every production writer is a named command in `src/commands/` (typed batches through `Document::apply`, `apply_selecting` or the typed gesture); commands that still run a `&mut ProjectData` helper diff a working copy into typed changes (crate-private `commands::derived`). `Document::edit`, `edit_continuous`, the delta adapter and retained snapshots are gone; `tests/document_lint.rs` and `gui/src/lints/writers.rs` keep them out and keep the GUI off `commands::scripted` (closure edits for tests and scenes; the screenshot scenes only) and away from any `&mut ProjectData`. Esc cancels a canvas drag (M2); syncs drop the steps that would overwrite them and say so (M16). The refresh of linked features (`shapes::linked`) is journaled with the step it follows ([editing and saved state](../architecture/document.md#editing-and-saved-state)). The [memory and timing](#memory-and-timing) target is met.

**2b-1's panel intents (done).** The project panel's cards draw from `&ProjectData` and return `commands::panel::Intent`s; the panel makes them after drawing (`commands::panel::apply`), a value typed or dragged as a frame of the open gesture (one undo step for the value), a button or a drop as a step of its own (`Intent::is_gesture`). Value intents are typed batches; structural ones run their project helper on the working copy. `project::panel_frame` is gone; `modify::selection_bar_frame` and `generate::drag_feature_start` take no closure. `gui/src/lints/writers.rs` keeps `&mut ProjectData` out of GUI production code. Selection is typed (R2.1b-sel): `Document.sel` and every API that carries selected or picked shapes use `ObjectId`. Open: working-copy commands stay O(project) per changing call.

**Stabilized (PR #126 review, verified on the PR head).** A shape replaced and restored in one batch is no change (no step, redo kept, flag and edit version untouched; one O(n) pass only when a batch replaces a shape twice). A refused linked refresh refuses its edit or gesture frame atomically (`EditError::FollowUp`, redo kept). A gesture that cannot be recorded is taken back; one that can be neither recorded nor taken back keeps its change, clears the history and is reported (`Document::take_gesture_failure`). `try_undo`/`try_redo` return `StepFailure` instead of `None`. Tests: `edit::tests::net_zero`, `document::tests::stability`, `journal::tests`. Fmt, strict Clippy, workspace nextest and shared-process `cargo test` (1794 passed each), release `history_props` stress, the 5000-shape drag gate and the GUI action fuzz (200 sequences) pass; goldens unchanged. Limitations: the rolled-back and kept gesture outcomes are defensive (the closing and the cancelling replay check the same state, so in practice both fail and the gesture strands), and their failures are reached in tests only by changing the project behind its history, the refused refresh only through a test switch. A stranded gesture loses the whole history.

### Phase 3 — Shared settings and tool registry pilot (M)

**Done (Ext 3).** `src/settings.rs`: typed fields (`FieldKind`, `FieldSpec`, `validate`, `check_form`, `Values` changed only through a validating `set`); operation cards get `spec()` in 7a and the renderer in 7d. `src/tools.rs`: object-safe `ShapeTool`, the `TypedTool` adapter, `REGISTRY` and `check_registry`. A `ToolPlan` holds the exact edits with id-0 handles; its preview and `commands::tools::commit` share one applier, and commit refuses a stale `PlanKey`. Offset was the pilot. GUI: `toolhost.rs` and the `fields.rs` renderer; `tool_act!` builds the action.

### Phase 4 — Tool host, canvas tools, overlays (L)

- 4a, **done (Ext 4a)**: the host is the common dialog shell (once/repeat, close/Esc, notes, preview); combine, alignment, cleanup and corners ported, their `ToolWindows` fields retired. `tools::{combine, align, corners, clean}`; corners also rounds points picked in Edit points (`ToolContext::points`, `commit_at`). New in the contract: `settings::When`, `Values::check`/`refresh`, descriptor lifecycle fields, `Unavailable::Needs`, `PlanEdit::Move`/`PlainText`, `AfterSelect`, notes each tool owns. `toolhost.rs` is the shell, with two adapters: `extras` (Clean up) and `face` (Align's buttons). Tests: `tests/tool_ports.rs` and the GUI `toolhost` tests.
- 4b: port array/nest, fingers/box, text, surface and relief as appropriate; preserve custom interactive windows and background jobs. Port remaining special dialogs via explicit registered adapters or document justified non-tool exceptions (e.g. file dialog/preferences).
- 4c: define canvas event and tool registry; migrate select, draw, measure, node edit, trim and tabs in small PRs, preserving hit precedence, hover/cancel and current stage restrictions. Reuse document gestures.
- 4d: introduce overlay registry and migrate loose ends, clamp hits, check markers, simplify dots and other existing overlays. Keep explicit paint ordering and cache behavior. Remove old duplicate dispatch paths; audit `gui/src/main.rs`, `gui/src/app/tool_windows.rs`, menus, palette and `audit.rs`.

**Gate:** tool contract tests, all tool-dialog and canvas tests, screenshots across Design/Operations/Export and existing performance frame gates pass. Adding a simple tool/overlay requires its module, registration and tests/localization only; no unrelated `App` fields or hand-wired menu/frame changes.

### Phase 5 — Dependency-driven generators (L)

- 5a: add generator registry, typed dependency index, plan ordering, transaction coordinator and cycle/error handling. Add core tests for deterministic ordering, cancellation, stale revision, no-op and bounds.
- 5b: move `commands::generate::refit_fingers` (in core since Ext 2b; stock commands call it, so a thickness change and its refit are one undoable step and there is no frame hook) behind a headless generator adapter. Use current finger metadata and preserve existing results.
- 5c: adapt box, text, text-along-path and relief generators where appropriate. Separate explicit regeneration from automatic dependency-driven behavior; preserve existing file fields and user-visible behavior. Introduce generic provenance only with an approved persisted contract.
- 5d: test stable output/member IDs, manual edit stale/detach, whole-group transformations, Part/local-frame behavior, dependency failures, tab/reference repair and undo/redo without recomputation. For heavy jobs, test stale/cancelled plans and atomic commit.

**Gate:** headless stock-thickness test reproduces finger refit, undo restores stock and geometry together, redo is deterministic and does not rerun generator; existing goldens unchanged. No generator mutation from idle frame callbacks. Any new behavior/export blocker is separately reviewed and tested.

### Phase 6 — Importers, import passes and checks (M)

- Register SVG/DXF first; use one catalogue for supported extension filters, format dispatch and `App::is_drawing`/startup/drop paths. Keep existing import/place code as adapters initially.
- Register bitmap and STL/OBJ model input via typed artifacts; retain trace/backdrop/model UI choices. No parsing in a GUI widget; no project edits inside decoders.
- Register open-contour inspection as an import pass returning a finding/offer; ensure clicking an offer opens the appropriate preview and never auto-applies it.
- Register existing core drawing/CAM checks with explicit stage and typed notes; keep independent verifier as separate reader, with UI result adapter only.
- Test each supported format and dispatch path, ambiguous extensions, malformed/oversize input, stable ordering, placement and undo of imports. Add registry uniqueness and coverage tests.

**Gate:** same supported imports and diagnostics as baseline; original fixtures and screenshots unchanged; new importer needs module + registration/tests, without edits to individual dialog/dispatch branches. Unsupported inputs fail clearly.

### Phase 9 — Compile-time dependency boundaries (L)

- 9a: map dependencies of `verify`, `replay`, `crosscheck`, `moves`, `program` and any read-side summary. Define minimal neutral reader inputs; prove equivalent replay/verification with independent parser tests, including dwell units and custom posts.
- 9b: extract required neutral types/IR and independent reader crate in small mechanical PRs; leave public re-exports in `patiocnc-core`. Keep test data and CLI/package names stable. Update independent-source lint and enforce metadata graph rules with negative tests.
- 9c: measure clean/incremental build time, dependency graph and tests. Evaluate pure geometry extraction; only implement if a concrete benefit and no dependency cycle are established. Record optional follow-up splits separately; no blanket ten-crate migration.
- Run supported CI/packaging workflows (Linux/macOS/Windows as applicable), CLI smoke and representative GUI exports; test the Rhai sandbox and existing package authoring checks after dependency changes.

**Gate:** `patio-verify` cannot compile against post/CAM/facade through its production dependency graph; independent read-back and all goldens pass; CLI and GUI package names/API remain usable. Build-time metrics and any deferred split documented.

### Phase 10 — Prove extension ergonomics (M)

- Add a test-only or explicitly opt-in joint-fitting (slotfit) extension pilot, following the original proposal's acceptance target: analyse an imported drawing, propose a tool with validated stock-thickness/clearance settings, preview a reversible edit, and display diagnostics/overlay. Do not claim production-ready joint detection or ship automatic geometry changes as part of this architecture task.
- A fixture-based minimal implementation may recognise a clearly defined simple rectangular slot; document limitations, reject ambiguous geometry, preserve other shapes and require explicit Apply. A full slotfit feature has its own specification and accuracy tests.
- Record all files changed by the extension. Allowed: extension modules, explicit registry entries, localization, tests/fixtures/docs. Not allowed: new central `App` field, manual dialog/frame/menu branch, bespoke mutation path, or new general-purpose schema engine. A failure is an architecture finding to fix or document, not a reason to waive the gate.
- Write `docs/extensions.md` with small examples: shape tool, generator, importer, overlay, settings field and strategy/post extension; include headless test and preview/undo example.
- Remove transition shims and dead dispatch paths, reconcile docs and final dependency graph, summarize measurements and open follow-ups. Confirm no duplicate document/ID/settings/action system remains.

**Gate:** pilot can be added by extension modules and registrations with undo/redo, validation, preview and test coverage; full CI, CLI smoke and UI verification pass. Architecture acceptance checklist below is green or explicitly deferred by maintainer.

## History design (phases 1–2)

### History storage

```rust
struct Entry {
    label: EditLabel,
    inverse: Vec<Change>,
    scope: Kind, // Drawing, Project/Rest, Both; existing classification
    footprint: Footprint,
    selection_before: Selection,
    selection_after: Selection,
    estimated_bytes: usize,
}
```

Each entry stores one reversible side; undo applies it in reverse logical order and constructs the redo entry from the values actually replaced. Do not run generators during undo or redo; regenerated shapes and provenance are already part of the journal. A no-op is no entry. Selection metadata is restored only for still-existing items; include its memory in accounting, avoiding full large selection copies per gesture where unchanged.

`Footprint` records entity/field keys changed, reference dependencies and collection-order changes. Scoped undo cannot silently clobber later edits: before undoing a non-tail entry, check its footprint against intervening entries. Disjoint edits can commute; if an overlap cannot be proven safe, refuse the scoped operation with a reason and offer global undo. Test this against all existing scope behaviours; any intentional new refusal requires a documented UX decision. Apply the same rule to scoped redo. Compound edits remain atomic; a drawing undo cannot restore only their geometry half. New edits invalidate incompatible redo entries (including dependency/ordering conflicts); retain unrelated redo where the existing semantics permit. Never allow a partial undo to corrupt operations, manual tabs, arrays or Parts.

System synchronization is not ordinary undo. For `sync_tools`/`sync_machine`, preserve existing dirty-state policy and no-history behavior; explicitly reconcile affected journal references or invalidate only unsafe entries and report it. Never overwrite external library contents by replaying a project edit. Persisted system changes still participate in saved-state detection. Track saved state by a documented content/state identity, not merely undo stack length (branching and scoped undo make a numeric cursor insufficient). Stale asynchronous save completions must not clear dirty for subsequent edits.

### Continuous gestures

Keep oldest inverse and newest value per key, with structural ordering preserved. Required cases: insert→replace; insert→remove (no-op); replace→replace; replace→remove; remove→insert including position; reorder→reorder; mixed edits; invalid update after a valid update; cancellation. One drag/slider/text gesture = one entry. When Ext 2c wires up M2, Esc restores exact pre-gesture content and selection, with no history entry; revision remains monotonic and invalidates previews. An ID allocated during a cancelled gesture is not reused. Returning to the original state produces no entry. Closing a document or starting an unrelated edit deterministically commits/cancels the open gesture following existing UX.

### Memory and timing

- Proposed defaults: combined undo+redo limit 500 entries and estimated retained bytes 256 MiB; retain newest oversized entry alone and expose the over-budget condition. Keep the current defaults until the proposed limits have been measured and reviewed. Evict oldest safe entries without invalidating dependent surviving journal state.
- Account for changed geometry, metadata, keys, ordering, selection and heap allocations. `Arc` blobs such as relief maps/backdrops must not be charged as copies on every edit; count unique retained allocations consistently and conservatively. Publish what the estimator measures, including overhead it omits. Keep the saved comparison snapshot and worker snapshots outside the history metric and measure them separately.
- Release-mode target: single-shape apply/undo/redo p95 ≤ 5 ms at 100k simple shapes, excluding CAM and rendering, and median/p95 benchmark at 1k/10k/100k. This is a proposed target to measure on a recorded host, not a demonstrated result. If not met, profile index lookup, normalization, reference validation, comparison and snapshot invalidation; fix before claiming completion or obtain explicit approval of a revised budget.
- For fixed-size edits and fixed-size selections, retained journal bytes must be essentially independent of the number of untouched shapes; test 1k vs 100k and report the ratio (target ≤ 1.1×, excluding fixed project storage). Test 1,000 moves, bounded history, large shared blobs and large compound edits. Do not promise constant-time insert/delete in a `Vec`; measure and document separately.

**Measured (PR #126 stabilization; Ext 2d's run was within noise)**, release, 4-core 2.1 GHz Xeon container, `cargo test --locked --release --test integration history_memory:: -- --ignored --nocapture --test-threads=1`; median / p95 in ms, one shape per step:

| shapes | `translate_selection` | undo | redo | drag frame | working-copy command | panel edit frame | retained after 60 steps |
|---|---|---|---|---|---|---|---|
| 1k | 0.030 / 0.061 | 0.004 / 0.009 | 0.003 / 0.007 | 0.005 / 0.005 | 0.38 / 0.49 | 0.001 / 0.001 | 0.03 MiB |
| 10k | 0.13 / 0.19 | 0.020 / 0.028 | 0.020 / 0.026 | 0.038 / 0.047 | 4.2 / 5.3 | 0.001 / 0.001 | 0.03 MiB |
| 100k | 2.4 / 2.8 | 0.43 / 0.48 | 0.44 / 0.51 | 1.1 / 1.2 | 45 / 59 | 0.000 / 0.002 | 0.01 MiB |

The 20-entry journal holds 10,820 estimated bytes at 1k, 10k and 100k shapes (ratio 1.0); its own apply p95 is 1.2 ms at 100k. Before 2d the 100k step took 67 ms p95 (whole shape list cloned, compared and re-validated per batch). Now the shape list is edited in place with a rollback from the batch's own inverse (`InPlace`, `src/document/edit.rs`), net-zero batches are detected from the touched shapes, and a shapes-only batch is validated for what it touched (`validate::shapes`). What stays O(n): index lookup by id, the label and selection scans, and working-copy commands (`commands::derived`). Column "panel edit frame" is one typed panel intent (the stock width), from a later run (Ext 2b-1); an idle panel frame makes no document call (it took 13 ms at 100k).

The headless journal budget and what its byte estimate counts: [document architecture](../architecture/document.md#history-budget).

### Coexistence during migration (private delta adapter)

Retired in Ext 2c (call count 0, `Document::edit`/`edit_continuous` deleted); its diff (`src/document/derive.rs`) serves working-copy commands.

### Must not change

Scope semantics (`Kind::matches`), atomic Both entries, view fields not undoable (`act`, `hidden_ops`), sid never lowered,
reserved `EXPANDED_ID` range, history labels (`changes::label` names, command labels), `Changed` drawing/rest reporting,
revision monotonic incl. `replace` and scratch `SCRATCH_VER`, `edit_snapshot` sharing, scratch/session behaviour, sync no-history +
dirty flags (`mark_dirty_if_changed`), Part-editor single "Edit part" step, gesture net-zero → no step + flag restore + redo kept,
G-code goldens, project file format (no new persisted fields for the journal).

## Migration sequence and pilot

| Order | Feature family | Writers | Gate |
|---|---|---|---|
| 1a/1b/1c | engine only | none | headless H1/H2/H3 tests, `tests/history_memory.rs` baseline unchanged, document_lint unchanged |
| 2a-0 | storage swap + adapter | all (`edit`/`edit_continuous` → adapter) | every existing core+GUI history test passes unchanged; the characterization tests in `tests/arch_history.rs`, `arch_ids.rs` and `arch_settings.rs` pass or are deliberately re-pinned with a decision |
| 2a-1 | pilot (below) | 5 commands | equivalence test: same final data/history labels/Changed via adapter vs typed path |
| 2a-2 | shapes basic | draw, points, duplicate, mirror, rotate-by, delete, nudge, node edits | adapter call-site count drops; tab-follow tests (`src/document/tests.rs`) pass |
| 2b-1 | operations + tabs | split the side-panel mega-closure (`panels/project/mod.rs:287`) into returned intents (add/remove/reorder/use/preset/settings) applied via commands; manual tabs, start points | op tests in `app/mod.rs`, `tests/golden` byte-identical |
| 2b-2 | tools/machine choices, layers/groups, arrays, Parts, Part editor commit | `set_machine`, lib switch reassign, `LayerEdit`, `array.rs`, `part_edit.rs` | `tests/parts.rs:126`, layers tests |
| 2b-3 | generators + imports + presets | fingers (move refit out of frame hook into the stock edit = phase 5), box, text, relief, surface, `place_import`, backdrop/relief/STL | fingers undo test: today the `refit_fingers` frame hook re-applies after undo, so Ctrl+Z cannot get past a stock-thickness refit; after 2b-3 one undo restores stock and fingers together |
| 2c | gestures + property fields, CLI/fuzz | canvas drags → begin/update/commit/cancel; selection bar; notes | GUI Rig tests, screenshots; remove adapter, `edit`/`edit_continuous`, update `document_lint.rs` |
| 2d | perf | — | [memory and timing](#memory-and-timing) release measurements |

**Pilot set (2a-1)** — small, covers each risk once:

| # | Command | Current entry | Changes | Why |
|---|---|---|---|---|
| P1 | `set_job_wcs(doc, wcs)` | `exportui.rs:69` | `SetJob` | simplest Rest value change; dirty/revision/label |
| P2 | `translate_selection(doc, ids, dx, dy)` | `edit.rs:401-406` (`parts::translate_selection`) | `ReplaceShape`/`ReplaceInstance` | discrete Drawing; selection kept |
| P3 | `delete_selection(doc, ids)` | `edit.rs:146-160` | `RemoveShape`, `ReplaceOp` (tab_pts), `RemoveArray`, `RemoveInstance`/`RemovePart` | compound + reference repair captured; Both atomic under both scopes |
| P4 | `add_operation(doc, ids, kind) -> OperationId` | `actions.rs:141-147` → `shapes::add_operation` | `InsertOp`, `ReplaceShape` (ops), `SetOpCounter` | compound Both; id allocation (operation ids already only grow across undo; keep it) |
| P5 | Move drag gesture | `canvas/interact.rs:503-530` | `begin/update/commit` with `ReplaceShape` | coalescing and net-zero; Esc cancellation in Ext 2c under [M2](model.md#maintainer-decisions) |

Files: `src/document/{mod,edit,journal}.rs`, `src/history.rs`, new `src/commands.rs` (core command fns),
`gui/src/app/edit.rs`, `gui/src/app/actions.rs`, `gui/src/exportui.rs`, `gui/src/canvas/interact.rs`, `tests/document_lint.rs`.
Tests: `tests/journal.rs` (H1 per-change invert/rollback), `tests/history_props.rs` (seeded sequences incl. P1–P5), existing
`src/document/tests.rs`, `history_fields.rs`, `tests/parts.rs`, GUI `app/mod.rs` history tests, Rig drag tests.

## Extension registries (phases 3–6)

### Registry conventions

Explicit ordered Rust registries (`static` slices or builder functions), no runtime discovery, proc macro, `inventory` or `linkme`. Each descriptor has stable ID, translated display name, order, capabilities, stage applicability, action ID/shortcut where relevant, and typed error reason for unavailable states. Validate duplicate IDs and shortcut conflicts. Registries are the source for action metadata, not a second action catalogue: the action list (`ACTIONS`) consumes tool descriptors and keeps built-in global actions. One descriptor maps to one action; aliases/shortcuts resolve the same command.

| Registry | Contract | Initial modules / examples |
|---|---|---|
| Shape tools (core) | `available(ctx)`, `plan(ctx, params) -> Result<ToolPlan, Why>` | Offset, combine, align, mirror, array, nest, clean, corners, fingers, box, surface, relief, text as suitable |
| Canvas tools (GUI) | typed pointer/key events and read-only document/view -> UI state, overlay or planned edit | Select/draw/measure, node editing, trim/extend, tab placement |
| Generators (core) | dependencies and deterministic regeneration plan | Fingers first, then box/text and relief where existing semantics support it |
| Importers (core) | extensions, probe, parse bytes -> typed imported artifact | SVG/DXF first, bitmap, STL/OBJ according to existing support |
| Import passes (core) | inspect imported artifact and context -> findings/offers | Open contours, later joint-fit suggestions |
| Checks (core) | explicit stage, immutable input -> typed findings | Drawing and CAM checks; independent verification remains separate |
| Overlays (GUI) | readonly overlay context -> drawing primitives | Loose ends, clamp hits, check markers, simplify dots |
| CAM strategies and posts | existing contracts | Keep existing registry/engine and sandbox |

A core tool receives a restricted `ToolContext` (selection, read-only design, stock and permitted operation context), plus validated typed settings. It returns an edit plan, diagnostics and preview data. Do not consume document IDs while computing a preview: plan using temporary local handles, resolve them to fresh stable IDs once on commit. Cache preview by tool ID, validated parameters, relevant document revision and selection; invalidate on any change to an input. Apply commits the exact current plan, or recomputes and shows a fresh preview if stale; never apply stale geometry. Use existing `Job<T>` for expensive work, with cancellation and revision checks. Tests compare preview/commit geometry and selection/reference effects; no GUI requirement for core plans.

GUI `ToolHost` owns per-tool state and handles dialog lifecycle, preview, OK/Cancel or Apply/Close and Esc. A small registry adapter may wrap existing dialogs while porting them individually; do not force interactive tools into modal dialogs. Retire duplicated `ToolWindows` fields as each tool is migrated, preserving global app parts. One central dispatcher replaces the hard-coded dialog call list. Menus/palette/audit use the registered actions and tools. Workspace availability follows Design/Operations/Export and existing action rules, not the old two-tab proposal.

### Dependency-driven generators

```rust
pub trait DynGenerator: Sync {
    fn id(&self) -> GeneratorId;
    fn dependencies(&self, params: &ValidatedParams) -> Vec<Dependency>;
    fn regenerate(&self, ctx: &GeneratorContext, group: GroupId,
                  params: &ValidatedParams) -> Result<RegenPlan, RegenError>;
}
```

Dependencies are typed (stock thickness, stock dimensions, explicit tool/operation properties where allowed, source shapes or groups). Generator plans declare output identity and correspondence between old and new members. Geometry unchanged or edited in place retains IDs; new members allocate IDs; deleted members and affected tabs, associations and Parts are handled by the same document transaction. Never silently attach a machining operation or tab to a different outline. Respect the current part-local coordinate rules, selection and transform semantics.

The application edit coordinator owns generator execution, using a staged read-only view of the proposed document. `Document` owns atomic commit and journal; it must not depend on concrete generators. A simple first implementation can use a restricted scratch state for the small subset of edits that require regeneration, but ordinary single-shape edits must not clone the full project. A generator cannot call back into live `Document::apply` or mutate history.

- Compute dependencies touched by the originating edit. Regenerate matching groups in deterministic order against the staged state. Attach their edits to that same transaction; an originating edit plus regeneration produces one undo entry.
- Detect dependency cycles before applying. For the first version prohibit cycles and use topological order; cap generated edits/work and abort the entire command on unexpected errors or non-convergence. Do not retry indefinitely.
- Preserve existing finger/text metadata and persistence. Initially adapt `FingerSpec` and `ShapeGroup.text` to the new registry; introduce versioned generic provenance only if necessary for a new generator, with a separate format review and no lossy conversion of supported projects.
- Track source geometry fingerprint in the group's own coordinate frame so translating/rotating an entire group does not look like a manual edit. A manual member edit either marks the generator stale or detaches it, with visible reason and no automatic overwrite. Preserve existing behavior during the pilot; new automatic regeneration of box/text/relief is opt-in until specified.
- For a geometry-fit failure, follow the existing feature's behavior first; for new generators use typed `Unfit` finding, retain previous geometry, and identify stale output. If stale output could cut an unintended part, block export until the user regenerates or explicitly detaches/accepts the frozen geometry. Test this path rather than silently proceeding.
- Heavy work runs as an existing cancellable job. The initiating edit and its generated geometry commit together only when the matching revision is still current. No half-applied generator edits on cancellation or worker failure. For continuous gestures, coalesce and compute at an appropriate existing UX boundary; do not generate repeatedly on unrelated frames. The originating gesture still gets a single history entry.
- Undo/redo replay recorded results without invoking generators. Import previews and offers never modify the live project.

### Import and overlay contracts

Importers declare file types, deterministic priority and optional content probes. Route file dialogs, drag/drop, startup file opening and CLI import entry points (where supported) through the same format catalogue. Return typed artifacts (`Drawing`, `Bitmap`, `Model`, or the existing equivalent) with units, bounds and diagnostics; do not assume all file formats return 2D shapes. Preserve existing placement, grouping, origin, trace/backdrop choices and error handling. Limit input sizes and respect existing parsing safety limits. No parser directly writes a project or executes an offer. Import passes provide typed findings or offers to open an existing tool with validated params; a user must explicitly apply it.

Overlays read immutable view/document/output context. Give each overlay explicit stage, visibility predicate and deterministic layer order; reuse existing canvas render primitives and cache keys. Overlay drawing does not create edits, trigger generation, change selection or run expensive work per frame. Interactive hit-testing stays in the canvas tool contract; preserve precedence when overlays overlap.

Checks use typed findings and explicit inputs for drawing-only vs CAM output checks. Do not merge the independent G-code verifier into this registry's CAM implementation: a UI adapter can display its results but the reader remains separate.

## R3.2 — Shared application API (new integration contract)

Define a narrow core-facing API using typed commands and queries over the existing Document. Example only:

```rust
struct CommandOutcome { revision: DocumentRevision, changed: Changed }
fn execute(&mut self, command: DocumentCommand)
    -> Result<CommandOutcome, CommandError>;
fn query(&self, query: DocumentQuery) -> Result<QueryResult, QueryError>;
```

Use typed request/response methods instead of a giant enum if clearer. Distinguish application use cases from reversible edits; `Generate`/`Export` are jobs/requests, not undo entries. Queries are read-only and do not silently mutate or generate. Generation consumes an immutable document snapshot/revision and cancellation token. Completion contains revision and result; stale completion cannot replace newer output or export. Export captures the requested current revision and fails on stale/cancelled/invalid output, preserves machine/post/rack settings, and reports diagnostics. Keep GUI dialogs, path picking, window state, interaction state, OS notifications and rendering outside core. A headless adapter must not link egui. Start with create/transform/delete geometry, assign/update operation, generation and export; use actual existing APIs where sufficient. Do not add a daemon, event bus or generic DI container.

## Verification and acceptance matrix

Follow the [integration gate](../engineering/testing-and-performance.md), inspect screenshots and run representative CLI exports.

| ID | Acceptance test | Proposed location / method | Phase |
|---|---|---|---|
| H1 | All typed changes invert exactly; invalid compound edits rollback | edit/document unit tests | 1–2 |
| H2 | 1,000 deterministic seeded mixed command sequences in CI; longer ignored stress run; scopes, arrays, Parts, references | `tests/history_props.rs` | 1–2 |
| H3 | Coalescing, cancellation, no-op, redo invalidation, selection, sync and saved-state identity | history/document tests | 1–2 |
| H4 | Retained memory ratio, bounded history, shared blobs, 100k shape timing | `tests/history_memory.rs`, release benchmark | R2.0 baseline (done, #99), 2 |
| E1 | Registry IDs/shortcuts unique, deterministic order and availability reasons | `tests/registry.rs` + GUI audit | 3–6 |
| E2 | Tool plan determinism, preview/commit equivalence, stale revision rejection and undo | `tests/tools.rs` | 3–4 |
| E3 | Dialog lifecycle, stage visibility, gestures, overlays and frame timing | GUI tests, screenshots, release perf | 4 |
| G1 | Dependency refit atomic, stable IDs, stale/unfit/cycle/cancel handling, undo without rerun | `tests/regen.rs` | 5 |
| I1 | All file types, malformed input, placement, import offers never auto-apply | `tests/import_registry.rs` | 6 |
| S1 | Exhaustive typed kind/setting schema coverage, defaults/ranges, wire round trip, inactive params, cache and presets | `tests/settings.rs` + existing cache/golden tests | 7 |
| L1 | Existing format behavior, safe air-cut, old-machine/tab diagnostics, atomic save | `tests/persistence_policy.rs` + CLI/GUI tests | 8 |
| C1 | Reader has no transitive dependency on generator/post; graph check detects violations | `tests/independence.rs`, metadata CI guard | 9 |
| X1 | Existing fixture G-code byte-identical; current full CI green | existing golden matrix and CI | every phase |
| X2 | New extension without central mutable-state/dispatch edits | slotfit pilot and file-change audit | 10 |
