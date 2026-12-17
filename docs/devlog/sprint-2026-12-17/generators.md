# Sprint 2026-12-17: dependency-driven generators (Ext 5)

An unattended sprint through phase 5 of the [editing plan](../../plans/editing.md#phase-5--dependency-driven-generators-l):
5a, 5b, 5c and 5d, in that order, one stacked pull request per step (each based on the previous step's branch, the first on
`main`). Nothing is merged by the sprint. Design: [dependency-driven generators](../../plans/editing.md#dependency-driven-generators);
ownership and acceptance: the Ext 4–6 row of [owners and order](../../plans/model.md#owners-and-order).

Out of scope throughout: `src/opsettings.rs`, `src/toolpath/` and `src/persistence/` (other sprints), goldens, `tests/data/tx35/`
and plan proposals pending approval.

## Gates for every step

Before each pull request: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`,
`cargo nextest run --locked --workspace --no-fail-fast`, and the phase gate: goldens unchanged, no generator mutation from idle
frame callbacks (GUI lint `generators_run_only_inside_commands`: the GUI, `src/document/` and the history never name the
generator module), undo and redo without recomputation (run counters in the tests).

## Steps

### 5a Registry, dependency index, order, coordinator (#161)

`generators` (registry, typed `Dependency`, `DependencyIndex`, the all-or-nothing coordinator `follow` with `Limits` and a rollback
log) and `commands::regen` (an edit and what followed it as one step or gesture frame; `regenerate` for explicit sets;
`plan_edit`/`commit_plan`, refused when the edit version moved on). `REGISTRY` was empty. Gates passed on `8642822`.

### 5b Finger refit (#164)

`generators::fingers` replaces `commands::generate::refit_fingers`; the stock commands (`set_stock`, the stock card) run the
coordinator through `commands::project::stock_following`. The removed function is kept verbatim in the tests as the reference:
identical data and notes for unchanged, thinner, thicker and unfit stock. Gates passed on `a161d23`.

### 5c Box, text, text-along-path, relief: stopped, waiting for maintainer decisions

Nothing in 5c can be registered without new persisted provenance (or, for text, a parameter channel), which the plan reserves
for an approved persisted contract with its own format review. No code changed in this step; the decisions below are open.
5d does not depend on them: it tests the contract with the finger generator and the coordinator's test generators.

What each candidate keeps in a project today, and what following its dependencies would need:

| Generator | Saved today | Missing for a registered generator | Decision asked |
|---|---|---|---|
| Box (`tools::boxes`) | Plain plates: no `FingerSpec`, no box settings; the outside cut is an ordinary operation `t + 0.2` deep | The box's settings (`joints::BoxSpec`: sizes, finger, clearance, lid, dividers), which shapes are its plates (and holes), the layout origin, and which operation is its outside cut | D1: save box provenance (for example a `ShapeGroup` field holding the settings, with the plates as its members and the operation's id), or keep Box a one-shot tool |
| Text (`ShapeGroup.text`) | `TextSpec`: content, font name, size, flow and the rest | Nothing for its own shapes, but a text depends on nothing in the project, so only explicit regeneration applies, and that needs the font's bytes (outline fonts are files on the computer; only the single-line fonts are built in) and new content: a parameter channel in `DynGenerator::regenerate` (the plan's `ValidatedParams`) and a font resolver | D2: whether "Edit text" becomes an explicit registered generator, with which parameter contract |
| Text along a path (`Flow::Shape`) | `TextSpec.path`: a copy of the outline as it was when the text was set | The source shape's stable id, its remapping on copy, paste, arrays and Parts, and the stale or detach rule when the source is edited rather than moved | D3: a versioned source reference (for example `TextSpec.path_src`) and its rules |
| Relief from shapes (`reliefshapes`) | `ProjectData.relief`: the height map only | The source shapes and their heights and profiles (an imported model keeps no source at all) | D4: save relief-from-shapes settings and sources, or keep it one-shot |

Found while looking, kept as they are (each is today's behaviour; changing it is new behaviour the plan says to review
separately):

- A box made for one thickness keeps its plates and its outside cut depth after the stock gets thicker: the cut no longer goes
  through and the plates do not come free. Without D1 there is no record linking the operation to the box. A check that warns
  when an operation that cuts plain plates is shallower than the stock would not need D1; it is a new export behaviour to review.

### 5d Generator tests

`tests/regen.rs` (G1) drives the finger generator through the public commands: member ids, order and operations kept, and a
thickness round trip giving the cut shapes back exactly; one step per change, undo restoring stock and fingers together and redo
identical; a hand-edited set detached with its outline kept; a set moved as a whole cut again where it is; an unfit thickness
leaving the shapes and noting it; explicit regeneration (`commands::regen::regenerate`) of one out-of-date set; a manual tab
staying on its plate and a linked offset of a plate following in the same step; a plan staged on another thread refused when
stale, committed as one step at its revision with the synchronous command's result, and a cancelled plan staging nothing. The
unit tests of 5a and 5b keep the registry's contract and the run counters (undo and redo never regenerate).

Found, and pinned as today's behaviour (each is a change to user-visible behaviour, so for the maintainer):

- **A detached set says nothing.** The plan asks for a visible reason when a manual edit detaches a generated set; the finger
  refit has always cleared `fj` silently. A note ("the fingers of these shapes were changed by hand, so they were not cut
  again") would be new text in the stock card's warning line.
- **A set turned as a whole is detached.** `FingerSpec` keeps no frame, and `joints::refit` matches the shapes against fingers
  cut on their bounding box, so after a 90° turn (or a mirror) the next thickness change detaches the set. The plan's
  group-frame fingerprint needs a persisted frame (D3-like provenance on `FingerSpec`).
- **Fingers inside a Part are not cut again.** The generator, like `refit_fingers` before it, reads the drawing's own shapes;
  a Part's definition keeps fingers for the thickness it was made at. Following them means editing Part definitions from the
  coordinator (and deciding how instances report it).

## Decisions received (2026-12-16)

D1 keep the box's settings; D2 text stays editable; D3 keep the text's link to its path, also in linked Parts; D4 a relief
from shapes remembers its settings and can be reconfigured; D5 a set turned or mirrored as a whole must not be detached. The
maintainer also asked for a plan to detect finger joints and slots and make their design adjustable, as slotfit does. Both are
planned: [generators that remember their settings](../../plans/generators.md) (Ext 5e–5j, with the open defaults O1–O4 and
the wire format still to approve) and [joint detection and re-fitting](../../plans/fit-joints.md) (decisions S1–S5).

Later the same day: the saved-record format and the defaults O1–O4 and S1–S5 were approved; the detection is named "Fit
joints" in the app and `fit_joints` in the code, and slotfit (the maintainer's own code) is ported without a licence entry.

## Steps after the decisions

### 5e Finger frame and detach note

`joints::refit` first tries today's check (upright set, point by point, 3 µm); when that fails, `joints/frame.rs` estimates
the turn from the long edges, tries the eight square symmetries on it, and fits the exact frame and the rectangle's size by
least squares over every point. A set turned by any angle or mirrored refits in place; back at the old thickness it is within
1 µm of where it was (tested ≤ 2 µm over 72 placements, and over eight thickness changes in a row). Each new shape keeps its
layer (a refit used to drop it), its direction and its start corner. A detached set now says "The fingers of N shapes were
changed by hand and were not cut again"; `Regenerated::note` joins distinct findings, so an unfit set and a detached one are
both said. The pinned "turned one is detached" test became the turn and mirror tests.

### 5f Coordinator contract

Sets live in the drawing or in a Part (`SetScope`, part of `InstanceKey`); a Part's plan is applied to its definition, so
every instance follows, and a refused edit puts the Part back too. Fingers in Parts now follow the thickness (O1; the pinned
test became the follow test). Plans may replace owned operations, the set's own group and an owned relief, nothing else
(`CoordError::NotOwned`). `Request` carries settings, refused before anything runs when they do not fit the form
(`CoordError::Params`). `Assets`/`Fonts` and `stale`/`stale_sets` exist with tests; the GUI's font registration waits for
5i, the first reader.

### 5g Saved record

`ShapeGroup.generated` (tagged, versioned `Box`/`ReliefShapes` records) and `TextSpec.path_src`, both optional and skipped
when absent (every checked-in project still saves byte-identical). Unknown kinds and later versions are dropped on load.
`model::generated::repair` drops a record that no longer names exactly its group's shapes, a gone outside cut and a gone
text source; Delete does the same in its typed changes. Copies are loose (carrying records to copies waits for 5h/5i).
`Values::saved`/`from_saved` save a form by key.

### 5h Box generator

The Box tool writes a `Box` record on a new group of its plates (`PlanEdit::Record`). The `box` generator makes the box
again for a new thickness (unless "Follow the stock's thickness" is off) or for new settings ("Edit box": the Box window
opened on a selected box, OK runs `commands::regen::edit_box`). Each plate is found against the plate as it was made
(`joints::frame::locate`, so the record also keeps `t` and the relief `dia`) and the new one put in its place, ids, operations
and tabs kept; extra plates go, new ones are added to the right; a hand-edited plate leaves the box with a note; the outside
cut's depth follows. Copies of plates stay loose; no ghost while editing.

### 5i Text generator

The `text` generator sets a text along a shape again when the shape it names (`path_src`, now saved by the Text tool when
the shape is picked) moves or changes, in the drawing or in a Part; Edit text by words and font runs through the registry
and equals `relay_group`. For that, ordinary edit commands now follow their edit (`commands::follow`; the stock thickness
stays the stock commands'), and a generator never refuses an ordinary edit. Fonts: bundled Inter plus a resolver the app
sets for the computer's fonts. The Text window's Edit text still writes through `place_text` (it edits placement too).

### 5j Relief from shapes

Build saves the recipe (a `ReliefShapes` record on a group of its own); the explicit `relief_shapes` generator rebuilds it
with the saved or new settings. The window opened with nothing selected (or the card's Edit…) edits it; the card shows "out
of date" with Rebuild (staged off the GUI thread, cancelled by a newer one, committed only at its revision) and Keep as is.
Export (app and `patio-gcode`) waits while a relief operation carves an out-of-date relief. Removing or replacing the
relief forgets the recipe. "Out of date" is on the relief's card only, not on the operation card (`opsettings`).

### Fit joints J1 Segments, measures, design thickness

Ported from slotfit into `src/fit_joints/` (by a subagent, reviewed here): segments with canonical ids, parts with holes,
U-pattern and closed-shape measures, clustering, fit pairing and scoring. slotfit's two samples give 3.0 mm with its counts;
PatioCNC boxes at 6, 12 and 18 mm (fingers 2t wide) give t. Keys survive moves, quarter turns and copies. One importer fix:
`dxf::join` keeps a line drawn twice once (the egg-crate sample did not close without it).

### Fit joints J2 Detectors, keys, confidence, mates

Ported into `src/fit_joints/{detect,detect/runs,mates}.rs` (by a subagent, reviewed here). Counts and enabled flags match
slotfit on both samples and on Box tool boxes. Mates use a joint rule (two equal, fully matching sides) instead of slotfit's
unique-pair rule, which mates nothing in the samples; every sample feature is mated. Curved slot mouths and bottoms that
are not half circles are marked not adjustable.

### Fit joints J3 Adjustment

Ported into `src/fit_joints/{adjust,adjust/regen,moves}.rs` (by a subagent, reviewed here). Targets, fits (slotfit's router
presets), anchors, depth offset and per-feature overrides; joints refit as a whole or roll back with the reason. Matches
slotfit within 0.005 mm on the samples and a Box tool box; deviations are in the plan.

### Fit joints J4 Generator and record

`fit_joints` generator, the `fit_joints` record and the commands the tool will call (by a subagent, reviewed here). A
thickness change refits from the drawn design in one undo step with ids kept; 3 → 4 → 3 mm gives the drawing back; whole-set
moves, turns and mirrors keep the set, a hand edit or one member moved alone detaches it with a note; the record round-trips
and a project without one saves byte-identical.

### Fit joints J5 Tool and overlay

"Fit joints…" (Modify menu) and the `joints` overlay (View, on by default), by a subagent, reviewed here; screenshots of the
window and the overlay in both themes looked at. Per-feature choices live in the window's list; clicking a feature in the
drawing and a custom clearance per feature are not done.

## Waiting for the maintainer

- Fit joints: a box with fingers narrower than the stock (the Box tool's default 10 mm fingers at 12 mm stock) reads as a
  10.5 mm design, because slotfit counts a notch deeper than wide as a slot. Ported faithfully; a rule for such boxes (or a
  typed design thickness, which already works) is still open; J2–J4 keep slotfit's rule.
- Fit joints: a fitted set whose parts are moved apart one by one (for nesting) detaches today; locating each part on its
  own, as boxes do, is a follow-up if wanted.
- Fit joints: J2's mate rule goes further than slotfit's (two equal, fully matching sides form a joint), which mates every
  feature of the samples where slotfit mates none.
- Fit joints: the overlay reuses the operation hues for feature kinds (finger edges look like operation 1); a theme set of
  joint colours would avoid the confusion. `settings::When::Own` (a form value the renderer leaves out) is new.
