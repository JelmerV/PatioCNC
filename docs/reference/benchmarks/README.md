# Benchmark evidence

R0 (#89) provides baseline-metrics.json. R5 (#96) compares pipeline and workload JSON from baseline 4230f55 to candidate, then merge-main, merge-pr and merge-final runs (look for merge-{pipeline,workloads}-{main,pr,final}). Compare only matched profiles, workloads and hardware. Use the [measurement procedure](../../engineering/testing-and-performance.md) before asserting a regression or setting budgets.

## Build and test loop

Build, edit-loop, test and CI job times, the settings tried for them and the evidence on splitting the core into crates
are on their own page: [build and test loop](build-loop.md).

## Adaptive pockets on dense curves

`cargo run --locked --release --example bench_baseline -- --runs 5 --only ellipse`, main `5eaf4c6` against the candidate that
thins each adaptive ring before the next offset (`off_lean` in `src/toolpath/geom.rs`). Both were built in `--release` and run
one after the other on the same idle container (`plan.rs` and `geom.rs` are the same on `777a2c0`, the base of this change). Cold generation is the median of 5 runs, with the interquartile range.

| Fixture | Main cold (ms) | Candidate cold (ms) | Change | Moves | Output |
|---|---:|---:|---:|---:|---|
| `adaptive-ellipse`: adaptive (12 %) pocket, 110 × 80 mm ellipse of ~1,500 points, 6 mm tool | 9,319 (IQR 420) | 418 (IQR 11) | −95.5 % (22×) | 11,102 → 11,045 | rings within 0.03 mm of the inset, see below |
| `pocket-ellipse`: plain pocket on the same ellipse | 467 (IQR 58) | 432 (IQR 19) | within noise | 3,429 → 3,429 | byte-identical (unchanged path) |

Peak RSS (`VmHWM`) for the two fixtures: 20.5 MiB on main, 16.7 MiB on the candidate.

**Reading it:**
- The cost was the offset engine, not the planner. It outlines every edge with a band as wide as the offset distance, so a
  ring of thousands of micron-short edges (left by chaining raw offsets) makes each band overlap hundreds of others. A
  4,000-point chained ring took 83 ms to offset; thinned to 0.02 mm it had 99 points and took 0.2 ms. Profiled with
  stage timers: 10.2 s of the 10.25 s CLI run was `prepare`, almost all of it in the four offsets per adaptive ring.
- Thinning to 0.5 µm keeps the rings at least as close to the true inset (one offset of the shape by the whole distance) as
  the raw chain did: 22.4 µm against 25.7 µm off it at ring 40 with a 6 mm tool, and 25.5 µm against 25.5 µm with a 3 mm tool.
  The raw chain also emitted a rounded ring 1.5 mm outside the ring it rounds, plus zero-area sliver rings; the candidate does
  not (`adaptive_rings_keep_their_distance_from_the_walls`).
- Plain pockets kept their raw chain in that change; the next one thins them too (below).

### Plain pockets

The same thinning for every pocket ring chain (plain pockets, rest machining, inlay pockets, V-carve flat clearing, and the
loop ring and inner rings of trochoidal clearing). `bench_baseline --runs 5` in full, the candidate against the head of #136,
release, one after the other on the same container. The trochoidal row came later, with `--only trochoidal`, against the
same code with only the trochoidal chain put back to raw offsets:

| Fixture | Before (ms) | After (ms) | Output |
|---|---:|---:|---|
| `pocket-ellipse` | 378.9 (IQR 3.3) | 66.2 (IQR 1.5) | 3,429 → 3,407 moves, within 0.03 mm |
| `array-parts-expand` (pockets in a Part array) | 597.1 (IQR 7.2), edit 575.3 | 380.2 (IQR 20.8), edit 377.6 | 21,382 → 21,457 moves |
| `adaptive-ellipse` | 354.4 (IQR 20.4) | 373.3 (IQR 11.8) | unchanged |
| `trochoidal-ellipse` | 482.1 (IQR 12.7) | 73.8 (IQR 6.5) | 14,999 → 14,964 moves |

Fixtures whose code path and output do not change moved within run-to-run noise on this shared 4-core container:
`grid-5k-shapes` measured 454, 522 and 484 ms in three runs, `complex-vcarve` 1,165, 1,189 and 1,244 ms with byte-identical
output. Read the table only for the pocket fixtures. The old plain chain also left two zero-area sliver rings a stepover out
of place in the 40 % ellipse pocket, and the old trochoidal chain one at generation 6 of the same ellipse, 2.4 mm inside
where it belongs (`pocket_rings_keep_their_distance_from_the_walls`); the thinned chains do not.

## V-carve integration (#95)


All three checkpoints were built in `--release` and run one after another, on an otherwise idle container, with the same harness: the final
`tests/vcarve_optimization.rs`, the 14 fixtures and `bench_machine()`. To compile at P0, its three `flat_cusp` tests were
compiled out; the benchmark function is unchanged. P0 = `5c6db46`, stabilization = `9b215a6`, final = `03b6bc6` (the sprint
tip; its V-carve code is identical on the integration branch).

> Estimated machine times come from the `motion` retiming model on `bench_machine()`. They are not physical cycle times
> or surface-finish claims, and those still need a coupon on hardware.

| Fixture | P0 (min) | Stab (min) | Final (min) | Final vs P0 | Final vs Stab | Undercut P0 → Final (mm) | Cmds P0 → Stab → Final |
|---|---:|---:|---:|---:|---:|---:|---:|
| `rectangle_40x20_pd2.5` | 0.583 | 0.483 | 0.483 | -17.3% | +0.0% | 0.0060 → 0.0060 | 38 → 58 → 58 |
| `circle_20_uncapped` | 1.202 | 1.389 | 1.389 | +15.6% | +0.0% | 0.0068 → 0.0068 | 2437 → 857 → 857 |
| `circle_20_flat3_mill` | 0.889 | 0.871 | 0.871 | -2.1% | +0.0% | 0.0375 → 0.0375 | 1804 → 986 → 986 |
| `asymmetric_tree` | 1.076 | 0.741 | 0.741 | -31.1% | +0.0% | 0.0070 → 0.0070 | 510 → 317 → 317 |
| `mixed_width_0_to_6` | 0.747 | 0.490 | 0.490 | -34.5% | +0.0% | 0.0301 → 0.0301 | 96 → 69 → 69 |
| `two_deep_lobes` | 1.154 | 0.816 | 0.816 | -29.3% | +0.0% | 0.0061 → 0.0061 | 138 → 117 → 117 |
| `diamond` | 0.816 | 0.495 | 0.495 | -39.3% | +0.0% | 0.1110 → 0.1110 | 139 → 102 → 102 |
| `decorative_panel` | 9.043 | 7.080 | 7.080 | -21.7% | +0.0% | 0.0550 → 0.0646 | 5461 → 3256 → 3256 |
| `large_floor_with_mill` | 3.757 | 3.745 | 3.745 | -0.3% | +0.0% | 0.0349 → 0.0333 | 345 → 322 → 322 |
| `large_floor_vbit_only` | 33.415 | 33.358 | 33.358 | -0.2% | +0.0% | 0.1000 → 0.1000 | 1091 → 834 → 834 |
| `acute_star` | 6.931 | 5.777 | 5.777 | -16.7% | +0.0% | 0.1267 → 0.1267 | 5914 → 5747 → 5747 |
| `island_and_nested` | 7.793 | 6.243 | 6.243 | -19.9% | +0.0% | 0.0395 → 0.0395 | 2546 → 1865 → 1865 |
| `disconnected_48` | 3.691 | 2.883 | 2.883 | -21.9% | +0.0% | 0.0060 → 0.0060 | 578 → 530 → 530 |
| `dense_polygon_text` | 9.061 | 11.494 | 11.494 | +26.9% | +0.0% | 0.2027 → 0.1271 | 5955 → 6951 → 6951 |
| **Total** | 80.159 | 75.864 | 75.864 | -5.4% | +0.0% | | |
| **Total excl. `large_floor_vbit_only`** | 46.744 | 42.506 | 42.506 | -9.1% | +0.0% | | |

| Checkpoint | Cold gen sum (ms) | Warm gen sum (ms) | Prep cache (KB) | Plan cache (KB) | Motion cmds | Oracle violations (8 counters) | Max stepdown excess (mm) |
|---|---:|---:|---:|---:|---:|---:|---:|
| P0 `5c6db46` | 341.9 | 25.8 | 372.7 | 1066.9 | 27,052 | 0 | 0.0000 |
| Stabilization `9b215a6` | 717.7 | 20.0 | 728.6 | 869.5 | 22,011 | 0 | 0.0038 |
| Final `03b6bc6` | 689.8 | 19.3 | 728.6 | 869.5 | 22,011 | 0 | 0.0038 |

Peak RSS (`VmHWM`): P0 18.9 MiB, stabilization 19.4 MiB, final 19.2 MiB.

**Reading it:**
- Machine time, motion commands and quality are identical between the stabilization and the final pass, on every fixture.
  The final pass changes what is *proven*, not the plans: the fixtures have no clamps, no post arcs, a known machine and enough
  stick-out. All 8 oracle hazard counters are 0 at all three checkpoints, under the strengthened oracle. Its max stepdown excess
  is 0.0038 mm, against a limit of 0.02 mm.
- Against P0 the sprint stands at -5.4 % estimated time (-9.1 % without the V-bit-only floor) and -18.6 % motion commands. The
  two regressions against P0 are deliberate: `dense_polygon_text` (+26.9 %) now finishes the narrow-letter floors that P0 left
  0.20 mm undercut, and `circle_20_uncapped` (+15.6 %) follows the complete variable-depth finish.
- Cold generation sums are 690 ms (final) and 718 ms (stabilization), so the final pass costs nothing measurable. Against P0's
  342 ms, the sprint's added planning (graph traversal, stock evidence, floor strategies) roughly doubles cold generation. Warm
  regeneration is faster than P0 (19.3 vs 25.8 ms).
- Where the final pass does act, the arc output: `examples/projects/oval-sign` exported with arcs (FluidNC, metric, release
  CLI, 3 runs each) takes 0.70–0.78 s on both checkpoints. 373 → 370 arcs; machine time unchanged at 48.1 min. In the golden
  matrix, 165 of 10,230 arcs fall back to `G1` (above).


## Cancellation latency

`cargo run --locked --release --example cancel_latency -- --reps 3` (R4.1b), the base `e01afdf` with the example added against the
branch that adds the loop checks, built in `--release` and run back to back on one container (4 rayon threads). Each fixture is
generated 3 times cold (a fresh cache each) and 3 times warm, the medians giving its time T, then cancelled from another thread at 11 fractions of T (0.02, 0.1 … 0.98),
3 times each; latency is the time from `cancel()` to `generate_parts_cached` returning `Cancelled`. "cancelled" counts the cancels
that came before the end. The stage label (cold prepare, cold plan, cold tail = render, read-back, retime and summary) comes from
cache counters and is approximate near stage boundaries. Under about 3 ms the numbers are scheduler noise. What the remaining
latency is made of: [diagnostics and cancellation](../../architecture/diagnostics.md#responsiveness).

| fixture | stage | cold T ms before/after | cancelled before/after | median ms before → after | p95 ms before → after | max ms before → after |
|---|---|---|---|---|---|---|
| vcarve_circle | cold (all) | 477.6/457.4 | 32/33 | 3.39 → 4.28 | 11.75 → 11.86 | 15.14 → 12.37 |
| vcarve_circle | cold prepare | 477.6/457.4 | 32/32 | 3.39 → 4.28 | 11.75 → 11.86 | 15.14 → 12.37 |
| vcarve_circle | cold plan | –/457.4 | –/1 | – → 1.17 | – → 1.17 | – → 1.17 |
| vcarve_circle | cold tail | 477.6/– | 0/– | – → – | – → – | – → – |
| vcarve_circle | warm (all) | 477.6/457.4 | 33/33 | 1.12 → 0.55 | 2.03 → 1.67 | 2.31 → 2.10 |
| oval_sign_phase5 | cold (all) | 724.6/720.2 | 33/32 | 3.02 → 2.04 | 5.66 → 9.59 | 11.33 → 13.09 |
| oval_sign_phase5 | cold prepare | 724.6/720.2 | 23/20 | 3.19 → 2.79 | 5.66 → 12.23 | 11.33 → 13.09 |
| oval_sign_phase5 | cold plan | 724.6/720.2 | 10/11 | 2.41 → 1.20 | 3.90 → 2.70 | 4.40 → 3.34 |
| oval_sign_phase5 | cold tail | –/720.2 | –/1 | – → 2.46 | – → 2.46 | – → 2.46 |
| oval_sign_phase5 | warm (all) | 724.6/720.2 | 33/33 | 6.27 → 2.04 | 18.28 → 3.29 | 21.11 → 3.57 |
| relief-ledges | cold (all) | 24.5/22.7 | 33/33 | 1.88 → 0.73 | 7.26 → 1.57 | 10.75 → 2.13 |
| relief-ledges | cold prepare | 24.5/22.7 | 11/7 | 0.38 → 0.51 | 0.80 → 0.57 | 1.25 → 0.59 |
| relief-ledges | cold plan | –/22.7 | –/1 | – → 0.12 | – → 0.12 | – → 0.12 |
| relief-ledges | cold tail | 24.5/22.7 | 22/25 | 3.31 → 0.87 | 7.26 → 1.57 | 10.75 → 2.13 |
| relief-ledges | warm (all) | 24.5/22.7 | 33/33 | 4.17 → 1.19 | 9.72 → 2.08 | 10.77 → 2.18 |
| flute_column | cold (all) | 12.6/9.3 | 28/30 | 1.25 → 0.64 | 4.90 → 1.64 | 6.79 → 1.82 |
| flute_column | cold prepare | 12.6/9.3 | 3/3 | 0.22 → 0.17 | 0.22 → 0.17 | 1.25 → 0.33 |
| flute_column | cold plan | 12.6/9.3 | 14/12 | 2.30 → 0.69 | 5.54 → 0.95 | 6.79 → 1.20 |
| flute_column | cold tail | 12.6/9.3 | 11/15 | 0.83 → 0.75 | 2.20 → 1.81 | 2.50 → 1.82 |
| flute_column | warm (all) | 12.6/9.3 | 32/27 | 0.79 → 0.61 | 2.13 → 1.90 | 2.70 → 3.33 |
| pocket_island | cold (all) | 2.8/2.9 | 32/30 | 0.26 → 0.20 | 0.57 → 0.40 | 0.66 → 1.64 |
| pocket_island | cold prepare | 2.8/2.9 | 30/27 | 0.26 → 0.20 | 0.57 → 0.40 | 0.66 → 1.64 |
| pocket_island | cold plan | 2.8/2.9 | 2/2 | 0.16 → 0.09 | 0.16 → 0.09 | 0.20 → 0.10 |
| pocket_island | cold tail | 2.8/2.9 | 0/1 | – → 0.22 | – → 0.22 | – → 0.22 |
| pocket_island | warm (all) | 2.8/2.9 | 20/31 | 0.25 → 0.13 | 1.78 → 0.25 | 2.37 → 0.37 |
| tabs | cold (all) | 0.6/0.6 | 19/23 | 0.09 → 0.06 | 0.17 → 0.19 | 0.50 → 0.32 |
| tabs | cold prepare | 0.6/0.6 | 4/5 | 0.05 → 0.05 | 0.05 → 0.06 | 0.06 → 0.06 |
| tabs | cold plan | –/0.6 | –/3 | – → 0.05 | – → 0.05 | – → 0.05 |
| tabs | cold tail | 0.6/0.6 | 15/15 | 0.10 → 0.09 | 0.17 → 0.19 | 0.50 → 0.32 |
| tabs | warm (all) | 0.6/0.6 | 18/28 | 0.09 → 0.07 | 0.18 → 0.19 | 0.23 → 0.21 |
| two_ops_toolchange | cold (all) | 1.6/1.5 | 25/24 | 0.18 → 0.13 | 0.36 → 0.29 | 0.44 → 0.57 |
| two_ops_toolchange | cold prepare | 1.6/1.5 | 12/13 | 0.21 → 0.24 | 0.38 → 0.52 | 0.44 → 0.57 |
| two_ops_toolchange | cold plan | 1.6/– | 4/– | 0.08 → – | 0.09 → – | 0.10 → – |
| two_ops_toolchange | cold tail | 1.6/1.5 | 9/11 | 0.20 → 0.10 | 0.27 → 0.14 | 0.30 → 0.19 |
| two_ops_toolchange | warm (all) | 1.6/1.5 | 31/27 | 0.16 → 0.10 | 0.28 → 0.20 | 0.31 → 0.22 |
| parts | cold (all) | 1.9/1.3 | 26/29 | 0.18 → 0.15 | 0.34 → 0.44 | 0.45 → 0.49 |
| parts | cold prepare | 1.9/1.3 | 13/14 | 0.16 → 0.11 | 0.31 → 0.20 | 0.33 → 0.21 |
| parts | cold plan | 1.9/1.3 | 1/2 | 0.11 → 0.06 | 0.11 → 0.06 | 0.11 → 0.06 |
| parts | cold tail | 1.9/1.3 | 12/13 | 0.18 → 0.25 | 0.35 → 0.45 | 0.45 → 0.49 |
| parts | warm (all) | 1.9/1.3 | 26/29 | 0.24 → 0.13 | 0.44 → 0.32 | 0.50 → 0.39 |
| sample-oval-vcarve | cold (all) | 1049.4/1033.1 | 33/33 | 2.74 → 2.18 | 7.02 → 5.04 | 10.34 → 9.66 |
| sample-oval-vcarve | cold prepare | 1049.4/1033.1 | 21/19 | 3.02 → 2.76 | 7.02 → 5.96 | 9.78 → 9.66 |
| sample-oval-vcarve | cold plan | 1049.4/1033.1 | 11/11 | 2.38 → 1.17 | 3.17 → 2.84 | 6.86 → 4.56 |
| sample-oval-vcarve | cold tail | 1049.4/1033.1 | 1/3 | 10.34 → 1.45 | 10.34 → 1.45 | 10.34 → 1.50 |
| sample-oval-vcarve | warm (all) | 1049.4/1033.1 | 33/33 | 6.52 → 1.75 | 14.71 → 3.15 | 17.13 → 3.50 |
| sample-shaped-relief | cold (all) | 130.4/122.6 | 33/32 | 0.79 → 0.60 | 1.54 → 1.17 | 5.21 → 2.36 |
| sample-shaped-relief | cold prepare | 130.4/122.6 | 31/31 | 0.84 → 0.60 | 1.54 → 1.16 | 5.21 → 2.36 |
| sample-shaped-relief | cold tail | 130.4/122.6 | 2/1 | 0.33 → 1.44 | 0.33 → 1.44 | 0.68 → 1.44 |
| sample-shaped-relief | warm (all) | 130.4/122.6 | 30/30 | 0.98 → 0.53 | 2.51 → 1.16 | 4.75 → 1.35 |
| sample-relief | cold (all) | 20.0/19.1 | 33/33 | 0.27 → 0.29 | 1.27 → 1.60 | 2.30 → 2.67 |
| sample-relief | cold prepare | 20.0/19.1 | 28/25 | 0.25 → 0.27 | 0.83 → 0.66 | 1.27 → 0.81 |
| sample-relief | cold plan | –/19.1 | –/1 | – → 0.08 | – → 0.08 | – → 0.08 |
| sample-relief | cold tail | 20.0/19.1 | 5/7 | 0.59 → 0.81 | 1.40 → 1.95 | 2.30 → 2.67 |
| sample-relief | warm (all) | 20.0/19.1 | 32/30 | 1.02 → 0.47 | 2.85 → 2.40 | 5.06 → 2.95 |
| sample-diamond-inlay | cold (all) | 335.0/320.3 | 32/33 | 2.22 → 1.50 | 11.15 → 8.90 | 12.07 → 11.12 |
| sample-diamond-inlay | cold prepare | 335.0/320.3 | 9/9 | 7.90 → 2.66 | 11.25 → 10.60 | 12.07 → 11.12 |
| sample-diamond-inlay | cold plan | 335.0/320.3 | 23/24 | 2.22 → 1.35 | 4.28 → 3.12 | 5.15 → 3.66 |
| sample-diamond-inlay | cold tail | 335.0/– | 0/– | – → – | – → – | – → – |
| sample-diamond-inlay | warm (all) | 335.0/320.3 | 33/33 | 6.46 → 1.62 | 18.36 → 15.81 | 20.97 → 17.62 |
| grid-5000-profile | cold (all) | 599.4/573.5 | 33/33 | 86.78 → 17.52 | 243.44 → 51.83 | 262.74 → 57.52 |
| grid-5000-profile | cold prepare | 599.4/573.5 | 3/3 | 15.28 → 16.61 | 15.28 → 16.61 | 15.36 → 17.24 |
| grid-5000-profile | cold tail | 599.4/573.5 | 30/30 | 97.19 → 19.41 | 243.44 → 51.83 | 262.74 → 57.52 |
| grid-5000-profile | warm (all) | 599.4/573.5 | 33/33 | 107.73 → 17.97 | 221.60 → 55.41 | 227.00 → 60.18 |
| grid-5000-drill | cold (all) | 155.9/151.8 | 30/31 | 22.53 → 1.81 | 91.97 → 3.91 | 97.35 → 8.98 |
| grid-5000-drill | cold prepare | 155.9/151.8 | 6/6 | 1.81 → 1.85 | 10.08 → 8.26 | 11.77 → 8.98 |
| grid-5000-drill | cold plan | 155.9/151.8 | 19/19 | 42.09 → 1.41 | 96.80 → 2.64 | 97.35 → 2.67 |
| grid-5000-drill | cold tail | 155.9/151.8 | 5/6 | 7.06 → 2.47 | 9.78 → 2.92 | 13.03 → 2.92 |
| grid-5000-drill | warm (all) | 155.9/151.8 | 29/29 | 4.81 → 2.23 | 9.83 → 8.26 | 11.98 → 11.69 |
| grid-5000-draw | cold (all) | 91.6/90.7 | 32/30 | 13.69 → 0.59 | 43.17 → 2.43 | 45.78 → 3.67 |
| grid-5000-draw | cold prepare | 91.6/90.7 | 3/3 | 0.97 → 0.69 | 0.97 → 0.69 | 2.44 → 1.11 |
| grid-5000-draw | cold plan | 91.6/90.7 | 18/18 | 22.14 → 0.51 | 45.47 → 0.61 | 45.78 → 0.76 |
| grid-5000-draw | cold tail | 91.6/90.7 | 11/9 | 8.69 → 2.11 | 16.76 → 2.82 | 17.60 → 3.67 |
| grid-5000-draw | warm (all) | 91.6/90.7 | 32/30 | 4.43 → 1.87 | 19.21 → 3.09 | 20.89 → 3.29 |
| grid-1000-bore | cold (all) | 407.6/424.2 | 33/32 | 71.02 → 11.68 | 162.10 → 38.74 | 164.64 → 42.82 |
| grid-1000-bore | cold prepare | 407.6/424.2 | 3/2 | 3.28 → 0.29 | 3.28 → 0.29 | 3.94 → 0.41 |
| grid-1000-bore | cold plan | –/424.2 | –/1 | – → 1.03 | – → 1.03 | – → 1.03 |
| grid-1000-bore | cold tail | 407.6/424.2 | 30/29 | 77.11 → 11.99 | 162.10 → 38.74 | 164.64 → 42.82 |
| grid-1000-bore | warm (all) | 407.6/424.2 | 33/33 | 68.49 → 11.52 | 139.65 → 35.97 | 158.58 → 39.50 |
| rest-pocket | cold (all) | 18.6/18.2 | 28/32 | 1.08 → 0.82 | 3.83 → 2.33 | 4.94 → 3.27 |
| rest-pocket | cold prepare | 18.6/18.2 | 12/9 | 0.33 → 0.45 | 3.16 → 3.04 | 4.94 → 3.27 |
| rest-pocket | cold tail | 18.6/18.2 | 16/23 | 2.11 → 0.83 | 3.83 → 2.04 | 4.25 → 2.33 |
| rest-pocket | warm (all) | 18.6/18.2 | 28/32 | 2.13 → 1.01 | 5.68 → 1.92 | 6.35 → 3.95 |
| adaptive-ellipse | cold (all) | 316.1/300.6 | 31/31 | 2.06 → 3.09 | 7.86 → 7.85 | 8.61 → 8.82 |
| adaptive-ellipse | cold prepare | 316.1/300.6 | 30/29 | 2.06 → 3.21 | 7.86 → 7.85 | 8.61 → 8.82 |
| adaptive-ellipse | cold plan | 316.1/300.6 | 1/1 | 0.70 → 0.24 | 0.70 → 0.24 | 0.70 → 0.24 |
| adaptive-ellipse | cold tail | 316.1/300.6 | 0/1 | – → 0.24 | – → 0.24 | – → 0.24 |
| adaptive-ellipse | warm (all) | 316.1/300.6 | 33/33 | 1.24 → 0.82 | 3.80 → 1.53 | 5.80 → 1.77 |
| busy-pocket-60 | cold (all) | 1462.5/1342.4 | 32/33 | 84.44 → 28.34 | 359.75 → 102.41 | 425.20 → 108.73 |
| busy-pocket-60 | cold prepare | 1462.5/1342.4 | 6/6 | 2.35 → 0.95 | 3.78 → 4.59 | 4.21 → 8.37 |
| busy-pocket-60 | cold plan | 1462.5/1342.4 | 3/3 | 46.24 → 3.78 | 46.24 → 3.78 | 49.65 → 20.26 |
| busy-pocket-60 | cold tail | 1462.5/1342.4 | 23/24 | 156.57 → 35.81 | 359.75 → 102.41 | 425.20 → 108.73 |
| busy-pocket-60 | warm (all) | 1462.5/1342.4 | 33/33 | 142.29 → 34.36 | 361.10 → 100.64 | 393.03 → 110.50 |
| busy-pocket-20-arcs | cold (all) | 419.1/445.4 | 32/30 | 23.50 → 2.92 | 169.57 → 6.15 | 211.48 → 7.46 |
| busy-pocket-20-arcs | cold prepare | 419.1/445.4 | 7/7 | 0.51 → 0.43 | 2.80 → 0.87 | 2.90 → 1.33 |
| busy-pocket-20-arcs | cold plan | 419.1/445.4 | 2/2 | 15.98 → 0.28 | 15.98 → 0.28 | 16.49 → 1.52 |
| busy-pocket-20-arcs | cold tail | 419.1/445.4 | 23/21 | 58.02 → 3.83 | 169.57 → 6.52 | 211.48 → 7.46 |
| busy-pocket-20-arcs | warm (all) | 419.1/445.4 | 33/29 | 56.96 → 2.66 | 202.81 → 5.74 | 221.65 → 8.08 |
| sample-oval-vcarve-arcs | cold (all) | 1081.2/1107.2 | 32/31 | 2.61 → 2.62 | 9.57 → 5.61 | 27.05 → 10.39 |
| sample-oval-vcarve-arcs | cold prepare | 1081.2/1107.2 | 19/18 | 2.95 → 4.16 | 9.57 → 8.15 | 10.58 → 10.39 |
| sample-oval-vcarve-arcs | cold plan | 1081.2/1107.2 | 11/11 | 1.22 → 1.32 | 4.31 → 3.97 | 7.21 → 4.07 |
| sample-oval-vcarve-arcs | cold tail | 1081.2/1107.2 | 2/2 | 8.86 → 0.31 | 8.86 → 0.31 | 27.05 → 2.49 |
| sample-oval-vcarve-arcs | warm (all) | 1081.2/1107.2 | 33/32 | 30.18 → 0.84 | 61.22 → 2.49 | 70.16 → 4.19 |

## Usage recorder overhead

`cargo test --locked --release -p patiocnc-gui usage_perf:: -- --nocapture --test-threads=1` (UM4, [usage plan](../../plans/usage.md#it-costs-nothing-the-user-can-feel)),
on the branch's base `98c9367` plus UM4, runs back to back on one 4-core container (runs 4 and 5 after the bound was set to 0.05 ms). "Recorded" and "not recorded" are
the medians of 600 idle frames each of the `busy_project` scene (`perf.rs`), alternating in rounds of 20.

| run | 1,000,000 records | frame recorded | frame not recorded | difference |
|---|---|---|---|---|
| 1 | 33.8 ms | 1.539 ms | 1.530 ms | +0.61 % |
| 2 | 40.1 ms | 1.627 ms | 1.618 ms | +0.53 % |
| 3 | 35.1 ms | 1.318 ms | 1.286 ms | +2.51 % |
| 4 | 27.1 ms | 1.664 ms | 1.662 ms | +0.12 % |
| 5 | 34.4 ms | 1.278 ms | 1.262 ms | +1.28 % |

The frame itself moves by a quarter between runs, so the plan's proposed 1 % would fail on noise. The test asserts a recorded
frame within 3 % plus 0.05 ms of an unrecorded one: at a 1.3–1.6 ms frame that allows about 6–7 %, against the worst
measured +0.032 ms (+2.5 %), and a recorder adding 0.1 ms a frame fails. A million records must take under 50 ms (the worst
run used 80 % of that). CI runs no release tests, so this budget is checked when someone runs the command above.
