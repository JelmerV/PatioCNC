# STEP fixtures

Small files made up for the tests of the [STEP import](../../../docs/plans/step-import.md). They hold no design of anyone, and are not files from SolidWorks or Fusion: those come later and get their own rows here.

`make_fixtures.py` wrote them with OpenCascade 8.0.1 (its first lines say how to run it). No test runs it. Solids that need every entity under control are written by the tests themselves (`tests/step_solids/build.rs`).

| File | What it holds | How it is written |
|---|---|---|
| `plate_mm.step` | A plate of 120 × 80 × 18 mm with two corners rounded to 10 mm, a pocket of 40 × 30 mm, 6 mm deep with 5 mm corners, a ⌀5 bore through and a ⌀8 bore 12 mm deep | Millimetres, AP214; each edge also with its curves on the faces |
| `plate_inch.step` | The same plate | Inches, AP203; edges with their curve in space only |
| `plate_metre.step` | The same plate | Metres, AP242; edges with their curve in space only |
| `curves.step` | Three prisms of 5 mm: an ellipse with half axes 30 and 12, half a disc of radius 20 as a rational B-spline, a free B-spline through (200, 0), (215, 18), (235, 10), (250, 25), (270, 0) | Millimetres, AP214 |
| `shapes.step` | A plate with a chamfered corner and a countersunk bore, a slat with all edges rounded, a ball, a box with a hollow inside | Millimetres, AP214 |
| `rims.step` | Round edges rounded to 2 mm: a disc of ⌀200 × 18 mm above and below; and blocks of 60 × 60 × 18 mm with a ⌀20 bore rounded above and below, with a ⌀20 pocket 10 mm deep rounded at its floor, and with a ⌀20 boss of 12 mm rounded at its foot. OpenCascade writes some of these round faces with their bounds the wrong way round | Millimetres, AP214; edges with their curve in space only |
| `cabinets.step` | A row of 3 cabinets, one turned, and a loose shelf. A cabinet has 2 sides and 4 shelves with 2 pins each: 6 × `Side é`, 13 × `Shelf`, 24 × `Pin` | Millimetres, AP214, nested assembly |
