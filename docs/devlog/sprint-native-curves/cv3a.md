# Native curves, CV3a: CAM curve input and accuracy

[Package contract](../../plans/native-curves-work.md#cv3a--cam-curve-input-and-accuracy-propagation),
[accuracy plan](../../plans/native-curves-accuracy.md#cv3a-curve-aware-computational-input). Built on CV1b's lowering and
CV2a's native shapes. No strategy cuts differently yet: exact arcs and compensation are CV3b–CV3d.

## Increment 1: the job accuracy, native input and its keys

- **Job accuracy (CVD3).** `Job::acc` (mm, optional, `None` = 0.02 mm; written only when set, so a file without it is
  unchanged). `toolpath::accuracy::Budget` holds it within 0.005–0.10 mm and splits it into CV0's four equal stage shares:
  source (a shape's `ce`), motion (lowering curves to points, chords on a post without arcs), kernel (µm rounding and
  compensation) and post (rounding of the text). Out of range, the generation is refused with `general.job-accuracy`. A
  job without native shapes cuts the same at any accuracy (test).
- **Native input.** `toolpath::input::Contour` reads a native shape at the motion share. At the default that is
  `DERIVE_TOL_MM`, the tolerance its points were derived at, so they are borrowed unchanged. At another accuracy the
  contour is lowered again, once, at resolution, within `MAX_SHAPE_POINTS` and the generation's cancellation. A curve
  that needs more points refuses its operation (`Diag::CurveTooFine`, `geometry.curve-accuracy`) and leaves the others.
  A lowering stopped by the cancellation cancels the generation, before anything is prepared or cached. Strategies get
  the curve, `ce` and the tolerance through `Contour::curve` (unused until CV3b).
- **Keys.** A native `Contour` serializes its contour (`cv`, the wire form), `ce` and `tol` beside its points, so a handle
  moved with its ends kept, a new bound or another accuracy changes that operation's prepare key. An unrelated edit, and
  any change of accuracy for an operation without curves, does not. A legacy shape serializes the five fields it always
  did. Parts and arrays place native contours already (CV2a's `transform_native`).
- **Warning.** A native shape an operation cuts whose `ce` exceeds the source share gets one job-level warning that names
  the count and the largest bound (`geometry.curve-accuracy`). Today's imports stay within it: CV2b/CV2c report larger
  bounds when they make them.
- **Parts.** `parts::make_part` moved a shape's points to the Part's frame without its contour, so a Part's native shapes
  lost their curve (only an instance at the original place matched it again by chance) and a Part job cut differently
  after saving and loading at a non-default accuracy. It now moves them with `shapes::translate`, which moves the
  contour (found in the review; test).
- **Limits of the warning.** It counts the shapes as cut (an array of ten is ten), gives mm whatever the output units,
  and rounds to 0.0001 mm. A file that sets an accuracy has opted in: one out of range is refused even when the job has
  no curves.
- **Fixture fingerprint.** `cache::tests::typed_id_migration_preserves_fixture_fingerprints` re-pins the history
  fingerprint of the part holding the job: the optional `acc` is hashed as a skipped field. The operation key is unchanged.

Tests (`src/toolpath/input/tests.rs`, `accuracy.rs`): default reading borrows the derived points; another accuracy
lowers again within its share (every point checked against the slot); handle, bound and accuracy keys; legacy
serialization and output unchanged at any accuracy; cold, warm and uncached generation agree; out-of-range accuracy
refused; the source warning; a spiral of 200 m half circles refused at 0.005 mm while the other operation resolves; a
generation cancelled after each of 199 checks gives the whole program or nothing, and a later run on the same cache the
whole program; the key holds the curve's wire form and `ce`; a Part placed twice keeps both copies' curves, and its
program is the same after saving and loading.

From the first review (on `f28eafa`): the Part fix above (blocking); the cancellation test now cancels inside the
reading (it did not: corrected in increment 2); `CurveTooFine` names no operation setting (the job accuracy is the fix); a test that the key holds the curve
itself; a comment on why only the work limit or the cancellation can stop the second lowering. Still open: at a
non-default accuracy every native shape (expanded copies included) is lowered again on each resolution, the stale
check's included, without a per-tolerance cache or a limit for the whole generation; manual tabs are placed on the
0.005 mm points (within the tolerance). Both go with the kernel increment.

Still owed after increment 1: the kernel share, and Drill/Bore's treatment of native circles (increment 2 below).

## Increment 2

- **Drill and Bore take a native circle as drawn.** A native shape carries no `cr` hint (CV2a), so a native circle was
  "not a circle" to both: Bore skipped it, and Drill drilled the centre of its points' box with a warning. A DXF `CIRCLE`
  and an SVG `<circle>` are not affected: both imports keep making legacy circles with the hint. Native circles come from
  DXF `LWPOLYLINE` bulge circles, DXF `ARC`s joined into a circle, SVG arc paths that `drawn_circle` does not snap, and
  later CV2d's drawing tools. `curve::Contour::circle` now gives the centre and radius of a closed contour whose segments
  are all arcs of one circle, turning one way once round. Arcs count as one circle when their centres and radii agree
  within `CIRCLE_TOL_MM` (0.001 mm, a fifth of the source share). That tolerance is what lets a circle written with
  bulges rounded to six decimals (0.414214) be recognised: up to about 470 mm of radius for quarter arcs and 280 mm for
  eighths, since opposite arcs move apart by twice the rounding (corrected in review); a larger one is refused, as
  before. The result is the arcs' mean centre and radius, so a drawn arc may lie up to about 0.004 mm from the circle
  that is cut, inside the 0.005 mm source share. `input::Contour::is_circle` accepts such a circle. Bore cuts it instead of fitting a circle to the
  points, and Drill drills its centre.
  - Cubics that look round are not a circle, and nothing is fitted to them: Bore skips them and Drill warns, as the plan
    asks ("reject curves masquerading as holes").
  - Legacy shapes are recognised and fitted as before.
  - A native circle bores within 0.0015 mm of the same drawn circle, whose radius is fitted to its points, and gives the
    same program at any job accuracy.
  - Bore drops a hole drawn twice by comparing points. A legacy circle and a native circle at the same place are two holes
    now, where before the native one was skipped (review, accepted).
- **Review items from increment 1.** The cancellation test now does reach the lowering. `Writer::push` polls every 256
  points, and the first test's slot never got that far. A slot of radius 200 mm polls at every non-default accuracy. A
  direct test counts the polls of one reading and stops it at each in turn. A Part with a start point and a manual tab
  cuts the same program as the shape it was made from at 0.02, 0.08 and 0.005 mm, and the tab is cut. The comment on the
  second lowering now says why a bad tolerance or `to_kernel` cannot stop it.
- **What re-lowering costs (release build, measured, not cached).**

  | Job | Default accuracy | 0.01 mm | 0.005 mm |
  |---|---|---|---|
  | 200 slots of radius 10: resolve | 0.06 ms | 0.72 ms | 0.88 ms |
  | 200 slots of radius 10: whole generation | 5.0 ms | 5.5 ms | 5.8 ms |
  | 2000 slots of radius 200 (0.9 to 1.8 million points): resolve | 5.5 ms | 34 ms | 37 ms |
  | Same 2000 slots: the stale check's keys | 30 ms | 68 ms | 92 ms |

  At the default accuracy nothing is lowered again. A finer accuracy costs the lowering plus hashing more points. The GUI
  computes keys once per edit, so a cache per tolerance is not worth adding yet: CV4a's kernel evaluation revisits this
  with real files.
- **The kernel share moves to CV3c.** Compensated toolpaths still thin their offsets at 0.02 mm and chord their round
  joins at 0.01 mm (`toolpath/geom.rs`), the whole default budget (CV0). Tightening them changes Profile, Pocket and the
  shared offset helpers, which CV3c's contract owns ("finishing and pocket accuracy", "shared geometry/dressup only if
  explicitly claimed"), and it must be measured there against the compensated thresholds and the ≤ 5 % slowdown limit.
  CV0 named it "owed by CV3a/CV3c". CV3a now ends at the input contract: every strategy sees the curve read at the job
  accuracy, or an explicit refusal.
- **Still open:** manual tabs are placed on the 0.005 mm points (within tolerance). Nothing here is validated on a machine.

Tests (`src/toolpath/input/tests/holes.rs`, `input/tests.rs`): what is and is not a circle (three arcs either way, two
half circles, quarter arcs with rounded bulges, cubics, a slot, two radii, centres 0.02 mm apart, open, turning back); Bore and Drill on native circles, compared with the drawn
circle and invariant to the accuracy (both fail without the fix); round cubics refused by both; the polling test; the
wide-slot cancellation test; the Part start-and-tab test.
