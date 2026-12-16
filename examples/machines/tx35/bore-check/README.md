# Bore: air and scrap check on the TX-35

The [Bore plan](../../../../docs/plans/cam.md#bore-a-new-strategy-through-the-registry) still owes this check before anyone may say Bore has been validated on a machine. The files here are ready to run on the TX-35 ATC ([the machine folder above](../README.md), the GRBL-style controller with `M06`/`G43 H`). Nothing in this folder has been run on a machine yet. Fill in the [results](#results) when it has.

| File | What |
|---|---|
| `bore-check-arcs.patio` | The project with arcs on (TX-35 default): rings and flat turns are `G2`/`G3`. Holes in the left half, X 0–100. |
| `bore-check-lines.patio` | The same six holes with arcs off (short `G1` lines), in the right half, X 100–200. |
| `bore-check-arcs.nc`, `bore-check-lines.nc` | Reference exports of the two projects (`patio-gcode <project> -o <file>`, main at 9c0b359, CRLF). Your own export should be the same. |

Both projects carry the TX-35 machine with its post. Open one in PatioCNC, then File → Export G-code. **Do not choose the machine again** in File → Machines: that replaces the project's copy, and the lines project would go back to arcs on. Each program runs about 4 minutes (the estimate uses the rapid-rate placeholder).

**The air pass and the scrap run use the same file.** For the air pass, only the work Z zero changes: it is set 20 mm above the stock. That way the moves you watch in the air are exactly the moves that cut. Run the order in [Procedure](#procedure).

## The holes

The board is 200 × 100 × 12 mm. XY zero is the lower-left corner of the stock, Z zero is the top face, in `G54`. Climb milling the inside of a hole with a clockwise spindle goes round counter-clockwise (CCW, `G3`). Conventional milling goes clockwise (CW, `G2`). The X values are for the arcs project; add 100 for the lines project.

| Hole | Op | Centre (X, Y) | Ø drawn | Tool (slot) | Depth | Pass | Dir | Helix | Kind |
|---|---|---|---|---|---|---|---|---|---|
| A1 | A | 20, 25 | 5 | 3 mm (T10) | 12.5 through | – | CCW `G3` | 3° | small: one helix of 40 turns on r 1.0, a flat turn, to the centre |
| A2 | A | 45, 25 | 12 | 3 mm (T10) | 12.5 through | 0.96 × 13 | CCW `G3` | 3° | large: per pass a helix on r 1.35, rings at r 2.4, 3.45, 4.5 |
| B1 | B | 78, 25 | 10 | 3 mm (T10) | 12.5 through | 0.96 × 13 | CW `G2` | 3° | large: per pass a helix on r 1.35, rings at r 2.425, 3.5 |
| C2 | C | 52, 70 | 24 | 6 mm (T11) | 5 blind | 1.25 × 4 | CW `G2` | 10° | large: per pass a helix on r 2.7, rings at r 4.8, 6.9, 9.0 |
| C1 | C | 20, 70 | 10 | 6 mm (T11) | 5 blind | – | CW `G2` | 10° | small: 4 turns on r 2.0, a flat turn, to the centre |
| D1 | D | 84, 70 | 7 | 6 mm (T11) | 3 blind | – | CCW `G3` | 45° | small: 3 steep turns on r 0.5, **helix slowed to F1149** |

They are listed in cutting order. A small hole (–) goes to its full depth in one helix, so it has no depth passes. Within an operation the program goes to the nearest hole first, so C2 comes before C1.

Feeds are the project's tool copies, chosen low for scrap: the 3 mm cutter at 18000 rpm, F1000, plunge 300; the 6 mm at 14000 rpm, F1500, plunge 400. The rpm values are VCarve's TX-35 values. Expected export notes: "depth exceeds stock thickness" for Op 1 and Op 2 (they go through the board on purpose), and for the arcs project "220 arcs written as G2/G3".

## Machine setup and offsets

1. First do steps 1–3 of the TX-35's [Before the first cut](../README.md#before-the-first-cut): the controller assumptions, the placeholders and the rack.
2. Put a **3 mm flat end mill in slot 10** and a **6 mm flat end mill in slot 11**, with H10 and H11 holding their measured lengths. If they sit in other slots, change the project's tool rack before you export.
3. Measure each cutter's real diameter with calipers and write it in the results. A hole oversize by the cutter's own error is not a Bore fault.
4. Scrap board 200 × 100 × 12 mm (MDF or softwood) on a spoilboard. The through holes go 0.5 mm into the spoilboard. If the board has another thickness, set the stock thickness in both projects and change the depth of Op A and Op B to the thickness plus 0.5.
5. Clamp only along the long edges, at Y < 15 or Y > 85. The holes take Y 19.5–82 and X 17.5–192.
6. Set G54 XY to the lower-left corner of the board.
7. Z zero:
   - **Air pass:** with the tool touching the top face, set the current position to Z −20 (on a GRBL-type controller, `G10 L20 P1 Z-20`). The deepest move, Z −12.5, then stays 7.5 mm above the board.
   - **Scrap run:** set Z0 on the top face, as you normally do with length offsets active.
8. Check the heights: safe Z 14.28, the park height 29.52 and, in the air pass, 20 mm on top of both must clear the clamps and fit in the Z travel.

## Procedure

1. Air pass, `bore-check-arcs.nc`.
2. Scrap run, `bore-check-arcs.nc`: holes in the left half.
3. Air pass, `bore-check-lines.nc`. You can skip it if the arcs air pass was clean: only the circles are written differently.
4. Scrap run, `bore-check-lines.nc`: holes in the right half, the same board, the same zero.

Keep a hand on feed hold. Stop at the first thing that is not as listed below.

## What to watch

**Start and tool changes** (as the TX-35 README describes): `G53 G0 Z0` first. After every `M06`, `G43 H` comes before any Z move. X and Y move first, then Z comes down on its own to 14.28. Before the change to T11, the spindle stops (`M5`) and Z goes up to 29.52.

**At every hole, in this order:**

| Step | Program | Watch for |
|---|---|---|
| Approach | `G0` to the start point at the current height, `G0 Z14.28`, then `G0 Z0.5` | The start point is on the hole's +X side, at the helix radius from the centre. The rapid down stops 0.5 mm above the top face (20.5 mm in the air pass), never lower. |
| Helix entry | `G1` lines with X, Y and Z changing together at the tool's feed | A smooth spiral, no plunge straight down. It turns the hole's way (CCW for A and D, CW for B and C) and goes down by an even amount each turn. Holes A1 and A2 at 3° go down slowly: A1 takes 40 turns. D1 at 45° is steep and runs at F1149 instead of F1500. |
| Flat turn | Two half circles at constant Z: `G3`/`G2` in the arcs program, `G1` lines in the lines program | Z holds still. The direction is the helix's. In the arcs program the motion is smooth, with no stop at the half-circle joints and no full circle written as a dot or as a huge circle (an `I`/`J` fault). |
| Rings (large holes) | A short `G1` step out in +X, then a full circle, repeated out to the wall | Each step out is small (at most 1.2 mm for 3 mm, 2.4 mm for 6 mm). The last ring is the wall. Before the next pass, `G1` back to the helix circle, then the next helix. |
| Depth passes | A2 and B1: 13 passes to −12.5. C2: 4 passes to −5 | Every pass is a bit deeper and the last one is exactly at the depth. On the through holes, nothing comes loose at breakthrough: there is no slug, the cutter covers the centre. |
| Leaving | `G1` to the centre (small hole) or to the helix circle (large hole), then `G0 Z14.28` | The tool moves off the wall **before** going up, and does not drag up the wall. |
| Feed changes | `F1000` (T10), `F1500` (T11), `F1149` on D1's helix only | Feed override at 100 %. In the arcs program, arcs run at the same feed as the lines and do not slow down noticeably. |

**End:** `G0 Z14.28`, `M5`, `G0 Z29.52`, `G0 X0 Y0`, `M30`.

## What to measure afterwards

Use calipers. Wait until the board is free of chips and dust.

- **Diameter at the top:** two readings 90° apart (along X and along Y). Out-of-round shows here.
- **Diameter at the bottom:** for through holes from the back face, for C2 just above the floor if the jaws reach.
- **Depth of the blind holes** (C1, C2, D1): the depth rod from the top face to the floor, at the centre and near the wall. A raised centre or a step means a core or an uneven floor.
- **Floor and wall:** is the floor flat with no ring marks deeper than the rest, and does the wall show any helix step or ring seam?
- **Arcs against lines:** compare the left and right halves hole by hole. A difference beyond the measurement noise is a finding.

What simulation promises (`tests/bore.rs`): the diameter within 0.05 mm of the drawn one at the top and the bottom, and the floor flat at the full depth. On the machine, add the cutter's own diameter error, runout and deflection.

## Results

Controller and firmware: ______ Board material and thickness: ______ Date: ______ Commit exported from: ______

Measured cutter diameters: 3 mm (T10) ______ 6 mm (T11) ______

**Air passes**

| Program | Approach and heights OK | Helix direction OK | Arcs smooth | Leaves wall before going up | Tool change OK | Notes |
|---|---|---|---|---|---|---|
| arcs | | | | | | |
| lines | | | | | | |

**Scrap**

| Hole | Ø drawn | Depth | Program | Ø top X | Ø top Y | Ø bottom | Depth measured | Floor flat / no core | Notes |
|---|---|---|---|---|---|---|---|---|---|
| A1 | 5 | through | arcs | | | | – | | |
| A1 | 5 | through | lines | | | | – | | |
| A2 | 12 | through | arcs | | | | – | | |
| A2 | 12 | through | lines | | | | – | | |
| B1 | 10 | through | arcs | | | | – | | |
| B1 | 10 | through | lines | | | | – | | |
| C1 | 10 | 5 | arcs | | | | | | |
| C1 | 10 | 5 | lines | | | | | | |
| C2 | 24 | 5 | arcs | | | | | | |
| C2 | 24 | 5 | lines | | | | | | |
| D1 | 7 | 3 | arcs | | | | | | |
| D1 | 7 | 3 | lines | | | | | | |

Verdict: ______. When it passes, record the outcome in the Bore status of [docs/plans/cam.md](../../../../docs/plans/cam.md#bore-a-new-strategy-through-the-registry) and in the TX-35 README.
