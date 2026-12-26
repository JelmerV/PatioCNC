# Curves everywhere: one geometry model, curve-keeping tools and node editing

**Status:** approved by the maintainer on 23 December 2026: decisions AD1–AD8 as recommended ([recorded decisions](#recorded-decisions)). AC0 and AC1a are on `main` (#300). AC1b to AC6 are a sprint, authorized on 25 December 2026 and [delivered in parts](#delivery-in-parts). AC1b and AC2a are on `sprint/all-curves` (#357, #360, #366). [AC2b](#7-node-ids-and-places) comes before AC3a. This is the successor to the [native curves sprint](native-curves.md) (CV0–CV4b, on `main` with #226): that sprint made exact line, arc and cubic Bézier contours a shape can hold and the CAM can cut within the job accuracy. This plan makes them what every shape is, and what every tool keeps.

## Outcomes and scope

The maintainer's request (23 December 2026): a curve is always better to work with than a polyline, because it stays configurable. So:

1. **Every drawn or generated shape is a curve shape.** Rectangle, Ellipse, Polygon, Star, Line, text outlines, traced bitmaps and the box and finger generators make native contours. An existing polyline becomes one on request, or when it is edited.
2. **The design tools keep curves.** Trim, Fillet, Chamfer, Dogbone, Offset, Combine and their linked forms give curve shapes, not polylines.
3. **Node editing as in a drawing program.** Corner, smooth and symmetric nodes that are stored and can be toggled; deleting a node without losing the shape; deleting a segment; breaking and joining; editing the nodes of several shapes at once; a Path tool that can step back and continue a path.

The model is LightBurn's, with Inkscape's node types: a Rectangle, Ellipse, Polygon or Text stays a live object with its own settings until its outline is edited, and underneath every shape is one path type. PatioCNC's path is richer than both, since it holds true circular arcs, which is what gives exact G2/G3.

### Exclusions

- No constraint solver, driving dimensions or parametric sketches ([future direction](product.md#future-parametric-design-not-scheduled)).
- No replacement of the polygon kernel (`geom::Kernel`, `clip`): CV4a's decision to keep it stands. Curve results are recovered around it ([contract 4](#4-curve-results-from-the-polygon-kernel)).
- No change to the accuracy budget, the post engine, `patio-verify` or the toolpath strategies, beyond one note ([AC6](#ac6-closeout)).
- No conversion of a polyline when a file is loaded, and no fitting of curves to a polyline without being asked (AD2). Golden G-code and `tests/data/tx35/` are untouched.
- Drill points stay points (`pt`). NURBS and rational splines are not editable: import keeps its rules.
- No layout redesign: controls go into the Design tools column, the context bar and the inspector the workspace packages built.

## Baseline

Read on `main` at `b163d2e`. The sources are [what the sprint taught](../engineering/lessons-native-curves.md#design-tools-on-a-curve-shape), [the feature page](../features/drawing.md) and the code named here.

| Area | Stays a curve today | Is or becomes a polyline today |
|---|---|---|
| Drawing | Path tool, Circle | Rectangle and rounded rectangle (`rc`), Ellipse (`el`), Polygon and Star, Line (`shapes/construct.rs`) |
| Generated | — | Text outlines (`text.rs` samples each glyph Bézier in 3 to 40 steps), bitmap trace (`bitmap/fit.rs` fits cubics, then flattens them), Box, Finger joint, Fit joints |
| Import | SVG and DXF with curves kept (the default) | DXF rational, high-degree and fit-point splines |
| Transforms | Move, Rotate, Mirror, Resize, Duplicate, Array, Parts, Nest, Align | — |
| Modify | Extend; Offset of a circle; Clean up joining curves with curves | Trim; Offset of any other curve; Combine; Fillet, Chamfer, Dogbone; Linked Offset and Linked Fillet results; joining a curve with a polyline |
| Polyline to curve | — | No command exists: every curve action refuses a polyline (`why::curves`) |

What the model and the editor still lack (AC1a to AC2a built the rest):

- **One shape at a time** in Edit points (`canvas.node_edit` holds one id). Deleting a node between two curves keeps the outer handles, so the shape changes. There is no delete segment, break at node or join of two ends.
- **Path tool:** Esc drops every node placed; nothing removes only the last one; an open path cannot be continued; an arc after a smooth node can kink.
- **Two regimes in CAM.** An operation of legacy shapes cuts with the polyline tolerances; one that cuts a native shape holds the job accuracy. A polyline a tool made from a curve is cut as a polyline, outside the budget.

## Decisions for the maintainer

All eight were approved as recommended on 23 December 2026 and are not reopened. The last column is what was approved.

| | Decision | Needed for | Approved |
|---|---|---|---|
| AD1 | **What the drawing tools make** | AC2a | Rectangle, Ellipse, Polygon, Star and Line make curve shapes from AC2a on. The legacy constructors (`new_rect`, `new_ellipse`, `new_polygon`, `loop_from`) stay for the sample builder, the fixtures and the tests (148 files call them), so no golden changes. |
| AD2 | **Existing polylines** | AC2a | Never converted on load. A new "Convert to curve" action turns a polyline into a contour of line segments, exactly (no point moves). Edit points and the curve-keeping tools convert a polyline they change the same way, in the same undo step. Recognising arcs and curves in a polyline is a separate option of that action with a typed tolerance, charged to the shape's bound `ce`. Converting changes what the shape is cut with (the job accuracy instead of the polyline tolerances); AC0 measures by how much. Whether a later version converts on load is decided on AC6's report. |
| AD3 | **Live primitives** | AC2a | A curve shape may carry a primitive record (`pr`): Rectangle (corner radius), Ellipse, Polygon (corners, star ratio). The record is authoritative for the outline: resizing or typing a value rebuilds the contour from it, so a rounded rectangle keeps its radius and an ellipse never accumulates error. An edit of the outline itself (a node, Trim, Fillet…) drops the record, and the shape is then a plain path; the inspector shows which it is. Text already works this way through its generator record. |
| AD4 | **Ellipse geometry** | AC2a | No new segment kind. An ellipse is the circle of two half arcs under an uneven scale, which `Contour::transformed` already turns into cubics within 0.001 mm (`TRANSFORM_TOL_MM`, added to `ce`). With AD3 it is rebuilt from the record at every resize. |
| AD5 | **Stored node types** | AC1b | Reopens the answer of 20 December 2026 ("geometry-derived, no schema change"). A contour stores an optional type per node: corner, smooth or symmetric. Absent (imports, files of today) means read from the geometry as now. A stored type the geometry contradicts is read as corner; loading never moves a point. |
| AD6 | **How Offset and Combine give curves** | AC3c, AC3d | Keep the polygon kernel for the topology and recover the curve from the sources ([contract 4](#4-curve-results-from-the-polygon-kernel)): a line gives a line, an arc a concentric arc, both exact; a cubic gives fitted cubics within a stated bound. A result that cannot be recovered and proven within tolerance stays the named polyline of today. No curved kernel. |
| AD7 | **Text and traces as curves** | AC5 | Text outlines and bitmap traces become curve shapes, which moves every text V-carve onto the native V-carve reading (CV3d). AC0 measures the cost on the repository's text fixtures against the latency thresholds [recorded for the native curves sprint](native-curves.md#recorded-decisions) (5 % cold per fixture, the V-carve exception apart) and brings the figures back before AC5 is claimed. |
| AD8 | **When it starts** | all | AC0 and AC1a at once; the rest after the [groups, layers and selection sprint](groups-and-layers.md) (#277), which is on `main`. |

### Recorded decisions

| Date | Decision |
|---|---|
| 23 December 2026 | **AD1–AD8 approved as recommended** in the table above, with the instruction to start AC0 and AC1a. AD5 replaces the answer of 20 December 2026 on node types. AD7's text and trace change still waits for AC0's figures, which go back to the maintainer before AC5 is claimed; AD2's question of converting at load stays open until AC6's report. |
| 24 December 2026 | **AD7: text becomes curves** (AC5), on the condition that the V-carve speed-up of [text V-carve after sparse reading](all-curves-figures.md#text-v-carve-after-sparse-reading) is in `main` first. The latency rule for text is that curves take no longer than text did on `main` 2679e13, on the 4-core host. AC5 itself still waits for its other prerequisites. |
| 25 December 2026 | **The sprint is authorized:** AC1b to AC6 on `sprint/all-curves`, without waiting for the [workspace sprint](workspace.md) (#353). Each task has a PR from `sprint-all-curves/<task>`, a fresh review and green CI before the coordinator merges it into the sprint branch, with at most three correction rounds. Only the maintainer merges to `main`, in the [parts](#delivery-in-parts) divided the same day. |
| 26 December 2026 | **Node ids come before AC3a** (AC2b): tabs and the chosen start are stored as shape, node and position along the edge, linked fillet corners as node ids. A tab whose edge is gone moves along the outline with a message, and goes only with its stretch or its shape. No compatibility with earlier PatioCNC files; PutiaCNC projects still open. |
| 25 December 2026 | **Projects saved with 0.10.0 don't need to keep opening:** format 6 gets no conversion from format 5. |
| 23 December 2026 | **The project format may be raised.** No real projects exist yet, so a newer format that older versions refuse is no obstacle. A new format number holds the keys of this plan ([contract 2](#2-file-format)). |

## Contracts

### 1. One shape model

- A shape is either a curve shape (its contour is authoritative, its points derived) or a legacy polyline. This plan adds no third kind and keeps `LoopData::native`, `set_native` and `drop_native` as the only doors. A polyline is lifted with a new `LoopData::lift_native`: a contour of one line per point pair, the same closure, no point moved, `ce` absent. It refuses a drill point and a shape with a `fillet` or `fj` record it cannot carry over, with the reason. As built in AC2a: a drawn legacy rectangle, ellipse or circle becomes its primitive when that lies within 0.01 mm of its points ([rules](../architecture/document.md)).
- Decisions stay in core with tests; the GUI draws the core's answer. Every write is a named command through `Document`, one undo step per gesture.
- The CVD4 amendment stays: a tool that still cannot keep a curve runs, a notice names the shapes that became polylines and Undo restores them. A shape of straight lines alone is not named: it has no curve to lose. Each increment of AC3 shortens that list and updates the tool's help text and `tests/curve_tools.rs`.
- The point budget stays: an edit that would take the project past `MAX_LOAD_POINTS` is refused.
- A shape that is in an operation keeps its operations, layer, name, start point and manual tabs through every edit here ([contract 6](#6-manual-tabs-and-the-chosen-start)); an edit that splits a shape gives both pieces the operations of the source. A join takes the first curve's flute flip.

### 2. File format

- Two optional keys, both only on a curve shape: `n` inside `cv` (node types, one letter per node: `c`, `s`, `y`) and `pr` beside it (the primitive record).
- There is one project format, now 6 ([G21](groups-and-layers-decisions.md#no-compatibility-with-earlier-patiocnc-versions)): AC1b raised `CURRENT_VERSION` once for both keys, and the samples and fixtures were saved again.
- Validation is central, in `model::native`: a `pr` whose contour is not the one its record builds is refused, never repaired silently (compared within 1e-6 mm, because sin and cos differ between computers); `n` of the wrong length is refused; unknown letters are refused.
- `docs/legacy.md` gets no new import rule: nothing old is rewritten.

### 3. Curve intersection (`src/curve/intersect.rs`, new)

Built in AC1a; the module's doc comment is the full statement.

- Finds every meeting of two segments (line, arc, cubic in any pairing), of two contours and of a contour with itself, as parameters on both sides: a crossing, a touch or the two ends of a shared stretch. A reported point lies within 1e-9 mm of both curves.
- Work is bounded (`CrossLimits`) and cancellable; running out is an error, never a missing crossing.

### 4. Curve results from the polygon kernel

For Offset and Combine. The kernel computes the result on the lowered points as today. Then, per result ring:

1. Each run of result points is matched to the source segment it lies on (Combine) or lies at the offset distance from (Offset), as `toolpath::native_arcs` already does for an operation's walls (`apply_walls`).
2. The run is replaced by the exact piece: the sub-segment between two crossings found by contract 3 (Combine), a parallel line or concentric arc (Offset of a line or arc), an arc about the corner (a round join), or cubics fitted to a cubic's offset with their bound added to `ce`.
3. The assembled contour is checked against the kernel's ring: within `shapes::CURVE_EDIT_TOL_MM`, same winding, same count of rings. If any ring fails, the whole result is today's polyline, with today's notice.

So the kernel decides what exists and the curve math decides where it is. The result can never be topologically different from today's.

### 5. Node types

- Corner: the handles are free. Smooth: the handles stay collinear through the node, each keeping its length. Symmetric: collinear and equal in length. Beside a line or an arc, a smooth node's one handle follows that segment's tangent (as `with_node_smooth` does now); symmetric is refused there, with the reason.
- The rules are core functions on `Contour` (`curve::nodes`); a drag in the GUI calls them every frame and commits the same contour.
- Setting a type moves handles only as far as the type needs: smooth turns them collinear about their mean direction, symmetric also gives them their mean length. Setting corner moves nothing.
- A contour stores a type for all its nodes or for none; an end of an open contour, and a node where no curve meets, is always a corner. As built in AC1b (`curve::nodes`): a node stored smooth beside a line or an arc keeps its handle on that segment's tangent, also when a node move or a new radius turns the segment; a handle dragged alone makes its node a corner; a symmetric node whose handles an edit made unequal (a split beside it) is smooth afterwards.
- Reverse, split, node deletion, join and transforms carry the types with their nodes (`Remap`). A segment turned into a line or an arc makes its two nodes whatever the geometry then says.

### 6. Manual tabs and the chosen start

As built in AC1b (`shapes::keep`, `commands::reshape`). [Contract 7](#7-node-ids-and-places) replaces rules 3 and 4 and the last paragraph.

1. **The edit says what became of each shape.** Every edit that replaces outlines states for each old shape: itself, these pieces, joined into that shape, a copy of that shape, or gone. The edit knows this. It is never guessed from distances.
2. **A tab goes only to what its own shape became.** It never goes to another shape, however near.
3. **The place on it** is the same segment and parameter where the segments are the same ones, the place the edit's own moves give (`Moves`, `Remap`), and otherwise the nearest place. A shape that lives on under its id keeps all its tabs.
4. **Distance only chooses among the pieces of the tab's own shape**, or shows that the part with the tab was cut away (Trim, Delete segment). Then the tab goes.
5. **Two tabs of one operation at one place of one shape are one tab.**
6. **The tab's operation cuts the shape the tab goes to**, linked or by layer. Only a linked shape can hold a tab, so a joined path that is cut by its layer is linked to the operation when it takes one over. What is cut stays the same.
7. **The chosen start follows the same rules.** An outline that is opened loses it, and gets none when it is closed again.
8. **Removing a duplicate changes nothing on the shape that stays**, which may be locked, in a locked layer or not selected. It takes the tabs of the operations it is linked to, because tabs are kept in the operation (for a shape in a group: in the group, which can then gain a tab). It does not take the start, and it is not linked to an operation: a tab of an operation that cuts it only by its layer goes.

In a drag every frame counts from the shape as it was when the drag began. A gesture can hold several edits (values typed in one field after another with Tab): each counts from where it began itself, after the ones before it (`Document::frame`).

Until AC2b, an outline made again from its source or settings keeps its id and every tab on it: a tab keeps its place in the shape's box and the start its part of the way round. Combine, Offset without the originals, Dogbones, Finger joints, an inlay plug made again and a text whose number of letters changes make new shapes, without the tabs and the start of the old ones.

### 7. Node ids and places

Design for AC2b, asked for by the maintainer on 26 December 2026; not built yet. Today a tab is stored relative to the shape's box, a start as a part of the way round and a picked corner as a point number. Every edit has to work them out again, and the reviews of #366 kept finding one more edit that did it wrong.

**Ids**

- Every node has a permanent number, unique in its shape: the nodes of a contour, and every point of a shape that is still a polyline. An edge is named by the node it leaves from. A polyline is not converted for this.
- A new shape has 1, 2, 3… in order. Only another order is saved, as runs (`ids`), so an imported or PutiaCNC outline needs nothing in the file. A new node gets a number above all in use.
- Move, resize, turn, mirror, reverse, node edits, conversion, grouping, linked and other copies, undo and save keep the numbers. When two shapes join, the second one's nodes get new numbers.
- `pts` and the contour can only be changed through functions that also take the ids and say what became of the edges. Another way in does not compile.

**Places**

- A tab and a chosen start are `{shape, node, at}`: the edge that leaves `node`, and how far along its length, 0 to 1. A linked fillet, a live fillet and a fitted joint hold node ids. The selection in Edit points does too.
- An edit that keeps an edge rewrites nothing. Reversing a shape turns `at` on its edges round, in one function.
- An edit that replaces edges returns stretches: this stretch of old edges is now that stretch of new edges, by share of length; or it was cut away; or it is gone while the shape lives on. Split, join, Simplify, Convert to curve and to polyline, deleting a node (two edges become one), Fillet and Chamfer (the parts cut off at a corner become the two halves of the new corner) are all this one form.

**What is kept** (these rules replace rules 3 and 4 of contract 6)

1. An edge that is gone while its shape lives on: its places move along the old outline to the nearest edge that survived, to the end of it that is reached first; at equal distances, forwards. No edge survived: the same share of the way round. One message says how many tabs moved and on which shape, and whether two became one or the start moved.
2. A stretch that was cut away (Trim, Combine, Delete segment) or a shape that is gone: its tabs go, and the start is automatic again, with a message. So does the start of an outline that is opened.
3. A corner of a linked fillet that no longer exists goes. The fillet goes on with its other corners, and is unlinked when none is left, with a message.
4. A box plate, a finger joint or a fitted joint made again: with as many points, the ids stay in order. Otherwise the same side and the same share of that side, on the outline as it is there now.
5. A text set again: a letter that stays keeps its tabs and start at the same share of the way round, in any font. Letters are matched from the front and from the back of the text. Each outline must know its letter for this; today they are matched only by their count, and a text of another length starts over. The kernel begins every outline at its lowest point and in one direction, so the share means the same place in each font (tried with three fonts).
6. A drawn polygon or star with another number of corners: the same share of the way round from the first corner, not the same side. From 24 sides to 6, sides 7 to 24 are gone, and all their tabs would end on one corner.

Every commit checks that all places exist. In tests a place that does not is a failure; in the app rule 1 applies.

**Known exceptions**, on a list in the random test, behave as today until the step that rebuilds them states its stretches and takes them off:

| Until | What | Today |
|---|---|---|
| AC3a | Trim | the nearest place on the pieces of the shape |
| AC3b | Dogbones | tabs and start are lost |
| AC3c | Offset without the originals, an inlay plug made again | tabs and start are lost |
| AC3c | Linked Offset made again | the same place in the box, and part of the way round |
| AC3d | Combine | tabs and start are lost |

Linked Offset waits because order is not enough for it. Its outline begins at the lowest corner, so with the source turned by 20 degrees it has as many points as before and another corner first. It needs the match of result edges to source edges, which AC3c builds (contract 4, step 1).

**What goes:** `u`, `v`, the start fraction, `corners` and `point_count` in the file; `shapes/numbers.rs`, `points_at_nodes`, the conversions of tabs and starts in `parts/`, `arrays.rs` and the generators, and of `shapes/keep.rs` all but the succession and what the exceptions use, which goes with them. A PutiaCNC tab is put on the nearest edge once, when the file is read. The format number goes up if part 1 is on `main` by then; earlier PatioCNC files are refused.

**The random test** runs series of edits on a mixed drawing (polylines, curves, primitives, text, a box, linked outlines; loose, in mirrored and nested groups, in linked copies) with undo, redo, save and reopen in between. Every edit command and tool must be in its list. After each step it finds every tab, start and rounded corner in space: on an edge the edit did not touch it did not move, under a transform it moved along, on a changed edge it is at the same share of it, and otherwise it is where the rules above put it and there is a message.

## Interaction

All in Design, through `ACTIONS`, the Edit points session and the Path tool's entry in `TOOLS`. Every action is in the Modify → Curve menu and the palette with its reason when greyed out; keys are chosen in the increment against `ACTIONS` and the session keys, and follow the [interface standards](../engineering/interface.md).

**Edit points (N)**

- Node type buttons for the selected nodes in the context bar: Corner, Smooth, Symmetric, showing the current type. They replace Make corner and Make smooth.
- Alt-drag a handle: that handle moves alone and the node becomes a corner. Shift-drag from a node without handles pulls a pair of handles out (its lines become curves).
- Drag a segment to bend it: a line becomes a curve, a curve changes its handles, an arc changes its radius. The nodes stay.
- Delete removes the selected nodes and refits: two curves become one whose end tangents are kept and whose handle lengths are fitted to the removed shape. It is an edit, and no tolerance is claimed. Today's joins for arcs of one circle and for lines stay.
- Delete segment (a segment, or two neighbouring nodes, selected): a closed shape opens there; an open one becomes two shapes.
- Break at node: one node becomes two ends. Join nodes: two selected ends become one node (at their middle), or are joined by a line; ends of two shapes make them one shape, which keeps the first shape's id and both shapes' operations.
- Several shapes at once: Edit points holds every selected curve shape; box selection picks nodes across them.
- A dragged node snaps to the other nodes of its own shape. The Edit curve window types a handle's length and angle. Make smooth and the type buttons say which nodes could not take the type.
- A polyline opened in Edit points is lifted to a curve of lines on its first edit (AD2); the separate point editor for polylines then only serves shapes that cannot be lifted.

**Path tool (B)**

- Backspace removes the last node placed; Esc still drops the path.
- A click on an end node of an open curve shape continues that shape; ending on another open end joins the two.
- An arc placed after a smooth node or a line leaves tangent to it when the pointer allows (a tangent arc by its end point), with the three-point arc as the other mode. The key that arms an arc is A.

**Drawing tools and the inspector**

- Rectangle, Ellipse, Polygon and Star show their record's values in the inspector (width, height, corner radius, corners, star ratio) and stay editable there until the outline is edited (AD3).
- "Convert to curve" on polylines, with "Recognise arcs and curves within" as its option; "Convert to path" drops a primitive record on purpose.

**Trim (X)**

- The pieces of a trimmed curve shape are curve shapes, cut at exact crossings. The crossing snap marker comes from the same crossings.

## Serial files and parallel boundaries

- **One open contract at a time:** `src/model.rs`, `src/model/native.rs` and `src/persistence/` (AC2b); `gui/src/app/actions.rs` and the locale files (one GUI increment at a time); `gui/src/canvas/` (AC4a, then AC4b).
- **Parallel leaves:** `src/trim.rs` (AC3a); `src/shapes/fillet.rs` (AC3b); `src/shapes/offset.rs` and `src/shapes/linked_offset.rs` (AC3c); `src/tools/combine.rs` (AC3d). AC3a to AC3d each add rows to `tests/curve_tools.rs`: serialize those edits or give each increment its own test file.
- **Overlap with open PRs,** checked on 26 December 2026. #353 (workspace) changes the window code, `src/tools/` and the translations: the sprint takes `main` in when it merges and resolves the conflicts. #324 (several sheets) changes `src/model.rs`, `src/persistence/`, `src/shapes/` and `src/tools/`, and raises the format too: whichever reaches `main` second takes the next number. Verify again at each claim.

## Ordered increments

| Step | What | Depends on | Size |
|---|---|---|---|
| AC0 | [Baseline](all-curves-figures.md): what converting costs in program length, accuracy and time | AD8 | S |
| AC1a | Curve intersection | AD8 | M |
| AC1b | Node types in the contour, a new format number, the core node edits | AD5, #277 on `main` | M |
| AC2a | Primitive records, native drawing tools, Convert to curve | AD1–AD4, AC1b | L, may split by tool |
| AC2b | [Node ids](#7-node-ids-and-places): tabs, starts and picked corners name a node instead of a box, a fraction or a number | AC2a | L, two PRs |
| AC3a | Trim and the crossing snap keep curves | AC1a, AC2b | M |
| AC3b | Fillet, Chamfer, Dogbone and Linked Fillet make arcs | AC2b | M |
| AC3c | Offset and Linked Offset keep curves | AD6, AC1a, AC2b | L |
| AC3d | Combine keeps curves | AD6, AC1a, AC3c (shares the recovery) | L |
| AC4a | Edit points: first types, handles and bending; then refit, delete segment, break, join, several shapes | AC1b, AC2a | L, two increments |
| AC4b | Path tool: step back, continue, tangent arc | AC4a | S |
| AC5 | Text outlines, bitmap traces and generators make curve shapes | AD7 (answered), the V-carve speed-up, AC2a, #297 | M |
| AC6 | Closeout: CAM note, documentation, the report on converting at load | all | S |

AC3a–AC3d and the rest of AC4a can run side by side once AC2b has merged.

### Delivery in parts

Each part gets its own closeout (leftovers and translations included), final review and PR to `main`. The next part is built while the maintainer reviews the previous one.

| Part | Steps | Branch | When |
|---|---|---|---|
| 1 | AC1b, AC2a and AC4a's first increment (node types, handles, bending a segment), so that a stored node type can also be set | `sprint/all-curves` (#356) | the maintainer merges it after the 0.10.0 release |
| 2 | First AC2b, then AC3a–AC3d, the rest of AC4a (refit on delete, delete segment, break, join, several shapes), AC4b | its own, started from the finished part 1 | from 31 December 2026 |
| 3 | AC5 and AC6, together with part 2 if that stays manageable | with part 2, or its own | last |

## Rollback risks

- **Format 6 written by an intermediate build.** A file with `n` or `pr` cannot be opened by an earlier build. Accepted (recorded decision); each increment that adds a key lands with its reader and validation in the same PR.
- **A recovered curve that is wrong but plausible.** Contract 4's check against the kernel ring is the guard; a failed check falls back, it never ships a guess. Each of AC3c and AC3d adds an oracle row with an analytic answer (a slot's offset, two circles' union).
- **Programs change for new drawings.** A natively drawn rectangle is cut at the job accuracy, not with the polyline tolerances. AC0 states the difference before AD1 takes effect; goldens are unaffected because fixtures and the sample keep the legacy constructors.
- **Text V-carve gets slower.** [Sparse reading](all-curves-figures.md#text-v-carve-after-sparse-reading) removes this on several cores; on one core small text stays slower. If a font shows worse, AC5 can ship without text.
- **Refit on delete surprises.** The refit is one undo step and the session shows the new curve before commit; the old behaviour (keep the outer handles) stays reachable as "Delete without refit".

## Work contracts

Copy the block into the PR description ([work contract](../engineering/development.md#work-contract)). `Target:` is `sprint/all-curves`; `Base:` and `Evidence:` are filled in at claim and at the end.

The contracts of AC0, AC1a, AC1b and AC2a are in their PRs (#300, #357, #360, #366).

### AC2b: Node ids and places

```text
Scope:       Contract 7, in two PRs. (1) The random test over every edit command with today's failures; then node ids, and tabs, start and corners through all ordinary edits, Fillet, Chamfer and Linked Fillet included, groups, copies and undo. (2) Finger joints, fitted joints, boxes and text. Each takes out what it replaces.
Owns:        src/model.rs, src/model/native.rs, src/persistence/, src/curve/, src/shapes/, src/commands/, src/parts.rs, src/parts/, src/arrays.rs, src/generators/, src/joints.rs, src/joints/, src/text/, gui/src/startpt.rs, gui/src/editpoints.rs, the tab and node tools in gui/src/canvas/. Overlap with open PRs: #324 and #353, verify at claim.
Depends on:  Part 1 finished; not before 31 December 2026, 04:00 Amsterdam time.
Plan:        docs/plans/all-curves.md#7-node-ids-and-places
Acceptance:  The random test passes with only the known exceptions of contract 7 on its list, and fails when a command is missing from it; every PutiaCNC fixture opens with its tabs where they were (0.001 mm); no box, fraction or point number of an outline is left in the file; a drag with 10,000 points and the size of a saved text project are measured before and after. Golden drift: none expected, each one explained.
Verify:      shared contract
```

### AC3a: Trim and the crossing snap keep curves

```text
Scope:       Trim plans on exact crossings (contract 3) and makes curve pieces by Contour::split; the crossing snap reads the same crossings. A trim that meets a legacy polyline lifts it (AD2). Extend is unchanged.
Owns:        src/trim.rs, src/commands/trim.rs, src/curve/snap.rs, gui/src/osnap.rs, gui/src/canvas/tools/trim.rs. Overlap with open PRs: verify at claim.
Depends on:  AC1a, AC2b.
Plan:        docs/plans/all-curves.md#interaction
Acceptance:  Off the exceptions list of contract 7. Pieces of a trimmed circle, slot and cubic are curve shapes whose ends are on both shapes within 1e-6 mm; operations, start and tabs follow the pieces; the red preview is the committed result; no "became polylines" notice for Trim; tests/curve_tools.rs row updated. Golden drift: none.
Verify:      shared contract
```

### AC3b: Fillet, Chamfer and Dogbone make arcs

```text
Scope:       On a curve shape a fillet or dogbone inserts a circular arc tangent to both neighbours (closed form between lines and arcs; solved on the offsets where a cubic is involved, the cubic split exactly), a chamfer a line. The fillet record keeps the source contour so the radius stays editable; Linked Fillet gives a curve shape. A legacy shape is lifted first.
Owns:        src/shapes/fillet.rs, src/tools/corners.rs, src/model.rs (the Fillet record's source), src/shapes/linked.rs (fillet part). Overlap with open PRs: verify at claim.
Depends on:  AC2b.
Plan:        docs/plans/all-curves.md#1-one-shape-model
Acceptance:  Off the exceptions list of contract 7. A filleted rectangle is four lines and four arcs of the typed radius, tangent within 1e-9; Bore and Drill still read a native circle; changing the radius afterwards gives the same shape as filleting anew; a corner too short for the radius is refused as today; an on-line Profile of the result writes G2/G3 where the post allows. Golden drift: none.
Verify:      shared contract
```

### AC3c: Offset and Linked Offset keep curves

```text
Scope:       The recovery of contract 4 for offsets: lines, concentric arcs, corner arcs, fitted cubics with their bound; Sharp and Bevel corners at the curve's real corners as today. Linked Offset gives a curve shape, a circle's a circle. Fallback and notice as today when a ring fails the check.
Owns:        src/shapes/offset.rs, src/shapes/linked_offset.rs, src/tools/offset.rs, src/curve/recover.rs (new, shared with AC3d), tests/offset_curves.rs. Overlap with open PRs: verify at claim.
Depends on:  AD6, AC1a, AC2b.
Plan:        docs/plans/all-curves.md#4-curve-results-from-the-polygon-kernel
Acceptance:  Off the exceptions list of contract 7. A slot offset outwards is two lines and two arcs, exact; inwards past its width gives what the kernel gives; a cubic's offset is within its reported bound of the analytic offset; every case of tests/offset_curves.rs still passes with a curve result or its recorded fallback; timing of a large offset within the 5 % rule against the parent. Golden drift: none.
Verify:      shared contract
```

### AC3d: Combine keeps curves

```text
Scope:       The recovery of contract 4 for union, subtract and intersect: result runs become the sub-segments of the source curves between exact crossings. Fallback and notice as today.
Owns:        src/tools/combine.rs, src/curve/recover.rs (after AC3c). Overlap with open PRs: verify at claim.
Depends on:  AD6, AC1a, AC3c.
Plan:        docs/plans/all-curves.md#4-curve-results-from-the-polygon-kernel
Acceptance:  Off the exceptions list of contract 7. The union of two circles is two arcs meeting at the analytic crossings; subtracting a circle from a rectangle keeps the rectangle's lines and the circle's arc; touching and coincident edges fall back or resolve as the kernel does, never differently; Redo repeats the notice when a fallback happened. Golden drift: none.
Verify:      shared contract
```

### AC4a: Edit points

```text
Scope:       The Edit points interaction of this plan: type buttons and actions, Alt-drag and Shift-drag, bending a segment, refit on delete, delete segment, break, join, several shapes at once, own-node snapping, typed handle values. Core decides; the session draws and commits. Two PRs: types, handles, typed handle values, own-node snapping and bending (part 1), then the topology edits and several shapes at once (part 2).
Owns:        gui/src/canvas/tools/node.rs and curve_nodes.rs, gui/src/editpoints.rs, gui/src/app/curve_edit.rs, gui/src/canvas/palette.rs, actions and locales; core queries it needs in src/curve/nodes.rs. Overlap with open PRs: verify at claim.
Depends on:  AC1b, AC2a.
Plan:        docs/plans/all-curves.md#interaction
Acceptance:  Mouse, keyboard-only, modifier, undo, redo, Esc and locked-shape tests for every gesture; the drawing during a drag is the curve committed; one undo step per gesture; nothing reachable only by a shortcut; screenshots in light and dark and at the minimum workspace width. Golden drift: none.
Verify:      shared contract if core changes; otherwise leaf plus screenshots
```

### AC4b: Path tool

```text
Scope:       Backspace steps back one node; continuing and joining open curve shapes; the tangent arc and the A key. No change to what a finished path is.
Owns:        gui/src/canvas/tools/path.rs, src/curve/pen.rs, src/commands/curves.rs (continue and join), actions and locales. Overlap with open PRs: verify at claim.
Depends on:  AC4a.
Plan:        docs/plans/all-curves.md#interaction
Acceptance:  A path stepped back to nothing leaves no shape and no history; a continued shape keeps its id, operations and tabs; a tangent arc is tangent within 1e-9; the preview is the committed contour. Golden drift: none.
Verify:      shared contract if core changes; otherwise leaf plus screenshots
```

### AC5: Text, traces and generators

```text
Scope:       Text outlines keep the font's lines and curves (quadratics raised to cubics, exactly); a bitmap trace keeps the cubics it fits; Box, Finger joint and Fit joints output curve shapes (lines, and arcs for dogbones). Single-line text stays lines. Regeneration and the generator records are unchanged.
Owns:        src/text.rs (or its modules after #297), src/bitmap/fit.rs, src/generators/text.rs, src/generators/boxes.rs, src/generators/fingers.rs, src/tools/fingers.rs, src/tools/boxes.rs. Overlap with open PRs: #297 (resolved by waiting for it).
Depends on:  AD7 (answered 24 December 2026: text becomes curves), the V-carve speed-up on main, AC2a, AC3b (dogbone arcs).
Plan:        docs/plans/all-curves.md#decisions-for-the-maintainer
Acceptance:  A glyph's contour equals the font's outline exactly; "To outlines" gives editable curve shapes with far fewer nodes than points today (stated in the PR); text V-carve rows of tests/curve_vcarve.rs within their thresholds; latency within the rule AD7 records; generator fixtures that are regenerated on purpose have every changed golden explained. Golden drift: explained in commit, only for regenerated generator and text fixtures.
Verify:      integration
```

### AC6: Closeout

```text
Scope:       A typed note when a V-carve or Inlay falls back to the polyline reading because one of its shapes is not a curve (the silent fallback the sprint left open); docs/features/drawing.md, the lessons page and the tour (gui/src/tour.rs); the measured report for converting polylines at load (AD2), brought to the maintainer.
Owns:        src/toolpath/strategy/vcarve/native.rs (the note), src/toolpath/ diagnostics, docs/features/, docs/engineering/lessons-native-curves.md, ROADMAP.md, this plan. Overlap with open PRs: verify at claim.
Depends on:  AC1a through AC5.
Plan:        docs/plans/all-curves.md#ordered-increments
Acceptance:  The lost-curve notice list holds only the cases this plan leaves (a failed recovery, DXF splines import cannot keep); every design tool has a row in tests/curve_tools.rs that it keeps the curve; full gate on the candidate SHA. Golden drift: none.
Verify:      integration
```

## Definition of done

- Every tool in the Design stage makes or keeps a curve shape, or names the reason it could not in the message bar, with Undo.
- A node's type survives save and load, and Edit points can set it, bend, delete, break and join across shapes.
- Legacy fixtures and their G-code are byte-identical; every new figure is asserted in a test; machine validation is reported separately as performed or owed.
