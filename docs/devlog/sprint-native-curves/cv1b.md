# Native curves, CV1b: certified lowering

[Package contract](../../plans/native-curves-work.md#cv1b--certified-lowering-and-budgets). Built on CV1a (#229).
`Contour::lower(tol_mm, limits, cancel)` in `src/curve/lower.rs` turns a validated contour into a polyline in mm with a
proven Hausdorff bound, and `Lowered::to_kernel` rounds it once to the 1/1000 mm grid. Nothing consumes it yet (CV2a, CV3a).

## Bounds

- **Arcs:** equal chords whose sagitta is within the tolerance; no minimum count and no point cap that could break it.
- **Cubics:** adaptive de Casteljau halving until both handles lie within the tolerance of the chord *segment* (not the
  infinite line). The convex hull property bounds curve-to-chord; the curve's projection covering its chord bounds
  chord-to-curve. Collinear backtracking, loops and cusps are measured honestly.
- **Rounding:** a floating-point term (64 ε × coordinate size) is reserved from the tolerance and included in the
  reported bound; kernel rounding adds `QUANT_ERR_MM` = 0.000707 mm, reported separately by `to_kernel`.
- **Work:** at most `LowerLimits::max_points` points (default 4 million) and depth 30 per cubic piece; the cancellation
  callback is polled every 256 points. Exhaustion and cancellation are errors, never a coarser result.
- **Legacy adapter:** `Contour::from_kernel` reads `LoopData::pts` as lines; lowering and rounding give the same points
  back (tested), so legacy shapes pass through native consumers unchanged.

## Characterization

Points, proven bound and independently measured Hausdorff distance (mm) for the test fixtures. The measurement samples
the exact curve 4000 times per segment for curve-to-polyline, and refines the 8 nearest samples by golden-section search
for polyline-to-curve (a self-crossing curve has several near branches; refining only the nearest sample overstated the
error by 40× at the S-curve's crossing).

| Fixture | tol 0.02: points | bound | measured | tol 0.005: points | bound | measured |
|---|---|---|---|---|---|---|
| S-curve (self-crossing) | 65 | 0.00973 | 0.00729 | 129 | 0.00244 | 0.00183 |
| cusp | 25 | 0.01702 | 0.01168 | 45 | 0.00475 | 0.00343 |
| loop | 63 | 0.01970 | 0.01473 | 125 | 0.00496 | 0.00371 |
| collinear backtrack | 9 | 0.00488 | 0.00000 | 9 | 0.00488 | 0.00000 |
| near-collinear | 2 | 0.00010 | 0.00003 | 2 | 0.00010 | 0.00003 |
| inflection | 39 | 0.01755 | 0.01238 | 75 | 0.00496 | 0.00369 |
| 270° clockwise arc, r 10 | 39 | 0.01922 | 0.01922 | 76 | 0.00493 | 0.00493 |
| half circle, r 0.01 | 2 | 0.01000 | 0.01000 | 3 | 0.00293 | 0.00293 |
| shallow arc, chord 200 | 4 | 0.01111 | 0.01111 | 6 | 0.00400 | 0.00400 |
| mixed closed (line, arc, cubic) | 79 | 0.01973 | 0.01973 | 154 | 0.00493 | 0.00493 |

Arcs spend their bound exactly (the sagitta is the true error). Cubics measure 25–30 % under their bound: the hull bound
is conservative, which costs about 15 % more points than an exact flatness test would. The backtracking cubic needs 9
points although it lies on a straight line, because its polyline must turn back at the overshoots.

## Carried from the CV1a review

`CurveError` implements `Display` and `Error`; `length` and `arc_to_cubics` validate their input; the arc derivative's
lack of clamping is documented. Still owed: a faster-converging `length` (Gauss-Legendre with an error estimate), a
tighter oracle for non-uniform transforms, nearest point, intersection and join (CV2a/CV2d need them).

## Stage budget against these numbers

At the proposed 0.005 mm source/motion share, cubic lowering spends at most 0.005 mm plus 0.0007 mm kernel rounding; the
lowering is therefore not the obstacle to a 0.02 mm job budget. The compensation thinning recorded in CV0 is.
