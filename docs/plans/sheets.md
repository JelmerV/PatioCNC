# Several sheets in one project

**MS1 to MS6, NS1 and NS2 are implemented**: the core has sheets, each with its own program, checks, setup page and files, an inlay's plug can go on one, and the
tools and generated sets read the sheet they lie on. In Design sheets are added, arranged, named and removed, and parts move between them; the active sheet decides what the 3D view, the replay, the G-code and the summary show, and an export writes the ticked sheets. *Nest on the stock* fills one sheet, all sheets, or adds as many as the parts need; a sheet can be locked for it.
NS3 waits for a measured need; the table in `tests/sheet_tools.rs` names what still reads the first sheet. The maintainer asked for this plan on 23 December 2026: whole projects over several sheets, in the way
OrcaSlicer has several build plates, without getting in the way of a simple job, and as the base for nesting over sheets.
The maintainer approved [MSD1 to MSD9](#decisions) the same day, each as recommended.

A project gets a list of sheets that lie side by side in the one drawing. **A shape is cut from the sheet it lies on.** Each
sheet has its own size, thickness, material, zero and program. Operations stay one list for the whole job: they follow the
shapes, whatever sheet those are on.

## What exists and what is missing

The inlay already does most of the work. A plug can have a blank of its own (`OpParams::piece`), and `pieces::split` turns the project
into one ordinary project per blank, each generated, checked, replayed and exported by the ordinary code. Sheets make that
the general case.

| Today | With sheets |
|---|---|
| A second stock belongs to one plug operation and holds only that plug | A sheet belongs to the project and holds anything |
| Only `split.rs`' main job can be split per tool; a blank is always one file | Every sheet can |
| Every new blank starts at the same place, 10 mm right of the stock (`pieces::default_piece`), so two of them overlap in the drawing | Sheets never overlap |
| Boxes, finger joints, Fit joints, Surface and Align read the one `stock` | They read the sheet they work on |
| *Nest on the stock* fills one stock; what does not fit stays, or goes beside the stock | It goes on to the next sheet |
| Preview and the G-code tab each have a *Main / Plug piece* switch | One active sheet, chosen in one place |

**What other programs do.** Vectric's programs tie a toolpath to the sheet it was made on ([Toolpath Tree](https://docs.vectric.com/docs/V12.5/Aspire/ENU/Help/form/toolpath-list/index.html)),
and its forum answers the repeated work with [a gadget that applies a template to all sheets](https://forum.vectric.com/viewtopic.php?p=169379). PatioCNC avoids that because an operation
is linked to shapes and layers. Fusion's Arrange [makes as many sheets as the parts need](https://help.autodesk.com/cloudhelp/ENU/Fusion-CAM/files/MFG-ARRANGE-AND-ADVANCED-ARRANGE.htm),
which is the model for [nesting](#6-nesting-over-sheets).

## Scope

- Sheets in the project: add, duplicate, rename, resize, remove; move parts between them.
- One program, check run, replay, setup page and set of files per sheet.
- The plug's blank becomes a sheet; `PlugPiece` goes.
- Tools that read the stock read the right sheet.
- *Nest on sheets*: fill the sheets there are, and add sheets when needed.

## Exclusions

- **Settings of an operation per sheet.** *Cut through* already follows each sheet's thickness. For another depth or feed, use another operation.
- **Two sheets on the table at once** (a program over G54 and G55). Each sheet is mounted in turn and is a program of its own.
- **Both sides of a sheet.** Stays with [double-sided work](product.md#deferred-interaction-and-design-ideas); a sheet leaves room for it.
- Irregular offcuts ([a separate proposal](sheet-outlines.md)), a stock inventory, costs, common-line cutting, "cut this sheet 5 times", reordering sheets.
- A second relief model: the project keeps one, cut on the sheet it lies on.

## How it works for the user

![Three sheets in the Design stage](../images/workspace/sheets-design.svg)

1. **Sheets list**, in the navigator under Job setup: picture, name, size, material, state. A click makes a sheet active, a double-click also zooms to it.
2. **The drawing** shows all sheets in one plane. The active one has the accent outline and carries the zero mark. Its label is a handle for the right-click menu.
3. **Beside the sheets** parts wait. They are not cut, and the drawing, the Checks list and the export say so.
4. **Inspector**: with nothing selected, Job setup shows the active sheet, then the machine.
5. **Coordinates** are those of the active sheet, measured from its corner as today.

![One sheet, several sheets, and the export](../images/workspace/sheets-states.svg)

**With one sheet nothing changes** except a quiet *+ Sheet* on the job card. No list, label, menu entry about other sheets, or
extra click. The same project gives the same file and the same G-code. The rest appears with the second sheet and goes with it.

**It is offered where it is needed**, so nobody has to know about it first:

- *Nest*: "3 parts do not fit" offers *Add sheets for them*.
- The finding "Shapes extend beyond the stock" offers *Add a sheet here* when whole parts lie beside the stock.
- *Cut from a separate piece* on a plug makes or picks a sheet.

**One active sheet** drives everything that can show only one thing: the inspector, rulers, position fields, where Paste and new
parts go, the 3D view, the replay and the G-code tab. Selecting a part makes its sheet active. The active sheet is view state: it is
not in the undo history and never changes what is cut.

| Task | Steps |
|---|---|
| Another board | *+ Sheet* copies the active sheet's size, material and zero, empty, beside the last one |
| Move a part | Drag it, or right-click → *Move to sheet ▸*, which keeps its place relative to the sheet's corner |
| Same layout again | *Duplicate sheet*: with linked copies of its groups, so a correction reaches both |
| Look at one sheet | Click it; in Preview the list is the switcher and *Job summary* totals all sheets |
| Operations | One list. An operation with nothing on the active sheet is dimmed: "Not on this sheet" |
| Export | The review lists the sheets, all ticked. An unticked sheet is named as not exported |
| Remove a sheet | Its parts stay, beside the sheets, with a message and Undo. Drawing work is never deleted with it |

## Contracts

### 1. The stored sheets

```rust
pub struct ProjectData {
    pub stock: Stock,        // sheet 1, at (0, 0): unchanged
    pub clamps: Vec<Clamp>,  // sheet 1's: unchanged
    pub sheets: Vec<Sheet>,  // sheets 2 and up; not written when empty
}
pub struct Sheet {
    pub id: ObjectId,                // the one id space of shapes and groups
    pub x: f64, pub y: f64,          // lower-left corner in the drawing, whole mm
    pub stock: Stock,                // gains an optional `name`
    pub clamps: Option<Vec<Clamp>>,  // from the sheet's corner; absent = the same as sheet 1
}
```

- Sheet 1 stays `stock`, so a project with one sheet is saved as before but for the format number. All other code goes through one accessor in a new
  core module `sheets` (`sheets::all`, `sheets::of_shape`, `sheets::thickness_at`); a source test keeps new direct
  readers of `data.stock` out.
- A name is never part of a cache key.
- PatioCNC has one project format, so sheets raised its number (to 7) for every file (an older build would drop the key and cut every shape from
  sheet 1). The approved text said: a newer format only for files with sheets; that ended with decision G21 of [groups and layers](groups-and-layers.md).
- On load: at most 200 sheets, finite sizes and positions, no two overlapping. Anything else is refused.
- **Layout is automatic.** A new sheet goes right of the last in rows of five, clear of every sheet and every drawn shape, at least 50 mm
  away. It can therefore never adopt a shape by accident. When a resized sheet would reach its neighbour, the sheets beyond it move by whole millimetres
  with everything on them, in the same undo step. Sheets are not dragged by hand.
- When sheet 1 is removed, the next sheet takes its place at (0, 0), and the drawing moves with it.

### 2. Which sheet a shape is on

Decided in one core function, on the expanded shapes (`expand::for_cutting`), and never stored:

1. One sheet: everything is on it, wherever it lies. This is today's rule.
2. Several: a shape is on the sheet that covers most of its bounding box (a line or point counts as 1 µm wide). A shape that only
   overhangs one sheet's edge is still on it, and gets today's "beyond the stock" warning.
3. A shape that touches no sheet is **not on a sheet** and is not cut.

Array copies and linked group copies are placed first and decided one by one, so one linked part can be on three sheets.

This is why it is not stored: a stored sheet could disagree with the picture, and every move, paste, array and undo would have to keep it right.

The cost: with the second sheet, a shape beside the stock stops being cut. The command that adds the sheet therefore
names those shapes, and a warning stays in the Checks list, the export review and the setup sheet until they are placed or have no operation.
A shape that lies on two sheets is a warning too.

### 3. One job per sheet

`sheets::jobs` replaces `pieces::split`: one ordinary `ProjectData` per sheet, with its `stock`, its clamps, only its shapes moved to its
corner, and every operation kept in the list so that numbers stay the project's.

**The test that carries this plan:** the program of sheet *k* equals, apart from its name in the header, the program of a one-sheet project that holds just that
sheet's content. It is run over all golden fixtures, placed on sheets 1, 2 and 3. Points in whole µm move by whole millimetres exactly, so their programs must match byte
for byte. Curve shapes are stored as floating point numbers and may differ in the last digit: they are held to 0.001 mm.

- `toolpath/`, `post/` and `patio-verify` do not change. Each program gets the same independent read-back.
- The relief goes to the sheet that covers most of the model.
- "Nothing to cut" for an operation is reported once, when it cuts on no sheet. An empty sheet has no program.
- The cache is keyed by content, so moving a sheet in the drawing prepares nothing again and an edit prepares only the sheet it touches. All
  sheets are generated together and shown when all are ready, so nothing shows an old program beside a new one: an edit on one of 20 sheets took 60 ms
  (name plates) to 270 ms (finger-joint boxes) in a test build, December 2026. Generating the active sheet first was planned and is not needed at that
  speed. Export waits until every sheet is up to date.

### 4. Plugs

A plug on its own blank becomes an ordinary shape on an ordinary sheet. The plug operation keeps only `sheet: Option<ObjectId>`: where the
inlay commands and the linked inlay put the plug. What is cut where follows contract 2 for plugs as well.

- `compat(<next id>)` turns every `piece` into a sheet at load, at the blank's place when that is free, else at the next free place with the plug moved
  along. A blank with *Replaces the main stock* gets that stock's size, zero and clamps; another blank gets today's clamps as its own, seen from its corner.
- The plug's motion stays identical to today's, tested before and after. Its header comment and file name change (MSD6).
- A project where a plug would leave its sheet, or another shape would land on it, is reported at load by name.

### 5. Everything that reads the stock

| Reader | Rule |
|---|---|
| *Cut through*, `cut_thickness`, the depth shown in the form | Each sheet's thickness; the form shows "18 mm, 6 mm" when they differ |
| Box, finger joints, Fit joints, and their follow-up when the thickness changes | The sheet that holds the set, else the active one. A set over sheets of different thickness stays as made, with a note |
| Surface, Align to the stock, Fit to stock, new shapes, Paste | The active sheet |
| Feeds: *Suggest* | The active sheet's material. Information when one operation cuts different materials |
| Checks, simulation, summary, setup sheet, `inspect`, stale operations, times | Per sheet; findings and rows carry the sheet |
| Split per tool or operation | Within each sheet |

Files are `cabinet-sheet-2-shelves.nc`, and with a split `cabinet-sheet-2-shelves-1-6-mm-flat.nc`. A one-sheet project
keeps `cabinet.nc`. The CLI gets `--sheet N`; the JSON report gets the sheets and a sheet on each program.

### 6. Nesting over sheets

*Nest on the stock* becomes *Nest on sheets* when there is more than one sheet or a part does not fit. With one sheet and parts that fit it looks as it does now.

- **What moves together.** A part is an outermost closed outline with everything inside it. An open line goes with
  the outline it runs over, and so does a shape that is worked into a part (a pocket, not an outside profile) and crosses its edge. That comes first, also for a part in a hole of another. An outline that nothing cuts does not hold parts with an outside profile together, and neither does a pocket or an engraving that is worked into several; a note names what is worked into several parts, as it goes with one at most: the one that holds most of it. What lies in a hole that is cut right out is a part of its own. A group with one outline moves whole; a group with several, such as an imported drawing, is nested part by part
  and stays one group, unless *Keep groups together* is ticked. A group with linked copies, or that a live array repeats, always moves whole, and so does one with a tile fill or a linked inlay while parts may turn, as those do not turn with a part. A plug that was put on a sheet stays there, with what is cut around it or in it and every part that shares a pocket or a groove with it.
- **What is in the way.** Clamps and every part on the sheet that is not being nested, as today.
- **Where to.** *This sheet*, *All sheets*, or *All sheets, and add more when needed*. An added sheet copies the active one with its clamps; for parts of another thickness or material it copies the first sheet of those.
- **Material.** A part stays on sheets of the thickness and material it is on now. A part that is on no sheet goes to those of the active sheet.
- **Grain.** *Turning* has a "180°" choice already: half turns only.
- A **locked sheet** is never touched. With one, what a live array repeats stays where it is, as its copies could lie on that sheet or come onto it.
- **Method.** A sheet that takes all that is left gets it. Otherwise each sheet is filled before the next, with as much area of parts as goes on it (one round of `nest::Search`), so large parts are not left for later: the same result every time.
  It runs in the background and can be stopped, as on one sheet today (`nest::Search`, `tools::improve`). The preview shows the new sheets before *Apply*, which is one undo step, with "3 sheets, 74 % used, 2 parts did not fit".
- **Later (NS3).** On one sheet `nest::Search` tries several orders already and goes on from each until it finds little more. Over sheets: keep the one with the fewest sheets, then the largest free rest. Measured against NS1 on fixed sets first.

## Decisions

All nine were approved as recommended by the maintainer on 23 December 2026.

| | Decision | Approved | Rejected |
|---|---|---|---|
| MSD1 | Where the sheets are | **Side by side in one drawing** | A tab per sheet: parts cannot be dragged across, and linked copies are harder to follow |
| MSD2 | What puts a shape on a sheet | **Where it lies**, never stored | A stored sheet per shape: see [contract 2](#2-which-sheet-a-shape-is-on) |
| MSD3 | Parts beside the sheets | **Not cut, with a warning that does not block export.** This holds from two sheets on | Cut with the nearest sheet: a parked part would be cut in the air or into a clamp |
| MSD4 | Operations | **One list for all sheets**; order is per program | A list per sheet: the same settings kept up to date many times |
| MSD5 | The plug's blank | **Becomes a sheet**, converted at load; `PlugPiece` is deleted. The blank then no longer follows a later resize of the main stock | Keep both: two kinds of second stock, each with its own window parts |
| MSD6 | File names and header with several sheets | **`-sheet-N-name` for all of them**, replacing `-plug`. The `plug-piece` golden changes in name and one comment, not in motion | Keep sheet 1 without a suffix: easy to mistake for the whole job |
| MSD7 | Clamps | **The same on every sheet**, from its corner, until a sheet gets its own | Clamps per sheet from the start: set up again for every board |
| MSD8 | Newer file format | **Yes**, only for files with a second sheet | Same format: an older version cuts everything from one board |
| MSD9 | STEP import of several thicknesses ([D4](step-import.md#decisions-for-the-maintainer) allowed one, because a project had one stock) | **Reopen after MS6**: a sheet per thickness in one import | Leave D4 as it is |

## Increments

Before this plan: #277 (groups and layers) is on `main`; MS1 takes its turn after the [skip](skip-operation.md) steps SK1, SK2 and the [drill
head](drill-head.md) steps DH1, DH2: between them they edit `model.rs`, `pieces.rs`, `split.rs`, `summary.rs`, `checks.rs` and `setupsheet.rs`, which MS1 to MS3 own too.

| Step | What | Depends on | Size |
|---|---|---|---|
| MS1 | Stored sheets, membership, one job per sheet, core commands | above | L |
| MS2 | Plugs on sheets, conversion at load, `PlugPiece` deleted | MS1 | M |
| MS3 | Checks, stale operations, setup sheet, split, file names, CLI and JSON | MS2 | M |
| MS4 | Tools and generators that read the stock | MS1 | M |
| MS5 | Design: list, drawing, active sheet, inspector, moving parts | MS3, MS4 | L |
| MS6 | Operations, Preview and Export; user documentation, tour, translations | MS5 | M |
| NS1 | Core nesting over sheets: parts, obstacles, added sheets | MS1 | M |
| NS2 | The *Nest on sheets* tool and its offers | NS1, MS6 | M |
| NS3 | Better packing | NS2, measured need | later |

MS4 and NS1 can run beside MS2 and MS3. MS5 and MS6 reach `main` together, so nobody can make sheets
that a tool or the export does not understand. This suits a [sprint](../engineering/sprint.md) MS1–MS6, with NS1 and NS2 after it. The first useful release is MS6; nesting is the second.

Every contract below has `Target: main` (or the sprint branch), `Base:` the target's SHA when it starts, `Verify: shared contract` and empty `Evidence:`; overlap with open PRs is checked when it is claimed.

### MS1: sheets and their jobs

```text
Scope:       ProjectData.sheets, Stock.name, the format; module sheets (all, of_shape, jobs, layout); Change for sheets in the journal; commands add, duplicate, rename, set, remove, move selection to sheet. pieces::split runs inside each job until MS2. No app control.
Owns:        src/model.rs, src/model/native.rs, src/sheets/ (new), src/pieces.rs, src/ids.rs, src/persistence/mod.rs, src/document/, src/history/, src/changes.rs, src/commands/sheets.rs (new), docs/legacy.md, docs/architecture/document.md, tests/sheets.rs (new), tests/arch_persistence/
Depends on:  #277, SK2, DH2
Plan:        docs/plans/sheets.md#contracts
Acceptance:  the equality test of contract 3 over all golden fixtures; one-sheet projects byte-identical in file and G-code; membership table (inside, overhang, two sheets, none, line, point, array and linked copies over sheets, rotated and mirrored); add never adopts a shape; resize moves neighbours with their content; removing sheet 1; each command one undo step, undo and redo exact; hostile files; property test: edits then save and load give the same jobs; cold, warm and PATIOCNC_NO_CACHE=1 agree; golden drift: none
```

### MS2: plugs on sheets

```text
Scope:       OpParams.sheet for plugs; conversion of piece; linked and unlinked inlay place the plug on a sheet; the plug card picks or makes a sheet; PlugPiece, is_piece_op, PieceJob and default_piece removed; the app keeps its present part switch over the sheet jobs.
Owns:        src/pieces.rs (deleted), src/sheets/, src/model.rs, src/shapes/linked.rs, src/shapes/ops.rs, src/persistence/compat.rs, src/opkind.rs, src/op_presets.rs, src/sample/, src/commands/project.rs, gui/src/panels/project/cards/rows/plug.rs, the app's readers of pieces, docs/legacy.md, tests/golden/
Depends on:  MS1
Plan:        docs/plans/sheets.md#4-plugs
Acceptance:  motion of every fixture and sample with a blank identical before and after; two blanks at one place are separated; both kinds of clamps kept; a blank with a foreign shape on it is reported; linked inlay follows its pocket to the sheet, and when the sheet is resized, moved in the layout or removed; golden drift: plug-piece file name and header comment only
```

### MS3: what the outputs say

```text
Scope:       Findings with their sheet; "not on a sheet" and "on two sheets"; stale operations and states per sheet; a setup page per sheet with a first page for the job; split within each sheet; file names; --sheet and the JSON fields.
Owns:        src/checks.rs, src/checks/, src/stale.rs, src/opstate.rs, src/setupsheet.rs, src/summary.rs, src/split.rs, src/inspect.rs, src/bin/patio-gcode.rs, docs/reference/cli-json.md, docs/features/export.md, tests/sheets.rs, tests/cli.rs, tests/cli_json.rs
Depends on:  MS2
Plan:        docs/plans/sheets.md#5-everything-that-reads-the-stock
Acceptance:  a part moved between sheets makes its operations stale on both and on no other; every output names shapes that are not cut; per-tool and per-operation files of a sheet equal those of its one-sheet project; two sheets with one name give two files; a first sheet with nothing but a plug's blank still gives that file its own name (`pieces::file_suffix` expects the main program first); time and warnings add up over sheets; one-sheet output unchanged; golden drift: none
```

### MS4: tools on the right sheet

```text
Scope:       ToolContext and the panel commands carry the active sheet; the readers of contract 5; generator dependencies on thickness and size resolve to the set's sheet; moving a set to another thickness makes it again.
Owns:        src/tools/, src/generators.rs, src/generators/, src/commands/fit_joints.rs, src/commands/regen.rs, src/surface.rs, src/feeds.rs, gui/src/toolhost.rs; not src/tools/nest.rs
Depends on:  MS1
Plan:        docs/plans/sheets.md#5-everything-that-reads-the-stock
Acceptance:  every tool on sheet 2 gives what it gives on a one-sheet project of that stock, moved; a thickness change remakes only the sets on that sheet; a set over two thicknesses stays, with its note; undo in one step; a source test lists the allowed direct readers of data.stock
```

### MS5: sheets in Design

```text
Scope:       The sheets list, + Sheet, labels and the active outline, active sheet state, inspector subject, rulers and position fields, Move to sheet, paste, zoom to sheet, the waiting parts, the offer on the "beyond the stock" finding.
Owns:        gui/src/panels/project/navigator.rs, a new sheets module beside it, gui/src/panels/stock.rs, gui/src/canvas/ (stock drawing as an overlay, rulers, select), gui/src/app/actions.rs, gui/src/app/canvas_state.rs, gui/src/clipboard.rs, locales/
Depends on:  MS3, MS4, U4a, GL6
Plan:        docs/plans/sheets.md#how-it-works-for-the-user
Acceptance:  with one sheet the shot sweep differs only in "+ Sheet"; at 1354 x 640 five sheets and six objects are visible, with 30 sheets the list scrolls; keyboard and palette reach every command; dragging a part over a sheet shows which sheet it will be on; active sheet changes no undo entry; 20 sheets with 2 000 shapes pan as fast as one sheet with 2 000; pictures light and dark, scale 1 and 1.5
```

### MS6: sheets in Operations, Preview and Export

```text
Scope:       "Not on this sheet" and times per sheet in the list; 3D, replay and G-code follow the active sheet and lose their part switches; job summary over all sheets; the export review with ticks; feature reference, tour, walkthrough, a two-sheet sample.
Owns:        gui/src/panels/mod.rs, gui/src/panels/project/operations.rs, gui/src/panels/status.rs, gui/src/exportui.rs, gui/src/app/files.rs, gui/src/app/generate.rs, gui/src/view3d.rs, gui/src/tour.rs, docs/features/, src/sample/, locales/
Depends on:  MS5
Plan:        docs/plans/sheets.md#how-it-works-for-the-user
Acceptance:  no second sheet switch left in the window; export writes exactly the ticked sheets, all or none; an outdated sheet is never exported; an edit on one sheet keeps the others' toolpaths on screen; one-sheet export has no extra step; a cabinet on three sheets is made from an empty project, exported and its setup sheet read by the maintainer
```

### NS1: nesting over sheets, in core

```text
Scope:       Parts as outline with content; other parts as obstacles; nest over a list of sheets with matching material, optional new sheets, locked sheets; cancellation. The tool's window is unchanged.
Owns:        src/nest.rs, src/nest/ (new), src/tools/nest.rs, src/commands/modify.rs, src/sheets/, tests/nest_sheets.rs (new)
Depends on:  MS1
Plan:        docs/plans/sheets.md#6-nesting-over-sheets
Acceptance:  property tests: no two parts closer than the gap, none over a margin, clamp or unselected part, no part lost or doubled, holes stay in their outline, material respected, locked sheets untouched; same input, same result; parts that fit one sheet use one sheet; a part larger than any sheet is reported and adds no sheet; 200 parts measured and cancellable
```

### NS2: the tool

```text
Scope:       The form, the preview with new sheets, the result line, "Add sheets for them", locking a sheet, Nest this sheet.
Owns:        src/tools/nest.rs, gui/src/toolhost.rs, gui/src/panels/project/ (sheet menu), gui/src/canvas/overlays/, docs/features/drawing.md, locales/
Depends on:  NS1, MS6
Plan:        docs/plans/sheets.md#6-nesting-over-sheets
Acceptance:  the applied result equals the preview; one undo step removes the added sheets too; the page on drawing says that parts nested over sheets stay together as a group only with *Keep groups together*, which the note on shapes worked into several parts names; in an opened group no sheets are added, as closing it keeps only those that a plug lies on; what is no longer cut because of the second sheet is said before Apply (Nested.effects); with one sheet and parts that fit, the window has no new field; pictures of nothing selected, running, partial fit, new sheets
```

## Risks

- **A part is silently not cut.** The largest risk of MSD2 and MSD3. Warned in four places (drawing, Checks, export, setup sheet) and never possible with one sheet.
- **A program run on the wrong board.** Every file name, header and setup page carries the sheet's number, name, size and thickness. The simulation shows a program, not which board is on the table.
- **Reading sheet 1 where another sheet was meant** gives a wrong depth. The source test of MS4 and the equality tests cover it; MS5 waits for both.
- **Generation time.** Ten sheets are ten programs. Only the first run pays it, but the cache budgets (256 and 128 MB, `toolpath/cache.rs`) are shared: MS1 measures 1, 5 and 20 sheets and brings a problem back before MS5.
- **Going back.** MS1 can be reverted while no file has sheets. After MS2 a revert makes builds refuse files saved with a converted blank.
