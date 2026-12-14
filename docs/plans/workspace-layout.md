# Workspace target layout

A proposal for where things go, prepared for the [workspace work](workspace.md). **Not approved**: the
[decisions](#decisions-for-the-maintainer) at the end are the maintainer's, and the audit (U0) tests them first. It builds on
the [user flows](workspace-flows.md) (F1 to F8, and S1 to S9 for what the smallest window shows today) and the
[research](workspace-research.md) (patterns P1 to P15, anti-patterns A1 to A13).

The wireframes are drawn at 1354 × 640, the size that must keep working, in neutral boxes: they fix position and order, not
colour, icons or wording. Those stay with the theme and the brand.

## The idea in one paragraph

One frame with fixed slots. **The stage decides what the slots hold, the selection decides what the inspector shows, and a
feature registers into a slot instead of changing the layout.** The left side is what the job consists of (setup, objects,
operations). The right side is the settings of whatever is selected. Nothing permanent floats over the drawing. One button
exports, one place lists the checks, and the status bar says what the active tool expects next.

## What the six words mean here

| Goal | Rule the layout follows | Checked by |
|---|---|---|
| **Intuitive** | The same kind of thing is always in the same place: lists left, settings right, the next step top right. A selection is edited in one place | F2, F4: no surface hunt |
| **Modern** | Docked, quiet chrome; an inspector that follows the selection; a command palette; no modal dialog for anything that has a preview | P7, P8, P11 |
| **Clean** | Nothing permanent over the drawing; one primary button per screen; details behind a section with a one-line summary | canvas share in F2, F7 |
| **Professional** | Dense but ordered forms with fixed section order; state shown on the row (stale, updating, warning); never a stale result shown as current | P4, P5, A7 |
| **Feature rich** | Every command reachable from the menus and the palette; depth behind Advanced with a count of what is changed | P6, P11 |
| **Extendable** | A new tool, operation kind, check or view is a registration into a slot that already has an overflow rule | [where a new feature goes](#where-a-new-feature-goes) |

## The frame

![The frame: eight fixed slots shared by every stage](../images/workspace/shell.svg)

| # | Slot | Holds | Rule |
|---|---|---|---|
| 1 | **Header** | Menus, Undo and Redo, project name; the stage tabs; search, Checks, *Export G-code…*; window buttons | Undo, Redo and the tabs stay where they are today (A4). On a narrow window the menus fold into `☰` first, then search becomes an icon |
| 2 | **Rail** | The navigator's views as labelled icons (Objects, Operations), and at the bottom the libraries (Tools, Machine) | Always visible. An icon has a label under it (A5). It is what remains of the navigator when that collapses |
| 3 | **Navigator** | The job card (machine, stock, zero) pinned at the top; below it one view: the object and layer tree, or the operation list | Shows what exists. Holds no forms. One view at a time gets the full height (S5) |
| 4 | **Context bar** | Options of the active drawing tool, or the actions that fit the selection (Combine, Align, Fillet, Offset, Array, *Add operation*); the zoom controls at its right end | Docked above the canvas. Overflows by priority into `⋯`, never wraps (S2) |
| 5 | **Tools** | The drawing tools that are modes: Select, Edit points, Line, Rectangle, Ellipse, Polygon, Point, Text, Trim, Measure | Docked, one column: ten tools fit the 500 px the smallest window leaves. Not shown in Preview |
| 6 | **Canvas footer** | View controls of the stage: grid and snap; 2D, split or 3D; the replay. *View ▾* lists the overlays (toolpaths, rapids, badges, guides, …) | View state only: nothing here changes the project |
| 7 | **Inspector** | The settings of the selected thing, or a running task | One at a time, with a header that names it. See below |
| 8 | **Status bar** | Left: what the active tool expects. Middle: selection count and cursor position. Right: toolpath state, estimated time, save state | Three zones that never move (P10). Generator diagnostics go to the tooltip of the state (S8) |

The canvas itself keeps only what is part of the view: rulers, the view cube in 3D, and transient feedback such as menus, drag
guides and the dynamic input beside the cursor.

## What the inspector shows

One rule decides it, in this order:

1. **A running task** (Offset, Array, Fillet, Text, Nest, a generator…): its form, the live ghost preview on the canvas, and its
   buttons pinned at the bottom. Esc cancels. Closing it returns the inspector to what it showed before (F7).
2. **A selected operation** (or several): its settings ([Operations](#operations)).
3. **Selected shapes**: position and size, name and layer, the shape's own properties, and *Used by* with *Add operation*. This
   replaces the selection bar that floats over the drawing today (S2).
4. **A selected check**: what was found, where, and a button that goes to the setting that fixes it (F4).
5. **Nothing selected, or the job card clicked**: Job setup (machine, stock size and thickness, XY and Z zero, material,
   appearance, clamps). In Preview: the job summary.

Rules that keep it calm (A2, A6): the header always says what is shown and for how many things; sections keep their order and
are left out, not moved, when they do not apply; a section remembers whether it was open; a pin keeps the inspector on an
operation while shapes are being picked for it; and a thing has one editor, so no setting is also editable in a dialog.

## Stage by stage

### Design

![Design at 1354 by 640 with one shape selected](../images/workspace/design.svg)

1. The rail switches the navigator between Objects and Operations. Both are available in every stage; the stage only picks the
   default.
2. The job card. Clicking it shows Job setup in the inspector, in any stage (F6).
3. The drawing tools, docked. The active one is filled.
4. The context bar shows what can be done with this selection. With a drawing tool active it shows that tool's options instead.
5. The inspector names what is selected. *Used by* is where a shape meets its operations.
6. The stage tabs carry their number, which is also their shortcut (Ctrl+1, 2, 3).
7. The status bar carries the mouse hints that are drawn over the canvas today.

An empty project shows three actions in the middle of the canvas (*Draw*, with the tool keys; *Import a file*, also by dropping
it; *Open a sample*) and Job setup in the inspector (S9, P15).

### Operations

![Operations at 1354 by 640 with one operation selected](../images/workspace/operations.svg)

1. **Add operation** opens a gallery grouped by purpose (cut: Profile, Pocket, Drill; carve: V-carve, Inlay, Flute; relief: 3D
   relief, Photo; pen: Draw) with a search field and the presets. A kind that cannot be used says why. This replaces the grid of
   nine buttons (S4) and takes the same room however many kinds there are.
2. **The list is the machine order** (P3). A row: colour and number, name, cutter and depth, time, state (up to date, updating,
   stale, warning, error), cut on or off, shown or hidden. Drag or Alt+arrow reorders. A thin line marks where the cutter changes
   (A13). Below the list: operation count, cutters and total time.
3. **The inspector holds the settings in the same six sections for every kind** (P5): *Shapes* (what is cut, the side, whole
   layers), *Tool* (the cutter and its resolved feeds), *Depth* (depth, pass depth, finishing), *Path* (direction, corners,
   clearing, stepover), *Entry and holding* (ramp, lead-in, tabs, start point), *Advanced* (custom feeds, pause, air cut, with a
   count of what is changed). A closed section shows its values in one line, so the whole operation reads without opening
   anything. A value that differs from its default or preset carries a marker and a reset (P6).
4. The operation's own warnings and its result are pinned at the bottom of the inspector, in view while values change.
5. The footer switches the canvas between 2D, split and 3D.
6. Checks is in the header in every stage.

Several operations selected: the same inspector with *Mixed* where they differ, as today's shared card. A shape selected in the
drawing selects its operation, as today.

### Preview

![Preview at 1354 by 640](../images/workspace/preview.svg)

1. The same operation list, now for looking: the eye hides an operation in the view, a click moves the replay to it.
2. The replay controls are the canvas footer of this stage.
3. The inspector has the job summary: *Checks* first, then *What this will do*, then *Output* (work coordinates, split into
   files). G-code and Notes are tabs beside it, as today.
4. **Export G-code… exists once**, in the header (S6, A6, P9). It is the filled button in Preview and a quiet one in the other
   stages. It opens the review that exists today, and it says why when it cannot export.

## Small windows and large text

![A 900 point wide window: the navigator opens over the canvas](../images/workspace/narrow.svg)

1. The rail stays. A click on a view opens the navigator.
2. The navigator lies **over** the canvas and closes with a click outside it. The inspector stays docked, because it is where
   the work happens.
3. The menus are in `☰`; the stage tabs sit beside the project name instead of in the centre.

| Width (points) | Rail | Navigator | Tools | Canvas | Inspector |
|---|---|---|---|---|---|
| 1354 and up | 56 | 264 docked (resizable, 240 to 420) | 40 | 654 and up | 340 (resizable, 320 to 440) |
| about 900 to 1353 | 56 | over the canvas on demand | 40 | 464 and up | 340 |
| 680 to about 900 | 56 | over the canvas on demand | 40 | the rest | over the canvas on demand, from a handle at the right edge |

At 1354 × 640 that gives the drawing 654 × 500 points with nothing on top, against 521 wide today with about half covered while
a shape is selected (S1, S2). At a 1.5 text scale, 1354 pixels behave like about 900 points, so the second row is what a laptop
at large text gets: it is a first-class state, not a fallback.

Today the operations panel hides first and the project panel second. This proposal reverses that order
([D10](#decisions-for-the-maintainer)). The [form rules](workspace.md#form-layout) decide how rows reflow inside the inspector.

## Interaction rules

- **Select, then act.** Geometry first, then the operation or the tool (P2). An action that needs a selection is greyed out and
  says why, as now.
- **One primary button per screen**, filled, in the header. Buttons inside the inspector are quiet, except a task's *Apply*.
- **A task has one footer.** *Apply* and *Close* for tools that can be used again, *OK* and *Cancel* for those that finish, in
  the same place, with Enter and Esc. No task covers the drawing it previews (F7).
- **Managers stay windows.** The tool library, the machine manager and Preferences are centred windows over a dimmed program:
  they are about the setup, not the job. They open from the rail, the menus, the palette and from the control that needs them
  (*Manage tools…* in the tool picker), and they return to the control that opened them (F8).
- **Checks never block and are never a dialog.** The header shows the worst level and the count, with one sign and colour per
  level as [`msg`](../features/interface.md) defines. The banner under the header is kept for messages about the program (a file
  that could not be opened), not for toolpath findings.
- **State is on the thing.** Stale, updating, warning and error are drawn on the operation row and in the inspector header, and
  the status bar says the same for the whole job (P4).
- **Progressive disclosure, one form.** Everything a job usually needs is visible; the rest is in *Advanced* with a count. No
  second "simple" interface (P6, A12).
- **Empty states offer the next step**: an empty project, an empty operation list ("Select shapes, then Add operation"), no
  clamps, no tools that fit.
- **Keyboard.** Every slot is reachable by key (one key cycles navigator, canvas and inspector); the palette lists every action with
  its shortcut; Tab order follows the visual order, as the [acceptance checks](workspace.md#acceptance-checks) require.
- **Text.** Labels wrap or stack, names ellipsize with the full name on hover and focus, and a rail or tab label is a whole word
  in every language. The pseudo-locale is part of every check.

## Where a new feature goes

The point of fixed slots: adding a feature is adding an entry. The registries are the
[editing plan's](editing.md#extension-registries-phases-36); the layout gives each entry a home and an overflow rule.

| A new… | Registers as | Appears in | When there are many |
|---|---|---|---|
| Drawing tool (a mode) | tool descriptor | Tools column, Draw menu, palette, shortcut window | Related tools share a button with a flyout |
| Modify tool or generator | tool descriptor with a selection rule | Context bar when the selection fits, Modify or Generate menu, right-click, palette; its form runs as a task | Context bar overflows into `⋯` by priority |
| Operation kind | operation descriptor with settings | The *Add operation* gallery under its group; the six inspector sections filled from its settings; a row in the list | The gallery scrolls and searches; groups collapse |
| Setting of an operation | setting definition | Its section of the inspector, with marker, reset and multi-edit | Goes to *Advanced* unless most jobs need it |
| Check | check descriptor | The Checks list, the row badge, the export review | Grouped by operation and level |
| Overlay or view option | overlay descriptor | *View ▾* in the canvas footer, View menu, palette | The list scrolls; the two most used stay as toggles |
| Importer or exporter | format descriptor | One Import and one Export entry, drag and drop | Chosen by file type |
| Navigator view | view descriptor | A rail icon with a label | The rail scrolls; rarely used views go behind `⋯` |
| Machine, post, tool library | files, as today | The managers | Search and groups, as today |

What a feature may not do: add a permanent control to the canvas, a button to the header, a new kind of window, or a section
order of its own. That is the [extension proof](editing.md#phase-10--prove-extension-ergonomics-m) seen from the layout.

## What does not change

- The three stages, their shortcuts and the rule that an action switches to its stage.
- One action list behind menus, palette, shortcuts and right-click; `tr` for every string; colours and sizes from the theme.
- Undo and Redo in the header; the project name; light, dark and desktop colours; the brand.
- Background generation, stale marking, the independent read-back checks, and every CAM result: no golden file changes.
- The 2D and 3D views themselves, the view cube, rulers, snapping, the dynamic input, drag reorder, presets, multi-edit, Solo,
  hover links between shapes, paths and operations. They move into a slot; they are not redesigned.
- No docking system and no second layout to maintain ([non-goals](workspace.md#goals-and-non-goals)).

## Decisions for the maintainer

Each is a recommendation with the alternative that was weighed. U0 should produce the number that settles it.

| # | Recommendation | Alternative | Why | U0 settles it with |
|---|---|---|---|---|
| D1 | A right-hand inspector in every stage; the floating selection bar goes | Keep the bar and dock it in the context bar | One editing place; frees the drawing (S2, P7). Costs 340 points of width in Design, where there is room | Canvas share and time in F2 |
| D2 | The operation list moves to the navigator; the selected operation's settings fill the inspector | (a) Keep the cards in place on the right and only fix widths and the button grid. (b) List above form in the right panel | The list stays readable and the form gets the full height at 640 px (S4, P3). The largest change to habits: (a) is the fallback if U0 shows little pain | Scrolls and time in F2 and F5 |
| D3 | Job setup is edited in the inspector, from the job card or with nothing selected | Keep Machine and Stock as a form in the left panel | Reachable from every stage (F6); gives the Objects list its height back (S5). The card stays top left, where the form is today | Stage switches in F6 |
| D4 | Drawing tools in a docked column, actions in a docked context bar | One docked horizontal strip with overflow | Ten modes fit the height and never wrap (S2); the bar changes with the selection, the column does not | Canvas share; tool-finding time |
| D5 | Tool windows run as tasks in the inspector | Keep them floating, but opened beside the drawing | Never covers its own preview (S3, F7). Depends on the tool host of the editing plan, so it lands tool by tool | Window drags in F7 |
| D6 | The third stage is called *Preview*; *Export G-code…* is one header button in all stages | Keep *Export* as the stage name | The stage is where you look and check; the button is the action (F1, P9). Only the label changes: the saved key stays `export` | First-click test in F1 |
| D7 | A labelled rail switches navigator views and is the collapsed navigator | Stacked collapsible sections, as today | One view gets the height; translation-proof; the home for future views | Rows visible in S5 |
| D8 | One Checks entry in the header; the banner is for program messages only | Keep the bar under the header for toolpath warnings | Five surfaces become one list with links (F4, P12) | Surfaces visited in F4 |
| D9 | Status bar in three zones; hints move there from the canvas; diagnostics into a tooltip | Leave as is | Clears the canvas; says what matters at each step (S8, P10) | Review |
| D10 | In a narrow window the navigator collapses first and the inspector stays | Today's order: operations panel first | The inspector is the working surface | Task success at 900 points |
| D11 | *Add operation* is one button with a grouped gallery | Keep a button per kind | Nine kinds already wrap to three rows (S4) | Time to add an operation |

Moving things people know is the main risk (A4). The answer is not a "classic layout" switch, which is a second layout to
maintain, but order and restraint: ship a phase at a time, keep Undo, the tabs, the shortcuts and the job card where they are,
update the tour and the walkthrough in the same change, and list what moved in the changelog.

## How this fits the phases

| Phase of the [proposal](workspace.md#roadmap) | Builds from this page | Decisions it needs |
|---|---|---|
| U0 audit | Runs the [flows](workspace-flows.md#running-the-flows-as-the-audit) and settles the table above | all |
| U1 workspace shell | The frame: header with Checks and one export button, rail, navigator that collapses to the rail, the inspector slot with Job setup, the three status zones, the collapse order | D3, D6 to D10 |
| U2 design workspace | Docked tools and context bar, shape inspector, the empty-project state | D1, D4 |
| U3 operations workspace | Operation list in the navigator, the six-section inspector, the gallery, the [form rules](workspace.md#form-layout) | D2, D11 |
| U4 simulation and export | The list reused in Preview, summary, replay in the footer | D6 |
| U5 interaction consistency | Task footer convention, keyboard paths between slots, empty states, the gallery page of components | D5 |

Coordination: the slots do not wait for the registries. Content can move into a slot hand-wired and be registered later, when
[phase 3 and 4 of the editing plan](editing.md#phases) reach it; tasks in the inspector (D5) follow that plan's tool host, and
generated inspector sections follow the typed settings of the [model plan](model.md#r23-settings-and-resolved-operations). None
of this is ahead of the roadmap's [next change](../../ROADMAP.md#next-change).
