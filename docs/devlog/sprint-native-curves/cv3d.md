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
After review cycle 1 the maintainer chose the rounding margin below and moved the inch native ring threshold to ≤ 0.0095;
the others are unchanged.

## Why the native ring was worse

The V-carve sets the cone's depth from the clearance of the region's walls, less a fixed margin
(`vcarve/medial.rs`, `MARGIN`, 0.006 mm, for the post's rounding). A native shape is read at the motion share (0.005 mm): its
points are chords whose middles stand up to 0.005 mm inside each circle. For the ring that moved both walls inward, so the
medial path ran 0.0088 mm inside its circle and the cone was 0.0075 mm small: 0.016 mm short of the outer wall and 0.002 mm
into the island. A legacy drawn circle stores points 0.0006 mm apart, so it only paid the margin and the path's own chords.

## What changed

- **Native shapes read finely for V-carve** (`vcarve/native.rs`). When every closed shape of the operation is native, its
  region is built from the curves read again at `READ_MM` (0.0005 mm, below the kernel grid's own rounding).
- **The rounding margin** (`vcarve/native.rs`, `margin`; the maintainer's choice after review cycle 1). The fixed 0.006 mm
  margin is there so that the post's rounding cannot push the bit into a wall. For a native region the cone keeps from the
  walls the reading's bound with the µm rounding (≤ 0.0012 mm), plus that rounding for the units and bit: half a step in X
  and Y together (√2 · q) and half a step in Z, which moves a cone's edge `tan(half angle)` times as far (q · tn). q is
  0.0005 mm in mm and 0.00127 mm in inch (3 and 4 decimals). So a 90° bit keeps 0.0024 mm in mm and 0.0043 mm in inch, and
  a 150° bit in inch 0.0077 mm (`Boundary::with_margin`, threaded through `medial::graphs`). The margin holds at the sampled
  points; moves between samples are checked against the walls without it, so chords and simplification can spend part of it.
  A tipped cone takes the cone's slope, though near its tip sphere a step of Z moves its edge further. A strategy does not see the
  post, so q is the units' standard precision, which every built-in post writes. A custom post writing fewer decimals rounds
  further, but CV3b's post check holds its X and Y rounding to the post share of the job accuracy, so the cut still stays
  within that accuracy. A bit that is not a cone (ball, arc) keeps the fixed margin on top of the bound, since its wall's
  slope is not one number. Any legacy shape in the operation, or a curve that would need more points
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
| V-carve leaf (native) | mm | 0 | 0.005332 | 52 | 0.0114 |
| V-carve leaf (native) | inch | 0.000189 | 0.007834 | 50 | 0.0127 |
| V-carve ring (native) | mm | 0.000362 | 0.006204 | 255 | 0.0069 |
| V-carve ring (native) | inch | 0.001514 | 0.009396 | 158 | 0.0095 |

The excess is the margin (0.0024 mm, inch 0.0043) plus the medial path's own chords. The gouge, at most 0.0015 mm, is the
oracle's reading of the rounded text: the margin covers the rounding of each coordinate on its own, but the oracle reads a
cone between written points too, and the path's chords and simplification spend part of the margin between samples.
Every row's gouge and excess is within 0.02 mm. The native ring program is longer (255
lines against 178): its path follows the finer region. With the bound alone as margin (this PR before review cycle 1) the
excess was 0.0043 / 0.0053 (leaf) and 0.0029 / 0.0039 (ring), but the gouge of a 150° bit in inch reached 0.0050 mm, past the
post share.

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
- **Not changed:** a V-carve's flat clearing layers and the offset paths of a tipped V-carve tool still offset the (finer)
  region with the legacy 0.01 mm joins. The offset paths are not within the job accuracy (see the known items). The existing V-carve floor and clearing tests
  (`tests/vcarve_optimization.rs` and the `vcarve` unit tests) still pass.

## Known items

- **A V-carve with a flat depth** leaves its wall further than 0.02 mm (review cycle 1). The ring with a 1 mm flat depth
  (`vcarve_ring_with_a_flat_depth_known_item`, arcs off, excess mm / inch): today's import 0.0189 / 0.0201 on the parent and
  here alike; native 0.0253 / 0.0261 on the parent `bc8bb39`, 0.0190 / 0.0211 here. It predates CV3d, which narrows it. The
  maintainer recorded it for CV4b's accuracy and regression review (19 December); until then the test prints the rows and
  holds them to 0.025 mm so that it cannot grow unnoticed.
  Resolved in [CV4b](cv4b.md#v-carve-known-items): the floor's perimeter is thinned at the kernel share.
- **A wide bit in inch** (review cycle 2, `vcarve_with_a_wide_bit`, 150°, arcs off). At 150° a step of Z moves the cone's
  edge 3.7 times as far, so in inch the rounding margin is 0.0077 mm, its rounding part (0.0065) more than the post share.
  The native leaf in inch leaves its wall 0.0204 mm away (mm 0.0148; today's import 0.0179 / 0.0188); the native ring
  0.0077 / 0.0172. The margin adds to about 0.013 mm of the path's own simplification along the leaf's flanks; capping the
  rounding part at the post share does not change it (0.0204), at 0.004 mm it gives 0.0184. With the bound alone as margin
  the leaf was 0.0159 but its gouge 0.0043 mm, which the rounding margin brings to 0.0002 (the test holds the native gouge to
  0.001, so it fails if the margin is the bound alone). The maintainer kept the rounding margin and recorded this for CV4b,
  to tighten the path's simplification for native regions (19 December); the native rows are held to 0.021 until then.
  Resolved in [CV4b](cv4b.md#v-carve-known-items): a native region's path is simplified within the motion share.
- **A tipped V-bit** (review cycle 2, `vcarve_ring_with_a_tipped_bit_known_item`, ring, arcs off, excess mm / inch). A bit
  with a tip sphere is cut along offset paths, which predate CV3d:

  | Bit | Today's import | Native |
  |---|---|---|
  | 90°, tip 0.25 | 0.0217 / 0.0222 | 0.0202 / 0.0222 |
  | 150°, tip 0.1 | 0.0209 / 0.0200 | 0.0202 / 0.0224 |

  No gouge. The native 150° row in inch is worse than today's import. The rounding margin is what takes the native rows past
  0.02 mm (review cycle 3): with the bound alone as margin they are 0.0160 to 0.0189 mm, but gouge up to 0.0034 mm (150°,
  tip 0.1, inch). So CV4b must bring the offset paths' own error within the job accuracy less the rounding margin; removing
  the margin would gouge. This test holds the gouge only to 0.02 mm; the margin is guarded by `vcarve_with_a_wide_bit`. The maintainer recorded this for CV4b (19 December);
  the rows are held to 0.023 mm until then.
  Resolved in [CV4b](cv4b.md#v-carve-known-items): the offset rings are offset and thinned at the kernel share.
- **The inlay plug** follows the same kernel offsets as the pocket, but the oracle measures only the pocket; the plan's
  inlay/plug gap stays unmeasured.
- **A silent fallback:** an operation with any legacy shape, or a curve past `MAX_SHAPE_POINTS` at `READ_MM`, is cut from
  the shapes' points with the fixed margin, without a note.
- **Cost:** the reading at `READ_MM` is about three times the points of the motion share, limited per shape, not per
  operation.

## Tests

- `tests/curve_vcarve.rs`: every V-carve and inlay row within 0.02 mm; the native V-carve rows within the approved
  thresholds; the refusal; the flat-depth, wide-bit and tipped-bit rows. The oracle's cone takes the bit's tip sphere. On the parent the ring thresholds, the native inlay ring and the
  flat-depth known item fail.
- `vcarve::native::tests`: the reading's bound and points, legacy and mixed regions keep the fixed margin, cancellation, and
  the rounding margin for mm, inch, a wider cone and a bit that is not a cone.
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
latency thresholds. A legacy V-carve only walks its shapes until the first one without a curve. The rounding margin (review
cycle 1) changes only native regions, and no benchmark fixture is native, so these runs stand.
