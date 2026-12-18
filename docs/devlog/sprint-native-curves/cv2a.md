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
  it, whatever decimals an importer or a transform left.
  Every way a shape is deserialized (project file, recovery snapshot, clipboard, history) goes through the same check.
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
  2, and older versions pass through. New projects start at 2. A file without native geometry is byte-identical to before.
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
