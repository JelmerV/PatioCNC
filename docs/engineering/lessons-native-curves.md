# Lessons from the native curves sprint

What CV0 to CV4b taught about curve geometry, accuracy and measuring it. The decisions are in the [plan](../plans/native-curves.md#recorded-decisions). Distilled on 22 December 2026 from the sprint logs, which were then removed from the tree; the full logs are in the
[archive](../README.md#history). "Open" means open when its log closed: check the code and the [roadmap](../../ROADMAP.md) before
relying on it. Decisions live in the plans, not here.

## Accuracy budget: where the error really was (CV0, CV1b, CV3a-c)

- The job accuracy (default 0.02 mm) splits into four equal shares of 0.005 mm: source (`ce`), motion (lowering), kernel (offset joins, thinning, µm rounding) and post (text rounding). `toolpath::accuracy::Budget` owns the split; the motion share equals `DERIVE_TOL_MM`, so at the default accuracy derived points are borrowed, not lowered again.
- Before the sprint every compensated path was thinned at 0.02 mm after 0.01 mm round joins (`toolpath/geom.rs`), which alone spent the whole budget. Native input by itself did not help: a cubic stored within 0.0009 mm still gouged 0.0196 mm. The fix is `geom::Kernel` (CV3c): native operations get about 0.00215 mm each for joins and thinning; legacy operations keep the old values, so legacy goldens do not move.
- Only the wall rings need the fine kernel (Profile wall, first Pocket ring, trochoidal wall and loops rings, finish pass, a rest tool's first ring). Thinning every pocket ring finely cost 73 042 lines against 44 942 with no accuracy gain. Review found the trochoidal loops ring and the rest ring were missed at first (gouge 0.021 and 0.023 mm): when adding a wall offset, check it takes `OpCtx::kern`.
- One native shape in an operation switches the whole operation, its legacy shapes included, to the native kernel.
- At the finest job accuracy (0.005 mm) the `LEAN_TOL` floor makes the kernel stage spend 0.0017 mm against a 0.00125 mm share; measured cuts stay within 0.0020 mm, inside the job accuracy. Known and accepted.
- Post rounding: 0.0007 mm in mm (3 decimals), 0.0018 mm in inch (4 decimals). So a native job at 0.005 mm accuracy is refused on an inch post, and a custom post with few decimals is refused (`accuracy::post_refusal`, `general.job-accuracy`). A points-only job at the default accuracy is never asked.
- Legacy importers have no proven bound: `dxf::TOL` is 0.02 drawing units (0.5 mm in an inch file, scaled by INSERT), SVG and text step by control polygon length, `drawn_circle` replaces a near-round SVG outline by a circle (up to 0.05 mm at r 100), fillets fail their 0.02 mm chord above r ≈ 266 mm. Do not quote an accuracy for legacy imports.
- An old importer can sample finer than the native path: the SVG cubic on the line reads 0.0009 mm as points and 0.0037 mm natively (within the share). Native is bounded, not always closer.
- Native jobs cost more: about twice the time and lines for an Outside of 100 native shapes (13 ms to 26 ms, 15 111 to 34 511 lines). The latency thresholds cover legacy jobs only.
- Nothing here was validated on a machine by these packages; all figures are from reading the final G-code text.

## Curve math and lowering (`src/curve/`)

- Measure a cubic against the chord segment, not the infinite line. A collinear cubic that overshoots its chord would otherwise lower to one chord and miss 11.4 mm each side (test in `curve::lower`).
- Every refinement loop needs a total work bound and a finiteness guard. Reviews found `Contour::length` unbounded (now 2^20 pieces) and `bounds` looping forever on a zero or non-finite bulge.
- `to_kernel` must not use net area to detect a collapsed ring: a figure eight has zero net area and is valid. The test is too few points or all points on one line.
- The floating-point term (64 ε times the largest magnitude touched, including arc centres and control points) is an allowance, not a proof. Use cancellation-free forms for arc step and sagitta; the naive forms exceeded the bound by 1.6e-11 mm.
- Exhaustion and cancellation are errors, never a coarser result. `Writer::push` polls cancellation every 256 points, so a cancellation test needs a shape big enough to reach a poll (the first one did not).
- Arc points depend on libm and may differ by an ulp between platforms: deterministic per platform only.
- A test oracle that refines only the nearest sample overstates the error 40 times at a self-crossing; refine the 8 nearest. Keep the oracle independent of the implementation's flattening.
- Still open: `length` converges as O(h²) and refuses long contours at fine tolerances (Gauss-Legendre with an error estimate is the suggested fix); the non-uniform transform test oracle is looser than the bound it checks.

## Storage and the stale-geometry guard (`src/model/native.rs`, CV2a)

- Many edits write `pts` without knowing about curves. `LoopData::native()` answers only while the fingerprint of the derived points, the closure and the absence of hints all match; otherwise the shape is a polyline and saves as one. Change `cv` only through `set_native` and `drop_native`.
- Points are always derived from the contour, never mapped. Mapping would add up to 0.0007 mm per rigid transform on points that already use 0.0053 to 0.0057 mm.
- `parts::make_part` once moved points without the contour, so a Part lost its curves and cut differently after save and load at a non-default accuracy. Any new code that moves shapes must go through the `shapes::` transform primitives.
- serde_json's `float_roundtrip` is on, for bit-exact contours. It changes how every number in every file is read; two gallery projects of the time (`cutting-board`, `relief-from-shapes`) save differently from before for that reason, on purpose.
- The file version is chosen per file (3 with any `cv`, else 2) in every writer, recovery snapshots included. `LoopData` does not deny unknown fields, so a curve file stamped 2 would open in an old build and silently lose its curves.
- A few hundred bytes of `cv` can ask for millions of points: `MAX_SHAPE_POINTS` (250 000) and `MAX_LOAD_POINTS` (5 000 000) bound it on load, import and edit. Count cached and freshly lowered points the same way or the refusal depends on cache state.
- Display expansion of arrays lowers every copy each frame: 25.7 ms against 2.6 ms legacy for 990 copies until the per-thread derived-points cache (16 MB) and the cheaper fingerprint brought it to 4.2 ms. An array larger than the cache is lowered again every frame.
- A mirrored native shape without a chosen start begins at its first node's image; a mirrored polyline begins at its last point's image. Both are valid; expect the difference in golden diffs.
- Still open: expanded array copies are not counted against any point budget; manual tabs are placed on the 0.005 mm points.

## Import (CV2b DXF, CV2c SVG)

- `clamp(lo, hi)` panics when `lo > hi`: a DXF SPLINE with more than 750 control points crashed the legacy flattening. Fixed with a regression test in `dxf::tests`.
- DXF stays a polyline, with a named warning, for rational splines with unequal weights, degree above 3, fit-points-only splines and bad knots. Weights are never assumed to be 1.
- Validate contours in millimetres after units and block scale, except that `arc_to_cubics` under an uneven scale checks in drawing units (safe: the shape stays a polyline).
- usvg hands over f32 pixels and has already turned every arc into cubics (kurbo, tolerance 0.1 in user units). `svg::native` snaps standard arc cubics back to arcs; about a third of exact quarter turns measured slightly over π/2 in f32 and were missed until the angle test got a rounding allowance.
- The SVG source scan must read attributes the way usvg does (`svg:d`, `xlink:rx`, `xml:id`), or an arc spelled with a namespace gets a bound of rounding only.
- Imports refuse as soon as the running total passes `MAX_LOAD_POINTS`, so which curves are kept never depends on file order.

## Exact arcs and holes (CV3a-c, `toolpath::native_arcs`)

- Arcs are never fitted to points: a run of chords is matched only against circles the drawing holds, with tolerances `ON_ARC` 0.002 mm and the motion share (plus the kernel share on a wall). A cubic that looks round is not a circle; Bore skips it and Drill warns.
- `Contour::circle` accepts arcs whose centres and radii agree within `CIRCLE_TOL_MM` (0.001 mm). With six-decimal bulges that holds up to about 470 mm radius for quarter arcs and 270 mm for eighths; larger circles are not recognised.
- A feed move that goes nowhere right before an arc breaks export: the independent cross-check cannot pair it. It appeared three ways (after a plunge, after a lead-in, at a ramp start) and cost two review cycles. `still_feed` now drops all of them; `tests/native_walls.rs` holds it.
- A full lap ended with one straight chord (a run stops short of a whole turn), leaving up to 0.006 mm on native circles with arcs on. A single cut that continues the arc just made now joins it (`a_full_lap_ends_on_its_arc_and_a_lone_chord_stays_straight`).
- No built-in post writes helical arcs (`caps.arcs = "xy"`), so ramps on native arcs are chords at the motion share on the exact circle (see recorded decisions for the accepted bound).
- The first matcher compared every move with every circle: 1.59 s against 4.4 ms with the grid on 6 401 circles. Check scaling on dense drawings before merging a per-move search.
- Bore drops duplicate holes by comparing points, so a legacy and a native circle at the same place are two holes (accepted in review).

## V-carve and inlay (CV3d, `vcarve/native.rs`, `tests/curve_vcarve.rs`)

- Reading a native region at the motion share made V-carve worse than legacy (ring 0.016 mm against 0.009): chords stand inside both walls and shrink the cone. V-carve and Inlay read native shapes at `READ_MM` (0.0007 mm, the grid's own rounding), with `Contour::lower_sparse`. Building the medial axis is about 70 % of a text V-carve's time and grows with the points, so count points before anything else. Reading at 0.001 mm is faster still but misses the approved ring limits (inch 0.0107 against 0.0095 mm); so does computing each letter once and copying it (0.0101 mm), because a copy rounds twice.
- The margin must cover text rounding, not only the reading's bound: with the bound alone a 150° bit in inch gouged up to 0.005 mm. A Z step moves a cone's edge tan(half angle) times as far (3.7 times at 150°). See recorded decisions for the rule.
- Silent fallback, still open: any legacy shape in the operation, or a curve past `MAX_SHAPE_POINTS` at `READ_MM`, uses the shapes' points and the fixed 0.006 mm margin without a note.
- Still open: the inlay plug is not measured by the oracle (only the pocket), so the plug gap is unproven; Flute follows points at the motion share with no arcs restored.
- The flat-depth, wide-bit and tipped-bit items found here were handed to CV4b and are recorded as resolved there.

## Measuring and review process

- Wall-clock numbers on the shared host are not comparable across sessions (complex-vcarve IQR 17 %). Compare parent and candidate in one session, alternated, `--runs 5` or more; recheck sub-millisecond outliers with interleaved rounds of 15. No wall-clock assertions in CI.
- Set accuracy thresholds from the unchanged parent before changing the code, and assert them in the harness (`tests/curve_baseline.rs`), so a test fails when the fix is removed.
- Twice a record claimed a bound the table beside it contradicted (native circle rows at 0.0060 against a claimed 0.005). Reviewers should recompute claims from the table, and authors should assert the claimed bound in a test.
- Most blocking findings came from cases outside the happy path: leads, ramp off, start point on an arc, mirrored Parts, helical posts, wide and tipped bits, inch output. Put these in the first test matrix for any motion change.
- An oracle with its own G-code reader, checked against a second independent reader in review, caught errors that implementation-side tests could not.

## Curve authoring and editing (CV2d)

- Smooth or corner is read from the geometry (handles opposite within about half a degree), not stored. "Make corner" is session state only (`CanvasState::node_corners`); undo, redo and Delete empty the set, because node numbers shift and another node could inherit a release.
- An egui window that writes a value back every frame through an inexact round trip (work zero) creates a phantom undo step per frame. Write only the axis that was typed (`editpoints::tests::the_curve_window_changes_nothing_by_being_shown`).
- A drag keeps the contour it began with and builds every frame from it; a frame that makes no valid curve is skipped.
- `shapes::bbox` and `parts::part_bbox` must read a native shape by its exact curve bounds. The 0.005 mm lowering put a circle's top 0.005 mm low (inspector showed 39.995) and a placed circle turned 30° measured 0.002 mm short per side. CAM reads the box too: Drill's centre on a non-circle and an array's pitch and mirror centre.
- Use `shapes::is_circle` (legacy `cr` mark or a native circle contour) wherever code asks "is this a circle"; a native circle has no `cr` hint.
- Snap to a curve through `curve::snap`, never its derived points: the flattening offered 316 false midpoints on one slot and no arc centres. Crossings with other shapes are still found on the flattened points.
- Per-frame snap queries must filter by reach before removing duplicates, and deduplicate with a grid. Two quadratic versions cost 99 ms a frame for 8000 arcs and 0.6 s zoomed out (`many_arcs_on_their_own_circles_stay_cheap...`, `many_centres_in_reach_are_kept_once_in_linear_time`). Their 0.25 s and 0.5 s timing guards could flake on a loaded runner.
- Arc to cubics uses the source share of the job accuracy at conversion time (0.005 mm default, 0.00125 mm at the finest) and does not add to `ce`: it is a deliberate choice, announced by tip and message. A stated tolerance is rounded up so it is always a true bound.
- A cubic's midpoint snap is at half its arclength, not parameter 0.5.
- Translate refusal reasons themselves (`tr(why)`), not an English key inside a translated sentence.
- `commands::curves::add_contour` must use `document::new_shape_layer_in`, or a curve on the first layer saves a `lay` a polyline does not.
- Still open: snapping to a curve's own nodes while dragging them; a refit when deleting a node between two cubics (outer handles are kept); typed handle length and angle; a tangent-arc gesture (an arc after a smooth node can kink); Make smooth skips ineligible nodes silently; O (not A) arms a Path arc for one segment; Esc drops the whole path.

## Kernel evaluation (CV4a): keep `i_overlay`

- Measured `clip` (`i_overlay`, integer µm) against `cavalier_contours` 0.9.0 with an independent reference (`src/toolpath/geom/tests/reference.rs`). Reproduce: `cargo test --lib kernel_eval`; for the candidate, take its harness back with `git checkout 01a5ea8 -- scripts/kernel-eval` (removed from the tree: nothing built it).
- The existing kernel's own error is at most 0.003275 mm (share 0.005); with source lowering at most 0.007559 mm (two shares, 0.01). The legacy 0.01 / 0.02 mm join and thinning tolerances miss the share on every curved case (about 0.02 mm).
- The candidate is exact on lines and arcs and faster inward, but: a union of two rectangles sharing an edge returns two rings (Combine and Pocket islands would hit it); `f64` trigonometry gives last-bit platform differences that golden files cannot tolerate; CAM would lower its arcs again anyway; four new dependencies.
- Possible later pilot: exact design offsets of line-and-arc shapes. No lowering cache yet: the kernel (5 to 16 ms per 200 shapes) dwarfs the resolve (0.06 to 0.9 ms).

## Design tools on a curve shape

- Keeps the curve, exact: Move, Rotate, Mirror, Duplicate, Align, uniform Resize, Array, Make part, Nest, Fit joints, Extend (along the exact tangent), Offset of a circle (any side, copies, corner style), Clean up Join of curves with curves. One-way Resize keeps it with arcs turned into cubics (≤ 0.001 mm, added to `ce`). Simplify leaves curves alone.
- Makes a named polyline (Undo restores): Offset of other curves, Combine, Fillet, Chamfer, Dogbone, Trim, point edits on the outline, Join of a curve with a polyline. Linked offset and fillet leave the source untouched; their result is a polyline.
- Refuses: Fillet or Chamfer on a circle (no corners), Finger joint (needs a rectangle). Tests: `tests/curve_tools.rs`, `tests/curve_cleanup.rs`.
- Tools that remove sources and add polylines (Combine, a splitting Offset, copies) were invisible to the lost-curve notice; a plan must declare them (`ToolPlan::consumed`, `to_polyline`).
- Curve edits use `shapes::CURVE_EDIT_TOL_MM` (0.00215 mm), fixed at the default accuracy's share. Derived points are within 0.0057 mm of the curve; a polyline made by an edit is within about 0.0107 mm, but operations then cut it with polyline tolerances, outside the job accuracy budget.
- Sharp or Bevel offsets of a curve (`src/shapes/offset.rs`): join only at the curve's real corners using exact tangents. Mitring every derived chord missed by 0.0136 mm. Four failed attempts: the kernel's bevel inside the cap left slivers; removing the shape near corners lost a narrow slot's far side; strips alone dropped a neighbouring corner's triangle; a strip on an arc tighter than the distance twists and cancels others under the non-zero rule (`offset_curves::` tests).
- Open: a cubic cusp inside one sample step can still twist a strip inside a bevel cap; the outward side is read at a segment's middle (can be wrong on self-crossing curves); large Sharp or Bevel offsets are untimed; Redo of Combine does not repeat the notice; Extend's fallback moves the last derived vertex; a linked offset of a circle is a polyline, not a circle.

## V-carve accuracy (CV4b)

- All three rows over 0.02 mm came from thinning at 0.02 mm, not from the rounding margin (bound + √2·q + q·tan(half angle)), which must stay or the bit gouges. Flat depth: the floor perimeter ring. Tipped bits: every offset ring sets the wall, and `Boundary::constant_path` loses the sagitta all round. 150° in inch: path simplification (0.012 mm) spent along slow flanks; native regions now cap it at the motion share (`SimplifyConfig::for_operation`).
- Wall paths go through `geom::Kernel` at the kernel share; legacy shapes use the default accuracy's share whatever the project says. Every row of `tests/curve_vcarve.rs` is held to 0.02 mm. The floor's own area (`clearing::floor_area`) is offset at the same share.
- `covered_by_floor` (`vcarve/medial.rs`) drops medial edges inside the floor outline and assumes floor passes cut everything there. False in slivers with no interior pass (0.25 mm left on the Oval sign's "t", older than the sprint; a finer perimeter made it worse). A strict proof cost 35 863 to 80 022 lines and +54 % cold; even keeping only uncovered stretches gave 140 min, so the planner's handling of a kept edge is the cost.
- Fix: `vcarve/sliver.rs` adds passes along slivers (`tests/vcarve_floor_cusp.rs` reads 0.1392 mm, bound 0.1464). Limits: parts narrower than 0.02 mm get no pass (worst 0.157 mm at 30°); a pass the walls leave no room for is skipped silently and can keep up to 0.24 mm, no test reaches that; leftovers after 4 rounds are dropped without a note; a centre line is used only if it lies inside its part.
- Refined after the sprint (#284): a pass holds the floor per run of points of equal height, not by its highest point, so one place a wall pinches up adds no passes beside floor that is held already. The 0.01 mm slack is at most half the reach, or a narrow bit (10°) gets no passes at all. A detour tries the next place when a link of the nearest would touch a wall. The raster candidate gets passes for what it leaves itself. The floor bound stays the cusp + 0.01 mm / tan(half angle).
- Revisit: floor rings are still thinned at 0.02 mm (causes detours); sliver passes are cut at every depth level though only the last holds the floor; a cheaper sound construction would end the latency exception and tighten the phase 6 bounds in `tests/vcarve_optimization.rs`.
- Post arc fitting can fit a constant-Z roughing level as an arc while levels whose Z varies by 1 µm stay linear. An oracle that replays arcs as shrunk chords misread this as 0.017 mm extra engagement; read along the arc it is 0.0008 mm.
- Tipped V-bit programs are 2.5 to 4 times longer; no benchmark fixture has a tipped bit or a native V-carve.

## Import default and Clean up

- Reviewing the default by importing all 27 repository SVG and DXF files both ways found the blocker: Clean up did not join curves, so drawings exported as separate pieces (`box-3mm.svg`: 219 open pieces) could not be closed. Check shipped workflows end to end before flipping a default.
- Join (`cleanup::join`): curves with curves stay one exact curve (reversed pieces flip bulge sign and swap handles; gaps bridged by a line). Areas differ slightly from the polyline import because a gap is bridged rather than closed by moving a point.
- `imports::Options::default()` keeps curves (Preferences `import_curves`, absent means on), but `svg::import` and `dxf::import` still read polylines, so goldens and the sample builder are unaffected.
- SVG cubics that stay cubics get their real distance from an ellipse instead of the reader's 0.2 mm. Still over the source share: an ellipse or arc under an uneven transform at a large radius, and an arc snapped from a cubic in a file with its own cubics and no element id (0.000545 × radius, over 0.005 mm from about 9.2 mm radius).
- Keeping curves took compensated rows from up to 0.035 mm to at most 0.0062 mm. One row gets worse and stays in share: SVG cubic on line (0.0009 to 0.0037 mm), since native is cut at 0.005 mm chords.
- The legacy drawn circle stays at its baseline (about 0.011 to 0.012 mm, arcs off); only native circles meet ≤ 0.0084. A native profile's gouge (about 0.006 mm) is the ramp's chords, arcs on or off.

## Measurements and evidence

- All 48 legacy baseline rows keep the same G-code hash. The sprint changed legacy output only for V-carves with a floor or a tipped bit (188 golden files, mostly `oval-sign` and `sample-oval`).
- Latency exceptions (figures in the plan's recorded decisions): V-carves with flat floors (complex-vcarve), tipped V-bits, and a fixed startup peak RSS of about 0.6 to 0.7 MiB from about 166 KB more code, which alone puts tiny fixtures over +5 % RSS with identical output.
- A fixed RSS cost passes every per-package check against its parent and only crosses the threshold in the sum against `main`. Measure against `main` before the end.
- Two source trees sharing one target directory: Cargo's mtime check linked the wrong library into the baseline. `touch` each tree before building and confirm each binary by its output.
- Benchmark in interleaved rounds and read medians; a single disturbed round showed +9.7 % on a fixture that was +1.1 % by medians. Sub-2 ms fixtures: compare in ms.
- No hardware evidence exists: every figure is read from program text. Owed: a coupon (the 70 × 30 mm slot from `tests/curve_end_to_end.rs`, 6 mm MDF, arcs off and on, plus the 90° V-carve ring, beside the polyline import) to see whether the 0.03 mm gain shows over machine error.

## Process lessons (CV2d, CV4)

- Records drifted from code and cost review cycles: a cap written as 0.004 where code had 0.005, a bound 0.0105 for 0.0107, "CAM reads lowered points" after that changed, test lists claiming harness-only cases. Take figures from the code or the run when writing them down.
- When a maintainer accepts an exception on preliminary figures, show the final measurement and get it confirmed.
- A claim like "the extra stock is within the cusp" needs a measurement (a height field of the cone over every move); the review disproved it.
- Do not let an optional refinement fail the operation: a sliver pass that cannot be placed is skipped, not an error.
- Doc pages and test files near the 40 KB ceiling forced splits mid-review (`docs/testing.md` to `docs/screenshots.md`, action tests to `app/actions/tests.rs`); split before adding.
