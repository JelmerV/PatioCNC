# Native curves, CV2c: SVG native import

[Package contract](../../plans/native-curves-work.md#cv2c--svg-native-import). Built on CV2b (#244). Like the DXF import,
the curve-keeping SVG import is opt-in until CV4b ([Recorded decisions](../../plans/native-curves.md#recorded-decisions)):
`svg::import` and every importer call without options read files exactly as before; `svg::import_with(data, true)` and
`imports::Options { keep_curves: true }` keep curves. The GUI setting comes with the GUI packages.

## What usvg hands over

usvg resolves units, styles, `use`, transforms and text (to glyph outlines) and gives each path as lines, quadratics
and cubics in f32 pixels, with the transform beside it. It has already turned every arc (path `A` commands, `circle`,
`ellipse`, rounded `rect`) into cubics with kurbo's `Arc::to_cubic_beziers(0.1)`, in the path's own user units, before
the viewBox and outer transforms. Each piece is at most a quarter turn, and for a circular arc it is the standard cubic
(handles 4/3·tan(φ/4)·r).

## What it keeps

The polyline walk is unchanged and still makes every path's points (one loop per subpath, closed by `Z` or by ending
where it starts, a round outline still becoming a circle of the app). With the option, `svg::native` reads the same
path again, before its transform, and maps each point to millimetres in f64 with the composed transform. The
subpaths are matched one for one with the flushes of the polyline walk. If the two readings ever disagree, the path
keeps its polylines and is named.

- **Lines and cubics:** kept as drawn. **Quadratics:** raised exactly to cubics.
- **Arcs:** when the path's source has arcs, a cubic that is the standard cubic of a circular arc of at most a quarter
  turn becomes that arc again (`as_arc`, with the f32 rounding as its tolerance). When the source has no cubics of its
  own (no C/S/Q/T command, no text), the file meant the arc, and it is exact up to rounding. Otherwise the file may
  have meant the cubic, and the arc's distance from its standard cubic (`arc_cubic_rel_err`, twice the exact maximum)
  goes into the bound.
- **Ellipses, and arcs under an uneven transform:** they stay cubics, and the path's bound includes kurbo's tolerance,
  doubled, times the transform's largest stretch. It is applied in the path's own units, so on a page whose user unit
  is a millimetre the bound is 0.2 mm. That is what usvg's reading costs, and the polylines carry the same error. A
  better bound needs the ellipse itself from the source and is left to CV4b's review.
- **Circles:** a round outline stays the circle of the app it already was (Bore and Drill know it). Native shapes carry
  no circle hint until CV2d. *(CV4b: when its cubics snap back to arcs of one circle, it becomes the exact circle of two
  half arcs, `Contour::circle_of`, which Bore and Drill know too; its bound adds how far those arcs are from it.)*
- **Which source:** `Sources::scan` reads the file once more with roxmltree. A path whose id names exactly one shape
  element (`path`, `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`; usvg keeps the id, and Inkscape names
  every element) is judged by that element's own arcs and cubics. Any other path is judged by the whole file. A
  rectangle counts as rounded when `rx` or `ry` is set, appears in its `style`, or the file has a style sheet.
  Attributes are read as usvg reads them: by local name, with no namespace or the SVG, XLink or XML one, the first in
  the element's order (`svg:d`, `xlink:rx` and `xml:id` count). A file that is not readable as text is assumed to have
  both. A cubic that is not snapped back to an arc gets the reader's tolerance whenever its source has arcs, whether
  or not the source has cubics of its own; so a file with arcs, read without usable ids, gives every such cubic that
  tolerance. That is conservative and can be large (0.2 mm per millimetre user unit). (Wording corrected in CV4b, from
  the #245 review, which read the earlier "arcs and its own cubics" as narrower than the code.)
- **CV4b, the bound of a cubic that stays a cubic.** The reader's tolerance above is gone. Every piece kurbo makes is
  the image, under an affine map, of a unit circular arc's standard cubic of at most a quarter turn, and such a cubic
  satisfies `d0 + d1 = μ·chord` (arms `d0 = c1 − p0`, `d1 = p3 − c2`) with `μ = 2/3·(1 − tan²(φ/4))` between 0.5523 and
  2/3 (`svg::native::piece_of_ellipse`). A cubic that fails this test beyond what f32 rounding allows cannot be usvg's:
  it is the file's own and keeps only its rounding. One that passes is within `σ(A)` times the unit arc's bound
  (`arc_cubic_rel_err`, twice the exact) of the ellipse it may stand for, with φ read at the low end of what rounding
  allows and σ raised by what rounding adds; never more than the reader's tolerance. A quadratic raised to a cubic passes
  with φ = 0, so its bound is its rounding. A chord too short to test (under about 32 times the rounding) gets the size
  of the region a piece and its arc share. This is exact in what it claims: the test is necessary for every usvg piece,
  so no ellipse piece escapes it; the bound of a passing cubic is the honest one when the file did mean an ellipse, and
  an overstatement only when a cubic of the file's own happens to have that form. `tests/data/sample.svg` (a heart,
  text, a circle and a rounded square, no ids) now imports with every bound at most 0.004973 mm (the circle of radius
  8: its arc snap, 0.00436, and the rounding allowance), under the source share; an ellipse of radii 30 and 10 mm gets
  0.0164 mm, its pieces' real distance, where it had 0.2.

## The bound

A shape's `ce` is the moves the builder made to join it (summed), plus the largest error of any one segment: its f32
rounding (2^-21 of the terms of the map, and of the point times the larger of 1 and the stretch, for nested transforms that
cancel), its arc snap and usvg's approximation. The
segments are disjoint pieces of the shape, so a point is off by its own segment's error plus the moves. Rounding is in
`ce` but is not reported. The warning counts shapes whose bound beyond rounding reaches 0.0001 mm, and names the
largest.

## From the review

- The first review found that the scan read only attributes with no namespace, while usvg also reads `svg:d`,
  `xlink:rx` and `xml:id`. An elliptic arc spelled that way, or a path whose `xml:id` matched a line's `id`, got a bound
  of rounding only. The scan now reads attributes the way usvg does.
- About a third of exact quarter turns (rounded corners) measured a little over π/2 from f32 points and were not
  snapped, giving a 0.2 mm bound. The angle test now allows a relative 1e-6 plus the turn a handle off by the rounding
  makes; the handle check still decides. A sweep of 60 rounded rectangles checks every corner.
- The rounding estimate fell short for nested transforms that cancel: it now has a term relative to the point.
- Tests were added for a group scale, a mixed path judged by its own commands, a dropped middle subpath and a
  near-closed one, and two test descriptions were corrected.

## Shared with CV2b

The contour builder moved from `dxf::native` to `curve::Builder` (with `NOISE_MM`), unchanged, and now returns
`CurveError`. `dxf::too_many` gives both imports the same refusal: an import whose kept curves would take more than
`MAX_LOAD_POINTS` derived points is refused as soon as the total passes it, and nothing more is derived.

From the CV2b review (carried here):

- The micrometre range test used a bulge whose reach equalled `MAX_ABS_MM`, so rounding decided it. It now reaches half
  the range.
- The CV2b devlog said every contour is validated only in millimetres. Under an uneven block scale `arc_to_cubics`
  checks the source arc in drawing units, and the devlog now says so.

## Tests

`src/svg/tests/native_import.rs`, plus the existing SVG tests (moved to `src/svg/tests.rs`, unchanged):

- off by default, and the option through the registry, gzipped too;
- cubic, line and quadratic kept as drawn;
- a path arc and a rounded rectangle back as arcs, centre and radius checked;
- a circle stays the app's circle;
- the snap bound in a file with its own cubics, and none when every element is named;
- the ellipse bound;
- transforms and viewBox in double precision;
- the same shapes (count, closure, circles) and layers as the plain import (the points of a kept shape are derived from
  its contour);
- text (with no fonts installed it only checks that nothing fails);
- out-of-range coordinates, which stay a polyline and are named;
- broken files, which give the same error;
- the budget refusal;
- the source scan;
- `as_arc` on the standard cubic, the reversed arc, a moved handle and a half turn;
- namespaced attributes, every rounded corner of 60 rectangles, a group scale, a mixed path, and subpath matching.
