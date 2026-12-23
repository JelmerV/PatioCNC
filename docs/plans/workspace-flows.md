# Workspace user flows

The descriptions below preserve the pre-editor baseline. See the [editor comparison](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-editor/finalization.md) for what changed.

Eight flows through a job, written to guide the [target layout](workspace-layout.md) and to be the task list of the
[workspace audit](workspace.md#roadmap) (U0). Each flow says what the person is trying to do, how it goes today, where it
rubs, and what the layout must provide. The [research](workspace-research.md) supplies the pattern (P) and anti-pattern (A)
numbers.

**What is evidence and what is not.** "Seen" means visible in screenshots of commit `d8cfed2` taken with `scripts/shot.sh`;
the commands are under [what the smallest window shows](#what-the-smallest-window-shows-today). Everything else is a hypothesis
from reading the interface, the [feature reference](../features/interface.md) and the
[walkthrough](../ux-followups.md). Nobody was timed and no user was observed. The [U0 results](#u0-audit-results) retake
these on `12234c4` and mark each former hypothesis in place.

## Who the flows are for

| Person | Uses PatioCNC | Needs from the layout |
|---|---|---|
| **First cut.** Owns a hobby router, has not used CAM before | First weeks | An obvious order of work, defaults that are safe, plain words for what the machine will do |
| **Weekend maker.** Draws elsewhere (Inkscape, a CAD program), cuts a few times a month | Monthly | To find things again after weeks away: labels, not memory; the same place for the same thing |
| **Small-shop regular.** Multi-tool jobs, a tool changer, presets | Weekly or daily | Speed: keyboard paths, multi-edit, no dialog in the way, trust that nothing is stale |

When a choice helps one of them and costs another, the small-shop regular wins (the maintainer's decision, 16 December 2026):
rows visible, speed and keyboard paths come first. The first-cut user is served by the assistant, the tour, the samples,
the empty project's three actions and labels on every control, not by a second, roomier interface. A safe default or a
warning is never traded for speed.

## What the smallest window shows today

1354 × 640 is the size the proposal must keep working ([goal 2](workspace.md#goals-and-non-goals)), and it is a common laptop
size at 125 to 150 % scaling. Seen in the screenshots:

| # | Seen | Where |
|---|---|---|
| S1 | In `Operations` the two side panels take about 830 of 1354 px (61 %); the drawing gets 521 | both panels |
| S2 | The drawing toolbar wraps to three rows at that width, and the selection bar (X, Y, W, H, Name, Used by) is drawn below it: together they cover roughly the top half of the drawing while a shape is selected | canvas |
| S3 | With a tool window open (Offset) on top of that, no part of the drawing is visible | canvas |
| S4 | The operation-type buttons (nine kinds) and *Operation presets* use about 130 px above the first card; the open card shows Name, shapes, Type, Cut, Tool and Corners, and Depth, Pass, tabs and Advanced are below the fold | right panel |
| S5 | In `Design`, Machine and Stock fill the left panel and the Objects list shows two of its seven rows | left panel |
| S6 | In `Export`, *Export G-code…* is in the header and again at the bottom of the panel, and "What this will do" is cut off after three rows | right panel |
| S7 | Undo and Redo are in the header and again in the drawing toolbar | header, canvas |
| S8 | Two of the six status-bar segments are generator diagnostics ("5499 lines, generated in 48 ms"); the mouse hints are drawn over the drawing and wrap to two lines | status bar, canvas |
| S9 | A new project opens on an empty stock with no first action offered on the canvas | canvas |

```bash
cargo build -p patiocnc-gui
P=docs/screenshot-projects/sign-mm.project.json
scripts/shot.sh -w 1354x640 -e PATIOCNC_STEP=design -e PATIOCNC_SELECT_ONE=1 -o design.png $P        # S5, S7, S8
scripts/shot.sh -w 1354x640 -e PATIOCNC_STEP=operations -e PATIOCNC_OP=1 -o operations.png $P        # S1, S2, S4
scripts/shot.sh -w 1354x640 -e PATIOCNC_STEP=operations -e PATIOCNC_SELECT_ONE=1 -e PATIOCNC_SHOW_OFFSET=1 -o offset.png $P   # S3
scripts/shot.sh -w 1354x640 -e PATIOCNC_STEP=export -e PATIOCNC_PLAY=0.6 -o export.png $P            # S6
scripts/shot.sh -w 1500x900 -e PATIOCNC_STEP=design -o new.png                                       # S9
```

The pictures also show a tooltip that belongs to the virtual screen's resting mouse position; ignore it.

## The flows

Each flow lists the steps as the person thinks of them, not as clicks. "Needs" is what the layout must provide whatever the
final design is.

### F1. First run to a first safe cut

*First cut.* Just installed; wants to see the machine move without breaking a bit.

1. Setup assistant: units, machine, starter tools. 2. Open the name-plate sample (offered at the end). 3. Look at what it will
cut. 4. Read what the machine will do and where zero is. 5. Export. 6. Run it as an air cut.

- **Today.** The assistant and the tour cover steps 1 and 2 well. For step 3 the person must know that the 3D preview is behind
  the tab named `Export`, and for step 4 that "What this will do" is in that tab's panel (S6).
- **Rubs.** The label `Export` names the last action, not the place where you check (not measurable without a newcomer; in U0 the sample opened in `Export`, so the
  agent never had to find it: [picture](../images/workspace/audit/f1-sample-opens-in-export.png)). The air-cut advice lives in the sample's Notes tab.
- **Needs.** Stage names that say what you see there (P1). The job summary beside the one export button (P9). An empty project
  that offers *Draw*, *Import* and *Open a sample* on the canvas (P15, S9).
- **Measure.** Time from first launch to a saved file; wrong first clicks on "where do you check the cut?".

### F2. A sign from scratch

*Weekend maker.* The benchmark task of the audit: stock, a rounded rectangle, a line of text, four holes, three operations,
check, export.

1. Set the stock size and zero. 2. Draw the outline, the text and the holes. 3. Select shapes, add Profile, Pocket and Drill.
4. Set tool and depth for each. 5. Look at the 3D result and the time. 6. Export.

- **Today.** Stock is in the left panel of `Design`; operations are added from the buttons at the top of the right panel in
  `Operations`, or from *+ Add operation* in the selection bar; each operation is edited in its card, in place in the list.
- **Rubs.** S2: the selection bar covers the shape just selected. S4: the fields that matter most (depth) need a scroll at this
  height, and opening one card pushes the others away. The stock form and the Objects list compete for one panel (S5).
- **Needs.** A drawing that nothing permanent covers (A1). A list that stays a list and a form that has the full panel height
  (P3). Stock and zero one click away in every stage (P13). One *Add operation* entry that does not grow with the number of
  kinds.
- **Measure.** Time and clicks for the whole task; the share of the drawing visible while a shape is selected; scrolls needed to
  set depth.

### F3. Import a drawing and cut it

*Weekend maker.* A DXF or SVG with layers from another program.

1. Import the file. 2. Check scale and position on the stock; clean up open ends and duplicates. 3. Give each layer its
operation (cut whole layers). 4. Set tools and depths, add tabs. 5. Check and export.

- **Today.** File → Import vectors; Modify → Clean up; Nest or Align for placement; on a card, *Edit shapes… → Cut whole layers*.
- **Rubs.** The steps are in three menus and a card sub-dialog; after an import a banner names Clean up and the resize
  (U0: partly wrong, [picture](../images/workspace/audit/f3-import-banner.png); nothing names *Cut whole layers*, found on the fourth try). Layers are in the Objects list on the left while the operations that cut them are on the right, so the link is
  read across the whole window.
- **Needs.** A short, dismissable import summary with likely next actions (scale, clean up, place) is a follow-up candidate, not required by this sprint. Layers and
  operations close enough to connect: an operation row that names its layer, a layer row that names its operation (both exist
  as text today; keep them). Drag and drop of a file onto the canvas.
- **Measure.** Time from import to a first operation; whether *Cut whole layers* is found without help.

### F4. Fix a warning

*Any.* The checks found a cut deeper than the cutter, or a path through a clamp.

1. Notice the warning. 2. Understand which operation and where. 3. Change the value or move the clamp. 4. See that it is gone.

- **Today.** Warnings are a bar under the header, a centred *Toolpath warnings* window, markers in the 3D view, a section of the
  `Export` panel and a line of the export review.
- **Rubs.** Five surfaces for one list (U0: six, [P2-9](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-audit/audit.md#p2-repeated-confusion-extra-interaction-lost-workspace)); the window is centred over the drawing it is about and cannot be moved (seen in the
  code: `movable(false)`). Going from a finding to the field that fixes it is manual (U0: confirmed; *Go to operation* does not focus the field,
  [P2-9](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-audit/audit.md#p2-repeated-confusion-extra-interaction-lost-workspace)).
- **Needs.** One Checks entry point that is in the same place in every stage, counts by severity, and opens one list (P12).
  Each finding selects its operation, opens the section that holds the field, and shows the place in the drawing. The operation
  row carries the same badge (P4).
- **Measure.** Time from the warning appearing to the right field having focus; number of surfaces visited.

### F5. Tune and reorder operations

*Small-shop regular.* Ten operations, two cutters; change depth on several, move the drilling first, place tabs and a start
point, save the result as a preset.

- **Today.** Ctrl+click headers for a shared card with *Mixed* values; drag the type icon or use the arrows to reorder;
  right-click a header for *Save as preset*; tabs and the start marker are edited on the drawing.
- **Rubs.** With ten cards and one open, the list is mostly off screen at 640 px (follows from S4). Reordering by drag over an
  expanded card is a long way. Tool changes between operations are not visible in the list (U0: confirmed, [picture](../images/workspace/audit/f5-ten-ops-folded.png)).
- **Needs.** Compact rows that show order, tool, depth, time and state at a glance; a visible break where the tool changes
  (A13); multi-edit in the same inspector as single edit; reorder by drag and by keyboard; presets beside *Add operation*.
- **Measure.** Time to reorder one operation from last to first among ten; time to change one depth on four operations.

### F6. Change the stock or a cutter late

*Any.* The board is 12 mm, not 18; or the 1/8 inch cutter broke and a 3 mm one goes in.

1. Change the thickness or the tool. 2. See which operations are affected. 3. Check the result again.

- **Today.** Stock is edited in `Design` (*Edit in Design* on the summary card in `Operations`); stale operations are drawn grey
  with "Updating toolpath".
- **Rubs.** A stage switch to change one number, then back. Which depths followed the thickness and which kept an absolute value
  is not shown at a glance (U0: confirmed: depths stay absolute and a banner names an operation only once it goes below the
  stock, [picture](../images/workspace/audit/f6-thickness12-banner.png); Carbide Create users were bitten by exactly this).
- **Needs.** Job setup editable from every stage without leaving it (P13). A depth that reaches the stock thickness says that
  it cuts through; the current depth and whether it reaches the current stock thickness are visible without assuming historical intent. (A depth that follows the
  thickness would be a change to the project model: [Q2](workspace-layout.md#open-questions).) Row states for stale and
  updating (P4, A7).
- **Measure.** Stage switches needed; whether the user notices that the current depth no longer reaches the stock bottom.

### F7. Use a modify tool while drawing

*Any.* Offset an outline by 3 mm, fillet its corners, array a hole.

1. Select. 2. Start the tool. 3. Set values while watching the ghost preview. 4. Apply, perhaps again. 5. Close.

- **Today.** At `d8cfed2`, seventeen tool windows opened over the canvas; some had OK and Cancel, some Apply and Close. Since
  Ext 4 seven of them share the tool host's shell and footer, still as a window; U0 counts again.
- **Rubs.** S3: the window covers the preview it controls and has to be dragged away, every time, in a small window.
- **Needs.** One host for tool forms with a fixed place beside the drawing, never over it, and one footer convention (P2, P8).
  The [editing plan's tool host](editing.md#extension-registries-phases-36) owns the mechanics; the layout owns the place.
- **Measure.** Window drags per tool use (target: none for a hosted tool after U4c; no regression for the others); share of the selection visible while the tool is open.

### F8. Add a cutter or change the machine from inside a job

*Any.* The right tool is not in the list.

1. Open the tool list from the operation. 2. Find that the tool is missing. 3. Add it. 4. Come back with it selected.

- **Today.** The tool picker has *Manage tools…*, which opens the tool library; the library is also in the File menu, as are
  Machines.
- **Rubs.** Libraries are under File, where a newcomer does not look for cutters (not measurable without a newcomer; the picker's
  *Manage tools…* needed one scroll). U0: on return the operation keeps its old tool, [picture](../images/workspace/audit/f8-new-tool-not-selected.png).
- **Needs.** Libraries reachable from where they are used (the picker's *Manage tools…*), and from the menus and the palette; the picker filtered to tools
  the operation kind can use, with the reason for the others; verify whether returning from the library selects what was added; preserve existing behavior and record any missing behavior for follow-up.
- **Measure.** Time from "tool missing" to the operation using the new tool.

## What the flows ask of the layout

| Need | Flows | Target layout |
|---|---|---|
| Nothing permanent over the drawing | F2, F7 | [Frame](workspace-layout.md#the-frame), tools and context bar |
| The operation list stays a list; the form gets the height | F2, F5 | [Operations stage](workspace-layout.md#operations) |
| Job setup one click away everywhere | F2, F6 | Job card and [inspector](workspace-layout.md#what-the-inspector-shows) |
| One Checks surface with links to the cause | F4, F1 | [Header](workspace-layout.md#the-frame) |
| One export button, with the summary | F1, F2 | [Preview stage](workspace-layout.md#preview) |
| Stage names that say what is there | F1 | [Decision W6](workspace-layout.md#decisions-for-the-maintainer) |
| Tool forms in a fixed place | F7 | [Decision W5](workspace-layout.md#decisions-for-the-maintainer), package U4c |
| Libraries where they are used | F8 | The tool and machine pickers, the menus and the palette; no place in the [frame](workspace-layout.md#the-frame) |
| A first action on an empty project | F1 | [Design stage](workspace-layout.md#design) |

## Running the flows as the audit

For U0, run F1 to F8 on the current build, and again in U5 to [validate the whole](workspace.md#validating-the-whole):

- **Sizes.** [The matrix](workspace.md#the-matrix) of the proposal; text scale 1.5 is `PATIOCNC_FONT_SIZE=22`.
- **Who.** An agent takes the pictures of [the smallest window](#what-the-smallest-window-shows-today) again on current
  `main` and records, for every flow, what can be counted without a person: pointer clicks, keystrokes, stage switches,
  scrolls inside a panel, windows dragged and the per-screen measures. The maintainer times F1 and F2 on a real build and
  notes wrong turns. Nobody new to the program takes part: the first-click and discovery hypotheses stay hypotheses and are
  marked so.
- **Per flow.** Time (F1 and F2), pointer clicks, keystrokes, stage switches, scrolls inside a panel, windows dragged, and
  wrong turns.
- **Per screen.** The share of the canvas that is free of chrome, the number of rows of a list that are visible, and whether the
  field the flow needs is above the fold.
- **Rank** each friction by how many flows it is in and whether it risks a wrong cut (F4, F6) or only costs time.

Record the numbers in the U0 audit section added to this page, with build, participant experience and test conditions; do not
replace the task descriptions. In U5 compare completion, safety and interaction cost and record approved trade-offs. Deferred
needs are measured for baseline/no regression, not treated as delivered features.

## U0 audit results

**Build and conditions.** `main` at `12234c4` (merge of #196), debug build, Xvfb, a fresh config made by the setup assistant
(mm, Genmitsu 3018-PRO, starter tools), dark theme unless stated. **Participant:** an agent driving the app with xdotool, not a
person and not a newcomer. The maintainer's recorded F1 and F2 sessions (17 December) add sub-task times and twelve
observations ([H1–H12](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-audit/audit.md#the-maintainers-recorded-session)) but no clean F1 or F2 time. Method, ranked findings and the review of W1 to W13 are in the
[session report](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-audit/audit.md); what still needs a person is in the
[human-validation kit](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-audit/human-kit.md).

**Per flow** at 1354 × 640 (wrong turns excluded from the other columns; window drags: the harness could not drag a window,
so F7 records whether one was needed):

| Flow | Clicks | Keys / chars | Stage switches | Panel scrolls | Window drags | Wrong turns |
|---|---|---|---|---|---|---|
| F1 | 13 | 3 / path | 2 (+1 automatic) | 4 | 0 | 0 |
| F2 | 35 + 1 drag | 19 / ~86 | 2 | 1 | 0 | 2 |
| F3 | 41 + 10 hovers | 14 / 6 | 2 | 7 | 0 | 5 |
| F4 | 3 (from the warning to Export) | 1 | 2 | 1 | cannot move | 0; six surfaces carry findings |
| F5 | reorder last → first: 1 drag; one depth on four: 6 | 1 field | 0 | 2 | 0 | 0 |
| F6 | thickness 2, cutter 2, machine 9 | 5 / 8 | 1 each | 3 (machine) | 0 | 1 |
| F7 | Offset 5, Array 4 | 2 / 2 | 0 | 0 | needed, not measurable | 1 |
| F8 | 9 | ~24 chars | 0 | 2 | 0 | 1 |

**Per screen** at 1354 × 640, scale 1, retaking S1 to S9:

| # | U0 (`12234c4`) |
|---|---|
| S1 | Confirmed: panels 394 + 440 = 834 px (62 %); the drawing gets 520 |
| S2 | Confirmed: three toolbar rows plus the selection bar cover the top ~230 px of the Operations drawing ([picture](../images/workspace/audit/s2-operations-canvas-covered.png)) |
| S3 | Changed: the drawing shows, but Offset hides 54 % of the selected outline and Array 100 % of the selected hole ([picture](../images/workspace/audit/s3-array-hides-hole.png)) |
| S4 | Nine buttons in three rows (~135 px); Depth is now above the fold, tabs below; 8 of 10 rows visible only with every card folded, 1–2 with one open |
| S5 | Worse: the Objects list shows one of six rows ([picture](../images/workspace/audit/s5-objects-one-row.png)) |
| S6 | Confirmed ([picture](../images/workspace/audit/s6-what-this-will-do-cut.png)); also the export review is taller than 640 px and its buttons are off-screen ([picture](../images/workspace/audit/p1-export-dialog-640.png)) |
| S7 | Confirmed |
| S8 | Confirmed; the hint wraps to two lines in Operations |
| S9 | Confirmed |

**Over the matrix** (144 pictures): at text scale 1.25 and 1.5 the operations panel is gone at 1354 wide and the project panel
stays ([picture](../images/workspace/audit/m-scale125-no-operations-panel.png)); at 1920 and 1.5, and in Italian and the pseudo-locale at scale 1,
the operation card is clipped on the left. **Ranking**, in the report: two P0 (a new operation inherits a through depth; no
reach check with the starter tools), six P1, twenty-two P2.

