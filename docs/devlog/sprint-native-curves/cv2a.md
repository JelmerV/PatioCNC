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
- **One wire form.** `LoopData` is written and read through `native::LoopWire` (serde `into`/`try_from`), with fields in
  `LoopData`'s order. A legacy shape's bytes do not change. A native shape is written as
  `"cv":{"s":[x,y],"g":[["L",x,y],["A",x,y,bulge],["C",x1,y1,x2,y2,x,y]]}` with `c` and without `pts`.
  Every way a shape is deserialized (project file, recovery snapshot, clipboard, history) goes through the same check.
  So the derived points cannot be stale on arrival, and an invalid shape cannot get past it.
- **Refused on read:**
  - `cv` together with `pts`, or with any of the four hints;
  - `ce` without `cv`, or not finite and non-negative;
  - `c` other than 0 or 1, or a closed contour that does not end exactly at its start;
  - an unknown segment tag or wrong count of numbers;
  - an invalid contour (CV1a's checks: degenerate, bulge range, coordinate range);
  - a contour whose points cannot be derived (too much work, collapsed on the grid);
  - native geometry in a file of format below 3.
- **Format version per file.** `persistence::CURRENT_VERSION` is now 3, the newest read. `project_for_save` stamps 3 when
  a shape (top-level or in a Part) holds current native geometry, otherwise 2, as before. `save_project` applies the same
  rule to whatever it writes, including recovery snapshots, whose project passes through `save_project` and `load_project`
  on read. A native project is lifted to 3, a plain one stamped 3 is written as 2, and older versions pass through. New
  projects start at 2. A file without native geometry is byte-identical to before.
- **Older builds.** A build before CV2a refuses a format 3 file as a newer version's. If a native shape reached one by
  another route (a recovery snapshot, whose project keeps its in-memory `v`), it would not decode: the shape has no `pts`,
  which those builds require. It is refused, never opened without its curves.
- **The stale-geometry guard.** Many edits change `pts` without knowing native geometry (CV0's writer inventory).
  `LoopData::native` answers only while the points are still the ones derived from the contour (fingerprint). After any
  other edit the shape is treated as a polyline, and writing it saves its points as a legacy shape. A stale contour is never
  saved or used. `shapes::make_polygon`, which every point edit calls, drops the contour explicitly.

### Not in this increment

- No tool, import or command creates native geometry yet; only a file can carry it in. Native authoring stays hidden.
- Transforms (move, rotate, mirror, scale, Part and array placement, expansion) do not yet keep native geometry. A native
  shape they touch becomes a polyline of its derived points (within 0.005 mm), by the guard above. No user can reach this
  before increment 2, which keeps the contour under transforms and adds to `ce` for approximations.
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
- `set_native` clearing hints and following closure.

Two tests are re-pinned on purpose:

- `arch_persistence::gaps::g5_*` (M14 with CV2a): the newest version is 3, saves stamp 2 for plain projects, and "newer"
  now means above 3.
- `toolpath::cache::tests::typed_id_migration_preserves_fixture_fingerprints`: the first of
  `history::part_fingerprints` changed. `fingerprint::Fp` marks every skipped optional field, and a shape now serializes
  through `LoopWire` with `cv` and `ce`. The value lives in memory only, for continuous edits, and is never saved. The
  operation key (`OpKey`) and every saved fingerprint (fitted joints, relief inputs, and linked features, which hash the
  JSON text) are unchanged.
