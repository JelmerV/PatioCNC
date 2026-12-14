# Workspace and interaction proposal

Unapproved. Start only with maintainer agreement. Use the current brand and interaction walkthrough. Treat older layout sketches as hypotheses for the audit.

Prepared for the audit, and unapproved like this page:

- [Target layout](workspace-layout.md): the frame, what each stage shows, the wireframes, and the decisions the maintainer has to take before U1.
- [User flows](workspace-flows.md): eight tasks to run in the audit, and what the smallest window shows today.
- [Research](workspace-research.md): how comparable software lays out the same work, with the patterns and mistakes the layout cites.

## Goals and non-goals

Goals:

1. A UX audit with tasks (draw a sign, add three operations, check and export) timed on the current build, with the friction
   points ranked by how often and how badly they hit.
2. Each workspace keeps working at 1354 × 640 with both panels visible or deliberately collapsed, at a 1.5 text scale, and in
   the pseudo-locale, with no clipped text (checked by `scripts/shot-sweep.py`).
3. One interaction pattern per kind of choice (on/off, one of a few, one of many, a number with a unit), drawn from
   `theme::components`.
4. No change to CAM behaviour, file formats or golden outputs.

Non-goals: a new UI framework, a docking system, themes beyond light/dark/desktop, a redesign of the brand.

## Roadmap

| Phase | What | Gate | Status |
| --- | --- | --- | --- |
| U0: UX audit | Task walk-throughs on the current build, screenshots of every friction point, a ranked list and the measures that decide U1–U5 (window sizes, text scale, languages) | the audit and its screenshots reviewed by the maintainer | open |
| U1: workspace shell | Header, status bar and side panels: panels narrow and then collapse to a rail instead of vanishing; the status line split into what matters at each step | the sweep's small-window and large-font states show both panels or a rail; no clipped header | open |
| U2: design workspace | The drawing tools, the selection overlay and the shape inspector: where shape properties live, overlay size in small windows | the overlay never covers the toolbar; shapes editable at 1354 × 640 | open |
| U3: operations workspace | The operation cards: a width budget per row, number fields that keep readable values, long translations that wrap instead of clipping, advanced options | every card row passes at the default and 1.5 text scale in English, Italian and the pseudo-locale | open |
| U4: simulation and export | The 3D preview controls, the replay, checks and the export step in one order; one place for *Export G-code…* | export reachable in one obvious place; replay controls grouped | open |
| U5: interaction consistency | Toggles, help text, keyboard paths, focus order and empty states across the workspaces, using the component variants; the gallery grows with any new variant | the gallery shows every variant used; the style lints cover the new ones | open |

The [target layout](workspace-layout.md#how-this-fits-the-phases) says what each phase builds and which of its decisions the phase needs.

Each phase lands on its own with light and dark screenshots of the windows it touches, `cargo nextest run --workspace` and
Clippy clean, and `git diff -- tests/data tests/golden` empty.

## Risks and decisions

| Risk | Mitigation |
|---|---|
| Layout changes break the many GUI layout tests (panel widths, header fit) | Change the tests with the layout, phase by phase, saying why in each commit |
| A workflow change surprises existing users | U0 measures first; each phase keeps the old path until the new one is reviewed |
| The work grows into a framework | Non-goal above; new pieces go in `theme::components` and the gallery, nowhere else |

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

- At **1354 × 640**, **1354 × 820**, and a regular desktop viewport, fields, labels, units, and reset actions stay inside the card and avoid horizontal scrolling. Repeat at 125% UI scale. Test metric, decimal inch, and fractional inch display in English and Italian, with a long tool name. Use representative values `10.5 mm`, `0.2067 in`, and `15 31/32 in`, plus negatives where supported. Verify rendered numeric text and its bounds, including the text drawn inside the control. A test of the outer widget rectangle alone can miss the original defect.
- Tab and Shift+Tab traverse each group in visual order before and after the layout stacks. Enter applies edits, Esc restores the starting value, stepper arrows retain their behavior, and closing a disclosure returns focus to its header if focus was inside. Verify help and long names with keyboard navigation.
- With Advanced options collapsed, Wall stock stays behind the disclosure and its active count updates. The V-carve card has no tool-spec paragraphs in its default view. Test eligible clearing, wall stock and reversed order, an oversized end mill, a narrow carve that never reaches the floor, stale generation, and an export-blocking finding. Check that the warning and its action remain visible with explanatory help turned off.
- Extend the focused assertions in `gui/src/audit.rs` and the existing widget tests. Start with one V-carve fixture, one two-tool operation, and one shared numeric widget test. Capture collapsed and expanded V-carve screenshots with `scripts/shot.sh` at minimum width. Use the broader operation-card and dialog audit when migrating a shared component or finishing a group of screens. Run the existing export safeguards and targeted V-carve goldens when wiring generated summaries.
