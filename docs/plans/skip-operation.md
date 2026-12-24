# Skip an operation

Nothing here is implemented. The maintainer asked for this on 16 December 2026 as
[Q1](workspace-layout.md#open-questions) of the workspace work and approved [SD1 to SD7](#decisions) on 23 December 2026, each as
recommended. SK1 starts after the [layers sprint](groups-and-layers.md) (#277) has merged (SD7).

A switch on each operation keeps the operation in the project, with its shapes and settings, and leaves it out of the program.
It stands beside the eye, which only hides an operation in the view and never changes what is cut.

Typical use: one operation of a job went wrong and is cut again by itself; a job is cut in two sittings; an operation is kept
for a variant of the part.

## Scope

- One stored switch per operation, changed by an undoable edit.
- The generator, the split into files and the plug pieces leave a skipped operation out.
- The summary, the program's header, the setup sheet, the times, the checks, the operation's state, the JSON report and the
  comparison of two versions say that it is skipped.
- The switch on the operation's row, in the inspector and for several operations at once; the export review.
- A project format that older versions refuse when an operation is skipped (SD2).

## Exclusions

- **"Already cut".** A skipped operation is treated as not cut: the preview and the checks keep its material (SD6). A mode
  that shows it as cut and checks the later operations against that is not part of this plan.
- **Skipping one tool of an operation** (the clearing mill of a V-carve, the rest tool of a pocket). The switch is for the
  whole operation.
- **A choice at export time** ("export only these operations") that is not saved in the project, and a CLI flag that
  overrides the switch. Splitting the program per operation or per tool already exists (`split.rs`).
- A dependency model between operations (see [what depends on a skipped operation](#what-depends-on-a-skipped-operation)).
- Skipping a shape of an operation. Skipping a Part instance exists (`PartInstance.skip`) and does not change.

## Where the code stands

Checked against `main` at `29a40fe`.

| Fact | Where |
|---|---|
| The eye is a list of operation ids, saved with the project. It is view state: no undo step, not in the history. The G-code keeps those operations | `ProjectData.hidden_ops`, `Document::set_hidden_ops`, `history.rs` |
| In the app `sim.skip`, `style.skip` and `snap.skip` mean "hidden in the view" or "left out of a snap". They are not this switch | `gui/src/view3d.rs`, `gui/src/app/edit.rs` |
| Skipping exists per Part instance. The cutting view drops the shapes of a skipped instance | `PartInstance.skip`, `expand::for_cutting` |
| An operation is named by its place in the list everywhere after generation: moves, times, findings, stale operations | `Move::op`, `Output::timing`, `checks::Finding::op`, `stale::stale_ops` |
| An operation with nothing to cut writes nothing and keeps its number. A split program relies on it: each file is generated from a copy in which the other operations have no shapes | `Em::end_op`, `split::generate_files_with`, `pieces::split` |
| "Does this operation write anything" is asked in several places, each with its own code | `summary::runs`, `split::groups`, `opstate::all_skipped`, the shape count of the setup sheet |
| A strategy reads only its own `OpInput`. No operation's toolpath is made from another operation's result | [CAM contracts](../architecture/cam.md#code-layout) |
| Rest machining is a second tool inside one operation (a pocket's rest tool, a relief's detail tool, a V-carve's clearing mill) | `OpParams.rest`, `role::ToolRoles`, `strategy/pocket.rs` |
| What one operation leaves for another is known only to the checks: the order checks, the Chamfer's reach, and the simulation that finds rapids through material, a rubbing shank and clamps | `checks/sequence.rs`, `checks::contacts` |
| Tool numbers come from the rack, the tool, or the order of first use in the program | `toolnum::resolve`, end of `pipeline::finish_program` |
| A save keeps every tool an operation names, whether it cuts or not | `persistence::project_for_save` |
| A preset leaves out what belongs to one operation (manual tabs, piece, pause, layers) and keeps the operation's own when it is applied again | `op_presets.rs` |
| The loader ignores keys it does not know and refuses a file whose `v` is above `CURRENT_VERSION` (3 on `main`). Format 4 is nested groups ([G11](groups-and-layers.md#approved-decisions), on the sprint branch), format 5 is claimed by the curves plan in #300 | `persistence/mod.rs`, `model::native::format_version` |
| The time of an operation is the sum of its moves, so an operation without moves shows 0:00 | `Output::timing`, `gui/src/exportui.rs` `review` |

## Design

### The contract

1. **A skipped operation is not in the program.** No move, no tool change, no spindle or pause event, no comment of its own.
   Its pause after the operation is not written either.
2. **It keeps its place and its number** (SD3). Operation 3 stays "Operation 3" in the program's comments, the messages,
   the setup sheet and the list, as in a split program today.
3. **The program is the one the project would make without it.** For every project and every operation `k`: the events of the
   program with `k` skipped equal the events of the program with `k` deleted, once the operation numbers after `k` are
   shifted back. The final text differs only by the operation numbers in its comments and by the
   [Skipped row](#what-the-outputs-say) of the header. This is the test oracle; it does not depend on the code that
   implements the switch.
4. **Everything job-wide follows from that.** Tool numbers by first use, the first tool, the files of a split, the plug
   pieces, the job accuracy rules and the notes about held tools count only the operations that run.
5. **It cannot stop the program.** A refusal that belongs to an operation (a tool that is missing or too wide, a curve too
   fine, a V-carve that cannot clear a clamp) is not raised for a skipped one. The checks on damaged numbers
   (`toolpath::sanity`) still read every operation: they are about the file, not the cut.
6. **Nothing is left to cut: no program.** When every operation that could cut is skipped, generation refuses with a text
   that says so, instead of today's "No toolpath: attach closed shapes…".
7. **Switching it back gives the old program**, byte for byte, and the saved file is the one from before the skip.
8. The independent read-back runs on the final text as always. It needs no change and gets none.

### One answer to "does it run"

Core gets one function that answers whether an operation writes anything: not skipped, and with something to cut (shapes, or
the model for a relief or a photo). `summary::runs`, `split::groups`, `pieces::split`, the setup sheet and the generator use it
instead of their own tests. The generator passes over a skipped operation before it resolves geometry, so nothing is prepared
and nothing enters the cache. The switch is not part of the prepare key or the plan key: an operation that is switched back
finds its prepared geometry if the cache still holds it.

The operation stays in the list of the cutting view, so every index (`Move::op`, the times, the findings) keeps its meaning.

### The stored switch (SD1, SD2)

`skip`, a flag among the operation's own values in `p`, beside `air`. It is written only when set, so a project without a
skipped operation is saved byte for byte as before.

- **An edit, unlike the eye.** It changes the program, so it is an undoable step ("Skip operation", "Cut operation again"),
  marks the project as changed and shows in the history and in the comparison of two versions (`changes.rs`).
- **The eye keeps its own state.** `hidden_ops` is not touched. A skipped operation has no toolpath to hide.
- **Copies.** Duplicate keeps the switch, so duplicating never adds cutting. A new operation, of any kind, is never skipped
  ([M13](model.md#maintainer-decisions) inherits shared settings only). Changing the kind keeps it. A preset never carries it
  and applying one keeps the operation's own, like the pause. A generator that makes its operation again keeps it.
- **Air cut** is independent: a skipped air cut is skipped.
- **Tools.** A tool only a skipped operation uses stays in the saved file and counts as used in the tool list.

**Older versions.** A build without this plan ignores the key: it would cut the operation and drop the key at the next save.
That is a program with more cutting than the project says, so such builds must refuse the file (SD2): a file with
at least one skipped operation is written in a newer format, by every writer of a project file. A file without one keeps
the lowest version that holds it, as [M14](model.md#maintainer-decisions) and G11 say. A file that has `skip` set but states an
older format was not written by PatioCNC and is refused on load, like nested groups below format 4.

The number is the next free one when SK1 merges: 6 as the plans stand (4 is G11, 5 is the curves plan). Formats are one rising
number, so a build that reads the skip format reads every earlier one, and SK1 merges after the increments that own the lower
numbers or takes the lower number itself; the plan that merges second corrects its number.

### What the outputs say

| Output | With a skipped operation |
|---|---|
| **"What this will do"** (the export review's box, and the comments at the top of the program) | A row *Skipped*: "Operation 2 is skipped: it is not in this program." (plural form for several). Highlighted like the *Air cut* row. Not in the file of a plug piece, like that row |
| **Export review list** | The operation keeps its line, with "skipped" in place of the time. The count reads "Operations: 3, 1 skipped" |
| **Export** | No extra question and no acknowledgement. Refused when nothing is left to cut |
| **Files of a split** | No file for a skipped operation. Operations with the same tool on both sides of it share a file, as they would without it |
| **Plug piece** | A skipped plug on its own piece writes no piece file |
| **Setup sheet** | The operation keeps its row and number, marked "skipped: not in this program", with no time. The tool table and its "used by" list come from the program, so they leave it out. *Before you start* lists the Skipped row |
| **Time** | The row and the inspector show the word, never 0:00, and show it at once (it is read from the project, not from a toolpath). Totals and the file list are the program's |
| **Operation state** ([table](workspace-layout.md#operation-states)) | A new state *Skipped*, first in the order: a skipped operation is never Updating, in Error or Nothing to cut. Shown with a sign and the word |
| **Stale** | Switching an operation back makes it Updating until its toolpath is there. `stale::stale_ops` reads the switch beside the fingerprints |
| **2D and 3D view** | No toolpath, no material removed. Its shapes stay drawn |
| **JSON report** (`patio-gcode inspect`, `validate`) | `skipped` on each operation; the finding of SD5 with its code. Fields are only added ([reference](../reference/cli-json.md)) |
| **CLI generation** | Follows the project. No flag |
| **Comparison and history** | "Operation 2: skipped" and "cut again" |

### Checks (SD5)

- A skipped operation gets no finding of its own, in Design or from the toolpath: no "Operations without shapes", no open
  shapes, no settings advice. They return when it runs again.
- One finding for information, in the drawing stage, names the skipped operations: "Operation 2 (Pocket) is skipped: it is not
  in the program." It is information like "Shapes without an operation", not a warning, and reaches the Checks list and
  `validate`.
- "Shapes without an operation" does not change: a shape whose operations are all skipped has an operation.
- "Parts that are not cut" (skipped instances) does not change.

### Cutting order

The order is the list's, minus the skipped operations. The order checks read only operations that run:

- **Part cut loose**, **Cut in a loose part**: a skipped profile frees nothing, and a skipped operation is never the one that
  cuts in a loose part.
- **Chamfer out of order**: a skipped profile or clearing operation is not counted as before or after the Chamfer.
- **Cuts into another part** (*Tool cuts past the design*) keeps reading the outline of every Profile outside, skipped or not: a
  skipped part is still in the stock (SD6) and is cut later, so an operation that cuts into it is still reported. The
  operation named is the one that cuts.
- Skipping the first operation of a tool moves the tool change, and with first-use numbers the tool numbers, exactly as
  deleting it would. The review and the setup sheet show the program's numbers.

### What depends on a skipped operation

- **Rest machining** is inside one operation, so it is skipped with it. No operation's rest pass is made from another
  operation.
- **Chamfer reach** is the one check that asks what another operation cleared. A skipped operation clears nothing. When the
  operation that would clear the side is skipped, the finding says so: "… Operation 2 would clear it, but it is skipped."
- **The simulation checks** (a rapid through material, a rubbing shank) run on the program as written, so the material of a
  skipped operation is still there for the operations after it (SD6). A finishing pass after a skipped roughing operation is
  therefore checked against uncut stock, which is right when the roughing was never cut and a false alarm when it was cut in an
  earlier sitting.
- **What the checks cannot see**: an operation that needs another one's result without the simulation noticing (a small
  cutter that only clears corners after a large one; a V-bit that finishes a wall a flat mill opened, taking a full-width cut
  instead). PatioCNC has no model of this today, with or without a skip. The Skipped row and the information finding are what
  the person gets; this plan adds no general warning, because it would fire on every ordinary two-sitting job.

### The app

- **Row** ([Operations](workspace-layout.md#operations)): a toggle beside the eye, in the room the row leaves for it. A skipped
  row is muted, shows the state's sign and the word, and no time. The eye is greyed out with its reason (`why` in core).
- **Inspector**: the state in the header, and the same toggle. The settings stay editable.
- **Several operations**: the action applies to all selected rows.
- **Actions**: "Skip operation" and "Cut operation again" in `ACTIONS`, so the row menu, the palette and the menus share them.
- **Under the list**: the count says how many are skipped; the total time is the program's.
- Texts through `tr`; the state's sign from the theme; a picture of the row in both states (`scripts/shot.sh`).

## Decisions

Approved by the maintainer on 23 December 2026, each as recommended:

| | Decision | Why, and what was rejected |
|---|---|---|
| SD1 | **The switch is a flag `skip` in the operation's values**, beside `air`, written only when set | A project without a skip is saved as before. Rejected: a field on the operation beside its name (about 268 struct literals to edit, most in tests); a project list like `hidden_ops` (a second list of ids to repair) |
| SD2 | **An older version refuses the file.** A file with a skipped operation is written in a newer format (6 as the plans stand); other files are written as before | Rejected: no new format, so that an older version opens the file, cuts the skipped operation and drops the switch when it saves |
| SD3 | **A skipped operation keeps its number.** The program says "Operation 1", "Operation 3" | The comments agree with the list and the setup sheet, as in a split program. Rejected: renumbering the program |
| SD4 | **The export says it and asks nothing.** A highlighted *Skipped* row in "What this will do", also written at the top of the program and on the setup sheet. No program when nothing is left to cut | The person at the machine reads it in the file. Rejected: a confirmation at every export; nothing in the file |
| SD5 | **The checks inform, they do not warn.** No finding about the skipped operation itself; one information line names the skipped operations; the Chamfer reach finding names a skipped clearing operation | Rejected: a warning for every skipped operation, and a warning for every later operation whose shapes overlap a skipped one, which would fire on every two-sitting job |
| SD6 | **The material of a skipped operation is still there**, in the preview and the simulation checks. "Already cut" is [left out](#exclusions) | The checks describe the program as written. Rejected: a choice per skipped operation between "not cut" and "already cut" (a second stored value, and a preview that removes material the program does not cut) |
| SD7 | **SK1 starts after the layers sprint (#277) has merged**, in turn with the [drill head](drill-head.md#increments) (DH1, DH2), which edits the same files | Starting earlier means conflicts in `model.rs`, `summary.rs` and `checks.rs`, and the format number would move |

For SD2 the maintainer's statement of the same day on the curves plan holds here too: a newer format is no obstacle,
because no real projects exist yet.

## Increments

Serial, in this order. Serial files: `src/model.rs`, `src/toolpath/pipeline.rs`, `src/summary.rs`, `src/checks.rs`,
`src/setupsheet.rs`; the drill head's DH1 and DH2 edit four of them, so one of the two plans holds them at a time.

On 23 December 2026 `toolpath/pipeline.rs` had 39 575 bytes and `checks.rs` 39 054, against the 40 000 of `check-sizes.py`.
Split one in a commit of its own when the step does not fit ([structure plan](structure.md)).

| Step | What | Depends on |
|---|---|---|
| SK1 | The stored switch, its format, the edit; the generator, the split and the pieces leave a skipped operation out | #277 merged |
| SK2 | What the outputs and the checks say | SK1 |
| SK3 | The app: row, inspector, actions, export review, translations, user documentation | SK2 |

No app control sets the switch before SK3. SK1 alone is safe: the flag never exists on `main` without the generator reading it.

### SK1: the switch and the program

```text
Base:        <origin/main SHA, with #277 merged>
Scope:       OpParams.skip and its wire key; the skip format in format_version and CURRENT_VERSION, with the refusal of a skip below it; the command that sets it for a list of operations (one undo step); presets, duplicate, new operation and kind change as the plan says; one core function for "does this operation write anything", used by the generator, summary::runs (the only change to summary.rs), split::groups and pieces::split; the M14 row of the model plan; the refusal when nothing is left to cut. No change to what is shown or checked, no app control.
Owns:        src/model.rs, src/model/native.rs, src/persistence/mod.rs, src/shapes/ops.rs, src/op_presets.rs, src/commands/project.rs, src/toolpath/pipeline.rs, src/toolpath/input.rs, src/toolpath/accuracy.rs, src/split.rs, src/pieces.rs, src/summary.rs, docs/legacy.md, docs/plans/model.md, tests/arch_persistence/, tests/skip_operation.rs, tests/main.rs
Depends on:  #277 merged
Plan:        docs/plans/skip-operation.md#sk1-the-switch-and-the-program
Acceptance:  for every golden project with two or more operations and every operation k, the events with k skipped equal the events with k deleted after renumbering (contract 3), for one file, per tool and per operation, and for the plug pieces; a relief and a photo are covered; skip then cut again gives the first program and the first saved file byte for byte; cold, warm and PATIOCNC_NO_CACHE=1 agree; a skipped operation with a missing tool does not stop the program; all skipped is refused with its own text; a file with a skip is written in the new format and refused by a loader held to the old number; a skip in a file of an older format is refused; a file without a skip is saved byte for byte as before; undo and redo restore the switch; a preset and a new operation never carry it; golden drift: none
Verify:      shared contract
Evidence:
```

### SK2: what the outputs and the checks say

```text
Base:        <origin/main SHA after SK1>
Scope:       The Skipped row of the summary and the header; the setup sheet; OpState::Skipped and stale_ops; the information finding and its code; the order checks and the Chamfer reach wording; held-tool notes (held_tool_notes in input.rs); the JSON report's field; the comparison labels; the operation states table of the workspace layout page. No app control.
Owns:        src/summary.rs, src/setupsheet.rs, src/opstate.rs, src/stale.rs, src/checks.rs, src/checks/sequence.rs, src/checks/tests.rs, src/toolpath/input.rs, src/inspect.rs, src/changes.rs, docs/reference/cli-json.md, docs/plans/workspace-layout.md, tests/skip_operation.rs, tests/golden/
Depends on:  SK1
Plan:        docs/plans/skip-operation.md#sk2-what-the-outputs-and-the-checks-say
Acceptance:  each row of "What the outputs say" that is not the app's has a test that fails without it; the header of a program with a skipped operation names it and the header of a plug piece does not; a project without a skipped operation gets no new row, finding or JSON difference beyond the added field; a skipped profile raises no cut-loose finding and frees nothing for the loose-order check; a Chamfer whose clearing operation is skipped gets the reach finding that names it; no finding has a skipped operation as its subject; the state is Skipped before any toolpath exists; golden drift: none (no golden project has a skipped operation), one new golden case with a skipped operation, explained in the commit
Verify:      shared contract
Evidence:
```

### SK3: the app

```text
Base:        <origin/main SHA after SK2>
Scope:       The toggle on the row and in the inspector, the muted row with its sign and word, the actions and the multi-selection, the count under the list, the export review's lines and count, the greyed eye with its reason, the texts and translations, the user documentation, Q1 closed in the workspace layout page. No core rule: anything that decides goes back to core with a test.
Owns:        gui/src/panels/project/navigator/, gui/src/panels/project/inspector.rs, gui/src/panels/opstate.rs, gui/src/app/actions.rs, gui/src/multiopui.rs, gui/src/exportui.rs, gui/src/timeui.rs, src/why.rs, locales/, docs/features/operations.md, docs/features/preview.md, docs/features/interface.md, CHANGELOG.md, docs/plans/workspace-layout.md
Depends on:  SK2; overlap with the open workspace package for the Operations list, if one is claimed then
Plan:        docs/plans/skip-operation.md#sk3-the-app
Acceptance:  a GUI test toggles the switch on a row, sees one undo step, the state word and no time, and exports a program without the operation; several rows toggle in one step; the review's count and lines match core; the width proof of the inspector still holds; pictures of the row in both states and of the review, in light and dark; the source lints pass (texts, theme, greyed-out reasons)
Verify:      leaf (GUI); the full gate if a source lint, opkind or another shared contract changes
Evidence:
```

## Risks

- **A forgotten skip.** The part comes off the machine with an operation missing. The muted row, the count under the list,
  the review and the header of the file say it; nothing stops the export (SD4).
- **A cut that needs the skipped one.** See [what the checks cannot see](#what-depends-on-a-skipped-operation). Accepted
  under SD5 and SD6.
- **A build between SK1 and SK3.** It honours a switch that only a hand-edited or newer file can set, and shows the operation
  as an ordinary row with no time until SK2. Keep the three steps close together; a release is cut before SK1 or after SK3.
- **Format numbers.** Three plans raise the format. A wrong order writes a number that another build reads as its own
  feature. The rule in [the stored switch](#the-stored-switch-sd1-sd2) and the M14 row hold it; SK1's refusal tests name the
  number.
- **Reverting.** Reverting SK3 hides the switch and keeps the behaviour. Reverting SK1 makes the build refuse files with a
  skipped operation, which is the safe direction; it must not go back to a build that ignores the key.
- **Machine validation.** None of this is checked on a machine. A program without an operation is still a program the
  simulation and the read-back accept; that is not evidence that the remaining cuts are safe on uncut stock.
