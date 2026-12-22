# Native curves, CV2a: store and edit native contours

CV2a lands in increments on `sprint/native-curves`. This page records each one. The wire schema, the tolerance for derived
points, the hint rule and the approximation bound were approved by the maintainer on 18 December 2026
([recorded decisions](../../plans/native-curves.md#recorded-decisions)).

## Increment 1: schema, persistence and the stale-geometry guard

Base: `sprint/native-curves` after #233 (Ext 9a/9b from `main`), so this builds on `patio-verify` and the moved `Units`,
`ON_CIRCLE` and `dwell_unit`.

### What it does

- **Native geometry on a shape.** `LoopData::cv` holds a `model::native::Native`: a `curve::Contour` (CV1a), the optional
  approximation bound `ce`, and the fingerprint of the points derived from it. `LoopData::set_native` validates the contour,
  derives `pts` by certified lowering at 0.005 mm (CV1b, rounded once to the µm grid), takes its closure from the contour
  and clears the `cr`, `el`, `rc` and `pt` hints. Nothing changes on an error.
- **One wire form.** `LoopData` is read through `native::LoopWire` (serde `try_from`) and written by a hand-written
  `Serialize` that borrows the shape into `LoopWireRef`, with the same fields in the order they were always written. A
  legacy shape's bytes do not change. A native shape is written as
  `"cv":{"s":[x,y],"g":[["L",x,y],["A",x,y,bulge],["C",x1,y1,x2,y2,x,y]]}` with `c` and without `pts`. The bulge is
  unitless, tan(sweep/4), positive counter-clockwise in the Y-up frame (CV1a's `Seg::Arc`).
- **Exact numbers.** Coordinates are written as the shortest text that reads back as the same `f64`, and serde_json's
  `float_roundtrip` feature makes reading exact too. So a saved contour reads back bit for bit, and its derived points with
  it, whatever decimals an importer or a transform left. The feature changes how every number in every file is read, so a
  float that the old parser read one step off is now read as the file has it. Two gallery projects save differently from
  before because of this, each now matching its own file (`cutting-board`: a `size` of `…813`, not `…811`;
  `relief-from-shapes`: an `rc` of `10.799999999999999`, not `10.8`). This is intended. With the feature on in both builds,
  all 38 repository projects save byte-identically, and no golden file changed.
  Every way a shape is deserialized (a project file or a recovery snapshot; the clipboard holds artwork and history lives
  in memory) goes through the same check.
  So the derived points cannot be stale on arrival, and an invalid shape cannot get past it.
- **Refused on read:**
  - `cv` together with `pts`, or with any of the four hints;
  - `ce` without `cv`, or not finite and non-negative;
  - `c` other than 0 or 1, or a closed contour that does not end exactly at its start;
  - an unknown segment tag or wrong count of numbers;
  - an invalid contour (CV1a's checks: degenerate, bulge range, coordinate range);
  - a contour whose points cannot be derived (collapsed on the grid);
  - a shape whose derived points would exceed `MAX_SHAPE_POINTS` (250,000), or a file or recovery copy whose native
    shapes together would exceed `MAX_LOAD_POINTS` (5,000,000, about 80 MB). A few hundred bytes of `cv` can ask for
    millions of points, so the work a file can cause is bounded; it is refused, never read coarser. A full circle of 10 m
    radius takes about 3,100 points, so no cuttable shape comes near either limit;
  - native geometry in a file of format below 3.
- **Format version per file.** `persistence::CURRENT_VERSION` is now 3, the newest read. `project_for_save` stamps 3 when
  a shape (top-level or in a Part) holds current native geometry, otherwise 2, as before. `save_project` and the recovery
  writer apply the same rule (`native::written_version`) to whatever they write; a recovery snapshot's project also passes
  through `save_project` and `load_project` on read. A native project is lifted to 3, a plain one stamped 3 is written as
  2, and older versions pass through. New projects start at 2. A file without native geometry is written as before, apart from the exact reading of numbers above.
- **Older builds.** A build before CV2a refuses a format 3 file as a newer version's, and a recovery snapshot is stamped
  the same way. An older build's recovery scan skips a snapshot it cannot read without saying so: it offers nothing rather
  than a project without its curves.
- **The stale-geometry guard.** Many edits change `pts` without knowing native geometry (CV0's writer inventory).
  `LoopData::native` answers only while the shape is still what the contour says, by the same rules a file is read by:
  the points are the ones derived from it (fingerprint), `c` is its closure and none of the four hints is set. After any
  other edit the shape is treated as a polyline, and writing it saves its points as a legacy shape. A stale contour is never
  saved or used. `shapes::make_polygon`, which every point edit calls, drops the contour explicitly. `LoopData::cv` is
  public only so that struct literals elsewhere can end in `..Default::default()`; it is changed only through
  `set_native` and `drop_native`, and a value set directly is checked by nothing but this guard.
- **Changes a user can see in an older file.** A shape with a `ce` key and no `cv` is refused (`ce` has no meaning
  without a contour). A shape with neither `pts` nor `cv` now reads "A shape has no points" where it named the missing
  `pts` field before. Both were never written by PatioCNC.

### Not in this increment

- No tool, import or command creates native geometry yet; only a file can carry it in. Native authoring stays hidden.
  The importers (CV2b, CV2c) and commands that create it must spend from the same point budget, so that a project made in
  memory can always be saved and opened again.
- Transforms (move, rotate, mirror, scale, Part and array placement, expansion) do not yet keep native geometry. A native
  shape they touch becomes a polyline of its derived points (within 0.005 mm), by the guard above. No user can reach this
  before increment 2, which keeps the contour under transforms and adds to `ce` for approximations. The sprint branch
  does not go to `main` between increments.
- Increment 3 adds the typed commands: create contour, edit node and handle, split, reverse, close and open, explicit
  convert. It also adds undo, tab and start remapping by arclength, linked refresh, and the pre-commit indication for
  destructive conversion.
- CAM reads `pts` as before; CV3a makes it read the contour.

### Tests

`model::native::tests`:
- round trip and byte stability of a native project, and the exact wire form;
- derived points within the tolerance;
- a plain project unchanged at format 2;
- every writer stamping 3 (file save, `save_project`, the recovery path, a native shape in a Part);
- refusal of native geometry in a format 2 file, and of each conflict and malformation above;
- `ce` kept, and refused when bad;
- a shape edited as points saved as a legacy shape;
- `make_polygon` converting;
- `set_native` clearing hints and following closure;
- a hint or a closure set after the fact making the shape write as its points;
- the per-shape cap and the per-file budget (22 shapes of about 240,000 points each), and nested budgets;
- arbitrary decimals reading back bit for bit, with the same derived points and the same text.

`recovery::tests::a_recovery_copy_of_curves_is_stamped_format_3` (GUI): the writer stamps 3 on a native project that is
still 2 in memory, and the copy reads back native.

Two tests are re-pinned on purpose:

- `arch_persistence::gaps::g5_*` (M14 with CV2a): the newest version is 3, saves stamp 2 for plain projects, and "newer"
  now means above 3.
- `toolpath::cache::tests::typed_id_migration_preserves_fixture_fingerprints`: the first of
  `history::part_fingerprints` changed. `fingerprint::Fp` marks every skipped optional field, and a shape now serializes
  through `LoopWireRef` with `cv` and `ce`. The value lives in memory only, for continuous edits, and is never saved. The
  operation key (`OpKey`) and every saved fingerprint (fitted joints, relief inputs, and linked features, which hash the
  JSON text) are unchanged.

## Increment 2: transforms and expansion keep native geometry

Base: increment 1 (`1eb242c`).

### What it does

- **`LoopData::transform_native`.** It maps a native shape's contour by an affine map (CV1b's `Contour::transformed`),
  derives its points again at 0.005 mm and keeps it native. Lines and cubics map exactly; arcs stay arcs under a
  similarity (move, rotate, mirror, uniform scale). A non-uniform scale turns each arc into cubics within
  `TRANSFORM_TOL_MM` (0.001 mm) and adds the error made to the shape's bound `ce`. A bound already spent is multiplied by
  the map's largest stretch first, since a scale magnifies an earlier approximation with the shape. A mirror reverses a
  closed contour, as it reverses a polyline's points, so its direction (and climb or conventional milling) stays the same.
- **Every transform primitive uses it:** `shapes::translate`, `rotate_about`, `mirror_x`, `mirror_y`, `scale_about`, and
  `parts::shape_world` and `shape_local`. So do all their callers: move, rotate, mirror, mirror copy, scale and fit to box,
  array copies (`arrays::place`), Part instance placement and the expansion for cutting and display (`expand`), and
  editing a Part in place. A mirrored start point is measured again on the new points, as for a polyline. A mirrored
  closed shape without a chosen start begins where its first node went; a mirrored polyline begins at its last point's
  image. Both are valid starts; increment 3's start remapping and any later golden diff should expect the difference.
- **When a map cannot keep it native** (singular, out of range, too many points), the shape's points are mapped instead and
  it becomes a polyline, as in increment 1. A scale to zero gets there, and so does any map that takes the contour out of
  the coordinate range.
  Increment 3's commands say so before they commit.
- **Points are always derived, never mapped.** A transformed shape's points are those its contour derives, so a project
  cuts the same after it is saved and opened again. Mapping the points instead is not possible within the budget: derived
  points already use it (0.0053–0.0057 mm after rounding to the µm grid), and every rigid map would add up to 0.0007 mm.
- **Cost.** The display expansion of arrays and Part instances asks for every copy each frame. Two things keep it close to
  a polyline's:
  - `derive_pts` keeps, per thread, the points of contours it has lowered, keyed by the contour's exact bits, up to
    2,000,000 numbers (16 MB) of keys and points together. A hit returns what lowering would and is charged to the load
    budget the same way.
  - The stale-geometry fingerprint hashes one step per coordinate, not per byte.

  Measured on this host (release, `for_display`, 10 circles of 20–110 mm radius, 2,476 points in all, in a 10 × 10 array
  with mirrored columns, so 990 copies; median of 7):

  | Shapes | First frame | Later frames |
  |---|---|---|
  | legacy | 2.6 ms | 2.6 ms |
  | native, before the cache and the faster fingerprint | 25.7 ms | 25.7 ms |
  | native | 12.8 ms | 4.2 ms |

  An array whose copies hold more than the cache keeps is lowered again every frame.

### From the increment 1 review

- Budget charges count points as `LowerLimits` does (the points lowered, and a closed contour's closing point), so a
  shape is refused at the same budget whether its points are cached or lowered afresh (tested).
- A test checks that a panic inside a budget scope leaves the thread's budget as it was.
- The arbitrary-decimals test now includes numbers that read back one step off without `float_roundtrip`, and 5,000
  random ones.
- The exact reading of numbers changes how two gallery projects save; this is recorded under increment 1.
- Shapes are deserialized from a project file and a recovery copy only: the clipboard holds artwork and history lives in
  memory. The module notes now say so.

### Not in this increment

- A save does not yet check the total of derived points, so a project duplicated in memory past `MAX_LOAD_POINTS` would
  save a file that does not open, and the recovery writer's read-back check runs outside a budget. Increment 3, whose
  commands create native shapes, adds the check before any authoring is shown.
- Expanded copies are not counted against a budget. An array of up to 10,000 cells multiplies a shape's points, as it
  does for a polyline; with native geometry a smaller file can ask for it (up to `MAX_LOAD_POINTS` derived points, which
  as a polyline would take a file of about 60 MB). Bounding expansion belongs with CV3a, which cuts from contours.
- Typed commands for native editing, undo records for them, tab and start remapping by arclength, linked refresh and the
  pre-commit indication of destructive conversion: increment 3. Manual tabs follow transforms as before (by position).
- Point edits, corner rounding, offset, boolean combine and the other writers in CV0's inventory still make a polyline,
  through `make_polygon` or the stale-geometry guard.

### Tests

`model::native::tests::transform`:
- move, 90° rotation about a point and uniform scale give the exactly mapped contour; arcs stay arcs; no bound spent;
- a mirror in x and in y keeps the direction of a closed shape, and its start point;
- a non-uniform scale turns arcs into cubics and spends at most 0.001 mm of the bound; a further scale spends nothing more;
- a scale to zero makes a polyline;
- Part instances (plain, turned, mirrored, mirrored and turned) place the contour natively and `shape_local` brings it back;
- array copies, including mirrored columns, are native and keep direction.

All legacy tests pass unchanged: a shape without native geometry takes the same path as before.

## Increment 3: commands, undo, the edit-time budget and the polyline note

Builds on the maintainer's answers of 19 December (Recorded decisions in the [plan](../../plans/native-curves.md)): an
edit past the point budget is refused, a lossy edit is made and then named with Undo as the way back, and the tools come
with CV2d on today's toolbar.

### What it does

- **Contour edits (`curve::edit`).** `Contour::with_node` moves a node and the cubic handles at it (node 0 of a closed
  contour moves its start and its last end together); `with_handle` moves one handle of a cubic; `with_kind` makes a
  segment a line, an arc of a given bulge or a cubic (a line becomes the same straight cubic; an arc only when one cubic
  stays within the tolerance, otherwise `CurveError::NeedsSplit` asks for a split first); `with_closed` closes with a line
  back if needed, or opens keeping every segment; `arc_radius` reads a radius. Each result is validated.
- **Commands (`commands::curves`).** `add_contour` adds a native shape on the active layer and selects it.
  `set_contour` replaces a shape's contour as one undo step, or as continuous frames of a drag that end in one step; it
  keeps the bound `ce`, and moves a chosen start to the nearest point to where it was. Manual tabs keep their place in the shape's box, as
  for every shape. `reverse_curves` reverses native shapes and keeps their start where it was (fraction `f` becomes
  `1 − f`). `convert_to_polylines` drops the contour on purpose. All refuse a locked, linked, generated or Part-placed
  shape with its reason, and a polyline with `NotCurved`. Undo restores the whole shape record, contour included.
- **Edit-time budget (`document::curves::check_points`).** A batch that adds or replaces a native shape or Part is
  refused with `EditError::TooManyCurvePoints` when it would take the project's native points (shapes and Part shapes,
  as `model::native::points_cost` counts them) past `MAX_LOAD_POINTS` and above what they were. Edits that lower the total
  always pass, so a project over the limit can still be reduced. A save never fails for this reason, and every saved
  project opens again. This closes the save-time gap recorded under increment 2.
- **Polyline note.** When an edit turns a native shape into a polyline (a point edit, corner rounding, offset and the
  other writers in CV0's inventory), the edit is made and `Document::take_follow_note` names the shapes, saying that Undo
  brings their curves back. The GUI already shows that note as a warning. A continuous edit reports once when it ends;
  `convert_to_polylines` gives no note.
- **Review items carried from increment 2.** The derived-points cache counts a per-entry overhead and keeps keys at
  their exact size, so its 16 MB bound holds. The architecture page states how `ce` grows under a stretch.

### From the increment 3 review

- The document drops a stale contour from every shape a batch writes (`document::curves::drop_stale`): a shape whose
  points an edit changed without its curve is a polyline from then on. A load derives every contour's points afresh and
  undo returns to applied states, so no project the document holds keeps one. The budget can then read each shape's
  contour cost without hashing its points on every drag frame, and the total is exact.
- `reverse_curves` makes every reversed shape before it applies any, so a failure changes nothing.
- The polyline note keeps shape ids and is decided when it is read: only shapes that are polylines then are named, each
  once. A drag frame that lost a curve and a later one that brought it back, a cancelled or rolled-back gesture and an
  undone step say nothing; converting on purpose forgets only the shapes it converted.
- `with_closed` moves an end within `MIN_LEN_MM` of the start onto it instead of adding a degenerate line; `with_node`
  refuses a contour without segments.
- Tests: a lossy drag is noted once at its end and a cancelled one not at all; an earlier note survives a conversion;
  reversing without a start leaves none; an edit that brings curves but lowers the total passes at the limit; a point
  edit that keeps a stale contour has it dropped, and a curve lost and regained within a drag gives no note.

### Not in this increment

- GUI tools and toolbar buttons: CV2d, on U2a's toolbar.
- Expanded copies are still not counted against a budget (CV3a). Dense imports over `MAX_SHAPE_POINTS` stay polylines
  in CV2b and CV2c.
- Linked features read the derived points, as before; nothing in this increment changes a linked feature's source.

### Tests

`curve::tests::edit`: node and handle moves, node 0 of a closed contour, a line made into a straight cubic, a long arc
refused until split and a quarter arc converted within 0.01 mm, line back to arc with the right radius, closing and
opening. `commands::tests::curve_commands`: an added contour is native and selected, with undo and redo; a three-frame
drag is one step and undo restores the exact contour; locked shapes and polylines are refused; reverse keeps the start
and flips the area's sign; a lossy edit gives one note naming the shape, and undo restores it; adding coils of about
240,000 points is refused once the total would pass `MAX_LOAD_POINTS`, the project still saves and opens, and converting
one still passes; segment kind, handle and closure edits commit through `set_contour`.
