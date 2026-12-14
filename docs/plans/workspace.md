# Workspace and interaction proposal

**Unapproved.** Nothing here is built until the maintainer has run the audit (U0), taken the
[layout decisions](workspace-layout.md#decisions-for-the-maintainer) and authorised a sprint. The second specification review
is recorded [below](#readiness).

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

- **The project model.** No new field on an operation or a shape: no switch that turns an operation off, no depth that follows
  the stock ([Q1, Q2](workspace-layout.md#open-questions)).
- **The tool host.** Modify tools keep their windows until the [editing plan](editing.md#phase-4--tool-host-canvas-tools-overlays-l)
  moves them (W5).
- **Resizable panels**, a density setting, new operation kinds, settings, checks or shortcuts for existing actions.
- **A new visual system.** Keep the existing tokens, scales and components. A needed variant belongs in `theme::components`
  and the gallery. U5 may make focused adjustments to existing semantic surface, layer-default and material appearance tokens
  if screenshots show a conflict with the standards; no brand redesign, new token system, user-assigned color migration or
  CAM change. Review both modes, contrast and viewport legibility.

## Before the work starts

1. **U0 is done** and its numbers are in the flows page; every "(hypothesis)" there is confirmed with a picture or deleted.
2. **Each decision W1 to W13 is marked** approved, changed or rejected in the layout page. W2 (the operation list and its
   inspector) and W6 (the *Preview* label) change habits the most; if either is rejected, U3c or U4b is re-planned before it
   starts, not during.
3. **Q3 has a bounded validation plan.** U3a is the first authorized implementation package to prove the inspector width;
   U1a and U2a wait for that result. U0 can collect evidence but cannot claim the new form is proven.
4. **Order against the roadmap.** The [roadmap](../../ROADMAP.md) names the next change; this work starts when the maintainer
   puts it there. U1 to U4 edit `gui/src/main.rs`, `gui/src/csd.rs` and `gui/src/panels/`, so they do not run beside an
   editing-plan phase that owns the same files.

## Roadmap

A phase is one or more packages. Each package is one [work contract](../engineering/development.md#work-contract) and one PR;
its row gives the contract's scope, the files it is expected to own, and the acceptance that is its gate. *Owns* is confirmed
against open PRs when the contract is claimed.

| Package | Scope | Expected to own | After | Gate, besides the [common one](#every-package) |
| --- | --- | --- | --- | --- |
| **U0** audit | Run F1 to F8 on the current build over [the matrix](#the-matrix); record the measures; rank the friction. No code | `docs/plans/workspace-flows.md`, pictures under `docs/images/workspace/` | – | Reviewed by the maintainer; the decisions marked |
| **U1a** frame | A panel that does not fit opens over the canvas from its header toggle instead of vanishing; the navigator gives way first (W10); the header folds in the stated order. Panel contents unchanged; derive fit from actual widths and the U3a target budget | `gui/src/csd.rs` (`fit_panels`), `gui/src/main.rs`, `gui/src/wsui.rs` | U0, U3a | A table test of docked / on demand for the three width rows, both inspector candidates, Preview without the tool column, and scales 1 and 1.5; at 680 wide Checks and Export remain accessible; sweep states at 960 and 680 wide |
| **U1b** status bar | Three zones (W9); tool hints and the selection count leave the canvas; generator diagnostics move to a tooltip | `gui/src/panels/dialogs.rs` (`status_bar`), the hint drawing in `gui/src/canvas/` | U0 | The zones start at the same x in all three stages (test); no hint text inside the canvas rectangle (`audit.rs`) |
| **U3a** form rows | The operation settings follow the [form rules](#form-layout) at the inspector width this package proves (Q3). The row helpers that take a pixel width (`dv_w`, `dl_w`, `combo_w`, `spin_arrows`) lose their callers and are deleted. May be split by card file; the last PR deletes the helpers | `gui/src/panels/project/cards/`, `gui/src/panels/flutecard.rs`, `gui/src/widgets.rs`, `RIGHT_W` | U0 | The first two [acceptance checks](#acceptance-checks); no caller of the four helpers |
| **U3b** core tables | `opkind`: the section of every setting. A function giving each operation's [state](workspace-layout.md#operation-states) from stale operations and findings. No GUI change | `src/opkind.rs`, one new core module | U0 | Every row of `Setting::ROWS` has exactly one section; the state's precedence table; no golden change |
| **U2a** inspector in Design | Design gets the inspector (W1, W3): the Shapes and Job setup subjects, the job card, the navigator at its final width. Deletes the selection bar over the canvas and the Machine and Stock form on the left | `src/workflow.rs`, `gui/src/canvas/handles.rs`, `gui/src/panels/project/mod.rs`, `gui/src/panels/stock.rs`, `gui/src/objlist.rs` | U1a, U3a | With a shape selected at 1354 × 640, only handles are drawn inside the canvas rectangle; every field of the old bar and form is reachable (listed in the PR); Tab order test |
| **U2b** tools and context bar | The drawing tools in a docked column and the actions in a one-row context bar with overflow (W4); canvas modes (tabs, rotate, edit points) use the bar; zoom moves into it; Undo and Redo leave the toolbar; the empty project's three actions | `gui/src/canvas/palette.rs`, `gui/src/canvas/tabs.rs`, `gui/src/canvas/handles.rs` (the mode bar), `gui/src/zoomcard.rs` | U2a | The bar's height is one row from 680 to 1920 wide; `components::floating_bar` has no caller and is deleted with its gallery entry |
| **U3c** operations | The operation list in the navigator, the Operation subject with its sections and pinned result, the gallery (W2, W11, W12, W13); states on the rows. Deletes the nine-button grid, the cards as a list and the stock summary card | `gui/src/panels/project/operations.rs`, `gui/src/panels/project/cards/mod.rs`, `gui/src/multiopui.rs`, `gui/src/opdrag.rs` | U2b, U3a, U3b | The third [acceptance check](#acceptance-checks); at least eight rows of a ten-operation job visible at 1354 × 640; reorder by keyboard; clicking shapes with an operation active leaves the inspector on it (test); F3 layer assignment and F8 contextual tool picker remain reachable |
| **U4a** checks | One Checks list opened from the header (W8); a finding selects its operation and shows the place. Deletes the centred findings window and the findings in the bar under the header | `gui/src/checkui.rs`, the header's Checks control | U1a, U3c | One shared findings list; header, row, inspector, summary and export review use counts/links, canvas markers and field-local guidance as appropriate; no duplicate full list; a finding focuses the relevant field when available (F4) |
| **U4b** preview | The Job summary in Preview; the navigator list replaces the Export panel's own; one *Export G-code…* (S6); the label *Preview* with the saved key unchanged (W6); the tour's texts; Job setup task in Preview | `gui/src/panels/mod.rs` (`right_panel`), `gui/src/exportui.rs`, `src/workflow.rs`, `gui/src/tour.rs` | U4a | One control for the export action on screen in every stage (`audit.rs`); a layout saved before the change opens in the same stage; existing export safeguard tests unchanged; Job setup opens and returns without a stage switch or stale replay (F6) |
| **U5** consistency | Toggles, help, focus order, empty states and necessary targeted token refinements across the stages against the [standards](../engineering/interface.md); the [validation](#validating-the-whole) run; the [feature reference](../features/interface.md), the tour and the walkthrough brought up to date; this plan retired by the [document skill](../../.agents/skills/document/SKILL.md) | docs, `gui/src/gallery.rs`, `gui/src/tour.rs`, existing theme tokens if needed | all | The validation passes; the gallery shows every variant in use; any token changes have before/after light and dark screenshots and contrast checks |

**What can run side by side.** After U0 and authorization, U3a (width proof), U3b (core tables) and U1b (status bar)
may run in parallel only after confirming file ownership, including canvas hints, shared widgets, audit files and locales.
U3a → U1a → U2a → U2b → U3c → U4a → U4b → U5 is the integration chain; U3b must also finish before U3c,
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
| F7 | U2b preserves preview and existing tool access; U5 measures obstruction and no regression. Fixed tool host and footer convergence remain W5/editing-plan work |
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

1. F1 to F8 are run as in U0 and the numbers set beside U0's. Compare task completion, elapsed time, wrong turns, safety errors, clicks, stage switches and scrolls against U0.
   An additional interaction is acceptable only if its demonstrated discovery, safety or overall efficiency benefit is recorded
   and accepted by the maintainer; no regression in safe task completion. These layout targets still apply: F6 needs no stage switch; F4 visits one findings surface; the export action has one
   control; with one shape selected at 1354 × 640 the drawing is at least 650 points wide with no panel or bar over it.
2. `scripts/shot-sweep.py --full` passes, and its pictures are read by a person against the
   [standards](../engineering/interface.md), not only compared.
3. Every line of [the duplicates table](workspace-layout.md#duplicates-this-removes) is closed.
4. The maintainer walks F1 and F2 on a real build. The audit's numbers decide whether W2 stays; a flow that got slower is a
   finding to investigate with the interaction-cost evidence, not an automatic failure or a matter of taste. Record any
   accepted trade-off explicitly. For F7 and other deferred changes, verify no regression rather than claim the deferred target.

## Risks

| Risk | Mitigation |
|---|---|
| Layout changes break the many GUI layout tests (panel widths, header fit, the documented canvas origin) | Change the tests with the layout, package by package, saying why in each commit |
| A workflow change surprises existing users | U0 measures first; W2 has a stated fallback; the tour and the feature reference change in the package that changes the screen |
| The work grows into a framework or a model change | The outside list above; new pieces go in `theme::components` and the gallery, nowhere else |
| The operation form does not fit a narrower inspector | U3a proves the width before U2a and U3c depend on it; 400 is the stated second choice |
| The two-panel Operations stage is worse for someone who liked the cards | F2 and F5 are measured before and after; the fallback is to keep the cards and re-plan U3c, U4 and their dependent gates before implementation |
| Collisions with the editing plan in `main.rs` and the panels | Not started beside a phase that owns the same files; the serial files have one contract at a time |
| Saved layouts and scripted screenshots refer to today's panels (`left`, `right`, the step key `export`) | Keys keep their names; only labels change. U4b tests a layout saved before the change |

## Readiness

After the third specification review (December 2026): **not ready to build; ready for U0 and for the maintainer's review.**
What stands between this page and a sprint is the list under [Before the work starts](#before-the-work-starts), nothing else
known. Things this review could not settle from the code and the pictures alone: whether 360 points holds the operation form
(Q3), whether the list-and-inspector split is faster than the cards (W2), and whether *Preview* reads better than *Export* to
someone new (W6).

The third review reconciled fit calculations, package dependencies, Job setup in Preview, contextual design rules and
workflow validation. W1–W13 remain recommendations; Q1/Q2 and panel resizing stay deferred, Q3 needs the U3a proof and
Q4 needs audit participants. No audit, usability measurement or implementation approval is implied.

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
