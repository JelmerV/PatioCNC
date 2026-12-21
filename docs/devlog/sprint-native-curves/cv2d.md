# Native curves, CV2d: curve authoring, increment 1 (the Path tool)

[Package contract](../../plans/native-curves-work.md#cv2d--curve-authoring-and-editing-interaction). Built on CV2a's
native shapes and commands and on U2a's canvas (the tool registry `TOOLS`, typed `CanvasEvent`s and `CanvasKey`s). Per
the maintainer's decisions ([Recorded decisions](../../plans/native-curves.md#recorded-decisions)) the tool has a button
in today's palette (U2b moves it to its tools column later) and is visible to everyone, not behind the opt-in
curve-keeping import setting.

## What was built

- **Core, `curve::pen`.** A node is a point and an optional outgoing handle; a node with a handle is smooth and
  symmetric (its incoming handle is its point reflected through the outgoing one). `pen::contour(nodes, closed)` makes
  the one validated contour: a line between two corners, a cubic when either end has a handle (an end point stands in for
  a missing handle), and when closing a segment back with the last node's outgoing and the first node's incoming handle.
  Degenerate input is settled there: a handle on its node is a corner, a node on the one before it merges into it (the
  later handle wins), a closing node on the first merges into the first, fewer than two nodes is `TooFewNodes`, a closed
  shape under 1e-6 mm² is `NoArea`, and the rest is `Contour::validate`'s refusal. `pen::with_live` is the preview: the
  placed nodes plus the one the pointer would place, through the same function.
- **Core, `commands::curves::add_contour`.** Now puts the shape on the layer every drawn shape goes on
  (`document::new_shape_layer_in`: none on the first layer, else the active one). It wrote `Some(active_layer)`, so a
  native shape drawn on the first layer would have saved a `lay` that a drawn polyline does not.
- **GUI, `canvas/tools/path.rs`** with its `TOOLS` entry after Line, `Mode::Path`, the action `ToolPath` ("Path / curve",
  key B, in the Draw menu and the palette search), its icon, hint and the `PenInput` state on the canvas (nodes and the
  running drag). A click places a corner; a press-drag places a smooth node at the press, the drag setting its handle;
  points snap through the Line tool's rule (`draw::point_after`, which `line_point` now calls with the Line tool's
  points), handles through the same snapping with Shift keeping them to eight directions from their node. Enter, a
  double click or a right-click ends the path open; C, a click on the first node or a drag from it closes it (a click
  closes only when the closed shape is valid; C on a path with no area makes it open, as the Line tool does with two
  points). Esc drops the nodes and leaves no history. The commit is `App::add_contour` → `commands::curves::add_contour`,
  one undo step, the shape selected, back to Select; a refused edit (past the point budget) is said in the message bar.
- **Preview.** The contour of `pen::contour`/`with_live`, lowered to a quarter pixel, in the preview colour (the active
  operation's or the accent), the nodes (the first a little larger), the handles of the node being dragged, else of the
  last node, and the live segment's length beside the pointer.
- **Tile Fill.** The Path tool keeps Tile Fill's "Edit tile" open, as the other drawing tools do, so a custom tile master
  can be drawn with curves (not covered by a test).
- **Review of #255.** Replacing the project (new, open, recovery, a sample) now drops the nodes placed so far, as it drops
  the Line tool's points (`a_new_project_drops_the_nodes_placed_in_the_old_one`). Entering or leaving a Part's editing
  still keeps both, as before this increment.
- `PATIOCNC_PATH=x,y,hx,hy,…` sets the tool up mid-drawing for screenshots ([screenshots](../../screenshots.md)).

## Tests

- `curve::pen::tests` (5): lines only; smooth nodes give cubics with symmetric handles and a smooth tangent; closing
  (corners, smooth ends, a two-node lens); degenerate cases; the preview with a live node equals the commit for every mix
  of node kinds and prefix length.
- `commands::tests::curve_commands::an_added_contour_goes_on_the_layer_new_shapes_go_on`.
- `canvas::tools::tests::path` (8): click-click-Enter makes an open native contour of lines, selected, one undo step
  (undo removes it, redo brings the exact curve back); a press-drag makes a smooth node and cubics on both sides; the
  preview with the pointer's next node is the shape made; closing by C, by a click on the first node and by a drag from
  it, and ending open by a double click and a right-click, with two corners never closing; Esc leaves no shape and no
  undo step; Shift keeps nodes and handles to eight directions and Alt leaves the grid; a drawn path saves as a version 3
  file with `cv` and no `pts`, and opens with identical segments; a new project drops the nodes placed in the old one.
- The registry tests now list Path (every mode has a tool, picking it clears the selection, the right-click is its own
  as Line's) and the usage action list (`tests/data/usage/actions.txt`) has `ToolPath`.

## Screenshots

Light, dark, and the smallest workspace (1354 × 640) in light and dark, with a path of a corner, a smooth node, a corner
and a node whose handle is being dragged: the curve, its nodes and the dragged node's two handles show in the preview
colour, the Path button is active in the palette next to Line, and its hint fits the status bar at the smallest width.

## Left for later increments

- The node tool for native shapes: drag nodes and handles, split, delete, convert a segment's kind (arc included),
  reverse, open and close (`set_contour`, `reverse_curves` are ready in core).
- Arc segments while drawing, and native circles (CV2d may draw them, per the maintainer).
- Typed values for the Path tool (the Line tool's typed-value panel); snapping to curve points (nodes, tangents).
- Inspector values for native shapes, and tooltips that tell an exact curve from a polyline.

# Increment 2: node editing on native shapes

Built on increment 1 (#255) and CV2a's commands. Per the maintainer's decisions the node editor is the existing Edit
points tool and session (no new palette button), visible to everyone; a lossy edit runs and the notice names it, and an
edit past the point budget is refused.

## Before

Edit points on a native shape edited its derived points: a slot-like shape of four segments offered 183 of them (the
0.005 mm lowering) as editable points, and the first moved point made the shape a polyline (the CV2a notice "A curved
shape became a polyline. Undo brings its curves back."). Simplify in the window did the same.

## What was built

- **Core, `curve::nodes`.** `Contour::nearest` (segment, parameter, point, distance: exact for lines, by angle for arcs,
  dense samples refined by Newton steps for cubics); `segs_of_node`, `segs_at` and `handles_at`; `is_smooth` and
  `with_handle_smooth`; `with_nodes_moved`; `without_nodes`; `with_seg_kinds` (with the `Remap` of the nodes);
  `with_arc_radius`. New `CurveError`s `TooFewNodes`, `NoArea`, `RadiusTooSmall`. `why::curves`, `curve_close`,
  `curve_segments` and `curve_edit` give the greyed-out and refusal reasons.
- **GUI, `canvas/tools/curve_nodes.rs`.** The Edit points session hands over to it when the shape is native
  (`App::edited_curve`): the hooks for events, keys, Esc, cursor and paint described in [drawing](../../features/drawing.md).
  A drag keeps the contour it began with in `NodeDrag::Curve` / `CurveHandle` and makes every frame from it, set with
  `set_contour(.., continuous)`; the frame's `end_continuous` records it as one step. A frame that would make no valid
  curve is skipped (the curve stays at the last good one). Esc during a drag is `cancel_continuous`.
- **GUI, `app/curve_edit.rs`.** `set_curve`, `edit_curve` (a refusal says `why::curve_edit`), and the runs of six new
  actions (Modify → Curve, the palette, the Edit points window): segments to lines, arcs or curves; reverse; open or
  close; convert to polyline. The Edit points window on a curve (`editpoints::curve_dialog`) types the selected node's X
  and Y and its arc's radius as frames of one step, and shows the actions; Simplify is not offered on a curve.
- **Locks.** `enter_node_edit` now says why for a locked shape too (it said it only for a linked result).
- **Point tools.** Fillet and chamfer, Linked Fillet and Tile Fill read the picked points while points are edited; on a
  curve the picked nodes are not points of the outline, so they work on the whole shape.
- **#255 nits.** A drag from the first node closes only when the closed shape is valid, as a click does; on two corners
  it places a node. The Path tool's hint says Shift as the Line tool's does.
- The action tests moved to `app/actions/tests.rs` so the list could grow under its size ceiling.

## Decisions to revisit

- **Smooth or corner is read from the geometry**, not stored: a node is smooth when the handles of the two cubics at it
  point opposite ways within about half a degree. Dragging one handle of a smooth node turns the other, keeping its
  length (not its symmetry: a Path-tool node stops being symmetric once one handle is dragged). A node between a cubic
  and a line or arc has no constraint. There is no gesture or action yet to break a smooth node into a corner (or make a
  corner smooth); converting the segment to a line and back to a curve does it. A stored node mode would need a schema
  change.
- **Delete** joins the two segments into one: two cubics into one cubic with the outer handles (not a refit), two arcs of
  one circle turning one way into that arc (so deleting a split node restores the arc), anything else a line. An open
  contour's end node takes its segment. A contour keeps two nodes, a closed one an area of 1e-6 mm².
- **Split** is at the nearest point of the clicked segment (within 6 px), the curve unchanged; within 8 px of a node the
  click selects the node instead.
- **Segment kinds** change on every segment that touches a selected node. A line becomes a quarter-circle arc turning
  counter-clockwise; a cubic the arc through its ends and its middle; an arc becomes cubics within 0.005 mm, at least
  one piece per quarter turn, so a quarter circle can become two pieces with a node between them (corrected in
  increment 3, which also derives the tolerance from the job accuracy). The conversion is the
  person's choice, so the bound `ce` is not increased.
- The window is drawn where Edit points always is; at 1354 × 640 it covers the left part of the drawing.

## Tests

- `curve::tests::nodes` (8): nearest point against dense sampling on every kind and past an arc's end; moving several
  nodes; smooth handles (both handles, a corner, a handle on its node, across a closed seam); deletion rules (lines,
  cubics, a split arc restored, mixed, end nodes, node 0 of a closed contour) and refusals; segment kinds with the node
  remap; arc radius, the long way round kept, too small refused. `why::tests::the_curve_actions_say_what_to_select`.
- `canvas::tools::tests::nodes` (10): nodes and handles shown (cursor over a node, a segment, a handle once its node is
  selected) with the hint; a node drag and a smooth handle drag, each one step with the drawing during the drag equal to
  the curve kept, and Shift on a handle; Esc during a drag leaves no step; split by click on a line and an arc, delete
  restoring the curve, a refused delete with its reason; arrows; segments to arcs, curves and lines through the actions
  and their greyed-out reasons; reverse, open/close and convert to polyline, each undone to the curve; a locked curve
  refused with the reason; an edited curve saved and opened identical. The legacy point editor's tests are unchanged.
- `canvas::tools::tests::path::a_drag_from_the_first_of_two_corners_places_a_node_as_a_click_would`.
- `editpoints::tests::the_curve_window_changes_nothing_by_being_shown`: drawing the Edit curve window wrote X and Y back
  through a work-zero round trip that is not exact, a phantom undo step every frame; it now writes only a typed axis (fails
  without the fix).
- `tests/data/usage/actions.txt` lists the six new actions.

## Screenshots

Light and dark at 1920 × 985, and light and dark at 1354 × 640, of a closed shape of a cubic, two lines and a half circle
with nodes 0 and 1 selected (`PATIOCNC_NODE_EDIT=0` on a version 3 project): the cubic's two handles with their lines,
corners as squares, the selected nodes filled, the Edit curve window with "4 nodes, 2 selected", the segment and curve
buttons and the hint in the status bar. At the smallest width the window covers the left of the drawing.

## Left for later

- Snapping to curve points (nodes, tangents, arc centres) for the other tools, and object snap to a curve's nodes while
  its own nodes are dragged (today the edited shape is skipped, as for points).
- Native circles and arcs while drawing; typed values in the Path tool.
- Breaking or making a smooth node (a stored node mode, or a modifier); a handle's length and angle typed.
- Curve / polyline tooltips and inspector labels.
- A refit (rather than the outer handles) when a node between two cubics is deleted.

# Increment 3: snapping to curves, curve labels, the #256 review items

Built on increments 1 (#255) and 2 (#256). The tools stay visible to everyone; a lossy edit still runs and is named after
it; an edit past the point budget is still refused.

## Before

- **Snapping** read a native shape's derived points as a polyline's (`osnap::points_of`). Along an arc the middles of the
  0.005 mm flattening's chords were offered as midpoints once a chord was three reaches long (a slot with ends of radius
  100 mm offered 316 of them), the nodes where a line meets an arc without turning were not offered (a vertex had to turn
  25° to be a corner), and no arc centre was offered.
- **Arc → curves** used a fixed 0.005 mm (`ARC_TO_CUBIC_MM` in the GUI) and nothing told the person: at the finest job
  accuracy (0.005 mm) one conversion would have spent the whole budget.
- The object list and the inspector called a curve "Shape" or "Open path", as a polyline.

## What was built

- **Arc → curves within the source share, said (core `commands::curves`).** `set_seg_kinds` changes the segment kinds at
  the selected nodes with `arc_to_cubic_tolerance`: the source share of the project's job accuracy (`Budget::source`, a
  quarter: 0.005 mm at the default 0.02 mm, 0.00125 mm at the finest 0.005 mm; the default's share when the project's
  value is out of range). `Contour::with_seg_kinds` now returns the largest deviation of the arcs it approximated. The
  "Segments to curves" tip states the tolerance in the unit shown (`Action::tip_with`, a tip with a project value, used
  by the menus and the action's buttons), and after a conversion that approximated an arc the message bar says "The arcs
  became curves within 0.005 mm of them. Undo brings the arcs back."
- **`ce` is kept.** The conversion is the person's deliberate choice: from then on the cubics are the design, as the plan
  allows for a deliberate conversion "with an explicit user-visible indication" (the tip beforehand, the message after,
  Undo). Adding the deviation to `ce` would make CAM warn about a shape the person chose, and with a tolerance of the
  source share a single conversion stays within what CAM would accept from an import anyway.
- **S-shaped cubic to an arc.** A cubic whose middle lies on its chord became the counter-clockwise quarter circle a line
  becomes; it now becomes the arc through its ends and its point farthest from the chord (of 64 samples, the first of
  equals, so its first lobe). Only a straight cubic still becomes the quarter circle.
- **Review nits.** Reverse remaps the selected nodes only when the edited curve is in the selection. A typed arc radius
  under half the chord says why in the message bar (`App::type_arc_radius`, said once while it is the message shown, as a
  dragged value is refused every frame). `CurveCommandError::NotEditable` and the new `Curve` variant display their
  reason translated (`tr(why)`), not as the English key inside a translated sentence. The docs say "at least one piece per
  quarter turn" and that a handle within 8 px of its node needs a zoom to grab.
- **Snapping to the curve (core `curve::snap`).** `Contour::snap_points` and `snap_points_near(p, r)` give every node,
  every arc's centre (once per circle) and the centre of a closed contour's bounds, every segment's midpoint at half its
  arclength (a line's and an arc's middle; a cubic's found on 256 chords, then evaluated on the curve, so it is on the
  curve), and each arc's quadrant points strictly inside it, in the arc's direction. A cubic whose control box is out of
  reach is not measured, so the per-frame query stays cheap. `osnap::points_of` uses them for a native shape; crossings
  with other shapes are still found on the flattened points (within the lowering tolerance); legacy shapes are unchanged.
  Two marker kinds: `Node` (drawn and ranked as a corner, so a smooth node is not called a corner) and `Quadrant` (drawn
  and ranked as a midpoint). The marker is the hit that was used, as before.
- **Labels (core `objects`).** A native shape is a "Curve" (`shape_kind`: "Curve 1" in the object list, "curve" in the
  history) with the Path tool's icon (`RowKind::Curve`), and where the kind is shown (the inspector's subtitle, the object
  list's tooltip) with its makeup: "Curve (2 lines, 1 arc, 1 curve)" (`shape_kind_text`, `curve_makeup`). A legacy shape
  keeps its name; after "To polyline" the shape reads as "Shape" or "Open path" again.
- `PATIOCNC_POINTER_MM=x,y` rests the pointer on the drawing for screenshots of a snap marker (`scenes/pointer.rs`, from
  `raw_input_hook` only); the canvas keeps its view's origin (`CanvasState::view_origin`) for it.

## Tests

- Core (9 new): `curve::tests::snap` (5: a slot's nodes, centres, midpoints and quadrants; circles of arcs, clockwise and
  short arcs, open contours; a cubic's midpoint at half its length, not its middle parameter; no snap point from the
  flattening; the points near a place equal the filtered snap points);
  `curve::tests::nodes::an_s_shaped_cubic_becomes_an_arc_through_its_first_lobe` (and the segment kinds test checks the
  returned deviation and a finer tolerance); `commands::tests::curve_commands::an_arc_becomes_cubics_within_the_source_share_of_the_job_accuracy`
  (default, finest and out-of-range accuracy, `ce` kept, a refusal with its reason) and
  `a_refused_curve_command_says_its_reason_in_the_language_in_use` (pseudo-language, in a child process);
  `objects::tests::a_curve_says_it_is_one_and_what_it_is_made_of`.
- GUI (8 new): `canvas::snap_curve_tests::cases` (4: the Line tool snaps to an arc's centre, a node, a line's and an
  arc's midpoint, with the marker; quadrant points; a flattening vertex and, zoomed in, a chord's middle are not offered
  while a polyline of the same points offers the middle — fails without the fix; the Path tool snaps to a centre and a
  node); `canvas::tools::tests::nodes::reversing_another_curve_keeps_the_edited_curves_nodes` (fails without the fix),
  `the_curves_tip_states_the_tolerance` (mm, a finer accuracy, inches), and the segment kinds test checks the message;
  `editpoints::tests::a_radius_too_small_is_refused_and_said`; `scenes::pointer::tests::the_pointer_scene_reads_two_finite_numbers`.

## Screenshots

Light and dark at 1920 × 985 of the Line tool with three points placed and the pointer resting near a curve's arc: the
"Centre" marker on the arc's centre and the live segment ending there, and the "Midpoint" marker on the arc's middle. Light
and dark at 1920 × 985 and at 1354 × 640 with the curve selected: "Curve 1" and "Curve 2" in the object list with the Path
tool's icon, and the inspector's "Curve 1" over "Curve (2 lines, 1 arc, 1 curve) · Layer 1", whole at the smallest width.

## Decisions to revisit

- **Midpoint of a cubic at half its length**, not at its middle parameter (which is what `Contour::eval(i, 0.5)` gives and
  what a split at the middle would use).
- **`Node` and `Quadrant` marker kinds** reuse the corner's and the midpoint's marker and rank; legacy circles still call
  their quadrants "Midpoint".
- **No snap "on the curve"** (nearest point on an edge): object snap has no such kind for polylines either; `Contour::nearest`
  is ready if one is added. Tangent points and crossings computed on the curve itself are not done.
- **The arc tolerance follows the job accuracy at the time of the conversion**; changing the accuracy later does not
  convert again (the cubics are the design).

## Review of #257

- **Snapping cost (blocking).** `snap_points_near` dropped duplicate arc centres by scanning every centre kept so far,
  before the reach filter, so a contour of many arcs on their own circles (a bulged DXF polyline) cost the square of
  their number on every frame, wherever the pointer was: 99 ms a frame for 8000 arcs. A centre out of reach is now dropped
  first (`many_arcs_on_their_own_circles_stay_cheap_and_keep_only_centres_in_reach`: 20 000 arcs, fails without the fix).
- The makeup's separator is translated (`"{list}, {item}"`), and the stated tolerance is rounded up at its last decimal,
  so it is always a true bound (`fmt_fine_len`, moved next to its one user to keep `widgets.rs` within its size).
- `docs/testing.md` was at its size limit: the screenshot sections moved to [screenshots](../../screenshots.md), and the
  test that every `PATIOCNC_*` switch is documented reads both pages.
- `Contour::snap_points` (no reach) measures every cubic; its doc now says so and points per-frame callers at
  `snap_points_near`.
- Left as it is: the conversion message says "arcs" for one arc too (the command does not count them).
- Cycle 2: dropping duplicate centres among those within reach was still quadratic (about 0.6 s a query zoomed far out
  over a dense contour of arcs). Fixed in increment 4 with a grid of cells (see below).

## Left for increment 4

- Arc segments while drawing in the Path tool; typed values in the Path tool.
- Native circles from the Circle tool.
- Breaking or making a smooth node: by the maintainer's decision of 20 December 2026, Make corner and Make smooth
  actions, geometry-derived (no stored node mode, no modifier).
- Snapping to a curve's nodes while its own nodes are dragged (the edited shape is skipped, as for points).

# Increment 4: native circles, Make corner and Make smooth, Path arcs, the #257 cycle 2 items

The last increment of CV2d. The maintainer's decisions of 20 December 2026 ([Recorded
decisions](../../plans/native-curves.md#recorded-decisions)): the Circle tool draws native circles now, and smooth and
corner nodes get two geometry-derived actions.

## What was built

- **Native circles.** `Contour::circle_of(c, r)` is the exact circle of two half arcs (bulge 1 each, from the point at
  0°), the form `Contour::circle` reads back; `commands::curves::add_circle` adds it as one undo step ("Add circle").
  The Circle tool, a typed circle, and an ellipse in a square box (Shift, or typed) all go through `App::add_circle`; the
  preview is `shapes::circle_shape`, the same contour lowered. No `cr` hint is written; legacy circles keep theirs.
- **Every reader of a drawn circle.** `shapes::is_circle` (the `cr` mark, or a native shape whose contour is a circle) is
  now used by `corner_count`, `round_corners_at` (Fillet, Chamfer, Corners say "needs corners") and Clean up's `plain`
  (Simplify leaves circles alone). The object list and inspector call it "Circle (2 arcs)" with the circle icon.
  `toolpath::input` already took a native circle as a hole (CV3a): Drill drills its centre and Bore cuts it, checked from
  the GUI. Object snap goes through `curve::snap` (centre, the nodes at 0° and 180°, the quadrant points at 90° and 270°).
  Scaling uses `transform_native` (a uniform scale keeps the circle; a non-uniform one makes bounded cubics, as for every
  native shape). DXF and SVG import still write legacy circles, curves kept or not (a DXF `CIRCLE` under a uniform map and an
  SVG `circle` element; corrected in CV4b, `tests/curve_end_to_end.rs`); `linked.rs` compares points of
  linked results only. `shapes::bbox` now unions the lowered points with the contour's exact bounds, because the 0.005 mm
  lowering put a circle's top 0.005 mm low and the inspector showed 39.995.
- **Make corner and Make smooth.** Core `Contour::with_node_smooth(n)` lines the two handles at node `n` up through the
  node, each keeping its length: two cubics take the bisector of their handle directions (one handle on its node: the
  other's direction; both: the chord between the neighbours), a line or an arc on one side gives its tangent, and a
  handle on its node gets a third of its segment. It refuses an end node, a node with no cubic and a node with no
  direction (`EndNode`, `NoHandle`, `NoDirection`). `why::curve_make_smooth` and `why::curve_make_corner` give the
  greyed-out reasons. In the GUI, `CanvasState::node_corners` holds the released nodes: a handle drag at one moves the
  handle alone (`with_handle`), else as before (`with_handle_smooth`). The set follows split, segment kinds and reverse,
  empties on Delete, undo and redo (#258 review), keeps only smooth nodes when a drag begins, and empties when the
  session ends. Make smooth is one undo step
  over the eligible selected nodes. Both actions are in the Edit curve window, Modify → Curve and the palette; released
  nodes are drawn as squares.
- **Path arcs.** `curve::pen::Node` gains `via`: a node placed with a through-point makes an arc from the node before
  (`nodes::bulge_through`), or a line if the three points are in a line. In the tool, O arms an arc for the next segment:
  the first click places the through-point (a ring), the second click or press-drag the end; O again cancels it. An arc
  can close the path (C or a click on the first node) and its end can take a handle. The hint changes with the state.
- **Typed values in the Path tool.** The Line tool's panel (X and Y, then length and angle) now drives the Path tool:
  each Enter places a corner through `PenInput::place`, the same path a click takes; the preview is `pen::with_live`.
- **#257 cycle 2.** `snap_points_near` keeps each centre once through a grid of cells of the merge distance (the cell
  and its eight neighbours), so dropping duplicates is linear; the `many_arcs` test went to 50 000 arcs (0.25 s guard)
  and a new test puts 50 000 distinct centres in reach (0.5 s guard; the quadratic code fails it). `scripts/shot.sh` and
  the development guide point at `docs/screenshots.md`; the scenes test is now `every_scene_switch_is_documented`.

## Decisions to revisit

- **O, not A, arms an arc:** plain A is Arrange (the action list takes plain letters first). Arc mode lasts one segment,
  and the arc ignores the handle of the node before it, so a smooth node followed by an arc can make a kink.
- **The exact box for every native shape** (not only circles): object list sizes, fits and the inspector agree with the
  curve. CAM reads the box too (#258 review): Drill on a native shape that is not a circle drills its box centre,
  and an array of native shapes takes its pitch and mirror centre from the boxes, so both move by up to the lowering
  error (0.005 mm at the default accuracy) against the lowered box. Toolpaths still follow the curve, lowered at the job's motion share.
- **Make smooth on several nodes** smooths the eligible ones and passes over the others without a message; the button is
  greyed out only when none is eligible.
- **A released node is drawn as a square** before its handle is dragged, so it looks like a corner already.
- **No diameter field:** the inspector's width and height are the circle's diameter, exact.
- **Esc still drops the whole path**, arc included.

## Tests

- Core: `curve::tests::a_circle_of_two_half_arcs_reads_back_as_its_circle`;
  `commands::tests::curve_commands::an_added_circle_is_an_exact_native_circle_in_one_step`;
  `shapes::ops::tests::a_native_circle_is_a_circle_with_its_own_box`; `objects::tests::a_native_circle_is_a_circle` and
  `a_makeup_of_three_kinds_lists_each_with_its_count` ("2 lines, 1 arc, 1 curve"); `curve::tests::nodes` (2):
  `make_smooth_aligns_the_handles_and_keeps_their_lengths`, `make_smooth_is_refused_where_it_is_not_defined`;
  `why::tests::make_smooth_and_make_corner_say_why_not`; `curve::tests::snap` (2 new, 1 raised):
  `many_centres_in_reach_are_kept_once_in_linear_time`, `a_drawn_circle_offers_its_centre_and_four_quadrant_points`;
  `curve::pen::tests::a_through_point_makes_a_three_point_arc`, and arc nodes in the preview-equals-commit test.
- `canvas::tools::tests::circle` (6): a drag draws an exact native circle, selected, in one undo step; the preview is the
  circle made, and a square ellipse is one too; a typed circle is native; Drill and Bore take it as a hole; its box is
  exact (20 × 20 for a radius of 10) and a new size from the width and height fields keeps it an exact native circle; it saves as version 3 with `cv` and opens the
  same.
- `canvas::tools::tests::corners` (4): Make corner then a handle drag moves one handle alone (one step, the other handle
  unmoved); a released node stays released through Esc and not past its session; undo and redo let released nodes go;
  Make smooth lines the handles up in
  one step, and its greyed-out reasons.
- `canvas::tools::tests::path_arcs` (3): O and two clicks make a three-point arc, and the next segment is a line; an arc
  closes the path and its end takes a handle; typed lengths and angles place the nodes.
- `tests/data/usage/actions.txt` gains `CurveCorner` and `CurveSmooth`. No golden file or CAM snapshot changed.

## Screenshots

Light and dark at 1920 × 985 and at 1354 × 640, on a version 3 project with a native circle under an outside profile
and a closed curve of two cubics and a line:

- The circle selected: "Circle 1" with the circle icon in the object list, the inspector's "Circle (2 arcs) · Layer 1"
  with width and height 40, the profile ring around it.
- `PATIOCNC_NODE_EDIT=1` on the curve: the Edit curve window with the new row "Make corner", "Make smooth" (both
  enabled: node 0 is a corner, node 1 smooth), node 0 square and node 1 round with its two handles in line.
- `PATIOCNC_PATH=40,130,40,130,90,130,90,130;115,155` with the pointer at (140, 130): a line, then the arc through its
  ring to the pointer with "78.54 mm", and the arc hint in the status bar, whole at 1354 × 640.

At 1354 × 640 the Edit curve window covers the left of the drawing, as before.

## Review of #258

A fresh read-only review approved with two non-blocking findings, both fixed in cycle 1:

- The exact box reaches CAM (Drill's centre for a native shape that is not a circle, an array's pitch and mirror
  centre); "Decisions to revisit" said CAM still read the lowered points. Corrected there.
- The released set was not renumbered by undo or redo, so another smooth node could inherit a release. Undo and redo
  now let released nodes go (`App::step`), with a test; the "What was built" line also says Delete empties the set.

Left as nits: Make smooth stays enabled on an aligned node beside a line or arc (running it again is harmless); Italian
has no text yet for the new actions and arc hints (English shows); O before the first node does nothing although the
hint shows it; a double click right after the through-point makes a line; the two timing guards (0.25 s, 0.5 s) could
flake on a loaded runner.

# CV2d status against its contract

[Acceptance](../../plans/native-curves-work.md#cv2d--curve-authoring-and-editing-interaction), item by item:

- [x] **Create a mixed open and closed shape:** Path tool, increment 1 (`tests::path`: lines, cubics, open by Enter,
  double click, right-click, closed by C, a click or a drag on the first node), and arcs in increment 4
  (`tests::path_arcs`).
- [x] **Exact line, arc and cubic edits:** increment 2 (`curve::tests::nodes`, `tests::nodes`: node and handle drags,
  split, delete, segment kinds, arc radius, reverse, open and close, all on the stored segments), smooth and corner in
  increment 4 (`tests::corners`).
- [x] **Click-drag and modifier tests:** `tests::path` (press-drag, Shift to eight directions, Alt off the grid),
  `tests::nodes` (Shift on a handle), `tests::circle`.
- [x] **Same preview and commit:** `pen::tests` for every node kind including arcs, `tests::path`, `tests::nodes` (the
  drawing during a drag is the curve kept), `tests::circle`.
- [x] **Keyboard, undo and cancel:** Enter, C, O, Delete and the arrows; one undo step per gesture; Esc in the Path tool and
  during a drag (`tests::path`, `tests::nodes`, `tests::corners`).
- [x] **Locks:** a locked curve is refused with the reason (`tests::nodes`); a linked one takes the same check.
- [x] **Light, dark and smallest-width screenshots:** each increment's Screenshots section.
- [x] **A native fixture saves and reopens:** drawn paths, edited curves and drawn circles save as version 3 with `cv`
  and open identical (`tests::path`, `tests::nodes`, `tests::circle`).
- [x] **Legacy goldens unchanged:** no file under `tests/golden` or `tests/data` changed in CV2d except the usage list
  of actions.

Open after CV2d:

- Snapping to a curve's own nodes while they are dragged (the edited shape is skipped, as for points).
- A refit, rather than keeping the outer handles, when the node between two cubics is deleted.
- A handle's length and angle typed; a diameter field for circles.
- A tangent-arc gesture (an arc that continues the segment before it) and an arc that respects a smooth node's handle.
- Typed values for a smooth node's handle in the Path tool (typed values place corners only).
