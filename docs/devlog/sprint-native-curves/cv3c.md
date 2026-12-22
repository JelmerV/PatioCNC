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
  too. V-carve clearing and Inlay kept the legacy kernel here; CV3d gave Inlay the kernel share.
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

## Increment 2: concentric arcs on compensated walls

### What changed

- **The wall of a drawn arc is the concentric arc.** `native_arcs::apply_walls` runs after an Outside, Inside or Pocket has
  planned its path (after the corner slowdown, before any rest tool). The wall of a native arc at offset `d` is the arc of
  radius `r + d` or `r − d` about the drawn centre, over the same angles. A run of cuts on such a circle becomes that arc.
  - `d` comes from `profile::wall_dists`: the tool's radius at the wall, plus any stock left on the walls, or the radius at
    each depth of a tapered tool.
  - Nothing is fitted: the centre is the drawn one, and the radius is one of those few.
  - A wall chord may stand inside its circle by the motion share plus the kernel share (and the µm rounding), since the wall
    is offset from points read at the motion share. On the line the bound stays the motion share alone.
- **Ramps become helices.** A run may now descend evenly with the angle (within the motion share of the straight-line
  height), as a ramp along a wall or the line does. It becomes one helical `ArcSeg`. `MoveKind::Ramp` runs count as well as
  `Cut`, and a run never mixes the two. Every built-in post writes arcs in XY only (`caps.arcs = "xy"`), so a helix is
  written as chords at the motion share, as before but now on the exact circle.

### Measurements

Parent `0480f34` (#249) against this branch, gouge and excess (mm) and program lines. Only native rows changed; every legacy
row and golden is identical.

| Fixture | Units | Arcs | Parent gouge | Parent excess | Parent lines | Gouge | Excess | Lines |
|---|---|---|---|---|---|---|---|---|
| native circle r25 outside | mm | off | 0.007559 | 0.000371 | 432 | 0.005965 | 0.000062 | 353 |
| native circle r25 outside | mm | on | 0.005938 | -0.000245 | 228 | 0.001663 | 0.000062 | 188 |
| native circle r25 outside | inch | off | 0.008294 | 0.001424 | 432 | 0.006899 | 0.000967 | 353 |
| native circle r25 outside | inch | on | 0.005229 | 0.000404 | 229 | 0.001619 | 0.000404 | 188 |
| native circle r25 inside | mm | off | 0.000218 | 0.006033 | 334 | -0.000288 | 0.006152 | 315 |
| native circle r25 inside | mm | on | 0.000222 | 0.005307 | 180 | -0.000797 | 0.001002 | 169 |
| native circle r25 inside | inch | off | 0.001306 | 0.006906 | 334 | 0.000727 | 0.007173 | 315 |
| native circle r25 inside | inch | on | 0.000540 | 0.006040 | 180 | -0.000962 | 0.002053 | 169 |
| native circle r25 pocket | mm | off | 0.000218 | 0.006025 | 947 | -0.000288 | 0.006151 | 928 |
| native circle r25 pocket | mm | on | 0.000222 | 0.005299 | 221 | -0.000797 | 0.001002 | 210 |
| native circle r25 pocket | inch | off | 0.001306 | 0.006906 | 947 | 0.000727 | 0.007173 | 928 |
| native circle r25 pocket | inch | on | 0.000540 | 0.006028 | 221 | -0.000962 | 0.002053 | 210 |
| native circle r25 on line | mm | off | 0.005262 | 0.005259 | 335 | 0.005262 | 0.005259 | 337 |
| native circle r25 on line | mm | on | 0.005058 | 0.005059 | 179 | 0.001265 | 0.000233 | 180 |
| native circle r25 on line | inch | off | 0.006146 | 0.006146 | 335 | 0.006146 | 0.006146 | 337 |
| native circle r25 on line | inch | on | 0.004109 | 0.004107 | 179 | 0.001318 | 0.001317 | 180 |
| DXF slot (native) outside | mm | off | 0.005613 | 0.000094 | 506 | 0.005435 | 0.000641 | 289 |
| DXF slot (native) outside | mm | on | 0.001000 | -0.000000 | 266 | 0.000000 | 0.000000 | 157 |
| DXF slot (native) outside | inch | off | 0.006437 | 0.001222 | 506 | 0.006154 | 0.001327 | 289 |
| DXF slot (native) outside | inch | on | -0.000808 | 0.001097 | 266 | -0.000808 | 0.001097 | 157 |
| DXF slot (native) pocket | mm | off | 0.000000 | 0.005816 | 497 | 0.000575 | 0.004903 | 476 |
| DXF slot (native) pocket | mm | on | 0.000060 | 0.005048 | 176 | 0.000063 | 0.000000 | 165 |
| DXF slot (native) pocket | inch | off | 0.001026 | 0.006742 | 497 | 0.001645 | 0.006045 | 476 |
| DXF slot (native) pocket | inch | on | -0.000303 | 0.005297 | 178 | -0.000863 | 0.001180 | 167 |
| DXF slot (native) on line | inch | off | 0.006071 | 0.006061 | 266 | 0.006071 | 0.006061 | 266 |
| DXF slot (native) on line | inch | on | 0.003680 | 0.003679 | 146 | 0.003680 | 0.003679 | 146 |

- **The native slot is cut exact.** In mm with arcs on, outside and pocket are now 0.000000 (the pocket left 0.005048 on the
  wall), as on the line. The harness asserts ≤ 0.001 mm for those rows, which the parent fails.
- **Shorter programs.** With arcs off a restored arc is written as even chords at the motion share. The native slot outside
  falls from 506 to 289 lines, and the circle outside from 432 to 353. The cut is the same or closer (circle outside gouge
  0.0076 → 0.0060).
- On the line the DXF slot's figures are the same; its inch programs changed in their text: the on-line ramp is now a helix,
  and a feed that went nowhere before the first arc is dropped. The metric on-line slot is byte-identical. The native circle
  on the line changed in its text the same way, and in its figures with arcs on since review cycle 2 (below).
- **The native circle with arcs on.** Every built-in post lacks helical arcs, so the ramp down a circular wall stays chords at
  the motion share; the program cuts at the final depth only on the levelling lap, which is exact arcs. The legacy drawn
  circle reaches 0.0003 mm because it stores dense points (0.0006 mm). The maintainer decided on 19 December 2026
  ([recorded decisions](../../plans/native-curves.md#recorded-decisions)): for native circles the arcs-on rows need only be
  within the motion share (0.005 mm at the default); the "baseline + 0.0005" rule stays for legacy drawn circles. The native
  circle rows with arcs on are within 0.0021 mm (mm and inch, every operation), and `tests/curve_baseline.rs` asserts the
  0.005 mm bound.
- **Review cycle 1.** Export was refused for a native Outside or Inside with a lead, arcs on, and for every native helix on a
  post that writes helical arcs: a feed that went nowhere stood before the first arc (after a lead-in, a plunge to the
  current height and then a cut to the current point; at a ramp's start, the ramp's own first point), and the independent
  cross-check could not pair it. CV3b dropped one such line only when it was a flat cut. Now every feed that goes nowhere,
  of any kind, right before a run is dropped (`still_feed`); the arc writes its own feed. `tests/native_walls.rs` exports a
  native circle (r 25 and 6) Outside and Inside with a lead in mm and inch on the built-in post, and on line, Outside,
  Inside and Pocket on a helical post (as `tests/bore.rs` builds it), each replayed independently; both tests fail without
  the fix. A ramp's helix takes its slope from its first chord: a short first chord only ends a run sooner.
- **Review cycle 2.** The figures in the table then still showed native circle rows with arcs on at up to 0.0060 mm (outside
  gouge 0.0059, inside and pocket wall 0.0060 in inch), past the motion share the devlog claimed. The cause was the levelling
  lap's last chord: a run stops short of a whole turn, a single cut never became an arc, so the lap ended with one straight
  chord standing up to the motion share inside the circle, plus rounding. A single cut now becomes an arc when it goes on
  along the circle, in the same direction, of the arc just made before it; a lone chord still stays straight. Only the native
  circle rows changed (above): with arcs on all are within 0.0021 mm (on the line 0.0051 to 0.0013 mm in mm); with arcs off
  the closing arc is written as chords, two lines more. Tests: `a_full_lap_ends_on_its_arc_and_a_lone_chord_stays_straight`
  and the 0.005 mm bound in `tests/curve_baseline.rs`, both failing without the fix.

### Latency

Paired release runs of `examples/bench_baseline.rs` (`--runs 5`, parent `0480f34` and this branch, alternated twice in one
session). Legacy jobs only; every workload writes identical moves and bytes, cache hits match.

| Workload | Parent cold, ms | Increment 2 cold, ms | Round 1 | Faster of each |
|---|---|---|---|---|
| small-cli | 1.15, 1.11 | 1.18, 1.21 | +2.6 % | +6.3 % |
| mixed-toolchange | 0.58, 0.55 | 0.54, 0.57 | -6.9 % | -1.8 % |
| tx35-atc | 0.75, 0.71 | 0.74, 0.76 | -1.3 % | +4.2 % |
| complex-vcarve | 835.35, 831.13 | 848.46, 816.09 | +1.6 % | -1.8 % |
| large-relief | 100.88, 101.97 | 103.14, 100.82 | +2.2 % | -0.1 % |
| array-parts-expand | 235.15, 232.02 | 242.18, 236.26 | +3.0 % | +1.8 % |
| adaptive-ellipse | 249.16, 246.83 | 259.65, 246.31 | +4.2 % | -0.2 % |
| pocket-ellipse | 45.62, 44.19 | 46.09, 45.89 | +1.0 % | +3.8 % |
| trochoidal-ellipse | 50.34, 50.21 | 52.70, 50.13 | +4.7 % | -0.2 % |
| grid-5k-shapes | 349.30, 347.78 | 357.88, 352.61 | +2.5 % | +1.4 % |
| cancellation p95, ms | 0.493, 0.481 | 0.556, 0.500 | +0.06 | |
| peak RSS, KiB | 321532, 320664 | 321792, 324736 | +0.1 % | |

- small-cli's faster run, +6.3 % (0.07 ms), was checked with three more paired rounds of 15 runs each: parent 1.19, 1.17,
  1.16 ms, this branch 1.18, 1.19, 1.18 ms, within each other's IQR (0.02–0.04 ms). Noise.
- Warm and edit are within 0.1 ms or 5 % on the faster run of each side (pocket-ellipse warm 1.42 against 1.47 ms).
- A legacy operation pays one pass over its shapes looking for a native arc. The legacy thresholds are met.

### Tests

- `src/toolpath/native_arcs/tests/walls.rs`:
  - the concentric circles at each distance, outside and inside, over the drawn spans;
  - a ramp along an arc becomes one helix, and a step in height ends it;
  - a wall chord may stand in by the motion and kernel shares, a line chord by the motion share only;
  - Outside, Inside and Pocket of the native slot are cut with arcs about the drawn centres, in mm and inch, and a slot of
    points gets none.
- `tests/curve_baseline.rs`: the native slot in mm with arcs on within 0.001 mm in every operation.
- `tests/native_walls.rs`: exports with a lead and on a helical post (review cycle 1).
