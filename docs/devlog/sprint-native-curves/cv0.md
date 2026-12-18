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

## Still owed by CV0

- Baseline fixtures with measured errors through today's paths (a DXF arc and circle, an SVG cubic logo, a drawn circle, a
  compensated circular Profile, a curved V-carve), with exact SHA, post, units and tolerance, against an independent analytic
  reference. These set CV3's improvement thresholds (proposed ≥ 25 % lower maximum wall deviation) and must exist before CV3
  implementation starts.
- The baseline failures (cases today's paths get wrong or refuse), recorded as such.
- The inch-post feasibility demonstration CVD3 asks for.
- Benchmark workloads and thresholds for the ≤ 5 % median slowdown of legacy jobs.

This PR is the first half of CV0 (the inventory); CV0 is complete only when these land in a second PR.

Found on the way, for CV2b: `dxf::spline_pts` calls `clamp(n * 4, 3000)`, which panics when a SPLINE has more than 750
control points (the lower bound exceeds the upper). CV2b adds the regression test and the fix.
