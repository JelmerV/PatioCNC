# Native curves, CV0: baseline and contract audit

The maintainer authorized the [native curves sprint](../../plans/native-curves.md#recorded-decisions) on 18 December 2026
and approved CVD1–CVD5 as recommended. Base: `main` at `4672184`. This page is CV0's record: what reads and writes
shape geometry today, which tolerances exist, and what is still owed before CV1b and CV3 can measure an improvement.

## Before the work

- **Open PRs at claim** (files checked with the PR files API on 18 December 2026): #219 (U1a) and #224 (U2a, stacked on
  it) edit `gui/src/csd.rs`, `gui/src/main.rs`, `gui/src/app/actions.rs`, the panels and inspector, the locales,
  `src/workflow.rs` (#224) and, under `gui/src/canvas/`, `interact.rs`, `mod.rs`, `handles.rs` and `palette.rs`; CV2d waits
  for them. #220–#223 (Ext 9a/9b) move `verify`, `crosscheck`, `replay` and the read-side
  summary into a new `patio-verify` crate; #225 (Ext 9c) documents it. **Overlaps with this sprint:** #220 edits
  `src/toolpath/input.rs` (CV3a), `src/model.rs` (CV2a; it adds `ProjectData::dwell_unit`) and `src/arcs.rs` (it moves
  `ON_CIRCLE` to `crosscheck`); #221 edits `src/model.rs` (moves `Units` into `patio_verify`). The diffs stay away from
  `LoopData` and `Contour`, but CV2a and CV3a serialize behind #220/#221 or rebase onto them; CV3b–CV3d already wait for Ext 9b.
  No open PR touches `src/persistence/`, `src/dxf.rs`, `src/svg.rs`, `src/shapes/` or `src/curve/`.
- **GitHub access:** read-only at first (`push: false`); after the maintainer restored it, `sprint/native-curves`, the
  consolidated draft (#226) and the task PRs were opened.

## Finding: curves never reach the stored shape

`LoopData.pts` (`src/model.rs`, a flat X,Y list in 1/1000 mm, `i64`) is the only geometry a shape stores. Every importer,
drawing tool and generator turns curves into points; the only curve intent kept is the `rc` (rectangle), `cr` (circle)
and `el` (ellipse) hints, and Bore fits a circle to the points again. `toolpath::input::Contour` is the only view of a
shape that CAM reads, and its serialized form (`c`, `pts`, `cr` as a flag, `pt`, `start`) is the plan-cache key. Native
segments added there reach every strategy at once (CV3a), with two exceptions CV3a must update as well: manual tabs are
resolved outside `Contour` (`input.rs` calls `shapes::tab_resolve`, a nearest point on `pts`, into `OpInput.manual_tabs`),
and Bore fits its circle to `pts` itself.

### Writers of `pts`

| Area | Where | Notes |
|---|---|---|
| Shared constructor | `shapes::loop_from`, `shapes::S`, `to_i` | mm to µm; every hint starts empty |
| DXF import | `dxf::arc_pts`, `bulged`, `spline_pts`, `entities`, `join`, `import` | CIRCLE under a uniform transform stays a circle; every other curve is flattened |
| SVG import | `svg::add_path` | usvg quadratics and cubics to points; a closed outline that `drawn_circle` accepts becomes a circle; text through usvg's `flattened()` |
| Bitmap tracing | `bitmap::trace`, `to_loop`, `bitmap/fit.rs` | Fits cubics (Schneider), then flattens them: a natural future source of cubics |
| Text | `text::text_loops`, `with_shadow`, `apply_affine`, `along_shape`; `linetext::line_text_loops` | Font curves flattened by `Builder::steps` |
| Basic shapes | `shapes/construct.rs`: `rounded_rect`, `new_rect` (`rc`), `new_ellipse` (`el`, `cr`), `new_polygon`, `new_point`, `bolt_circle`, `point_grid`, `new_circle`, `new_poly` | |
| Shape and point edits | `shapes/edit.rs`: translate, rotate (clears `rc`/`el`), mirror, `scale_about` (drops `cr` on non-uniform scale), corner radius, `fit_to_bbox`, `make_polygon` (clears every hint; every point edit calls it), move/insert/delete points, simplify | |
| Corners, offset, booleans | `round_corners_at` (fillet arcs flattened), `offset_loop`, `combine`, `tools/corners.rs`, `tools/offset.rs`, `tools/combine.rs`, `shapes/linked_offset.rs` | Through `clip` |
| Selection transforms | `rotate_selection`, `mirror_selection`, `mirror_copy_selection`; callers in `commands/modify.rs` | |
| Clean up, trim, extend | `cleanup::simplify`, `clean`; `trim::trimmed_shapes`, `extended_shape` (both clear every hint) | No separate smooth tool exists |
| Parts and arrays | `parts::shape_world`, `shape_local` (mirror reverses the point order, clears `rc`/`el`), `make_part`; `arrays::place_at`; `expand::instance_shapes`, `for_cutting`, `for_display` | Expanded copies that are cut and drawn |
| Linked features, tiles, inlays | `shapes/linked.rs` (`materialize`, `put`, `refresh`; its change hash reads `pts` and hint flags), `shapes/tile_fill.rs`, `shapes/ops.rs` (`add_inlay`, `put_plug_on_piece`) | |
| Generators and joints | `generators/` (boxes, fingers, text), `fit_joints.rs` and `fit_joints/` (copy or filter the hints; `adjust::write` keeps `rc` only for a rectangle), `joints.rs`, `joints/frame.rs` | |
| Document commands | `commands/generate.rs` (`place_import`, `place_text`), `commands/drawing.rs` (`replace_shape`), `pieces.rs` | |
| GUI | `gui/src/canvas/tools/line.rs`, `shape.rs`, `node.rs`; `gui/src/dynin.rs`; `gui/src/editpoints.rs` | Through the core constructors and edits |

Readers that are not writers: `changes.rs` (move detection, equality), the history journal (snapshots hold whole shapes),
persistence (serde on `pts`; `persistence/compat.rs` touches only `tab_pts`), GUI rendering and snapping
(`osnap.rs` uses the hints for centre and quadrant snaps), `drawing_export.rs` (polylines only).

### Readers for CAM and checks

| Where | Notes |
|---|---|
| `toolpath/input.rs` `Contour` | The only CAM view: `pts`, `path`, `closed`, `is_point`, `is_circle`, `bbox`, `start_point`; plan-cache key |
| `toolpath/strategy/mod.rs` | Closed (deduplicated) and open path lists for Profile, Pocket, V-carve, Inlay and Relief |
| `strategy/draw.rs`, `flute.rs` | On-line paths |
| `strategy/drill.rs` | Box centre; a shape that is neither circle nor point gets a note |
| `strategy/bore.rs` | Requires `is_circle`, then `fit_circle(pts, ROUND_TOL)` |
| `toolpath/plan.rs`, `toolpath/sanity.rs` | Start points; finite and in-range check |
| `shapes/ops.rs` | Tab anchors and positions along `pts` |
| `checks.rs`, `nest.rs`, `tools/nest.rs`, `generators/relief.rs`, `reliefshapes.rs`, `joints.rs`, `setupsheet.rs`, `tools.rs` | Checks, nesting, relief, joints, the setup sheet, hashes |

## Tolerances and limits today

| Where | Value | What it bounds |
|---|---|---|
| `dxf::TOL` | 0.02 **drawing units** | Applied before the unit transform: 0.508 mm in an inch file, and INSERT scales multiply it. Arc chords: step clamped 0.02–0.5 rad (at most 4000 points), so above r ≈ 400 units the sagitta is r · 5e-5 (0.05 mm at r = 1000 mm). Ellipses and splines use point counts derived from it (24–4000, n·4–3000), not a proven bound |
| `dxf::JOIN` | 0.01 mm | Gap closed when chaining ends |
| `svg` `steps` | 0.25 mm of control polygon per step, 2–400 steps | Quadratics and cubics; not a deviation bound |
| `text` `steps` | 0.12 mm of control polygon per step, 3–40 steps | Font curves; `along_shape` resamples every 0.3 mm |
| `bitmap::TOLERANCE_PX`, `flat_px` | 0.4 px fit (0.05–50); flattening 0.01 mm | Cubic fit, then flattening at depth at most 12 |
| `shapes/construct.rs` | 0.2 mm arc length per step: ellipses and circles 32–2000 points; rounded-rectangle corners 4–64 per corner | Circle sagitta at most about 0.0049 mm (near r = 1 mm); corners about 0.0098 mm below r ≈ 0.5 mm (4 steps) and coarser above r ≈ 8 mm (about 0.023 mm at r = 300 mm); ellipses sampled evenly in angle, error not stated |
| `shapes::drawn_circle` | max(5e-4 · r, 0.005 mm), at least 16 points, a full turn | An SVG outline it accepts is **replaced** by a new circle (`svg::add_path`), moving the geometry by up to that tolerance (0.05 mm at r = 100 mm); also gives the circle hint (Bore, Drill) |
| `shapes/edit.rs` `round_corners_at` | 0.02 mm chord, 2–64 steps | Fillets; 64 steps over the corner's turn, so the bound fails above r ≈ 266 mm for a 90° corner and at smaller radii for sharper ones |
| `shapes::OFFSET_ARC_TOLERANCE`, `shapes::offset_loop` | 0.01 mm round joins, then **0.02 mm** thinning | The Offset tool (`tools/offset.rs`): up to 0.03 mm. Linked offsets (`shapes/linked_offset.rs`) use the same joins but do not thin |
| `toolpath/geom.rs` `off_raw`, `clean_paths`, `LEAN_TOL` | 0.01 mm round joins; **0.02 mm** Douglas-Peucker thinning after every compensating offset (`off`); 0.0005 mm lean thinning between pocket rings | Profile compensation, pocket rings and finishing, inlay and V-carve; `checks.rs` and `rest.rs` offset at 0.01 mm too |
| `oppath::ARC_CHORD_TOL` | 0.01 mm | Bore's arc chords for moves and time |
| `strategy/bore.rs` `ROUND_TOL` | 0.02 mm | Circle recognition |
| `arcs::ON_CIRCLE` and friends | 0.005 mm; sagitta 0.12, radius gap 0.004, radius 0.05–1000 | Post arc fitting over straight runs |
| Post `max_arc_sweep` | 180° default, (0, 180] | Arc splitting |
| Post decimals | 3 (mm) / 4 (inch) built in; a custom post may set 0–9 | Final text rounding: 0.0005 mm and 0.00127 mm half-steps; 2 decimals would cost 0.007 mm in XY |
| `replay.rs` | 0.01 mm chord, 0.02–0.5 rad | Literals, not constants |
| V-carve | medial `CHORD_TOLERANCE` 0.015; arc guard ≤ 20,000 samples per arc, ≤ 4096 chords; floor cusps 0.12 (full) and 0.065 (residual); `POST_ROUND_ALLOWANCE_MM` 0.003 | The post allowance is an existing XY budget term to align with |

What this means for CVD3. Post rounding at 3 decimals spends 0.0005 mm per coordinate (0.0007 mm in XY) and inch output at 4
decimals 0.0013 mm (0.0018 mm in XY), inside a 0.005 mm post share; a custom post with fewer decimals must be refused or
reported (CV3b). The real obstacle is elsewhere: **every compensated toolpath today (all but Bore, which interpolates a
fitted circle) is thinned to 0.02 mm after its offset, plus up to 0.01 mm of round-join chords**, which alone spends the whole proposed 0.02 mm job budget. Reaching 0.02 mm needs
the compensation stage tightened (CV3a/CV3c), not only native input. Tightening has a price: the `off_lean` comment in
`toolpath/geom.rs` records that point count drives offset time (80 ms raw against 0.2 ms thinned on a 1500-point ellipse),
so thinning near 0.004 mm instead of 0.02 mm has to be measured against the ≤ 5 % slowdown limit. Today's sources and
design edits are no better: SVG curves have no deviation bound and near-circles are snapped to circles, DXF chords are 0.02
drawing units (0.5 mm in inch files) and coarser above 400 units of radius, the Offset tool spends up to 0.03 mm, and
rounded corners and fillets grow coarse at large radii. CVD3 stands **pending the measurements still owed**; CV0 returns
to the maintainer if the kernel stage cannot be brought within its share without a safety or time cost.

### Proposed stage budget for 0.02 mm (CV1b confirms)

| Stage | Budget | Exact cases |
|---|---|---|
| Source, import and design conversions | 0.005 mm | Lines, cubics, quadratics (degree elevation), arcs under a similarity: 0, as native segments are stored as `f64` mm, not on the µm grid (CV1a) |
| Kernel and compensation, with µm rounding | 0.005 mm | Rounding alone: 0.0007 mm. Today this stage spends up to 0.02 mm (thinning) + 0.01 mm (joins): tightening it is owed by CV3a/CV3c |
| Motion approximation (cubic lowering, arc chords on a post without arcs) | 0.005 mm | Exact arcs on a capable post: 0 |
| Post rounding | 0.005 mm | 0.0007 mm (mm), 0.0018 mm (inch) |

## Project file version

`persistence::CURRENT_VERSION` is 2 and the saver always stamps it. A newer file is refused both after decoding and, through
`newer_version_of`, when it fails to decode. CVD2 needs the version chosen per file (3 when any shape holds native
segments, 2 otherwise), and in **every** writer: `project_for_save` stamps the version, but `lib::save_project` writes
`p.v` as it is, and the recovery snapshots (`gui/src/recovery.rs`) rely on that. `LoopData` does not deny unknown fields,
so a file holding curves but stamped 2 would open in an older app and silently lose them. CV2a owns this.

## Baseline measurements (CV0 part 2)

`tests/curve_baseline.rs` takes analytic shapes through today's paths and measures the final G-code text. Base:
`sprint/native-curves` at `6820be5`; nothing in it consumes `src/curve/` yet, so generation is `main`'s. Settings: GRBL
built-in post, the blank project's stock and work zero, a 6 mm flat end mill, 3 mm depth in one pass, no tabs, arcs off
and on, metric (`G21`) and inch (`G20`) output.

- **Method.** The test's own reader decodes `G0`–`G3` with `I`/`J` centres and scales `G20` to mm. It is written for
  GRBL, which repeats the motion word on every move. An arc keeps its start radius, as GRBL interpolates it, so a rounded
  inch `I`/`J` shows in the numbers. It keeps the moves at the final depth; lines are sampled 64 times and arcs every
  0.02 mm. The reference is exact: the circle's and slot's distance formulas, and a cubic's distance by sampling plus
  golden-section refinement (the curve's smallest radius of curvature is 10.1 mm), with the inside found by bisection.
  The implementation's flattening is never used. A first version against an 8192-point polygon gave the same numbers within
  0.0001 mm, and the review reproduced rows with its own Python reader.
- **Columns, in mm.** *Source*: the stored loop's largest distance from the analytic boundary. *Gouge*: the cutter edge
  past the boundary into the part; on line, the tool centre's largest distance from it. *Excess*: the cutter edge short of
  the boundary, as the larger of the path's own shortfall and the largest distance from a wall point to the nearest cutter
  edge (on line: to the path), so a stretch of wall the path never visits counts. For the SVG shape the wall is the middle
  of the curve (t 0.15–0.85): it leaves out the 26.6° corner where the curve meets the left edge, which a pocket's 6 mm
  cutter cannot reach (an outside profile reaches it; checked against the full boundary in review, same numbers).
- **Not measured.** Ramps (a profile ramps along its contour) and other moves above the final depth, lead-ins, tabs,
  several passes, stock allowance, islands and narrow channels, mirrored or rotated parts, arclength, area and topology,
  dialects other than GRBL, saved document size and G-code bytes. CV3 measures what its packages change.

| Fixture | Output | Arcs | Source | Gouge | Excess | Lines | G-code FNV-1a |
|---|---|---|---|---|---|---|---|
| drawn circle r25 outside | mm | off | 0.000637 | 0.011234 | 0.000857 | 274 | 73b37098ad9d2537 |
| drawn circle r25 outside | mm | on | 0.000637 | -0.000302 | 0.000302 | 148 | 3a7ecd721ef85def |
| drawn circle r25 outside | inch | off | 0.000637 | 0.011729 | 0.002412 | 274 | ab7d94f7fa5527f0 |
| drawn circle r25 outside | inch | on | 0.000637 | -0.001118 | 0.001401 | 148 | dc1a0efa1cca172c |
| drawn circle r25 inside | mm | off | 0.000637 | 0.001010 | 0.009161 | 274 | 544738aee2dd9f99 |
| drawn circle r25 inside | mm | on | 0.000637 | -0.000206 | 0.000209 | 148 | 9df55e74f98a7e13 |
| drawn circle r25 inside | inch | off | 0.000637 | 0.001664 | 0.009609 | 274 | acba964c9c434192 |
| drawn circle r25 inside | inch | on | 0.000637 | 0.000506 | -0.000221 | 148 | 2e382df737b6fae8 |
| drawn circle r25 pocket | mm | off | 0.000637 | 0.001010 | 0.009153 | 894 | a1eec32e58d67180 |
| drawn circle r25 pocket | mm | on | 0.000637 | -0.000206 | 0.000209 | 190 | f5e76989ae267c41 |
| drawn circle r25 pocket | inch | off | 0.000637 | 0.001664 | 0.009602 | 894 | a5659429ae6d2e2e |
| drawn circle r25 pocket | inch | on | 0.000637 | 0.000506 | -0.000221 | 190 | 37e0620a09bb8c29 |
| drawn circle r25 on line | mm | off | 0.000637 | 0.000643 | 0.000643 | 1590 | 37b913fbb2a082af |
| drawn circle r25 on line | mm | on | 0.000637 | 0.000312 | 0.000300 | 808 | 0d3479819eaed8af |
| drawn circle r25 on line | inch | off | 0.000637 | 0.002074 | 0.001833 | 1590 | 2b423be3dd59094b |
| drawn circle r25 on line | inch | on | 0.000637 | 0.001907 | 0.001906 | 807 | 16bcfd9880f4cfc9 |
| DXF slot outside | mm | off | 0.019602 | 0.035124 | -0.000000 | 146 | 1e1d0e3172241abf |
| DXF slot outside | mm | on | 0.019602 | 0.004236 | -0.000000 | 86 | b18991bb55c946a2 |
| DXF slot outside | inch | off | 0.019602 | 0.035266 | 0.001080 | 146 | dcadc84810a92b27 |
| DXF slot outside | inch | on | 0.019602 | 0.005322 | 0.001080 | 88 | 3d73d2e9b8b99a14 |
| DXF slot pocket | mm | off | 0.019602 | 0.000000 | 0.019956 | 380 | 6857335a59ed829a |
| DXF slot pocket | mm | on | 0.019602 | 0.000202 | 0.018877 | 125 | e209ae8436fd37ea |
| DXF slot pocket | inch | off | 0.019602 | -0.000940 | 0.020559 | 380 | 45bc6f7fcc9a26fb |
| DXF slot pocket | inch | on | 0.019602 | -0.000731 | 0.019256 | 125 | 5c888ea42611f9a2 |
| DXF slot on line | mm | off | 0.019602 | 0.019602 | 0.019583 | 146 | 55ad1a9613786aa2 |
| DXF slot on line | mm | on | 0.019602 | 0.019260 | 0.019256 | 88 | a15f6978aea36625 |
| DXF slot on line | inch | off | 0.019602 | 0.020043 | 0.020045 | 146 | 5aaf1083cd921c48 |
| DXF slot on line | inch | on | 0.019602 | 0.020033 | 0.020035 | 88 | f423df64309286d0 |
| DXF circle mm | mm | off | 0.000663 | 0.010844 | 0.000775 | 274 | 76fffe87258d16ca |
| DXF circle mm | mm | on | 0.000663 | -0.000298 | 0.000298 | 148 | de291249d29443b9 |
| DXF circle mm | inch | off | 0.000663 | 0.012066 | 0.001919 | 274 | 0d4bd2c25c5864ff |
| DXF circle mm | inch | on | 0.000663 | 0.000106 | 0.000177 | 148 | 02b2fdec0e9694e2 |
| DXF circle inch | mm | off | 0.000663 | 0.010844 | 0.000775 | 274 | d34114f0d64b3087 |
| DXF circle inch | mm | on | 0.000663 | -0.000298 | 0.000298 | 148 | 680879a7c775db24 |
| DXF circle inch | inch | off | 0.000663 | 0.011498 | 0.001789 | 274 | f800f01f6324ff2c |
| DXF circle inch | inch | on | 0.000663 | -0.000035 | 0.000035 | 148 | 476d4abbdd0ff36d |
| SVG cubic outside | mm | off | 0.000937 | 0.019590 | 0.019433 | 228 | 142dde563e742ded |
| SVG cubic outside | mm | on | 0.000937 | 0.019590 | 0.018579 | 174 | d6deb15dd7dd9f53 |
| SVG cubic outside | inch | off | 0.000937 | 0.020166 | 0.019419 | 228 | dd3cc76e81e874e0 |
| SVG cubic outside | inch | on | 0.000937 | 0.020166 | 0.019284 | 170 | 7e12a266887bb826 |
| SVG cubic pocket | mm | off | 0.000937 | 0.017778 | 0.017975 | 380 | 1dcf05b1bff87599 |
| SVG cubic pocket | mm | on | 0.000937 | 0.016368 | 0.017442 | 271 | 1ec219e36bc122d7 |
| SVG cubic pocket | inch | off | 0.000937 | 0.017843 | 0.017360 | 380 | 804081385dea841a |
| SVG cubic pocket | inch | on | 0.000937 | 0.017487 | 0.017293 | 275 | 95dadfeea9ae39cd |
| SVG cubic on line | mm | off | 0.000937 | 0.000945 | 0.000765 | 824 | c1314528fcaf1fd7 |
| SVG cubic on line | mm | on | 0.000937 | 0.005213 | 0.005213 | 444 | b9bfb38c7e20ec55 |
| SVG cubic on line | inch | off | 0.000937 | 0.002058 | 0.002057 | 824 | a055770f42b53a5b |
| SVG cubic on line | inch | on | 0.000937 | 0.005270 | 0.004830 | 445 | df907ca624a0bff6 |

### What the baseline shows

- **Circles are fine when they stay circles.** The circle's stored polygon is within 0.0007 mm. With arcs off, chords of
  the compensated path cut 0.0108–0.0121 mm into an outside part and leave 0.0092–0.0096 mm on an inside one. With arcs on,
  the post recognizes the circle and every row stays ≤ 0.00032 mm (0.0019 mm in inches).
- **A DXF arc is coarse at the source.** The slot's arcs are stored 0.0196 mm off: DXF chords at 0.02 drawing units.
  With arcs off, the outside profile then gouges **0.035 mm**, over the whole 0.02 mm budget. With arcs on it is 0.004–0.005 mm.
  On line, the cutter follows the coarse source: 0.0196 mm, or 0.0200 mm in inches.
- **A cubic loses its budget in compensation.** The SVG curve is stored within 0.00094 mm, yet the outside profile gouges
  0.0196 mm (0.0202 mm in inches) with arcs off and on: offset thinning at 0.02 mm spends the budget, and arc fitting
  cannot recover it. The pocket gouges 0.016–0.018 mm and leaves 0.017–0.018 mm on the wall.
- **On line, a cubic** stays within 0.00095 mm with arcs off in mm, and 0.0021 mm in inches. Fitting arcs to it adds up to
  0.0053 mm (the post's arc-fit tolerance, `arcs::ON_CIRCLE`).

### Baseline failures

Each fails the 0.02 mm budget today. None of these fixtures is refused.

| Case | Measured | Cause |
|---|---|---|
| DXF slot, outside, arcs off (mm and inch) | gouge 0.0351 / 0.0353 | DXF arc chords (0.0196) plus compensation chords |
| DXF slot, on line, inch (arcs off and on) | 0.020043 / 0.020033 (excess 0.020045 / 0.020035) | DXF arc chords plus inch rounding |
| SVG cubic, outside, inch (arcs off and on) | gouge 0.0202 | Offset thinning at 0.02 mm, plus inch rounding |
| DXF slot, pocket, inch, arcs off | excess 0.0206 (material left, not a gouge) | Source chords plus pocket wall thinning |

Also refused or failing today, outside these fixtures: a DXF `SPLINE` with more than 750 control points panics (see below).

### Inch-post feasibility (CVD3)

The inch post writes four decimals: 0.0001 in, or ±0.00127 mm. Across every row, inch output moves gouge and excess by at
most 0.0016 mm (circle on line with arcs on: 0.0003 to 0.0019 mm), within the post stage's 0.005 mm share. CVD3's 0.02 mm
budget is therefore feasible for inch output, provided the earlier stages keep to their shares: the inch failures above
come from stages that already spend the whole budget in mm. `tests/arcs.rs` already bounds the `I`/`J` radius mismatch at
0.008 mm.

### Improvement thresholds for CV3

These follow the plan's rule: ≥ 25 % lower maximum nominal wall deviation, rounded down, and within the 0.02 mm budget
everywhere. They were set from the rows above, before any CV3 work, and the maintainer approved them on 18 December 2026
([recorded decisions](../../plans/native-curves.md#recorded-decisions)), except the curved V-carve threshold, which CV3d
brings back for approval.

| Fixture (metric unless stated) | Baseline | Threshold | Package |
|---|---|---|---|
| DXF slot outside, arcs off (compensated, circular) | gouge 0.035124 | ≤ 0.0200 (the budget; −43 %) | CV3c |
| Drawn circle outside, arcs off (compensated, circular) | gouge 0.011234 | ≤ 0.0084 | CV3c |
| SVG cubic outside, arcs off (compensated, curved) | gouge 0.019590 | ≤ 0.0146 | CV3c |
| SVG cubic pocket, arcs off | gouge 0.017778, excess 0.017975 | ≤ 0.0133, ≤ 0.0134 | CV3c |
| DXF slot on line, arcs off (on line, circular) | 0.019602 | ≤ 0.0147 | CV3b |
| Every row, mm and inch | as above | gouge and excess ≤ 0.0200; circle rows with arcs on no worse than baseline + 0.0005 | all |
| Curved V-carve | owed (below) | ≥ 25 % lower, set before V-carve changes | CV3d |

The DXF slot rows compare today's import with the native path: CV2b's import, or, if CV3b or CV3c runs before CV2b lands,
a native contour of the same analytic slot (two lines, two arcs) stored directly, which the CV3 packages may use. The
numbers are sampled (wall points every 0.05 mm, arcs every 0.02 mm), not a full-curve bound: excess can read up to about
0.00002 mm low, which is why the thresholds use the gouge where both apply.

### Benchmark baseline and latency thresholds

`cargo run --locked --release --example bench_baseline -- --runs 5` at `6820be5`, on a shared 4-core cloud container
(Xeon 2.1 GHz, rustc 1.97.0). Medians in ms; *edit* is one operation changed; *rb* is the independent readback.

| Workload | Cold | Warm | Edit | Readback | Moves |
|---|---|---|---|---|---|
| small-cli | 2.24 | 0.60 | 0.00 | 0.24 | 527 |
| mixed-toolchange | 1.22 | 0.42 | 0.80 | 0.21 | 446 |
| tx35-atc | 1.51 | 0.81 | 1.28 | 0.16 | 354 |
| complex-vcarve | 1227.40 (IQR 209) | 26.89 | 29.35 | 10.25 | 33215 |
| large-relief | 138.36 | 4.49 | 0.00 | 1.40 | 7225 |
| array-parts-expand | 301.48 | 13.09 | 312.79 | 5.36 | 21457 |
| adaptive-ellipse | 347.98 | 5.51 | 0.00 | 2.38 | 11045 |
| pocket-ellipse | 55.88 | 1.87 | 0.00 | 0.73 | 3407 |
| trochoidal-ellipse | 65.10 | 7.83 | 0.00 | 2.49 | 14964 |
| grid-5k-shapes (3 runs) | 461.99 | 496.74 | 0.00 | 0.00 | 505000 |

Cancellation: 5 of 5 cancelled, median 0.594 ms, p95 0.641 ms. Peak RSS 323,260 KiB.

The IQR on complex-vcarve is 17 % of its median. On this host, absolute numbers cannot be compared across sessions, so the
thresholds (approved with the accuracy thresholds) compare **paired runs**: the parent and the candidate, built in release on the same host in one session, each
measured with `--runs 5` or more.

- **Workload:** every `bench_baseline` fixture (all point-only legacy jobs), plus the `curve_baseline` fixtures once they
  have native-curve versions.
- **Legacy jobs:** ≤ 5 % median cold-generation slowdown per fixture. If one fixture's IQR exceeds 5 %, it must instead be
  within its IQR. Warm and edit timings must stay ≤ 5 % slower, or within 0.1 ms for those under 2 ms. Cache hits and
  misses must be identical.
- **Memory:** peak RSS ≤ 5 % higher.
- **Cancellation:** p95 latency ≤ the parent's p95 + 1 ms.
- **CI:** no wall-clock assertions. These are evidence in CV3's PRs, not tests.

GUI redraw, edit latency and dense-drawing cancellation in the editor are measured by CV2d against its parent, by the same
pairing rule.

## Still owed by CV0

- **Curved V-carve baseline.** A V-carve wall needs a cone-surface oracle that this harness does not have. CV3d, which owns
  V-carve, measures it on its unchanged parent commit before changing V-carve, sets its threshold by the same rule and has
  it approved before claiming the gate. The CV3d contract records this.

Found on the way, for CV2b: `dxf::spline_pts` calls `clamp(n * 4, 3000)`, which panics when a SPLINE has more than 750
control points (the lower bound exceeds the upper). CV2b adds the regression test and the fix.
