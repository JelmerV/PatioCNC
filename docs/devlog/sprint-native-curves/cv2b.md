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
  turn. A bulge too flat for an arc becomes a line, off by at most its sagitta, which is added to the shape's bound
  `ce`. An arc whose circle leaves the range (its centre is written as I/J) once mapped to millimetres becomes a line
  too when its sagitta is within 0.001 mm; a more curved one keeps the shape a polyline. The contour is validated in
  millimetres, after the units and any block scale: a drawing in micrometres keeps an arc whose circle is out of range
  in its own numbers but not in millimetres. Under an uneven block scale the arcs become cubics first, and
  `arc_to_cubics` checks each source arc in the drawing's units, so there such an arc keeps the shape a polyline (safe;
  corrected after the CV2b review, in CV2c).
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
  gap for a line or cubic, gap × max(1, |bulge|) for an arc) is added to the bound. Gaps up to 1e-9 mm spend nothing.
  Pieces cover different parts of a chain, so a chain's bound is the largest of its pieces', plus what joining moves.
  A zero-length entity joins as nothing, as its points do, so it does not turn its chain into a polyline. The contour
  of an entity is built in its drawing units: these lengths apply there, before the units and any block scale.

## What it does not keep

A shape stays the legacy polyline, and the import's warnings name why and how many:

- a rational spline with unequal weights (never read with weights taken as 1), or weights that do not match the control
  points;
- a spline of degree above 3 (no verified approximation is offered: it keeps the legacy flattening);
- a spline given by fit points only, or knots that do not match its control points and degree;
- a curve out of range or degenerate, and a shape needing more than `MAX_SHAPE_POINTS` derived points (so dense
  outlines stay polylines).

A second warning counts the shapes whose bound is at least 0.0001 mm, the precision it is shown at, and gives the
largest; it names both causes, approximated curves and ends joined. Smaller bounds are the rounding of a file's own
numbers (an exporter writing six decimals): they are stored, not reported.

A drawing whose kept curves together need more than `MAX_LOAD_POINTS` derived points is refused with a message saying
to import it without keeping curves (the maintainer's point budget rule of 19 December), so which curves are kept never
depends on their order in the file. The import stops as soon as its running total passes the limit, so a small file
cannot make it derive and hold more than the limit and one shape's points.

## Also

- The legacy spline flattening panicked on a spline of more than 750 control points: its step count was clamped to
  `[4n, 3000]`, and `clamp` panics when the low end passes the high one. The high end is now at least `4n`. Only files
  that panicked before change. Its knot-span search now goes on from the last span instead of restarting, so such a
  spline takes linear time, not quadratic.
- A POLYLINE whose vertices run to the end of the section without a SEQEND no longer makes the curve-keeping import read
  past the entity list.
- `Seg::set_to` is public, for building contours outside the curve module.

## Tests

`dxf::tests::native_import`:

- a slot of loose lines and arcs joins into one exact closed shape with two arcs; its points lie on the circles within
  the derived tolerance (the legacy import's own output is checked by the existing DXF tests, unchanged);
- an arc end written with six decimals and a zero-length line at a joint keep the slot an exact curve with no warning;
- a POLYLINE without SEQEND, a degree-4 spline and a bulge past the limit neither panic nor claim curves, and are named;
- a single clamped cubic span is exactly its Bézier points, and a uniform quadratic span matches its analytic form;
- a drawing whose curves pass the point limit is refused, and imports without the option;
- a flat side in millimetres becomes a line within its sagitta; an arc out of range in micrometres but not in
  millimetres stays an arc; a curved arc whose circle passes the range stays a polyline;
- a closed LWPOLYLINE with bulges keeps two arcs, also inside a block inserted mirrored (the bulges reach outwards);
- a circle under a 2 × 1 block scale and an ellipse become cubics within 0.001 mm, checked against the analytic ellipses;
- splines of degree 3, 2 and 1, clamped and unclamped, give one segment per knot span, and every point of the legacy de
  Boor flattening lies on the kept curve within the derived tolerance;
- a rational spline, bad knots and fit points only stay polylines and are named; equal weights are kept exactly;
- inch units apply to the curves, and the option passes through the importer registry (off by default);
- a spline of 20,000 control points imports, with and without the option.

All legacy DXF tests pass unchanged.
