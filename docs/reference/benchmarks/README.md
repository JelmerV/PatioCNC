# Benchmark evidence

R0 (#89) provides baseline-metrics.json. R5 (#96) compares pipeline and workload JSON from baseline 4230f55 to candidate, then merge-main, merge-pr and merge-final runs (look for merge-{pipeline,workloads}-{main,pr,final}). Compare only matched profiles, workloads and hardware. Use the [measurement procedure](../../engineering/testing-and-performance.md) before asserting a regression or setting budgets.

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
