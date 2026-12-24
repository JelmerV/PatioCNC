# LightBurn-style layers, unified nested groups and canvas interaction

Approved design direction (maintainer decisions G1–G8 recorded 2026-12-18, G9–G14 on 2026-12-22, [G15–G22](groups-and-layers-decisions.md) on 2026-12-23, G23 on 2026-12-24). The sprint is [authorized](#before-the-sprint-starts) on `sprint/groups-and-layers` (22 December 2026); task PRs show execution state.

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

### Decisions of 22 December 2026

| | Decision | Needed for | Detail |
|---|---|---|---|
| G9 | **Resizing a linked group (`ref_count >= 2`)** | GL4a, GL5 | Unlinked groups (`ref_count == 1`) scale directly via canvas resize handles (scaling member shapes and unlinked descendants in place). Linked groups keep rigid `(x, y, rot_deg, mirror)` outside edit mode so hole diameters and slot widths are not silently distorted on one copy; scaling inside the group editor updates all linked copies. An unlinked group that contains a linked group refuses to resize, with the reason. |
| G10 | **Moving a cross-group layer selection in Design** | GL4a, GL6 | Clicking a layer selects all visible shapes on it (`SelItem::Shape` + `SelItem::PartShape`) for operation assignment, layer reassignment, visibility/lock inspection and highlighting. Canvas drag/resize applies only to top-level shapes/instances; dragging a selection containing `PartShape`s outside edit mode shows a status note ("Double-click a group to move shapes inside it") rather than silently changing linked definitions. |
| G11 | **Project format 4, only for nested groups** | GL3 | Replaced by [G21](groups-and-layers-decisions.md). Format 3 belongs to native curves (#226). A file is written as `v = 4` only when a `PartDef.children` is not empty; otherwise it keeps the lowest version that holds it (3 with native curves, else 2). A #226 build reads up to 3 and ignores unknown keys, so it would drop nested groups on save; `v = 4` makes it refuse the file instead. |
| G12 | **Design tools work through unlinked groups** | GL4b, GL5 | Offset, Fillet, Combine, Trim, Clean up, Fit joints and the other shape tools act on the shapes of a selected unlinked group without opening it, and the result stays in the group ([contract](#7-design-tools-on-grouped-shapes)). A linked group must be opened first, because the edit changes every copy. |
| G13 | **Linked features inside groups** | GL4a | A feature that follows sources (Linked Offset/Fillet/Inlay, Tile Fill) can be in a group only together with all its sources, and a generated set (Box, Fit joints, Text) only as a whole. Any command that would separate them is refused, with the reason. This replaces today's blanket refusal in `why::make_part`. |
| G14 | **Cutting order of grouped shapes is stored** | GL3, GL4a | The project gets one optional key with the cutting order of grouped shapes, written only when that order differs from the default (loose shapes, then groups). File versions stay as in G11: the key alone never raises the version. An older build ignores the key, cuts the same shapes in the default order and drops the key when it saves. Existing Parts keep their order. |

## Scope

- **Selection within a closed loop (edge-only picking for unselected outlines):** picking an unselected shape or group/part requires touching a visible edge within `tol` across both loose shapes and Parts/Groups (`Document::pick_shape`, `Document::pick_feature`, `pick::stack`, `canvas::tools::select::press`). Empty interior clicks inside an unselected closed outline never grab that enclosing loop, so inner lines, inner Parts/Groups and box-selection drags inside a loop work cleanly; dragging inside an *already-selected* closed shape continues to move it.
- **Non-jumping warning banners:** stop clearing checks during background regeneration (`apply_generated`), and render active top warning/message bars as non-resizing overlays pinned to the top edge of the canvas until Workspace U4a moves Checks into the header.
- **Nested group model & recursive expansion:** `PartDef.children: Vec<PartInstance>`, cycle/depth guards, recursive `expand::for_cutting` and `expand::for_display`, `ids::normalize`, `shapes::repair_refs`, journal memory accounting, and one-time import of PutiaCNC groups ([G22](groups-and-layers-decisions.md)).
- **Design tools on grouped shapes:** the shape tools and the import offers (Clean up, Fit joints) work on unlinked groups in place (G12).
- **Unified Group commands:** `group`, `ungroup`, `duplicate_independent` (`Ctrl+D`), `duplicate_linked` (`Ctrl+Shift+D`), `unlink` (`Ctrl+Shift+U`), `add_to_group`, `remove_from_group`, `resize_unlinked`, `fit_to_stock`, recursive picking/boxing, layer-wide selection across nested groups, and vector import as a named cross-layer group.
- **GUI & sidebar:** recursive group editor stack with breadcrumb (`Drawing › Outer › Inner`), split **Layers** and **Objects** sections in the left navigator, click-layer selection, drag-and-drop reparenting into/out of groups, deletion of `groupask.rs` and vector/text cards in `imports.rs`, plus updated docs, tour, walkthrough and screenshots.

## Exclusions

- **No change to toolpath strategies, post engine or `patio-verify`:** `expand::for_cutting` still produces flat `ProjectData` with `parts` and `instances` cleared. Golden G-code outputs stay unchanged, except where a fixture saved again in the one format changes for a reason the PR gives (G21).
- **No 1-to-1 LightBurn operation-per-layer rewrite:** `OpParams.layers` stays many-to-many (G6).
- **No parametric/linked feature redesign:** `ShapeGroup` remains for `text`, `linked` (Linked Offset/Fillet/Inlay, Tile Fill) and `generated` (Box, Fit Joints, Relief from shapes) records; only bare vector import `ShapeGroup`s and `LoopData.ug` are retired.
- **No replacement of Workspace U4a:** GL2 stops the canvas jump now; U4a waits until this sprint has merged, and (`docs/plans/workspace.md`) then moves Checks into the header and deletes `checksbar` permanently.

## Before the sprint starts

1. #226 (native curves) and #275 (this revision) are in `main` (`01a5ea8`): done.
2. The maintainer authorized GL1–GL6 on 22 December 2026: target `sprint/groups-and-layers`, task branches `sprint-groups-and-layers/<task>`, fresh read-only subagent reviews posted by the coordinator (one shared GitHub login, no branch protection, both accepted), three correction cycles per task. A task may be split into several PRs. Only the maintainer merges to `main`.

GL3 to GL5 reach `main` together: between GL3 and GL5 `Ctrl+G` and PutiaCNC projects already give the new groups, while most of the window and the tools do not support them yet.

## Active branches, PR overlap and existing owners

Checked against `origin/main` (`01a5ea8`, which holds #226) on 2026-12-22: every file named under `Owns` exists. Open PRs that touch files or facts of this plan; take `main` into the sprint branch when one merges:

- **#279 (usage recorder)**, merged: its edit count hangs on gestures, so a new gesture path must close through `Document::end_continuous` or `cancel_continuous`.
- **#281 (cut order)**, merged: operations visit shapes by their place on the sheet. Measured again on the merged code (2026-12-23): of the kinds that cut shapes only Draw still depends on project order in the grids, rings, rows and scattered shapes tried. The key of G14 stays: grouped shapes come to every strategy in the order they had, so nothing rests on how ties fall.
- **#278 (0.9.1)**, merged: Dutch and German are complete, so the sprint's new texts need translations before it ends.

- **Workspace U2a, U2b and U3c (#224, #241, #252)** are merged, so nothing here waits for them. GL6 builds on their navigator; the *Make Part* entries GL5 removes are now also in `gui/src/canvas/palette.rs`.
- **Workspace U4a** is held until this sprint merges. GL2 keeps `checkui::bar` as one notice of `gui/src/notices.rs` so U4a can delete it cleanly.
- **PDF import (#273)** uses the same `place_import` command as SVG and DXF, so G4 covers it too.

## Core contracts

### 1. Data model (`src/model.rs`)

`PartDef.children: Vec<PartInstance>` (JSON `children`, omitted when empty) holds nested instances in the group's local coordinates.

Invariants enforced by `ids::normalize`, `shapes::repair_refs` and `Document::edit`:

- **Single ID space:** `ids::all_ids` and `ids::normalize` include `PartDef.children` instance IDs alongside top-level `d.instances`. Every shape, group definition and instance (top-level or nested) has a unique `ObjectId` below `EXPANDED_ID`.
- **Bounded expansion (`src/nesting.rs`):** definitions form a DAG, and `nesting::check` refuses one that names a missing definition, contains itself, is deeper than `MAX_GROUP_DEPTH = 64`, places a child beyond 10^9 mm, or places more than 200,000 groups, 500,000 shapes or 25,000,000 points or 500,000 tabs (array cells counted). Depth alone does not bound the work: 64 levels with two references each are 2^64 shapes. The count is one pass over the definitions, without recursion. Projects without `children` have no new limit.
  - A load takes out missing and circular references and says so (groups only they reached are put mid-stock, not cut); past a limit it refuses the file. `Document` refuses an edit whose result fails, and so does generation (`linked::check_cutting`), as the expansion then leaves the children out.
- **Reference count defines linking:** `parts::ref_count(d, part_id)` counts every `PartInstance` referencing `part_id` across `d.instances` and all `p.children`, plus array multiplicity (`arr.is_some()`). A group with `ref_count == 1` is unlinked; `ref_count >= 2` is linked. Deleting or ungrouping the last instance of a `PartDef` removes the `PartDef`.
- **Native curves preserved:** Grouping, ungrouping, moving, turning, mirroring, duplicating and reparenting keep a shape's native geometry (`cv`) and its bound (`ce`) under the rules of #226; they never turn a curve into a polyline. Resizing transforms the native geometry, not the derived points. Everything that walks shapes for native geometry (`has_native`, `points_cost`) keeps seeing the shapes of nested groups.
- **Features and their sources stay together (G13):** `group`, `add_to_group`, `remove_from_group`, `ungroup` and duplicate commands take a feature's result and all its sources, or a whole generated set, or refuse. Refreshing a feature reads and writes only the `PartDef` that holds it (`shapes::linked::scope`; full rules in [document](../architecture/document.md)). An inlay in a group is cut only when the group is cut in one place, is no original of a live array, and its pocket cuts nothing outside the group; else generation refuses it. Since 23 December 2026 (maintainer decision) the same goes for a loose inlay: one whose pocket also cuts a shape in a group, or with a second linked plug, is refused with the reason, also in projects that were accepted before.
- **Per-shape layers preserved:** Every `LoopData` inside any `PartDef` keeps its own `lay: Option<LayerId>`. Grouping, ungrouping, duplicating and reparenting never alter `l.lay` or `l.ops`.

### 2. Transform composition & expansion (`src/parts.rs`, `src/expand.rs`)

A rigid placement `T = (x, y, rot_deg, mirror)` maps local point `p` to world point:
`T(p) = (x, y) + R(rot_deg) * M(mirror) * p`, where `M(true)` flips X (`-p.x`).

Composing `P` with its child `C` (`nesting::compose`): `mirror` is the XOR, `rot_deg` is `prot + crot` (`prot - crot` under a mirrored parent), and the origin is `to_world(P, C)`.

Placements are composed in f64 from the outside in, and `parts::shape_world` rounds the points to 1/1000 mm once, with the composed placement. Cutting, display, picking, boxes and Break into shapes all walk `nesting::Defs::levels` (a group's own shapes, then its children in order), so they agree exactly. `skip`, `hide` and `lock` hold for everything inside. Tabs are resolved at the level that holds them, and winding is reversed once when the composed `mirror` is true.

Expanded ids: a shape directly in a top-level instance keeps the id it always had; deeper, the instance id in the formula is replaced by a key of the path of instances. `ShapeRef.instance` is the top-level instance, `ShapeRef.within` the innermost.

**Cutting order (G14).** `ProjectData.cut_order`, omitted when empty, is a list of ids: a loose shape is a mark, and the grouped shapes and instances named after it are cut after it; `0` marks where array copies are cut. Unnamed things, and linked and array copies, come where the default order has them; without the key everything is in the default order. With it, the shapes *within* a linked or array copy are cut in the order of the oldest placement of the group, the one the key names shapes by (changed in GL3c, so that Group in the group editor keeps the order of every placement; not where the list of shapes in the group has another order than the one they are cut in: Done then follows the editor). A copy made later comes last. Deleting, ungrouping, breaking up or unlinking the oldest placement writes the key again, so the others keep their place and order; so does every other step that removes something the key names (`cut_order::keep_rest`, run with the reference repairs of a step). One limit: *Make unique* leaves the groups in the group linked, so where the shapes of such a group are cut between others, only the oldest of the two placements can keep that; the command then says so. Full rules: `src/cut_order.rs`; `cut_order::keep` does it for the commands that change the groups.

The order is not enough for an identical program: start points and tabs are measured again on a placed shape, and an error of 1e-14 mm can flip a last digit. `parts::make_part` stores the values that come out exactly (`parts::exact`).

### 3. Legacy compatibility (`docs/legacy.md`, `src/persistence/`)

Replaced on 23 December 2026 by [G20 to G22](groups-and-layers-decisions.md#no-compatibility-with-earlier-patiocnc-versions): only PutiaCNC projects are converted, by one simple rule, and there is one project format. The exact conversion that GL3b built (`compat(L-PROJ-05)`, compared to the last bit) and `compat(L-PROJ-06)` were removed in GL3c. `ug` is read for PutiaCNC only, and `Ctrl+G` calls `commands::groups`.

- **Cutting order (G14)** still holds for groups made in this version: `expand` appends instance shapes after the loose ones, and Draw reads project order (measured before #281; only Draw after it, see [open PRs](#active-branches-pr-overlap-and-existing-owners)), so `Ctrl+G` records the shapes' place in the order (contract 2).
  - The key survives deleting, adding and reordering other shapes, is repaired on load (unknown and duplicate ids dropped) and takes part in undo, change detection and memory accounting.
  - Ungrouping puts the shapes back at that place in `d.loops`, so group then ungroup is the original project order.
  - GL4a compares programs byte for byte before and after grouping, nesting, reparenting and ungrouping, on tie-prone grids for every operation kind. If a program differs, stop and return to the maintainer.

### 4. Selection within a closed loop (`src/shapes/query.rs`, `src/document/mod.rs`, `src/parts.rs`, `src/selection.rs`, `gui/src/canvas/tools/select.rs`)

Replace the current loose-first interior-fallback picking (`pick_where(loops).or_else(pick_instance)`) with one unified edge-hit candidate pass across all visible loose shapes and all visible group/part instances:

1. **Unselected click / pick (`pick_shape`, `pick_feature`):** Compute `dist_to_loop(world_loop, p)` for every visible loose shape and every visible leaf shape of every visible instance (respecting composed transforms, skipping hidden shapes and hidden layers). Return the closest hit with `dist <= tol`. Do **not** fall back to `point_in_loop` for unselected closed outlines: clicking empty space inside a surrounding closed shape returns `None` instead of grabbing an outline the pointer is not touching, and dragging from empty interior space starts a selection box.
2. **Already-selected interior drag (`select::press`, `select::cursor`):** On pointer press, check visible edges across **both** loose shapes and Parts/Groups first (preferring an already-selected edge on a tie); only when no visible edge is within `tol` does an interior `point_in_loop` check hit an **already-selected** closed shape (or already-selected group instance) so dragging from inside a selected shape still moves it.
3. **Target resolution:**
   - In `Design` (or `Operations` with Arrange on): an edge hit inside an instance resolves to the **top-level `PartInstance` id** (or the current edit scope's direct child instance id while inside the group editor).
   - In `Operations` (without Arrange): an edge hit inside an instance resolves to the **leaf `LoopData.id`** (`SelItem::PartShape`; a converted old group: the whole group, [G18](groups-and-layers-decisions.md)), remembering the clicked top-level instance for start-point/tab display.
4. **Cycle picking (`pick::stack`):** Returns every overlapping selectable unit (both loose shapes and top-level group instances) whose visible edge lies within `tol`, ordered closest-first (with enclosing interiors only if no edges overlap or appended behind edge hits so cycling reaches overlapping strokes first).

GL1 built this in `src/pick.rs` (`edge`, `selected_inside`, `target`, `stack`, `next_in_stack`), the only owner of these rules; the box follows them too: `shapes::touches_box` no longer counts a box wholly inside a closed shape as touching it.

### 5. Non-jumping warning banners (`gui/src/app/generate.rs`, `gui/src/notices.rs`)

- **No flicker during regeneration:** Remove `self.tp.state.checks.clear()` from `App::apply_generated`. Keep the previous `checks` and `clamp_hits` visible (marked stale via `checks_ver != out_ver` if desired) until `App::poll_checks` atomically replaces them with the new run's results (or clears them only when `tp.state.output.is_none()`).
- **Zero canvas resize:** Do not mount `crashbar`, `msgbar`, `clampbar` or `checksbar` as `egui::Panel::top` above `CentralPanel`. Paint active bars inside a top-anchored floating `egui::Area` over the views (`central_rect`, together with the 3D half of a split view, under the ruler; with solid header background, subtle bottom divider, and pointer capture so clicks don't bleed onto the canvas). The canvas viewport rect and world-to-screen mapping never move when a warning appears or disappears.

### 6. Layer selection & split navigator (`src/objects.rs`, `gui/src/objlist.rs` / `navigator.rs`)

- **`objects::select_layer(d, layer_id)`** walks both `d.loops` and every reachable `PartDef.loops` (skipping hidden layers, hidden shapes and shapes inside hidden instances) and returns all matching `ObjectId`s (`SelItem::Shape` + `SelItem::PartShape`).
- **Operation assignment consistency:** `shapes::add_operation`, `commands::add_operation` and operation-card *"Use selected shapes"* already operate on `ObjectId`s across `d.loops` and `d.parts[*].loops` (`tests/parts.rs` verifies this); GL4a adds explicit tests confirming that selecting a layer with mixed loose + nested-group shapes and adding/updating an operation assigns every shape on that layer in one undo step.
- **Left panel layout:**
  - **Layers section:** Compact rows (swatch, name, active-layer pen button, eye, lock, operation badge `Cut by: …`, quick `+ Op` menu). Left-click on row name selects all visible shapes on that layer; clicking the pen icon sets the active drawing layer; double-click renames; right-click offers *Set active*, *Select all shapes on layer*, *Add operation for layer*, *Rename*, *Hide/Lock*, *Delete*.
  - **Objects section:** Hierarchical tree of top-level items: expandable Groups (showing nested child Groups and leaf shapes, each leaf with its layer colour dot; linked groups show a link icon + `×N` badge), loose shapes, Text, Linked/Generated features, Backdrop, 3D model. Dragging an item onto a Group row moves it into that group (`add_to_group`); dragging out promotes it to the parent scope (`remove_from_group`); dragging onto a Layer row changes its shapes' layer.

### 7. Design tools on grouped shapes

The shape tools read and write `d.loops`; shapes in a group are in `PartDef.loops`. GL4b adds one core adapter that all of them use, instead of teaching each tool about groups:

1. **Lift:** the leaf shapes of the selected unlinked groups are presented to the tool as top-level shapes in world coordinates, as `parts::edit_session` does for one Part, with their ids, layers, operations, tabs and native geometry. A selection may mix groups and loose shapes.
2. **Run:** the tool's plan, preview and refusals are unchanged.
3. **Lower:** changed shapes go back to the group they came from. A shape made from sources in one group goes into that group; from sources in several places, into their nearest common parent group, or the top level. Shapes the tool did not change are written back exactly as they were, without a coordinate round trip.
4. **One undo step.** A group left without shapes or children is removed.

A selection containing a linked group is refused ("Open the group first: this changes every linked copy"). Feature sources follow G13: a linked result is stored beside its sources, and a tool that would need sources in different groups for one linked feature is refused. The import offers (Clean up, Fit joints) act on the new import group through the same adapter.

## Serial files and parallel boundaries

- **Serial shared contracts (one open PR at a time):** `src/model.rs`, `src/ids.rs`, `src/expand.rs`, `src/parts.rs`, `src/persistence/mod.rs`, `src/persistence/compat.rs`, `src/document/mod.rs`, `src/document/edit.rs`, `src/selection.rs`.
- **Serial GUI files:** `gui/src/main.rs`, `gui/src/app/actions.rs`, `gui/src/objlist.rs`, `gui/src/panels/project/`.
- **Parallelism:** GL1 and GL2 have disjoint files (GL1 may also touch `tests/r5_properties.rs`, whose reference pickers describe today's fallback) and can run at the same time. GL2 can also run alongside GL3. GL3, GL4a, GL4b, GL5 and GL6 run one after another.
- **File sizes:** several owned files are already over the 40 KB ceiling (`src/parts.rs`, `src/model.rs`, `src/shapes/ops.rs`, `gui/src/objlist.rs`). Put new code in new modules.

## Ordered increments

| Step | What | Depends on |
|---|---|---|
| **GL1** | Selection within a closed loop: unified edge-only picking for unselected outlines across loose shapes and Parts/Groups (`pick_shape`, `pick_feature`, `pick_stack`, `select::press`) | #226 |
| **GL2** | Stop clearing checks on `apply_generated` and render warning/message bars as non-resizing canvas overlays | #226 |
| **GL3** | `PartDef.children`, transform composition, cycle/depth guards, recursive `expand`, `ids::normalize`, journal footprint, the one format (G21), the groups of PutiaCNC (G22) and the stored cutting order (G14) | GL1 |
| **GL4a** | Unified Group commands (`group`, `ungroup`, `duplicate_independent`, `duplicate_linked`, `unlink`, `add_to_group`, `remove_from_group`, `resize_unlinked`, `fit_to_stock`), recursive picking/boxing, layer-wide selection across nested groups, vector import as named cross-layer group, features with their sources (G13) | GL3 |
| **GL4b** | Design tools and import offers on unlinked groups through one core adapter (G12) | GL4a |
| **GL5** | GUI actions/shortcuts (`Ctrl+G`, `Ctrl+Shift+G`, `Ctrl+D`, `Ctrl+Shift+D`, `Ctrl+Shift+U`, `FitToStock`), recursive group-editor stack with breadcrumb, unlinked resize handles, remove `groupask.rs` and vector/text import cards | GL4b |
| **GL6** | Split Layers & Objects hierarchy tree (click layer = select all shapes on layer, drag reparenting, remove *Mixed layers* and separate *Parts* section), docs, tour, walkthrough, screenshots | GL5 |

## Rollback risks

- **GL1 & GL2:** Self-contained behaviour fixes with zero file-format impact; reverting restores previous picking/bar layout cleanly.
- **GL3 (format 5):** Once saved files carry `v = 5` and `PartDef.children`, reverting GL3 makes the build refuse those files (safe fail-closed, no silent corruption).
- **GL4–GL6:** Built on GL3's format; reverting GL5 or GL6 leaves saved projects readable and valid in core.

---

## Work contracts

### GL1: Selection within a closed loop

Fix picking so touching an inner line or inner Part/Group edge inside a surrounding closed outline always selects it, empty interior clicks inside an unselected closed outline do not grab the enclosing outline (allowing clean box-selection inside a loop), dragging inside an already-selected shape still moves it, and Ctrl/Alt cycle-picking includes Parts/Groups.

Merged into the sprint branch; the PR holds the contract and evidence.

### GL2: Non-jumping warning banners

Eliminate vertical canvas resize and flicker during moves/edits by retaining checks across regeneration until replaced and drawing warning/message banners as non-resizing overlays over the top edge of the canvas.

Merged into the sprint branch; the PR holds the contract and evidence.

### GL3: Nested group model, recursive expansion and import migration

Extend `PartDef` with `children: Vec<PartInstance>`, enforce DAG/depth invariants, make expansion and ID/reference normalization recursive, give the project one format, and make the groups of PutiaCNC projects groups.

Three PRs: **GL3a** is the model, **GL3b** converted the groups of every older version exactly, and **GL3c** replaced that by G20 to G22, where the contract below says otherwise ([contract 3](#3-legacy-compatibility-docslegacymd-srcpersistence)).

```text
Target:      sprint/groups-and-layers
Base:        <origin/sprint/groups-and-layers SHA>
Scope:       Add PartDef.children, transform composition, MAX_GROUP_DEPTH=64 + cycle guard, recursive expand::for_cutting/for_display, ids::normalize, shapes::repair_refs, journal memory accounting, format 4 written only with nested groups, the optional cutting order key (G14), and compat(L-PROJ-05) migration in persistence::compat + docs/legacy.md. No GUI changes.
Owns:        src/model.rs, src/model/native.rs, src/ids.rs, src/parts.rs, src/expand.rs, src/shapes/ops.rs, src/persistence/mod.rs, src/persistence/compat.rs, src/history/journal/memory.rs, docs/legacy.md, tests/arch_persistence.rs, tests/arch_persistence/, tests/parts.rs, tests/legacy_markers.rs; overlap with open PRs: none
Depends on:  GL1
Plan:        docs/plans/groups-and-layers.md#gl3-nested-group-model-recursive-expansion-and-import-migration
Acceptance:  Recursive expansion tests (3+ levels, composed rotation + double-mirror winding, skipped/hidden propagation, nested manual tabs, per-layer ops inside nested groups), cycle/depth hostile-input tests, native curves kept through nested placements, compat(L-PROJ-05) load/save round-trip, programs of every fixture with ug groups byte-identical before and after migration, format tests (4 only with children, 2 and 3 otherwise, children below 4 refused, version above 4 refused), legacy_markers::, arch_ids::, arch_persistence::, arch_history::, independence::; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL4a: Unified Group commands, recursive picking and layer-wide selection

Implement unified nested-group commands, independent `Ctrl+D` vs. linked duplicate, unlinked group resizing, reparenting, `fit_to_stock`, recursive picking/boxing, layer-wide selection across nested groups, and vector import as a named cross-layer group.

It lands as four PRs:

- **GL4a-1:** features and generated sets in groups (G13), and old groups that hold a whole one convert.
- **GL4a-2:** the group commands, duplicates, resizing, `fit_to_stock` and arrays of groups: `commands::groups`, with the reasons in `why::groups` for GL5.
- **GL4a-1b:** turned inlays stay linked (G15), commands make no inlay that is refused (G16), blocked actions say why (G17), and `inspect` lists nested groups.
- **GL4a-3:** the group mark ([G19](groups-and-layers-decisions.md)), recursive box selection, `select_layer`, operation assignment and imports as one group.

`commands::groups::import` makes the group; the window uses it since GL4b, together with the tools and the import offers that make a grouped import usable.

```text
Target:      sprint/groups-and-layers
Base:        <origin/sprint/groups-and-layers SHA>
Scope:       Core commands and queries for unified nested groups (group, ungroup, duplicate_independent, duplicate_linked, unlink, add_to_group, remove_from_group, resize_unlinked, fit_to_stock), recursive picking/bbox/box-select, objects::select_layer returning loose + nested PartShape ids, vector import (SVG, DXF, PDF) creating a named cross-layer group, and features kept with their sources (G13). No GUI changes beyond compile fixes if signatures change.
Owns:        src/commands/parts.rs, src/commands/drawing.rs, src/commands/modify.rs, src/commands/panel.rs, src/commands/generate.rs, src/shapes/linked.rs, src/parts.rs, src/selection.rs, src/objects.rs, src/why.rs, src/document/mod.rs; overlap with open PRs: none
Depends on:  GL3
Plan:        docs/plans/groups-and-layers.md#gl4a-unified-group-commands-recursive-picking-and-layer-wide-selection
Acceptance:  Core tests for multi-level Ctrl+G/Ctrl+Shift+G (cross-layer, preserving layers/ops/tabs, program unchanged), independent vs linked duplicate + unlink, reparenting + cycle refusal, unlinked resize vs linked rigid guard (native curves kept, linked descendant refused), features grouped with their sources and refused without them, feature refresh inside a group, recursive pick/box-select, select_layer selecting loose + nested shapes and assigning operations consistently, SVG/DXF/PDF import creating a named cross-layer group; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL4b: Design tools on grouped shapes

Let the shape tools and the import offers work on unlinked groups in place, through one adapter in core.

How it works: [document.md](../architecture/document.md). Clean up with nothing selected takes the whole drawing with the shapes in unlinked groups, and says how many shapes in linked or arrayed groups it left. Trim looks for crossings in every group and changes only the clicked shape.

GL4b also switches the window's imports (file, drop, paste, trace) to `commands::groups::import` and removes `generate::place_import`. The messages that name the import's shape group (`NoteUntil`) then follow the new group. Test an import while the Part editor is open: the group it makes must still be there after Done.

```text
Target:      sprint/groups-and-layers
Base:        <origin/sprint/groups-and-layers SHA>
Scope:       One core adapter that lifts the shapes of unlinked groups to world coordinates, runs the existing tool or command and lowers the result into the right group; used by the shape tools in src/tools/, Trim and Clean up, the curve commands and the import offers. No change to what a tool computes.
Owns:        a new module beside src/parts.rs, src/tools/, src/commands/tools.rs, src/commands/trim.rs, src/commands/linked.rs, src/commands/curves.rs, src/commands/fit_joints.rs, src/generators/fit_joints.rs, src/why.rs, gui/src/toolhost.rs, gui/src/app/import.rs; overlap with open PRs: none
Depends on:  GL4a
Plan:        docs/plans/groups-and-layers.md#gl4b-design-tools-on-grouped-shapes
Acceptance:  For every shape tool: the result on a grouped shape equals the result on the same loose shape (rotated, mirrored and nested groups within the 0.001 mm grid, unrotated ones exact) and stays in the group; untouched members bit-identical; mixed group + loose and cross-group selections land in the common parent; linked group refused with its reason; native curves stay native where the tool keeps them; one undo step; the window imports a drawing as one group, also in the open Part editor; Clean up and Fit joints offers work right after an import; golden drift: none
Verify:      shared contract
Evidence:    <to be filled on completion>
```

### GL5: Unified Group UI, recursive group editor and import bucket removal

Wire the unified Group shortcuts and actions in the GUI, upgrade the Part editor into a recursive breadcrumb stack, enable resize handles for unlinked groups, and delete `groupask.rs` plus vector/text cards from `imports.rs`.

Move to layer (GL4a-3) changes a shape of a group in every linked copy, and moves nothing when the selection has a whole group, or something locked or hidden, in it. The window says neither yet: the menu is only off. GL5 says both in the message bar ([G17](groups-and-layers-decisions.md)).

```text
Target:      sprint/groups-and-layers
Base:        <origin/sprint/groups-and-layers SHA>
Scope:       Wire Ctrl+G (Group), Ctrl+Shift+G (Ungroup), Ctrl+D (Duplicate independent), Ctrl+Shift+D (Duplicate linked), Ctrl+Shift+U (Unlink), FitToStock in ACTIONS and menus; remove ActionId::MakePart and gui/src/groupask.rs; upgrade part_edit.rs to a recursive stack with breadcrumb and live ghosts; enable resize handles on unlinked groups; remove vector/text cards from imports.rs while keeping Backdrop and 3D model controls.
Owns:        gui/src/app/actions.rs, gui/src/app/part_edit.rs, gui/src/app/edit.rs, gui/src/app/import.rs, gui/src/groupask.rs, gui/src/panels/menu.rs, gui/src/panels/project/imports.rs, gui/src/panels/project/mod.rs, gui/src/canvas/tools/select.rs, gui/src/canvas/handles.rs, gui/src/canvas/palette.rs, gui/src/app/chrome.rs, gui/src/text.rs, gui/src/main.rs, gui/src/align.rs, gui/src/canvas/render.rs; overlap with open PRs: none
Depends on:  GL4b
Plan:        docs/plans/groups-and-layers.md#gl5-unified-group-ui-recursive-group-editor-and-import-bucket-removal
Acceptance:  GUI tests for cross-layer Ctrl+G without modal, 2-level nested double-click edit + Esc breadcrumb unwind, Ctrl+D independent vs Ctrl+Shift+D linked + Ctrl+Shift+U unlink, SVG/DXF/PDF import landing as a selectable named group with no Imported vector card, FitToStock on any selection; screenshots via scripts/shot.sh; golden drift: none
Verify:      integration
Evidence:    <to be filled on completion>
```

### GL6: Split Layers and Objects hierarchy tree and documentation

Split the left navigator into independent **Layers** (left-click selects every visible shape on that layer, loose or nested) and **Objects** (hierarchical Group tree with link badges, layer colour dots, and drag-and-drop reparenting), retire the *Mixed layers* bucket and separate *Parts* section, and update docs and translations.

```text
Target:      sprint/groups-and-layers
Base:        <origin/sprint/groups-and-layers SHA>
Scope:       Replace layer-nested Objects tree with orthogonal Layers section (left-click selects all visible shapes on layer; pen icon sets active layer; operation badges + quick add) and hierarchical Objects tree (nested groups, link count badges, per-shape layer dots, drag reparenting into/out of groups and onto layers); remove Mixed layers bucket and separate Parts section; update docs, tour, walkthrough, locales and scenes.
Owns:        gui/src/objlist.rs, gui/src/panels/project/navigator.rs, gui/src/layers.rs, gui/src/scenes.rs, gui/src/tour.rs, gui/src/walkthrough.rs, docs/architecture/document.md, docs/features/interface.md, docs/features/text-and-import.md, locales/; overlap with open PRs: none
Depends on:  GL5
Plan:        docs/plans/groups-and-layers.md#gl6-split-layers-and-objects-hierarchy-tree-and-documentation
Acceptance:  GUI tests for click-layer selecting loose + nested shapes and assigning an operation, nested tree expand/collapse/search, drag-drop into/out of group and onto layer, link badge rendering, walkthrough::, lints::; light/dark screenshots via scripts/shot.sh; check-docs.py and check-sizes.py clean; golden drift: none
Verify:      integration
Evidence:    <to be filled on completion>
```
