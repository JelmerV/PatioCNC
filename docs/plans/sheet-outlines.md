# Sheets of another shape

**Proposal: nothing here is approved or built.** The maintainer asked on 23 December 2026 how a sheet that is not a rectangle would fit in: select a
closed shape and let the sheet match it, as little in the way as the rest of [several sheets](sheets.md). [SO1 to SO6](#decisions-for-the-maintainer) are open.

The use is an offcut, a round table top or a board that was cut before: draw or trace the board (over a [photo](../../src/backdrop.rs) of it, or from a DXF), make the sheet match it, and place parts on what is really there.

## The idea

A sheet keeps its width and height. It can also have an **outline** inside that rectangle. The rectangle stays what everything measures from: the corner,
the work zero, the clamps, the place in the drawing, and [which sheet a shape is on](sheets.md#2-which-sheet-a-shape-is-on).

**An outline never changes a program.** It changes what is drawn, what is warned about, what the simulation starts from and where nesting puts parts. So a sheet with an outline
cuts byte for byte what the same sheet without one cuts, and a wrong outline cannot move a cut. This also makes it easy to test.

## How it works for the user

1. Select one closed shape. In Job setup, below Width and Height: **Match selected shape**. The same command is in the shape's right-click menu as *Use as sheet outline*.
2. The active sheet takes the shape's size and form **where the shape lies**, so what is already drawn on it stays on it.
3. Width and Height now show the size of the outline and cannot be typed. Beside them stands **Back to a rectangle**, which keeps the size and puts the shape back in the drawing.

It works with one sheet too: a job on one offcut never shows a sheets list. Somebody who never uses it sees one quiet button, which is greyed out with its reason until one closed shape is selected.

| Situation | What happens |
|---|---|
| The board is measured again | *Back to a rectangle*, edit the shape, *Match selected shape* |
| *Duplicate sheet* | The copy has the outline |
| *+ Sheet*, or nesting adds one | A rectangle: an offcut is one of a kind |
| A part lies in the rectangle but over the outline's edge | It is on the sheet and gets today's "beyond the stock" warning |
| The work zero is off the board (the corner of a round top) | A note in Job setup and on the setup page, naming *Centre* as the other choice. The zero never moves by itself |

## What the code needs

| Part | Now | Change |
|---|---|---|
| Stored sheet (`model::Stock`) | `w`, `h`, `t` | An optional closed contour from the sheet's corner, with its curves. `w` and `h` stay its bounding box. The loader refuses an open, empty or self-crossing one |
| Which sheet, jobs, layout (`sheets`) | Work on rectangles | **None.** Two rectangles still never overlap, so the notch of an L-shaped board is not used by a neighbour |
| *Match* (`commands::sheets`) | `set_stock` moves the neighbours away | One step: the sheet goes to the shape, on a whole millimetre; for sheet 1 the drawing moves instead, as when sheet 1 is removed. The shape and what lies on it shift together, by less than 1 mm |
| Beyond the stock (`checks::shapes_outside_stock`) | Compares points with the rectangle | Also crossing or leaving the outline. The relief and photo strategies make their own test of the rectangle and follow it |
| Rapid, clamp and holder checks | The stock is a solid block | **None**: treating the missing corner as wood is the careful side. They run their own simulation, which keeps the full block |
| Chamfer check (`checks::sequence`) | Knows that an edge on the stock's own edge reaches into air | The same along the outline |
| Preview simulation (`sim::Sim`) | Every cell starts at the top of the stock | Cells outside the outline start empty |
| Surfacing (`surface`) | A rectangle one cutter radius larger | The outline, one cutter radius larger. This makes shapes, so it is the one tool whose result differs |
| Nesting (`nest::nest_shapes`) | A grid with blocked rectangles | Blocks everything outside the outline, with the margin. *In rows of boxes* is not offered on such a sheet |
| Align and Fit to stock | The rectangle | **None**, and their tooltips say so |
| Drawing, setup page, reports | Draw and print the rectangle | Draw the outline, with the rectangle as a thin dashed line; the size reads "412 × 280 mm, shaped" |

## Decisions for the maintainer

| | Question | Recommended | Instead |
|---|---|---|---|
| SO1 | What the outline does to the program | **Nothing**: it warns, shows and guides nesting | Clip cuts to the board: a wrong outline then leaves parts uncut without a word |
| SO2 | The shape that was matched | **It becomes the sheet's edge** and leaves the drawing; *Back to a rectangle* returns it. With an operation on it, it also stays | Always keep it: two equal lines over each other, and a "not machined" note for one of them |
| SO3 | Follows the shape later? | **No**, it is a copy | A live link: moving or deleting a shape would change the board |
| SO4 | Holes in the board (a sink cut-out, a knot) | **Not at first.** A clamp marks a place to keep away from | Holes from the start: more to draw, check and nest around |
| SO5 | Where the sheet goes | **To the shape**, so parts drawn on it stay on it | The shape goes to the sheet: what was drawn inside it is left behind |
| SO6 | File format | **A newer one**, only for files with an outline: an older version would drop it and warn of nothing | The same format |

## Increments

| Step | What | Depends on | Size |
|---|---|---|---|
| SO-A | Stored outline, load rules, *Match* and *Back* in core, the checks, the simulation, surfacing, setup page and reports | MS3, MS4 | M |
| SO-B | The button, the menu entry, drawing the board in 2D and 3D | SO-A, MS5 | S |
| SO-C | Nesting inside the outline | SO-A, NS1 | S |

The first acceptance test: over all golden fixtures the program with an outline equals the one without. The rest of the sheets plan does not wait for this and does not change; only NS1 should take the blocked places as shapes instead of
rectangles, so SO-C needs no second change there.

## Exclusions

Reading the outline from a camera or by probing, a store of offcuts, boards of uneven thickness, and turning the board to fit the machine.
