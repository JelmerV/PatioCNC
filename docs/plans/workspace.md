# Workspace and interaction plan

**Design and Operations merged.** The [layout decisions](workspace-layout.md#decisions-for-the-maintainer) were approved on
16 December 2026. See [readiness](#readiness) for the remaining work and the separate finalization PR.

| Page | Holds |
|---|---|
| This page | Scope, what must be true before the work starts, the work packages, how the result is validated, the form rules |
| [Target layout](workspace-layout.md) | Where things go: the frame, each stage, sizes, the decisions and open questions |
| [User flows](workspace-flows.md) | Eight tasks, F1 to F8: the audit's task list and the validation's |
| [Research](workspace-research.md) | How comparable software does it; the patterns and mistakes the layout cites |
| [Interface standards](../engineering/interface.md) | Permanent rules for how anything looks and behaves. They outlive this plan |

## Goals and non-goals

Goals:

1. A UX audit with tasks (draw a sign, add three operations, check and export) timed on the current build, with the friction
   points ranked by how often and how badly they hit.
2. Each workspace keeps working at 1354 × 640 with both panels visible or deliberately on demand, at a 1.5 text scale, and in
   the pseudo-locale, with no clipped text (checked by `scripts/shot-sweep.py`).
3. One interaction pattern per kind of choice (on/off, one of a few, one of many, a number with a unit), drawn from
   `theme::components`.
4. No change to CAM behaviour, file formats or golden outputs.
5. Every [duplicate the layout names](workspace-layout.md#duplicates-this-removes) is gone, and no package leaves an old and
   a new way to do one thing side by side.

Non-goals: a new UI framework, a docking system, themes beyond light/dark/desktop, a redesign of the brand.

Also outside, so that a package cannot grow into them:

- **The project model.** The editor adds no project fields. Cut through shipped independently in #262.
- **The tool host's contract.** The [tool host](editing.md#phase-4--tool-host-canvas-tools-overlays-l) exists (Ext 4). U4c
  changes where its form is drawn (W5), not what a tool is: no change to `ShapeTool`, plans or commits. The tools that keep a
  window of their own (`app::tool_windows::WINDOWS`) stay as they are.
- **Resizable panels** (shipped separately in #264), a density setting, new operation kinds, settings, checks or shortcuts for existing actions.
- **A new visual system.** Keep the existing tokens, scales and components. A needed variant belongs in `theme::components`
  and the gallery. U5 may make focused adjustments to existing semantic surface, layer-default and material appearance tokens
  if screenshots show a conflict with the standards; no brand redesign, new token system, user-assigned color migration or
  CAM change. Review both modes, contrast and viewport legibility.

## Before the work starts

1. **U0 is done** and its numbers are in the flows page; every "(hypothesis)" there is confirmed with a picture, deleted, or marked as not measurable without a newcomer.
   The maintainer chose [how it is run](workspace-flows.md#running-the-flows-as-the-audit): an agent measures every flow on
   current `main`, the maintainer times F1 and F2. See the accepted baseline below.
2. **Decisions W1 to W13 are approved** (16 December 2026, in the layout page). An audit number may still overturn one; the
   affected package is then re-planned before it starts, not during.
3. **The editing phases this plan assumes have merged:** Ext 5 (generators) and the rest of Ext 7c (every operation kind on
   `ResolvedOp`). The maintainer's instruction is to plan as if both are in; confirm on `main` before claiming U3a.
4. **Q3 has a bounded validation plan.** U3a is the first authorized implementation package to prove the inspector width;
   U1a and U2a wait for that result. Done: 360 points passed. U0 can collect evidence but cannot claim the new form is proven.
5. **U4a waits for two core steps**: the checks registry of [Ext 6](editing.md#phase-6--importers-import-passes-and-checks-m)
   and structured diagnostics ([R4.1](cam.md#r41--structured-diagnostics-and-cancellation)), so that every finding can name
   its operation and field. They can run in core while U3a to U3c are built; U4a, U4b, U4c and U5 do not start before them.
6. **Order against the roadmap.** This work starts when the maintainer authorises the sprint and the
   [roadmap](../../ROADMAP.md) says so. U1 to U4 edit `gui/src/main.rs`, `gui/src/csd.rs` and `gui/src/panels/`, so they do
   not run beside an editing-plan phase that owns the same files (the importer dispatch of Ext 6 among them).

## Roadmap

A phase is one or more packages. Each package is one [work contract](../engineering/development.md#work-contract) and one PR;
its row gives the contract's scope, the files it is expected to own, and the acceptance that is its gate. *Owns* is confirmed
against open PRs when the contract is claimed.

| Package | Scope | Expected to own | After | Gate, besides the [common one](#every-package) |
| --- | --- | --- | --- | --- |
| **U0** (merged #203) audit | Run F1 to F8 on the current build over [the matrix](#the-matrix); record the measures; rank the friction. No code | `docs/plans/workspace-flows.md`, pictures under `docs/images/workspace/` | – | The numbers recorded; reviewed by the maintainer; a decision the audit overturns is marked again |
| **U1a** (merged #219) frame | A panel that does not fit opens over the canvas from its header toggle instead of vanishing; the navigator gives way first (W10); the header folds in the stated order. Panel contents unchanged; derive fit from actual widths and the U3a target budget | `gui/src/csd.rs` (`fit_panels`), `gui/src/main.rs`, `gui/src/wsui.rs` | U0, U3a | A table test of docked / on demand for the three width rows, both inspector candidates, Preview without the tool column, and scales 1 and 1.5; at 680 wide Checks and Export remain accessible; sweep states at 960 and 680 wide |
| **U1b** (merged #209) status bar | Three zones (W9); tool hints and the selection count leave the canvas; generator diagnostics move to a tooltip | `gui/src/panels/dialogs.rs` (`status_bar`), the hint drawing in `gui/src/canvas/` (since Ext 4c also the tools in `gui/src/canvas/tools/`) | U0 | The zones start at the same x in all three stages (test); no hint text inside the canvas rectangle (`panels::status::tests`, not `audit.rs`) |
| **U3a** (merged #216, #217) form rows, with Ext 7d | One package with [Ext 7d](model.md#r23-settings-and-resolved-operations) (form reuse), so the cards are rewritten once: the operation settings are drawn by the shared `FieldKind` renderer (`gui/src/fields.rs`) from `Setting::spec`, the renderer follows the [form rules](#form-layout) at the inspector width this package proves (Q3), and `multiopui` uses the same specs. The row helpers that take a pixel width (`dv_w`, `dl_w`, `combo_w`, `spin_arrows`) lose their callers and are deleted. May be split by card family, with the [split of `cards/mod.rs`](structure.md#s2--split-oversized-production-modules-m-each-one-file-per-pr); the last PR deletes the helpers | `gui/src/panels/project/cards/`, `gui/src/panels/flutecard.rs`, `gui/src/fields.rs`, `gui/src/multiopui.rs`, `gui/src/widgets.rs`, `RIGHT_W`, the core setters of 7d | U0, Ext 7c complete | The first two [acceptance checks](#acceptance-checks); no caller of the four helpers; Ext 7d's gate (card rows fixture unchanged, multi-edit tests) |
| **U3b** (merged #205, #217) core tables | `opkind`: the section of every setting. A function giving each operation's [state](workspace-layout.md#operation-states) from stale operations and findings. No GUI change | `src/opkind.rs`, one new core module | U0 | Every row of `Setting::ROWS` has exactly one section; the state's precedence table; no golden change |
| **U2a** (merged #224) inspector in Design | Design gets the inspector (W1, W3): the Shapes and Job setup subjects, the job card, the navigator at its final width. Deletes the selection bar over the canvas and the Machine and Stock form on the left | `src/workflow.rs`, `gui/src/canvas/handles.rs`, `gui/src/panels/project/mod.rs`, `gui/src/panels/stock.rs`, `gui/src/objlist.rs` | U1a, U3a | With a shape selected at 1354 × 640, only handles are drawn inside the canvas rectangle; every field of the old bar and form is reachable (listed in the PR); Tab order test |
| **U2b** (merged #241) tools and context bar | The drawing tools in a docked column and the actions in a one-row context bar with overflow (W4); the header uses the same `⋯` overflow below its last fold (left open by U1a); canvas modes (tabs, rotate, edit points) use the bar; zoom moves into it; Undo and Redo leave the toolbar; the empty project's three actions | `gui/src/canvas/palette.rs`, `gui/src/canvas/tabs.rs`, `gui/src/canvas/handles.rs` (the mode bar), `gui/src/zoomcard.rs` | U2a | The bar's height is one row from 680 to 1920 wide; `components::floating_bar` has no caller and is deleted with its gallery entry |
| **U3c** (merged #252) operations | The operation list in the navigator, the Operation subject with its sections and pinned result, the gallery (W2, W11, W12, W13); states on the rows. Deletes the nine-button grid, the cards as a list and the stock summary card | `gui/src/panels/project/operations.rs`, `gui/src/panels/project/cards/mod.rs`, `gui/src/multiopui.rs`, `gui/src/opdrag.rs` | U2b, U3a, U3b | The third [acceptance check](#acceptance-checks); at least eight rows of a ten-operation job visible at 1354 × 640; reorder by keyboard; clicking shapes with an operation active leaves the inspector on it (test); F3 layer assignment and F8 contextual tool picker remain reachable |
| **U4a** checks | One Checks list opened from the header (W8); a finding selects its operation and shows the place. Deletes the centred findings window and the findings in the bar under the header | `gui/src/checkui.rs`, the header's Checks control | U1a, U3c, Ext 6 (checks registry), R4.1 | One shared findings list; header, row, inspector, summary and export review use counts/links, canvas markers and field-local guidance as appropriate; no duplicate full list; a finding focuses the relevant field when available (F4) |
| **U4b** preview | The Job summary in Preview; the navigator list replaces the Export panel's own; one *Export G-code…* (S6); the label *Preview* with the saved key unchanged (W6); the tour's texts; Job setup task in Preview | `gui/src/panels/mod.rs` (`right_panel`), `gui/src/exportui.rs`, `src/workflow.rs`, `gui/src/tour.rs` | U4a | One control for the export action on screen in every stage (`audit.rs`); a layout saved before the change opens in the same stage; existing export safeguard tests unchanged; Job setup opens and returns without a stage switch or stale replay (F6) |
| **U4c** tool tasks | A tool of the tool host runs as a task in the inspector with its buttons pinned at the bottom, instead of in a window over the drawing (W5); one footer convention; Esc and right-click close as today; the previous inspector subject returns when the task ends. The tools in `WINDOWS` keep their windows | `gui/src/toolhost.rs`, the inspector's task slot | U2a, U4b | With Offset open at 1354 × 640 no window covers the canvas and the whole selection is visible; the tool-host tests pass with the new place; no window drag in F7 for a hosted tool |
| **U5** consistency | Toggles, help, focus order, empty states and necessary targeted token refinements across the stages against the [standards](../engineering/interface.md); the [validation](#validating-the-whole) run; the [feature reference](../features/interface.md), the tour and the walkthrough brought up to date; this plan retired by the [document skill](../../.agents/skills/document/SKILL.md) | docs, `gui/src/gallery.rs`, `gui/src/tour.rs`, existing theme tokens if needed | all | The validation passes; the gallery shows every variant in use; any token changes have before/after light and dark screenshots and contrast checks |

**What can run side by side.** After U0 and authorization, U3a (width proof), U3b (core tables) and U1b (status bar)
may run in parallel only after confirming file ownership, including canvas hints, shared widgets, audit files and locales.
U3a → U1a → U2a → U2b → U3c → U4a → U4b → U4c → U5 is the integration chain; U3b must also finish before U3c,
and U1b before U5. A package claiming an overlapping file waits or coordinates an explicit handoff.
One contract at a time edits `gui/src/main.rs`, `gui/src/csd.rs`, `gui/src/panels/mod.rs`, `src/workflow.rs`,
`gui/src/tour.rs`, the state list of `scripts/shot-sweep.py` and the locale files; a package that needs one of them outside
its turn waits or hands the line to the owner.

### Every package

- **Replaces, never adds beside.** The old control, panel, helper, test and sweep state go in the same PR. The layout tests
  that assert today's widths change with the layout, with the reason in the commit.
- **Stays usable.** After each package the build does every flow F1 to F8; no package depends on a later one to be reachable.
- **Is looked at.** The PR carries pictures of every state it touches, light and dark, at 1354 × 640 with text scale 1 and
  1.5, and the list of sweep states that changed with the reason for each. The sweep's baseline is updated in the same PR.
- **Leaves the project alone.** `git diff -- tests/data tests/golden` is empty. A package that would need a golden change has
  left its scope.
- **Is checked** by the [verification matrix](../engineering/testing-and-performance.md#verification-matrix) row of what it
  touches, and reviewed [independently](../../.agents/skills/independent-review/SKILL.md) against the layout page: a
  *required* line that is not met is a finding; a *recommended* line that is not followed needs its reason in the PR.
- **Does not grow the two large files.** `gui/src/csd.rs` and `gui/src/panels/project/cards/mod.rs` are over the size limit
  already; new code for a slot or a section goes in its own module.

### Flow ownership

| Flow | Implementation and gate |
|---|---|
| F1 | U2b empty state; U4b Preview/export and tour; U5 first-click and safe completion |
| F2 | U2a/U2b canvas and selection; U3a/U3c operation form/list; U5 complete job |
| F3 | U2a/U3c preserve layer links, assignment and import/cleanup actions; U5 discovery check. New import summary/actions are follow-up unless approved separately |
| F4 | U3b state and U4a shared checks, navigation to cause and field; U5 fix-and-recheck |
| F5 | U3c multi-edit, reorder, active inspector and presets; U5 ten-operation task |
| F6 | U2a/U3c/U4b job card and setup in every stage; U3a depth reference; U5 no stage switch and stale/export checks |
| F7 | U2b preserves preview and existing tool access; U4c moves hosted tools into the inspector with one footer; U5 measures obstruction. The tools in `WINDOWS` are verified for no regression only |
| F8 | U3c/U2a preserve contextual library access, eligibility and reasons; U5 verify return/selection. If selecting a newly added item needs a separate behavior change, record it for follow-up rather than silently expand scope |

For U5 capture full-workflow screenshots at meaningful checkpoints (selection, edit, checks, preview/export and narrow-panel
use), in light and dark and representative scale/locale combinations; assess the transitions on a real build, not only isolated
widget rectangles. Each package covers the flow checkpoints it changes.

### The matrix

| | Values |
|---|---|
| Window | 1354 × 640, 1354 × 820, 1920 × 985; for U1a also 960 and 680 wide |
| Text scale | 1, 1.25, 1.5 |
| Mode | light, dark |
| Language and units | English, Italian, the pseudo-locale; millimetres, decimal inches, fractional inches |

A package runs the rows its change can affect and says which. U0 and U5 run all of it.

### Validating the whole

In U5, on the build that has every package:

1. F1 to F8 are run as in U0 and the numbers set beside U0's. Compare task completion, wrong turns, safety errors, clicks, stage switches and scrolls against U0, and elapsed time for F1 and F2 (the flows U0 times).
   An additional interaction is acceptable only if its demonstrated discovery, safety or overall efficiency benefit is recorded
   and accepted by the maintainer; no regression in safe task completion. These layout targets still apply: F6 needs no stage switch; F4 visits one findings surface; the export action has one
   control; with one shape selected at 1354 × 640 the drawing is at least 650 points wide with no panel or bar over it.
2. `scripts/shot-sweep.py --full` passes, and its pictures are read by a person against the
   [standards](../engineering/interface.md), not only compared.
3. Every line of [the duplicates table](workspace-layout.md#duplicates-this-removes) is closed.
4. The maintainer walks F1 and F2 on a real build. The audit's numbers decide whether W2 stays; a flow that got slower is a
   finding to investigate with the interaction-cost evidence, not an automatic failure or a matter of taste. Record any
   accepted trade-off explicitly. For deferred changes (the tools that keep their own window in F7, Q1, Q2), verify no regression rather than claim the deferred target.

## Risks

| Risk | Mitigation |
|---|---|
| Layout changes break the many GUI layout tests (panel widths, header fit, the documented canvas origin) | Change the tests with the layout, package by package, saying why in each commit |
| A workflow change surprises existing users | U0 measures first; W2 has a stated fallback; the tour and the feature reference change in the package that changes the screen |
| The work grows into a framework or a model change | The outside list above; new pieces go in `theme::components` and the gallery, nowhere else |
| The operation form does not fit a narrower inspector | U3a proves the width before U2a and U3c depend on it; 400 is the stated second choice |
| The two-panel Operations stage is worse for someone who liked the cards | F2 and F5 are measured before and after; the fallback is to keep the cards and re-plan U3c, U4 and their dependent gates before implementation |
| Collisions with the editing plan in `main.rs` and the panels | Not started beside a phase that owns the same files; the serial files have one contract at a time. U3a and Ext 7d are one package |
| The chain stalls at U4a while Ext 6 and R4.1 are open | Start both in core when U3a starts; U1a to U3c do not need them |
| Saved layouts and scripted screenshots refer to today's panels (`left`, `right`, the step key `export`) | Keys keep their names; only labels change. U4b tests a layout saved before the change |

## Readiness

The [accepted audit](workspace-flows.md#u0-audit-results), [foundations](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-foundations/forms.md)
and [editor packages](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-editor/editor.md) are on main. The
[finalization record](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-editor/finalization.md) covers follow-up #265 and the nine-row regression gate.
The [Ext 6 checks registry](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-ext6/import.md) and [R4.1 diagnostics](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-diagnostics/diagnostics.md)
have merged. U4a is next in dependency order, after the [groups and layers sprint](groups-and-layers.md) (maintainer, 22 December 2026). U4b, U4c and U5 still follow in sequence and require separate authorization.

Decided then: W1 to W13 approved as recommended, with W5 brought into this work as U4c now that the tool host exists; U3a and
Ext 7d are one package; U4a waits for Ext 6 and R4.1; the audit is measured by an agent and timed by the maintainer on F1 and
F2 (Q4); when a choice helps one person and costs another, the [small-shop regular](workspace-flows.md#who-the-flows-are-for)
wins; Q1 and Q2 are [proposed follow-ups](product.md#after-the-workspace-work). Q3 is answered: 360 points holds the
operation form (U3a's [width proof](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-workspace-foundations/forms.md#inspector-width-proof), 18 December
2026), at the cost of labels above their controls in about a third of the form sections at text scale 1 in English and
Italian. U0 recorded walkthroughs and maintainer observations. A newcomer study and clean F1/F2 timings remain unavailable.

## Form layout

1. **Measure before placing a row.** Use the width inside the card after padding and any scroll bar. Measure translated labels and units at the actual font and scale. Give related rows a shared label column while the required controls fit. When two controls compete for space, move the second to its own row. If a single label and control still cannot fit together, place the wrapping label above the control. Use one layout calculation for the section so adjacent rows reflow together.
2. **Protect numeric values.** Size a numeric control for the formatted current value, representative limits for its range, the full stepper area, and edit padding. Render the value at the configured display precision. Fit a longer value by growing the control or switching the row layout. Use the editor’s horizontal scrolling for long expressions while typing. A stored 10.5 displayed with sufficient precision must read 10.5 in both the field and any readout. Preserve inch fractions, unit input, keyboard stepping, and the existing Enter and Esc behavior.
3. **Keep a field’s parts together.** Put the unit directly beside the value or in a reserved suffix cell. Reserve a consistent reset slot where resetting is available. Preserve alignment when a reset button appears and preserve widget identity and tab order when resizing crosses a layout breakpoint. Keep disabled control reasons available through keyboard focus and pointer interaction.
4. **Give each text type a fitting rule.** Wrap labels, validation messages, and help prose. Ellipsize names in lists and pickers, with the full name available on focus and hover. A numeric value uses the numeric layout rules. A critical warning wraps and remains readable.
5. **Use consistent spacing.** Start with 8 egui points between label and control, 4 between rows, and 12 between sections, following the active theme and scaling. Keep controls at least as tall as the theme’s standard interaction height. Make the section heading and spacing carry the grouping.

## What appears by default

| Content | Default placement |
|---|---|
| Inputs needed to set up or run the operation | In the form, grouped by the task the user is doing |
| Validation or a decision the user needs to act on | One concise message at the affected setting. Use the existing Checks surface for job-wide findings and for navigation to the full details |
| A generated result the user needs to interpret the settings | A compact label and value or short status near those settings |
| Help explaining a control, its limits, or keyboard shortcuts | Contextual help available on hover and by keyboard through the control or a focusable help affordance |
| Infrequent settings that change the operation | Advanced options. The collapsed header shows the count of active overrides. Keep consequential modes such as Air cut visible in the card header when active |
| Tool specifications, generator reasoning, or resolved feeds | Tool details or toolpath details, shown when opened. Keep existing edit controls available from their owning section |
| Editable project notes | The project Notes tab |

Give a fact one primary location in each view. Shared findings can link to the same details from several views. Use short labels and direct wording such as “Floor 5.25 mm” and “End mill skipped · floor too narrow.” Let messages wrap where the available width requires it. Explain successful defaults through labels and values. Reserve sentences for decisions, errors, and actions.

## Acceptance checks

- At the three window sizes of [the matrix](#the-matrix), fields, labels, units, and reset actions stay inside the inspector and avoid horizontal scrolling. Repeat at text scale 1.25 and 1.5. Test metric, decimal inch, and fractional inch display in English and Italian, with a long tool name. Use representative values `10.5 mm`, `0.2067 in`, and `15 31/32 in`, plus negatives where supported. Verify rendered numeric text and its bounds, including the text drawn inside the control. A test of the outer widget rectangle alone can miss the original defect.
- Tab and Shift+Tab traverse each group in visual order before and after the layout stacks. Enter applies edits, Esc restores the starting value, stepper arrows retain their behavior, and closing a disclosure returns focus to its header if focus was inside. Verify help and long names with keyboard navigation.
- With Advanced options collapsed, Wall stock stays behind the disclosure and its active count updates. The V-carve card has no tool-spec paragraphs in its default view. Test eligible clearing, wall stock and reversed order, an oversized end mill, a narrow carve that never reaches the floor, stale generation, and an export-blocking finding. Check that the warning and its action remain visible with explanatory help turned off.
- Extend the focused assertions in `gui/src/audit.rs` and the existing widget tests. Start with one V-carve fixture, one two-tool operation, and one shared numeric widget test. Capture collapsed and expanded V-carve screenshots with `scripts/shot.sh` at minimum width. Use the broader operation-card and dialog audit when migrating a shared component or finishing a group of screens. Run the existing export safeguards and targeted V-carve goldens when wiring generated summaries.
