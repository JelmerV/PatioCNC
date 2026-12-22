# Native curves, CV4b: accuracy and regression review

[Package contract](../../plans/native-curves-work.md#cv4b--integration-evidence-and-release-readiness),
[accuracy plan](../../plans/native-curves-accuracy.md). Built on the sprint head after #259 (`855cb297`). This record grows
with the package; its first part fixes the V-carve known items CV3d recorded.

## V-carve known items

CV3d left three kinds of V-carve row past the job accuracy, 0.02 mm ([CV3d known items](cv3d.md#known-items)); the
maintainer recorded them for CV4b on 19 December ([recorded decisions](../../plans/native-curves.md#recorded-decisions)).
All three are fixed where the error is made, and every row of `tests/curve_vcarve.rs` is now held to 0.02 mm. The rounding
margin CV3d chose stays as it is (bound + √2·q + q·tan(half angle)); removing it would gouge.

### Root causes

- **Flat depth.** At the flat depth the V-bit's cone follows the floor's perimeter (`PathRole::WallPerimeter`, one ring of
  the region offset in by the cone's radius there), and that ring was thinned at 0.02 mm (`geom::clean_paths`). On a
  circle the chords stand inside the offset, so the cone stops short of the wall by their sagitta: up to 0.02 mm, plus the
  margin. The path's simplification (`floor_xy_tol`, up to 0.012 mm) spends a little more on top. With the perimeter
  thinned at 0.002 mm the rows fell from 0.0201 to 0.0154 (import, inch) and from 0.0211 to 0.0166 (native, inch); with the
  simplification also tightened they fell further, so the thinning was the cause.
- **Tipped V-bits.** A bit with a tip sphere is cut along offset rings (`offset_paths`), each at the depth whose cone reaches
  the wall at the stock top: every ring, not only the first, sets the wall. The rings were thinned at 0.02 mm with
  0.01 mm round joins, and `Boundary::constant_path` then gives each ring one radius that fits its chords, so a ring's
  sagitta is lost all the way round. Thinning the rings at 0.002 mm took the rows from 0.0200–0.0224 to 0.0057–0.0115;
  the joins alone change nothing on the ring (no concave corners) but carry the same error into shapes that have them.
- **The 150° V-bit in inch on a native leaf.** The rounding margin is 0.0077 mm there (q·tan 75° is 0.0047 of it). The
  path's simplification (`SimplifyConfig`) allows an XY error and a swept-envelope error of 0.012 mm, which a 150° cone
  spends along the leaf's flanks, where the depth changes slowly over a long run. Capping those tolerances at the motion
  share (0.005 mm at the default job accuracy) took the row from 0.0204 to 0.0135.

### What changed

- **Wall paths at the kernel share** (`strategy/vcarve.rs`). The offset rings of a bit that is not a sharp cone (including
  the finer steps of `lost_parts`) and a floor's perimeter are offset and thinned through `geom::Kernel` at the kernel
  share: the operation's for native shapes, as CV3c's Profile and Pocket and CV3d's Inlay are; for legacy shapes, which have
  no job accuracy of their own, the default job accuracy's (0.005 mm, which gives 0.00215 mm joins and thinning). The
  flat clearing layers and the V-bit's floor rings inside the floor keep the legacy offsets: they do not reach the wall.
  The floor area the perimeter is taken from (`clearing::floor_area`) keeps its legacy 0.01 mm joins, which add points
  only at the region's concave corners; the fixtures have none, so that error is not measured here.
- **Native simplification within the motion share** (`vcarve/simplify.rs`, `SimplifyConfig::for_operation`). For a native
  region the XY and envelope tolerances are capped at the motion share (0.005 mm at the default accuracy), the stage the
  path's simplification belongs to. The prepared operation carries it (`VCarveReady::motion`) to the depth plan. Legacy
  regions keep 0.012 mm; their 150° rows were within 0.02 mm already.
- **The oracle of `tests/vcarve_optimization.rs`** records the prior-sweep evidence of a G2/G3 line along the arc itself,
  in pieces within 0.002 mm of it, instead of replay's 0.01 mm chords shrunk by that slack. The finer floor perimeter of
  `dense_polygon_text` (metric, arcs on) re-routed a capped medial path so that its first roughing level, at a constant
  Z of −2 mm, became one arc of radius 64.6 mm while the deeper levels (whose Z varies by a micrometre) stayed linear. The
  slack alone read 0.017 mm of extra engagement there (0.0274 against the test's 0.02 mm). Read along the arc the row is
  0.0008 mm, as on the parent (inch 0.0022 against 0.0019). The generator's arc guard already holds such a roughing arc's
  sagitta to 0.009 · tan(half angle), so the real extra engagement is at most about 0.009 mm. The oracle still reads only
  the final text.

### Measurements

`tests/curve_vcarve.rs`, arcs off, gouge and excess in mm (a negative gouge stays that far from the drawing), parent
`855cb297` against this branch. The fixtures and the oracle are CV3d's.

Flat depth 1 mm, ring:

| Row | Units | Parent gouge | Parent excess | Gouge | Excess | Lines (parent → now) |
|---|---|---|---|---|---|---|
| Import | mm | −0.002133 | 0.018854 | −0.001073 | 0.014245 | 594 → 646 |
| Import | inch | −0.000919 | 0.020087 | −0.000137 | 0.015365 | 594 → 646 |
| Native | mm | 0.000264 | 0.019028 | 0.000569 | 0.007061 | 699 → 763 |
| Native | inch | 0.000711 | 0.021088 | 0.001550 | 0.009182 | 587 → 719 |

150° V-bit:

| Row | Units | Parent gouge | Parent excess | Gouge | Excess | Lines (parent → now) |
|---|---|---|---|---|---|---|
| Leaf, import | mm | 0 | 0.017895 | 0 | 0.017895 | 35 |
| Leaf, import | inch | 0.000189 | 0.018785 | 0.000189 | 0.018785 | 35 |
| Leaf, native | mm | 0 | 0.014775 | 0 | 0.006467 | 40 → 52 |
| Leaf, native | inch | 0.000189 | 0.020400 | 0.000189 | 0.013457 | 40 → 52 |
| Ring, import | mm | −0.001485 | 0.010961 | −0.001485 | 0.010961 | 144 |
| Ring, import | inch | 0.001376 | 0.005886 | 0.001376 | 0.005886 | 144 |
| Ring, native | mm | 0.000828 | 0.007724 | 0.000828 | 0.007724 | 182 |
| Ring, native | inch | −0.006278 | 0.017189 | −0.006278 | 0.017189 | 144 |

Tipped V-bits, ring:

| Bit | Row | Units | Parent gouge | Parent excess | Gouge | Excess | Lines (parent → now) |
|---|---|---|---|---|---|---|---|
| 90°, tip 0.25 | Import | mm | −0.003656 | 0.021714 | −0.003557 | 0.010662 | 741 → 2921 |
| 90°, tip 0.25 | Import | inch | −0.001853 | 0.022189 | −0.001853 | 0.011484 | 741 → 2921 |
| 90°, tip 0.25 | Native | mm | −0.001833 | 0.020218 | −0.001717 | 0.005669 | 1135 → 2766 |
| 90°, tip 0.25 | Native | inch | −0.002182 | 0.022172 | −0.002090 | 0.008641 | 1135 → 2766 |
| 150°, tip 0.1 | Import | mm | −0.003213 | 0.020946 | −0.002453 | 0.009146 | 741 → 2921 |
| 150°, tip 0.1 | Import | inch | 0.001641 | 0.019953 | 0.001641 | 0.009312 | 741 → 2921 |
| 150°, tip 0.1 | Native | mm | −0.002213 | 0.020241 | −0.001659 | 0.005757 | 1135 → 2769 |
| 150°, tip 0.1 | Native | inch | −0.003018 | 0.022350 | −0.005262 | 0.011481 | 1135 → 2769 |

The approved thresholds, 90° sharp V-bit, arcs on and off alike, unchanged by this work:

| Row | Units | Gouge | Excess | Threshold | Lines (parent → now) |
|---|---|---|---|---|---|
| Leaf, import | mm / inch | 0 / 0.000189 | 0.015301 / 0.017000 | 0.02 | 45 |
| Leaf, native | mm | 0 | 0.005332 | 0.0114 | 52 |
| Leaf, native | inch | 0.000189 | 0.007834 | 0.0127 | 50 → 52 |
| Ring, import | mm / inch | −0.001695 / −0.002850 | 0.009276 / 0.010113 | 0.02 | 144 |
| Ring, native | mm | 0.000362 | 0.006204 | 0.0069 | 255 |
| Ring, native | inch | 0.001514 | 0.009396 | 0.0095 | 158 |

The inlay rows are unchanged. No row gouges past the oracle's bounds: the native gouge of the wide-bit rows stays at
0.000189 (held to 0.001). The native flat-depth row in inch reads 0.0016 mm (0.0007 on the parent), the same reading of the
rounded text as the native ring's 0.0015 (CV3d's measurements); the flat-depth test holds gouge to 0.02 mm.

The cost is lines: a tipped V-bit's rings are about 2.5 to 4 times as long, since their chords now stand within 0.002 mm of
the offsets instead of 0.02; a floor's perimeter gains a few percent.

### Golden changes

Legacy output changes only where a V-carve has a floor (a depth limit or a flat depth) or a tipped bit; no other operation
changes.

- `tests/data/vcarve_circle.snapshot.nc`: a legacy circle carved 3 mm deep with a 90° V-bit has a floor. Its perimeter path
  and that path's roughing passes have more vertices (5243 → 5330 lines; the same depths; cutting length 3871.9 →
  3872.0 mm), and the seam points at the floor's extremes moved 0.003 mm in.
- `tests/golden/oval-sign/` (85 of 160 files) and `tests/golden/sample-oval/` (80 of 160): both V-carve operations have a
  floor (60° V-bit at 2.4 mm, 30° engraving bit at 1 mm). Their perimeters are finer, and the medial axis, which leaves an
  edge inside the floor to the floor passes when it can prove the floor covers it, proves more of them against the finer
  outline. In `oval-sign` (metric): operation 1 10217 → 10862 cutting moves, 9697.7 → 9634.0 mm; operation 2 16033 →
  16501 moves, 6523.7 → 5407.0 mm, 1597 → 1070 rapids. The On-line and Outside operations are byte-identical. The summary's
  cutting length and time follow (20304 → 19124 mm, 51 min 29 s → 44 min 44 s), and the notes change only in the count of
  arcs written as G2/G3. Every dialect, unit and arcs case changes the same way.

A height field of operations 1 and 2 (the exact lowest point of the V-bit's cone over every move, on a 0.02 mm grid;
`patio-gcode` on `examples/projects/oval-sign.project.json`, arcs off) compares the cells each program cuts to within
0.02 mm of the floor with the cells where the other leaves more than the full floor's cusp, 0.12 mm. Operation 2 (30°,
1 mm): 78 cells that the parent cuts to the floor stand more than 0.12 mm high here, up to 0.241 mm (X166.44 Y30.80, in the
floor sliver of the letter "t"); none the other way. Operation 1 (60°, 2.4 mm): 2 such cells, up to 0.122 mm; none the
other way. So not every dropped medial edge was covered: the [review of #260](#review-of-260) found it, and it is open.
Near the floor's edge the new program cuts closer to the walls (operation 1: 490 527 cells deeper by over 0.01 mm). This is
a reading of the program, not a machine test.

### Latency

Paired release runs on one host and session (`cargo run --locked --release --example bench_baseline -- --runs 5`, two
rounds each, parent `855cb297` against this branch, interleaved), medians of the two rounds; IQR is the larger of the
rounds':

| Fixture | Parent cold (ms) | Cold (ms) | Change | IQR | Parent warm | Warm | Parent edit | Edit | Output | Cache hits/misses |
|---|---|---|---|---|---|---|---|---|---|---|
| small-cli | 1.24 | 1.20 | -3.6 % | 0.49 | 0.33 | 0.32 | 0.00 | 0.00 | identical | same |
| mixed-toolchange | 0.69 | 0.69 | -0.9 % | 0.34 | 0.24 | 0.23 | 0.47 | 0.42 | identical | same |
| tx35-atc | 0.91 | 0.84 | -7.3 % | 0.15 | 0.46 | 0.41 | 0.83 | 0.70 | identical | same |
| complex-vcarve | 848.14 | 847.31 | -0.1 % | 8.39 | 19.49 | 18.86 | 22.04 | 21.86 | changed (35478 → 35170 lines) | same |
| large-relief | 104.44 | 104.73 | +0.3 % | 2.67 | 3.59 | 3.67 | 0.00 | 0.00 | identical | same |
| array-parts-expand | 243.27 | 245.98 | +1.1 % | 6.53 | 10.72 | 10.54 | 243.38 | 242.26 | identical | same |
| adaptive-ellipse | 260.16 | 260.31 | +0.1 % | 4.69 | 4.64 | 4.60 | 0.00 | 0.00 | identical | same |
| pocket-ellipse | 46.20 | 48.16 | +4.3 % | 4.36 | 1.51 | 1.51 | 0.00 | 0.00 | identical | same |
| trochoidal-ellipse | 52.44 | 53.46 | +1.9 % | 0.90 | 6.58 | 6.61 | 0.00 | 0.00 | identical | same |
| grid-5k-shapes | 355.01 | 363.58 | +2.4 % | 13.05 | 331.14 | 333.38 | 0.00 | 0.00 | identical | same |

"Same" means the same cache hits and misses, cold, warm and after an edit. complex-vcarve (the built-in Oval sign sample)
is the only fixture whose output changes: its V-carves have floors, as in the golden files above (35478 → 35170 lines),
and its cold generation is unchanged (−0.1 %). Every other fixture's output is byte-identical; their differences are
within their IQR or under 5 % (the largest slowdown, pocket-ellipse, +4.3 % with an IQR of 4.36 ms). Cancellation p95 0.528 and 0.515 ms
(parent) against 0.411 and 0.680 ms; peak RSS 324 124 and 325 856 KiB against 321 344 and 320 764 KiB. All within the
approved latency thresholds; reported as evidence, not asserted in CI.

No benchmark fixture has a tipped V-bit or a native V-carve. For a legacy job with a tipped bit, the `vcarve_circle` project
with its V-bit given a 0.25 mm tip, `patio-gcode` end to end (load, generate, verify, write; seven interleaved release runs)
takes 224.0 ms on the parent and 249.6 ms here (+11 %), and writes 20 493 lines against 5209: its rings now carry a point
every few tenths of a millimetre. That job is outside the benchmark set and its thresholds, so it is reported, not judged.
Thinning a legacy job's rings at 0.005 mm instead would save little (the ring: 2242 lines against 2921, excess 0.0115 to
0.0129 mm).

The two builds share one target directory, whose freshness check went by modification time between the two source
trees: the first parent build linked this branch's library. Each build here followed a `touch` of its own tree, and
each binary was checked by its output (the `vcarve_circle` project: 5250 lines on the parent, 5337 here).

### Tests

- `tests/curve_vcarve.rs`: every V-carve row's gouge and excess within 0.02 mm. The flat-depth and tipped-bit tests are
  renamed for what they now prove (`vcarve_ring_with_a_flat_depth_stays_within_the_job_accuracy`,
  `vcarve_ring_with_a_tipped_bit_stays_within_the_job_accuracy`); `vcarve_with_a_wide_bit` holds its native rows to
  0.02 mm and their gouge to 0.001. All three fail on the parent.
- `vcarve::simplify::tests::a_native_region_simplifies_within_its_motion_share`: the cap, and a 0.008 mm bow that legacy
  simplification removes and a native region keeps.
- `tests/vcarve_optimization.rs`: the oracle's arc evidence above; every test passes.

### Decisions to revisit

- Legacy V-carves offset their wall paths at the default job accuracy's kernel share whatever the project's job accuracy
  says, since legacy shapes do not read it elsewhere either. Tying them to the job accuracy would make a coarser setting
  cheaper and a finer one dearer.
- A tipped V-bit's program is 2.5 to 4 times as long, and a legacy tipped job about 11 % slower end to end. The maintainer
  accepted that cost on 20 December and rejected the coarser legacy thinning (0.005 mm; about a quarter fewer lines, excess
  up to 0.0129 mm, over the kernel share): see [review of #260](#review-of-260).
- Post arc fitting can fit a roughing level whose Z is constant while the levels below it, whose Z varies by a micrometre,
  stay linear. The arc guard bounds the extra engagement; making the levels fit alike would remove it.

## Review of #260

The independent review of #260 (20 December) found:

- **N1, the floor's coverage proof.** The medial axis drops an edge inside a V-carve's floor when the floor's outline contains
  it (`covered_by_floor` in `vcarve/medial.rs`): it assumes the floor passes cut everything inside the outline. In a sliver of
  floor with no interior pass that is false. #260's finer perimeter makes the outline contain more medial edges, so more were
  dropped: the 78 cells above (about 92 spots, 0.24–0.26 mm, where the parent cut a medial leaf). The parent has the same
  flaw: on the letter "t" alone (the test below, run on `855cb297`) it leaves 0.2496 mm.
  Resolved by the passes along the floor's slivers: see [floor slivers](#floor-slivers).
- **N2.** This record said the native simplification was capped at 0.004 mm; the code caps it at the motion share, 0.005 mm
  at the default accuracy, with which 0.0135 mm was measured. Corrected above.
- **A nit.** `prepare` filled a variable named `motion` from `ctx.kern`, right only while the shares are equal. It now takes
  the motion share from the tolerance the native shapes were read at; the kernel share still comes from `ctx.kern`.
- The author's evidence put the tipped-bit cost to the maintainer.

The maintainer decided on 20 December 2026:

1. **Tipped V-bits:** the cost is accepted. The kernel-share thinning stays (programs 2.5–4× longer, a legacy tipped job
   about 11 % slower end to end); the cheaper 0.005 mm legacy thinning is rejected.
2. **Floor coverage proof:** fix it in #260 before merge, with a test, then regenerate and explain the goldens.

Fixed here: N2, the height-field paragraph above (it said the extra stock was within the floor passes' cusps), and the nit
(no output changes).

**N1 went back to the maintainer.** A proof that drops an edge only where the passes the program cuts (the perimeter,
every candidate set of interior passes, and the area a flat end mill clears) bring the cone within the cusp plus the floor's
simplification budget, stepping along the edge by the proven slack, holds the letter "t" to 0.139 mm. The test that
measures it (the Oval sign's letter "t" with its operation 2, read from the final G-code: the exact lowest point of the cone
over every move on a 0.01 mm grid inside the floor, held to 0.12 mm plus the grid's 0.026 mm) fails on the head at 0.243 mm. It is sound but keeps whole edges wherever the floor's own
rings, thinned at 0.02 mm, leave a little more than the cusp, and the cost goes far past the approved thresholds. The
Oval sign (`patio-gcode`, arcs off; latency: `bench_baseline --runs 5 --only complex-vcarve`, paired against the parent):

| Proof | Lines | Estimated time | Cold generation | Op 2 cells: parent at the floor, > 0.12 mm here | Op 1 | Letter "t" |
|---|---|---|---|---|---|---|
| Outline, legacy perimeter (parent) | 35 863 | 58.3 min | — | — | — | 0.2496 |
| Outline, finer perimeter (#260 head) | 35 395 | 48.6 min | −0.1 % | 78 (up to 0.241) | 2 (0.122) | 0.2430 |
| Passes within the cusp + simplification budget | 80 022 | 142.3 min | +54 % | 1 (0.120) | 0 | 0.1394 |
| The same + 0.01 mm | 41 263 | 59.9 min | +26 to +42 % | 70 (0.153) | — | 0.1610 |
| The same + 0.02 mm (the rings' thinning) | 39 868 | 57.4 min | +22 to +24 % | 72 (0.167) | 0 | 0.1610 |

The proof itself is cheap (with every edge proven, cold generation is +2 to +3 %); the cost is the edges it keeps. Keeping
only the uncovered stretches of an edge (478 mm in all) still gave 140 minutes, so the planner's handling of a kept edge
inside a floor, not its length, drives the cost; that was not pursued. A cheaper alternative not measured here is to fix the
floor passes so that the outline proof's assumption holds (a pass along every sliver without one).

The maintainer decided on 20 December 2026 (superseding decision 2 above): merge #260 with N1 as a **known item**, then
try passes along slivers in a separate package, held to the 0.12 mm cusp and the 5 % latency threshold; if that fails too,
it goes back to the maintainer. The goldens stay as #260 left them. `tests/vcarve_floor_cusp.rs`
(`a_floor_sliver_without_interior_passes_known_item`) prints the letter's reading and holds it to 0.25 mm (0.2430 today),
so it cannot grow unnoticed; when the sliver passes land, its bound becomes the cusp plus the grid's slack. The strict proof
is kept off the sprint branch, on the local branch `sprint-native-curves/cv4b-floor-cover-strict` (`11f06ae`).

## Floor slivers

Changed since in the [follow-ups of the #226 review](followups.md#v-carve-floors), with new figures.

The package the maintainer asked for after #260 (decision of 20 December above): passes along the parts of a V-carve floor
that its passes leave above the cusp, so that what `covered_by_floor` assumes is true. Parent: the sprint head `27483bc8`
(#260 merged).

### Construction

`vcarve/sliver.rs`, called from `prepare_floor_strategies` (`floor.rs`), which now takes the operation's wall paths:

- **What is left.** Per piece of the floor (an outline and its holes, in parallel): the floor less the round-capped stroke
  (`clip::stroke`) of every pass cut at the floor's depth, the `WallPerimeter` and the baseline rings. A stroke's radius is
  the cusp's reach, half the rings' stepover (0.12 mm on a 90° bit at the default full cusp), shortened by the pass's
  height above the floor × tan(half angle), as a pass held off the wall by the margin reaches less far.
- **What counts.** Parts narrower than 2 × 0.01 mm are dropped: shrunk by 0.01 mm with `clip::offset_keeping_specks`
  (which, unlike `offset`, keeps a part a few micrometres across), nothing is left of them. 0.01 mm is half the 0.02 mm the
  floor's rings are thinned at, the ridge that thinning leaves between two rings anyway.
- **Passes.** Each remaining part gets a point when one holds it, else a straight pass when one holds it (its vertices within
  the reach less 0.01 mm), else a centre line between its two sides. Every pass is validated by `Boundary::floor_path`, and
  the parts are checked again against the new passes, up to 4 rounds.
- **Cutting them.** Each pass is spliced as a detour from the nearest `FloorInterior` pass (out along a link, the pass, back),
  at most 4 × reach away, both links checked by `Boundary::permits_flat` at the floor's depth; one with no such link is cut
  on its own. The passes are computed once against the baseline rings and spliced into every candidate (rings, connected
  contours, raster).
- Cancellation is checked before each piece, between the strokes of a band (each one call of the polygon engine) and before
  each splice.

### Before and after

- **The test.** `tests/vcarve_floor_cusp.rs` (`a_floor_sliver_without_interior_passes_is_cleared_to_the_cusp`): the Oval
  sign's letter "t" (operation 2, 30° bit, 1 mm deep), read from the final G-code on a 0.01 mm grid, held to the cusp
  0.12 mm plus the grid's slack (0.1464). It reads **0.1392 mm** here, 0.2430 on the parent (fails there).
- **Height field** of operations 1 and 2 (the exact lowest point of the cone over every move, 0.02 mm grid; the
  `grbl-metric-noarcs` goldens, parent against here). "At the floor" is within 0.02 mm of it; "high" is more than the cusp,
  0.12 mm, above it.

| Sample | Operation | Parent at the floor, high here | At the floor here, high on the parent (worst on the parent) | Cells at the floor (parent → here) |
|---|---|---|---|---|
| `oval-sign` | 1 (60°, 2.4 mm) | 0 | 6458 (0.245 mm) | 235 643 → 251 126 |
| `oval-sign` | 2 (30°, 1 mm) | 0 | 2581 (0.268 mm) | 34 786 → 39 033 |
| `sample-oval` | 1 (60°, 2.4 mm) | 0 | 6458 (0.245 mm) | 235 642 → 251 125 |
| `sample-oval` | 2 (30°, 1 mm) | 0 | 2581 (0.268 mm) | 34 786 → 39 033 |

The two samples are the same sign (the example file and the built-in sample). This is a reading of the program, not a
machine test.

- **Oracle rows.** Every gouge and excess of `tests/curve_vcarve.rs` reads as on the parent (the "now" columns of
  [Measurements](#measurements)); only the flat-depth rows' line counts change, as their floor gains sliver passes: import
  646 → 802 (mm and inch), native 763 → 804 (mm) and 719 → 796 (inch).

### Golden changes

Only V-carves with a flat floor change; every other operation is byte-identical. `grbl-metric-noarcs`, parent → here;
every dialect, unit and arcs case changes the same way.

| Golden | Files | Lines | Cutting moves per V-carve operation | Cutting length | Estimated time |
|---|---|---|---|---|---|
| `tests/data/vcarve_circle.snapshot` | 2 of 2 | 5329 → 5857 | 5310 → 5838 | 3872.0 → 3971.2 mm | 355.5 → 364.4 s |
| `opt-vcarve-flat` | 5 of 10 (`.nc`) | 365 → 409 | 132 → 176 | 564.8 → 569.0 mm | 3 min 15 s, unchanged |
| `oval-sign` | 90 of 160 | 34 807 → 41 984 | op 1: 10 862 → 14 062; op 2: 16 501 → 20 461 | 19 124 → 20 206 mm | 44 min 44 s → 46 min 58 s |
| `sample-oval` | 90 of 160 | 35 180 → 42 367 | op 1: 11 065 → 14 261; op 2: 16 991 → 20 961 | 21 309 → 22 406 mm | 25 min 11 s → 26 min 21 s |

- `vcarve_circle` (a legacy circle 3 mm deep, 90° V-bit): detours of two to five points from the first floor ring, at both
  depth levels, to the spots its 0.02 mm-thinned chords leave between it and the perimeter's band.
- `opt-vcarve-flat`: a detour at each of the four floor corners, where the rings' corners stand more than a stepover apart
  (the spot on the bisector); two rings start one vertex further along. The notes are unchanged.
- `oval-sign` and `sample-oval`: sliver passes (the letter "t" among them) and corner spots in both V-carves; rapids change
  by a few (op 1 324 → 319, op 2 1070 → 1078 on `oval-sign`); the On-line and Outside operations are byte-identical. The notes
  change only in the count of arcs written as G2/G3 (`oval-sign` metric 590 → 675, imperial 608 → 702).
- `tests/vcarve_optimization.rs` (phase 6): the sign's Phase 5 geometry gains about 15 % commands (unconfigured 29 686 →
  33 997, configured 28 660 → 32 967, arcs 25 703 → 29 877); its bounds move to 34 700, at least 15 % (was 22 %) and 11 %
  (was 18 %) below Phase 5.

### Latency

Paired release runs on one host and session (Intel Xeon 2.30 GHz, 4 threads, rustc 1.97.0): `bench_baseline --runs 5`,
parent `27483bc8` against this branch's code (`93b68b9f`), two interleaved rounds of the full set, then two interleaved
rounds of `--only <fixture>` for each fixture's own peak RSS. Medians of the two rounds; IQR is the largest of the four.

| Fixture | Parent cold (ms) | Cold (ms) | Change | IQR | Parent warm | Warm | Change | Parent edit | Edit | Change | Peak RSS KiB (parent → here) | Output | Cache hits/misses |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| small-cli | 1.20 | 1.21 | +0.2 % | 0.08 | 0.32 | 0.31 | −4.2 % | — | — | — | 12 218 → 12 136 (−0.7 %) | identical | same |
| mixed-toolchange | 0.92 | 0.57 | −37.9 % | 0.24 | 0.24 | 0.21 | −10.3 % | 0.42 | 0.40 | −5.1 % | 13 076 → 12 884 (−1.5 %) | identical | same |
| tx35-atc | 0.90 | 0.74 | −17.8 % | 0.22 | 0.45 | 0.41 | −9.9 % | 0.68 | 0.65 | −3.8 % | 13 036 → 12 954 (−0.6 %) | identical | same |
| complex-vcarve | 837.92 | 925.39 | **+10.4 %** | 24.54 | 18.70 | 22.40 | **+19.8 %** | 21.60 | 24.86 | **+15.1 %** | 51 678 → 63 030 (**+22.0 %**) | 35 170 → 42 357 lines | same |
| large-relief | 103.36 | 103.50 | +0.1 % | 2.08 | 3.73 | 3.72 | −0.4 % | — | — | — | 17 668 → 17 280 (−2.2 %) | identical | same |
| array-parts-expand | 241.83 | 242.60 | +0.3 % | 6.16 | 10.74 | 10.75 | +0.1 % | 244.48 | 244.50 | +0.0 % | 44 646 → 44 392 (−0.6 %) | identical | same |
| adaptive-ellipse | 260.74 | 257.86 | −1.1 % | 4.87 | 4.51 | 4.58 | +1.7 % | — | — | — | 17 792 → 17 496 (−1.7 %) | identical | same |
| pocket-ellipse | 45.68 | 45.19 | −1.1 % | 0.25 | 1.49 | 1.45 | −2.8 % | — | — | — | 13 350 → 12 936 (−3.1 %) | identical | same |
| trochoidal-ellipse | 51.36 | 51.98 | +1.2 % | 1.68 | 6.37 | 6.35 | −0.4 % | — | — | — | 19 252 → 18 312 (−4.9 %) | identical | same |
| grid-5k-shapes | 344.65 | 344.19 | −0.1 % | 10.40 | 322.02 | 317.56 | −1.4 % | — | — | — | 304 522 → 303 754 (−0.3 %) | identical | same |

- **complex-vcarve** (the built-in Oval sign, both V-carves with flat floors) is the only fixture over the thresholds, and
  the only one whose output changes; it is the recorded exception below. Its round medians: cold 850.2 / 825.6 ms on the
  parent against 945.2 / 905.6 here; peak RSS 54 300 / 49 056 against 63 516 / 62 544 KiB.
- Every other fixture's output is byte-identical and within the thresholds: no cold slowdown over 1.2 % (trochoidal-ellipse);
  no warm or edit slowdown over 1.7 % (adaptive-ellipse warm); no peak RSS higher.
- "Same" cache: identical prepare and plan hits and misses, cold, warm and after an edit, for every fixture.
- **Cancellation** (`bench_baseline`'s probe, large-relief): p95 0.429 and 0.500 ms on the parent against 0.592 and 0.644
  here, within parent + 1 ms. The probe does not reach a V-carve, so a scratch probe (not committed) also cancelled the
  Oval sign (`examples/projects/oval-sign.project.json`) at every 25 ms from 25 to 900 ms, three times, two interleaved
  rounds: p95 10.4 and 8.3 ms on the parent against 6.8 and 9.0 ms here, the longest 13.2 against 12.6 ms. The new loops
  add no uninterruptible stretch longer than those already there.
- The process's peak RSS over the full set is the 5000-shape grid's: 324 040 and 324 688 KiB on the parent, 321 116 and
  321 880 here.

These are reported as evidence, not asserted in CI. The figures the maintainer saw before deciding (one round, `--only
complex-vcarve`): cold +11.5 %, warm +17 %, edit +7.6 %, peak RSS +16 %.

### The maintainer's exception

The maintainer decided on 20 December 2026 to accept the cost of these passes, held to the 0.12 mm cusp plus the slack
below (see the review of #261): a recorded latency exception for V-carves with flat floors, measured on complex-vcarve
above (cold +10.4 %, warm +19.8 %, edit +15.1 %, peak RSS +22.0 %; the Oval sign's program about a fifth longer and
2 minutes longer to cut). No ring-chaining speed-up is bundled.
Every other fixture keeps the approved thresholds ([recorded decisions](../../plans/native-curves.md#recorded-decisions)).

### Decisions to revisit

- **The 0.01 mm slack.** A part of the floor narrower than 0.02 mm beyond the passes' reach gets no pass, so the floor can
  stand up to (reach + 0.01 mm) / tan(half angle) high there instead of the cusp: on a 30° bit 0.037 mm over it. Tied to the
  rings' thinning below.
- **Floor rings thinned at 0.02 mm.** The rings' chords leave spots between them and the perimeter's band (the
  `vcarve_circle` detours); thinning them finer would remove those detours and cost ring points instead.
- **Sliver passes at every pass-depth level.** The floor passes are cut at each depth level, and the detours with them
  (`vcarve_circle` cuts them at 1.5 and 3 mm). Only the last level holds the floor; the levels above may not need them.
- **Raster candidates computed against baseline rings.** *(Settled: the raster has [its own passes](followups.md#v-carve-floors).)* The passes are made once against the baseline rings and spliced into
  the connected and raster candidates too, which those candidates may not need where they cut the part already.
- **The cost.** The cheaper variants measured before the decision either missed the 0.12 mm cusp (0.16–0.18 mm) or bundled
  a change to every floor ring (the ring-chaining patch, declined for this package); a cheaper sound construction would bring
  complex-vcarve back within the thresholds.
- **The phase 6 command bounds** (`tests/vcarve_optimization.rs`; the first was tightened in the [follow-ups](followups.md#goldens)) were widened by the sliver passes' 15 %; a cheaper
  construction should tighten them again.

## Review of #261

A fresh read-only review asked for changes to the record, not the code. It found no gouge: of the points the sliver passes
cut deeper than the parent on the Oval sign, none lies outside the drawing or below the floor.

- **B1, the floor's reading.** With the 0.01 mm slack, a part narrower than 0.02 mm beyond the passes' reach gets no pass, so
  the floor is held to the cusp plus 0.01 mm / tan(half angle), not to 0.12 mm: the exact cone over every move, on a 0.02 mm
  grid, reads at worst 0.1566 mm on operation 2 (30°, X142.71 Y137.53) and 0.1368 mm on operation 1 (60°); 106 of the 107
  points above 0.146 mm stood there on the parent too, and no point the parent held to 0.12 mm now stands above 0.13 mm.
  The maintainer accepted that reading on 20 December; `docs/architecture/cam.md` and the recorded decisions now state it.
- **B2, the figures.** The maintainer accepted the exception on one round's figures (above) and was then shown the final
  measurement (edit +15.1 %, peak RSS +22.0 %) and confirmed it; the recorded decisions now say both.
- **N1, the phase-6 bounds.** The widening (about 2 % above the new counts) was put to the maintainer by name and confirmed;
  the comment above the bounds no longer gives the old percentages as current.
- **N2, a centre line outside its part.** Pairing a ring's sides at equal fractions is a centre line only for a simple
  sliver; on a cross 0.04 mm wide it runs through the quadrants. No fixture or synthetic case gouged, but a centre line is
  now used only when every point of it lies inside the floor piece (`centre_inside`), else the part's outline is the pass
  (`a_centre_line_that_leaves_its_part_is_not_used`). No output changed.
- **N3, an optional pass failing the operation.** A sliver pass the walls leave no room for (`floor_path` gives `None`) is
  now skipped instead of failing the operation with `VcarveFloorPathInvalid`, and its part is dropped (a retry would build
  the same pass). No output changed: no fixture skips one. Such a part can keep what the parent left (up to 0.24 mm on
  the Oval sign), so the floor's bound above holds only while every sliver pass can be placed; no test reaches the skip.
- Left as nits: what is left after the fourth round, or of a skipped pass, is dropped without a note; a straight pass is
  checked against the thinned core, so its bound is the reach plus `THIN` (0.002 mm). The `sliver.rs` comments now say
  so (CV4b closeout).

## Closeout

The accuracy and regression review, the import-default question, the end-to-end test, the latency and golden
comparison against `main` and the carried items are in [the CV4b review record](cv4b-review.md).
