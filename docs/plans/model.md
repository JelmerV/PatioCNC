# Domain and application contracts

## R2.1b-core first

Start from tests/arch_ids.rs and trace the shared namespace through src/ids.rs, model.rs, parts.rs, expand.rs and selection.rs. Introduce a transparent u64 ObjectId for real shapes, Part definitions, Part shapes, instances and references. Keep Document.sel raw at the GUI boundary until the [editing pilot](editing.md). Keep synthetic expansion IDs out of saved and selected state. Exercise malformed, duplicate and high IDs, reorder, undo/redo, Part tabs and instance repair. Preserve allocation order, expansion hash, scalar and array memberships, zero semantics and deduplication. Run `tests/arch_ids.rs`, `arch_history.rs` (pinned history behaviour), `arch_settings.rs`, `arch_persistence.rs` (fixture round trips), `shared_geometry.rs`, `parts.rs`, `ids.rs`, `history_fields.rs`, `cache.rs` (operation keys) and the full [gate](../engineering/testing-and-performance.md#verification-matrix). No golden drift or unrelated fixes.

## Owners and order

This table controls sequencing across [editing](editing.md), [CAM](cam.md) and [automation](automation.md). Ext numbers denote slices within these plans. How to read the codes: "Ext N" is phase N of the [editing plan](editing.md) (phases 7 and 8 live here, as [R2.3](#r23-settings-and-resolved-operations) and [R2.4](#r24-persistence)); R2.x are sections of this plan (R2.0 inventories #99 and R2.1a typed `OperationId`/`LayerId` #106, #109 are done; R2.1b–d are the id and enum steps in the table); R3.1 is typed edits and history (Ext 1–2), R3.2 the [application API](editing.md#r32--shared-application-api-new-integration-contract), R3.3 the extension registries (Ext 3–6) and R3.4 the independent verifier crate (Ext 9); R4 is the [CAM plan](cam.md) (its CV1–CV4 are curve phases), R5 [reliability](reliability.md) and R6 [automation](automation.md). K and M rows are below; H, E, G1, I1, S1, L1, C1 and X rows are the [acceptance matrix](editing.md#verification-and-acceptance-matrix). A `#NN` is a merged pull request on GitHub. Serialize edits to model/ids, document/history and the toolpath root within each respective area. Parallel work needs disjoint files and stable interfaces. Rebase and repeat the integration gate after shared contract changes. #98 is integrated.

| Phase | Defined in | Needs (contracts) | Slices | Files / ownership | Parallel restrictions | Acceptance | Merge after |
|---|---|---|---|---|---|---|---|
| **R2.1b-core** `ObjectId` | [R2.1b-core first](#r21b-core-first) | R2.1a (done: #106, #109) | one PR | `ids.rs`, `model.rs` id fields, `parts.rs`, `expand.rs` (`ShapeRef`), `selection.rs` internals; `Document.sel` stays `u64` | serial over `model.rs` | the tests listed in [R2.1b-core first](#r21b-core-first), including `arch_ids` | — (R2.1a merged) |
| **R2.1b-sel** typed selection (done, with Ext 2a–2d) | K2, [editing phase 2](editing.md#phase-2--migrate-document-writers-and-retire-snapshots-l) | R2.1b-core, Ext 2a | inside Ext 2a | `src/document/mod.rs`, about 490 GUI call lines | with Ext 2a only | GUI history and selection tests | Ext 2a |
| **R2.1c** `SyntheticId` | [synthetic expansion identity](#r21c--synthetic-expansion-identity) | R2.1b-core (#111) | one PR | `expand.rs`, display consumers and canvas picking tests | no toolpath edits; #98's expansion use is read-only | no synthetic id persisted or selected through the GUI; preserve the pinned expansion hash, cutting tab IDs and goldens | R2.1b-core |
| **R2.1d** `ToolRole` + `dir`/`zr`/`zm`/tool-shape enums | [subsequent domain changes](#subsequent-domain-changes), K7 | M6, K7 | role PR, then an enums PR | neutral `src/role.rs` or `model.rs`; `moves.rs`, `checks.rs`, `sim.rs`, `summary.rs`; strategies only when no open PR is editing them | `replay.rs` keeps its own copy (independence) | every mode tested; keep setup sheet and Stock::top_z aligned for unknown modes (#99); goldens unchanged | #98 (for the strategy hunks) |
| **R2.2** geometry vocabulary | [R2.2](#r22--geometry-vocabulary-not-a-second-geometry-kernel) | R2.1b-core | small PRs | `clip`, `shapes`, `parts`, one `S = 1000.0` constant | not with [curve phase CV1](cam.md#cv1--curve-geometry-foundation-m) | no precision or allocation regression | R2.1b-core |
| **Ext 1a** edit vocabulary + atomic apply | editing 1a, K2 | R2.1a, R2.1b-core | one PR | new `src/document/edit.rs` (`document.rs` → `src/document/mod.rs`) | no production `History` change; no other `src/document/` work | H1 (every change inverts, rollback, invalid ids or positions, no-op) | R2.1b-core |
| **Ext 1b** journal, footprints, scoped undo, budget | Ext 1b | Ext 1a, M1 | one PR | `src/history/` (new journal module beside today's `History`) | serial | H2 (seeded sequences), conflict and refusal tests, memory accounting against repeated release measurements | Ext 1a |
| **Ext 1c** gestures + saved identity + syncs | [Editing phase 1c](editing.md#phase-1--typed-edit-engine-and-journal-l) | Ext 1b (#118, #119), [M4](#maintainer-decisions) | one PR | `src/document/` and headless journal helpers under `src/history/` | serial | H3 | Ext 1b |
| **Ext 2a** storage swap, private delta adapter, pilot P1–P5 | [editing pilot](editing.md#migration-sequence-and-pilot), K8 | Ext 1c, M7 | adapter PR, then pilot PR | `src/history.rs`, `src/document/`, new `src/commands.rs`, `gui/src/app/{edit,actions}.rs`, `gui/src/exportui.rs`, `gui/src/canvas/interact.rs` | exclusive on document, history and the GUI app root | every existing history test plus `arch_history` (re-pinned only with decisions); first GUI screenshots | Ext 1c |
| **Ext 2b / 2c / 2d** | Ext 2b–2d; [migration order](editing.md#migration-sequence-and-pilot) | Ext 2a | operations and the side-panel mega-closure, then tools/layers/arrays/Parts, generators/imports/presets, gestures, perf | as in editing pilot | one family per PR | adapter call count shrinks to 0; the [memory and timing](editing.md#memory-and-timing) budget or an approved revision | in order |
| **R3.2a** application commands | R3.2, K13 | Ext 2a | one PR | `src/commands.rs`, CLI adoption optional | | GUI and headless equivalence for P1–P5 | Ext 2a |
| **R3.2b** generate/export requests with revision | R3.2 | #98, R3.2a | one PR | `gui/src/app/{generate,files}.rs`, core request types | not while R4 is in the pipeline | stale completion and export refused; `edit_snapshot` shared | #98 |
| **Ext 3** `FieldKind`/renderer + tool registry, Offset pilot | Ext 3 (K5) | Ext 2 (the tool commits through `apply`) | one PR | `src/settings.rs`, `src/tools.rs`, GUI renderer | no card changes at the same time as 7d | E1, E2 | Ext 2c |
| **Ext 4 / 5 / 6** | Ext 4–6 (K12) | Ext 3 (and Ext 2 for 5) | as in [editing phases 4–6](editing.md#phase-4--tool-host-canvas-tools-overlays-l) | as in editing phases 4–6 | the `refit_fingers` frame hook is gone (Ext 2b: the stock edit refits fingers in the same step); 4 moves geometry the GUI still decides into core (box depth `t+0.2` and layout, nest hole classification, align math, import placement, finger refit, text shadow) | E3, G1, I1 | in order |
| **Ext 7a** settings audit as tests (done: `opkind::fields`, `tests/arch_settings_keys.rs`, `arch_settings_literals.rs`) | Ext 7a = R2.3 (K4, K6) | none (tests and metadata only) | one PR | `src/opkind.rs` (`Setting::fields`, `spec`), tests | serial with other `opkind.rs` edits | every serde key covered; current disagreements between `opkind::Setting`, `multiop::Field`, `changes::SETTINGS` (15 keys missing) and strategy literals pinned | `main` |
| **Ext 7b–7d** `ResolvedOp`, pilot Draw then Drill (7b done: `src/opsettings.rs`), other kinds, forms | Ext 7b–7d = R2.3 | #98 merged, 7a, R2.1d (roles) for 7c; Ext 3 for 7d | per family | new `src/opsettings.rs`; strategy leaves only when no open PR is editing them; `OpInput.params` → `ResolvedOp` | one kind family per PR; V-carve after checking open V-carve PRs | goldens byte-identical, cached = uncached, no strategy reads `o.p.` | #98 |
| **Ext 7e** storage decision | M15 | 7c | decision record | — | — | written decision | 7c |
| **Ext 8.0–8.7** persistence boundary | Ext 8 = R2.4; persistence slices below (K10, K11) | 8.0: none; 8.3: M10, M11, M14; 8.4: #98 + 8.2; 8.5 and 8.6 preserve M8 and M12 | as listed | `src/persistence/{mod,compat}.rs`, `src/lib.rs`, `docs/legacy.md` | 8.4 touches toolpath (R4 owner) | L1; goldens and TX-35 untouched | 8.0 any time |
| **Ext 9** `patio-verify` | Ext 9 = R3.4 (K12) | neutral types out of `model` (`Units`, `Event`, `Xyz`, `Move`, `Motion`), `ReplayContext` | 9a–9c | `crates/`, `tests/independence.rs` → metadata check | no overlap with open [R5](reliability.md) `replay`/`verify` edits | C1 | after #96 |
| **R4** | [CAM plan](cam.md) | #98; `ResolvedOp` per kind from 7b | R4.0–R4.5 in the CAM plan | `src/toolpath/**` | exclusive toolpath lane | [CAM gates](cam.md#roadmap-and-gates) | #98 |
| **R6** | [automation plan](automation.md) | R3.2a/b, R4 diagnostics | R6.0–R6.3 in the automation plan | | | | R3.2b |

## Binding design constraints

These decisions govern future work. Earlier proposals for separate aliases, a second settings vocabulary, parallel history stores and immediate tagged storage are superseded.

| # | Decision |
|---|---|
| K1 | **One name per id family: `ObjectId`** (shapes, Parts, Part shapes, instances share one namespace), `OperationId`, `LayerId`, plus a separate `SyntheticId` for expansion. Use ObjectId for shape references. |
| K2 | **The journal uses the R2.1 newtypes, not aliases.** The edit engine (Ext 1a) starts after R2.1a (`OperationId`, `LayerId`) and R2.1b-core (the `ObjectId` type and model fields, with `Document.sel` still `BTreeSet<u64>`). Typed selection (R2.1b-sel) is done with writer migration 2a. |
| K3 | Ids keep their integer widths and wire forms: `i64` for operations and layers, `u64` for objects, through `#[serde(transparent)]`. JSON, history fingerprints and cache-key bytes stay identical. Wire 0 = absence is mapped at the serde adapter (`Option<OperationId>`). `LayerId::FIRST` (0) is a real layer. |
| K4 | **The flat `OpParams` stays the single persisted and editable store.** It already preserves inactive values, which is the "draft" the original typed-payload proposal asked for (keep values of fields a kind switch deactivates, so switching back restores them). Typed payloads come in as a validated `ResolvedOp` view, built once per generation input, which replaces `params: OpParams` inside #98's `OpInput`. Changing the stored representation is gate 7e, a maintainer decision. |
| K5 | **One settings vocabulary:** `FieldSpec` is `Setting::spec()`, and `Setting` is the operation field key. Tool parameters (Ext 3) use the same `FieldKind` and renderer with their own keys. Ext 3 lands `FieldKind` and the renderer (Offset pilot); 7d reuses them. |
| K6 | **Typed-payload pilot: Draw, then Drill.** Draw owns 5 exclusive fields and skips `prepare_cut`. Drill forces `CommonCutSettings`. This narrows the earlier proposal of "Drill or Profile". |
| K7 | **The tool-role mapping moves into 7c** as `ToolRoles`, replacing `second_tool`/`detail_tool`/`flat_mill` and the cache-key tuple. The neutral `ToolRole` enum (R2.1d) comes first, in `model` or a new neutral module, never under `toolpath`. |
| K8 | **One history system throughout.** Phase 1 builds the engine headless with production `History` untouched. Phase 2a swaps storage to journal entries, and `Document::edit`/`edit_continuous` become the *private* delta adapter: the transient `before` clone is diffed into `Vec<Change>`, and only the inverse is retained. There is no public `edit_raw`; the adapter call sites shrink under a lint to 0 by the end of phase 2. |
| K9 | **Saved state uses a content identity** (M4). Phase 1c compares drawing and project content for the headless coordinator. The production flag semantics stay pinned until the writer migration. |
| K10 | **Target load pipeline:** decode → identify (sniff today, a version policy later) → migrate supported historical shapes (`persistence::compat`, every rule tagged `compat(L-xx)`) → `validate_and_normalize` (`ids::normalize` then `repair_refs`, in that order) → domain. Save goes through a core `to_wire` (name from the file stem, tool pruning moved out of the GUI) and the existing `persist::write_atomic`. There is one public loader, and `load_project` keeps its signature. |
| K11 | Preserve scalar/array membership, normalization, reference repair and defaults. Centralize historical air, dialect, positional tabs, posts, machine lists, workspace keys, tool sys defaults and name translations under the [import policy](../legacy.md). Keep the ops alias until explicitly reviewed. |
| K12 | **One owner per registry, and R3.3 adds only integration:** tool and canvas registries (Ext 3–4), generators (5), importers and checks (6), and the `patio-verify` crate (9). The verifier extraction first needs neutral `Units`/`Event`/`Xyz`/`Move`/`Motion` types and a caller-built `ReplayContext`. A metadata graph check must replace the direct-path-only `tests/independence.rs`. |
| K13 | **Application API (R3.2):** typed free functions in a core `src/commands.rs` over `&mut Document`, returning `Outcome { value, changed, revision }`, plus core `GenerateRequest`/`ExportRequest` carrying the revision and an `Arc` snapshot. `ACTIONS` stays the only GUI action and shortcut source, and `Job<T>` stays GUI-side. No event bus, no dependency injection, no plugin runtime. |
| K14 | **Narrow read views, one resolution layer.** #98's `toolpath::input` is the CAM resolution layer. The non-CAM readers (`sim`, `summary`, `setupsheet`, `split`, `checks`) get borrowed projections in core (stock zero, `ToolRoles`, operation shapes, `machine_of` moved to `machines`) that `input::resolve` also calls. Rejected: a copying `ProjectView` struct, a second resolved-settings type beside `OpInput`, and any CAM view used by the verifier or replay. |

## Maintainer decisions

Already covered by arch_history, arch_settings, arch_ids and arch_persistence are scoped conflict refusal (M1), counter and layer repairs (M3), invalid operation IDs (M5), positional tabs (M9), Part references (M10) and missing operation type (M11). Preserve these behaviours. #100 fixed tool retention (M8). #99 added unreadable config protection (M12) and aligned setup sheet Z zero with Stock::top_z.

| # | Approved behavior | Phase |
|---|---|---|
| M2 | Esc cancels a canvas drag, restoring content and selection without adding history or reusing allocated IDs. | Ext 2c |
| M4 | Returning to the saved drawing and project content leaves the document clean. See [headless gesture and save behavior](editing.md#phase-1--typed-edit-engine-and-journal-l). | Ext 1c |
| M6 | Preserve unrecognized mode strings verbatim on re-save when introducing enums. | R2.1d |
| M7 | Prune deleted objects from selection after edits, as undo does. | Ext 2a |
| M13 | A new operation of a different kind inherits shared settings only. Characterize existing kind-exclusive inheritance before changing it, including fields that currently affect output. | Ext 7a characterization, then 7b |
| M14 | Refuse newer project format versions. Continue reading supported older versions per [compatibility policy](../legacy.md). | Ext 8.3 |
| M15 | Keep flat `OpParams` while porting the remaining operation kinds. Decide whether to retain it or move to a tagged payload after 7c using round-trip evidence, including inactive settings. | Ext 7e |
| M16 | The automatic tool library and machine syncs record no undo step and are never reverted by undo or redo. A step whose replay would overwrite a synced value (the cutter list, a reassigned operation, the machine copy, safe Z) or put back a cutter that left the library is dropped from both lists instead, and the app tells the person (`Document::take_dropped_steps`). A sync that arrives during a gesture waits until the gesture closes. Pinned by `tests/arch_history.rs` (re-pinned at Ext 2a-0). | Ext 2a |

## R2.1c — Synthetic expansion identity

The expansion owns the reserved ID range. Carry the generated identity as a `SyntheticId` alongside display geometry and `ShapeRef` provenance. Canvas picks resolve to editable source IDs. The temporary cutting projection encodes the same numbers in loops and tab anchors for existing consumers. Preserve the pinned hash, collision order, cache keys and integer project wire format. Verify with the expansion and architecture ID tests, a canvas test that picks and saves an arrayed Part, and the shared-contract gate.

## Subsequent domain changes

Introduce newtypes with appropriate `Copy`, `Eq`, `Ord`, `Hash`, serde transparent encoding and conversion/access methods at wire boundaries. Follow the `OperationId` and `LayerId` pilot; keep sentinel meaning explicit at conversion. Shapes, Parts, Part shapes and instances share one ID namespace, so use a shared `ObjectId` plus typed resolved references where needed, not independent allocators. Synthetic IDs must remain separate from persisted IDs; enforce the existing reserved range and normalization policy. Preserve stable selection and cache identity. Avoid types with public raw constructors where invariants are required; do not make zero invalid at a boundary that deliberately represents absence. Migrate one subsystem at a time; compile errors should guide updates. Test scalar/array membership, duplicate/zero normalization, undo, copying, expansion provenance, layer operation assignments and stable keys. Do not retain duplicate ID fields.

Replace string modes with enums or validated domain values for cut direction, stock XY/Z reference, tool shape and other closed vocabularies. Do not assume a closed enum for user-extensible values such as tool/post names. `ToolRole` should replace numeric 0/1/2 internally, preserving compact representation and emitted behavior. Unknown values must follow the documented current policy or an explicitly approved stricter boundary, not silently choose a different machining mode. Keep wire strings exactly as supported. Introduce canonical stock-origin/coordinate helpers used by GUI and CAM only where semantics match; verifier continues independently. Test every mode, metric/imperial conversion and edge cases.

## R2.2 — Geometry vocabulary, not a second geometry kernel

Establish named point/vector/bounds/transform types or small wrappers where they prevent frame/unit mistakes. Specify stock-space millimetres, part-local millimetres, screen pixels, machine/work offsets, and integer polygon coordinates (1/1000 mm). Keep existing robust integer boolean engine and representation initially; provide allocation-free point iteration where appropriate, plus checked conversions and explicit rounding policies. Validate finite/range constraints before conversion; preserve existing tolerance/rounding of valid inputs. Use `BoundingBox` fields instead of magic indexes at selected interfaces. Do not wrap all f64 values or add a new geometry authority. Curve-preserving geometry remains [CAM plan phases CV1–CV4](cam.md#curve-proposal). Tests: transform inverse, mirror/winding and tabs, degenerate/empty geometry, invalid values, integer overflow limits, expansion equivalence and exact goldens.

## R2.3 settings and resolved operations

Resolution: **the flat `OpParams` stays the single persisted and editable store.** It already *is* the "preserved inactive-field draft" the original typed-payload proposal asked for. Typed payloads come in as **validated resolved views** consumed by strategies, the cache key, `multiop` and `changes`. Changing the stored representation becomes a separate maintainer decision gate (7e), taken on evidence.

| slice | deliverable | gate |
|---|---|---|
| **7a. Inventory and metadata** | (1) Commit the operation settings matrix as a test-backed table: `Setting::fields() -> &[WireKey]`, `Setting::spec() -> FieldSpec`. (2) Every one of the 52 `OpParams` keys maps to exactly one Setting, or is marked `project_owned` (`surf`, `tab_pts`, `piece`, `pause`, `preset`, `layers`) or `derived` (`d_man`). (3) Derive `changes::SETTINGS` labels/`Val` and `multiop::Field::applies` from the table; record the current mismatches as characterization tests first. (4) Characterize the inactive-value behaviours on kind changes and duplicate operations. | schema test: every serde key is covered; `op_card_rows.json` unchanged; goldens byte-identical |
| **7b. Pilot: Draw** (then Drill) | `ResolvedOp { id, common: CommonSettings, kind: KindSettings }`, built by `resolve(&OpParams, &OpTools, &OpEnv) -> Result<ResolvedOp, Vec<Diag>>` in core (a new `src/opsettings.rs`, or next to `opkind`). `KindSettings::Draw(DrawSettings { lift, hatch: Option<HatchSettings>, join, repeat, dwell })` holds **effective** values; the user-authored `Option`s stay in `OpParams`. `draw.rs` reads only `ResolvedOp`. Then Drill: `KindSettings::Drill(DrillSettings { peck })` plus `CommonCutSettings`, so `prepare_cut` takes the common struct. | Draw/Drill goldens byte-identical; a source check that `draw.rs`/`drill.rs` read no `o.p.`; preset/new-op/round-trip tests; resolve-once proven |
| **7c. Port the other kinds** | Profile+Pocket (shared `WallSettings`: corners, w_leave, f_pass, helix, cslow; tabs only for profiles; clearing only for Pocket). Then VCarve (coordinate with #95 follow-ups), Inlay/Plug, Relief/Photo, Flute. The tool-role resolver moves here (`ToolRoles { main, second: Role, detail }`) and replaces `second_tool`/`detail_tool`/`flat_mill` plus the cache-key tool tuple. **Cache key** = hash of `ResolvedOp`, which lands on #98's `OpInput` (replace `params: OpParams` at `input.rs:229`). Inactive fields then stop invalidating; that is a perf-only change, no output change. | per family PR: full goldens; cached = uncached; ID-invariant manual-tab key kept (`cache.rs:419`) |
| **7d. Form reuse** | Shared renderer for `FieldKind` controls in `gui/src/panels/project/cards/`; `multiopui` uses the same specs and `opkind::range` (drop the literal 0.01–1000, route `d_man` through `on_change`). The setters `set(Setting, value) -> Result<Change, FieldError>` live in core and also feed the CLI/R6 when that comes. Post property forms adapt to the same controls (the post validator stays authoritative). | card rows fixture unchanged; screenshots; multi-edit tests |
| **7e. Decision gate** (maintainer) | Keep the flat store forever, or switch to `{common, payload: tagged, retained}`. Write-backs to remove before or at 7e: the relief-depth write in `operations.rs:587`, `d_man` on non-reliefs, and inheritance through `add_operation` (is cross-kind inheritance intended?). | written decision; no silent loss of inactive values |

**Done (Ext 7a).** `src/opkind/fields.rs` holds `WIRE_KEYS` (the 52 keys, classed as kind, setting, project-owned or derived), `Setting::fields() -> &[WireKey]` and `Setting::spec(kind) -> Result<FieldSpec, NoSpec>`, built from `range`, `default`, `label` and `tip`; nothing reads them outside tests yet. Differences from the deliverable above: `spec` takes the kind (limits and defaults depend on it), and 29 settings have no `FieldSpec` yet because `FieldKind` has no percent or seconds and `DefaultValue` cannot follow the depth or a tool (`NoSpec`; adding them touches the GUI renderer, so 7d does it). Four keys belong to several settings (`helixA`, `hatch`, `piece`, `flute`). Deriving `changes::SETTINGS` and `multiop::Field::applies` from the table changes the history's words and the multi-operation card, so it waits for 7d. `tests/arch_settings_keys.rs` pins the current mismatches, the `on_change` follow-ups and the keys a new operation of each kind inherits (M13). `tests/arch_settings_literals.rs` pins the strategies' fallbacks and clamps on the G-code.

**Done (Ext 7b).** `src/opsettings.rs` holds `resolve(&OpParams, &OpTools, &OpEnv) -> Result<ResolvedOp, Vec<Diag>>`; `toolpath::input::resolve` calls it once per operation into `OpInput::op`, and `toolpath::settings_checks::settings_are_resolved_once` keeps it the only caller. `draw.rs` and `drill.rs` read their settings only through `OpInput::resolved()` (`toolpath::settings_checks::ported_strategies_read_only_resolved_settings` refuses `o.p.`, `params`, `OpParams`, `input.tools` and `input.env` there), and `prepare_cut` reads the tool (custom feeds applied and held), heights and pass depth of every cutting kind from `CommonCutSettings`. Differences from the deliverable above, for 7c to build on:

- `ResolvedOp` has no `id`: `resolve` gets no id, and the id must not reach a cache key. `OpInput.k` stays the operation's index.
- `ResolvedOp` is not serialized into the prepare key (`#[serde(skip)]`): it is a function of `params`, `tools` and `env`, which are. 7c makes the key the hash of `ResolvedOp` once `params` leaves `OpInput`.
- The peck is `CommonCutSettings::pass` (`prepare_cut` turns every cutting kind's pass depth into its passes), so `DrillSettings` holds only `hop`, the lift between holes.
- `CommonSettings` holds only what means the same for every kind (`depth`, `air`, `pause`); the air-cut height `z0` and safe height are in `DrawSettings` and `CommonCutSettings` because Relief, Photo and Flute lift by a different depth.
- The checks of the tool (no tool, a pen in a cut or not a pen in Draw, speeds, a non-positive tool, depth or feed) are `Diag`s with the old messages. The strategy reports the first after its shape checks, so an operation without shapes is still a note. The pass-count refusal stays in `prepare_cut` (it depends on the V-carve's tool geometry).
- The cutting kinds not ported yet resolve to `KindSettings::Cut(CommonCutSettings)`, and Relief, Photo and Flute to `Unported`. `prepare_cut` still reads the wall, tab, helix, clearing and V-carve fields from `OpInput::params` for them; 7c moves those into `WallSettings` and the other kind structs.

Retain authored optional values separately from defaults and effective machine-limited values. Characterize cross-kind inheritance, role selection and field coverage before changing any behaviour. Recheck the field matrix against src/opkind.rs and tests/data/op_card_rows.json.

## R2.4 persistence

Follow [centralized import](../legacy.md). Extend the existing matrix in place. All supported translations run once at import. Keep name translation in src/legacy.rs. The following fixture and slice definitions use inventory labels from #99, defined in [inventory codes](#inventory-codes). Check existing tests/arch_persistence.rs before adding missing coverage. Preserve subsequent fixes above as regression tests. Historical line numbers are hints only.

### Characterization gaps: tests to add (must pass on current main without code changes)

Already covered by `tests/arch_persistence.rs`: round trip and byte-idempotent save for every checked-in
project, unknown keys dropped, `op` wire forms, dangling repair, air on load, job dialect → machine without post, save does not normalize,
old fixtures unconverted. Check this matrix for remaining coverage gaps.

| # | fixture / input | assertion |
|---|---|---|
| G1 | **New fixture** `tests/fixtures/old-project/air_cut_job.project.json` (outside_holes with `job.air:true`; do not edit tests/data) | (a) `load_project` → all `ops[].p.air`, `job.air==false`. (b) `generate` G-code == G-code of the same project with per-op air set by hand (pins C01 `sz_init`; **if it differs, record it, do not fix**). (c) save→load keeps per-op air. (d) CLI `patio-gcode` exit 0, max Z ≥ safe+10 on cutting moves. (e) a GUI test: open → `doc.data().ops` all air, not dirty, or dirty as observed. |
| G2 | Old positional tabs | Preserve evenly spaced fallback after save/reload and check the warning on import (arch_persistence). |
| G3 | an inline op with `"type"` missing | P12 is decided (refused) and pinned by `arch_persistence::an_operation_without_a_type_refuses_the_file_and_names_it`; a fixture is no longer needed. |
| G4 | an inline loop with `"ops":[1,2]` (alias) | Loads like `"op":[1,2]` and saves as `"op"` (pins the alias before any removal decision). |
| G5 | outside_holes with `"v":99` and `"v":0` | Both load (pins "no version policy", P11). |
| G6 | GUI save with secondary or rest tools | Both tool2 and rest must remain in data.tools after pruning (#100). |
| G7 | rack_two_tools-v0.7.6 through **recovery** (`Snapshot` with that project embedded) | Restore keeps `post:"mach"`; `old_machine_note` is Some after `Action::Recover`. |
| G8 | tx35_two_tools.project.json | load→save→load: `machine.post_package.hash == package_hash(files)` and is unchanged; CLI output bytes are identical before and after the round trip (snapshot portability). |
| G9 | Invalid preset in settings.json | Check warning and preserved unreadable file before fallback. |
| G10 | Malformed tool-libraries.json | Check fallback and retained original. Exercise rename/copy failure as well. |
| G11 | a `.patiobackup` whose `machines/index.json` has `v:1` | Refused (backup.rs:254), while `Store::load` accepts the same index (M06). |
| G12 | every tests/data project: `load_project(text)` vs `Document::new(load_project(text))` | Equal data (P19: the double normalize is a no-op on loaded data). |
| G13 | outside_holes with an op `"type": 5` (non-string) | Error text is `Operation 1 has an unknown type "5".` (opkind.rs:208). |

### Inventory codes

Labels from the persistence inventory (#99) that the slices use. Line numbers are hints; check the code.

| Code | Meaning |
|---|---|
| HIST | A rule that exists only to read historical files. Each one moves into `persistence::compat` with a `compat(L-xx)` marker and a row in [legacy.md](../legacy.md). |
| P04 | Air cut: when `job.air` is true at load, every operation gets `p.air = true`, then `job.air = false` (`src/lib.rs`). Safety: losing it makes an old air-cut project cut stock. |
| P05 | A file with no `data.machine` whose raw `job` has `post` or `numbered` gets a machine without a post, so it fails closed at export and is never read as GRBL. Done by an extra raw parse. |
| P11 | No version policy: the project `v` field is passed through and never checked. |
| P12 | An operation with a missing `type` used to become Profile outside; it is now refused (see G3). |
| P19 | `Document::new` repeats `ids::normalize` and `repair_refs` that load already ran. |
| C01 | CAM, the summary and the setup sheet still read `job.air` after load has cleared it (toolpath `sz_init`, strategies, cache key, `summary.rs`, `setupsheet.rs`). Removing those reads is slice 8.4. |
| M06 | Machine index versions disagree: `Store::load` accepts any `v`, a backup restore requires `v == 2`. Not decision M6 above. |

---

### Implementation slices (Ext 8)

| slice | goal | files | steps | tests | gate | must NOT do |
|---|---|---|---|---|---|---|
| **8.0 Inventory + characterization** | Pin behaviour before moving anything | `docs/legacy.md`, tests G1-G13 (extend arch_persistence.rs) | Add fixture G1 under tests/fixtures/old-project with a README row. Write the tests. Record surprising results as `// characterization:` comments. | G1-G13 | all pass on unchanged main; no golden diff | change production code; edit tests/data or tx35 |
| **8.1 Load report (diagnostics into the loader)** | One place produces the old-shape notes | src/lib.rs, new `src/persistence/{mod,compat}.rs` (or `project_format`), callers gui/src/app/files.rs:16, patio-gcode.rs:64 | Add `pub fn load_project_with_report(json) -> Result<(ProjectFile, Vec<Note>), String>`. Keep `load_project` as `.map(|r| r.0)`. Move `old_tab_note` detection into compat (keep `machines::old_tab_note` as a re-export or delegate). `old_machine_note` stays a data query (it is valid on saved data). | the existing ids.rs:259 and files.rs:765 unchanged; new: report contains the tab note | identical CLI stderr and GUI banner text | add a second public loader that skips migrations; change note wording |
| **8.2 Compat module** | Isolate HIST rules with markers | src/lib.rs:83-104 → `persistence/compat.rs` | Move air (P04) and dialect detection (P05) verbatim. Replace the second raw parse with a raw `serde_json::Value` probe (or a wire `JobDto` with optional `post`/`numbered`), done once. Tag each rule `// compat(L-xx): see docs/legacy.md`. | G1, machines/mod.rs:518, cli.rs:254, air.rs | goldens byte-identical; the same errors | convert old machines; set any `post`; add a `legacy` feature |
| **8.3 Current-format validate stage** | One normalizer | `persistence/mod.rs`, `src/document/mod.rs` | `validate_and_normalize(&mut ProjectData)` = `ids::normalize` + `repair_refs` in that order. `Document::new` calls it, or asserts that it was already applied (debug). Preserve missing-type refusal and decide version policy with the maintainer, and record the decisions in legacy.md. | G3, G5, G12, tests/ids.rs | no behaviour change unless a decision is approved | reorder normalize and repair; silently refuse files that load today |
| **8.4 Remove the `job.air` leak** | CAM never sees the historical flag | toolpath/** (check open PRs touching `src/toolpath/` first), summary.rs:264, setupsheet.rs:187 | After 8.2 guarantees `job.air==false` post-load, delete the reads (C01), or keep `Job.air` only in the wire DTO. Needs the G1(b) result first: if the G-code differs, decide which is correct. | G1, golden, cache tests | goldens identical | touch toolpath while another open PR edits it; change saved bytes (`"air":false` is always written: Job.air has no skip, model.rs:376) |
| **8.5 Save adapter in core** | The save transform belongs to core | gui/src/app/files.rs:603-610 → `persistence::to_wire(&ProjectFile, path_stem)` | Move the name-from-stem and tool pruning to core. Keep secondary and rest tools (#100). | G6, files.rs tests | save bytes identical to the baseline | change the format; prune more |
| **8.6 Config protection** | Regression coverage (#99, M12) | src/persist.rs, gui/src/prefs.rs, gui/src/toolmgr.rs | Preserve read_config set-aside and warning. If neither rename nor copy works, report the risk of replacement. | G9, G10 | no change to valid files | silently overwrite |
| **8.7 Dead code + markers lint** | Clean up | machines/mod.rs:34-46, model.rs:825, `tests/legacy_markers.rs` | Remove the `Machines` serde derive and `v` if the compiler agrees. Decide the `ops` alias (G4). Add a test that every `compat(L-xx)` marker matches a row in docs/legacy.md and the reverse. | new lint test | clippy + tests | remove the `op` scalar form (current) |

## Roadmap and gates

| Step | Gate |
|---|---|
| R2.0 (done, #99) | Audited field/ID/format/setting inventory; fixed fixture expectations |
| R2.1a–c | ID pilot and stable ID/expansion/undo tests |
| R2.1d | Enum/role pilot, exact wire round trip and coordinate tests |
| R2.2 | Named geometry interfaces, no precision or allocation regression |
| Ext 7a–7b | One typed strategy pilot and metadata/form agreement |
| Ext 7c–7d | Per-kind migrations; cache and golden equality |
| Ext 8 | Persistence slices landed; fixture and malformed input tests |
| closeout | Full program gates; remove obsolete transitional adapters |

Before changing a shared signature, check open PRs that touch its callers and list them in the [work contract](../engineering/development.md#work-contract). Prefer separate PRs for IDs, enum types, geometry wrappers and typed payloads. Types that cannot show a concrete invariant or readability benefit are out of scope. Compare cached/uncached results, operation membership, source mapping, machine safety and full CLI outputs at each integration. No goldens changed for type refactors. Completion requires actual integration into consumers, not types that are declared and never used.
