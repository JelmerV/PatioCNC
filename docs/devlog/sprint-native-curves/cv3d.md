# Native curves, CV3d: V-carve, inlay and the remaining contour consumers

[Package contract](../../plans/native-curves-work.md#cv3d--v-carveinlay-and-remaining-contour-consumers),
[accuracy plan](../../plans/native-curves-accuracy.md). Built on CV3a's native input, CV3b's post-share refusal and CV3c's
kernel share.

## Baseline and threshold

CV0 left the curved V-carve baseline owed. `tests/curve_vcarve.rs` measures it from the final G-code, independently of the
generator: it decodes G0/G1/G2/G3 (G20 scaled to mm) and takes the 90° V-bit's cone at every sample. At the stock top a
sample cuts a disc of radius `depth · tan 45°`, at most 6 mm. Gouge is how far a disc reaches past the drawing; excess is how
far a wall point of the drawing is from the nearest disc (mm). The fixtures:

- an SVG leaf of two cubics (`M 20 50 C 40 46 60 46 80 50 C 60 54 40 54 20 50 Z`), imported as today (points) and with its
  curves kept;
- a ring between circles of r 12 and r 9 about (50, 50): as today's SVG import makes it (two legacy circles) and as two
  native contours of half arcs.

Measured on the unchanged sprint head `0480f34`, V-carve 6 mm deep, no flat, arcs on and off alike:

| Fixture | Units | Gouge | Excess | Lines |
|---|---|---|---|---|
| Leaf | mm | 0 | 0.015301 | 45 |
| Leaf | inch | 0.000189 | 0.017000 | 45 |
| Leaf (native) | mm | 0 | 0.009229 | 50 |
| Leaf (native) | inch | 0.000189 | 0.010281 | 50 |
| Ring | mm | −0.001695 | 0.009276 | 144 |
| Ring | inch | −0.002850 | 0.010113 | 144 |
| Ring (native) | mm | 0.002173 | 0.016392 | 178 |
| Ring (native) | inch | 0.003025 | 0.015988 | 178 |

The maintainer approved the threshold on 19 December 2026
([recorded decisions](../../plans/native-curves.md#recorded-decisions)), 25 % below today's import: native leaf excess
≤ 0.0114 mm (inch ≤ 0.0127), native ring ≤ 0.0069 mm (inch ≤ 0.0075), every V-carve row's gouge and excess ≤ 0.02 mm.

## Why the native ring was worse

The V-carve sets the cone's depth from the clearance of the region's walls, less a fixed margin
(`vcarve/medial.rs`, `MARGIN`, 0.006 mm, for the post's rounding). A native shape is read at the motion share (0.005 mm): its
points are chords whose middles stand up to 0.005 mm inside each circle. For the ring that moved both walls inward, so the
medial path ran 0.0088 mm inside its circle and the cone was 0.0075 mm small: 0.016 mm short of the outer wall and 0.002 mm
into the island. A legacy drawn circle stores points 0.0006 mm apart, so it only paid the margin and the path's own chords.

## What changed

- **Native shapes read finely for V-carve** (`vcarve/native.rs`). When every closed shape of the operation is native, its
  region is built from the curves read again at `READ_MM` (0.0005 mm, below the kernel grid's own rounding). The cone then
  keeps from the walls only that reading's bound with the µm rounding (≤ 0.0012 mm), not the fixed margin
  (`Boundary::with_margin`, threaded through `medial::graphs`). The rounding of the final text is the post's share of the job
  accuracy (CV0), as for every other operation. Any legacy shape in the operation, or a curve that would need more points
  than a shape may hold (`MAX_SHAPE_POINTS`) at that tolerance, keeps the shapes' own points and the fixed margin. A
  cancellation during the reading is reported as cancelled.
- **Inlay** (`strategy/inlay.rs`) reads native shapes the same way, and offsets its rings, floor and plug base through the
  operation's `geom::Kernel`: the kernel share for native shapes, as a native Profile or Pocket (CV3c); the legacy 0.01 mm
  joins and 0.02 mm thinning otherwise. Its end mill gets the same kernel. `geom::off` had no other user and is gone.
- **Legacy shapes** are untouched: the same region, margin and offsets. Every legacy row below and every golden is
  identical.

## Measurements

Candidate against the baseline above (arcs on and off alike for the V-carve):

| Fixture | Units | Gouge | Excess | Lines | Threshold |
|---|---|---|---|---|---|
| V-carve leaf (native) | mm | 0 | 0.004332 | 52 | 0.0114 |
| V-carve leaf (native) | inch | 0.000189 | 0.005294 | 52 | 0.0127 |
| V-carve ring (native) | mm | 0.000787 | 0.002900 | 331 | 0.0069 |
| V-carve ring (native) | inch | 0.001117 | 0.003915 | 331 | 0.0075 |

The gouge, at most 0.0011 mm, is the post's rounding, within the post share. The native ring program is longer (331 lines
against 178): its path follows the finer region.

The inlay pocket (1 mm deep, the library's 1/8 in end mill) is measured the same way, its sloped wall meeting the drawing at
the stock top; the end mill is read as a disc of its radius after its tool comment. Parent `bc8bb39` against this branch:

| Fixture | Units | Arcs | Parent gouge | Parent excess | Gouge | Excess | Lines |
|---|---|---|---|---|---|---|---|
| Inlay leaf (native) | mm | off | 0.002443 | 0.012264 | 0.002144 | 0.002174 | 496 |
| Inlay leaf (native) | mm | on | 0.003653 | 0.000778 | 0.004474 | 0.001395 | 103 |
| Inlay leaf (native) | inch | off | 0.003851 | 0.011794 | 0.003519 | 0.002646 | 496 |
| Inlay leaf (native) | inch | on | 0.003471 | 0.000403 | 0.003406 | 0.001557 | 110 |
| Inlay ring (native) | mm | off | 0.020634 | 0.019900 | 0.002479 | 0.002222 | 1799 |
| Inlay ring (native) | mm | on | | | 0.000373 | 0.000468 | 68 |
| Inlay ring (native) | inch | off | | | 0.003781 | 0.002563 | 1799 |
| Inlay ring (native) | inch | on | | | 0.002956 | 0.000520 | 71 |

On the parent the native ring's inlay pocket, arcs off, was past the job accuracy (gouge 0.0206 mm) and the run stopped
there. The legacy inlay rows are unchanged (leaf within 0.0089 mm; the ring, arcs off, 0.0142 gouge and 0.0133 excess from
the legacy joins). With arcs off a native inlay costs more lines (the ring 1799 against the legacy 563): the rings follow the
kernel share, not 0.01 mm joins.

## Refusal

A cut that cannot be proven within the job accuracy is refused, never cut: at the finest job accuracy (0.005 mm) the post's
share (0.00125 mm) is less than an inch post rounds X and Y by (0.0018 mm), so a native V-carve or inlay is refused in inch
and exported in mm (`a_native_cut_the_post_cannot_round_within_its_share_is_refused`; the refusal is CV3b's
`accuracy::post_refusal`, now shown to hold for these kinds).

## Other consumers

- **Profile, Pocket, Chamfer:** CV3c's kernel share; Chamfer through the Profile offsets (`mk_jobs_cancel`).
- **On-line Profile, Draw, compensated walls:** CV3b/CV3c's exact native arcs.
- **Drill, Bore:** a native circle's exact centre and radius (`Contour::circle`).
- **Flute:** follows the shape's points, read at the motion share; within the budget, no arcs restored.
- **Relief, Photo:** read no shapes.
- **Not changed, within the job accuracy:** a V-carve's flat clearing layers and the offset paths of a non-sharp V-carve
  tool still offset the (finer) region with the legacy 0.01 mm joins. Neither is measured by the oracle, nor is the floor
  coverage of a V-carve with a flat depth: the oracle's V-carves have none. The existing V-carve floor and clearing tests
  (`tests/vcarve_optimization.rs` and the `vcarve` unit tests) still pass.

## Tests

- `tests/curve_vcarve.rs`: every V-carve and inlay row within 0.02 mm; the native V-carve rows within the approved
  thresholds; the refusal. On the parent the ring thresholds and the native inlay ring fail.
- `vcarve::native::tests`: the reading's bound and points, legacy and mixed regions keep the fixed margin, cancellation.
- `native_arcs::tests::a_full_lap_ends_on_its_arc_and_a_lone_chord_stays_straight` now also keeps a reverse chord after the
  lap straight (#250 review note (a)).

## Latency

Paired release runs on one host and session (`bench_baseline --runs 5`, two rounds each, parent `bc8bb39` against this
branch), medians of the two rounds:

| Fixture | Parent cold (ms) | Cold (ms) | Change | Parent warm | Warm | Parent edit | Edit | Output |
|---|---|---|---|---|---|---|---|---|
| small-cli | 1.13 | 1.17 | +3.5 % | 0.30 | 0.30 | 0.00 | 0.00 | identical |
| mixed-toolchange | 0.58 | 0.68 | +15.4 % | 0.20 | 0.21 | 0.39 | 0.41 | identical |
| tx35-atc | 0.73 | 0.75 | +2.0 % | 0.40 | 0.39 | 0.65 | 0.65 | identical |
| complex-vcarve | 808.72 | 808.00 | −0.1 % | 19.13 | 18.66 | 21.16 | 21.23 | identical |
| large-relief | 99.74 | 98.44 | −1.3 % | 3.66 | 3.54 | 0.00 | 0.00 | identical |
| array-parts-expand | 233.41 | 237.37 | +1.7 % | 10.10 | 10.34 | 232.07 | 237.44 | identical |
| adaptive-ellipse | 252.34 | 251.69 | −0.3 % | 4.53 | 4.48 | 0.00 | 0.00 | identical |
| pocket-ellipse | 45.47 | 44.65 | −1.8 % | 1.48 | 1.44 | 0.00 | 0.00 | identical |
| trochoidal-ellipse | 51.28 | 51.11 | −0.3 % | 6.35 | 6.39 | 0.00 | 0.00 | identical |
| grid-5k-shapes | 348.25 | 346.81 | −0.4 % | 331.29 | 330.80 | 0.00 | 0.00 | identical |

"Identical" means the same moves, bytes and cache hits and misses. mixed-toolchange (0.1 ms on half a millisecond) was
rechecked with three interleaved rounds of 15 runs: medians 0.54 ms both, so it is noise. Cancellation p95 0.46 and 0.51 ms
(parent) against 0.59 and 0.41 ms; peak RSS 325 276 and 319 944 KiB against 321 560 and 324 128 KiB. All within the approved
latency thresholds. A legacy V-carve only walks its shapes until the first one without a curve.
