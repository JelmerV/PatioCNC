# Native curves, CV1b: certified lowering

[Package contract](../../plans/native-curves-work.md#cv1b--certified-lowering-and-budgets). Built on CV1a (#229).
`Contour::lower(tol_mm, limits, cancel)` in `src/curve/lower.rs` turns a validated contour into a polyline in mm with a
Hausdorff bound (geometric part proven, floating-point allowance included), and `Lowered::to_kernel` rounds it once to the 1/1000 mm grid. Nothing consumes it yet (CV2a, CV3a).

## Bounds

- **Arcs:** equal chords whose sagitta is within the tolerance; no minimum count and no point cap that could break it.
- **Cubics:** adaptive de Casteljau halving until both handles lie within the tolerance of the chord *segment* (not the
  infinite line). The convex hull property bounds curve-to-chord; the curve's projection covering its chord bounds
  chord-to-curve. Collinear backtracking, loops and cusps are measured honestly.
- **Rounding:** a floating-point allowance (64 ε × the largest magnitude the arithmetic touches: curve bounds, arc
  centres plus radii, cubic control points) is reserved from the tolerance and included in the reported bound. It is an
  allowance, not a formal proof; the arc step and sagitta use cancellation-free forms (`4 asin(√(tol / 2r))`,
  `2r sin²(d/4)`). Kernel rounding adds `QUANT_ERR_MM` = 0.000707 mm, reported separately by `to_kernel`.
- **Collapse:** `to_kernel` refuses (`LowerError::Collapsed`) an open result of one point and a closed one of fewer than
  three points or with every point on one line (exact, in i128), rather than handing a degenerate ring to the kernel. Net
  area is not the test: a figure eight has zero net area and is kept. Self-intersections
  created by rounding are not detected here; CV3a owns topology checks at the kernel boundary.
- **Work:** at most `LowerLimits::max_points` points (default 4 million) and depth 30 per cubic piece; the cancellation
  callback is polled every 256 points. Exhaustion and cancellation are errors, never a coarser result.
- **Legacy adapter:** `Contour::from_kernel` reads `LoopData::pts` as lines; lowering and rounding give the same points
  back (tested), so legacy shapes pass through native consumers unchanged.

## Characterization

Points, bound and independently measured Hausdorff distance (mm) for the test fixtures. The measurement samples
the exact curve 4000 times per segment for curve-to-polyline, and refines the 8 nearest samples by golden-section search
for polyline-to-curve (a self-crossing curve has several near branches; refining only the nearest sample overstated the
error by 40× at the S-curve's crossing).

| Fixture | tol 0.02: points | bound | measured | tol 0.005: points | bound | measured |
|---|---|---|---|---|---|---|
| S-curve (self-crossing) | 65 | 0.00973 | 0.00729 | 129 | 0.00244 | 0.00183 |
| cusp | 25 | 0.01702 | 0.01168 | 45 | 0.00475 | 0.00343 |
| loop | 63 | 0.01970 | 0.01473 | 125 | 0.00496 | 0.00371 |
| collinear overshoot (x −11.4…31.4, chord 0…20) | 13 | 0.00763 | 0.00120 | 15 | 0.00381 | 0.00120 |
| near-collinear | 2 | 0.00010 | 0.00003 | 2 | 0.00010 | 0.00003 |
| inflection | 39 | 0.01755 | 0.01238 | 75 | 0.00496 | 0.00369 |
| 270° clockwise arc, r 10 | 39 | 0.01922 | 0.01922 | 76 | 0.00493 | 0.00493 |
| half circle, r 0.01 | 2 | 0.01000 | 0.01000 | 3 | 0.00293 | 0.00293 |
| shallow arc, chord 200 | 4 | 0.01111 | 0.01111 | 6 | 0.00400 | 0.00400 |
| mixed closed (line, arc, cubic) | 79 | 0.01973 | 0.01973 | 154 | 0.00493 | 0.00493 |

Arcs spend their bound exactly (the sagitta is the true error); one more chord is added if rounding left the sagitta
over the tolerance. The curved cubics (S-curve, cusp, loop, inflection) measure 25–31 % under their bound: the hull bound
is conservative, which by the square-root growth of point count should cost roughly 15 % more points than an exact
flatness test (derived, not measured). The overshoot cubic lies on a straight line yet needs 13–15 points: its polyline
must reach both turning points beyond the chord's ends, which a test checks (a lowering measured against the infinite
chord line would return one chord 0…20 and miss 11.4 mm on each side).

## Carried from the CV1a reviews

`CurveError` and `LowerError` implement `Display` and `Error`; `length` and `arc_to_cubics` validate their input; the arc
derivative's lack of clamping, the arc amplification of `close`'s snap and the operations that assume validated input are
documented; `MAX_LEN_PIECES` is re-exported; `from_kernel` refuses an odd coordinate count. Still owed: a faster-converging `length` (Gauss-Legendre with an error estimate), a
tighter oracle for non-uniform transforms, nearest point, intersection and join (CV2a/CV2d need them).

## Stage budget against these numbers

At the proposed 0.005 mm source/motion share, cubic lowering spends at most 0.005 mm plus 0.0007 mm kernel rounding; the
lowering is therefore not the obstacle to a 0.02 mm job budget. The compensation thinning recorded in CV0 is.

## Reviews

- First review (fresh context, `efb8d89`): request changes. Blocking: the backtracking fixture never left its chord (no
  guard against measuring the infinite line); `to_kernel` returned collapsed rings as `Ok`; the floating-point term ignored
  arc centres and control points and used cancelling formulas (exceeded by 1.6e-11 mm in an exact check). All three fixed
  as recorded above. Residual: libm may differ by an ulp between platforms, so arc points are deterministic per platform;
  `validate` and `bounds` do not poll for cancellation.
- Second review (fresh context, `6f6a60b`): request changes. Blocking: the collapse test used net area, so a
  mirror-symmetric figure eight (zero net area, 30 mm wide) was refused; now only too few points or all points on one
  line count, with the figure eight as a test (also through the legacy adapter). Also: "proven" wording aligned with the
  allowance, arc chord count guarantees the sagitta within tolerance by construction, the test oracle has its own
  segment distance.
