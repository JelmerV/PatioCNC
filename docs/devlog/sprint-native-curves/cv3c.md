# Native curves, CV3c: compensated profile and pocket accuracy

[Package contract](../../plans/native-curves-work.md#cv3c--compensated-profile-and-pocket-accuracy),
[accuracy plan](../../plans/native-curves-accuracy.md). Built on CV3a's native input (read at the motion share) and CV3b's
native arcs.

## Increment 1: the kernel share

### What changed

- **Offsets within the kernel share.** Compensated walls were offset with 0.01 mm round joins and thinned at 0.02 mm
  (`toolpath/geom.rs`). That alone spent the whole default job accuracy (CV0). `geom::Kernel` now holds both
  tolerances for an operation. An operation of legacy shapes keeps the old values, so every legacy output and golden is
  unchanged. An operation that cuts native shapes (`OpCtx::kern`, the tolerance its native shapes were read at) gives the
  joins and the thinning half each of what the µm grid leaves of the kernel share: (0.005 − 0.0007) / 2 ≈ 0.00215 mm at
  the default accuracy, never finer than `LEAN_TOL` (0.5 µm). At the smallest job accuracy (0.005 mm, a kernel share of
  0.00125 mm) that floor gives 0.0005 + 0.0005 + 0.0007 = 0.0017 mm, a little over the share. Measured there in review, a
  native r25 circle is still cut within 0.0020 mm, outside and pocket: inside the job accuracy.
- **Which walls.** Every offset that is a wall uses the operation's kernel:
  - the Profile wall (`plan.rs`);
  - the Pocket's first ring;
  - the trochoidal Pocket's plain wall ring and its loops ring (the loops reach the wall; that ring is offset twice in a row,
    so in the worst case it is a little over the share: at accuracy 0.005 the review measured 0.0008 mm more gouge than plain
    clearing, within the job accuracy);
  - the finish pass of a Pocket profile (`strategy/profile.rs`);
  - a rest tool's first ring (`strategy/pocket.rs`), which meets the wall where the leftover does.

  The rings inside the first keep the legacy thinning: they are a stepover or more from any wall, and thinning them finer
  only cost points. Chamfer walls go through the same Profile offsets (`mk_jobs_cancel`), so a native Chamfer's walls are finer
  too. V-carve clearing and Inlay keep the legacy kernel (CV3d).
- **Mixed selections.** One native shape in an operation is enough: its kernel then applies to the operation's legacy
  shapes as well. `kern` is the tolerance the native shapes were read at (the motion share). It equals the kernel share
  because the four shares are equal (CV0).
- **The native arc matcher scales (carried from CV3b).** `native_arcs` tried every circle of the operation for every move,
  and grouped arcs into circles by comparing every pair. A grid over the circles' boxes now gives the few a move can lie on
  (a circle larger than 64 cells is tried everywhere), in the drawing's order, so the matches are the same. Duplicate circles
  are found through a 1e-6 mm hash. The matcher checks cancellation every 256 steps (a step is one item or one whole
  run), and `apply` returns `Cancelled` without changing the path.

### Measurements

`tests/curve_baseline.rs` with a new fixture: the drawn circle of CV0 as a native contour of two half arcs, stored directly
(drawn circles stay legacy until CV2d). Parent `929233f` (with this branch's harness) against this branch, gouge and
excess in mm. Only native rows changed; all 57 legacy rows are identical.

| Fixture | Units | Arcs | Parent gouge | Parent excess | CV3c gouge | CV3c excess |
|---|---|---|---|---|---|---|
| native circle r25 outside | mm | off | 0.020899 | 0.000371 | 0.007559 | 0.000371 |
| native circle r25 outside | mm | on | 0.019985 | 0.000210 | 0.005938 | -0.000245 |
| native circle r25 outside | inch | off | 0.021167 | 0.001424 | 0.008294 | 0.001424 |
| native circle r25 outside | inch | on | 0.020106 | 0.000404 | 0.005229 | 0.000404 |
| native circle r25 inside | mm | off | 0.000218 | 0.018511 | 0.000218 | 0.006033 |
| native circle r25 inside | mm | on | -0.000080 | 0.018511 | 0.000222 | 0.005307 |
| native circle r25 inside | inch | off | 0.001306 | 0.019458 | 0.001306 | 0.006906 |
| native circle r25 inside | inch | on | -0.000040 | 0.018166 | 0.000540 | 0.006040 |
| native circle r25 pocket | mm | off | 0.000218 | 0.018506 | 0.000218 | 0.006025 |
| native circle r25 pocket | mm | on | -0.000080 | 0.018506 | 0.000222 | 0.005299 |
| native circle r25 pocket | inch | off | 0.001306 | 0.019458 | 0.001306 | 0.006906 |
| native circle r25 pocket | inch | on | -0.000040 | 0.018166 | 0.000540 | 0.006028 |
| DXF slot (native) outside | mm | off | 0.021169 | 0.000094 | 0.005613 | 0.000094 |
| DXF slot (native) outside | inch | off | 0.021876 | 0.001222 | 0.006437 | 0.001222 |
| DXF slot (native) outside | inch | on | 0.001702 | 0.001097 | -0.000808 | 0.001097 |
| DXF slot (native) pocket | mm | off | 0.000000 | 0.017859 | 0.000000 | 0.005816 |
| DXF slot (native) pocket | inch | off | 0.001026 | 0.018854 | 0.001026 | 0.006742 |
| SVG cubic (native) outside | mm | off | 0.019899 | 0.018661 | 0.005334 | 0.003776 |
| SVG cubic (native) outside | mm | on | 0.019899 | 0.016007 | 0.005331 | 0.005206 |
| SVG cubic (native) outside | inch | off | 0.019118 | 0.018661 | 0.005060 | 0.004314 |
| SVG cubic (native) outside | inch | on | 0.019118 | 0.018661 | 0.004422 | 0.004793 |
| SVG cubic (native) pocket | mm | off | 0.018987 | 0.020610 | 0.004776 | 0.003607 |
| SVG cubic (native) pocket | mm | on | 0.018987 | 0.020610 | 0.005037 | 0.006627 |
| SVG cubic (native) pocket | inch | off | 0.019899 | 0.021629 | 0.005563 | 0.004473 |
| SVG cubic (native) pocket | inch | on | 0.015472 | 0.019330 | 0.005023 | 0.008014 |

Not in the table: the DXF slot's native outside and pocket rows with arcs on in mm, whose figures are the same to the µm
(0.001000 / -0.000000 and 0.000060 / 0.005048). Their programs grew from 138 to 266 and from 126 to 178 lines: the post's
fitter already found the slot's arcs in the thinned wall, and in the finer wall it fits shorter arcs.
Against the [CV3 thresholds](cv0.md#improvement-thresholds-for-cv3):

| Threshold | CV3c | Met |
|---|---|---|
| DXF slot outside, arcs off: ≤ 0.0200 (baseline 0.035124) | 0.005613 | yes |
| Drawn circle outside, arcs off: ≤ 0.0084 (baseline 0.011234) | native circle 0.007559 | for native circles |
| SVG cubic outside, arcs off: ≤ 0.0146 | 0.005334 | yes |
| SVG cubic pocket, arcs off: gouge ≤ 0.0133, excess ≤ 0.0134 | 0.004776, 0.003607 | yes |
| Every native row, mm and inch: gouge and excess ≤ 0.0200 | largest 0.008294 | yes (now asserted) |
| Circle rows with arcs on: no worse than baseline + 0.0005 | drawn (legacy) rows unchanged | see below |

- A drawn circle is still a legacy shape: its row stays at 0.011234 until CV2d draws native circles. The same circle as a
  native shape meets the threshold.
- **Open for increment 2.** With arcs on, the native circle's outside cut is 0.0059 mm off, against the legacy drawn
  circle's 0.0003 mm: a drawn circle's dense points let the post's fitter find the exact circle again, while the native one
  is read at the motion share and its offset keeps those chords. Increment 2 (analytic circular compensation: the wall of a
  native arc becomes the concentric arc) must close this before CV2d makes drawn circles native, or that row regresses.
- The native circle cut on the line, arcs on, is 0.0051 mm off: its helical ramp stays as chords, and only the flat levelling
  lap becomes `G3` (CV3b restores flat runs only). This is within the on-line threshold. Helical native arcs are a possible
  follow-up.
- `tests/curve_baseline.rs` now asserts that every native row is within 0.02 mm. With the kernel share turned off (`kern`
  forced to `None`), three of its four fixture tests fail.
- Review cycle 1 found two native walls still at the legacy kernel, both beyond the job accuracy. The fixes take them within
  it, and two new harness tests fail without the fixes:

  | Case | Before the fix | After |
  |---|---|---|
  | Trochoidal Pocket around a native circle island, r 7.3 / 21.1 / 30 mm: gouge | 0.0207 / 0.0212 / 0.0210 | 0.0057 to 0.0074 (review's measurement) |
  | Rest machining (2 mm tool) of a native 60 × 50 mm rectangle with 2 mm fillets: wall left | 0.0229 | within 0.02 (asserted; 0.0047 in review) |

- Thinning only the first pocket ring finely leaves every figure above unchanged and cuts the native pockets' programs, arcs
  off: native circle 1588 → 947 lines, DXF slot 761 → 497, SVG cubic 940 → 593.

### Latency

Paired release runs of `examples/bench_baseline.rs` (`--runs 5`, parent `929233f` and this branch, alternated twice on the
same host in one session). Medians of 5 cold runs per workload, all legacy jobs:

| Workload | Parent cold, ms (runs 1, 2) | CV3c cold, ms (runs 1, 2) | Round 1 | Faster of each | Moves, bytes |
|---|---|---|---|---|---|
| small-cli | 1.41, 1.20 | 1.19, 1.20 | -15.6 % | -0.8 % | identical |
| mixed-toolchange | 0.69, 0.66 | 0.68, 0.58 | -1.4 % | -12.1 % | identical |
| tx35-atc | 0.80, 0.76 | 0.85, 0.75 | +6.2 % | -1.3 % | identical |
| complex-vcarve | 858.06, 855.99 | 852.24, 850.05 | -0.7 % | -0.7 % | identical |
| large-relief | 107.03, 105.70 | 105.43, 105.32 | -1.5 % | -0.4 % | identical |
| array-parts-expand | 242.52, 243.88 | 244.31, 240.76 | +0.7 % | -0.7 % | identical |
| adaptive-ellipse | 262.41, 259.14 | 262.79, 253.46 | +0.1 % | -2.2 % | identical |
| pocket-ellipse | 46.44, 46.29 | 45.95, 46.90 | -1.1 % | -0.7 % | identical |
| trochoidal-ellipse | 52.92, 52.91 | 52.33, 53.55 | -1.1 % | -1.1 % | identical |
| grid-5k-shapes | 377.81, 371.18 | 353.35, 364.32 | -6.5 % | -4.8 % | identical |
| cancellation p95, ms | 0.556, 0.611 | 0.605, 0.743 | +0.05 | | |
| peak RSS, KiB | 324028, 325532 | 325640, 322736 | +0.5 % | | |

- Every workload writes identical moves and bytes. Warm and edit times are within 0.1 ms or 5 %, and cache hits match.
- tx35-atc's round-1 +6.2 % is 0.05 ms on a sub-millisecond job; its faster run is 1.3 % quicker than the parent's. The legacy
  threshold (≤ 5 % median slowdown, cancellation p95 within 1 ms, RSS within 5 %) is met.
- **Native jobs pay for the accuracy.** A scratch timing of 100 native shapes (a half circle and a cubic each), release,
  medians of 7 cold runs, alternated twice:

  | Operation | Parent, ms | Parent lines | CV3c, ms | CV3c lines |
  |---|---|---|---|---|
  | Outside | 13.25, 13.43 | 15 111 | 25.69, 25.68 | 34 511 |
  | Pocket | 126.90, 129.23 | 34 847 | 140.81, 142.65 | 44 942 |

  The wall now keeps the points the native curve was read at, where 0.02 mm thinning had dropped more than half of them.
  Before review cycle 1 every pocket ring was thinned finely (Pocket 158–160 ms, 73 042 lines). The latency thresholds
  cover legacy jobs, and the cost falls only on operations that cut native shapes.
- The legacy table above was measured on `0441ded`. The cycle-1 fixes change nothing on a legacy path: the rest context
  and the loops ring take `kern`, which is `None` for legacy shapes, and the inner rings use the legacy kernel either way.
- The matcher's grid: 6 401 circles (80 × 80 holes and one around them), 20 000 moves on none of them and then a run on
  one: 4.4 ms against 1.59 s for the old scan (debug test build). The test
  (`many_circles_match_through_the_grid_and_cancel_stops`) checks that the arc found is the one found against that circle
  alone and that a cancelled restore stops.

### Tests

- `src/toolpath/geom/tests.rs`: the legacy kernel is exactly the old `off`/`off_raw`/`clean_paths`; an outside offset of a
  square at the native kernel stays within the 0.005 mm share, which the legacy kernel misses on the same corners; the
  floor at `LEAN_TOL`.
- `src/toolpath/native_arcs/tests.rs`: the grid and cancellation test above.
- `tests/curve_baseline.rs`: the native circle fixture; every native row within 0.02 mm;
  `trochoidal_pocket_keeps_off_a_native_island` and `rest_machining_reaches_a_native_fillet` (review cycle 1).
