# Domain and application contracts

## R2.1b-core first

Start from tests/arch_ids.rs and trace the shared namespace through src/ids.rs, model.rs, parts.rs, expand.rs and selection.rs. Introduce a transparent u64 ObjectId for real shapes, Part definitions, Part shapes, instances and references. Keep Document.sel raw at the GUI boundary until the [editing pilot](editing.md). Keep synthetic expansion IDs out of saved and selected state. Exercise malformed, duplicate and high IDs, reorder, undo/redo, Part tabs and instance repair. Preserve allocation order, expansion hash, scalar and array memberships, zero semantics and deduplication. Run arch_ tests, shared_geometry, parts, pinned history and operation key tests, fixture round trips and the full [gate](../engineering/testing-and-performance.md). No golden drift or unrelated fixes.

## Owners and order

This table controls sequencing across [editing](editing.md), [CAM](cam.md) and [automation](automation.md). Ext numbers denote slices within these plans. Serialize edits to model/ids, document/history and the toolpath root within each respective area. Parallel work needs disjoint files and stable interfaces. Rebase and repeat the integration gate after shared contract changes. #98 is integrated.

| Phase | Authority | Needs (contracts) | Slices | Files / ownership | Parallel restrictions | Acceptance | Merge after |
|---|---|---|---|---|---|---|---|
| **R2.1b-core** `ObjectId` | R2.1 | R2.1a | one PR | `ids.rs`, `model.rs` id fields, `parts.rs`, `expand.rs` (`ShapeRef`), `selection.rs` internals; `Document.sel` stays `u64` | serial over `model.rs` | as R2.1a, plus `arch_ids` | R2.1a |
| **R2.1b-sel** typed selection | R2.1, R3 | R2.1b-core, Ext 2a | inside Ext 2a | `document.rs`, about 490 GUI call lines | with Ext 2a only | GUI history and selection tests | Ext 2a |
| **R2.1c** `SyntheticId` | R2.1 | R2.1b-core | one PR | `expand.rs`, canvas render picking | no toolpath edits; #98's expansion use is read-only | no synthetic id persisted or selected (R2.0 G9) | R2.1b-core |
| **R2.1d** `ToolRole` + `dir`/`zr`/`zm`/tool-shape enums | R2.1 (part 2) | M6, K7 | role PR, then an enums PR | neutral `src/role.rs` or `model.rs`; `moves.rs`, `checks.rs`, `sim.rs`, `summary.rs`; strategies only with the R4 owner after #98 | `replay.rs` keeps its own copy (independence) | every mode tested; F10 fixed only with approval; goldens unchanged | #98 (for the strategy hunks) |
| **R2.2** geometry vocabulary | R2 spec R2.2 | R2.1b-core | small PRs | `clip`, `shapes`, `parts`, one `S = 1000.0` constant | not with toolpath-followup 5 | no precision or allocation regression | R2.1b-core |
| **Ext 1a** edit vocabulary + atomic apply | extensible §4.1, phase 1a; contract in R3.0 §5 with K2 | R2.1a, R2.1b-core | one PR | new `src/document/edit.rs` (`document.rs` → `src/document/mod.rs`) | no production `History` change; no other `document.rs` work | H1 (every change inverts, rollback, invalid ids or positions, no-op) | R2.1b-core |
| **Ext 1b** journal, footprints, scoped undo, budget | extensible 1b | Ext 1a, M1 | one PR | `src/history/` (new journal module beside today's `History`) | serial | H2 (seeded sequences), conflict and refusal tests, memory accounting vs §2 of the baseline log | Ext 1a |
| **Ext 1c** gestures + saved identity + syncs | extensible 1c | Ext 1b, M4 | one PR | `src/document/` | serial | H3 | Ext 1b |
| **Ext 2a** storage swap, private delta adapter, pilot P1–P5 | extensible 2a; R3.0 §5.4, §6 (K8) | Ext 1c, M7 | adapter PR, then pilot PR | `src/history.rs`, `src/document/`, new `src/commands.rs`, `gui/src/app/{edit,actions}.rs`, `gui/src/exportui.rs`, `gui/src/canvas/interact.rs` | exclusive on document, history and the GUI app root | every existing history test plus `arch_history` (re-pinned only with decisions); first GUI screenshots | Ext 1c |
| **Ext 2b / 2c / 2d** | extensible 2b–2d; R3.0 §6 order | Ext 2a | operations and the side-panel mega-closure (F19), then tools/layers/arrays/Parts, generators/imports/presets, gestures, perf | as in R3.0 §6 | one family per PR | adapter call count shrinks to 0; §4.4 budget or an approved revision | in order |
| **R3.2a** application commands | R3 spec R3.2; R3.0 §7 (K13) | Ext 2a | one PR | `src/commands.rs`, CLI adoption optional | | GUI and headless equivalence for P1–P5 | Ext 2a |
| **R3.2b** generate/export requests with revision | R3.2 | #98, R3.2a | one PR | `gui/src/app/{generate,files}.rs`, core request types | not while R4 is in the pipeline | stale completion and export refused; `edit_snapshot` shared | #98 |
| **Ext 3** `FieldKind`/renderer + tool registry, Offset pilot | extensible 3 (K5) | Ext 2 (the tool commits through `apply`) | one PR | `src/settings.rs`, `src/tools.rs`, GUI renderer | no card changes at the same time as 7d | E1, E2 | Ext 2c |
| **Ext 4 / 5 / 6** | extensible 4–6 (K12) | Ext 3 (and Ext 2 for 5) | per the spec | per the spec | 5 removes the `refit_fingers` frame hook (F20); 4 moves GUI-side geometry into core (F21) | E3, G1, I1 | in order |
| **Ext 7a** settings audit as tests | extensible 7a = R2.3 (K4, K6) | none (tests and metadata only) | one PR | `src/opkind.rs` (`Setting::fields`, `spec`), tests | serial with other `opkind.rs` edits | every serde key covered; mismatches in F16 pinned | `main` |
| **Ext 7b–7d** `ResolvedOp`, pilot Draw then Drill, other kinds, forms | extensible 7b–7d = R2.3 | #98 merged, 7a, R2.1d (roles) for 7c; Ext 3 for 7d | per family | new `src/opsettings.rs`; strategy leaves with the R4 owner; `OpInput.params` → `ResolvedOp` | one kind family per PR; V-carve with the V-carve owner | goldens byte-identical, cached = uncached, no strategy reads `o.p.` | #98 |
| **Ext 7e** storage decision | M15 | 7c | decision record | — | — | written decision | 7c |
| **Ext 8.0–8.7** persistence boundary | extensible 8 = R2.4; slices in the persistence inventory §6 (K10, K11) | 8.0: none; 8.3: M10, M11, M14; 8.4: #98 + 8.2; 8.5: M8 separately; 8.6: M12 | as listed | `src/persistence/{mod,compat}.rs`, `src/lib.rs`, `docs/legacy.md` | 8.4 touches toolpath (R4 owner) | L1; goldens and TX-35 untouched | 8.0 any time |
| **Ext 9** `patio-verify` | extensible 9 = R3.4 (K12) | neutral types out of `model` (`Units`, `Event`, `Xyz`, `Move`, `Motion`), `ReplayContext` | 9a–9c | `crates/`, `tests/independence.rs` → metadata check | no overlap with R5 `replay`/`verify` edits (#96) | C1 | after #96 |
| **R4** | rust-cam-modernization | #98; `ResolvedOp` per kind from 7b | per its spec | `src/toolpath/**` | exclusive toolpath lane | per its spec | #98 |
| **R6** | rust-automation | R3.2a/b, R4 diagnostics | per its spec | | | | R3.2b |

## Binding design constraints

These decisions govern future work. Earlier proposals for separate aliases, a second settings vocabulary, parallel history stores and immediate tagged storage are superseded.

| # | Decision | Reconciles |
|---|---|---|
| K1 | **One name per id family: `ObjectId`** (shapes, Parts, Part shapes, instances share one namespace), `OperationId`, `LayerId`, plus a separate `SyntheticId` for expansion. Extensible §4.1's `ShapeId` means `ObjectId`. | R2.1 vs extensible §4.1 |
| K2 | **The journal uses the R2.1 newtypes, not aliases.** R3.0 §5.1 sketches `pub type OpId = i64` aliases; those are dropped. The edit engine (extensible 1a) starts after R2.1a (`OperationId`, `LayerId`) and R2.1b-core (the `ObjectId` type and model fields, with `Document.sel` still `BTreeSet<u64>`). Typed selection (R2.1b-sel) is done with writer migration 2a. | R3.0 §5.1 vs R2.0 §8 |
| K3 | Ids keep their integer widths and wire forms: `i64` for operations and layers, `u64` for objects, through `#[serde(transparent)]`. JSON, history fingerprints and cache-key bytes stay identical. Wire 0 = absence is mapped at the serde adapter (`Option<OperationId>`). `LayerId::FIRST` (0) is a real layer. | R2.0 §8 |
| K4 | **The flat `OpParams` stays the single persisted and editable store.** It already preserves inactive values, which is what extensible §5.2's "draft" asks for. Typed payloads come in as a validated `ResolvedOp` view, built once per generation input, which replaces `params: OpParams` inside #98's `OpInput`. Changing the stored representation is gate 7e, a maintainer decision. | R2.3 vs extensible §5.2 |
| K5 | **One settings vocabulary:** `FieldSpec` is `Setting::spec()`, and `Setting` is the operation field key. Tool parameters (phase 3) use the same `FieldKind` and renderer with their own keys. Phase 3 lands `FieldKind` and the renderer (Offset pilot); 7d reuses them. | extensible §5.1 vs `opkind` |
| K6 | **Typed-payload pilot: Draw, then Drill.** Draw owns 5 exclusive fields and skips `prepare_cut`. Drill forces `CommonCutSettings`. The R2.3 spec's example "Drill or Profile" is narrowed to this. | R2.3 vs extensible 7a |
| K7 | **The tool-role mapping moves into 7c** as `ToolRoles`, replacing `second_tool`/`detail_tool`/`flat_mill` and the cache-key tuple. The neutral `ToolRole` enum (R2.1d) comes first, in `model` or a new neutral module, never under `toolpath`. | R2.1 vs R2.3 vs R4 |
| K8 | **One history system throughout.** Phase 1 builds the engine headless with production `History` untouched. Phase 2a swaps storage to journal entries, and `Document::edit`/`edit_continuous` become the *private* delta adapter: the transient `before` clone is diffed into `Vec<Change>`, and only the inverse is retained. There is no public `edit_raw`; the adapter call sites shrink under a lint to 0 by the end of phase 2. | extensible §4.1 vs R3.1 |
| K9 | **Saved state becomes a content identity** (`part_fingerprints` at save/open), introduced in phase 1c. It changes behaviour, so it is gated on decision M4. Until then, the flag semantics are pinned. | extensible §4.2 vs today |
| K10 | **Target load pipeline:** decode → identify (sniff today, a version policy later) → migrate supported historical shapes (`persistence::compat`, every rule tagged `compat(L-xx)`) → `validate_and_normalize` (`ids::normalize` then `repair_refs`, in that order) → domain. Save goes through a core `to_wire` (name from the file stem, tool pruning moved out of the GUI) and the existing `persist::write_atomic`. There is one public loader, and `load_project` keeps its signature. | R2.4 vs extensible §8 |
| K11 | **What counts as legacy.** These are current format, not legacy: the scalar/array `op` encoding, id normalization, reference repair, optional-field defaults, `.patiocnc`/`.json` names. These are the only historical rules: air-cut (L-01), the dialect machine copy (L-02), unreferenced posts (L-03), old positional tabs (L-04), `machines.json` (L-05), the `ops` alias (L-07, under review), workspace keys (L-15), and the tool `sys` fill (L-17). | persistence §1 |
| K12 | **One owner per registry, and R3.3 adds only integration:** tool and canvas registries (extensible 3–4), generators (5), importers and checks (6), and the `patio-verify` crate (9). The verifier extraction first needs neutral `Units`/`Event`/`Xyz`/`Move`/`Motion` types and a caller-built `ReplayContext`. A metadata graph check must replace the direct-path-only `tests/independence.rs`. | R3.3 vs extensible 3–6, 9 |
| K13 | **Application API (R3.2):** typed free functions in a core `src/commands.rs` over `&mut Document`, returning `Outcome { value, changed, revision }`, plus core `GenerateRequest`/`ExportRequest` carrying the revision and an `Arc` snapshot. `ACTIONS` stays the only GUI action and shortcut source, and `Job<T>` stays GUI-side. No event bus, no dependency injection, no plugin runtime. | R3.2 |
| K14 | **Narrow read views, one resolution layer.** #98's `toolpath::input` is the CAM resolution layer. The non-CAM readers (`sim`, `summary`, `setupsheet`, `split`, `checks`) get borrowed projections in core (stock zero, `ToolRoles`, operation shapes, `machine_of` moved to `machines`) that `input::resolve` also calls. Rejected: a copying `ProjectView` struct, a second resolved-settings type beside `OpInput`, and any CAM view used by the verifier or replay. | R2.0 §9 vs #98 |

## Decisions still needed

Recommendations require approval. Already covered by arch_history, arch_settings, arch_ids and arch_persistence are scoped conflict refusal (M1), counter and layer repairs (M3), invalid operation IDs (M5), positional tabs (M9), Part references (M10) and missing operation type (M11). Preserve these behaviours. #100 fixed tool retention (M8).

| # | Decision | Recommendation | Blocks |
|---|---|---|---|
| M2 | Should Esc cancel a canvas drag (restore the pre-drag state, no history step)? | yes, as a named UX change in 2c | extensible 2c only |
| M4 | Dirty by content identity, so undoing back to the saved data counts as clean (F18) | yes | extensible 1c |
| M6 | String modes as enums: preserve unknown strings verbatim on re-save, or canonicalize them | preserve (no wire change) | R2.1d |
| M7 | Should `edit` prune the selection the way undo does? | yes | extensible 2a |
| M12 | F9: keep an unparsable config file aside and warn, instead of overwriting it | yes | slice 8.6 |
| M13 | F13: should `add_operation` stop inheriting cross-kind settings? | stop for kind-exclusive fields | 7a characterization, then 7b |
| M14 | Project version policy (`v`): refuse newer files, or keep reading them | refuse newer, read older per the compat list | slice 8.3 |
| M15 | Gate 7e: keep the flat `OpParams` store, or move to a tagged payload | decide after 7c, on evidence | 7e |

## Subsequent domain changes

Introduce newtypes with appropriate `Copy`, `Eq`, `Ord`, `Hash`, serde transparent encoding and conversion/access methods at wire boundaries. Follow the `OperationId` and `LayerId` pilot; keep sentinel meaning explicit at conversion. Shapes, Parts, Part shapes and instances share one ID namespace, so use a shared `ObjectId` plus typed resolved references where needed, not independent allocators. Synthetic IDs must remain separate from persisted IDs; enforce the existing reserved range and normalization policy. Preserve stable selection and cache identity. Avoid types with public raw constructors where invariants are required; do not make zero invalid at a boundary that deliberately represents absence. Migrate one subsystem at a time; compile errors should guide updates. Test scalar/array membership, duplicate/zero normalization, undo, copying, expansion provenance, layer operation assignments and stable keys. Do not retain duplicate ID fields.

Replace string modes with enums or validated domain values for cut direction, stock XY/Z reference, tool shape and other closed vocabularies. Do not assume a closed enum for user-extensible values such as tool/post names. `ToolRole` should replace numeric 0/1/2 internally, preserving compact representation and emitted behavior. Unknown values must follow the documented current policy or an explicitly approved stricter boundary, not silently choose a different machining mode. Keep wire strings exactly as supported. Introduce canonical stock-origin/coordinate helpers used by GUI and CAM only where semantics match; verifier continues independently. Test every mode, metric/imperial conversion and edge cases.

## R2.2 — Geometry vocabulary, not a second geometry kernel

Establish named point/vector/bounds/transform types or small wrappers where they prevent frame/unit mistakes. Specify stock-space millimetres, part-local millimetres, screen pixels, machine/work offsets, and integer polygon coordinates (1/1000 mm). Keep existing robust integer boolean engine and representation initially; provide allocation-free point iteration where appropriate, plus checked conversions and explicit rounding policies. Validate finite/range constraints before conversion; preserve existing tolerance/rounding of valid inputs. Use `BoundingBox` fields instead of magic indexes at selected interfaces. Do not wrap all f64 values or add a new geometry authority. Curve-preserving geometry remains `toolpath-architecture-followup` phases 5–8. Tests: transform inverse, mirror/winding and tabs, degenerate/empty geometry, invalid values, integer overflow limits, expansion equivalence and exact goldens.

## R2.3 settings and resolved operations

Resolution: **the flat `OpParams` stays the single persisted and editable store.** It already *is* the "preserved inactive-field draft" that §5.2 asks for. Typed payloads come in as **validated resolved views** consumed by strategies, the cache key, `multiop` and `changes`. Changing the stored representation becomes a separate maintainer decision gate (7e), taken on evidence.

| slice | deliverable | gate |
|---|---|---|
| **7a. Inventory and metadata** | (1) Commit the §1.1 matrix as a test-backed table: `Setting::fields() -> &[WireKey]`, `Setting::spec() -> FieldSpec` (§2.3). (2) Every one of the 52 `OpParams` keys maps to exactly one Setting, or is marked `project_owned` (`surf`, `tab_pts`, `piece`, `pause`, `preset`, `layers`) or `derived` (`d_man`). (3) Derive `changes::SETTINGS` labels/`Val` and `multiop::Field::applies` from the table; record the current mismatches as characterization tests first. (4) Characterize the inactive-value behaviours of §1.2. | schema test: every serde key is covered; `op_card_rows.json` unchanged; goldens byte-identical |
| **7b. Pilot: Draw** (then Drill) | `ResolvedOp { id, common: CommonSettings, kind: KindSettings }`, built by `resolve(&OpParams, &OpTools, &OpEnv) -> Result<ResolvedOp, Vec<Diag>>` in core (a new `src/opsettings.rs`, or next to `opkind`). `KindSettings::Draw(DrawSettings { lift, hatch: Option<HatchSettings>, join, repeat, dwell })` holds **effective** values; the user-authored `Option`s stay in `OpParams`. `draw.rs` reads only `ResolvedOp`. Then Drill: `KindSettings::Drill(DrillSettings { peck })` plus `CommonCutSettings`, so `prepare_cut` takes the common struct. | Draw/Drill goldens byte-identical; a source check that `draw.rs`/`drill.rs` read no `o.p.`; preset/new-op/round-trip tests; resolve-once proven |
| **7c. Port the other kinds** | Profile+Pocket (shared `WallSettings`: corners, w_leave, f_pass, helix, cslow; tabs only for profiles; clearing only for Pocket). Then VCarve (coordinate with #95 follow-ups), Inlay/Plug, Relief/Photo, Flute. The tool-role resolver moves here (`ToolRoles { main, second: Role, detail }`) and replaces `second_tool`/`detail_tool`/`flat_mill` plus the cache-key tool tuple. **Cache key** = hash of `ResolvedOp`, which lands on #87's `OpInput` (replace `params: OpParams` at `input.rs:229`). Inactive fields then stop invalidating; that is a perf-only change, no output change. | per family PR: full goldens; cached = uncached; ID-invariant manual-tab key kept (`cache.rs:419`) |
| **7d. Form reuse** | Shared renderer for `FieldKind` controls in `gui/src/panels/project/cards/`; `multiopui` uses the same specs and `opkind::range` (drop the literal 0.01–1000, route `d_man` through `on_change`). The setters `set(Setting, value) -> Result<Change, FieldError>` live in core and also feed the CLI/R6 when that comes. Post property forms adapt to the same controls (the post validator stays authoritative). | card rows fixture unchanged; screenshots; multi-edit tests |
| **7e. Decision gate** (maintainer) | Keep the flat store forever, or switch to `{common, payload: tagged, retained}`. Write-backs to remove before or at 7e: the relief-depth write in `operations.rs:587`, `d_man` on non-reliefs, and inheritance through `add_operation` (is cross-kind inheritance intended?). | written decision; no silent loss of inactive values |

Retain authored optional values separately from defaults and effective machine-limited values. Characterize cross-kind inheritance, role selection and field coverage before changing any behaviour. Recheck the field matrix against src/opkind.rs and tests/data/op_card_rows.json.

## R2.4 persistence

Follow [centralized import](../legacy.md). Extend the existing matrix in place. All supported translations run once at import. Keep name translation in src/legacy.rs. The following fixture and slice definitions use inventory labels from #99. Check existing tests/arch_persistence.rs before adding missing coverage. Preserve subsequent fixes above as regression tests. Historical line numbers are hints only.

### 5b. Gaps: tests to add (characterization; must pass on current main without code changes)

Already covered by `tests/arch_persistence.rs`: round trip and byte-idempotent save for every checked-in
project, unknown keys dropped, `op` wire forms, dangling repair, air on load, job dialect → machine without post, save does not normalize,
old fixtures unconverted. **Still missing:**

| # | fixture / input | assertion |
|---|---|---|
| G1 | **New fixture** `tests/fixtures/old-project/air_cut_job.project.json` (outside_holes with `job.air:true`; do not edit tests/data) | (a) `load_project` → all `ops[].p.air`, `job.air==false`. (b) `generate` G-code == G-code of the same project with per-op air set by hand (pins C01 `sz_init`; **if it differs, record it, do not fix**). (c) save→load keeps per-op air. (d) CLI `patio-gcode` exit 0, max Z ≥ safe+10 on cutting moves. (e) a GUI test: open → `doc.data().ops` all air, not dirty, or dirty as observed. |
| G2 | old_tab_anchors.project.json | After load: `ops[0].p.tabs==true && tab_pts==Some([])`, and `generate` cuts **no tab lifts** (no moves at `-(depth-tabH)` on the profile). Then save→reload: `old_tab_note(saved)==None` (pins K1: the warning is lost after a save). |
| G3 | an inline op with `"type"` missing | P12 is decided (refused) and pinned by `arch_persistence::an_operation_without_a_type_refuses_the_file_and_names_it`; a fixture is no longer needed. |
| G4 | an inline loop with `"ops":[1,2]` (alias) | Loads like `"op":[1,2]` and saves as `"op"` (pins the alias before any removal decision). |
| G5 | outside_holes with `"v":99` and `"v":0` | Both load (pins "no version policy", P11). |
| G6 | a project whose op uses `tool2` (inlay or V-carve flat) or `rest`: GUI test via `App::save` to a temp path | Saved JSON `data.tools` lacks the second tool (**pins K2 as a characterization**; flip it when it is fixed with approval). CLI on the saved file: notes contain "not in the tool list". |
| G7 | rack_two_tools-v0.7.6 through **recovery** (`Snapshot` with that project embedded) | Restore keeps `post:"mach"`; `old_machine_note` is Some after `Action::Recover`. |
| G8 | tx35_two_tools.project.json | load→save→load: `machine.post_package.hash == package_hash(files)` and is unchanged; CLI output bytes are identical before and after the round trip (snapshot portability). |
| G9 | `settings.json` with one preset whose `params.type` is `"spiral"` | Characterize S02: `prefs::load()` returns the default (all settings lost). GUI crate, temp config dir. |
| G10 | `tool-libraries.json` with a missing `cur` | Characterize T02: `load_tool_libs()` gives the seed library; after `save_tool_libs` the file is overwritten. |
| G11 | a `.patiobackup` whose `machines/index.json` has `v:1` | Refused (backup.rs:254), while `Store::load` accepts the same index (M06). |
| G12 | every tests/data project: `load_project(text)` vs `Document::new(load_project(text))` | Equal data (P19: the double normalize is a no-op on loaded data). |
| G13 | outside_holes with an op `"type": 5` (non-string) | Error text is `Operation 1 has an unknown type "5".` (opkind.rs:208). |

---

## 6. Implementation-ready slices (R2.4 / extensible phase 8)

| slice | goal | files | steps | tests | gate | must NOT do |
|---|---|---|---|---|---|---|
| **8.0 Inventory + characterization** | Pin behaviour before moving anything | `docs/legacy.md` (coordinator), tests G1-G13 (extend arch_persistence.rs) | Add fixture G1 under tests/fixtures/old-project with a README row. Write the tests. Record surprising results as `// characterization:` comments. | G1-G13 | all pass on unchanged main; no golden diff | change production code; edit tests/data or tx35 |
| **8.1 Load report (diagnostics into the loader)** | One place produces the old-shape notes | src/lib.rs, new `src/persistence/{mod,compat}.rs` (or `project_format`), callers gui/src/app/files.rs:16, patio-gcode.rs:64 | Add `pub fn load_project_with_report(json) -> Result<(ProjectFile, Vec<Note>), String>`. Keep `load_project` as `.map(|r| r.0)`. Move `old_tab_note` detection into compat (keep `machines::old_tab_note` as a re-export or delegate). `old_machine_note` stays a data query (it is valid on saved data). | the existing ids.rs:259 and files.rs:765 unchanged; new: report contains the tab note | identical CLI stderr and GUI banner text | add a second public loader that skips migrations; change note wording |
| **8.2 Compat module** | Isolate HIST rules with markers | src/lib.rs:83-104 → `persistence/compat.rs` | Move air (P04) and dialect detection (P05) verbatim. Replace the second raw parse with a raw `serde_json::Value` probe (or a wire `JobDto` with optional `post`/`numbered`), done once. Tag each rule `// compat(L-xx): see docs/legacy.md`. | G1, machines/mod.rs:518, cli.rs:254, air.rs | goldens byte-identical; the same errors | convert old machines; set any `post`; add a `legacy` feature |
| **8.3 Current-format validate stage** | One normalizer | `persistence/mod.rs`, src/document.rs:63-65 | `validate_and_normalize(&mut ProjectData)` = `ids::normalize` + `repair_refs` in that order. `Document::new` calls it, or asserts that it was already applied (debug). Decide P12 (missing `type`) and P11 (version policy) with the maintainer, and record the decisions in legacy.md. | G3, G5, G12, tests/ids.rs | no behaviour change unless a decision is approved | reorder normalize and repair; silently refuse files that load today |
| **8.4 Remove the `job.air` leak** | CAM never sees the historical flag | toolpath/** (owner: R4/PR #98; coordinate), summary.rs:264, setupsheet.rs:187 | After 8.2 guarantees `job.air==false` post-load, delete the reads (C01), or keep `Job.air` only in the wire DTO. Needs the G1(b) result first: if the G-code differs, decide which is correct. | G1, golden, cache tests | goldens identical | touch toolpath without the R4 owner; change saved bytes (`"air":false` is always written: Job.air has no skip, model.rs:376) |
| **8.5 Save adapter in core** | The save transform belongs to core | gui/src/app/files.rs:603-610 → `persistence::to_wire(&ProjectFile, path_stem)` | Move the name-from-stem and tool pruning to core. **Fix K2 (also keep `tool2`/`rest`) only in a separately approved PR**, because it changes saved bytes. | G6 (flipped after approval), files.rs tests | save bytes identical before the fix | change the format; prune more |
| **8.6 Config-file fail-open safety** | Stop silent overwrites | gui/src/prefs.rs:101, gui/src/toolmgr.rs:24, src/toollib.rs | On a parse error, keep the file aside (`settings.json.unreadable-<ts>`) and warn, instead of defaulting and overwriting; or decode presets one entry at a time. Requires approval (spec §8: no bulk rewrite of user files). | G9, G10 | no change to valid files | auto-convert; delete user files |
| **8.7 Dead code + markers lint** | Clean up | machines/mod.rs:34-46, model.rs:825, `tests/legacy_markers.rs` | Remove the `Machines` serde derive and `v` if the compiler agrees. Decide the `ops` alias (G4). Add a test that every `compat(L-xx)` marker matches a row in docs/legacy.md and the reverse. | new lint test | clippy + tests | remove the `op` scalar form (current) |

## Roadmap and gates

| Phase | Gate |
|---|---|
| 0 | Audited field/ID/format/setting inventory; fixed fixture expectations |
| 1a | ID pilot and stable ID/expansion/undo tests |
| 1b | Enum/role pilot, exact wire round trip and coordinate tests |
| 2 | Named geometry interfaces, no precision or allocation regression |
| 3a | One typed strategy pilot and metadata/form agreement |
| 3b | Per-kind migrations; cache and golden equality |
| 4 | Persistence owner phase landed; fixture and malformed input tests |
| 5 | Full program gates; remove obsolete transitional adapters |

Use R3/R4 owner agreement for every signature migration. Prefer separate PRs for IDs, enum types, geometry wrappers and typed payloads. Types that cannot show a concrete invariant or readability benefit are out of scope. Compare cached/uncached results, operation membership, source mapping, machine safety and full CLI outputs at each integration. No goldens changed for type refactors. Completion requires actual integration into consumers, not types that are declared and never used.
