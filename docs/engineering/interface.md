# Interface standards

The rules every change to the desktop app follows, whatever plan it belongs to: [where things go](#where-things-go) and what any
of it must look and behave like. The person who decides between two good answers is in the [product page](../product/README.md).
Shipped behaviour is in the [feature reference](../features/interface.md), the brand in
[`assets/brand`](../../assets/brand/README.md).

Most of this is already true of the app and kept so by tests. A rule marked **(lint)** fails a test when broken; the others
are for the author and the reviewer. Where a rule and the code disagree, the finding goes to the maintainer: do not "fix" the
app towards this page, or this page towards the app, inside an unrelated change.

## Where the values live

One source each. Use the name, never a number of your own.

| What | Source | Kept by |
|---|---|---|
| Colour roles (surfaces, text, lines, accent, status, controls), per mode and colour choice | `gui/src/theme/tokens.rs` | `lints/colour.rs` **(lint)**; contrast tests in `tokens.rs` |
| Functional colours of the drawing and the 3D view (operations, materials, rapids, grid) | `gui/src/theme/viewport.rs` | listed exceptions in `lints/colour.rs` |
| Spacing, radii, line widths, icon tiers, button sizes, type scale, control height | `gui/src/theme/style.rs` | `lints/style.rs` **(lint)** for radii and icon sizes |
| Shared controls (buttons, toggle, field, slider, section header, help mark, empty state) | `gui/src/theme/components.rs`, number and length fields in `gui/src/widgets.rs`, form rows (label, control, unit, reset) and the numeric control sized to its text in `gui/src/fields/` | the gallery (`PATIOCNC_COMPONENT_GALLERY=1`), `lints/style.rs` |
| Actions, their names, shortcuts and stage | `gui/src/app/actions.rs` (`ACTIONS`) | the tests beside the list |
| Why a control is unavailable | `why` in core | `lints/disabled.rs` **(lint)** |
| Saying that a blocked action did nothing | `App::blocked` in `gui/src/app/blocked.rs` (the message bar) | the tests beside it |
| Text | `tr`, `tr_f` | the source lints and the i18n tests |

A new value is a change to the scale, reviewed as one, not a literal at the place of use. A new shared control goes in
`theme::components` with every state in the gallery; make one when two places have the same job, not when they only look alike.

## Where things go

One frame with fixed slots. The stage decides what the slots hold, the selection and explicit tasks decide what the inspector
shows, and a feature registers into a slot instead of changing the layout.

| Slot | Its one job | Rules |
|---|---|---|
| **Header** | The program and the job as a whole: menus, Undo and Redo, project name, stage tabs, search, Checks, *Export G-code…*, panel toggles | When narrow, in this order: the menus fold into `☰`, the project name hides, Undo and Redo go, *Export G-code…* becomes an icon, the tabs become numbers, Generate goes, then the palette. Checks and Export never go |
| **Navigator** (left) | What the job consists of: the job card, from two sheets on the list of sheets (the active sheet is that of the inspector, the 3D view, the replay and the G-code; picking a part, an operation or a sheet in the drawing makes its sheet active too), then *Objects* or *Operations* | No forms. The stage picks the view on entry; a switch by hand is remembered per stage |
| **Context bar** | What can be done to the selection, the options of the active tool, or where the replay is | One row at every width; what does not fit goes into `⋯` by priority |
| **Tools** | Choosing a drawing mode | One column in Design and Operations, none in Preview |
| **Canvas footer** | How the view is shown | View state only |
| **Inspector** (right) | The settings of one thing, or the open tool with its buttons pinned at the bottom | See below |
| **Status bar** | What the active tool expects; where the cursor is; time and save state | Three zones that never move |

**The inspector's subject**, the first that matches. An open tool comes before all of them and gives the place back when it ends.

| Stage | Subject |
|---|---|
| Design | selected shapes, else Job setup |
| Operations | the active operation or operations, else selected shapes, else Job setup |
| Preview | Job setup when it was asked for, else the Job summary (Summary, G-code, Notes) |

An active operation keeps the inspector while shapes are clicked in the drawing. The job card opens Job setup in any stage without
leaving it. Sections keep one order, are left out and not moved when they do not apply, and remember whether they were open.
The sections of an operation are in `src/opkind/section.rs`, its states in `src/opstate.rs`, both in core with tests.

**Sizes** (`gui/src/frame.rs`), in points at text scale 1: navigator 264, inspector 360, tools 40, the drawing at least 520. Both panels
are docked from 1184 (Preview 1144) and the inspector alone from 920 (Preview 880); below that a panel opens over the drawing from its
toggle, one at a time. A panel can be made wider by hand.

**Where a new feature goes.** It adds an entry to its [registry](../plans/editing.md#extension-registries-phases-36), never a layout.

| A new… | Appears in | When there are many |
|---|---|---|
| Drawing tool | Tools column, Draw menu, palette | Related tools share a button |
| Modify tool or generator | Context bar, its menu, right-click, palette; its form in the inspector | The bar overflows into `⋯` |
| Operation kind | Its group in the gallery; the shared sections; a row | The gallery scrolls and searches |
| Setting | Its section, with reset and multi-edit | Advanced unless most jobs need it |
| Check | The Checks list, the row's state, the count in the summary and the export review | Sorted by severity |
| View option | The canvas footer's menu, View menu, palette | The menu scrolls |
| Navigator view | A third position of the switch | From four, a rail of icons |

A feature may not add a permanent control to the canvas or the header, a new kind of window, or a section order of its own.

**What appears by default.**

| Content | Place |
|---|---|
| What is needed to set up or run the operation | In the form, grouped by task |
| A decision or a fault to act on | One short message at the setting; the Checks for the whole job |
| A result that explains the settings | A label and a value near them ("Floor 5.25 mm") |
| Help, limits, shortcuts | On hover and keyboard focus of the label and the control |
| Rare settings | Advanced options, with the number in use on the switch |
| Tool data, resolved feeds, the generator's reasons | Behind their own disclosure |

## Form rows

`gui/src/fields/row.rs` lays out a section in one calculation; use it, not a layout of your own.

1. Labels share a column while the controls fit; two controls that compete for room take a row each; a label that still does not fit
   goes above its control. The whole section changes together.
2. A numeric field is as wide as its largest formatted value and its arrows. A number is never cut, shrunk or shown with fewer digits.
3. The unit stays beside the value, and the reset has a place that is there before the button is.
4. Labels, messages and help wrap. Names in lists and pickers may be cut with `…` and are whole on hover and keyboard focus.
5. 8 points between label and control, 4 between rows, 12 between sections, times the text scale.

## Visual rules

1. **Neutral foundation.** Surfaces are the neutral greys and charcoals of the tokens. The accent (Petrol on light, Jade on
   dark) marks only: the selection, keyboard focus, the one primary action, the active stage and tool, and links. Never tint the whole window or use accent as the resting background of a panel, header or row. A subtle,
   semantic selection fill is allowed; it must not compete with the drawing.
2. **Surfaces before lines.** Group with a surface step, spacing, alignment and type weight. A line is allowed where it does a
   job: the boundary of an input, one hairline between two slots of the frame, the focus ring, a table's header rule. Prefer quiet text or low-contrast filled buttons over repeated outlines; reserve a prominent fill for primary actions. No card inside a card: inside a panel there is at most one raised level.
3. **Colour means something.** Status uses the four status roles, each with its own sign, wherever it appears (`msg.rs`).
   Operation and layer colours identify things in the drawing; in a panel they are a swatch or a small badge beside the name,
   never a fill, a header band or coloured text. Nothing is told by colour alone: a state has a sign or a word as well.
4. **One scale.** Spacing, radius, control height, icon and button sizes and type sizes come from `style.rs`. Type sizes are
   relative to the body size so a larger desktop font scales everything; a fixed width multiplies by `text_scale`.
5. **Compact.** This is engineering software on a desktop: the standard control height, single-line rows, no hero spacing.
   Density never goes below the smallest button size of the scale, and a row's text is never shrunk to fit.
6. **Quiet chrome.** What frames the work (bars, panel headers, list rows at rest) is lower in contrast than the work. Use at most one visually dominant primary action per interaction context; quiet filled controls and active tool/stage
   indicators are not competing primary actions. An icon-only control is for the tool column, a list row and a view control; anywhere else a
   control has a word.
7. **Both modes are designed.** Every role has a light and a dark value chosen for that mode, and every screenshot check runs
   in both. The drawing and the 3D view keep their functional colours in both.
8. **Plain.** Flat fills, radii from the scale, no gradient, no decorative shadow: a shadow only says "this lies over
   something" (a menu, a popover, a panel opened over the canvas).
9. **The brand stays small.** The mark in the header, the brand panel of the setup assistant, the accent. The user's drawing is
   the most colourful thing on screen.

## Layout rules

1. **The canvas comes first.** Chrome is docked beside the drawing. Only what the user just asked for, or what belongs to the
   view itself, is drawn over it: a menu, a tooltip, drag feedback, the typed value at the cursor, rulers, the view cube.
   The notices (`notices.rs`: a message, the crash report) also lie over its top edge, so that they never move or resize it.
   They and the view cube lie under every window.
   What the toolpath checks find is in one place only: the header's Checks button counts it and opens the list beside the
   inspector (`checkui/`), which stays open while the drawing and the form are used.
2. **A thing has one place, and a place has one job.** Give each function a primary home in the current context. Menus, the palette, shortcuts
   and the right-click menu invoke the same action of `ACTIONS`. A second visible entry needs a distinct workflow benefit
   and a shared action/state; do not repeat entire editors or lists.
3. **Nothing moves by itself.** Keep common controls in predictable positions; disable temporarily unavailable actions with a reason. Context-specific
   controls can appear or disappear within a stable slot when irrelevant; reserve space only where it avoids disruptive shifts.
4. **Common first, the rest one step away.** What most jobs need is visible; rare settings are behind one disclosure that
   shows how many are in use; a setting that is on is always shown.
5. **Every state is designed**: nothing there yet, nothing selected, one, several, mixed values, incomplete, working, failed.
   An empty state says what is missing and where to add it.
6. **Sizes.** Every screen works at 1354 × 640 and at a 1.5 text scale, in the pseudo-locale, in millimetres and fractional
   inches, without clipped text or a horizontal scroll bar. Below that the window degrades in a stated order down to
   680 × 360. The one word that goes at 1354: the header's Checks button shows errors and warnings together in the
   place of its word (one of them fits beside it). Its accessible name and tooltip stay.

## Interaction rules

1. **Known patterns before clever ones.** Select, then act. Enter confirms, Esc cancels and restores, Tab follows the visual
   order, Shift adds to a selection, Ctrl toggles in it. A new tool uses these or says in its plan why not.
2. **Shared gestures.** Reuse the canvas snapping and modifier policy, not tool-local key handling. Shift constrains a move;
   Alt or Ctrl/Cmd suspends snapping for ordinary movement. For centered resizing (`snap::Policy::CentreBox`), Alt sets the
   center anchor and Ctrl/Cmd bypasses snapping. Preserve the existing selection, placement and transform conventions and
   their tests (`gui/src/canvas/handles.rs`, `gui/src/canvas/interact.rs`); any change is an explicit interaction decision.
   A dialog ends with **Cancel** and then the main button, at the bottom right (`csd::footer`), words without an icon: Enter presses the main
   button, Esc closes only the window in front. A tool in the inspector has **Apply** and **Close** at the bottom left.
3. **On the drawing and by number.** What can be dragged can also be typed, and the typed value shows its unit.
4. **Say what is happening.** Hover, selection, snapping, a preview, an invalid entry and a running calculation are each
   visible at the place they concern, within the same frame.
5. **Show before commit.** A change with a result on the drawing is previewed there and applied exactly as shown
   (`preview.rs`).
6. **Keep the user's context.** Changing stage, opening a panel or finishing a tool keeps the selection, the zoom and pan, the
   scroll position and which sections are open.
7. **Do not interrupt.** A window that blocks the rest is for: losing data (confirm), the operating system's file dialogs, the
   managers (tools, machines, preferences), first-run setup, and a failure that stops the program. Everything else is in place.
   Warnings alone do not block; existing core export-blocking findings and safety confirmations remain enforced.
8. **Everything can be undone.** A change to the project uses the shared document edit/history API (currently `App::edit` or `App::edit_continuous`,
   subject to the [editing plan](../plans/editing.md)), so one user action is one undo step with a name. View state is not in the undo history.
9. **Reachable without memory, fast with it.** Every action is in a menu and in the palette with its shortcut shown; nothing
   is reachable only by a shortcut or only by right-click.
10. **Accessible.** Text reaches 4.5:1 and the parts of a control 3:1 on their surface; every control is reachable and usable
   by keyboard with a visible focus ring; a greyed-out control gives its reason to the pointer and to the keyboard.
   Tab goes down the navigator and then the inspector (`frame::tests::tab_order`); from the drawing it enters an open tool or the
   Checks list first. A tool and the form of an operation keep it until Esc. What is in the header, the bars and the drawing is
   reached by its shortcut, the menus or the palette, not by Tab.
   One exception: the lines of the G-code are for the mouse, since Tab would stop at each of thousands. The time slider under the
   replay walks the program with the arrow keys once it is clicked.
   Trying a blocked group, inlay or Modify action by key, palette, click or drag puts the same reason in the message bar.
11. **One word for one thing.** What cuts is a **tool**, never a "cutter"; a kind of tool keeps its name (end mill, V-bit, downcut bit).
   **Delete** takes something out of the project or a list. *Remove* is only for what stays elsewhere: a shape taken out of an
   operation, an array that leaves its originals.

## Rules for a CAM program

1. **Never show an old result as current.** An operation whose inputs changed is marked until its toolpath is made again, and
   export never uses an old one.
2. **The order on screen is the order at the machine.** Reordering is explicit and is one undo step.
3. **A number has a unit and a reference.** Lengths and speeds show their unit; a depth or a height says what it is measured
   from; the zero in use is visible wherever a coordinate is.
4. **A finding says what, why and what to do**, names the operation and shows the place. Wording is direct ("Depth 20 mm is
   deeper than the 12 mm stock") and never blames.
5. **Looking never changes what is cut.** Hiding, Solo and the view options are view state. What is not cut is said in words.
6. **The simulation is a replay of the exported program, not proof the machine will do it.** No wording may suggest more.

## Building it

- **Decisions in core.** What an action does, whether it is available, what state an operation is in and which settings a kind
  has are decided in `src/` with a test; the GUI draws the answer ([architecture](../architecture/README.md)).
- **Register, do not wire.** A new action, tool, operation kind, setting or check enters through its list or registry
  ([editing plan](../plans/editing.md#extension-registries-phases-36)); it does not add an `App` field, a hand-written menu
  branch or a layout of its own.
- **One system.** A change that replaces a control, a panel or a helper removes the old one in the same change. A helper that
  takes a pixel width or a colour as an argument is legacy: do not add callers.
- **Layout changes leave the project alone.** A change to where things are drawn does not touch the model, the toolpaths or a
  golden file.

## Checking it

A change to the window is looked at, not only tested ([screenshots](../screenshots.md)):
`scripts/shot.sh` for the state that changed, `scripts/shot-sweep.py` when several windows change, in light and dark, at the
smallest window and at a 1.5 text scale, with the pseudo-locale when text or widths changed. A full pass takes 1354 × 640,
1354 × 820 and 1920 × 985 at text scale 1, 1.25 and 1.5, in English, Italian and the pseudo-locale, in millimetres, decimal and
fractional inches; `panels::tests::width_proof` holds the operation card to those. A missing picture is a failure. Review complete affected workflows as well as individual widgets; check that a user
can find the next action and retain context. An exception to a design rule must state the workflow benefit and evidence in the
PR; it is not permission to bypass safety, accessibility or existing lint gates.
A new shared control or variant appears in the gallery in the same change.
