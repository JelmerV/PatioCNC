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
