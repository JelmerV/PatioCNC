# Native curves, CV2b: DXF native import

[Package contract](../../plans/native-curves-work.md#cv2b--dxf-native-import). Built on CV2a increments 1–2 (#237,
#238). The maintainer decided on 19 December that the curve-keeping import is opt-in until CV4b's accuracy and
regression review ([Recorded decisions](../../plans/native-curves.md#recorded-decisions)). So `dxf::import`, and every
importer call without options, reads drawings exactly as before; `dxf::import_with(data, true)` and
`imports::Options { keep_curves: true }` (through `decode_with`, `decode_as_with`, `load_with`) keep curves. The GUI
setting that turns it on comes with the GUI packages.

## What it keeps

The legacy walk over entities, blocks and transforms is unchanged and still makes every path's points. With the option,
the path each entity makes also gets its native form from the same entity and the same transform (`dxf::native::piece`),
and the join (`dxf::join`, moved out of `dxf.rs`) joins native forms exactly as it joins points: a piece turned round
where its points are, a chain closed where its ends meet.

- **LINE, ARC, LWPOLYLINE and POLYLINE bulges:** lines and arcs, exact. An arc is cut into pieces of at most half a
  turn. A bulge too flat for its circle to stay in range becomes a line, off by at most its sagitta, which is added to
  the shape's bound `ce`.
- **CIRCLE:** under a uniform transform it stays the drawn-circle shape it was. Under an uneven block scale it becomes
  native: two half circles mapped as below.
- **ELLIPSE:** the unit circle's arc mapped onto the major axis and `ratio` times its perpendicular. Arcs become cubics
  within `TRANSFORM_TOL_MM` (0.001 mm) through `Contour::transformed`, which reports the error; that is the bound.
- **SPLINE, non-rational, degree 1–3, valid knots:** each knot span's Bézier form, from the spline's blossom at the
  span's end knots (de Boor's algorithm with one argument per level). Degree 1 spans are lines; degree 2 spans are raised
  exactly to cubics. Unclamped splines cover `[knots[p], knots[n]]`, as the legacy flattening does. Weights that are all
  equal cancel, so that spline is exact.
- **Blocks (INSERT):** the whole map, units included, is applied to the contour: a similarity keeps arcs (a mirror
  negates their bulge); an uneven scale turns them into cubics within 0.001 mm. A bound spent before the map is
  multiplied by its largest stretch.
- **Joins:** ends within 0.01 mm join as before. A gap of at least `MIN_LEN_MM` (1e-6 mm) is bridged by a straight line,
  as the points are; a shorter one moves the next segment's start, and how far that can move its points (at most the
  gap for a line or cubic, gap × max(1, |bulge|) for an arc) is added to the bound. Gaps up to 1e-9 mm are the rounding
  of the file's own numbers and spend nothing.

## What it does not keep

A shape stays the legacy polyline, and the import's warnings name why and how many:

- a rational spline with unequal weights (never read with weights taken as 1), or weights that do not match the control
  points;
- a spline of degree above 3 (no verified approximation is offered: it keeps the legacy flattening);
- a spline given by fit points only, or knots that do not match its control points and degree;
- a curve out of range or degenerate, and a shape needing more than `MAX_SHAPE_POINTS` derived points or more than the
  import's budget of `MAX_LOAD_POINTS` (so dense drawings stay polylines).

A second warning counts the shapes whose curves were approximated (ellipses and arcs under an uneven scale) and gives
the largest bound.

## Also

- The legacy spline flattening panicked on a spline of more than 750 control points: its step count was clamped to
  `[4n, 3000]`, and `clamp` panics when the low end passes the high one. The high end is now at least `4n`. Only files
  that panicked before change.
- `Seg::set_to` is public, for building contours outside the curve module.

## Tests

`dxf::tests::native_import`:

- a slot of loose lines and arcs joins into one exact closed shape with two arcs; its points lie on the circles within
  the derived tolerance; the same file without the option gives the same points as the plain import;
- a closed LWPOLYLINE with bulges keeps two arcs, also inside a block inserted mirrored;
- a circle under a 2 × 1 block scale and an ellipse become cubics within 0.001 mm, checked against the analytic ellipses;
- splines of degree 3, 2 and 1, clamped and unclamped, give one segment per knot span, and every point of the legacy de
  Boor flattening lies on the kept curve within the derived tolerance;
- a rational spline, bad knots and fit points only stay polylines and are named; equal weights are kept exactly;
- inch units apply to the curves, and the option passes through the importer registry (off by default);
- a spline of 900 control points imports, with and without the option.

All legacy DXF tests pass unchanged.
