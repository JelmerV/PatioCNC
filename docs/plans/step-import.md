# STEP import of flat parts

**Status: proposal.** Nothing is built. The [decisions](#decisions-for-the-maintainer) need recorded approval before S1 is claimed.

Cabinets and furniture are designed as 3D assemblies in SolidWorks or Fusion, and cut as flat panels. Today each panel is exported as a DXF and every pocket and hole depth is typed again. This plan reads the assembly's STEP file, finds the flat parts, and puts each on the stock as outlines with their depths, ready for Nest and for operations.

## Scope

- Read STEP (ISO 10303-21 text; AP203, AP214 and AP242 exact B-rep) from SolidWorks and Fusion.
- For every solid, decide whether it is a 2.5D part, find its thickness and the side to machine, and derive the outline, through-cuts, pockets with their depths, and holes.
- Place the chosen parts in the project: one linked Part per distinct solid, one instance per occurrence in the assembly, shapes on layers named by what they are and how deep.
- Optionally make one operation per layer, with the detected depth.

## Exclusions

- No B-rep kernel and no solid computation: no booleans on solids, no surface intersection, no sectioning. A part that needs one is refused with its reason.
- No 3D toolpaths. A sculpted part is reported as not flat and skipped; the STL / OBJ relief import is unchanged.
- No link back to the CAD file: a changed design is imported again. Re-import that keeps operations is a later idea, not designed here.
- No tessellated AP242, no surface-only models, no compressed `.stpZ`, no PMI, colours or materials.
- Not in the first five increments, each its own later decision: [double-sided work](product.md#deferred-interaction-and-design-ideas) for back-side features, nesting over several sheets, grain direction, part labels, edge-treatment operations (roundover and chamfer bits), merging solids that are equal in shape but modelled separately.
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
- **Surfaces**, to classify a face: `PLANE`, `CYLINDRICAL_SURFACE`, `SURFACE_OF_LINEAR_EXTRUSION`; every other surface type is "other".
- **Curves**, to flatten the bounds of horizontal faces: `LINE`, `CIRCLE`, `ELLIPSE`, `B_SPLINE_CURVE_WITH_KNOTS` (rational included), `POLYLINE`, and the `SURFACE_CURVE` / `SEAM_CURVE` wrappers through their 3D curve.

Fail closed: an entity the detection needs but the reader does not support refuses that solid by name and type ("Side panel: edge curve OFFSET_CURVE_3D is not supported"); other solids of the file still import. Nothing is approximated silently.

Limits, as proposals to measure in S1: 64 MB of input, 2 million entities, reference depth 64. Beyond a limit the import is refused; no input panics, loops or allocates without bound.

### What counts as a flat part

For a direction `n`, a face is **horizontal** when it is a plane with normal `±n`, **vertical** when its surface normal is perpendicular to `n` everywhere (a plane, a cylinder whose axis is `n`, an extrusion along `n`), and **other** otherwise.

1. Candidate directions are the normals of the solid's planar faces. A candidate is valid when the solid has horizontal faces on both sides.
2. The thickness direction is the valid candidate with the smallest extent of the solid along it; ties go to the larger horizontal area. No valid candidate: "not flat".
3. **Thickness** is the distance between the outermost horizontal planes.
4. Each horizontal face becomes a 2D region (its bounds flattened, outer and inner decided by containment, not by the file's `FACE_OUTER_BOUND` flag). Regions of the same height and side are united, so faces a CAD program split come back as one.
5. The **footprint** is the union of all regions; its outer boundary is the outline and its holes are through-cuts.
6. Seen from the machining side, an up-facing region below the top plane is a **pocket** at depth `top − height`. A region whose boundary is one full circle is a **hole**, through or blind.
7. The **machining side** is the one with pockets. Features on both sides: the side with more pocket area is machined, and the other side's features are returned separately as back-side features.
8. The 2D frame is right-handed seen from the machining side, so a part is never mirrored. The longest footprint edge is turned along X.

Checks that refuse or annotate a part:

- **Undercut**: up-facing regions that overlap in projection (a T-slot). Refused.
- **Edge treatment**: "other" faces present (roundover, chamfer, countersink, bevel). The part imports with its footprint, and a note counts the faces that will not be machined. See decision D5.
- **Area check**: without "other" faces, the up-facing regions must tile the footprint within tolerance. A failure refuses the part: something was misread.

Tolerances: directions equal within 0.01°, heights within 0.01 mm, curves flattened to 0.02 mm, points snapped to the project's 1/1000 mm.

### The result

`step::import(bytes) -> Result<StepParts, String>` is pure: no project, no file access, no GUI types.

```text
StepParts { parts: Vec<FlatPart>, skipped: Vec<Skipped { name, reason }>, warnings }
FlatPart  { name, count, thickness_mm, size_mm,
            outline, through_cuts, pockets: [(depth_mm, regions)],
            holes: [(centre, diameter_mm, depth_mm | through)],
            back: same features for the other side, notes }
```

Order is deterministic: parts by first appearance in the file, features by depth then position.

### What reaches the project

`commands::generate::place_panels(doc, parts, choices)` writes one undo step through `Document`:

- One `PartDef` per chosen `FlatPart`, named after the product; `count` instances, laid out in a row for Nest to pack. Parts are never placed over each other.
- Layers, found by name or made: `Outline`, `Cut-outs`, `Pocket 6 mm`, `Holes ⌀5 through`, `Holes ⌀8 × 12 mm`, one per distinct depth and hole size. Back-side features go on hidden `Back …` layers that no operation cuts.
- Circles stay circles. Holes up to the chosen "drill up to" diameter become drill points.
- With "make operations" on: one operation per layer through `shapes::add_operation` defaults, depth set from the layer, in the order holes, pockets, cut-outs, outline. A through cut uses the operation's existing way of cutting through the stock. The tool is whatever the default gives; no tool is invented or matched to a hole size.
- The stock is not changed. When the chosen thickness differs from `stock.t`, the dialog says so and offers to set it, as a separate visible choice.

A wrong depth is the safety risk of this feature. The depths are shown in the import dialog and on the operations, the existing checks for cuts beyond the stock apply, and the G-code read-back is unchanged. Nothing here is machine validation.

## Decisions for the maintainer

| | Decision | Recommendation |
|---|---|---|
| D1 | Own narrow reader, or a crate | **Own reader in `src/step/`.** `opencascade` (LGPL-2.1) needs a C++ build, against the pure-Rust core and the Flatpak's offline build. `truck-stepio` and `ruststep` (Apache-2.0, last released 2024-09) bring a kernel this plan does not use; their coverage of SolidWorks and Fusion exports was not evaluated. The detection needs face bounds only, which is a few thousand lines with no new dependency. |
| D2 | Panel as a linked Part, or a plain group | **Always a Part**, also for a single occurrence, so quantity is one rule and a correction reaches every copy. |
| D3 | How depths reach operations | **Layers per depth, operations optional**, as above. |
| D4 | Parts of several thicknesses in one file | **One thickness per import**: the dialog groups parts by thickness and one group is chosen, because a project has one stock. |
| D5 | Parts with roundovers, chamfers or countersinks | **Import with a note**, not refuse: most furniture parts have them, and they are cut by the tool's shape or by hand. |
| D6 | Back-side features | **Import on hidden layers with a note**; cutting them waits for double-sided work. |
| D7 | Real fixtures | The maintainer supplies a few SolidWorks and Fusion exports of their own designs that may be published under the repository's licence: a cabinet carcass, a panel with pockets and shelf-pin holes, a multibody part, an inch-unit file. Synthetic fixtures are written by hand or generated once with an OpenCascade-based tool, with the script kept beside them. |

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
Acceptance:  tests/step_flat.rs: a plate with a pocket, a through slot and through and blind holes gives exact thickness, depths, diameters and centres; the same part turned to an arbitrary orientation gives the same result; an L-shaped part is not mirrored; split coplanar faces unite; a T-slot is refused; a roundover gives a note and the full footprint; a sphere and a wedge are "not flat"; features on both sides separate into machining side and back; every D7 file imports with the part count and thicknesses the maintainer states; order is stable across runs; golden drift: none
Verify:      leaf
Evidence:    <at the end>
```

### S4 — Placing panels in the project

`commands::generate::place_panels` as [above](#what-reaches-the-project).

```text
Base:        <origin/main SHA at claim>
Scope:       A core command that places chosen FlatParts as Parts, layers and optional operations; no GUI, no model or file-format change.
Owns:        src/commands/generate.rs (the new command), tests/step_place.rs, one fixture project under tests/data; overlap with open PRs: check at claim
Depends on:  S3; D2, D3 and D4 approved
Plan:        docs/plans/step-import.md#what-reaches-the-project
Acceptance:  tests/step_place.rs: one undo step takes the whole import back and redo restores it; a part with count 4 is one Part with four instances; layers are reused by name on a second import; the saved project reloads equal; Nest packs the placed parts; with operations on, the generated G-code of the plate fixture passes verify and its deepest Z per operation equals the detected depths; a refused batch changes nothing; golden drift: one new snapshot, explained in the commit
Verify:      shared contract
Evidence:    <at the end>
```

### S5 — Import dialog and documentation

`.step` / `.stp` in the file dialog, drop and start-up paths; a dialog that lists the parts grouped by thickness with count, size, features and notes, the skipped solids with their reasons, "drill up to", "make operations" and the stock-thickness offer; reading and detection on a background job (`jobs`).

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
