# STEP import of flat parts

**Status: proposal.** Nothing is built. The [decisions](#decisions-for-the-maintainer) need recorded approval before S1 is claimed.

Cabinets and furniture are designed as 3D assemblies in SolidWorks or Fusion, and cut as flat panels. Today each panel is exported as a DXF and every pocket and bore depth is typed again. This plan reads the assembly's STEP file, finds the flat parts, and puts each on the stock as outlines with their depths, ready for Nest and for operations.

## Scope

- Read STEP (ISO 10303-21 text; AP203, AP214 and AP242 exact B-rep) from SolidWorks and Fusion.
- For every solid, decide whether it is a 2.5D part, find its thickness and the side to machine, and derive the outline and every bore, pocket and cut-out, through or to a partial depth, with that depth.
- Place the chosen parts in the project: one linked Part per distinct solid, one instance per occurrence in the assembly, shapes on layers named by what they are and how deep.
- Suggest an operation kind, depth and fitting tool for every feature, and link the operations the user accepts.

## Exclusions

- No B-rep kernel and no solid computation: no booleans on solids, no surface intersection, no sectioning. A part that needs one is refused with its reason.
- No 3D toolpaths. A sculpted part is reported as not flat and skipped; the STL / OBJ relief import is unchanged.
- No link back to the CAD file: a changed design is imported again. Re-import that keeps operations is a later idea, not designed here.
- No tessellated AP242, no surface-only models, no compressed `.stpZ`, no PMI, colours or materials.
- Not in the first five increments, each its own later decision: roundovers cut with a matching concave arc bit, [double-sided work](product.md#deferred-interaction-and-design-ideas) for back-side features, nesting over several sheets, grain direction, part labels, merging solids that are equal in shape but modelled separately.
- No change to the project file format, `model`, `ids`, `document`, `history` or `expand`.

## Existing owners this plan reuses

| Need | Owner | Use |
|---|---|---|
| Importer registration, file dialog, drop and start-up paths | [editing phase 6](editing.md#phase-6--importers-import-passes-and-checks-m) and its [import contracts](editing.md#import-and-overlay-contracts) | STEP is one more importer returning a typed artifact (a list of flat parts, not a drawing). If phase 6 has not landed when S5 starts, S5 adds one dispatch branch as an adapter and phase 6 moves it. |
| Polygon unions and containment | `clip` (`i_overlay`) | Regions per depth level. |
| Curve flattening tolerance, joining | `dxf` (`TOL` 0.02 mm) | Same tolerance for edge curves. |
| Linked Parts and instances | `parts`, [document and geometry](../architecture/document.md#data) | A panel that occurs four times is one Part with four instances. |
| Layers and whole-layer operations (`OpParams.layers`) | `model`, `expand` | Depth lives on the operation, so shapes of one depth share a layer. |
| Placing an import as one undo step | `commands::generate::place_import` | Pattern for `place_panels`. |
| Nest by outline, with holes | `tools::nest` | Unchanged; a placed Part already moves as one unit. |
| Hostile-input limits | [reliability R5.2](reliability.md#r52--property-and-hostile-input-coverage), `tests/hostile.rs` | The reader gets the same treatment as the other parsers. |

## Contracts

### What is read

A Part 21 file is a table of numbered entities. The reader resolves only what flat-part detection needs:

- **Units**: the length unit of each representation context, converted to millimetres. A file without a resolvable length unit is refused.
- **Structure**: products and their names, the shape representation of each, and assembly occurrences (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`, mapped items), used only to name parts and count them. Placement in the assembly is not needed: each solid is analysed in its own coordinates.
- **Topology**: `MANIFOLD_SOLID_BREP` and `BREP_WITH_VOIDS`, their shells, faces, bounds, loops, oriented edges, edge curves and vertices, with every sense flag applied.
- **Surfaces**, to classify a face: `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SURFACE_OF_LINEAR_EXTRUSION`; every other surface type is "other".
- **Curves**, to flatten the bounds of horizontal and sloped faces: `LINE`, `CIRCLE`, `ELLIPSE`, `B_SPLINE_CURVE_WITH_KNOTS` (rational included), `POLYLINE`, and the `SURFACE_CURVE` / `SEAM_CURVE` wrappers through their 3D curve.

Fail closed: an entity the detection needs but the reader does not support refuses that solid by name and type ("Side panel: edge curve OFFSET_CURVE_3D is not supported"); other solids of the file still import. Nothing is approximated silently.

Limits, as proposals to measure in S1: 64 MB of input, 2 million entities, reference depth 64. Beyond a limit the import is refused; no input panics, loops or allocates without bound.

### What counts as a flat part

For a direction `n`, a face is **horizontal** when it is a plane with normal `±n`, **vertical** when its surface normal is perpendicular to `n` everywhere (a plane, a cylinder whose axis is `n`, an extrusion along `n`), **sloped** when its normal keeps one constant angle to `n` (a plane at an angle, a cone whose axis is `n`), and **other** otherwise.

1. Candidate directions are the normals of the solid's planar faces. A candidate is valid when the solid has horizontal faces on both sides.
2. The thickness direction is the valid candidate with the smallest extent of the solid along it; ties go to the larger horizontal area. No valid candidate: "not flat".
3. **Thickness** is the distance between the outermost horizontal planes.
4. Each horizontal face becomes a 2D region (its bounds flattened, outer and inner decided by containment, not by the file's `FACE_OUTER_BOUND` flag). Regions of the same height and side are united, so faces a CAD program split come back as one.
5. The **footprint** is the union of all regions; its outer boundary is the outline and its holes are through-cuts.
6. Seen from the machining side, an up-facing region below the top plane is a recess at depth `top − height`; a hole of the footprint is a recess of full depth. Each recess is named by its boundary:
   - **bore**: one full circle, to a partial depth or through. Diameter, centre, depth.
   - **pocket**: any other recess to a partial depth, whatever its shape: a slot, a dado, a groove and a rebate are pockets. Its narrowest width and smallest inside corner radius are measured, because they limit the tool. A pocket of one constant width (a slot) also carries that width and its centre line.
   - **cut-out**: any other opening that goes through.

   Features are named after the operation that usually cuts them, and no finer; the [suggestion](#suggested-operations) may still pick another operation when a tool matches exactly.

   A sloped face that joins a horizontal face along its upper edge is a **chamfer**; a full cone around a bore is a **countersink**. Both carry the angle to `n` and the height; a chamfer also the path of its upper edge. A chamfer has its side too: on the outline, in a cut-out, or on a pocket edge. Chamfers of one angle and height along connected edges are one feature.

   Recesses nest: a bore in the floor of a pocket is a bore whose depth counts from the top face, and a pocket floor keeps its islands.
7. The **machining side** is the one with pockets. Features on both sides: the side with more pocket area is machined, and the other side's features are returned separately as back-side features.
8. The 2D frame is right-handed seen from the machining side, so a part is never mirrored. The longest footprint edge is turned along X.

Checks that refuse or annotate a part:

- **Undercut**: up-facing regions that overlap in projection (a T-slot). Refused.
- **Unmachined faces**: "other" faces (a roundover), and sloped faces that are neither chamfer nor countersink (a bevel through the whole thickness, a draft). The part imports with its footprint, and a note counts the faces that will not be machined. See decision D5.
- **Area check**: the up-facing regions, together with the projections of chamfers and countersinks, must tile the footprint within tolerance when the part has no unmachined faces. A failure refuses the part: something was misread.

Tolerances: directions equal within 0.01°, heights within 0.01 mm, curves flattened to 0.02 mm, points snapped to the project's 1/1000 mm.

### The result

`step::import(bytes) -> Result<StepParts, String>` is pure: no project, no file access, no GUI types.

```text
StepParts { parts: Vec<FlatPart>, skipped: Vec<Skipped { name, reason }>, warnings }
FlatPart  { name, count, thickness_mm, size_mm,
            outline,
            bores:   [(centre, diameter_mm, depth)],
            pockets: [(depth_mm, regions, min_corner_radius_mm, min_width_mm, slot: (width_mm, centre_line)?)],
            cutouts: [(region, min_corner_radius_mm, min_width_mm)],
            chamfers:     [(upper_edge_path, side, angle_deg, height_mm, top_depth_mm)],
            countersinks: [(centre, top_diameter_mm, angle_deg, bore_diameter_mm)],
            back: same features for the other side, notes }
depth = Through | Blind(mm from the top face)
```

Order is deterministic: parts by first appearance in the file, features by depth then position.

### What reaches the project

`commands::generate::place_panels(doc, parts, choices)` writes one undo step through `Document`:

- One `PartDef` per chosen `FlatPart`, named after the product; `count` instances, laid out in a row for Nest to pack. Parts are never placed over each other.
- Layers, found by name or made, one per feature kind, size and depth: `Outline`, `Cut-outs`, `Pocket 6 mm`, `Slot 8 × 6 mm` (only when a tool of that width is used on its centre line), `Bore ⌀5 through`, `Bore ⌀8 × 12 mm`, `Countersink ⌀10 × 90°`, `Chamfer 2 mm × 45°`. Back-side features go on hidden `Back …` layers that no operation cuts.
- Circles stay circles; a bore that is drilled, and a countersink, become drill points. A slot cut on the line is its centre line, an open shape. A chamfer's shape is the edge it breaks.
- The operations the user accepted from the [suggestions](#suggested-operations), each cutting its layer.
- The stock is not changed. When the chosen thickness differs from `stock.t`, the dialog says so and offers to set it, as a separate visible choice.

### Suggested operations

`step::suggest(parts, tools, stock) -> Vec<Suggestion>` is a pure core function: for each layer-to-be it gives the operation kind, the depth, the tool and a reason, or says why it has no tool. The dialog shows the list; nothing is linked until the user applies it.

| Feature | Kind | Depth | Tool from the project's tools |
|---|---|---|---|
| Bore, a drill bit of its diameter is in the project | Drill | its depth, or through | that drill bit |
| Bore, otherwise | Bore | its depth, or through | the largest end mill smaller than the circle |
| Pocket that is a slot, an end mill of its width is in the project | Profile on the line, along the centre line | its depth | that end mill |
| Pocket, otherwise | Pocket | its depth | the largest end mill that fits the narrowest width |
| Cut-out | Profile inside | through | as for a pocket |
| Outline | Profile outside, tabs on | through | the project's default profile tool |
| Countersink | Drill | where the V-bit's flank reaches the top diameter | a V-bit whose angle is the cone's |
| Chamfer | [Chamfer](cam.md#chamfer-a-new-strategy-through-the-registry) | set by that operation from the chamfer's height | a V-bit whose angle is the chamfer's |

- **A match** is a diameter equal within 0.05 mm (proposed). A drill bit is a tool the library marks as one; S4 settles how, since `toollib::SHAPES` has no drill shape today (a name or note is not enough to decide a cut).
- **Countersink depth**: with half angle `α` from the axis and a sharp tip, a top diameter `D` is drilled to `D / (2 tan α)`; a tip radius shifts it by the tool's own correction.
- **Chamfers** need the Chamfer operation of the CAM plan, which owns the offset and the extra depth. Until it has landed, a chamfer's layer is made with no operation and the dialog says why.
- **Depth** is always the detected one, written to the operation: a blind feature gets its depth from the top face, a through feature the operation's existing way of cutting through the stock. This is never left at the default.
- **Tool** is a hint that fits, never an invention: only tools already in the project are offered. When none fits (a pocket 4 mm wide and a 6 mm smallest end mill), the suggestion is listed with "no tool fits: needs 4 mm or smaller", and that operation is not made. A tool whose radius exceeds an inside corner radius is still offered, with the note that the corners stay rounder than drawn.
- **Angle** must match within 0.5°: a 90° countersink is not offered a 60° bit. No matching V-bit: no operation, and the reason names the angle needed.
- **Order**: bores, countersinks, pockets, chamfers, cut-outs, outline last, so every chamfer is cut while the part is still held.
- Applying with every suggestion accepted is the default; each can be unticked or have its tool changed in the dialog. The layers are made either way, so an operation can be added later by hand.

A wrong depth is the safety risk of this feature. The depths are shown in the import dialog and on the operations, the existing checks for cuts beyond the stock apply, and the G-code read-back is unchanged. Nothing here is machine validation.

## Decisions for the maintainer

| | Decision | Recommendation |
|---|---|---|
| D1 | Own narrow reader, or a crate | **Own reader in `src/step/`.** `opencascade` (LGPL-2.1) needs a C++ build, against the pure-Rust core and the Flatpak's offline build. `truck-stepio` and `ruststep` (Apache-2.0, last released 2024-09) bring a kernel this plan does not use; their coverage of SolidWorks and Fusion exports was not evaluated. The detection needs face bounds only, which is a few thousand lines with no new dependency. |
| D2 | Panel as a linked Part, or a plain group | **Always a Part**, also for a single occurrence, so quantity is one rule and a correction reaches every copy. |
| D3 | How depths reach operations | **Layers per feature and depth, with suggested operations linked by default**: kind and depth are set from the detection, the tool is the fitting one from the project, and a feature without a fitting tool gets no operation and says why. |
| D4 | Parts of several thicknesses in one file | **One thickness per import**: the dialog groups parts by thickness and one group is chosen, because a project has one stock. |
| D5 | Edge treatments | **Chamfers and countersinks are features** with a V-bit operation suggested. **Roundovers and bevels import with a note**, not refuse: they are cut by a profile bit or by hand, and a roundover suggestion for a concave arc bit can follow later. |
| D6 | Back-side features | **Import on hidden layers with a note**; cutting them waits for double-sided work. |
| D7 | Real fixtures | The maintainer supplies a few SolidWorks and Fusion exports of their own designs that may be published under the repository's licence: a cabinet carcass, a panel with pockets and shelf-pin bores, a multibody part, an inch-unit file. Synthetic fixtures are written by hand or generated once with an OpenCascade-based tool, with the script kept beside them. |

## Increments

Serial files: `src/lib.rs` (one `pub mod step;` line, S1), `src/commands/generate.rs` (S4), `gui/src/app/files.rs` and the action catalogue (S5; overlaps editing phase 6, so only one of the two is open at a time). `src/step/` is owned by one increment at a time: S1 → S2 → S3. S5's dialog can be designed once S3 freezes `FlatPart`; S4 and S5 may run in parallel after S3 on disjoint files. No overlap with Ext 4c (`gui/src/canvas/`). No open PR touched these files when this plan was written (base `f54a361`).

Rollback: every increment is additive. S1–S4 are unreachable from the app until S5, so reverting S5 removes the feature from users without touching the core.

### S1 — Part 21 reader

Tokenizer, entity table (simple and complex instances, typed and untyped parameters, references, enumerations, omitted and derived values), typed accessors that return an error naming the entity, the limits.

```text
Base:        <origin/main SHA at claim>
Scope:       A Part 21 entity reader in src/step/; no geometry, no project or GUI code.
Owns:        src/step/, tests/step_read.rs, tests/data/step/, the `pub mod step;` line in src/lib.rs; overlap with open PRs: none
Depends on:  decisions D1 and D7 approved
Plan:        docs/plans/step-import.md#s1--part-21-reader
Acceptance:  tests/step_read.rs: every parameter form, comments and line breaks inside entities, forward references, complex entities; truncated, cyclic, oversize and non-UTF-8 input return an error within the limits; a hostile:: case; golden drift: none
Verify:      shared contract (src/lib.rs is touched)
Evidence:    <at the end>
```

### S2 — Solids, faces and curves

Units, products and occurrence counts, solids and their faces with classified surfaces, bounds flattened to 3D polylines.

```text
Base:        <origin/main SHA at claim>
Scope:       Typed solids from the entity table: units, names, counts, faces, flattened bounds; no detection, no project code.
Owns:        src/step/, tests/step_solids.rs, tests/data/step/; overlap with open PRs: none
Depends on:  S1
Plan:        docs/plans/step-import.md#what-is-read
Acceptance:  tests/step_solids.rs: millimetre, inch and metre files give the same solid; a full circle, a circle in two halves, an arc of each sense, an ellipse and a rational B-spline flatten within 0.02 mm of the analytic curve; a nested assembly counts occurrences by multiplication; an unsupported curve refuses its solid by name and keeps the others; golden drift: none
Verify:      leaf
Evidence:    <at the end>
```

### S3 — Flat-part detection

The rules of [what counts as a flat part](#what-counts-as-a-flat-part), `step::import`, and `examples/step_parts.rs`, which prints the parts, depths and reasons for a file so real exports can be tried before any GUI exists.

```text
Base:        <origin/main SHA at claim>
Scope:       FlatPart detection and step::import; no project or GUI code.
Owns:        src/step/, tests/step_flat.rs, tests/data/step/, examples/step_parts.rs, the module map row; overlap with open PRs: none
Depends on:  S2; D5 and D6 approved
Plan:        docs/plans/step-import.md#what-counts-as-a-flat-part
Acceptance:  tests/step_flat.rs: a plate with a pocket, a slot to a partial depth, a dado open at both edges, a through slot, a bore in a pocket floor and through and partial-depth bores gives exact thickness, depths, diameters and centres, with the slot and the dado as pockets and the through slot as a cut-out; the same part turned to an arbitrary orientation gives the same result; an L-shaped part is not mirrored; split coplanar faces unite; a T-slot is refused; a 45° and a 30° chamfer on an outline, in a cut-out and on a pocket edge, and a 90° countersink, give exact angle, height, diameter and edge path; a chamfer round a rounded corner (a cone segment) joins its straight neighbours as one feature; a roundover and a full-thickness bevel give a note and the full footprint; a sphere and a wedge are "not flat"; features on both sides separate into machining side and back; every D7 file imports with the part count and thicknesses the maintainer states; order is stable across runs; golden drift: none
Verify:      leaf
Evidence:    <at the end>
```

### S4 — Placing panels in the project

`step::suggest` and `commands::generate::place_panels` as [above](#what-reaches-the-project).

```text
Base:        <origin/main SHA at claim>
Scope:       Operation suggestions and a core command that places chosen FlatParts as Parts, layers and the accepted operations; no GUI, no model or file-format change.
Owns:        src/commands/generate.rs (the new command), src/step/suggest.rs, tests/step_place.rs, one fixture project under tests/data; overlap with open PRs: check at claim
Depends on:  S3; D2, D3 and D4 approved; the Chamfer operation for the chamfer row only (without it that row makes a layer and a note)
Plan:        docs/plans/step-import.md#what-reaches-the-project
Acceptance:  tests/step_place.rs: one undo step takes the whole import back and redo restores it; a part with count 4 is one Part with four instances; layers are reused by name on a second import; the saved project reloads equal; Nest packs the placed parts; each row of the suggestion table, the no-tool-fits case (no operation, a reason), the wrong-angle V-bit case and the corner-radius note; a matching drill bit gives Drill and none gives Bore; a slot with an end mill of its width gives Profile on the line along its centre line and otherwise Pocket; the countersink G-code read back gives the analytic tip depth for a sharp and a round-tipped V-bit; a chamfer gets a Chamfer operation with the detected angle and height; with the suggestions applied, the generated G-code of the plate fixture passes verify and its deepest Z per operation equals the detected depth of every bore and pocket; a refused batch changes nothing; golden drift: one new snapshot, explained in the commit
Verify:      shared contract
Evidence:    <at the end>
```

### S5 — Import dialog and documentation

`.step` / `.stp` in the file dialog, drop and start-up paths; a dialog that lists the parts grouped by thickness with count, size, features and notes, the skipped solids with their reasons, the suggested operations with kind, depth, tool and reason (each can be unticked or given another tool), and the stock-thickness offer; reading and detection on a background job (`jobs`).

```text
Base:        <origin/main SHA at claim>
Scope:       The STEP import dialog and its dispatch; user documentation; no decisions in the GUI.
Owns:        gui/src/stepimport.rs, the STEP branch in gui/src/app/files.rs and its action, docs/features/text-and-import.md, README.md import list, CHANGELOG.md, locale strings; overlap with open PRs: editing phase 6 (serialized: whichever is open first finishes first)
Depends on:  S4
Plan:        docs/plans/step-import.md#s5--import-dialog-and-documentation
Acceptance:  GUI tests: the dialog in every size and unit (audit), a file with no flat part says why, a large file keeps the window responsive and can be cancelled, applying equals what the list showed; a screenshot of the dialog and of a nested cabinet for the maintainer; golden drift: none
Verify:      leaf, plus the shared-process gate if the dialog adds process-wide state
Evidence:    <at the end>
```

## Risks

- **Exporter variety.** Real files differ from the standard's examples (mapped items, multibody parts, faces split at seams). S3 does not close without the D7 files, and `examples/step_parts.rs` lets more files be tried cheaply.
- **A misread depth.** Covered by the area check, exact-value tests, depths shown before applying, and the existing stock-depth checks. A first cut from an imported assembly is still the user's air cut to make.
- **Large assemblies.** Measure reading and detection on the largest D7 file in S3 and record it with the [benchmarks](../reference/benchmarks/README.md) only if it exceeds a second.
- **Scope pull toward a kernel.** Each request for a case that needs solid computation is a refusal with a reason, not a feature, unless this plan is revised.
