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
reading; `CurveTooFine` names no operation setting (the job accuracy is the fix); a test that the key holds the curve
itself; a comment on why only the work limit or the cancellation can stop the second lowering. Still open: at a
non-default accuracy every native shape (expanded copies included) is lowered again on each resolution, the stale
check's included, without a per-tolerance cache or a limit for the whole generation; manual tabs are placed on the
0.005 mm points (within the tolerance). Both go with the kernel increment.

Still owed in CV3a: the kernel share. Compensation thins at 0.02 mm plus round-join chords (CV0), which alone spends
the default budget. Tightening it for native jobs, and measuring the cost against the ≤ 5 % slowdown limit, is the next
increment, together with Drill/Bore's treatment of native circles.
