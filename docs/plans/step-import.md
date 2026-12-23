# STEP import of flat parts

**Status: approved. S1 and S2 are built (`src/step/`, not reachable from the app); S3 is next and needs the D7 files to finish.** The maintainer approved [decisions](#decisions-for-the-maintainer) D1–D6 as recommended on 23 December 2026. The D7 files do not exist yet: they come before S3 is finished, and S1 and S2 use small synthetic fixtures.

Cabinets and furniture are designed as 3D assemblies in SolidWorks or Fusion, and cut as flat panels. Today each panel is exported as a DXF and every pocket and bore depth is typed again. This plan reads the assembly's STEP file, finds the flat parts, and puts them on the stock with their operations at the right depths.

## What the user does

1. File → Import, or drop a `.step` file. One window opens.
2. **Parts**, grouped by thickness. The group that matches the stock is ticked; hardware and sculpted parts are folded away under "Not sheet parts" with their reasons. Each part shows its name, size, quantity (from the assembly, editable) and notes.
3. **Picture** of the selected part as it will lie on the machine, features coloured by kind with their depths written in. Two buttons: **Flip** (cut from the other face) and **Turn** (lay it on another face), for the cases the automatic choice gets wrong.
4. **Operations**, one line each: kind, depth, tool, how many shapes, and a note where something needs attention. Every line is ticked by default and its tool can be changed.
5. **Import** places the parts on the stock in rows, links the ticked operations, and selects the parts. The whole import is one undo step.

The common case is steps 1 and 5. Everything the import decided is visible before it is applied, and nothing is cut that the window did not list.

## Scope

- Read STEP (ISO 10303-21 text; AP203, AP214 and AP242 exact B-rep) from SolidWorks and Fusion.
- For every solid: is it a sheet part, how thick, which face up, and its outline, bores, pockets and cut-outs with their depths. Later (S6): chamfers and countersinks.
- Place the chosen parts as linked Parts with their quantity, and link suggested operations with the detected depth and a fitting tool.

## Exclusions

- No B-rep kernel and no solid computation: no booleans on solids, no surface intersection, no sectioning. A part that needs one is refused with its reason.
- No 3D toolpaths. A sculpted part is listed as not a sheet part; the STL / OBJ relief import is unchanged.
- No link back to the CAD file: a changed design is imported again.
- No tessellated AP242, no surface-only models, no compressed `.stpZ`, no PMI, colours or materials.
- Later, each its own decision: roundovers with a matching concave arc bit, cutting back-side features ([double-sided work](product.md#deferred-interaction-and-design-ideas)), several sheets and thicknesses in one project, grain direction, part labels, merging solids that are equal in shape but modelled separately, re-import that keeps operations.
- No change to the project file format, `model`, `ids`, `document`, `history` or `expand`.

## Existing owners this plan reuses

| Need | Owner | Use |
|---|---|---|
| Importer registration, file dialog, drop and start-up paths | [editing phase 6](editing.md#phase-6--importers-import-passes-and-checks-m) and its [import contracts](editing.md#import-and-overlay-contracts) | STEP is one more importer returning a typed artifact (flat parts, not a drawing). If phase 6 has not landed when S5 starts, S5 adds one dispatch branch as an adapter and phase 6 moves it. |
| Polygon unions, offsets and containment | `clip` (`i_overlay`) | Regions per depth. |
| Curve flattening tolerance | `dxf` (`TOL` 0.02 mm) | Same tolerance for edge curves. |
| Linked Parts and instances | `parts`, [document and geometry](../architecture/document.md#data) | A panel that occurs four times is one Part with four instances; its shapes carry their operations. |
| Operations, their defaults and corner relief | `shapes::add_operation`, `opkind` | Suggested operations are ordinary operations. |
| Rows of boxes on the stock | `nest::nest` | First placement; Modify → Nest by outline stays the user's next step. |
| Placing an import as one undo step | `commands::generate::place_import` | Pattern for `place_panels`. |
| Hostile-input limits | [reliability R5.2](reliability.md#r52--property-and-hostile-input-coverage), `tests/hostile.rs` | The reader gets the same treatment as the other parsers. |

## Contracts

### What is read

A Part 21 file is a table of numbered entities. The reader resolves only what the detection needs:

- **Units**: the length unit of each representation context, converted to millimetres. A file without a resolvable length unit is refused.
- **Structure**: products and their names, the shape representation of each, and assembly occurrences (`NEXT_ASSEMBLY_USAGE_OCCURRENCE`, mapped items), used only to name parts and count them. A representation the file gives to an occurrence or to a detail shows a part again and does not count. Where the file leaves a count open, a warning says so. Placement in the assembly is not needed: each solid is analysed in its own coordinates.
- **Topology**: `MANIFOLD_SOLID_BREP` and `BREP_WITH_VOIDS`, their shells, faces, bounds, loops, oriented edges, edge curves and vertices, with every sense flag applied. A shell in which an edge is not used exactly twice is refused: it is not a closed solid. So is a flat or round face whose bounds go round it the wrong way, and faces that do not face the same way; only a face of the kind "other" is turned to match its neighbours, because it has no side of its own here and OpenCascade writes the bounds of some round fillets the wrong way round.
- **Surfaces**, only to classify a face: `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SURFACE_OF_LINEAR_EXTRUSION`; every other type is "other". No surface is evaluated.
- **Curves**, to flatten the bounds of every face that is not a wall: `LINE`, `CIRCLE`, `ELLIPSE`, `B_SPLINE_CURVE_WITH_KNOTS` (rational included), `POLYLINE`, and the `SURFACE_CURVE` / `SEAM_CURVE` wrappers through their 3D curve.

Fail closed: an entity the detection needs but the reader does not support refuses that solid by name and type ("Side panel: edge curve OFFSET_CURVE_3D is not supported"); the other solids still import. Nothing is approximated silently.

Limits: 64 MB of input, 2 million entities, 16 million values, nesting and reference depth 64, 100,000 solids, and one budget for the points and the work of all solids together, because many solids in a file may share one large curve. Measured on a 63 MB file of 1.3 million entities (489 copies of the `shapes.step` fixture): 2 to 3 seconds in the test build and 270 MB of memory. Beyond a limit the import is refused; no input panics, loops or allocates without bound.

Three limits of what is read: a file has to be UTF-8 (an old file with a bare Latin-1 character in a name is refused), and `HYPERBOLA` (a flat face cutting a countersink) is an unsupported curve. An edge no longer than 0.02 mm (the tolerance) between two vertices refuses its solid as well. The D7 files show whether any of these occurs in practice.

### What counts as a sheet part

For a direction `n`, a face is a **floor** when it is a plane with normal `±n`, a **wall** when its normal is perpendicular to `n` everywhere (a plane, a cylinder with axis `n`, an extrusion along `n`), **sloped** when its normal keeps one constant angle to `n` (a tilted plane, a cone with axis `n`), and **other** otherwise.

1. **Orientations.** Every direction that is the normal of a planar face, with floors on both sides, is a candidate. Each valid candidate gives one way to lay the part down; the detection returns them all, best first: thickness equal to the stock's, then fewer faces that cannot be machined, then the smallest thickness. Turn in the window steps through them.
2. **Thickness** is the distance between the outermost floors.
3. **Footprint.** The bounds of every face that is not a wall are projected along `n` and united. Its outer boundary is the outline; its holes go through. Because sloped and other faces are included, a roundover or chamfer never shrinks the outline.
4. **Floors by depth.** Floors of one height and side are united, so faces a CAD program split come back as one. Outer and inner bounds are decided by containment, not by the file's `FACE_OUTER_BOUND` flag.
5. **Features**, seen from the face that is up, named after the operation that usually cuts them and no finer:
   - **bore**: a recess whose boundary is one full circle, to a depth or through.
   - **pocket**: any other recess to a depth, whatever its shape. A slot, a dado, a groove and a rebate are pockets.
   - **cut-out**: any other opening that goes through.

   Depth always counts from the top face, also for a bore in the floor of a pocket. A pocket keeps its islands.
6. **What limits the tool** is measured on each pocket and cut-out: the narrowest width and the smallest inside corner radius. A pocket of one constant width also carries that width and its centre line.
7. **Open sides.** Where a pocket's boundary lies on the outline (a dado running out of the edge, a rebate), that stretch is marked open. An open side has no wall, so the cutter must run past it; [placing](#what-reaches-the-project) extends the shape there.
8. **Which face is up**: the one with more recess area; none on either side, the face as modelled. The other face's features are kept as back-side features, so Flip is a swap and a mirror, not a new detection.
9. **Frame.** Right-handed seen from above, so a part is never mirrored by accident. The longest straight edge of the outline lies along X.

A solid is **not a sheet part**, with the reason shown, when:

- it has no valid orientation (a sphere, a wedge);
- it is taller than wide: the footprint's shorter side is less than the thickness in every orientation (a dowel, a screw);
- it has an **undercut**: floors facing up overlap in projection (a T-slot);
- a sloped or other face is not an **edge treatment**. An edge treatment stays within one thickness of a wall in projection (a roundover, a chamfer, a countersink). A sculpted seat fails this; a slat with rounded edges passes.

An edge treatment does not stop the import: the part comes in with its full outline and a note counting the faces that will not be machined (until S6 for chamfers and countersinks).

**Self-check.** Floors facing up, together with the projections of edge treatments, must tile the footprint within tolerance, and so must the floors facing down. The outermost floors must face outwards: S2 refuses a plane or a cylinder that contradicts its own bounds, edges or neighbours, but not a cone, not a solid or a hollow that is inside out as a whole, and not an arc whose `EDGE_CURVE` runs the wrong way (it reads as the rest of its circle). A failure refuses the part as misread; it is never imported on a guess.

Tolerances: directions equal within 0.01°, heights within 0.01 mm, curves flattened to 0.02 mm, points snapped to the project's 1/1000 mm.

### The result

`step::import(bytes) -> Result<StepParts, String>` is pure: no project, no file access, no GUI types.

```text
StepParts { solids: Vec<Solid>, warnings }
Solid     { name, count, lays: Vec<FlatPart> (best first; empty = not a sheet part), reason }
FlatPart  { thickness_mm, size_mm, outline, up: Side, down: Side, notes }
Side      { bores:   [(centre, diameter_mm, depth)],
            pockets: [(depth_mm, region, open_sides, min_width_mm, min_corner_radius_mm, slot: (width_mm, centre_line)?)],
            cutouts: [(region, min_width_mm, min_corner_radius_mm)] }
depth = Through | To(mm from the top face)
```

`FlatPart::flipped()` swaps the sides and mirrors. Order is deterministic: solids by first appearance in the file, features by depth then position.

### Suggested operations

`step::suggest(parts, tools, stock) -> Vec<Suggestion>` is a pure core function. Features of the chosen parts that share kind, depth and tool become one suggestion, so twenty panels give a handful of operations, not a hundred.

| Feature | Operation | Depth | Tool, from the project's tools |
|---|---|---|---|
| Bore, a flat-ended tool of its diameter exists | Drill | its depth, or through | that tool |
| Bore, otherwise | Bore | its depth, or through | the largest end mill smaller than the circle |
| Pocket of one width, an end mill of that width exists | Profile on the line, along the centre line | its depth | that end mill |
| Pocket, otherwise | Pocket | its depth | see below |
| Cut-out | Profile inside | through | see below |
| Outline | Profile outside, tabs on | through | the tool a new profile gets by default |

- **Depth is always the detected one.** A feature to a depth gets that depth; a through feature is cut through the stock the way a profile made by hand is. It is never left at an operation's default.
- **Tools are chosen, never invented.** For a pocket or cut-out: the largest end mill that fits the narrowest width and whose radius is no larger than the smallest inside corner, so the corners come out as drawn. If none is that small, the largest that fits the width, with the note "corners stay rounder than drawn (radius 3 mm instead of 1.5)". If none fits the width, no operation is made and the line says "needs an end mill of 4 mm or smaller".
- **Sharp inside corners** (radius 0, as joinery is usually modelled) cannot be cut. The line says so and offers the operation's existing dogbone or T-bone corner relief, off by default because it changes the shape.
- **A match** is a diameter equal within 0.05 mm (proposed). Drill plunges whatever tool it is given, and the tool library has no separate drill shape, so "a drill" here is a flat-ended tool of exactly the bore's diameter.
- **Order**: bores, pockets, cut-outs, outline last, so nothing is cut on a part that is already free.
- Each suggestion can be unticked or given another tool; a tool that does not fit is refused with the same reason, not accepted with a warning.

### What reaches the project

`commands::generate::place_panels(doc, parts, choices)` writes one undo step through `Document`:

- One `PartDef` per chosen part, named after the product, with the chosen quantity of instances. Instances are packed on the stock in rows (`nest::nest`, the Nest tool's default gap); those that do not fit go beside the stock in a row, and the message says how many.
- **Shapes link to their operation directly** (`LoopData.ops`), not through a layer, and each shape is named for what it is: `Outline`, `Pocket 6 mm`, `Bore ⌀5 through`. The name keeps the depth readable in the object list when a feature has no operation.
- **Layers by kind only**, found by name or made: `Outline`, `Cut-outs`, `Pockets`, `Bores`, and a hidden `Back side` for the other face's features, which no operation cuts. Six layers at most, however many depths there are.
- **Operations** are named the same way (`Pocket 6 mm, 6 mm end mill`). Their settings start from `shapes::default_op_params` for their tool, not from the last operation in the list as one added by hand does (`shapes::new_op_params`), so the same file gives the same operations in any project; the suggestion then sets kind, depth, tool, side and tabs. An operation already in the project whose settings all equal those this import would give a new one takes the new shapes, so a second import does not double the list; one the user has changed is left alone and a new operation is made.
- **Open sides are extended.** A pocket's open stretch is moved outward by the diameter of its suggested tool, so the cutter leaves the edge clean with that tool or any smaller one. A slot cut on the line is its centre line, an open shape, extended the same way at an open end. The extension lies in the kerf of the outline cut; when it is wider than the Nest gap the window says which gap is needed.
- Circles stay circles; a bore that is drilled becomes a drill point.
- The stock is not changed. When the chosen thickness differs from `stock.t`, the window says what follows (a 6 mm pocket in an 18 mm model leaves 11.6 mm in a 17.6 mm sheet, not 12) and offers to set the stock to the model's thickness, as a separate visible choice.

A wrong depth is the safety risk of this feature. Depths are shown in the picture, on every suggestion and on the operations; the self-check refuses a misread part; the existing checks for cuts beyond the stock apply; the G-code read-back is unchanged. Nothing here is machine validation.

### Chamfers and countersinks (S6)

A sloped edge treatment that meets a floor along its upper edge is a **chamfer** (on the outline, in a cut-out or on a pocket edge); a full cone around a bore is a **countersink**. Both carry the angle to `n` and the height; chamfers of one angle and height along connected edges are one feature, including the cone segments round rounded corners. They join `Side`, the picture, and two suggestion rows:

| Feature | Operation | Depth | Tool |
|---|---|---|---|
| Countersink | Drill | `D / (2 tan α)` for top diameter `D` and half angle `α`, corrected for a tip radius | a V-bit of the cone's angle |
| Chamfer | [Chamfer](cam.md#chamfer-a-new-strategy-through-the-registry) | set by that operation from the chamfer's height | a V-bit of the chamfer's angle |

The angle must match within 0.5°: a 90° countersink is not offered a 60° bit, and the line names the angle needed. A chamfer's shape is the edge it breaks; the Chamfer operation owns the offset and the extra depth. Countersinks follow their bore and chamfers come before the cut-outs and the outline. Layers `Countersinks` and `Chamfers` are added.

## Decisions for the maintainer

**Approved by the maintainer on 23 December 2026: D1–D6, as recommended below.** D7: there are no real STEP files yet; the maintainer supplies them before S3 is finished. Until then the fixtures are small and synthetic, under `tests/data/step/`, with any script that generated them kept beside them.

| | Decision | Recommendation |
|---|---|---|
| D1 | Own narrow reader, or a crate | **Own reader in `src/step/`.** `opencascade` (LGPL-2.1) needs a C++ build, against the pure-Rust core and the Flatpak's offline build. `truck-stepio` and `ruststep` (Apache-2.0, last released 2024-09) bring a kernel this plan does not use; their coverage of SolidWorks and Fusion exports was not evaluated. The detection needs face bounds only: a few thousand lines, no new dependency. |
| D2 | Panel as a linked Part, or a plain group | **Always a Part**, also for a quantity of one, so quantity is one rule and a correction reaches every copy. |
| D3 | How depths reach operations | **Operations linked to the shapes, suggested and ticked by default**; layers only by kind. A layer per depth was considered and dropped: a cabinet would add a dozen layers, and a layer's name would go stale when its operation's depth is edited. |
| D4 | Several thicknesses in one file | **One thickness per import**, because a project has one stock. The group matching the stock is ticked; the others are imported into another project. To be reopened once a project can have [several sheets](sheets.md#decisions) (MSD9, after MS6). |
| D5 | Edge treatments | **Never refuse a part for them.** Chamfers and countersinks become features in S6; roundovers and full-thickness bevels stay a note. |
| D6 | The other face | **Automatic face choice with Flip and Turn in the window**; back-side features on a hidden layer until double-sided work exists. |
| D7 | Real fixtures | The maintainer supplies a few SolidWorks and Fusion exports of their own designs that may be published under the repository's licence: a cabinet carcass with hardware, a panel with pockets, dados and shelf-pin bores, deck-furniture slats with rounded edges, a multibody part, an inch-unit file. Synthetic fixtures are written by hand or generated once with an OpenCascade-based tool, with the script kept beside them. |

## Increments

A usable import lands with S5; S6 adds edge features and is the only increment that waits for other work.

Serial files: `src/lib.rs` (one `pub mod step;` line, S1), `src/commands/generate.rs` (S4), `gui/src/app/files.rs` and the action catalogue (S5; overlaps editing phase 6, so only one of the two is open at a time). `src/step/` is owned by one increment at a time: S1 → S2 → S3 → S4. S5's window can be designed once S3 freezes `FlatPart`. No overlap with Ext 4d, the next editing step (`gui/src/canvas/`). When this plan was written (base `9c0b359`), no open PR touched the files the increments own: #156 adds a roadmap line next to the one this plan's PR rewrites (a textual conflict in `ROADMAP.md`, resolved by keeping both lines) and #157 changes the Bore section of `cam.md` (merges cleanly).

Rollback: every increment is additive. S1–S4 are unreachable from the app until S5, so reverting S5 removes the feature from users without touching the core.

### S1 — Part 21 reader

Tokenizer, entity table (simple and complex instances, typed and untyped parameters, references, enumerations, omitted and derived values), typed accessors that return an error naming the entity, the limits.

```text
Base:        <origin/main SHA at claim>
Scope:       A Part 21 entity reader in src/step/; no geometry, no project or GUI code.
Owns:        src/step/, tests/step_read.rs and its line in tests/main.rs, the STEP case in tests/hostile.rs, tests/data/step/, the `pub mod step;` line in src/lib.rs; overlap with open PRs: check at claim
Depends on:  decisions D1–D6 approved (23 December 2026; D1 decides this increment)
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
Owns:        src/step/, tests/step_solids.rs and its line in tests/main.rs, tests/data/step/; overlap with open PRs: check at claim
Depends on:  S1
Plan:        docs/plans/step-import.md#what-is-read
Acceptance:  tests/step_solids.rs: millimetre, inch and metre files give the same solid; a full circle, a circle in two halves, an arc of each sense, an ellipse and a rational B-spline flatten within 0.02 mm of the analytic curve; a nested assembly counts occurrences by multiplication; an unsupported curve and an open shell each refuse their solid by name and keep the others; golden drift: none
Verify:      leaf
Evidence:    <at the end>
```

### S3 — Sheet-part detection

The rules of [what counts as a sheet part](#what-counts-as-a-sheet-part), `step::import`, and `examples/step_parts.rs`, which prints every solid with its lays, features, depths and reasons, so real exports can be tried before any window exists.

```text
Base:        <origin/main SHA at claim>
Scope:       FlatPart detection and step::import; no project or GUI code; sloped faces are edge treatments only.
Owns:        src/step/, tests/step_flat.rs and its line in tests/main.rs, tests/data/step/, examples/step_parts.rs, the module map row; overlap with open PRs: check at claim
Depends on:  S2; the D7 files supplied
Plan:        docs/plans/step-import.md#what-counts-as-a-sheet-part
Acceptance:  tests/step_flat.rs: a plate with a pocket with an island, a slot, a dado open at both edges, a rebate, a through slot, a bore in a pocket floor and bores to a depth and through gives exact thickness, depths, diameters, centres, widths, corner radii and open sides; the same part in an arbitrary orientation gives the same result; an L-shaped part is not mirrored, and flipped() mirrors it and swaps the sides; split coplanar faces unite; a 10 × 18 strip offers both lays, the stock's thickness first; a slat rounded on all four edges keeps its full outline with a note; a T-slot, a sphere, a wedge, a dowel and a sculpted seat are not sheet parts, each with its reason; a part altered to break the self-check and a part that is inside out are refused; every D7 file gives the part count, quantities and thicknesses the maintainer states; order is stable across runs; golden drift: none
Verify:      leaf
Evidence:    <at the end>
```

### S4 — Suggestions and placing

`step::suggest` and `commands::generate::place_panels`.

```text
Base:        <origin/main SHA at claim>
Scope:       Operation suggestions and a core command that places chosen parts as Parts with linked operations; no GUI, no model or file-format change.
Owns:        src/step/suggest.rs, src/commands/generate.rs (the new command), tests/step_place.rs and its line in tests/main.rs, one fixture project under tests/data, its golden case (tests/golden.rs, tests/golden/<case>/); overlap with open PRs: check at claim
Depends on:  S3
Plan:        docs/plans/step-import.md#suggested-operations
Acceptance:  tests/step_place.rs: every row of the suggestion table; the corner rule (fits the corner, rounder with its note, no tool with its reason); the sharp-corner note; features of several parts with one kind, depth and tool give one suggestion; a refused tool change. Placing: one undo step takes the whole import back and redo restores it; quantity 4 is one Part with four instances; parts that do not fit are beside the stock and counted; a second import reuses an untouched operation and leaves an edited one alone; the saved project reloads equal; Modify → Nest packs the placed parts; a refused batch changes nothing. Cutting: the generated G-code of the plate fixture passes verify, its deepest Z per operation equals the detected depth of every bore and pocket, and the simulated stock has no material left at an open side; golden drift: one new snapshot, explained in the commit
Verify:      shared contract
Evidence:    <at the end>
```

### S5 — Import window and documentation

The window of [what the user does](#what-the-user-does); `.step` / `.stp` in the file dialog, drop and start-up paths; reading and detection on a background job (`jobs`) that can be cancelled.

```text
Base:        <origin/main SHA at claim>
Scope:       The STEP import window and its dispatch; user documentation. The window shows and collects choices; every decision is the core's.
Owns:        gui/src/stepimport.rs, the STEP branch in gui/src/app/files.rs and its action, docs/features/text-and-import.md, README.md import list, CHANGELOG.md, locale strings; overlap with open PRs: editing phase 6 (serialized: whichever is open first finishes first)
Depends on:  S4
Plan:        docs/plans/step-import.md#what-the-user-does
Acceptance:  GUI tests: the window in every size and unit (audit); the stock's thickness group is ticked, or the largest group with the mismatch stated; Flip and Turn change the picture and the suggestions together; a file with no sheet part says why; a large file keeps the window responsive and can be cancelled; applying does exactly what the lists showed, in one undo step; every greyed-out control says why. Screenshots of the window and of an imported, nested cabinet for the maintainer; golden drift: none
Verify:      leaf, plus the shared-process gate if the window adds process-wide state
Evidence:    <at the end>
```

### S6 — Chamfers and countersinks

[As above](#chamfers-and-countersinks-s6), across detection, suggestion, placing and the window.

```text
Base:        <origin/main SHA at claim>
Scope:       Chamfer and countersink features with their V-bit suggestions; roundovers and bevels stay notes.
Owns:        src/step/ (the edge features), src/step/suggest.rs, tests/step_edges.rs and its line in tests/main.rs, the two rows in gui/src/stepimport.rs, docs/features/text-and-import.md; overlap with open PRs: check at claim
Depends on:  S5; the Chamfer operation of the CAM plan, for the chamfer row (the countersink row does not wait for it)
Plan:        docs/plans/step-import.md#chamfers-and-countersinks-s6
Acceptance:  tests/step_edges.rs: a 45° and a 30° chamfer on an outline, in a cut-out and on a pocket edge, and a 90° countersink, give exact angle, height, diameter and edge; a chamfer round a rounded corner is one feature with its straight neighbours; a full-thickness bevel stays a note; a matching V-bit is suggested and a 60° bit is refused for a 90° cone with the angle named; the countersink G-code read back gives the analytic tip depth for a sharp and a round-tipped bit; a chamfer gets a Chamfer operation on a V-bit of the detected angle, its width set from the detected height (`h tan α`) and its side from the edge, ordered before the cut-outs and the outline; golden drift: none
Verify:      shared contract (placing changes)
Evidence:    <at the end>
```

## Risks

- **Exporter variety.** Real files differ from the standard's examples (mapped items, multibody parts, faces split at seams). S3 does not close without the D7 files, and `examples/step_parts.rs` lets more files be tried cheaply.
- **A misread depth.** Covered by the closed-shell test, the self-check, exact-value tests, depths shown before applying and the existing stock-depth checks. A first cut from an imported assembly is still the user's air cut to make.
- **The automatic face or lay is wrong** for a part (a good face that must be down, a strip cut on edge). Flip and Turn are the answer; the automatic choice is never the only one.
- **Large assemblies.** Measure reading and detection on the largest D7 file in S3 and record it with the [benchmarks](../reference/benchmarks/README.md) only if it exceeds a second.
- **Scope pull toward a kernel.** Each request for a case that needs solid computation is a refusal with a reason, not a feature, unless this plan is revised.
