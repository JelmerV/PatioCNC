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
- Left as it is: the conversion message says "arcs" for one arc too (the command does not count them).

## Left for increment 4

- Arc segments while drawing in the Path tool; typed values in the Path tool.
- Native circles from the Circle tool.
- Breaking or making a smooth node (a stored node mode or a modifier).
- Snapping to a curve's nodes while its own nodes are dragged (the edited shape is skipped, as for points).
