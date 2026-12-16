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

## Waiting for the maintainer

- D1–D4 above (5c).
