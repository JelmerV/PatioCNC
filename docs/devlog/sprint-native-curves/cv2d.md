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
- `PATIOCNC_PATH=x,y,hx,hy,…` sets the tool up mid-drawing for screenshots ([testing](../../testing.md)).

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
  counter-clockwise; a cubic the arc through its ends and its middle; an arc becomes cubics within 0.005 mm, one piece
  per quarter turn at most, so a quarter circle can become two pieces with a node between them. The conversion is the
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
