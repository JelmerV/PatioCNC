# LightBurn-style layers, unified nested groups and canvas interaction

Approved design direction (maintainer decisions recorded 2026-12-18). Nothing here is implemented yet.

PatioCNC currently splits geometry grouping across three overlapping mechanisms — single-layer User Groups (`LoopData.ug`), multi-layer linked Parts (`PartDef`/`PartInstance`), and ungrouped vector import buckets (`ShapeGroup` in the *Imported* sidebar section) — while the Objects list nests shapes inside layer folders. That forces cross-layer grouping through a modal that moves shapes onto one layer, prevents adding loose shapes into a Part, blocks picking a Part surrounded by a loose closed outline, and leaves imported vectors in a separate sidebar bucket. In addition, top warning panels mount and unmount during edits, resizing the canvas vertically.

This plan unifies Groups, Parts and vector imports into **one multi-level nested Group concept** with optional linked copies, keeps **Layers** strictly as visual and operation tags (many-to-many with operations), makes clicking a layer select every shape on that layer regardless of group nesting, fixes global edge-first picking across shapes and groups, and eliminates canvas jumps from top warning banners.

## Approved decisions

| | Decision | Detail |
|---|---|---|
| G1 | **LightBurn-style layers + cross-layer `Ctrl+G`** | Layers are visual/operation tags, never structural containers. Grouping never moves shapes to another layer (`gui/src/groupask.rs` and the *Mixed layers* bucket are removed). |
| G2 | **Multi-level nested groups** | A group can contain loose shapes and nested child groups to arbitrary depth (capped at 64 for hostile-input safety). `Ctrl+G` wraps the selection in a new group; `Ctrl+Shift+G` peels off one level, keeping child groups intact. |
| G3 | **One container concept; linking is a copy action** | Groups and Parts merge into one concept ("Group"), backed by `PartDef` + `PartInstance`. An unlinked group has 1 instance; a linked group has 2+ instances (or a live array). `Ctrl+D` **always** creates an independent copy; a dedicated shortcut (`Ctrl+Shift+D`) creates a linked copy; `Ctrl+Shift+U` unlinks a copy. |
| G4 | **Imports land as multi-layer groups** | Importing an SVG or DXF wraps its shapes into a named cross-layer group (named after the file stem) with no separate *Imported* vector bucket. *Fit to stock* becomes a general selection action. Backdrop and 3D model stay as non-vector assets. |
| G5 | **Layer click selects individual shapes across groups** | Left-clicking a layer selects every visible shape on that layer — both loose shapes and shapes nested inside groups at any depth — so inspecting and assigning operations works consistently whether a shape is grouped or loose. |
| G6 | **Keep many-to-many layer ↔ operation links** | `OpParams.layers` stays many-to-many for now (an operation can cut multiple layers; a layer can be cut by multiple operations, e.g. Roughing + Finishing). Applying an operation to a layer cuts every shape on that layer regardless of group nesting (already true in `expand::for_cutting`). |
| G7 | **Selection within a closed loop (edge-only for unselected outlines)** | Picking an unselected shape or group/part requires touching an edge within `tol` across all visible loose shapes and nested groups/parts — clicking empty interior space inside an unselected closed outline never grabs that enclosing loop, so inner lines, inner Parts/Groups and box-selection drags starting inside an enclosing outline always work cleanly. Dragging the interior of an *already-selected* closed shape continues to move it. |
| G8 | **Non-jumping warning banners** | Toolpath regeneration never clears existing checks before the new check run finishes, and warning/message bars paint as non-resizing overlays pinned to the top edge of the canvas so moving shapes never shifts or resizes the viewport. |

### Remaining implementation details (defaults applied unless changed)

| | Detail | Needed for | Default |
|---|---|---|---|
| G9 | **Resizing a linked group (`ref_count >= 2`)** | GL4, GL5 | Unlinked groups (`ref_count == 1`) scale directly via canvas resize handles (scaling member shapes and unlinked descendants in place). Linked groups (`ref_count >= 2`) keep rigid `(x, y, rot_deg, mirror)` outside edit mode so CNC hole diameters and slot widths are not silently distorted on one copy; scaling inside the group editor updates all linked copies. |
| G10 | **Moving a cross-group layer selection in Design** | GL4, GL6 | Clicking a layer selects all visible shapes on that layer (`SelItem::Shape` + `SelItem::PartShape`), enabling layer-wide operation assignment, layer reassignment, visibility/lock inspection and canvas highlighting immediately. Direct canvas drag/resize applies only to top-level shapes/instances; dragging a selection containing `PartShape`s outside edit mode shows a clear status note ("Double-click a group to move shapes inside it") rather than silently mutating linked definitions. |
| G11 | **Format version bump for `PartDef.children`** | GL3 | Bump `persistence::CURRENT_VERSION` from `2` to `3` when `PartDef.children` is added. Older builds ignore unknown JSON keys (`serde` default) and would silently drop nested groups on save; refusing `v = 3` in older builds prevents silent geometry loss. Existing `v <= 2` files continue to open and migrate once at import. |

## Scope

- **Selection within a closed loop (edge-only picking for unselected outlines):** picking an unselected shape or group/part requires touching a visible edge within `tol` across both loose shapes and Parts/Groups (`Document::pick_shape`, `Document::pick_feature`, `selection::pick_stack`, `canvas::tools::select::press`). Empty interior clicks inside an unselected closed outline never grab that enclosing loop, so inner lines, inner Parts/Groups and box-selection drags inside a loop work cleanly; dragging inside an *already-selected* closed shape continues to move it.
- **Non-jumping warning banners:** stop clearing checks during background regeneration (`apply_generated`), and render active top warning/message bars as non-resizing overlays pinned to the top edge of the canvas until Workspace U4a moves Checks into the header.
- **Nested group model & recursive expansion:** `PartDef.children: Vec<PartInstance>`, cycle/depth guards, recursive `expand::for_cutting` and `expand::for_display`, `ids::normalize`, `shapes::repair_refs`, journal memory accounting, and one-time import migration `compat(L-PROJ-05)` for legacy `ug` user groups and bare import `ShapeGroup`s.
- **Unified Group commands:** `group`, `ungroup`, `duplicate_independent` (`Ctrl+D`), `duplicate_linked` (`Ctrl+Shift+D`), `unlink` (`Ctrl+Shift+U`), `add_to_group`, `remove_from_group`, `resize_unlinked`, `fit_to_stock`, recursive picking/boxing, layer-wide selection across nested groups, and vector import as a named cross-layer group.
- **GUI & sidebar:** recursive group editor stack with breadcrumb (`Drawing › Outer › Inner`), split **Layers** and **Objects** sections in the left navigator, click-layer selection, drag-and-drop reparenting into/out of groups, deletion of `groupask.rs` and vector/text cards in `imports.rs`, plus updated docs, tour, walkthrough and screenshots.

## Exclusions

- **No change to toolpath strategies, post engine or `patio-verify`:** `expand::for_cutting` still produces flat `ProjectData` with `parts` and `instances` cleared. Golden G-code outputs stay bit-for-bit unchanged.
- **No 1-to-1 LightBurn operation-per-layer rewrite:** `OpParams.layers` stays many-to-many (G6).
- **No parametric/linked feature redesign:** `ShapeGroup` remains for `text`, `linked` (Linked Offset/Fillet/Inlay, Tile Fill) and `generated` (Box, Fit Joints, Relief from shapes) records; only bare vector import `ShapeGroup`s and `LoopData.ug` are retired.
- **No replacement of Workspace U4a:** GL2 stops the canvas jump now; Workspace U4a (`docs/plans/workspace.md`) still owns moving Checks into the header and deleting `checksbar` permanently.

## Active branches, PR overlap and existing owners

Checked against `origin/main` (`3d57ef2da4914de04d7b1e39b502602f2bd65703`) on 2026-12-18:

- **PR #224 (draft — Workspace U2a, `ai/workspace-editor-inspector`):** Owns `gui/src/objlist.rs`, `gui/src/panels/project/{mod,imports,inspector,navigator,placement}.rs`, `gui/src/app/actions.rs`, `gui/src/main.rs`, `gui/src/panels/menu.rs`, `gui/src/audit.rs`, `gui/src/tour.rs`.
  - **Resolution:** GL1 (picking), GL3 (core model/expansion) and GL4 (core commands/import) do **not** overlap PR #224 and can land first. GL2 (`gui/src/main.rs`), GL5 (`actions.rs`, `imports.rs`, `menu.rs`) and GL6 (`objlist.rs` / `navigator.rs`, `panels/project/`) serialize **after** PR #224 merges (or after U2a relinquishes those files).
- **Workspace plan (`docs/plans/workspace.md`):** U2a introduces `navigator.rs` and `inspector.rs`; GL6 builds directly on U2a's navigator rather than re-editing the pre-U2a sidebar. U4a owns moving Checks to the header; GL2 keeps `checkui::bar` intact as an overlay so U4a can delete it cleanly.
- **PRs #225, #228, #231 (Ext 9c verification boundaries), #226/#232/#233 (native curves sprint), #234 (usage monitoring):** No file overlap with GL1–GL6 except minor shared-root files (`src/lib.rs` / `gui/src/main.rs` — verify before claiming each increment).

## Core contracts

### 1. Data model (`src/model.rs`)

Add nested child instances to `PartDef` without breaking existing JSON keys:

```rust
pub struct PartDef {
    #[serde(default, skip_serializing_if = "ObjectId::is_none")]
    pub id: ObjectId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub loops: Vec<LoopData>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<ShapeGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<PartTabPt>,
    /// Nested child group instances, in this group's local coordinates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<PartInstance>,
}
```

Invariants enforced by `ids::normalize`, `shapes::repair_refs` and `Document::edit`:

- **Single ID space:** `ids::all_ids` and `ids::normalize` include `PartDef.children` instance IDs alongside top-level `d.instances`. Every shape, group definition and instance (top-level or nested) has a unique `ObjectId` below `EXPANDED_ID`.
- **Acyclic DAG with bounded depth:** No `PartDef` may reference itself directly or transitively through `children`, and nesting depth never exceeds `MAX_GROUP_DEPTH = 64`. `shapes::repair_refs` breaks any cyclic or dangling child reference on load (fail-safe against hostile/hand-edited files), and commands refuse cyclic reparenting.
- **Reference count defines linking:** `parts::ref_count(d, part_id)` counts every `PartInstance` referencing `part_id` across `d.instances` and all `p.children`, plus array multiplicity (`arr.is_some()`). A group with `ref_count == 1` is unlinked; `ref_count >= 2` is linked. Deleting or ungrouping the last instance of a `PartDef` removes the `PartDef`.
- **Per-shape layers preserved:** Every `LoopData` inside any `PartDef` keeps its own `lay: Option<LayerId>`. Grouping, ungrouping, duplicating and reparenting never alter `l.lay` or `l.ops`.

### 2. Transform composition & expansion (`src/parts.rs`, `src/expand.rs`)

A rigid placement `T = (x, y, rot_deg, mirror)` maps local point `p` to world point:
`T(p) = (x, y) + R(rot_deg) * M(mirror) * p`, where `M(true)` flips X (`-p.x`).

Composing parent `P = (px, py, prot, pmir)` with child `C = (cx, cy, crot, cmir)`:
- `mirror = pmir ^ cmir`
- `rot_deg = canonical_rot(if pmir { prot - crot } else { prot + crot })`
- `[x, y] = to_world(P, [cx, cy])`

Because `M` is involutive and `R(a) * M = M * R(-a)`, the composed placement is exact and single-encoding (same canonical representation as `PartInstance`). `expand::for_cutting` and `expand::for_display` walk `d.instances` recursively through `part.children`, composing transforms, propagating `skip` (if any ancestor is skipped, descendants are skipped) and `hide` (if any ancestor is hidden, descendants are hidden on canvas while still cut), and resolving `PartTabPt` at each definition level. Mirror parity reverses closed loop winding once when the composed `mirror` is true, preserving climb/conventional direction.

### 3. Legacy compatibility (`docs/legacy.md`, `src/persistence/`)

Add one compatibility rule, **`compat(L-PROJ-05)`**, in `persistence::compat` (run once in `load_project_with_report`, documented in `docs/legacy.md` with regression tests):

- **Legacy `LoopData.ug`:** Each distinct `ug` id on `d.loops` is migrated into a 1-instance `PartDef` + `PartInstance` at its joint bbox centre, preserving each shape's `id`, `lay`, `ops`, `name`, `hide`, `lock`, and converting its manual tabs to `PartTabPt`, then clearing `l.ug`. `LoopData.ug` stays deserializable for `compat(L-PROJ-05)` and is never written by new saves (`skip_serializing_if = "Option::is_none"`).
- **Legacy bare import `ShapeGroup`s** (`text.is_none() && linked.is_none() && generated.is_none()`): Dropped on load (`l.grp = None` on referencing loops) while keeping the shapes' exact positions, layers, ops and locked state (`l.lock |= g.locked`), so previously saved projects cut identically without re-appearing in an *Imported* bucket.
- **`CURRENT_VERSION = 3`:** Bump in `src/persistence/mod.rs` (G11). Files with `v <= 2` still load cleanly through `compat`; files saved by this version write `v = 3`.

### 4. Selection within a closed loop (`src/shapes/query.rs`, `src/document/mod.rs`, `src/parts.rs`, `src/selection.rs`, `gui/src/canvas/tools/select.rs`)

Replace the current loose-first interior-fallback picking (`pick_where(loops).or_else(pick_instance)`) with one unified edge-hit candidate pass across all visible loose shapes and all visible group/part instances:

1. **Unselected click / pick (`pick_shape`, `pick_feature`):** Compute `dist_to_loop(world_loop, p)` for every visible loose shape and every visible leaf shape of every visible instance (respecting composed transforms, skipping hidden shapes and hidden layers). Return the closest hit with `dist <= tol`. Do **not** fall back to `point_in_loop` for unselected closed outlines: clicking empty space inside a surrounding closed shape returns `None` instead of grabbing an outline the pointer is not touching, and dragging from empty interior space starts a selection box.
2. **Already-selected interior drag (`select::press`, `select::cursor`):** On pointer press, check visible edges across **both** loose shapes and Parts/Groups first (preferring an already-selected edge on a tie); only when no visible edge is within `tol` does an interior `point_in_loop` check hit an **already-selected** closed shape (or already-selected group instance) so dragging from inside a selected shape still moves it.
3. **Target resolution:**
   - In `Design` (or `Operations` with Arrange on): an edge hit inside an instance resolves to the **top-level `PartInstance` id** (or the current edit scope's direct child instance id while inside the group editor).
   - In `Operations` (without Arrange): an edge hit inside an instance resolves to the **leaf `LoopData.id`** (`SelItem::PartShape`), remembering the clicked top-level instance for start-point/tab display.
4. **Cycle picking (`selection::pick_stack`):** Returns every overlapping selectable unit (both loose shapes and top-level group instances) whose visible edge lies within `tol`, ordered closest-first (with enclosing interiors only if no edges overlap or appended behind edge hits so cycling reaches overlapping strokes first).

### 5. Non-jumping warning banners (`gui/src/app/generate.rs`, `gui/src/main.rs`)

- **No flicker during regeneration:** Remove `self.tp.state.checks.clear()` from `App::apply_generated`. Keep the previous `checks` and `clamp_hits` visible (marked stale via `checks_ver != out_ver` if desired) until `App::poll_checks` atomically replaces them with the new run's results (or clears them only when `tp.state.output.is_none()`).
- **Zero canvas resize:** Do not mount `crashbar`, `msgbar`, `clampbar` or `checksbar` as `egui::Panel::top` above `CentralPanel`. Paint active bars inside a top-anchored floating `egui::Area` constrained to `central_rect` (with solid header background, subtle bottom divider, and pointer capture so clicks don't bleed onto the canvas). The canvas viewport rect and world-to-screen mapping never move when a warning appears or disappears.

### 6. Layer selection & split navigator (`src/objects.rs`, `gui/src/objlist.rs` / `navigator.rs`)

- **`objects::select_layer(d, layer_id)`** walks both `d.loops` and every reachable `PartDef.loops` (skipping hidden layers, hidden shapes and shapes inside hidden instances) and returns all matching `ObjectId`s (`SelItem::Shape` + `SelItem::PartShape`).
- **Operation assignment consistency:** `shapes::add_operation`, `commands::add_operation` and operation-card *"Use selected shapes"* already operate on `ObjectId`s across `d.loops` and `d.parts[*].loops` (`tests/parts.rs` verifies this); GL4 adds explicit tests confirming that selecting a layer with mixed loose + nested-group shapes and adding/updating an operation assigns every shape on that layer in one undo step.
- **Left panel layout:**
  - **Layers section:** Compact rows (swatch, name, active-layer pen button, eye, lock, operation badge `Cut by: …`, quick `+ Op` menu). Left-click on row name selects all visible shapes on that layer; clicking the pen icon sets the active drawing layer; double-click renames; right-click offers *Set active*, *Select all shapes on layer*, *Add operation for layer*, *Rename*, *Hide/Lock*, *Delete*.
  - **Objects section:** Hierarchical tree of top-level items: expandable Groups (showing nested child Groups and leaf shapes, each leaf with its layer colour dot; linked groups show a link icon + `×N` badge), loose shapes, Text, Linked/Generated features, Backdrop, 3D model. Dragging an item onto a Group row moves it into that group (`add_to_group`); dragging out promotes it to the parent scope (`remove_from_group`); dragging onto a Layer row changes its shapes' layer.

## Serial files and parallel boundaries

- **Serial shared contracts (one open PR at a time):** `src/model.rs`, `src/ids.rs`, `src/expand.rs`, `src/parts.rs`, `src/persistence/mod.rs`, `src/persistence/compat.rs`, `src/document/mod.rs`, `src/document/edit.rs`, `src/selection.rs`.
- **Serial GUI files (also overlapping PR #224):** `gui/src/main.rs`, `gui/src/app/actions.rs`, `gui/src/objlist.rs`, `gui/src/panels/project/`.
- **Parallelism:** GL1 can run immediately (no overlap with PR #224 or model changes). GL3 can run in parallel with GL1 once GL1's `src/document/mod.rs` / `src/selection.rs` pick edits merge (or sequentially right after GL1). GL2 can run alongside GL3/GL4 once PR #224 clears `gui/src/main.rs`. GL5 and GL6 run sequentially after GL4 + PR #224.

## Ordered increments

| Step | What | Depends on |
|---|---|---|
| **GL1** | Selection within a closed loop: unified edge-only picking for unselected outlines across loose shapes and Parts/Groups (`pick_shape`, `pick_feature`, `pick_stack`, `select::press`) | none |
| **GL2** | Stop clearing checks on `apply_generated` and render warning/message bars as non-resizing canvas overlays | PR #224 (`gui/src/main.rs`) |
| **GL3** | `PartDef.children`, transform composition, cycle/depth guards, recursive `expand`, `ids::normalize`, journal footprint, `CURRENT_VERSION = 3`, `compat(L-PROJ-05)` | GL1 |
| **GL4** | Unified Group commands (`group`, `ungroup`, `duplicate_independent`, `duplicate_linked`, `unlink`, `add_to_group`, `remove_from_group`, `resize_unlinked`, `fit_to_stock`), recursive picking/boxing, layer-wide selection across nested groups, vector import as named cross-layer group | GL3 |
| **GL5** | GUI actions/shortcuts (`Ctrl+G`, `Ctrl+Shift+G`, `Ctrl+D`, `Ctrl+Shift+D`, `Ctrl+Shift+U`, `FitToStock`), recursive group-editor stack with breadcrumb, unlinked resize handles, remove `groupask.rs` and vector/text import cards | GL4, PR #224 |
| **GL6** | Split Layers & Objects hierarchy tree (click layer = select all shapes on layer, drag reparenting, remove *Mixed layers* and separate *Parts* section), docs, tour, walkthrough, screenshots | GL5 |

## Rollback risks

- **GL1 & GL2:** Self-contained behaviour fixes with zero file-format impact; reverting restores previous picking/bar layout cleanly.
- **GL3 (`CURRENT_VERSION = 3`):** Once saved files carry `v = 3` and `PartDef.children`, reverting GL3 makes the build refuse those `v = 3` files (safe fail-closed, no silent corruption). Keep GL3's `compat(L-PROJ-05)` thoroughly tested against every existing fixture in `tests/data/` and `tests/fixtures/` before merging.
- **GL4–GL6:** Built on GL3's format; reverting GL5 or GL6 leaves saved projects readable and valid in core.

---

## Work contracts

### GL1: Selection within a closed loop

Fix picking so touching an inner line or inner Part/Group edge inside a surrounding closed outline always selects it, empty interior clicks inside an unselected closed outline do not grab the enclosing outline (allowing clean box-selection inside a loop), dragging inside an already-selected shape still moves it, and Ctrl/Alt cycle-picking includes Parts/Groups.

```text
Base:        <origin/main SHA>
Scope:       Unified edge-only picking for unselected shapes and Parts/Groups across pick_shape, pick_feature, pick_stack, select::press and select::cursor (retaining interior drag on already-selected shapes only; filtering hidden layers/shapes consistently). No model, persistence or sidebar changes.
Owns:        src/shapes/query.rs, src/document/mod.rs, src/parts.rs, src/selection.rs, gui/src/canvas/tools/select.rs; overlap with open PRs: none
Depends on:  none
Plan:        docs/plans/groups-and-layers.md#gl1-selection-within-a-closed-loop
Acceptance:  Core and GUI tests for: Part surrounded by loose closed outline picked on edge; loose inner line inside closed outline picked on edge; empty interior click inside unselected closed loop returns None; drag from empty interior starts selection box instead of moving outer loop; interior drag of already-selected shape still moves it; pick_stack includes Parts; hidden shapes/layers skipped; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL2: Non-jumping warning banners

Eliminate vertical canvas resize and flicker during moves/edits by retaining checks across regeneration until replaced and drawing warning/message banners as non-resizing overlays over the top edge of the canvas.

```text
Base:        <origin/main SHA>
Scope:       Keep tp.state.checks across apply_generated until poll_checks updates them (clear only when output is None); render crashbar, msgbar, clampbar and checksbar as top-anchored floating overlays inside central_rect instead of Panel::top. Does not move Checks into the header (owned by Workspace U4a).
Owns:        gui/src/app/generate.rs, gui/src/main.rs, gui/src/panels/mod.rs, gui/src/checkui.rs; overlap with open PRs: #224 (wait for #224 to merge or relinquish gui/src/main.rs and gui/src/panels/mod.rs)
Depends on:  #224
Plan:        docs/plans/groups-and-layers.md#gl2-non-jumping-warning-banners
Acceptance:  GUI tests proving central_rect height is identical with and without checksbar/clampbar/msgbar active, and checksbar does not disappear between apply_generated and poll_checks; screenshot verification via scripts/shot.sh; golden drift: none
Verify:      integration
Evidence:    <to be filled on completion>
```

### GL3: Nested group model, recursive expansion and import migration

Extend `PartDef` with `children: Vec<PartInstance>`, enforce DAG/depth invariants, make expansion and ID/reference normalization recursive, bump `CURRENT_VERSION` to 3, and add `compat(L-PROJ-05)` for legacy `ug` groups and bare import `ShapeGroup`s.

```text
Base:        <origin/main SHA>
Scope:       Add PartDef.children, transform composition, MAX_GROUP_DEPTH=64 + cycle guard, recursive expand::for_cutting/for_display, ids::normalize, shapes::repair_refs, journal memory accounting, CURRENT_VERSION=3, and compat(L-PROJ-05) migration in persistence::compat + docs/legacy.md. No GUI changes.
Owns:        src/model.rs, src/ids.rs, src/parts.rs, src/expand.rs, src/shapes/ops.rs, src/persistence/mod.rs, src/persistence/compat.rs, src/history/journal/memory.rs, docs/legacy.md, tests/arch_persistence.rs, tests/parts.rs, tests/legacy_markers.rs; overlap with open PRs: none
Depends on:  GL1
Plan:        docs/plans/groups-and-layers.md#gl3-nested-group-model-recursive-expansion-and-import-migration
Acceptance:  Recursive expansion tests (3+ levels, composed rotation + double-mirror winding, skipped/hidden propagation, nested manual tabs, per-layer ops inside nested groups), cycle/depth hostile-input tests, compat(L-PROJ-05) load/save round-trip and v=3 refusal tests, legacy_markers::, arch_ids::, arch_persistence::, arch_history::, independence::; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL4: Unified Group commands, recursive picking and layer-wide selection

Implement unified nested-group commands, independent `Ctrl+D` vs. linked duplicate, unlinked group resizing, reparenting, `fit_to_stock`, recursive picking/boxing, layer-wide selection across nested groups, and vector import as a named cross-layer group.

```text
Base:        <origin/main SHA>
Scope:       Core commands and queries for unified nested groups (group, ungroup, duplicate_independent, duplicate_linked, unlink, add_to_group, remove_from_group, resize_unlinked, fit_to_stock), recursive picking/bbox/box-select, objects::select_layer returning loose + nested PartShape ids, and vector import creating a named cross-layer group. No GUI changes beyond compile fixes if signatures change.
Owns:        src/commands/parts.rs, src/commands/drawing.rs, src/commands/modify.rs, src/commands/panel.rs, src/parts.rs, src/selection.rs, src/objects.rs, src/why.rs, src/document/mod.rs; overlap with open PRs: none
Depends on:  GL3
Plan:        docs/plans/groups-and-layers.md#gl4-unified-group-commands-recursive-picking-and-layer-wide-selection
Acceptance:  Core tests for multi-level Ctrl+G/Ctrl+Shift+G (cross-layer, preserving layers/ops/tabs), independent vs linked duplicate + unlink, reparenting + cycle refusal, unlinked resize vs linked rigid guard, recursive pick/box-select, select_layer selecting loose + nested shapes and assigning operations consistently, SVG/DXF import creating a named cross-layer group; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL5: Unified Group UI, recursive group editor and import bucket removal

Wire the unified Group shortcuts and actions in the GUI, upgrade the Part editor into a recursive breadcrumb stack, enable resize handles for unlinked groups, and delete `groupask.rs` plus vector/text cards from `imports.rs`.

```text
Base:        <origin/main SHA>
Scope:       Wire Ctrl+G (Group), Ctrl+Shift+G (Ungroup), Ctrl+D (Duplicate independent), Ctrl+Shift+D (Duplicate linked), Ctrl+Shift+U (Unlink), FitToStock in ACTIONS and menus; remove ActionId::MakePart and gui/src/groupask.rs; upgrade part_edit.rs to a recursive stack with breadcrumb and live ghosts; enable resize handles on unlinked groups; remove vector/text cards from imports.rs while keeping Backdrop and 3D model controls.
Owns:        gui/src/app/actions.rs, gui/src/app/part_edit.rs, gui/src/app/edit.rs, gui/src/app/import.rs, gui/src/groupask.rs, gui/src/panels/menu.rs, gui/src/panels/project/imports.rs, gui/src/panels/project/mod.rs, gui/src/canvas/tools/select.rs, gui/src/canvas/handles.rs, gui/src/main.rs; overlap with open PRs: #224 (serialized after #224 merges)
Depends on:  GL4, #224
Plan:        docs/plans/groups-and-layers.md#gl5-unified-group-ui-recursive-group-editor-and-import-bucket-removal
Acceptance:  GUI tests for cross-layer Ctrl+G without modal, 2-level nested double-click edit + Esc breadcrumb unwind, Ctrl+D independent vs Ctrl+Shift+D linked + Ctrl+Shift+U unlink, SVG/DXF import landing as a selectable named group with no Imported vector card, FitToStock on any selection; screenshots via scripts/shot.sh; golden drift: none
Verify:      integration
Evidence:    <to be filled on completion>
```

### GL6: Split Layers and Objects hierarchy tree and documentation

Split the left navigator into independent **Layers** (left-click selects every visible shape on that layer, loose or nested) and **Objects** (hierarchical Group tree with link badges, layer colour dots, and drag-and-drop reparenting), retire the *Mixed layers* bucket and separate *Parts* section, and update docs and translations.

```text
Base:        <origin/main SHA>
Scope:       Replace layer-nested Objects tree with orthogonal Layers section (left-click selects all visible shapes on layer; pen icon sets active layer; operation badges + quick add) and hierarchical Objects tree (nested groups, link count badges, per-shape layer dots, drag reparenting into/out of groups and onto layers); remove Mixed layers bucket and separate Parts section; update docs, tour, walkthrough, locales and scenes.
Owns:        gui/src/objlist.rs, gui/src/panels/project/navigator.rs, gui/src/layers.rs, gui/src/scenes.rs, gui/src/tour.rs, gui/src/walkthrough.rs, docs/architecture/document.md, docs/features/interface.md, docs/features/text-and-import.md, locales/; overlap with open PRs: #224 (serialized after #224 merges)
Depends on:  GL5
Plan:        docs/plans/groups-and-layers.md#gl6-split-layers-and-objects-hierarchy-tree-and-documentation
Acceptance:  GUI tests for click-layer selecting loose + nested shapes and assigning an operation, nested tree expand/collapse/search, drag-drop into/out of group and onto layer, link badge rendering, walkthrough::, lints::; light/dark screenshots via scripts/shot.sh; check-docs.py and check-sizes.py clean; golden drift: none
Verify:      integration
Evidence:    <to be filled on completion>
```
