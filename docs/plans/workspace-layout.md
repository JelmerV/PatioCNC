# Workspace target layout

The specification of where things go, for the [workspace plan](workspace.md), which holds the scope, the work packages and
how the result is validated. The [decisions](#decisions-for-the-maintainer) are approved; the [U0 baseline](workspace-flows.md#u0-audit-results) is recorded, and Q3 of the [open questions](#open-questions) is answered (360 points).

It rests on three pages and does not repeat them: the [interface standards](../engineering/interface.md) (how anything must
look and behave, in any plan), the [user flows](workspace-flows.md) (F1 to F8, and S1 to S9 for what the smallest window shows
today) and the [research](workspace-research.md) (patterns P1 to P15, anti-patterns A1 to A13).

**How to read it.** *Required* is part of a work package's gate. *Recommended* is the default: a change that departs from it
says why in its PR. *Later* is outside this work and is written down only so the layout leaves room for it. The wireframes are
drawn at 1354 × 640 and fix position and order only. They outline every control to show its extent; the real controls follow
the standards (surfaces before lines, quiet controls, one dominant action).

## The idea

One frame with fixed slots. **The stage decides what the slots hold, selection and explicit tasks decide what the inspector shows, and a
feature registers into a slot instead of changing the layout.** The left side is what the job consists of. The right side is
the settings of the selected thing. Nothing permanent lies over the drawing. One button exports, one list holds the checks.

## The frame

![The frame: seven fixed slots shared by every stage](../images/workspace/shell.svg)

| # | Slot | Its one job | Holds | Required rules |
|---|---|---|---|---|
| 1 | **Header** | The program and the job as a whole | Menus, Undo and Redo, project name; stage tabs; search, the two panel toggles, Checks, *Export G-code…*; window buttons | Undo, Redo, the tabs and the toggles stay where they are today (A4). Folding order when narrow (as built in U1a): menus into `☰`, then the project name hides, then Undo and Redo, then *Export G-code…* becomes an icon, the tabs become numbers, Generate leaves the header, the palette last; Checks and Export never fold, Export may become an icon |
| 2 | **Navigator** | What the job consists of | The job card (machine, stock, zero) on top; under it one of two views, *Objects* (the layer and object tree) or *Operations* (the list), chosen with a two-way switch | No forms. The stage picks the view on entry (Design: Objects; Operations and Preview: Operations); a manual switch is remembered per stage with the project's layout |
| 3 | **Context bar** | What can be done to the selection, or the options of the active tool | Left: what is selected. Middle: the stage's actions (Design: Combine, Align, Fillet, Offset, Array; Operations: Edit tabs, Start point; Preview: where the replay is). Right: zoom | Fixed height, one row. Common actions keep their place and are greyed out with a reason when temporarily unavailable; they overflow into `⋯` by priority and never wrap (S2). A canvas mode (placing tabs, rotating, editing points, editing a Part) shows its own bar here instead of floating |
| 4 | **Tools** | Choosing a drawing mode | Select, Edit points, Line, Rectangle, Ellipse, Polygon, Point, Text, Trim, Measure | Docked, one column. Present in Design and Operations so the drawing does not move between them; in Operations a drawing tool switches to Design, as today. Absent in Preview |
| 5 | **Canvas footer** | How the view is shown | Today's bottom bar, unchanged: grid and snap; Arrange and 2D + 3D; Toolpaths, Rapids, Guides; the replay in Preview | View state only |
| 6 | **Inspector** | The settings of one thing | See [below](#what-the-inspector-shows) | One subject at a time, named in its header |
| 7 | **Status bar** | What is going on | Left: what the active tool expects (the hints drawn over the canvas today). Middle: cursor position, or what the view is showing. Right: toolpath state, estimated time, save state | Three zones that never move. The time opens the existing breakdown; the state says "Updating…" and offers *Update now* where generation waits for idle; generator diagnostics (S8) go to its tooltip |

A rail of view icons was considered for slot 2 and dropped ([W7](#decisions-for-the-maintainer)): two views do not justify 56
points of permanent width. It is the growth path if a third view arrives.

## What the inspector shows

*Required.* The subject is decided by the stage, explicit Job setup task and selection, in this order:

| Stage | First match wins |
|---|---|
| Design | selected shapes → **Shapes**; otherwise → **Job setup** |
| Operations | active operation or operations → **Operation**; otherwise selected shapes → **Shapes**; otherwise → **Job setup** |
| Preview | explicit Job setup task → **Job setup**; otherwise → **Job summary** (tabs: Summary, G-code, Notes) |

An operation becomes active by a click on its row, by being added, or from a shape's *Used by*; Esc or a second click on the row
clears it. While one is active, clicking shapes in the drawing changes the selection (shown in the context bar) and leaves the
inspector on the operation, so tabs, start points and *Edit shapes…* are worked on without the panel jumping (F5).

Clicking the job card explicitly opens Job setup in any stage, clearing the active inspector subject in Design or Operations.
In Preview it temporarily replaces Job summary without switching stage; *Back to summary* or Esc outside an active field
restores it. If the inspector is on demand, the card opens it. Preserve replay/view context where still valid; stock or machine
edits invalidate results through the existing core path. Do not retain an obsolete replay as current or change export safeguards.

| Subject | Header | Body |
|---|---|---|
| Job setup | "Job setup" | Machine, stock size and thickness, XY and Z zero, material and appearance, clamps. Today's left-panel sections, moved |
| Shapes, one | name · kind · layer | Position and size; name and layer; what only this kind has (a text: *Edit text*, *To outlines*; a Part: *Edit part*, *Make unique*; a linked feature: *Edit feature*); *Used by* |
| Shapes, several | "N shapes" | The box's position and size; shared fields with *Mixed* where they differ; *Used by* with "(some)" |
| Operation, one | number · name · [state](#operation-states) | The [sections](#operation-settings); result and a compact findings summary/link pinned at the bottom |
| Operation, several | "N operations" | Settings all of them have, *Mixed* where they differ; one undo step per change, as the shared card does today |
| Operation with no shapes | state "Nothing to cut" | *Shapes* open, saying how to give it shapes |
| Job summary | "Job summary" | *Checks*, *What this will do*, *Output* (work coordinates, split into files); *Setup sheet…* |

Sections keep one order, are left out (not moved) when they do not apply, and remember whether they were open. A thing has one
primary editor: do not duplicate settings in another dialog (A6); contextual shortcuts may open or focus that editor.

*Required (W5, package U4c).* A tool of the [tool host](editing.md#extension-registries-phases-36), such as Offset, runs here
as a task with its buttons pinned at the bottom, instead of in a window over the drawing; when it ends, the subject it
replaced returns. Until U4c, and for the tools that keep a window of their own, *recommended*: the window opens beside the
inspector, not over the selection.

## Stage by stage

### Design

![Design at 1354 by 640 with one shape selected](../images/workspace/design.svg)

1. The switch between Objects and Operations.
2. The job card; a click deselects and shows Job setup (F6).
3. The drawing tools; the active one is filled.
4. The context bar: the selection, then the actions. Undo and Redo are not repeated here (S7).
5. The inspector with the Shapes subject. This replaces the selection bar drawn over the canvas (S2).
6. The stage tabs with their number, which is their shortcut.
7. The status bar with the tool's hints.

*Required.* An empty project shows three actions in the middle of the canvas (*Draw*, with the tool keys; *Import a file*, also
by dropping one; *Open a sample*) and Job setup in the inspector (S9).

### Operations

![Operations at 1354 by 640 with one operation selected](../images/workspace/operations.svg)

1. **Add operation** opens a gallery grouped by purpose with a search field; *Presets* beside it. A kind that cannot be used
   says why. This replaces the grid of nine buttons (S4). *Required*: one button; *recommended*: groups Cut (Profile, Pocket,
   Drill), Carve (V-carve, Inlay, Flute), Relief (3D relief, Photo), Pen (Draw).
2. **The list is the machine order.** A row: number and colour swatch, name, cutter and depth; on the right the
   [state](#operation-states), the time and the eye. Drag reorders, as today; the up and down buttons of today's card become
   Alt+Up and Alt+Down and two menu entries. *Recommended*: a thin line where the cutter changes (A13). Under the list: count, cutters, total time.
3. The inspector with the Operation subject.
4. The operation's result and a compact findings summary/link, pinned while values change.
5. The canvas footer.
6. Checks, in the header in every stage.

#### Operation states

*Required.* One state per operation, decided in core with a test, shown with a sign and a word (never colour alone) on the row
and in the inspector header. First match wins:

| State | When | Shown as |
|---|---|---|
| Updating | Its inputs changed and the new toolpath is not there yet (`stale::stale_ops`) | The old path greyed, as today; findings of the old result are not shown as current |
| Error | A finding that is an error (a collision with a clamp, as the warnings list signs it), or generation refused it | Error sign and count |
| Warning | Other findings | Warning sign and count |
| Nothing to cut | No shapes, every shape skipped, or no toolpath came out (with the reason the generator gives) | Sign and the reason |
| Up to date | None of the above | A quiet tick |

Hidden in the view (the eye) is not a state and never changes what is cut. PatioCNC has no "disabled" operation today; see
[Q1](#open-questions).

#### Operation settings

*Required.* Every kind uses the same sections in the same order; a kind leaves out what it does not have. Which section a
setting belongs to is a function in core beside `opkind::group`, with a test that every row of `Setting::ROWS` has exactly
one. A closed section shows its values in one line. *Recommended* assignment:

| Section | Settings (`opkind::Setting`) |
|---|---|
| **Shapes**: what is cut | `Shapes`, `Layers`, the side or type, `Piece`, `PieceStock` |
| **Tool**: with what | `Tool`, `Tool2`, `Rest`, `Custom`, `Custom2` |
| **Depth**: how deep | `Depth`, `PassDepth`, `Flat`, `FlatPass`, `Lift`; with the finishing pass: `FinishPass` |
| **Path**: how the cutter moves | `Dir`, `Corners`, `WallLeave`, `Fit`, `FlatStock`, `FlatCusp`, `Join`, `Hatch`, `HatchLines`, `Repeat`, `Dwell`, the relief steps (`Rough…`, `Finish…`, `DetailStepover`), `FluteProfile`, `FlutePattern`, `Clearing`, `Adaptive`, `Trochoidal`, `CornerSlow` |
| **Entry and holding** | `Ramp`, `Tabs`, `TabLayout`, `Helix`, `Lead` |
| **At the machine** | `Air`, `Pause` (both advanced today, so the section shows only when one is in use or the filter is open) |

`Preset` is in the header. The picture of a photo V-carve, the two steps of a relief and a flute's profile keep their own
bodies inside *Path*.

**Advanced is a filter, not a section** ([W12](#decisions-for-the-maintainer)). It is today's rule kept and not decided again
here: one *Advanced options* switch for all operations, `opkind::group` says which settings are advanced, `opkind::folded` says
which of those show anyway because they are in use, and the switch carries the count of `opkind::advanced_on`. Depth says what it is measured from ("from stock top")
and, when it reaches the thickness, that it cuts through.

### Preview

![Preview at 1354 by 640](../images/workspace/preview.svg)

1. The same list, for looking: the eye hides an operation in the view; a click moves the replay to it. It replaces the
   *Operations* section of today's Export panel.
2. The replay, in the canvas footer as today.
3. The Job summary. The *Checks* summary links to the shared Checks list; its finding details say what, why and what to do,
   show the place in the view and navigate to the affected operation.
4. ***Export G-code…* exists once**, in the header (S6). Filled in Preview, quiet in the other stages, where it switches to
   Preview and opens today's review. It says why when it cannot export.

*Required*: the stage's saved key stays `export`; only the label changes ([W6](#decisions-for-the-maintainer)).

## Sizes

*Required.* Panel widths are initially fixed and multiply by `text_scale`; resizing is deferred. Keep sizing and slot content separate:
calculate fit from the actual panel width inputs, not hard-coded breakpoints or individual content modules.

| Slot | Width (points at text scale 1) | Today |
|---|---|---|
| Navigator | 264 | 394 (left panel) |
| Inspector | 360, proven ([Q3](#open-questions)) | 360 (right panel; 440 before U3a) |
| Tools | 40 | floats over the canvas |
| Canvas, at least | 520 | 520 |

![A 960 point wide window: the navigator opens over the canvas](../images/workspace/narrow.svg)

1. The navigator's toggle in the header opens it **over** the canvas when it does not fit; 2. it closes with a click outside
it or Esc; 3. the menus are in `☰` and the tabs sit beside the project name.

Fit uses effective width = available workspace width ÷ text scale (after any frame insets). In Design and Operations,
with the 40-point tool column and 520-point canvas budget, both panels fit at `264 + inspector + 40 + 520`;
the inspector alone fits at `inspector + 40 + 520`. Preview has no tool column; subtract 40 from these thresholds.
The table is for Design and Operations:

| Effective width, inspector 360 | Effective width, inspector 400 | Navigator | Inspector |
|---|---|---|---|
| ≥1184 | ≥1224 | docked | docked |
| ≥920 and <1184 | ≥960 and <1224 | on demand | docked |
| <920 | <960 | on demand | on demand |

Only one on-demand panel opens at once; its width is clamped to available workspace space. Below an effective width of
680, apply the same collapse order and keep the header actions accessible via overflow rather than clipping. U1a stops at
the last fold: the header has no overflow menu yet, so at 680 wide with a text scale above 1.5 its right end can clip. The
`⋯` overflow is built in U2b, with the context bar's, and the header uses it below its last fold. The physical
minimum remains 680 × 360 points; the canvas budget is a docking threshold, not a promise below it.

At 1354 × 640 and text scale 1 the drawing gets 690 × 500 points with nothing on it, against 521 wide before U3a with about
half covered while a shape is selected (S1, S2). With today's 360-point right panel beside the 394-point left one it gets 600
points between the panels (measured: 601 pixels from panel edge to panel edge, 580 of them right of the ruler). At text scale 1.5 the same window has effective width
about 903: both panels are on demand in Design and Operations with either inspector width. The inspector docks first as
space returns ([W10](#decisions-for-the-maintainer)). Inside the inspector the [form rules](workspace.md#form-layout) apply: one control per
row unless two fit.

*Later.* Resizable or dockable panels; a density setting.

## Duplicates this removes

*Required*: each line is closed by the work package that builds its replacement, in the same change.

| Today | Twice or more because | After |
|---|---|---|
| Undo and Redo | header and drawing toolbar (S7) | header |
| *Export G-code…* | header and the bottom of the Export panel (S6) | header |
| The operation list | cards in Operations and rows in the Export panel | one list in the navigator |
| Creating an operation | nine buttons and *Operation presets* above the cards | one gallery button; *Used by* keeps its own job, linking a shape to operations |
| Toolpath findings | bar under the header, centred window, Export panel section, export review, markers | one Checks list, opened from the header; markers stay in the views; the review links to the list; the bar is for messages about the program |
| Stock and zero | a form in Design and a summary card in Operations | the job card everywhere, one Job setup |
| Mouse hints and selection count | over the canvas and in the status bar | hints in the status bar, the selection in the context bar |
| Time | three status segments, the cards, the Export panel | one total in the status bar with the breakdown behind it; per operation on its row |

Menus, the palette, shortcuts and right-click stay: they are ways to one action, not copies.

## Where a new feature goes

The registries belong to the [editing plan](editing.md#extension-registries-phases-36); the layout gives each entry a home and
an overflow rule, so a feature adds an entry and no layout.

| A new… | Appears in | When there are many |
|---|---|---|
| Drawing tool (a mode) | Tools column, Draw menu, palette | Related tools share a button with a flyout |
| Modify tool or generator | Context bar, Modify or Generate menu, right-click, palette | The bar overflows into `⋯` by priority |
| Operation kind | Its group in the gallery; the shared sections from its settings; a row | The gallery scrolls and searches |
| Setting | Its section, with reset and multi-edit | Advanced unless most jobs need it |
| Check | The Checks list, the row's state, the export review | Grouped by operation and level |
| View option | The canvas footer's menu, View menu, palette | The menu scrolls |
| Navigator view | A third position of the switch | From four, the switch becomes a rail (W7) |

A feature may not add a permanent control to the canvas or the header, a new kind of window, or a section order of its own
([extension proof](editing.md#phase-10--prove-extension-ergonomics-m)).

## Decisions for the maintainer

Recommendation, the alternative weighed, and what the audit should measure. Numbered W so they are not confused with the
rebrand's D decisions.

**All thirteen were approved as recommended by the maintainer on 16 December 2026**, with one change: W5 is built in this
work (package U4c), since the tool host it waited for has merged. The audit can still overturn a decision with evidence.

| # | Recommendation | Alternative | Trade-off | Settled by |
|---|---|---|---|---|
| W1 | An inspector in every stage; the floating selection bar goes | Dock the bar in the context bar | One editing place and a clear drawing (S2), for 360 points of width in Design | Canvas share and time in F2 |
| W2 | The operation list in the navigator, the active operation's settings in the inspector | (a) Keep today's cards and fix only widths and the button grid. (b) List above form on the right | List stays readable, form gets the height (S4). The largest change to habits; (a) is the fallback if U0 shows little pain | Scrolls and time in F2, F5 |
| W3 | Job setup in the inspector when nothing is selected, from the job card in any stage | Keep Machine and Stock as a form on the left | Reachable everywhere (F6), Objects list gets its height (S5); the form leaves the side it is on today | Stage switches in F6 |
| W4 | Drawing tools in a docked column, actions in a docked context bar | One docked horizontal strip with overflow | Never wraps (S2), costs 40 points of width | Canvas share |
| W5 | Tool windows become tasks in the inspector. **Changed**: was *later*, now package U4c | Keep floating windows for good | Never covers its preview (S3); the tools that are not in the tool host keep their windows | Window drags in F7 |
| W6 | The third stage is labelled *Preview*; one *Export G-code…* in the header | Keep the label *Export* | The stage is where you look, the button is the act (F1); costs a renamed tab, new translations and a tour update | First-click test in F1 |
| W7 | A two-way switch at the top of the navigator. **Changed**: the first draft had an icon rail | The rail | Canvas first: no permanent width for two views | Review |
| W8 | One Checks list from the header | Keep the bar under the header for findings | Five surfaces become one (F4) | Surfaces visited in F4 |
| W9 | Status bar in three zones | Leave as is | Hints leave the canvas (S8) | Review |
| W10 | When narrow, the navigator gives way first | Today's order | The inspector is where the work is | Task success at 960 points |
| W11 | One *Add operation* gallery | A button per kind | Nine already wrap to three rows (S4) | Time to add an operation |
| W12 | Advanced stays a global filter inside the topic sections. **Changed**: the first draft had an *Advanced* section | A sixth section that collects rare settings | A setting keeps one place by topic; keeps today's rule | Review |
| W13 | In Operations the active operation holds the inspector while shapes are clicked | The last click wins | No jumping panel while placing tabs (F5); a shape's size is one Esc away | F5 |

## Open questions

Not decided here, because they change the project model or need a measurement.

- **Q1. Switching an operation off.** Competing programs have a cut-or-skip toggle per operation beside the eye, and F5 would
  use one. PatioCNC has it per shape instance only. It is a model and CAM change, so it is outside this work: the maintainer
  asked for it, and it is planned in the [skip an operation plan](skip-operation.md), whose decisions are approved. The row
  leaves room for it.
- **Q2. A depth that follows the stock thickness.** Answered outside this work: *Cut through* (#262) makes an operation's
  depth the stock thickness plus an optional offset. This work shows when a depth reaches the thickness (F6). What is left
  of it is in the [product plan](product.md#after-the-workspace-work).
- **Q3. Is 360 points enough for the inspector?** Answered: **yes, 360 points** (U3a, 18 December 2026). The width proof
  (`panels::tests::width_proof`) draws the eight most demanding cards (the two-tool V-carve with Advanced options open among
  them) with long cutter names, in English, Italian and the pseudo-locale, in millimetres, decimal and fractional inches,
  at text scale 1, 1.25 and 1.5, at 360 and at 400. No text is cut by its clip or leaves the inspector (the rightmost
  rendered text at 360 and scale 1 ends 8 points inside it); every number is drawn in its field's font and inside the
  field, and each card's representative value (and the plug's negative X) shows whole at its display precision. Cutter
  names and switch choices that do not fit are cut short with an ellipsis and read in full on hover and focus, as
  everywhere. The cost: at text scale 1, 20 to 24 of the 64 form sections put their labels above their controls in English
  and 21 to 25 in Italian; at 400 none do in English and one does in Italian. The numbers are in the
  [session log](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-foundations/forms.md#inspector-width-proof).
- **Q4. Who runs the audit's flows.** Answered: an agent measures every flow and the maintainer times F1 and F2
  ([how](workspace-flows.md#running-the-flows-as-the-audit)). Nobody new to the program takes part, so the first-click and
  discovery measures are not evidence.
