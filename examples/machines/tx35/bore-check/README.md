# Bore: air and scrap check on the TX-35

The [Bore plan](../../../../docs/plans/cam.md#bore-a-new-strategy-through-the-registry) still owes this check before anyone may say Bore has been validated on a machine. The files here are ready to run on the TX-35 ATC ([the machine folder above](../README.md), the GRBL-style controller with `M06`/`G43 H`). Nothing in this folder has been run on a machine yet. Fill in the [results](#results) when it has.

| File | What |
|---|---|
| `bore-check-arcs.patio` | The project with arcs on (TX-35 default): rings and flat turns are `G2`/`G3`. Holes in the left half, X 0–100. |
| `bore-check-lines.patio` | The same six holes with arcs off (short `G1` lines), in the right half, X 100–200. |
| `bore-check-arcs.nc`, `bore-check-lines.nc` | Reference exports of the two projects: `patio-gcode <project> -o <file>`, built at commit 9c0b359, CRLF. Every figure on this page is read from them. |

Both projects carry the TX-35 machine with its post. Open one in PatioCNC, then File → Export G-code. **Do not choose the machine again** in File → Machines: that replaces the project's copy, and the lines project would go back to arcs on. Each program runs under 4 minutes (the export estimates 3.6 for arcs and 3.7 for lines, with the 5000 mm/min rapid rate saved in the projects; the TX-35 is faster).

**Export at the same code, or compare first.** No test guards the reference exports, so they go stale without notice when Bore, the emitter or the TX-35 post changes after 9c0b359. Before the air pass, export both projects with the program you will run and compare, for example `patio-gcode bore-check-arcs.patio -o mine-arcs.nc` and `cmp mine-arcs.nc bore-check-arcs.nc`. Identical: this page describes your file. Different: the code has changed since 9c0b359, so the turns, passes and feeds below may no longer be what your file does. Either export at 9c0b359 (`git switch --detach 9c0b359`, then `cargo build --release --bin patio-gcode`), or replace the reference files and check every figure on this page against them before cutting. Write the commit you exported at in the [results](#results).

**The air pass and the scrap run use the same file.** For the air pass, only the work Z zero changes: it is set 20 mm above the stock. That way the moves you watch in the air are exactly the moves that cut. Run the order in [Procedure](#procedure).

## The holes

The board is 200 × 100 × 12 mm. XY zero is the lower-left corner of the stock, Z zero is the top face, in `G54`. Climb milling the inside of a hole with a clockwise spindle goes round counter-clockwise (CCW, `G3`). Conventional milling goes clockwise (CW, `G2`). The X values are for the arcs project; add 100 for the lines project.

| Hole | Op | Centre (X, Y) | Ø drawn | Tool (slot) | Depth | Pass | Dir | Helix angle set | Helix as cut | Kind |
|---|---|---|---|---|---|---|---|---|---|---|
| A1 | A | 20, 25 | 5 | 3 mm (T10) | 12.5 through | – | CCW `G3` | 3° | 40 turns on r 1.0, 0.325 mm a turn: 3.0° | small: one helix, a flat turn, to the centre |
| A2 | A | 45, 25 | 12 | 3 mm (T10) | 12.5 through | 0.96 × 13 | CCW `G3` | 3° | per pass on r 1.35: 4 turns of 0.37 mm in the first, then 3 of 0.32: 2.5° and 2.2° | large: per pass a helix, rings at r 2.4, 3.45, 4.5 |
| B1 | B | 78, 25 | 10 | 3 mm (T10) | 12.5 through | 0.96 × 13 | CW `G2` | 3° | as A2 | large: per pass a helix, rings at r 2.425, 3.5 |
| C2 | C | 52, 70 | 24 | 6 mm (T11) | 5 blind | 2.5 × 2 | CW `G2` | 7° | per pass 2 turns on r 2.7: 1.5 mm a turn in the first (5.1°), 1.25 in the second (4.2°) | large: per pass a helix, rings at r 4.8, 6.9, 9.0 |
| C1 | C | 20, 70 | 10 | 6 mm (T11) | 5 blind | – | CW `G2` | 7° | 4 turns on r 2.0, 1.375 mm a turn: 6.2° | small: one helix, a flat turn, to the centre |
| D1 | D | 84, 70 | 7 | 6 mm (T11) | 3 blind | – | CCW `G3` | 25° | 3 turns on r 0.5, 1.167 mm a turn: 20.4°, **slowed to F1149** | small: one helix, a flat turn, to the centre |

They are listed in cutting order. A small hole (–) goes to its full depth in one helix, so it has no depth passes: its operation's pass depth only caps how far one turn may go down. Within an operation the program goes to the nearest hole first, so C2 comes before C1.

**The angle sets every helix here.** Bore goes down `min(pass depth, 2π · r · tan(angle))` a turn (`strategy/bore.rs`, `pitch`), then rounds up to whole turns, so the angle as cut is at most the angle set. In all six holes the angle's figure is the smaller one: the check covers a shallow helix on the 3 mm cutter (3°), a medium one (7°) and a steep one (25°) on the 6 mm cutter, plus the feed limit on the steep one. To keep it so, Op C cuts 2.5 mm a pass (0.42 × the cutter) and Op D its 3 mm in one pass (0.5 ×): with 1.5 mm passes (the tools' own) the pass depth would decide C's helixes, and D's angle would win by only 0.04 mm a turn. Checked at 9c0b359: setting C to 10° or D to 45° (or 20°) changes both programs; C anywhere from 6.5° to 8° and D from 21° to 28° gives the same ones. D1's helix is near a plunge, so Bore slows it from F1500 to F1149, which keeps its descent at the plunge rate, 400 mm/min.

Feeds are the project's tool copies, chosen low for scrap: the 3 mm cutter at 18000 rpm, F1000, plunge 300; the 6 mm at 14000 rpm, F1500, plunge 400. The rpm values are VCarve's TX-35 values. Expected export notes: "depth exceeds stock thickness" for Op 1 and Op 2 (they go through the board on purpose), and for the arcs project "204 arcs written as G2/G3".

## Machine setup and offsets

1. First do steps 1–3 of the TX-35's [Before the first cut](../README.md#before-the-first-cut): the controller assumptions, the figures to check and the rack.
2. Put a **3 mm flat end mill in slot 10** and a **6 mm flat end mill in slot 11**, with H10 and H11 holding their measured lengths. If they sit in other slots, change the project's tool rack before you export.
3. Measure each cutter's real diameter with calipers and write it in the results. A hole oversize by the cutter's own error is not a Bore fault.
4. Scrap board 200 × 100 × 12 mm (MDF or softwood) on a spoilboard. The through holes go 0.5 mm into the spoilboard. If the board has another thickness, set the stock thickness in both projects and change the depth of Op A and Op B to the thickness plus 0.5.
5. Clamp only along the long edges, at Y < 15 or Y > 85. The holes take Y 19–82, and X 15–87.5 in the arcs project and X 115–187.5 in the lines project.
6. Set G54 XY to the lower-left corner of the board.
7. Z zero, set again before **every** step of the [procedure](#procedure), with length offsets active and the tool touching the top face:
   - **Air pass: Z −20.** Set the current position to Z −20 (on a GRBL-type controller, `G10 L20 P1 Z-20`). The deepest move, Z −12.5, then stays 7.5 mm above the board.
   - **Scrap run: Z 0.** Set the current position to Z 0 on the top face (`G10 L20 P1 Z0`), as you normally do.

   The program is the same in both: only this setting decides whether the tool cuts air or wood. A scrap-run zero left in place for an air pass cuts the board.
8. Check the heights: safe Z 14.28, the park height 29.52 and, in the air pass, 20 mm on top of both must clear the clamps and fit in the Z travel.

## Procedure

1. Air pass, `bore-check-arcs.nc`. **Z zero −20:** the tool touching the top face reads Z −20.
2. Scrap run, `bore-check-arcs.nc`: holes in the left half. **Z zero back to 0 on the top face** first.
3. Air pass, `bore-check-lines.nc`. **Z zero −20 again** first: after step 2 the zero is on the top face, and this program would cut. You can skip this step if the arcs air pass was clean (only the circles are written differently); then leave Z zero at 0 for step 4.
4. Scrap run, `bore-check-lines.nc`: holes in the right half, the same board and XY zero. **Z zero 0 on the top face** first.

Before pressing start, check the work Z the controller shows with the tool on the top face: −20 for an air pass, 0 for a scrap run.

Keep a hand on feed hold. Stop at the first thing that is not as listed below.

## What to watch

**Start and tool changes** (as the TX-35 README describes): `G53 G0 Z0` first. After every `M06`, `G43 H` comes before any Z move. X and Y move first, then Z comes down on its own to 14.28. Before the change to T11, Z goes up to 14.28 and then to the park height 29.52, and only then the spindle stops (`M5`, the line before `M06T11`).

**At every hole, in this order:**

| Step | Program | Watch for |
|---|---|---|
| Approach | `G0` to the start point at the current height, `G0 Z14.28`, then `G0 Z0.5` | The start point is on the hole's +X side, at the helix radius from the centre. The rapid down stops 0.5 mm above the top face (20.5 mm in the air pass), never lower. |
| Helix entry | `G1` lines with X, Y and Z changing together at the tool's feed | A smooth spiral, no plunge straight down. It turns the hole's way (CCW for A and D, CW for B and C) and goes down by an even amount each turn. A1, A2 and B1 (3°) go down slowly: A1 takes 40 turns, A2 and B1 3 or 4 a pass. C2 and C1 (7°) go down 1.25–1.5 mm a turn. D1 (25°) is steep, 1.17 mm a turn on a 1 mm circle, and runs at F1149 instead of F1500. |
| Flat turn | Two half circles at constant Z: `G3`/`G2` in the arcs program, `G1` lines in the lines program | Z holds still. The direction is the helix's. In the arcs program the motion is smooth, with no stop at the half-circle joints and no full circle written as a dot or as a huge circle (an `I`/`J` fault). |
| Rings (large holes) | A short `G1` step out in +X, then a full circle, repeated out to the wall | Each step out is small (at most 1.2 mm for 3 mm, 2.4 mm for 6 mm). The last ring is the wall. Before the next pass, `G1` back to the helix circle, then the next helix. |
| Depth passes | A2 and B1: 13 passes to −12.5. C2: 2 passes to −5 | Every pass is a bit deeper and the last one is exactly at the depth. On the through holes, nothing comes loose at breakthrough: there is no slug, the cutter covers the centre. |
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
