# Curves everywhere: one geometry model, curve-keeping tools and node editing

**Status:** approved by the maintainer on 23 December 2026: decisions AD1–AD8 as recommended ([recorded decisions](#recorded-decisions)). AC0 and AC1a have started; the other increments wait for the groups, layers and selection sprint (AD8). This is the successor to the [native curves sprint](native-curves.md) (CV0–CV4b, on `main` with #226): that sprint made exact line, arc and cubic Bézier contours a shape can hold and the CAM can cut within the job accuracy. This plan makes them what every shape is, and what every tool keeps.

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

What the model and the editor lack:

- **No curve intersection.** `src/curve/` can split a segment but cannot find where two segments cross; Trim and the crossing snap work on the flattened points (`trim.rs`, `curve/snap.rs`).
- **No stored node type.** Whether a node is smooth is read from its handles (`Contour::is_smooth`). "Make corner" is session state that lasts while the nodes are edited; nothing is saved; a symmetric node cannot exist.
- **A curve shape refuses the drawn-shape marks** (`cr`, `el`, `rc`, `pt` with `cv` fail to load), so a rounded rectangle that keeps its radius when resized, as the legacy one does (`shapes/edit.rs`), has no native form.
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
| AD8 | **When it starts** | all | AC0 and AC1a start now: they add tests and a new file in `src/curve/` that no open PR owns. Everything that touches the model, persistence, the shape tools or the canvas waits until the [groups, layers and selection sprint](groups-and-layers.md) (#277) is on `main`: GL3 owns the model and persistence, GL4b the tools, Trim and the curve commands. |

### Recorded decisions

| Date | Decision |
|---|---|
| 23 December 2026 | **AD1–AD8 approved as recommended** in the table above, with the instruction to start AC0 and AC1a. AD5 replaces the answer of 20 December 2026 on node types. AD7's text and trace change still waits for AC0's figures, which go back to the maintainer before AC5 is claimed; AD2's question of converting at load stays open until AC6's report. |
| 24 December 2026 | **AD7: text becomes curves** (AC5), on the condition that the V-carve speed-up of [text V-carve after sparse reading](#text-v-carve-after-sparse-reading) is in `main` first. The latency rule for text is that curves take no longer than text did on `main` 2679e13, on the 4-core host. AC5 itself still waits for its prerequisites, #277 among them. |
| 23 December 2026 | **The project format may be raised.** No real projects exist yet, so a newer format that older versions refuse is no obstacle. Format 5 holds the keys of this plan ([contract 2](#2-file-format-5)). |

## Contracts

### 1. One shape model

- A shape is either a curve shape (its contour is authoritative, its points derived) or a legacy polyline. This plan adds no third kind and keeps `LoopData::native`, `set_native` and `drop_native` as the only doors. A polyline is lifted with a new `LoopData::lift_native`: a contour of one line per point pair, the same closure, no point moved, `ce` absent. It refuses a drill point and a shape with a `fillet` or `fj` record it cannot carry over, with the reason.
- Decisions stay in core with tests; the GUI draws the core's answer. Every write is a named command through `Document`, one undo step per gesture.
- The CVD4 amendment stays: a tool that still cannot keep a curve runs, a notice names the shapes that became polylines and Undo restores them. Each increment of AC3 shortens that list and updates the tool's help text and `tests/curve_tools.rs`.
- The point budget stays: an edit that would take the project past `MAX_LOAD_POINTS` is refused.
- A shape that is in an operation keeps its operations, layer, name, start point and manual tabs through every edit here. Tabs and the start are remapped by measured arc length, as the native curves plan requires; an edit that splits a shape gives both pieces the operations of the source.

### 2. File format 5

- Two optional keys, both only on a curve shape: `n` inside `cv` (node types, one letter per node: `c`, `s`, `y`) and `pr` beside it (the primitive record).
- A file holding either key is written as `v = 5` by every writer (save, recovery, export). A file without them keeps the lowest version that holds it, as decision M14 and G11 say (4 with nested groups, 3 with curves, else 2), byte for byte. `CURRENT_VERSION` becomes 5.
- Validation is central, in `model::native`: a `pr` whose contour is not the one its record builds is refused, never repaired silently; `n` of the wrong length is refused; unknown letters are refused.
- `docs/legacy.md` gets no new import rule: nothing old is rewritten.

### 3. Curve intersection (`src/curve/intersect.rs`, new)

Built in AC1a; the module's doc comment is the full statement.

- Finds every meeting of two segments (line, arc, cubic in any pairing), of two contours and of a contour with itself, as parameters on both sides. Line and arc pairs are solved in closed form; a cubic on one line is read as that line. A pair with a real cubic is solved by subdivision: a pair of pieces is dropped only when their chords are farther apart than both pieces' proven distance from their chords, and each one left is refined.
- A reported point lies within 1e-9 mm of both curves at the parameters given (64 ε of the largest coordinate when that is more, beyond about 70 m). A parameter at a segment's end is exactly 0 or 1, and a meeting at a node is reported once, as the start of the segment that begins there.
- A meeting is a crossing, a touch (parallel tangents within 1e-6; two crossings the curves stay together between are one touch) or the two ends of a shared stretch: lines on one line, arcs of one circle, cubics that are pieces of one cubic. Curves that only run within the tolerance of each other give a touch or run out of work. A contour does not meet itself at the node two neighbours share.
- Work is bounded (`CrossLimits`) and cancellable; running out is an error, never a missing crossing.
- Tested against analytic answers (a line and a circle, two circles, graphs of polynomials with chosen roots, a looped cubic's double point, pieces of one cubic) and against an independent search on dense chords for random segments and contours.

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
- Reverse, split, node deletion, join and transforms carry the types with their nodes (`Remap`). A segment turned into a line or an arc makes its two nodes whatever the geometry then says.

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

- **One open contract at a time:** `src/model.rs`, `src/model/native.rs` and `src/persistence/` (AC1b, then AC2a; both after GL3 is on `main`); `gui/src/app/actions.rs` and the locale files (one GUI increment at a time); `gui/src/canvas/` (AC4a, then AC4b).
- **Parallel leaves:** `src/curve/intersect.rs` (AC1a); `src/trim.rs` (AC3a); `src/shapes/fillet.rs` (AC3b); `src/shapes/offset.rs` and `src/shapes/linked_offset.rs` (AC3c); `src/tools/combine.rs` (AC3d). AC3a to AC3d each add rows to `tests/curve_tools.rs`: serialize those edits or give each increment its own test file.
- **Overlap with open PRs,** checked on 23 December 2026: #277 and #289 (groups and layers: model, persistence, tools, Trim, curve commands, canvas picking) come first for everything but AC0 and AC1a. #297 splits `src/text.rs` into modules: AC5 starts after it. #290 and #295 (toolpath preparation) do not touch these files. Verify again at each claim.

## Ordered increments

| Step | What | Depends on | Size |
|---|---|---|---|
| AC0 | Baseline: what converting costs in program length, accuracy and time | AD8 | S |
| AC1a | Curve intersection | AD8 | M |
| AC1b | Node types in the contour, format 5, the core node edits | AD5, #277 on `main` | M |
| AC2a | Primitive records, native drawing tools, Convert to curve | AD1–AD4, AC1b | L, may split by tool |
| AC3a | Trim and the crossing snap keep curves | AC1a, AC2a | M |
| AC3b | Fillet, Chamfer, Dogbone and Linked Fillet make arcs | AC2a | M |
| AC3c | Offset and Linked Offset keep curves | AD6, AC1a, AC2a | L |
| AC3d | Combine keeps curves | AD6, AC1a, AC3c (shares the recovery) | L |
| AC4a | Edit points: types, bending, refit, delete segment, break, join, several shapes | AC1b, AC2a | L, may split |
| AC4b | Path tool: step back, continue, tangent arc | AC4a | S |
| AC5 | Text outlines, bitmap traces and generators make curve shapes | AD7 (answered), the V-carve speed-up, AC2a, #297 | M |
| AC6 | Closeout: CAM note, documentation, the report on converting at load | all | S |

AC3a–AC3d and AC4a can run side by side once AC2a has merged. AC1b through AC2a reach `main` together with at least one of AC4a's increments, so that a stored node type can also be set.

## AC0 figures

Measured on `main` b163d2e by `tests/all_curves_baseline.rs`, which holds every row to these figures; every row is the same on `main` 29a40fe. Each drawing is built three ways: **polyline** (what the tools make today), **lifted** (the same points as a curve shape of lines, AD2) and **curve** (what AD1, AD4 and AD7 will make). Gouge and excess are read from the final GRBL text against the analytic drawing, the worst of mm and inch, arcs off and on; lines are the program's length in mm. The V-carve's wall is measured 0.1 mm clear of sharp corners, which no cone reaches exactly.

| Fixture | Shape | Nodes | Gouge mm | Excess mm | Lines, arcs off | Lines, arcs on |
|---|---|---|---|---|---|---|
| Rectangle 80 × 50, outside | polyline | 4 | 0.0103 | 0.0004 | 106 | 70 |
| | lifted, curve | 4 | 0.0032 | 0.0004 | 202 | 118 |
| Rounded rectangle r 8, outside | polyline | 256 | 0.0204 | 0.0004 | 164 | 99 |
| | lifted | 256 | 0.0033 | 0.0014 | 514 | 274 |
| | curve | 8 | 0.0063 | 0.0004 | 241 | 137 |
| Rounded rectangle r 8, pocket | polyline | 256 | 0.0015 | 0.0199 | 225 | 134 |
| | lifted | 256 | 0.0018 | 0.0035 | 405 | 224 |
| | curve | 8 | 0.0006 | 0.0073 | 302 | 208 |
| Hexagon r 30, outside | polyline | 6 | 0.0106 | 0.0020 | 114 | 80 |
| | lifted, curve | 6 | 0.0029 | 0.0020 | 211 | 128 |
| Ellipse 80 × 50, outside | polyline | 1035 | 0.0203 | 0.0012 | 272 | 170 |
| | lifted | 1035 | 0.0051 | 0.0019 | 798 | 432 |
| | curve | 8 | 0.0056 | 0.0015 | 550 | 309 |
| Ellipse 80 × 50, pocket | polyline | 1035 | 0.0058 | 0.0198 | 892 | 386 |
| | lifted | 1035 | 0.0051 | 0.0037 | 1414 | 647 |
| | curve | 8 | 0.0051 | 0.0042 | 1189 | 540 |
| "Patio", Inter SemiBold 20 mm, V-carve | polyline | 1775 | 0.0015 | 0.0171 | 539 | 539 |
| | lifted | 1775 | 0.0014 | 0.0104 | 999 (inch 640) | 999 (inch 640) |
| | curve | 110 | 0.0021 | 0.0105 | 878 (inch 754) | 878 (inch 754) |

Cold generation, the median of nine paired runs in release (the ignored test `latency`, three rounds on one host, the last on `main` 29a40fe):

| Fixture | Polyline ms | Lifted | Curve |
|---|---|---|---|
| Rounded rectangle, outside | 0.35–0.59 | +140 to +158 % | −3 to +4 % |
| Rounded rectangle, pocket | 31–46 | −1 to +6 % | −76 to −78 % |
| Ellipse, outside | 0.9–1.6 | +49 to +55 % | −32 to −35 % |
| Ellipse, pocket | 50–69 | −1 to +4 % | −72 to −75 % |
| Text V-carve | 91–99 | −10 to +5 % | +22 to +37 % |

What they say:

- **Accuracy improves everywhere.** A polyline is cut within about 0.02 mm of the drawing (0.01 mm for straight-sided shapes, from the chords of the corner arcs); a curve shape within 0.008 mm, and a lifted polyline within 0.011 mm. A lifted polyline needs no arc recognition to be cut well.
- **Programs get longer, in the ramp.** A curve shape's ramp into the cut follows its corner arcs in chords at the job accuracy: the rectangle's program is 202 lines against 106 (118 against 70 with arcs on), and the final lap is the same four lines and four arcs either way. A lifted rounded rectangle or ellipse is two to three times as long as today's; drawn as a curve it is 1.4 to 2 times. Arcs in the ramp (helical moves) would remove most of it: a CAM follow-up, not part of this plan.
- **Curve pockets are faster to generate**, by about three quarters; profiles cost under a millisecond more.
- **AD7, text:** outlines taken from the font as curves V-carve 22–37 % slower cold on this fixture (five of six measurements 35–37 %), against the approved 5 % per fixture. Text lifted from today's points stays within it (−10 to +5 %) with the same wall accuracy (0.0104 against 0.0105 mm). The repository's own V-carve fixture (the Oval sign) is set in a single-line font, which has no outlines to convert, so this harness makes its own. Answered on 24 December 2026: text becomes curves, after the speed-up [below](#text-v-carve-after-sparse-reading).

### Text V-carve after sparse reading

How it works:

- **Fewer points.** `Contour::lower_sparse` makes each chord of a cubic as long as the tolerance allows, where `lower` halves the curve until every half fits. `vcarve/native.rs` reads V-carve and inlay regions with it at `READ_MM` 0.0007 mm (was 0.0005).
- **Side by side.** `medial::graphs` builds the medial axis of each separate component (a letter with its holes) in parallel and keeps the region's order, so the program does not depend on the number of cores. Letters that touch are one component.

Tried and left out:

- **Computing a letter once and copying it.** It saved up to about 20 % more on a line with many repeated letters. A copy is rounded to the grid twice, so its margin grows, and the ring was then left 0.0101 mm from its wall in inch, over the approved 0.0095 mm; the 150° bit gouged 0.00102 mm against 0.001 mm.
- **Reading at 0.001 mm.** Faster, but the ring in inch was 0.0107 mm from its wall.
- **The 32-bit Voronoi builder.** No faster.

Measured on 24 December 2026 with the same `latency` test, `main` 2679e13 against this change, two rounds each on a 4-core host (release without LTO), mm and inch together:

| Text, as curves from the font | Today's points, `main` ms | Curves, `main` ms | Today's points, now ms | Curves, now ms |
|---|---|---|---|---|
| "Patio", 20 mm | 67–87 | 101–121 | 33–37 | 26–29 |
| "Patio", 6 mm | 17–27 | 34–58 | 12 | 14–16 |
| A line of 23 characters, 8 mm | 113–129 | 218–254 | 60–64 | 65–73 |

- Curves now take less time than today's points do on `main`, on every fixture. Against points that gain from the side-by-side work too, large text is 15–30 % faster and small text up to 38 % slower (about 4 ms). On one core small text is slower than on `main`: 27–33 ms against 17.
- AC0's one text fixture hid the worst case: small text and longer lines were 91–119 % slower.
- The accuracy limits of `tests/curve_vcarve.rs` and of this harness hold unchanged, and no golden file changes.

## Rollback risks

- **Format 5 written by an intermediate build.** A file with `n` or `pr` cannot be opened by an earlier build. Accepted (recorded decision); each increment that adds a key lands with its reader and validation in the same PR.
- **A recovered curve that is wrong but plausible.** Contract 4's check against the kernel ring is the guard; a failed check falls back, it never ships a guess. Each of AC3c and AC3d adds an oracle row with an analytic answer (a slot's offset, two circles' union).
- **Programs change for new drawings.** A natively drawn rectangle is cut at the job accuracy, not with the polyline tolerances. AC0 states the difference before AD1 takes effect; goldens are unaffected because fixtures and the sample keep the legacy constructors.
- **Text V-carve gets slower.** [Sparse reading](#text-v-carve-after-sparse-reading) removes this on several cores; on one core small text stays slower. If a font shows worse, AC5 can ship without text.
- **Refit on delete surprises.** The refit is one undo step and the session shows the new curve before commit; the old behaviour (keep the outer handles) stays reachable as "Delete without refit".

## Work contracts

Copy the block into the PR description ([work contract](../engineering/development.md#work-contract)). `Target:` is `main` unless a sprint is authorized for this plan; `Base:` and `Evidence:` are filled in at claim and at the end.

### AC0: Baseline

```text
Scope:       Measure, on the unchanged parent, what a curve shape costs against the same shape as a polyline: program length, wall error and cold generation time for a rectangle, rounded rectangle, polygon, ellipse and a text V-carve, in mm and inch. No behaviour change.
Owns:        tests/all_curves_baseline.rs (new), tests/main.rs (one line), docs/plans/all-curves.md (the figures). Overlap with open PRs: none.
Depends on:  AD8.
Plan:        docs/plans/all-curves.md#ordered-increments
Acceptance:  The harness asserts the measured figures as thresholds, as tests/curve_baseline.rs does; the text figures are reported against the approved latency rule for AD7. Golden drift: none.
Verify:      leaf
```

### AC1a: Curve intersection

```text
Scope:       src/curve/intersect.rs: crossings of line, arc and cubic segments and of a contour with itself, as contract 3 states. No caller changes.
Owns:        src/curve/intersect.rs and src/curve/intersect/ (new), src/curve/mod.rs (the module line and re-exports), the `curve` row of docs/architecture/modules.md. Overlap with open PRs: none.
Depends on:  AD8.
Plan:        docs/plans/all-curves.md#3-curve-intersection-srccurveintersectrs-new
Acceptance:  Analytic oracles for every pairing; touches, node crossings and overlaps answered as specified; hostile-input and work-limit tests; every reported crossing of random segments and contours lies on both within 1e-9 mm, and none that dense chords see is missing. Golden drift: none.
Verify:      leaf
```

### AC1b: Node types and format 5

```text
Scope:       Optional node types on Contour with the rules of contract 5, their wire form `n`, format 5 and CURRENT_VERSION; core edits in curve::nodes (set type, refit on delete, delete segment, break, join) and their commands. No GUI beyond keeping today's actions working.
Owns:        src/curve/nodes.rs, src/curve/edit.rs, src/curve/ops.rs (Remap), src/model/native.rs, src/persistence/mod.rs, src/commands/curves.rs, src/why.rs (curve reasons). Overlap with open PRs: #277 (resolved by waiting for it).
Depends on:  AD5; #277 merged into main.
Plan:        docs/plans/all-curves.md#5-node-types, docs/plans/all-curves.md#2-file-format-5
Acceptance:  Round trip of every type through save, recovery and export; a file without `n` or `pr` byte-identical to the parent's; refusals for a wrong length and unknown letters; a contradicted type read as corner with no point moved; types carried through reverse, split, delete, join and every transform; delete segment and join keep operations, start and tabs. Golden drift: none.
Verify:      shared contract
```

### AC2a: Primitive records, native drawing tools, Convert to curve

```text
Scope:       The `pr` record (Rectangle, Ellipse, Polygon/Star) with rebuild on resize and typed values; native constructors beside the legacy ones; Rectangle, Ellipse, Polygon, Star and Line tools draw curve shapes; LoopData::lift_native, the Convert to curve command with optional arc and curve recognition, Convert to path, and lifting on edit. The legacy constructors and every fixture are unchanged.
Owns:        src/shapes/construct.rs, src/shapes/edit.rs, src/model/native.rs (pr), src/curve/fit.rs (new: recognition), src/commands/curves.rs, src/commands/drawing.rs, gui/src/canvas/draw.rs, gui/src/canvas/tools/shape.rs and line.rs, gui/src/dynin.rs, the inspector's shape section, actions and locales. Overlap with open PRs: verify at claim.
Depends on:  AD1–AD4, AC1b.
Plan:        docs/plans/all-curves.md#decisions-for-the-maintainer, docs/plans/all-curves.md#1-one-shape-model
Acceptance:  Each tool's preview equals the committed shape; a rounded rectangle resized one way keeps its radius and its arcs; an ellipse resized ten times has the `ce` of one build; a lifted polyline has the same points, area and program geometry within the figures AC0 set; recognition stays within its typed tolerance on a flattened circle and slot and reports it in `ce`; Finger joint and Fit joints accept a native rectangle; screenshots in both modes. Golden drift: none.
Verify:      shared contract
```

### AC3a: Trim and the crossing snap keep curves

```text
Scope:       Trim plans on exact crossings (contract 3) and makes curve pieces by Contour::split; the crossing snap reads the same crossings. A trim that meets a legacy polyline lifts it (AD2). Extend is unchanged.
Owns:        src/trim.rs, src/commands/trim.rs, src/curve/snap.rs, gui/src/osnap.rs, gui/src/canvas/tools/trim.rs. Overlap with open PRs: verify at claim.
Depends on:  AC1a, AC2a.
Plan:        docs/plans/all-curves.md#interaction
Acceptance:  Pieces of a trimmed circle, slot and cubic are curve shapes whose ends are on both shapes within 1e-6 mm; operations, start and tabs follow the pieces; the red preview is the committed result; no "became polylines" notice for Trim; tests/curve_tools.rs row updated. Golden drift: none.
Verify:      shared contract
```

### AC3b: Fillet, Chamfer and Dogbone make arcs

```text
Scope:       On a curve shape a fillet or dogbone inserts a circular arc tangent to both neighbours (closed form between lines and arcs; solved on the offsets where a cubic is involved, the cubic split exactly), a chamfer a line. The fillet record keeps the source contour so the radius stays editable; Linked Fillet gives a curve shape. A legacy shape is lifted first.
Owns:        src/shapes/fillet.rs, src/tools/corners.rs, src/model.rs (the Fillet record's source), src/shapes/linked.rs (fillet part). Overlap with open PRs: verify at claim.
Depends on:  AC2a.
Plan:        docs/plans/all-curves.md#1-one-shape-model
Acceptance:  A filleted rectangle is four lines and four arcs of the typed radius, tangent within 1e-9; Bore and Drill still read a native circle; changing the radius afterwards gives the same shape as filleting anew; a corner too short for the radius is refused as today; an on-line Profile of the result writes G2/G3 where the post allows. Golden drift: none.
Verify:      shared contract
```

### AC3c: Offset and Linked Offset keep curves

```text
Scope:       The recovery of contract 4 for offsets: lines, concentric arcs, corner arcs, fitted cubics with their bound; Sharp and Bevel corners at the curve's real corners as today. Linked Offset gives a curve shape, a circle's a circle. Fallback and notice as today when a ring fails the check.
Owns:        src/shapes/offset.rs, src/shapes/linked_offset.rs, src/tools/offset.rs, src/curve/recover.rs (new, shared with AC3d), tests/offset_curves.rs. Overlap with open PRs: verify at claim.
Depends on:  AD6, AC1a, AC2a.
Plan:        docs/plans/all-curves.md#4-curve-results-from-the-polygon-kernel
Acceptance:  A slot offset outwards is two lines and two arcs, exact; inwards past its width gives what the kernel gives; a cubic's offset is within its reported bound of the analytic offset; every case of tests/offset_curves.rs still passes with a curve result or its recorded fallback; timing of a large offset within the 5 % rule against the parent. Golden drift: none.
Verify:      shared contract
```

### AC3d: Combine keeps curves

```text
Scope:       The recovery of contract 4 for union, subtract and intersect: result runs become the sub-segments of the source curves between exact crossings. Fallback and notice as today.
Owns:        src/tools/combine.rs, src/curve/recover.rs (after AC3c). Overlap with open PRs: verify at claim.
Depends on:  AD6, AC1a, AC3c.
Plan:        docs/plans/all-curves.md#4-curve-results-from-the-polygon-kernel
Acceptance:  The union of two circles is two arcs meeting at the analytic crossings; subtracting a circle from a rectangle keeps the rectangle's lines and the circle's arc; touching and coincident edges fall back or resolve as the kernel does, never differently; Redo repeats the notice when a fallback happened. Golden drift: none.
Verify:      shared contract
```

### AC4a: Edit points

```text
Scope:       The Edit points interaction of this plan: type buttons and actions, Alt-drag and Shift-drag, bending a segment, refit on delete, delete segment, break, join, several shapes at once, own-node snapping, typed handle values. Core decides; the session draws and commits. May split into a types-and-handles PR and a topology PR.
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
