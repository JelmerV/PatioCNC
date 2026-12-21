# Native curves, CV4b: closeout review

[Package contract](../../plans/native-curves-work.md#cv4b--integration-evidence-and-release-readiness),
[accuracy plan](../../plans/native-curves-accuracy.md), [CV4b record](cv4b.md) (the V-carve fixes, #260 and #261). Built on
the sprint head after #261 (`a17ec0a7`). This record holds the accuracy and regression review that decides the default of
the curve-keeping import, the end-to-end test, the comparison against `main` and the carried items.

**Outcome.** Every accuracy threshold holds, and the output of every shape that is not a curve is byte-identical to CV0's
baseline. The review found a regression in the import workflow that blocked switching the curve-keeping import on by
default: Clean up drawing did not join curve shapes, so a drawing made of separate pieces could no longer be closed after
import ([below](#import-default-blocked)). The maintainer chose way (a) on 21 December: Clean up now joins curve shapes,
and the curve-keeping import is on by default, with DXF and SVG circles imported as native circles and SVG cubics given
their own bound ([done](#done-clean-up-joins-curves-then-the-switch)). No hardware evidence exists: machine-cut coupons
are owed.

## Accuracy against the CV0 baseline and the CV3 thresholds

`tests/curve_baseline.rs`, `tests/curve_vcarve.rs` and `tests/vcarve_floor_cusp.rs` on this branch, read from the final
GRBL text by their own readers (CV0's method). Baseline: CV0 (`6820be5`; for V-carve, CV3d's on `0480f34`). Final: this
branch. Gouge and excess in mm, mm output / inch output, arcs off unless stated. "Native" is the same drawing as a curve
shape: the DXF and SVG fixtures imported with curves kept, the circle stored as two half arcs (what the Circle tool draws).

| Threshold (approved 18–20 December) | Baseline, mm / inch | Final, mm / inch | Limit | Holds |
|---|---|---|---|---|
| DXF slot outside, gouge | 0.035124 / 0.035266 | 0.005435 / 0.006154 | ≤ 0.0200 | yes |
| Drawn circle outside, gouge | 0.011234 / 0.011729 | native 0.005965 / 0.006899 | ≤ 0.0084 | yes, for native circles |
| SVG cubic outside, gouge | 0.019590 / 0.020166 | 0.005334 / 0.005060 | ≤ 0.0146 | yes |
| SVG cubic pocket, gouge | 0.017778 / 0.017843 | 0.004776 / 0.005563 | ≤ 0.0133 | yes |
| SVG cubic pocket, excess | 0.017975 / 0.017360 | 0.003607 / 0.004473 | ≤ 0.0134 | yes |
| DXF slot on line | 0.019602 / 0.020043 | 0.005421 / 0.006071 | ≤ 0.0147 | yes |
| DXF slot, arcs on, every operation (CV3c) | to 0.019260 / 0.020033 (on line) | ≤ 0.000063 (mm) | ≤ 0.001 (mm) | yes |
| Native circle, arcs on, every operation | — | ≤ 0.001663 / 0.002053 | ≤ 0.005 | yes |
| Legacy circle, arcs on | ≤ 0.000312 / 0.001907 | identical | baseline + 0.0005 | yes |
| Every native profile, pocket or on-line row | — | worst 0.006627 / 0.008014 (SVG pocket excess, arcs on) | ≤ 0.02 | yes |
| V-carve leaf, native, excess | import 0.015301 / 0.017000 | 0.005332 / 0.007834 | ≤ 0.0114 / 0.0127 | yes |
| V-carve ring, native, excess | import 0.009276 / 0.010113 | 0.006204 / 0.009396 | ≤ 0.0069 / 0.0095 | yes |
| Every V-carve and inlay row, gouge and excess | flat depth to 0.0211, 150° 0.0204, tipped to 0.0224 | worst 0.018785 (150° leaf, import, inch) | ≤ 0.02 | yes |
| V-carve floor (Oval sign, read from the program) | 0.2496 mm on the letter "t" (before CV4b) | 0.1392 on the "t"; worst 0.157 (30°) / 0.137 (60°) | cusp + 0.01 / tan(half angle) | as accepted |

- **Legacy output is unchanged.** All 48 rows of CV0's table, the drawing as today's import makes it, have the same
  G-code hash (FNV-1a) as on CV0's base: no shape that is not a curve cuts differently. The only legacy output changes on
  the sprint are the V-carve floors and tipped bits of [CV4b](cv4b.md#golden-changes).
- **The legacy circle stays at CV0's row.** The drawn circle's threshold (≤ 0.0084) is met by native circles, which the
  Circle tool draws since CV2d. A DXF `CIRCLE` and an SVG `circle` element imported as legacy circles until the last
  CV4b package, so their outside profile with arcs off stayed at 0.0108–0.0121 mm. With curves kept (now the default)
  they import as native circles and meet it: 0.006333 / 0.006965 mm (DXF, mm and inch output), 0.006333 / 0.006951
  (SVG) for a radius of 25.4 mm (`curve_baseline::imported_circles_are_native_with_curves_kept`). Imported without
  curves kept they stay legacy circles at CV0's row.
- **V-carve known items.** The flat-depth, 150° and tipped rows that CV3d left past 0.02 mm are within it
  ([CV4b](cv4b.md#measurements)); with the sliver passes the flat-depth ring's program is longer (646 → 802 lines) and its
  rows are unchanged.

### Import rows, curves kept and not

The same file through the same importer, `keep_curves` off (today's default) and on. Gouge / excess, mm output, arcs off;
inch in brackets where it is the worse.

| Fixture | Operation | Curves not kept | Curves kept |
|---|---|---|---|
| DXF slot (lines and arcs) | Outside | 0.035124 / 0.000000 (inch 0.035266) | 0.005435 / 0.000641 (inch 0.006154 / 0.001327) |
| DXF slot | Pocket | 0.000000 / 0.019956 (inch excess 0.020559) | 0.000575 / 0.004903 (inch 0.001645 / 0.006045) |
| DXF slot | On line | 0.019602 / 0.019583 (inch 0.020043) | 0.005421 / 0.005407 (inch 0.006071) |
| SVG cubic and lines | Outside | 0.019590 / 0.019433 (inch 0.020166) | 0.005334 / 0.003776 |
| SVG cubic | Pocket | 0.017778 / 0.017975 | 0.004776 / 0.003607 (inch 0.005563 / 0.004473) |
| SVG cubic | On line | 0.000945 / 0.000765 (inch 0.002058) | 0.003707 / 0.003642 (inch 0.004900) |
| DXF circle (mm and inch units) | Outside | 0.010844 / 0.000775 (inch 0.012066) | a native circle since the last package: 0.006333 / -0.000339 (inch 0.006965 / 0.000662) |
| SVG leaf (V-carve) | V-carve | 0.000000 / 0.015301 (inch 0.017000) | 0.000000 / 0.005332 (inch 0.007834) |

Keeping curves takes every compensated row from up to 0.035 mm to at most 0.0062 mm. The one row it makes worse, the SVG
cubic on line, stays within the motion share: the native shape is cut at 0.005 mm chords, the polyline at the import's
finer flattening.

## Import default: blocked

The decision of 19 December switches the default once this review passes. Before switching, the review imported every
SVG and DXF in the repository (27 files: the brand assets, the documentation's workspace drawings, `tests/data/sample.svg`
and the two fit-joints fixtures) both ways and ran Clean up drawing's join (0.05 mm) on the result.

| File | Pieces | Open | Closed after Clean up, curves not kept | Curves kept |
|---|---|---|---|---|
| `tests/fixtures/fit_joints/box-3mm.svg` | 219 | 219 | 6 shapes, none open | 216 shapes, 216 open |
| `tests/fixtures/fit_joints/egg-crate-3mm.dxf` | 7 | 2 | 7 shapes, none open | 7 shapes, 2 open |
| the other 25 files | 3–1266 | 0–5 | unchanged by the setting | unchanged by the setting |

- **The blocker.** Clean up leaves curve shapes alone (CV4a, [decisions to revisit](cv4a.md#decisions-to-revisit)), so a
  drawing exported as separate lines or arcs (slotfit's boxes, many CAD exports) stays a set of open curves. The import
  then offers Clean up, which joins nothing, and the shapes cannot be pocketed, profiled as closed parts or fitted. With
  the default switched, `app::import::tests::fitting_an_import_requires_separate_confirmation` fails for this reason (the
  box no longer offers Fit joints after Clean up). This is a regression of a shipped workflow, so the switch was not made.
- **Also found, not blocking alone.** A cubic that is not turned back into an arc keeps the SVG reader's tolerance,
  0.2 mm per millimetre user unit, whenever its source has arcs and no id names its element
  ([CV2c](cv2c.md#what-it-keeps); the ellipse's bound was left to this review). In `tests/data/sample.svg` cubics (a heart,
  letters) sit beside a circle and a rounded rectangle, so two of its shapes import with `ce` 0.2 mm, over the source
  share (0.005 mm), which CAM warns about. The polylines carry the same error and say nothing; with curves kept by
  default every such file would warn. The documentation's workspace drawings keep 580–1036 shapes within 0.0529 mm for
  the same reason.
- **Circles.** A DXF `CIRCLE` and an SVG `circle` stay legacy circles with curves kept; nothing to decide for the switch.
- **Ways forward, for the maintainer.** (a) Join curve shapes in Clean up: open curves whose ends meet within the
  tolerance become one curve (exact, with `curve::Builder`'s bridging), and a curve meeting a polyline becomes a polyline,
  named, with Undo (CVD4); then switch. (b) Join in the importer: the DXF import already joins pieces whose ends meet within
  0.01 mm, curves kept; the SVG import would join the ends of different paths the same way; then switch. (c) Switch with an exception: Clean up
  converts open curve shapes it would join into polylines (named, Undo). (d) Keep the import opt-in and add the
  Preferences setting (off) so the curve-keeping import can be used at all. Today no setting reaches it: the app imports
  polylines only, and the feature pages that mention "imported with curves kept" describe a path the app does not offer.
  The reader's bound needs its own fix (judge such cubics by the elements' geometry, or read an ellipse from the source)
  or an accepted warning.

The drafted switch (core default, a Preferences checkbox stored as `import_curves`, missing meaning on, tests) is not on
this branch.

**Maintainer's decision (21 December):** way (a). Clean up joins curve shapes, then the default switches. In the same
sprint, imported circles become native circles when curves are kept, and an SVG cubic that stays a cubic gets its real
bound. All three, and the switch, follow in the next CV4b package
([recorded decisions](../../plans/native-curves.md#recorded-decisions)).

### Done: Clean up joins curves, then the switch

The last CV4b package, in the order decided:

1. **Clean up joins curve shapes** (`cleanup::join`). Join takes open curve shapes with the open polylines. A chain of
   curves only becomes one curve, exactly: each piece keeps its segments, reversed where it runs the other way (an arc's
   bulge turns sign, a cubic's handles swap), and `curve::Builder` bridges a gap between two ends with a straight line
   (under 1 nm, `MIN_LEN_MM`, it moves the next start, which goes into the bound); the chain closes when its ends meet within the
   tolerance, and keeps the largest bound of its pieces. A chain with a polyline in it becomes a polyline of the
   pieces' points (a curve's derived points, within 0.0057 mm of it), as before; the curves it took in are named after
   the step ("… became polylines. Undo brings their curves back."): a curve in the joined path's place because the edit
   replaces it by a polyline, the others through the plan's new `ToolPlan::to_polyline`, which `consumed()` adds to
   the shapes it names. Simplify still leaves curves alone. Trim's own rejoin leaves curve shapes out, as before (its
   pieces are polylines, and it names nothing). Tests: `cleanup::join::tests` (exact ends, a gap within and past the
   tolerance, reversed pieces in any order, closing and open chains, the bound, curve with polyline either way round,
   Simplify) and `tests/curve_cleanup.rs` (through the tool and the document: no note for curves, three curves named
   for a polyline, Undo restoring every piece; slotfit's samples).
2. **The samples close.** `box-3mm.svg` imported with curves kept and cleaned is 6 closed curve shapes, as the polyline
   import gives, and is offered Fit joints with a design thickness of 3 mm; `egg-crate-3mm.dxf` is 7 closed shapes, none
   open. The parts' areas differ from the polyline import's by what the gaps change (a 0.02 or 0.04 mm gap is bridged
   by a line in the curve and closed by moving a point in the polyline). The other 25 files were unchanged by the
   setting before and are joined the same way.
3. **The switch.** `imports::Options::default()` keeps curves. The app's Preferences have a "Drawing import" section
   with *Keep curves of SVG and DXF drawings*, stored as `import_curves` (absent means on; no settings file before this
   package has the key, so nothing to migrate); the file import and the clipboard's SVG follow it. `svg::import` and
   `dxf::import` (the sample builder, tests) still read polylines. The two core tests that asserted "off by default" now
   assert on by default and off when asked; `app::import::tests::fitting_an_import_requires_separate_confirmation`
   passes with the switch; the Italian texts were added by hand.
4. **Imported circles are native** with curves kept: a DXF `CIRCLE` under a uniform scale becomes `Contour::circle_of`,
   exact; an SVG round outline the polyline walk made a circle of the app becomes that form when its cubics snapped back
   to arcs of one circle (its bound adds how far those arcs are from it), and otherwise stays the app's circle. Projects
   holding them save as format 3, as decided for the Circle tool. Rows above.
5. **The SVG cubic bound.** A cubic that stays a cubic in a file with arcs is tested for being a piece of an ellipse as
   usvg cuts one ([CV2c](cv2c.md#what-it-keeps), CV4b note): one that is not keeps its rounding, one that may be gets its
   own distance from that ellipse, never more than the reader's tolerance. `tests/data/sample.svg` imports with every
   bound at most 0.004973 mm (its circle's arc snap, a hair under the source share) and cuts without the CAM warning; an ellipse of radii 30 and 10 mm carries 0.0164 mm, its
   pieces' real distance (twice the exact maximum), where it carried 0.2. What still carries a bound over the source
   share: a real ellipse or arc under an uneven transform of a large radius (its pieces are that far off), and an arc
   snapped from a standard cubic in a file that has cubics of its own and no id for the element (the file may have meant
   the cubic: 0.000545 × the radius, over 0.005 mm from a radius of about 9.2 mm). Telling those apart needs the source
   element, which a file without ids does not name.

## End-to-end test

`tests/curve_end_to_end.rs`: a DXF (two LINEs, two ARCs, two LWPOLYLINE circles of half-circle bulges) and an SVG (a cubic
closed by lines, and a `circle` element) through the importer registry with curves kept, placed by the import command,
edited by the curve commands (the slot's right end moved 10 mm with its arc, a cubic handle moved), saved and opened again
(format 3), and cut. Read from the final text by `curve_vcarve`'s reader against the edited drawing computed in the test:

| Operation | Units | Arcs | Gouge | Excess | Lines |
|---|---|---|---|---|---|
| Profile outside, slot | mm | off / on | 0.005581 | 0.000265 | 289 / 157 |
| Profile outside, slot | inch | off / on | 0.006173 | 0.001343 | 289 / 157 |
| Pocket, cubic shape and circle | mm | off / on | 0.004471 / 0.004649 | 0.005598 / 0.005000 | 774 / 465 |
| Pocket, cubic shape and circle | inch | off / on | 0.004261 / 0.004513 | 0.005848 / 0.005060 | 774 / 461 |
| V-carve, ring of arcs | mm | off / on | 0.000362 | 0.006204 | 255 |
| V-carve, ring of arcs | inch | off / on | 0.001357 | 0.009239 | 158 |

The profile's gouge is the ramp's: it descends along chords at the motion share, arcs on or off, as decided for native
circles. Since the last package the SVG's `circle` element is a native circle (until then the Pocket cut a legacy circle
beside the curve shape: excess 0.003870 / 0.003099 mm, 862 / 510 lines in mm); the rows above are the native circle's,
whose pocket wall is now read at the motion share like every native wall. The test also imports
`tests/data/sample.svg` as the app does and cuts it on its lines: every bound at most the source share, and no
curve-accuracy warning (`the_sample_drawing_imports_as_curves_and_cuts_without_a_warning`).

## Latency against main

Against `main` 9219c5bf (before the sync of #241/#252/#262/#263/#264); `main` gained only #251 (simulation and preview,
no generation code) since the merge base `8891e061`. `bench_baseline --runs 5`, release, five interleaved rounds of
`main` and the sprint head on one host; timings are the mean of the round medians, cold medians listed per round.

| Fixture | Cold, main → head (ms) | Cold | Warm | Edit | Readback | Cache | Output |
|---|---|---|---|---|---|---|---|
| small-cli | 1.20/1.21/1.29/1.19/1.23 → 1.21/1.22/1.20/1.18/1.14 | −2.6 % | +0.00 ms | — | −0.00 ms | same | same |
| mixed-toolchange | 0.63/0.82/0.58/0.71/0.56 → 0.67/0.63/0.69/0.64/0.55 | −3.8 % | −0.03 ms | −0.02 ms | −0.01 ms | same | same |
| tx35-atc | 0.77/0.78/0.80/0.88/0.86 → 0.86/0.80/0.75/0.81/0.74 | −3.3 % | +0.00 ms | −0.03 ms | −0.01 ms | same | same |
| complex-vcarve | 829.8/831.8/846.5/819.6/819.0 → 903.2/901.2/916.9/900.8/897.0 | +9.0 % | +16.3 % | +14.6 % | +24.2 % | same | differs (33 215 → 40 974 moves) |
| large-relief | 100.4/101.1/101.2/103.6/100.3 → 103.6/99.9/101.6/103.7/102.4 | +0.9 % | +1.9 % | — | +0.01 ms | same | same |
| array-parts-expand | 234.1/240.4/238.1/232.1/232.7 → 236.7/230.4/237.2/239.8/239.4 | +0.5 % | −0.8 % | +0.1 % | +0.1 % | same | same |
| adaptive-ellipse | 260.6/259.6/249.8/253.6/247.1 → 253.1/246.3/249.8/249.8/248.1 | −1.9 % | −1.5 % | — | −0.04 ms | same | same |
| pocket-ellipse | 46.1/46.0/45.0/45.2/44.4 → 45.4/43.5/45.6/43.7/43.7 | −2.2 % | −0.03 ms | — | −0.02 ms | same | same |
| trochoidal-ellipse | 52.8/52.3/52.6/50.9/50.7 → 51.8/49.8/51.2/49.5/50.7 | −2.4 % | −2.9 % | — | −3.1 % | same | same |
| grid-5k-shapes | 358.4/333.1/363.2/335.3/337.8 → 335.3/338.4/337.8/337.3/353.2 | −1.5 % | −3.3 % | — | — | same | same |

Peak RSS, each fixture alone (`--only`, median of five runs; two for the three largest), KiB:

| Fixture | main | head | Change |
|---|---|---|---|
| (an empty run, three runs) | 11 192 | 11 796 | +5.4 % (+0.59 MiB) |
| small-cli | 11 592 | 12 212 | +5.3 % |
| mixed-toolchange | 12 064 | 12 744 | +5.6 % |
| tx35-atc | 12 296 | 12 780 | +3.9 % |
| pocket-ellipse | 12 416 | 13 092 | +5.4 % |
| large-relief | 16 776 | 17 452 | +4.0 % |
| adaptive-ellipse | 17 168 | 17 688 | +3.0 % |
| trochoidal-ellipse | 17 908 | 18 600 | +3.9 % |
| complex-vcarve | 51 380 | 57 230 | +11.4 % |
| array-parts-expand | 45 460 | 45 132 | −0.7 % |
| grid-5k-shapes | 316 212 | 328 692 | +3.9 % (one main run 304 108) |

Cancellation p95 (large-relief), per round: main 0.35–0.62 ms, head 0.41–0.60 ms, within main + 1 ms. The full set's peak
RSS: 321 464 KiB on `main`, 324 396 here (+0.9 %).

Against the approved thresholds, three exceptions, all recorded decisions:

1. **Tipped V-bits** (20 December): programs 2.5–4 times as long, a legacy tipped job about 11 % slower. No benchmark
   fixture has one.
2. **V-carves with flat floors** (20 December): complex-vcarve, accepted at cold +10.4 %, warm +19.8 %, edit +15.1 %,
   peak RSS +22.0 % against its parent; against `main` here cold +9.0 %, warm +16.3 %, edit +14.6 %, peak RSS +11.4 %.
   Its readback (+24.2 %) follows its 23 % more moves.
3. **Startup peak RSS** (21 December): the sprint's binaries carry about 163 KB more code, and a run that generates
   nothing uses about 0.6 MiB more. That fixed cost alone puts small-cli, mixed-toolchange and pocket-ellipse at
   +5.3–5.6 %; their output is identical and their timings within the thresholds, and each package passed the check
   against its own parent. The maintainer was shown the empty run at +4.5 %; these rounds read +4.3 % to +5.7 % (+0.48 to
   +0.61 MiB), within the 0.5–0.7 MB accepted.

Every other fixture is within the thresholds, with identical output and cache hits and misses.

### Against current main, after the sync (#268)

Against `main` ff9c6c0 (after #262's cut-through and the other main changes the sprint took in with #266), with this
package's head 1701041: `bench_baseline --runs 5`, release, five interleaved rounds on one host, a slower host than the
table above. Timings are the mean of the round medians; under 2 ms, the change is in ms.

| Fixture | Cold, main → head (ms) | Cold | Warm | Edit | Readback | Output and cache |
|---|---|---|---|---|---|---|
| small-cli | 1.70/1.69/1.74/1.67/1.68 → 1.74/1.71/1.75/1.74/1.69 | +0.03 ms | +0.02 ms | — | +0.00 ms | same |
| mixed-toolchange | 1.17/1.14/1.01/1.06/0.97 → 1.23/1.20/1.18/1.28/1.20 | +0.15 ms | +0.02 ms | +0.03 ms | +0.02 ms | same |
| tx35-atc | 1.28/1.43/1.44/1.42/1.25 → 1.43/1.40/1.30/1.51/1.35 | +0.03 ms | −0.06 ms | −0.00 ms | −0.00 ms | same |
| complex-vcarve | 1181/1177/1190/1218/1189 → 1309/1305/1364/1326/1299 | +10.9 % | +15.5 % | +17.6 % | +22.7 % | differs (33 215 → 40 974 moves) |
| large-relief | 151.8/149.1/151.7/153.3/148.2 → 151.5/144.9/148.9/146.2/143.9 | −2.5 % | +1.8 % | — | +0.05 ms | same |
| array-parts-expand | 338.3/339.4/340.2/346.5/354.9 → 339.6/346.7/350.7/337.2/336.4 | −0.5 % | −1.0 % | +0.6 % | −0.9 % | same |
| adaptive-ellipse | 358.7/358.2/362.8/364.4/359.9 → 362.8/376.7/371.0/361.9/365.6 | +1.9 % | +0.1 % | — | +2.5 % | same |
| pocket-ellipse | 63.4/63.7/64.1/64.0/63.9 → 63.4/74.2/64.2/63.8/64.6 | +3.5 % (median +0.4 %) | +2.1 % | — | +0.01 ms | same |
| trochoidal-ellipse | 72.1/72.1/72.3/72.8/72.5 → 71.9/105.8/73.1/72.7/73.4 | +9.7 % (median +1.1 %) | +12.6 % | — | +8.4 % | same |
| grid-5k-shapes | 467.7/461.0/486.6/475.3/461.1 → 458.4/475.3/472.1/483.5/460.7 | −0.1 % | −1.1 % | — | — | same |

- The head's second round was disturbed: pocket-ellipse and trochoidal-ellipse were slower in that round alone (74.2 and
  105.8 ms, an IQR of 7.8 ms on pocket-ellipse), and both are within 1.1 % by the medians of the five rounds.
- mixed-toolchange's +0.15 ms (cold, under 2 ms) is noise: eight more interleaved runs of it alone read 1.01 → 1.03 ms.
- Cancellation p95 per round: main 0.61–0.86 ms, head 0.55–1.21 ms, within main + 1 ms.
- complex-vcarve is the V-carve flat-floor exception. Against its parent it was accepted at cold +10.4 %, warm +19.8 %,
  edit +15.1 %, peak RSS +22.0 %. Against main on this host it reads cold +10.9 %, warm +15.5 %, edit +17.6 %, peak RSS
  +15.1 %. Its edit and cold figures are above the accepted ones; on the faster host above they were +14.6 % and
  +9.0 %. This package changes no generation code.

Peak RSS, each fixture alone (`--only`, median of five runs, ten for the empty run, tx35-atc and small-cli, two to four
for the largest), KiB:

| Fixture | main | head | Change |
|---|---|---|---|
| (an empty run) | 10 688 | 11 428 | +6.9 % (+0.72 MiB) |
| small-cli | 11 504 | 11 976 | +4.1 % |
| mixed-toolchange | 11 888 | 12 420 | +4.5 % |
| tx35-atc | 11 888 | 12 500 | +5.1 % |
| pocket-ellipse | 12 268 | 12 932 | +5.4 % |
| large-relief | 15 392 | 15 912 | +3.4 % |
| adaptive-ellipse | 16 520 | 17 192 | +4.1 % |
| trochoidal-ellipse | 16 588 | 17 172 | +3.5 % |
| complex-vcarve | 44 716 | 51 448 | +15.1 % |
| array-parts-expand | 41 208 | 41 606 | +1.0 % |
| grid-5k-shapes | 303 404 | 303 706 | +0.1 % |

The binary's text is 166 KB larger than main's, the same as before. The startup cost reads +0.72 MiB here (ten runs each,
spread 0.6–0.95 MiB), just above the 0.5–0.7 MB the maintainer accepted. It puts tx35-atc and pocket-ellipse at +5.1–5.4 %
with identical output; every other fixture that does not carry an exception is within 5 %. The full set's peak RSS is
about +0.8 % (medians of five rounds).

## Golden changes against main

Against `main` 9219c5bf (before the sync of #241/#252/#262/#263/#264), 188 files, all intended, by package:

| Files | Package | Why |
|---|---|---|
| `tests/data/usage/actions.txt` (+9 lines) | CV2d (#242, #255, #256, #258) | the Path tool, Edit points and the curve actions' usage ids |
| `tests/data/vcarve_circle.snapshot.{nc,json}` | #260, #261 | a legacy V-carve floor's perimeter at the kernel share, then its sliver detours |
| `tests/golden/oval-sign/`, `tests/golden/sample-oval/` (90 each) | #260, #261 | the same, on both V-carve operations of the Oval sign |
| `tests/golden/opt-vcarve-flat/` (5) | #261 | the sliver passes of a flat-floored V-carve |

No other golden file differs, and this package changes none.

Against current `main` ff9c6c0: 188 files differ, the same packages; `tests/data/op_card_rows.json` now equals `main`.
The last CV4b package (Clean up joins curves, the switch) changes no golden file: every golden and snapshot is made from
projects or from `svg::import` / `dxf::import`, which still read polylines.

## Carried items

Done in this package (commit "carried review items"):

- From the #259 review: tests for an inward offset past a circle's radius and for Dogbone's notice; "Segments to curves"
  counts the arcs it converts; the parts instance-box test allows its micrometre rounding; the `CURVE_EDIT_TOL_MM`
  comment and the CV4a record give 0.0057 and 0.0107; the drawing reference names the mixed-operation case.
- From the #245 review (CV2c's four optional items): the angle slack capped (`MAX_TURN_SLACK`), the limit of
  `ToMm::rounding` stated, `arc_cubic_rel_err`'s doc corrected, and the [CV2c record](cv2c.md#what-it-keeps)'s wording.
- From the #261 review: the `sliver.rs` comments; the long lines of the CV4b record.
- The CV2d record no longer says that imported circles become curves when curves are kept.

Recorded, not done:

- **A pilot for exact design offsets** ([CV4a](cv4a.md#left-for-cv4b)): not built; Offset keeps circles exact and makes
  other curves polylines, as recorded. A later package if users ask.
- **The SVG reader's bound** ([CV2c](cv2c.md#what-it-keeps)): done in the last package, above.
- **The sample project and the coupon description**: the coupon is described under [Owed](#owed); no sample project
  was added (a new sample is a golden of its own and a release item).

Recorded from the #266 reviews (the offset of curve shapes with Sharp or Bevel corners, `shapes/offset.rs`), not fixed:

- A cubic with a cusp inside one sample step can still give a twisted strip quad in `strips()`, only inside a bevel cap.
- The outward side of each segment is read at its middle, which can be wrong for part of a segment of a self-crossing
  curve; no case was found where that part reaches a cap.
- The cost of large Bevel or Sharp offsets on large curves is untimed.

## Owed

- **The import default**: done (way (a), then the switch; [above](#done-clean-up-joins-curves-then-the-switch)), with its
  feature pages and the Preferences texts in English and Italian. A sample project of imported curves is not added.
- **A coupon**, to cut when a machine is free: the end-to-end DXF (`tests/curve_end_to_end.rs`: the slot of two lines
  and two arcs, 70 × 30 mm, and the circles of radius 12 and 9 as a V-carve ring) in 6 mm MDF: the slot's outside
  profile 3 mm deep with a 6 mm end mill, arcs off and on, measured with calipers across both directions, and the ring
  with a 90° V-bit; and the same slot imported without curves kept beside it. What it would show is whether the 0.03 mm the native
  profile gains over the polyline's is visible over the machine's own error; the program text says nothing about that.
- **Hardware evidence**: no coupon has been cut. Every figure here is a reading of the program text, not a machine test.
- **The comparison against `main`** after the sync is done ([against current main](#against-current-main-after-the-sync-268)).
  The startup RSS (+0.72 MiB) and complex-vcarve's cold and edit figures read slightly above the accepted exceptions
  there; the maintainer accepted them as the final figures on 21 December.
