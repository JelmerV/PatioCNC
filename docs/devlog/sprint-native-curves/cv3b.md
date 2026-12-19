# Native curves, CV3b: native motion and the post gate

[Package contract](../../plans/native-curves-work.md#cv3b--native-motion-and-post-gate),
[accuracy plan](../../plans/native-curves-accuracy.md#cv3bd-exact-arcs-and-bounded-machining). Built on CV3a's native input
and the existing exact-arc path that Bore uses (`oppath::ArcSeg`, `Event::Arc`, the emitter's rounding check).

## What changed

- **Exact arcs on the line.** `toolpath::native_arcs` runs after an on-line Profile or a Draw has planned its path (and after
  the corner slowdown). A run of straight cuts whose ends all lie on one arc of the operation's native shapes becomes that
  arc: the drawn centre, the direction the run turns, the run's last point as its end. A run counts when every move is a flat
  `Cut` at one height, feed, pass and lap mark, both ends of every chord lie on the circle within `ON_ARC` (0.002 mm: the
  derived points are on the arc before µm rounding), each chord's middle lies inside the circle by no more than the motion
  share, within the span of one of the drawing's arcs on that circle, and the run turns one way by less than a full turn.
  No circle is fitted to points: a run is matched only against circles the drawing holds. A chord may stand inside the circle
  by the motion share plus the µm rounding of its ends (`QUANT_ERR_MM`). The arc then moves the cut by no more than that,
  which is also why a fine polygon on the same circle as a drawn arc of the operation may become that arc. A coarser polygon,
  a cubic, a shape of points only, and any run that a tab, a ramp, a lead or a slowed corner breaks keep their straight cuts.
  A cut that does not move, right before a run, is dropped. That is the first cut after a plunge, there only to set the feed.
  The arc writes its own feed, and a still line between the plunge and the arc was one the independent cross-check could not
  pair. In review, a native circle with ramp off, or a start on an arc, failed to export with arcs on. The plan stays independent of the post: the emitter alone decides how the arc is
  written.
- **Chords at the motion share.** `ArcSeg` carries its own chord tolerance (`tol`) and the levelling-lap mark (`lap`). Bore's
  arcs keep `ARC_CHORD_TOL` (0.01 mm). A restored native arc that the post cannot write (arcs off, no arc support, or its
  rounding fails the emitter's check) is written as chords within the motion share. A post without arcs therefore cuts no
  worse than the points did, and with equal angular steps it cuts exactly as before: the metric arcs-off program is
  byte-identical to the parent's.
- **Post precision gate.** A job that asks for its accuracy (it sets `job.acc`, or one of its operations cuts a native shape)
  is refused (`general.job-accuracy`) when the post's rounding of X and Y alone exceeds the post share. The rounding is half a
  step of the post's last decimal on each axis, combined. The built-in posts round by 0.0007 mm in mm and 0.0018 mm in inches,
  inside the default 0.005 mm share, so only a coarse custom post, or a 0.005 mm accuracy in inches (share 0.00125 mm), is
  refused. A job of points only at the default accuracy is never asked, so legacy output is unchanged with any post.
- **Final text checked independently.** Unchanged: `crosscheck` pairs each program arc with the `G2`/`G3` it reads, and the
  emitter writes an arc only when the post's rounding keeps both ends on one radius.

## Measurements

`tests/curve_baseline.rs` reads the final G-code with its own reader and measures the tool centre against the analytic slot
(sampled; see the [CV0 record](cv0.md#improvement-thresholds-for-cv3)). The harness now also imports the DXF slot and the SVG
cubic with their curves kept. Gouge on line, mm:

| Fixture | Units | Arcs | Baseline (points) | Native, parent `641cc72` | Native, CV3b | Threshold |
|---|---|---|---|---|---|---|
| DXF slot on line | mm | off | 0.019602 | 0.005421 | 0.005421 | ≤ 0.0147 |
| DXF slot on line | mm | on | 0.019260 | 0.000000 | 0.000000 | ≤ baseline + 0.0005 |
| DXF slot on line | inch | off | 0.020043 | 0.006161 | 0.006071 | ≤ 0.0200 |
| DXF slot on line | inch | on | 0.020033 | 0.005173 | 0.003680 | ≤ baseline + 0.0005 |
| SVG cubic on line | mm | off | 0.000945 | 0.003707 | 0.003707 | ≤ 0.0200 |
| SVG cubic on line | mm | on | 0.005213 | 0.005001 | 0.005001 | ≤ 0.0200 |

- The on-line threshold (≤ 0.0147 mm) is met by the native input itself (CV2b's import read by CV3a). CV3b adds the exact
  arcs. In mm with arcs on, the post's own arc fitter already found the drawn centre from the derived points, so the text is
  the same. In inches the fitter worked from 4-decimal points: the exact centre takes the error from 0.0052 to 0.0037 mm, which
  is the post's rounding of the ends and of I and J.
- The SVG cubic is read finer as points (0.0009 mm) than through the native curve at the default accuracy (0.0037 mm, within
  the 0.005 mm motion share): the old importer happened to sample this curve densely. Both are within the budget. With arcs
  on, the post's fitter turns chords of the cubic into arcs within its own 0.005 mm (`arcs::ON_CIRCLE`), as it does for any
  polyline; that is the post share, and no exact arc is claimed for a cubic.
- Metric output with arcs off is byte-identical to the parent for the native slot. Every legacy golden is unchanged.

## Latency

Paired release runs of `examples/bench_baseline.rs` (`--runs 5`, parent `641cc72` and this branch, alternated twice on the
same host in one session, 4 cores shared). Medians of 5 cold runs per workload, all of them legacy jobs (no native shapes):

| Workload | Parent cold, ms (runs 1, 2) | CV3b cold, ms (runs 1, 2) | Round 1 | Faster of each | Moves, bytes |
|---|---|---|---|---|---|
| small-cli | 1.22, 1.19 | 1.19, 2.33 | -2.5 % | +0.0 % | identical |
| mixed-toolchange | 0.80, 0.57 | 0.73, 1.03 | -8.8 % | +28.1 % | identical |
| tx35-atc | 0.85, 0.82 | 0.83, 1.42 | -2.4 % | +1.2 % | identical |
| complex-vcarve | 860.90, 844.28 | 863.23, 929.93 | +0.3 % | +2.2 % | identical |
| large-relief | 104.67, 113.95 | 104.26, 111.24 | -0.4 % | -0.4 % | identical |
| array-parts-expand | 244.94, 256.29 | 244.22, 284.14 | -0.3 % | -0.3 % | identical |
| adaptive-ellipse | 261.48, 259.00 | 257.66, 259.08 | -1.5 % | -0.5 % | identical |
| pocket-ellipse | 46.37, 64.75 | 45.83, 45.79 | -1.2 % | -1.3 % | identical |
| trochoidal-ellipse | 52.87, 74.36 | 52.46, 51.46 | -0.8 % | -2.7 % | identical |
| grid-5k-shapes | 362.10, 435.16 | 359.43, 368.01 | -0.7 % | -0.7 % | identical |
| peak RSS, KiB | 320012, 320844 | 323980, 321340 | +1.2 % | | |

- Every workload writes identical moves and bytes on both builds.
- In round 1, every workload is within 2.5 % of the parent except the sub-millisecond mixed-toolchange, which was 8.8 % faster.
- Round 2 was disturbed in both directions: the parent's pocket-ellipse took 40 % longer than in round 1, and CV3b's small-cli
  nearly double. The faster of each side's two runs is within 3 % everywhere except mixed-toolchange, whose 0.57 ms parent
  run is the outlier: noise at that size, not work.
- A legacy job pays one pass over its shapes looking for a native arc and finds none. The paired-run threshold (≤ 5 % median
  slowdown, no memory regression) is met. Peak RSS is within 1.2 %.

## Tests

`src/toolpath/native_arcs/tests.rs`:
- a run of chords on a drawn arc becomes that arc, either direction;
- a hexagon on the circle, the circle beyond the drawn span, a line through two of its points and a single chord stay
  straight;
- a feed change splits a run into two arcs;
- chords keep to their own tolerance;
- an on-line Profile of a native slot plans arcs about the two drawn centres, in mm and in inches; the same points without
  the curve, arcs off, and an outside profile plan none;
- Draw plans arcs for the slot;
- the post gate: inches at 0.005 mm refused, mm accepted, a legacy job never asked (`opted_in`);
- from review: a native circle with ramp off, a start on an arc (one pass and several), and a mirrored slot with several
  passes all export with arcs on, in mm and inches; a 90-gon on a drawn circle (0.0061 mm inside) stays straight, while a
  128-gon (0.0030 mm) may become the arc.

`tests/curve_baseline.rs` adds the native rows above (loose regression bounds, as for the others).

## Carried and still open

- From #247's review: the eighth-arc limit of `CIRCLE_TOL_MM` is about 270 mm (doc fixed here); Drill now reads `circle()`
  once per shape.
- `opted_in` counts native shapes of any operation, a disabled one included (review, minor).
- Compensated profiles and pockets (the kernel share) are CV3c's. V-carve and the other consumers are CV3d's.
- Arcs of Parts placed with a mirror or rotation are matched in world coordinates, since the contour is transformed with
  the shape (CV2a). No machine has cut any of this: simulation and tests only.
