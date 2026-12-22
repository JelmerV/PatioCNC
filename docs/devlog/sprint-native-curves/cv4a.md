# Native curves, CV4a: kernel evaluation and design tool closeout

[Package contract](../../plans/native-curves-work.md#cv4a--kernel-evaluation-and-design-tool-closeout),
[accuracy plan](../../plans/native-curves-accuracy.md). Built on the sprint head after #258 (`1f3d491c`), with CV3c's kernel
share and the maintainer's CVD4 amendment of 19 December ([recorded decisions](../../plans/native-curves.md#recorded-decisions)).

## What was built

- **A kernel evaluation.** The existing kernel (`clip`, on the `i_overlay` crate, integer micrometres) against one
  candidate, `cavalier_contours` 0.9.0 (exact lines and arcs in `f64`), on curved offsets, booleans and degenerate cases,
  measured by an independent reference written for it (`src/toolpath/geom/tests/reference.rs`: exact lines and arcs,
  cubics as 8192 chords, signed distance by even-odd inside test, exact offsets sampled with their round joins). The
  repository test `toolpath::geom::tests::kernel_eval` holds the existing kernel to the kernel share; the candidate, the
  timings and the memory are in a harness outside the workspace, so the workspace gains no dependency
  (removed since: see [Reproduce](#reproduce)).
- **The design tool closeout.** Every design tool that changes a shape's geometry now keeps a curve shape, makes a polyline
  of it and names it (the CVD4 notice, Undo restores it), or refuses it with a reason. The table is below; the fixes:
  - Combine and an Offset that splits a shape remove their sources and add polyline results, which the lost-curve notice
    did not see (it watched shapes replaced by polylines). A tool plan now says which shapes it consumes
    (`ToolPlan::consumed`: the shapes it removes while adding a shape that is not a curve), and `commands::tools::commit_at`
    and `commands::modify::offset` name the curves among them (`Document::consumed_curves`, `note_consumed_curves`).
  - Clean up's Simplify and Join made a polyline of a curve shape without a word. They now leave curve shapes as drawn, as
    they leave rectangles and circles (`cleanup::plain`).
  - Extend ran a curve's lowered end along its last chord and replaced the curve with a polyline. It now goes on from the
    exact end along the curve's tangent, and the result stays a curve: a line at that end gets longer, any other segment
    gets a line after it (`trim::extended_curve`).
  - Offset of a circle drawn as arcs of one circle is the concentric circle, exact and still a curve. Offsets of other
    curve shapes, linked offsets of a curve and fillets on a curve's corners use `shapes::CURVE_EDIT_TOL_MM` (0.00215 mm,
    half of what the µm grid leaves of the 0.005 mm kernel share, as an operation's walls do) for their round joins,
    thinning and fillet arcs, instead of 0.01 / 0.02 mm. Polylines keep their old tolerances, so no golden changes.
  - The help of Offset, Combine, Clean up and Fillet and chamfer, and the Trim tooltip, say beforehand which results are
    curves and which polylines (English template re-extracted; Italian by hand).
- **The #258 review nits.** `parts::part_bbox` reads a native shape by its placed curve, as `shapes::bbox` reads a shape's
  (below); the Make corner redo test checks the node is released again before the redo; the CV2d devlog says toolpaths
  follow the curve lowered at the motion share; Italian for Make corner, Make smooth, their tips and the two Path arc hints.

## Evaluation

Each contour is fed to `i_overlay` as CAM feeds it: lowered at the motion share (0.005 mm) and rounded to the µm grid, then
offset at the operation's `Kernel` (round joins and thinning at 0.00215 mm each; "legacy" is the old 0.01 / 0.02 mm).
`cavalier_contours` gets lines and arcs exactly and cubics lowered at the same 0.005 mm, since it has no cubics.

The columns: Over and Under are the largest distances of the result outside and inside the exact offset (signed wall
error), Hausdorff the larger of the two both ways; Own is the kernel's error against the exact offset of the polygon it was
given, which is what the kernel share bounds; Area error is against the closed form (where there is one). Times are medians
of 51 runs on one x86_64 host with Rust 1.97, release build; memory is the peak of bytes allocated during one run.

| Case | Kernel | Over | Under | Hausdorff | Own | Area error (mm²) | Vertices | µs | KiB |
|---|---|---|---|---|---|---|---|---|---|
| circle r25, out 3 | i_overlay | 0.000371 | 0.007559 | 0.007559 | 0.002508 | −0.6762 | 207 | 53.2 | 73 |
| circle r25, out 3 | i_overlay, legacy | 0.000371 | 0.020899 | 0.020899 | 0.020535 | −1.2404 | 134 | 53.2 | 73 |
| circle r25, out 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 2 | 0.5 | 1 |
| circle r25, in 3 | i_overlay | 0.000218 | 0.006033 | 0.006033 | 0.001074 | −0.4821 | 158 | 130.5 | 137 |
| circle r25, in 3 | i_overlay, legacy | 0.000218 | 0.018512 | 0.018512 | 0.018264 | −1.4400 | 94 | 128.5 | 137 |
| circle r25, in 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 2 | 0.5 | 1 |
| slot 60×20, out 3 | i_overlay | 0 | 0.006013 | 0.006013 | 0.002000 | −0.2605 | 200 | 36.8 | 43 |
| slot 60×20, out 3 | i_overlay, legacy | 0 | 0.021996 | 0.021996 | 0.022000 | −0.7470 | 82 | 35.1 | 43 |
| slot 60×20, out 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 0.7 | 1 |
| slot 60×20, in 3 | i_overlay | 0 | 0.005575 | 0.005577 | 0.000665 | −0.1692 | 102 | 95.7 | 91 |
| slot 60×20, in 3 | i_overlay, legacy | 0 | 0.015915 | 0.015915 | 0.014163 | −0.3829 | 66 | 93.5 | 91 |
| slot 60×20, in 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 0.7 | 1 |
| half disc r20, out 3 | i_overlay | 0.000471 | 0.006747 | 0.006747 | 0.003275 | −0.2494 | 170 | 33.1 | 40 |
| half disc r20, out 3 | i_overlay, legacy | 0.000516 | 0.020828 | 0.020828 | 0.020387 | −0.5553 | 82 | 29.7 | 37 |
| half disc r20, out 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 0.7 | 1 |
| half disc r20, in 3 | i_overlay | 0 | 0.005933 | 0.005934 | 0.000920 | −0.1682 | 64 | 56.0 | 63 |
| half disc r20, in 3 | i_overlay, legacy | 0 | 0.018137 | 0.018137 | 0.017038 | −0.5513 | 33 | 55.2 | 63 |
| half disc r20, in 3 | cavalier | 0 | 0 | 0 | 0 | 0 | 2 | 0.6 | 1 |
| oval of 4 cubics, out 3 | i_overlay | 0.000704 | 0.003742 | 0.003743 | 0.002362 | −0.1243 | 261 | 86.6 | 99 |
| oval of 4 cubics, out 3 | i_overlay, legacy | 0.000704 | 0.020743 | 0.020747 | 0.019561 | −0.8692 | 98 | 85.4 | 99 |
| oval of 4 cubics, out 3 | cavalier | 0 | 0.001630 | 0.001634 | 0 | −0.0868 | 512 | 71.6 | 49 |
| oval of 4 cubics, in 3 | i_overlay | 0.000985 | 0.002381 | 0.002386 | 0.001086 | −0.0662 | 256 | 400.2 | 222 |
| oval of 4 cubics, in 3 | i_overlay, legacy | 0.000985 | 0.020912 | 0.020913 | 0.020209 | −0.4244 | 94 | 402.6 | 222 |
| oval of 4 cubics, in 3 | cavalier | 0 | 0.001626 | 0.001634 | 0.000001 | −0.0692 | 256 | 32.4 | 37 |
| S cubic (CV0 SVG), out 3 | i_overlay | 0.003775 | 0.005334 | 0.005334 | 0.002322 | – | 264 | 148.7 | 144 |
| S cubic (CV0 SVG), out 3 | i_overlay, legacy | 0.018660 | 0.019900 | 0.019901 | 0.018914 | – | 109 | 131.5 | 124 |
| S cubic (CV0 SVG), out 3 | cavalier | 0.003733 | 0.003732 | 0.003733 | 0 | – | 267 | 36.5 | 34 |
| S cubic (CV0 SVG), in 3 | i_overlay | 0.004773 | 0.003775 | 0.004775 | 0.002220 | – | 167 | 126.2 | 112 |
| S cubic (CV0 SVG), in 3 | i_overlay, legacy | 0.018989 | 0.020610 | 0.020610 | 0.018982 | – | 64 | 124.4 | 112 |
| S cubic (CV0 SVG), in 3 | cavalier | 0.003586 | 0.003733 | 0.003733 | 0 | – | 245 | 84.1 | 34 |
| arcs of r 0.002, out 3 | i_overlay | 0.000234 | 0.002948 | 0.002948 | 0.002417 | – | 92 | 17.1 | 20 |
| arcs of r 0.002, out 3 | i_overlay, legacy | 0.000491 | 0.010088 | 0.010088 | 0.009633 | – | 44 | 9.9 | 10 |
| arcs of r 0.002, out 3 | cavalier | 0 | 0 | 0 | 0 | – | 8 | 1.0 | 1 |
| two circles r10, union | i_overlay | 0.000361 | 0.005154 | 0.005154 | 0.000239 | −0.2926 | 144 | 15.9 | 30 |
| two circles r10, union | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 1.1 | 2 |
| two circles r10, intersection | i_overlay | 0.000361 | 0.005241 | 0.005241 | 0.000239 | −0.1248 | 60 | 13.6 | 24 |
| two circles r10, intersection | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 1.1 | 2 |
| two circles r10, difference | i_overlay | 0.005241 | 0.005154 | 0.005241 | 0.000239 | −0.0839 | 102 | 15.2 | 27 |
| two circles r10, difference | cavalier | 0 | 0 | 0 | 0 | 0 | 4 | 1.0 | 2 |

Every result had one ring and no hole, as the exact offset does. The existing kernel's own error is at most 0.003275 mm
(half disc, outward), within the 0.005 mm kernel share; the whole error, with the source lowering, at most 0.007559 mm
(circle, outward), within the two shares (0.01 mm). The legacy tolerances miss the share on every curved case, as CV3c
found. The area errors are the polygon's chords inside the curve (about the wall error times the length).

Topology on degenerate cases (rings / holes):

| Degenerate case | Exact | i_overlay | cavalier |
|---|---|---|---|
| dumbbell, neck 6 mm, in 2.9 | 1 / 0 | 1 / 0 | 1 / 0 |
| dumbbell, neck 6 mm, in 3 (a zero-width neck) | 2 / 0, touching | 2 / 0 | 1 / 0 |
| dumbbell, neck 6 mm, in 3.1 | 2 / 0 | 2 / 0 | 2 / 0 |
| circle ∪ the same circle | 1 / 0 | 1 / 0 | 1 / 0 |
| rectangles sharing an edge, union | 1 / 0 | 1 / 0 | **2 / 0** |
| tangent circles, union | 1 / 0, touching at a point | 2 / 0 | 1 / 0 |
| hourglass touching itself, out 1 | 1 / 0 | 1 / 0 | 1 / 0 |
| hourglass touching itself, in 1 | 2 / 0 | 2 / 0 | 2 / 0 |
| arcs of r 0.002, in 3 | 1 / 0 | 1 / 0 | 1 / 0 |

Both answers are fair at a zero-width neck or a single touching point. The candidate's union of two rectangles that share
an edge returns two rectangles, not one: a coincident-edge defect that Combine and Pocket islands would meet.

Bulk, 100 slots and 100 ovals of cubics, each offset on its own:

| Bulk | Kernel | Median µs | Peak KiB |
|---|---|---|---|
| 200 shapes, out 3 | i_overlay | 5100 | 1667 |
| 200 shapes, out 3 | cavalier | 7317 | 1299 |
| 200 shapes, in 3 | i_overlay | 15756 | 1744 |
| 200 shapes, in 3 | cavalier | 3494 | 693 |

Licence, MSRV and platform: `cavalier_contours` 0.9.0 is MIT OR Apache-2.0 (compatible), needs Rust 1.88 and edition 2024
(the workspace is on 1.89), and brings `ahash`, `num-traits`, `smallvec` and `static_aabb2d_index`. It works in `f64` with
trigonometry from the platform's maths library, so results can differ in the last bits between platforms; `clip` works on
integer micrometres and gives the same rings everywhere, which the golden files rely on.

### Reproduce

```bash
cargo test --lib kernel_eval                                    # the existing kernel within the share; no timing
```

The candidate harness, `scripts/kernel-eval`, was removed once the evaluation was decided: nothing built it, so it would only
stop compiling. To measure again, take it from the merge of #226:

```bash
git checkout 01a5ea8 -- scripts/kernel-eval
cargo run --release --manifest-path scripts/kernel-eval/Cargo.toml  # the tables above, with the candidate
```

It has its own `[workspace]` and lock file (ignored), pins `cavalier_contours = "=0.9.0"` and reads the same
reference module as the test. Timings vary with the host; the errors and topology do not on this host.

### Recommendation: retain the current kernel

The existing kernel meets the kernel share on every curved case, with the topology of the exact answer or a fair one, at
a cost of tens of microseconds a shape. Its integer arithmetic keeps toolpaths and golden files the same on every platform.
The candidate is exact on lines and arcs and faster on inward offsets, but CAM would lower its arcs back to µm polylines for
the motion and the post (CV3c already restores concentric arcs on walls), it mishandles coincident edges, adds four
dependencies and brings last-bit platform differences. Exact design offsets of line-and-arc shapes are the one gain worth
another look, as a separate pilot after the sprint if the maintainer wants them; nothing in CV4a needs it. The CV3a devlog's
open question, a lowering cache per tolerance, was not revisited with real files: here the kernel (5 to 16 ms for 200
shapes) still dwarfs the resolve CV3a measured (0.06 to 0.9 ms), so no cache yet.

## Design tools and curve shapes

(a) keeps the curve, (b) makes a polyline of it, names it in the message bar and Undo restores it, (c) refuses with the
reason. Tests in `tests/curve_tools.rs` unless named otherwise.

| Tool or edit | On a curve shape | Accuracy | Test |
|---|---|---|---|
| Move, nudge | (a) contour moved | exact | `transforms_keep_curves` |
| Rotate | (a) arcs stay arcs | exact map | `transforms_keep_curves` |
| Mirror, mirror copy | (a) direction kept | exact map | `transforms_keep_curves` |
| Duplicate | (a) | exact | `transforms_keep_curves` |
| Align | (a) moves only | exact | `transforms_keep_curves` |
| Resize, uniform | (a) arcs stay arcs | exact map | `transforms_keep_curves` |
| Resize, one way | (a) arcs become cubics | ≤ 0.001 mm, kept as the shape's error bound | `transforms_keep_curves` |
| Array and copy, flatten | (a) | exact | `transforms_keep_curves` |
| Make part, break into shapes | (a) | exact | `transforms_keep_curves` |
| Nest | (a) through the same turn and move as Rotate | exact map | `transforms_keep_curves` (Rotate) |
| Fit joints | (a) | – | `fit_joints_keeps_a_curve` |
| Offset of a circle | (a) the concentric circle | exact | `offset_keeps_circles_and_names_the_curves_it_converts` |
| Offset of other curves | (b), named also when it splits a shape | ≤ 0.0057 + 2 × 0.00215 + 0.0007 mm of the exact offset (lowering, joins and thinning, grid) | same |
| Offset of a circle: both sides, copies, any corner style (main's #263) | (a) the concentric circles | exact | `offset_modes_keep_a_circle_a_circle` |
| Offset of other curves: sharp or bevelled corners, both sides, copies (main's #263) | (b), named when it replaces or splits a shape | round along the curve, as above; the asked join only at the curve's corners | `offset_corner_styles_on_a_curve_make_named_polylines` |
| Combine shapes | (b) | ≤ the derived points' 0.0057 mm of the exact result | `combine_names_the_curves_it_makes_a_polyline_of` |
| Fillet and chamfer, dogbone | (b); a circle has no corner: (c) | fillet arcs within 0.00215 mm, other points on the curve | `corners_round_a_curve_into_a_named_polyline` |
| Clean up: Simplify, Join, points | (a) left as drawn (Join since CV4b: curves with curves (a), exact; with a polyline (b), named) | – | `clean_up_simplify_leaves_curves_as_drawn`; CV4b `tests/curve_cleanup.rs` |
| Trim | (b) the pieces | the derived points | `trim_makes_named_polyline_pieces` |
| Extend | (a) along the exact tangent | exact | `extend_keeps_a_curve` |
| Point edits on the outline (`shapes::move_points`) | (b) | the derived points | `a_point_edit_names_the_curve_it_converts` |
| Edit points on nodes, Convert to polyline, segment kinds | CV2d's (a) or (b) | CV2d | `commands::tests::curve_commands`, CV2d GUI tests |
| Finger joint | (c) needs a rectangle | – | `finger_joints_refuse_a_curve` |
| Linked offset | (a) source untouched; the result is a polyline | joins at 0.00215 mm | `linked_features_leave_curves_as_they_are` |
| Linked fillet | (a) source untouched; on a circle (c) | – | `linked_features_leave_curves_as_they_are` |
| Tile fill, inlay, text along a curve | read the shape; never change it | – | not changed in CV4a |

The 0.0057 mm is the derived points' bound: the lowering at the source share (0.005 mm) plus the µm grid
(`QUANT_ERR_MM`, 0.0007 mm).

### Part boxes

`parts::part_bbox` read an instance's box from its shapes' points, while `shapes::bbox` reads a curve shape's from its curve
(CV2d increment 4). An array's pitch and mirror centre take both (`expand::originals_bbox`), and a placed circle turned by
30° measured 0.002 mm short on each side. It now adds the placed curve's exact bounds (a turn keeps arcs as arcs, so nothing
is lowered); `parts::tests::an_instance_box_reads_a_native_shape_by_its_curve` fails without it. No golden file holds a
curve instance, so none changed.

## Tests

- `toolpath::geom::tests::kernel_eval` (4 tests, about 5 s in a debug build): offsets of a circle, a slot, a half disc, an
  oval of cubics and the CV0 S curve, both ways, with own error ≤ 0.005 mm and whole error ≤ the lowering's bound plus
  0.005 mm, one ring each and areas within length × error of the closed forms; the legacy tolerances missing the share on a
  circle; unions, intersections and differences of circles within the share; and, of the degenerate cases above, the neck
  (either ring count accepted at the knife edge), a circle with itself, two rectangles sharing an edge, arcs of a few µm
  and the self-touching ring. Tangent circles, and the ring counts the table states at the knife edge, come from the
  harness only.
- `tests/curve_tools.rs` (11 tests): the table above.
- `parts::tests::an_instance_box_reads_a_native_shape_by_its_curve`.
- The existing cleanup, trim, offset, tool and GUI tests pass unchanged; the Make corner redo test gained its assertion.

## Review of #259

A fresh read-only review approved with one non-blocking finding and nits. Fixed in cycle 1: a shape that an edit makes
a polyline is drawn within about 0.0107 mm, but operations then cut it with the polyline tolerances, outside the job
accuracy's budget; the feature reference and the `CURVE_EDIT_TOL_MM` comment now say so (the comment gave 0.0105;
the bound is 0.0107), and the Tests section above no longer claims the harness-only degenerate rows. Left as nits: an instance
box can differ from `shapes::bbox` by a µm rounding (≤ 0.0005 mm) at some angles, so the new parts test's exact equality
holds for its case only; Extend's fallback when the curve cannot be kept moves the last derived vertex along the tangent;
`concentric` reports an unreachable transform failure as "too small"; Redo of Combine does not repeat the notice; no
tests yet for Dogbone's notice or a circle offset inward past its radius (checked by probe).

## Merged with main

The sprint branch took main's #241, #251, #252, #262, #263 and #264 in one merge commit (21 December). What it changed here:

- **Offset's new modes (#263).** Main's Offset gained a direction Both, Copies (concentric offsets at multiples of the
  distance) and Corners (round, sharp, bevel), through `clip::offset_with_join` and `shapes::offset_loop_with_join`. The
  latter now lives in `src/shapes/offset.rs` beside CV4a's `offset_loop`:
  - a circle drawn as a curve has no corner, so every direction, copy and corner style gives the exact concentric circle,
    still a curve; replacing it by its copies names nothing;
  - another curve shape gets its sharp or bevelled corners only at its curve's corners (nodes where the tangent turns):
    the round offset at `CURVE_EDIT_TOL_MM` with, at each such node turning towards the offset, the mitre wedge built on
    the exact tangents (added outward, taken away inward; cut at four times the distance past a 29° corner and bevelled
    under a 5° turn, as the kernel does for a polyline), or, for a bevel, the round join cut away beyond the exact chord
    (the cap). The cap keeps what the bevelled offset holds there: outward the shape, its segments' strips (bands
    swept by the exact normals on the shape's outside) and the bevel triangles of its other corners; inward the shape
    less the two-sided strips and those triangles. So another part of the shape that reaches the cap keeps its offset.
    Convex or concave is read at each node, so every corner of a self-crossing curve gets its join. Joining every chord
    of the derived points with a mitre instead missed the round offset by 0.0136 mm on a 2 mm U-turn offset by 10 mm,
    outside the 0.0107 mm bound above. The #266 reviews found four defects in earlier resolutions:
    - the kernel's bevelled offset of the derived points inside the cap left a sliver shape beside a line-to-arc
      corner, since its chord follows the derived chords' normals;
    - taking the shape near each corner out before a round offset lost the far side of a narrow slot;
    - strips alone dropped a neighbouring corner's triangle (a comb's teeth, a slot's mouth, a narrow neck inward);
    - where an arc is tighter than the distance, a strip's normals cross. Its twisted quadrilateral then cancelled other
      strips under the non-zero rule, leaving holes outward and islands inward. Such a band is now two triangles
      (`arcs_tighter_than_the_distance_leave_no_holes`; a fourth correction cycle the maintainer allowed).

    `offset_curves::offset_corners_beside_an_arc_and_on_a_crossing_curve` covers these cases, the bow tie and a near-reversal off the
    grid. `straight_curve_shapes_offset_as_their_polygons_do` checks that random stars and combs of lines offset with
    bevels and mitres as the kernel offsets the same polygons;
  - the results are polylines named under CVD4 (`ToolPlan::consumed` covers the Remove and Add of copies and both sides),
    and Undo brings the curve back. Polylines keep main's tolerances, so main's Offset results are unchanged.
  - Linked offset's Both side uses the edit tolerance for a curved source, as its two sides did.
  - The help says which results stay curves for any corner style (English re-extracted; Italian by hand).
- **Cut through (#262)** resolves an operation's depth (stock thickness plus the offset) in `opsettings::resolve`, before
  any strategy reads it; the native reading, kernel and motion shares do not depend on the depth, so a native wall cut
  through is the program of the same wall at that depth (`native_walls::cut_through_a_native_wall_is_the_wall_at_that_depth`).
- **Edit points (#252)** moved from a window to the context row above the drawing. On a curve the row now says
  "Edit curve · n nodes, k selected" with Done; the node's X, Y and arc radius and the curve actions stay in the Edit curve
  window (`editpoints::curve_dialog`), until U2b moves the curve tools into the tools column.

## Decisions to revisit

- **Exact results where they are cheap.** Offset is exact only for a circle; Trim and fillets make polylines. Trimming a
  curve at a crossing and filleting between lines and arcs could keep the curve, with more code in `curve::ops`. CV4b or
  later, if users ask.
- **Clean up leaves curve shapes alone,** Join too: an open curve whose end meets a polyline's end is not joined into one
  shape. Joining a curve to a curve, or to a polyline as a curve, would keep them; not built. *Revisited in CV4b (the maintainer, 21 December
  2026): Join takes curve shapes. Curves joined to curves stay one exact curve (gaps bridged by a line), a curve joined to a
  polyline becomes part of the polyline, named, with Undo; Simplify still leaves curves alone (`cleanup::join`,
  `tests/curve_cleanup.rs`).*
- **The edit tolerance is fixed** at the default accuracy's shares (0.00215 mm). A project with a finer job accuracy gets
  design edits at the default's; the operation's kernel follows the job.
- **The linked offset of a circle** is a polyline within the share, not the exact circle the Offset tool now makes; a
  linked feature's result has always been an outline.

## Left for CV4b

- The end-to-end evidence: the curve tools above on a sample project through CAM and the post, with the performance
  comparison and the CV3d known items.
- Whether a separate pilot for exact design offsets is wanted (above).
- Curve-keeping import stays opt-in until CV4b, as decided.
