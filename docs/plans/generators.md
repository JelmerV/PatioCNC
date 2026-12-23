# Generators that remember their settings

Follows phase 5 of the [editing plan](editing.md#phase-5--dependency-driven-generators-l) (Ext 5a–5d: the registry,
`commands::regen`, the finger generator and the G1 tests). The maintainer's answers to the questions 5c raised
([sprint log](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-2026-12-17/generators.md#5c-box-text-text-along-path-relief-stopped-waiting-for-maintainer-decisions))
set the direction below. The maintainer approved the [persisted contract](#persisted-contract) and the defaults O1–O4
(2026-12-16). Joint detection and re-fitting of drawn or
imported designs is a separate plan: [fit joints](fit-joints.md).

## Decisions (maintainer, 2026-12-16)

| # | Decision | Means |
|---|---|---|
| D1 | A generated box keeps its settings. | The Box tool's settings, its plates and its outside cut are saved with the box; it follows the stock thickness and can be opened again and changed. |
| D2 | Text stays editable. | "Edit text" changes a placed text's words and settings in place through the registry (explicit regeneration with parameters), keeping its placement, operations and, where the letter count allows, its ids. |
| D3 | Text along a path keeps the link to its path, and the link works in linked Parts. | The text saves the stable id of the shape it follows and follows it when it changes; a text and its path inside a Part follow each other there, and every instance shows the result. |
| D4 | A relief made from shapes is not one-shot: it remembers its settings and can be reconfigured. | The relief saves its source shapes and their heights and profiles; it can be opened again and rebuilt; when a source changes the relief is out of date and says so. |
| D5 | Turning or mirroring a whole finger set must not detach it. | The refit finds the set's own frame (turn, mirror, move) and cuts the fingers in it. |

Defaults, accepted by the maintainer:

- **O1 Fingers in Parts.** Default: a finger set inside a Part follows the thickness like one in the drawing (5f adds Part scope
  to the coordinator for D3; fingers get it for free). Done in 5f (`tests/regen.rs`).
- **O2 Does a box follow the thickness automatically?** Default: yes, like its finger joints always have, with its outside cut
  depth (`t + CUT_BELOW`) following too; a box can be set to "keep as made".
- **O3 Relief follows its shapes automatically?** Default: no. Rebuilding a relief is heavy; it is explicit (D4 asks for
  reconfigurable, not automatic). An out-of-date relief is marked, and export is refused while an operation carves it, until
  the person rebuilds it or keeps it as it is.
- **O4 A detached set says why.** Default: yes, one line in the stock card's warning ("The fingers of 2 shapes were changed by
  hand and were not cut again"), the first user-visible change of 5e.

## Scope

- 5e (done): rotation- and mirror-invariant finger refit (D5), the detach note (O4).
- 5f (done): the coordinator's contract grows: Part scope, plans that edit their own operations and the relief, explicit
  regeneration with validated parameters, and a font store the generators read.
- 5g (done): the persisted provenance record and its format review.
- 5h: the box generator (D1).
- 5i: text as an explicit generator (D2) and the path link (D3).
- 5j: relief from shapes (D4).

## Exclusions

- Linked features (`shapes::linked`: Tile Fill, Linked Offset, Fillet, Inlay) stay where they are, refreshed by `Document`.
  Moving them onto the registry is the natural next step once 5f exists, but it changes `Document` and every linked test: a
  plan of its own.
- No new automatic behaviour beyond D3, D5 and O1/O2 as decided. Nothing regenerates from a frame callback.
- `src/persistence/`, `src/toolpath/` and `src/opsettings.rs` are not touched: the new fields are optional serde fields of
  `model.rs`, read and written as they are (no compatibility step in the [persistence plan](persistence.md)).
- An imported 3D model's relief keeps no source (there is none to keep).

## Where the code stands

| Fact | Where |
|---|---|
| Registry, typed dependencies, index, all-or-nothing coordinator | `src/generators.rs`, `src/generators/{index,coordinator}.rs` |
| Edit plus regeneration as one step; explicit `regenerate`; staged `plan_edit`/`commit_plan` | `src/commands/regen.rs` |
| Finger sets (one per `FingerSpec.id`, reading `StockThickness`), refit on the set's bounding box | `src/generators/fingers.rs`, `joints::refit` |
| Box plates are plain shapes; settings live only in the Box tool's form; the outside cut is an ordinary operation | `src/tools/boxes.rs` (`edits`, `CUT_BELOW`), `joints::box_panels` |
| A text group keeps `TextSpec`; "Edit text" lays the letters in the GUI (system fonts through `fontdb`) and calls `commands::generate::place_text` | `gui/src/text.rs`, `src/text.rs` (`relay_group`, `fit_affine`) |
| Text along a shape keeps a copy of the outline (`TextSpec.path`), moved into Part coordinates by `parts::make_part` | `src/model.rs`, `src/parts.rs` |
| Relief from shapes: `reliefshapes::from_shapes(loops, Params, name)`; only the height map is saved | `src/reliefshapes.rs`, `ProjectData.relief` |
| A Part keeps its shapes (ids unchanged by `make_part`) and its groups in its own coordinates | `src/parts.rs`, `PartDef` |

## Design

### Finger frame (5e)

A finger set is a fingered rectangle in a frame the file does not record. The refit finds it instead of recording it, so
no field is added and every existing project gains it:

1. The set's turn: the length-weighted direction of its outline's edges, modulo 90° (the fingered rectangle's edges are
   all parallel or square to it).
2. Undo the turn about the set's centre; of the eight square symmetries (four quarter turns, each mirrored or not), take
   the one under which `make_fingers` on the bounding box gives the set's own shapes back (points compared as closed loops:
   any start, either direction, within today's tolerance). None matches: the set was edited by hand (detach, O4).
3. Cut the fingers for the new thickness in that frame and put the frame back; members keep their ids and operations as
   today. A set that was only moved takes the identity frame, so today's results are unchanged (the 5b equivalence test
   keeps passing).

Tests: every turn in 15° steps and every mirror of each set in `tests/regen.rs` refits and comes back after a round trip
within 2 µm (the new points are rounded to whole µm in the turned frame; 1 µm measured); a sheared or hand-edited set still
detaches; goldens unchanged. Done in 5e (`src/joints/frame.rs`): the frame is fitted by least squares over every point, so
the turn, the shift and the rectangle's size do not drift over many thickness changes, and each new shape keeps the
direction and start corner of the shape it replaces.

### Coordinator contract (5f)

- **Scope.** `Instance` gains `scope: SetScope` (`Drawing` or `Part(ObjectId)`). Members, dependencies and plans of a
  Part-scoped set are in that Part's own shapes and coordinates; the coordinator applies them to the `PartDef` (one typed
  `Change::Part` per Part touched), so every instance follows. A dependency never crosses scopes: a text in a Part follows a
  path in the same Part. Ids of Part shapes are in the same id space, so `Dependency::Shape` is unchanged.
- **Owned things beyond shapes.** `Instance` lists the operations it owns (`owned_ops`) and whether it owns the relief;
  `RegenPlan` gains `operations: Vec<Operation>` (replacements of owned operations only) and `relief: Option<Relief>`.
  Anything else is `CoordError::NotOwned` (it names the operation, the group or the relief the plan tried to take); a
  foreign shape stays `CoordError::Invalid`.
- **Explicit regeneration with parameters.** `DynGenerator::regenerate` takes `params: Option<&Values>` (the typed
  settings of `crate::settings`, validated against the generator's form, the same vocabulary the tool registry uses).
  `None` is a dependency-driven run with the saved settings; `Some` is an explicit edit, which also rewrites the saved
  settings. `commands::regen::regenerate` gains the parameters; the GUI fills them from the generator's form.
- **Assets.** `GeneratorContext` carries `&dyn Assets` (`font(label) -> Option<FontBytes>`). The GUI registers the fonts it
  has loaded (the Text tool's `fontdb` database); headless callers get the built-in single-line fonts and the bundled Inter.
  A generator that needs a font it cannot get returns `Unfit` with the font's name: the text keeps its letters.
- **Staleness.** `DynGenerator::stale(d, key) -> Option<Why>` (default none): a cheap test that a set no longer matches its
  inputs, for explicit generators (relief) and for the export check.

Done in 5f, with three changes found while building it. `InstanceKey` carries the scope (a Part may hold a set with a
drawing set's key), and `instances` and `stale` take it. A set also owns its shape group (`Instance::group`,
`RegenPlan::group`), where 5g saves its settings, so an explicit edit can rewrite them. Fonts come from a process-wide
`generators::Fonts` store (built-in single-line fonts, plus outline fonts registered by name); the GUI registration and the
bundled Inter move to 5i, where text first reads a font.

### Persisted contract

Approved by the maintainer (2026-12-16). All fields are optional and skipped when empty, so a
project without generated sets saves byte-identical; an older version ignores them (keys it does not know) and the shapes
stay ordinary shapes there; a project saved by an older version comes back without the record, i.e. detached, never wrong.

- `ShapeGroup.generated: Option<Generated>`, a versioned, internally tagged record (`{"kind": "box", "v": 1, ...}`) on the
  group whose members are the generated shapes (the box's plates get a group of their own; a relief's sources keep their
  groups, the record sits on a group of its own with no shapes):
  - `Box { v, settings: BoxSettings, plates: Vec<PlateRef>, cut: Option<OperationId>, follow: bool }`: the Box form's values
    (sizes, finger, clearance, lid, dividers, relief and cutter), each plate's panel index and its outline and hole ids, the
    outside cut it made, and whether it follows the thickness (O2).
  - `ReliefShapes { v, sources: Vec<ReliefSource>, params, inputs: u64 }`: each source shape's id with its height, profile
    and edge; the resolution and margin; a fingerprint of the inputs it was built from (for `stale`).
  - `FitJoints { v, design, design_mm, groups, overrides, t, fp, last }` (approved by the maintainer, 2026-12-17; the
    [fit-joints plan](fit-joints.md#as-a-generator-j4)): the design as drawn (each member's id, points and `rc`/`cr`/`el`),
    the typed design thickness, one settings entry per thickness group (no `target_mm`: the stock), overrides by feature
    key, the thickness last fitted at, a fingerprint of that output, and since version 2 the output itself (`last`: each
    member's id and points in the design's frame), so finding where a set stands never depends on a later build fitting
    the old design to the same points. `fp` and the override keys are written as 16 hex digits (a number is still read).
    A version 1 record (no `last`) is read and becomes version 2 at the first refit that finds its set.
- `TextSpec.path_src: Option<ObjectId>`: the shape a `Flow::Shape` text follows. `TextSpec.path` stays, as the outline it was
  last set along (older versions read it; the generator compares it with the source to know whether to follow).
- Id normalization (`ids::normalize`) remaps `PlateRef`, `cut`, `ReliefSource` and `path_src` like manual tab references:
  a reference to a shape that is gone or ambiguous is dropped with the record's link, never redirected to another shape.
  Copy and paste, duplicate, arrays, `make_part`, `break_into_shapes` and `make_unique` carry a record with its shapes
  (references remapped to the copies) when all its shapes go together; otherwise the copy is detached.

Done in 5g (`src/model/generated.rs`). A record must name exactly its group's shapes in its scope; one that does not
(`model::generated::repair`, run with the reference repairs and by Delete) is dropped, and the set is detached. A record of
a later version or kind is dropped on load and the file still loads. `make_part` keeps ids, so a Part made from a whole set
keeps its record. Copies of a set's shapes are loose today, and a copied text no longer follows its source: carrying a
record to copies (remapped ids) comes with the generator that needs it (5h, 5i). The form values are saved by key
(`Values::saved` and `Values::from_saved`): a missing or refused value takes the default.

A stated departure from the approved shape above: the relief record stores `margin` and no resolution
(`ReliefRecord { v, sources, margin, inputs }`), since `reliefshapes::Params` has no resolution to save.
Its `inputs` fingerprint is written as 16 lower-case hex digits, not a JSON number (a reader that takes numbers for doubles
would change it); the number earlier builds wrote still reads. A reference to an id that two shapes of a loaded file share is
dropped before `ids::normalize` renumbers them (`model::generated::drop_ambiguous`), so it is never kept on the first.
`break_into_shapes`, `make_unique` and Duplicate give the shapes new ids, so their result has no record (pinned in
`src/model/generated/tests/detach.rs`); a Part edit session keeps ids and so keeps the record until a member is added or removed.

### Box (5h)

The Box tool's commit writes the record. Thickness (O2) and explicit edits regenerate: `box_panels` with the saved settings
and the stock's thickness, each plate placed in its own current frame (found as in 5e, so plates moved or turned one by one
stay where the person put them), members replaced in place when the panel count is unchanged, plates added or removed (with
their tabs) when the dividers changed, the outside cut's depth set to `t + CUT_BELOW`. A plate edited by hand is detached from
the box with the note of O4; the rest of the box follows. The Box tool opens on a selected box with its settings ("Edit
box"), and its OK is the explicit regeneration.

Done in 5h (`src/generators/boxes.rs`, `commands::regen::{selected_box, edit_box}`, the tool host's `reopen` adapter).
Three additions to the record and the form: the record also saves the thickness the box was made for (`t`) and the relief
cutter's diameter (`dia`), since the plate as it was made is what each plate is found against; the form gained "Follow the
stock's thickness" (O2's "keep as made", saved with the other values). New plates (more dividers) go in a row to the right
of the box. Not done: copies of a box's plates are loose shapes (the record stays with the original); the "Create the
outside cut" box does nothing on an edit (the box keeps the cut it has, or has none); there is no ghost while editing.

### Text (5i)

- **Edit text (D2):** a `text` generator in explicit mode over groups with `TextSpec`. Its parameters are the Text tool's
  form; it lays the letters with the font from `Assets`, fits them to the group's current placement (`fit_affine`, as
  `relay_group` does), keeps ids when the letter count is unchanged, else replaces the letters and drops their tabs (today's
  rule). The GUI's Text tool calls `commands::regen::regenerate` instead of laying the letters itself; `place_text` stays for
  new texts.
- **Along a path (D3):** a `Flow::Shape` text with `path_src` reads `Shape(path_src)` and follows it automatically: the
  letters are laid straight and bent along the source as it is now (`along_shape`), with `path` updated. A source that is
  gone detaches the text (it keeps its letters and its copied path). In a Part, both are Part-scoped (5f).

Done in 5i (`src/generators/text.rs`, `text::shape_path`, `commands::follow`). Following a shape needs the edit commands
to run the generators, which until then only the stock commands and explicit runs did: every command that builds its batch
on a working copy, and those that build it from the project (`edit_shapes`, translate, drag), now stage the edit and let the
sets that read a shape, a group, an operation or the stock's size follow in the same step (`generators::follow_ordinary_edit`;
the thickness stays the stock commands'). An ordinary edit is never refused by a generator: if the coordinator refuses, the
edit applies and the sets keep their shapes. Fonts: the bundled Inter faces are always there, and the app gives the core a
resolver for the computer's fonts (`set_font_resolver`, a font found is kept), so no registration step is needed.
Departure: the Text window's Edit text still writes through `place_text`; it edits the place and turn as well, which the
generator's settings (`FIELDS`: the words and the font) do not carry. Edit text through the registry
(`commands::regen::regenerate` with those settings) gives what `relay_group` gives, and is tested; moving the window onto it
waits for a form that can hold a placement. Copies of a text still do not follow the original's source.

### Relief from shapes (5j)

The relief window's Build writes the record; Edit opens it with the saved settings and Rebuild is the explicit
regeneration, staged off the GUI thread (`plan_edit`/`commit_plan`), cancelled by a newer request, committed only at its
revision. `stale` compares the saved fingerprint with the sources; the relief's card and the operation that carves it show "out of
date", and export refuses while an operation carves an out-of-date relief (a new export check, reviewed and tested on its own,
as the editing plan requires) until it is rebuilt or kept as it is ("keep as built" clears the fingerprint check by rewriting
it).

Done in 5j (`src/generators/relief.rs`; `commands::regen::{build_relief, rebuild_relief, plan_relief_rebuild,
keep_relief_as_built, shapes_relief}`; `why::relief_out_of_date`, checked by the app's Export and by `patio-gcode`). The
window gives every source one height, profile and edge, so a rebuild's settings (`relief::FIELDS`) do too, and Edit shows
the first source's. Changes found while building it: removing the relief or putting another height map in its place
(`commands::set_relief`) drops the recipe, so it never rebuilds over an imported model; a deleted source detaches the relief
(5g's repair). Departure: "out of date" shows on the relief's card, not on the operation that carves it (the operation card
is `opsettings` territory, outside this sprint); the export refusal names the card.
## Increments

Each is one PR, in order (5g before 5h–5j; 5e and 5f can run in parallel: disjoint files).

| Step | Needs | Files | Acceptance |
|---|---|---|---|
| 5e finger frame and detach note | Ext 5d | `src/generators/fingers.rs`, `src/joints.rs` (`refit`), `tests/regen.rs`, GUI note text | turns, mirrors and round trips in `tests/regen.rs`; the 5b equivalence for unturned sets; detach note; goldens unchanged |
| 5f coordinator contract | Ext 5d | `src/generators*`, `src/commands/regen.rs`, `gui/src/text.rs` (font registration only) | Part-scoped sets (fingers in Parts per O1, every instance follows), owned operation and relief edits, invalid edits refused, parameters validated, missing font is `Unfit`; existing tests unchanged |
| 5g provenance record | 5f | `src/model.rs` (new optional fields), `src/ids.rs` (remapping), copy/Part commands, `tests/arch_persistence.rs` round trips | old projects load and save byte-identical; records round-trip; remapping on copy, duplicate, arrays and Parts; a dropped reference detaches |
| 5h box | 5g | `src/generators/boxes.rs`, `src/tools/boxes.rs`, `gui/src/toolhost` (Edit box) | thickness follows with ids kept and cut depth `t + 0.2`; per-plate frames; dividers changed; hand-edited plate detached; one undo step; Box tool reopens with its settings |
| 5i text | 5f, 5g | `src/generators/text.rs`, `gui/src/text.rs` | Edit text through the registry gives what `place_text` gave; along a path follows its source in the drawing and in a Part; source gone detaches; missing font keeps the letters |
| 5j relief | 5f, 5g | `src/generators/relief.rs`, `src/reliefshapes.rs`, relief window, an export check | Rebuild staged, cancelled and stale-refused; out-of-date relief marked and export refused until rebuilt or kept |

Rollback: each increment is behind its own registry entry; removing the entry (and, for 5g, leaving the optional fields
unread) returns to today's behaviour without touching saved projects.

Work contract for each step: `Target: main`, `Plan: docs/plans/generators.md#increments`, `Verify: shared contract` (5f, 5g)
or `integration` (5h–5j, which change the GUI), `Acceptance` as in the table.
