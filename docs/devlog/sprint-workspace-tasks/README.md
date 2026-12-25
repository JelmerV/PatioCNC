# Workspace sprint 3: U4a, U4b, U4c and U5

The contracts, prepared on 24 December 2026 while the groups and layers sprint was open; #277 merged on 25 December as `e8d231be`,
where `sprint/workspace` starts. The plan is the [workspace plan](../../plans/workspace.md) with its
[layout](../../plans/workspace-layout.md) and [flows](../../plans/workspace-flows.md); this page adds only what the plan leaves to
the contract. Progress is in the consolidated draft and the package PRs.

- [`gui/src/workspace_gates.rs`](../../../gui/src/workspace_gates.rs) holds the gates as tests. It is not compiled yet: U4a adds
  `#[cfg(test)] mod workspace_gates;` to `gui/src/main.rs`. Before U4a its two safeguards pass and its ten new gates fail, each
  because the old behaviour is still there. A package takes the `#[ignore]` off its own tests.
- [`pictures.sh`](pictures.sh) takes the 88 pictures of what U4a, U4b and U4c touch (22 states, light and dark, 1354 × 640, text
  scale 1 and 1.5; about two and a half minutes). The before set is of `e8d231be`.

## Authorization

The maintainer, 24 December 2026: all four packages, one consolidated PR to `main` that the maintainer merges, an independent
review of each step, no added scope, only bug fixes in from `main`, no reading of older PatioCNC files, the plan's full validation
and all translations in U5.

## Decisions

Asked with a recommendation and answered "all as recommended" by the maintainer on 24 December 2026.

1. The Checks list hangs from the header button, beside the operation form, and stays open while findings are fixed.
2. The clamp collision notice goes with the other findings (W8): the header button shows a red count, the clamp stays marked in both
   views, and *Before you export* still names the collision in words.
3. Every hosted tool has *Apply* and *Close* at the bottom. A tool that works once (Box) still closes after Apply.
4. Align keeps its row of buttons under the toolbar.
5. The coordinator merges reviewed package PRs into `sprint/workspace`, with one shared GitHub login, no branch protection and at
   most three correction rounds per package, as in the layers sprint. Only the maintainer merges to `main`.
6. The maintainer walks F1 and F2 on the final PR, just before merging it, with a short checklist.

## Rules for all four

- In order, one at a time: U4a, U4b, U4c, U5. They share `main.rs`, `csd.rs`, `panels/mod.rs`, the sweep's states and the locales.
- Branches `sprint-workspace/<package>`, PRs to `sprint/workspace`.
- `git diff -- tests/data tests/golden` is empty; the project format does not change.
- New code goes in its own modules; `gui/src/csd.rs` and `cards/mod.rs` do not grow.
- From U4c on the rules of #359 hold: packages write English only and [one PR translates everything](../../engineering/sprint.md#leftovers-and-translations);
  non-blocking findings go on the Leftovers list of the consolidated draft. [Review depth](../../engineering/testing-and-performance.md#review-depth):
  U4c is strict, since its tools edit geometry; U5 is light unless its diff reaches strict ground.
- `main` came in between U4b and U4c, because #359 changed these rules, and comes in again before the final gate if it moved.
- #319 and #324 (several sheets) edit many of the same files. They wait until after the release, so they take this work in, not the
  other way round.

## U4a: one Checks list

```text
Target:      sprint/workspace
Base:        <origin/sprint/workspace when claimed>
Scope:       All findings about the toolpath in one list opened from the header, each leading to its place, its operation and its field; the centred window and the findings in the notices go. No new check, no change to what a check finds or when export asks.
Owns:        gui/src/checkui.rs, gui/src/checkui/**, gui/src/notices.rs, gui/src/notices/**, gui/src/workspace_gates.rs, gui/src/csd.rs, gui/src/main.rs, gui/src/panels/mod.rs, gui/src/panels/opstate.rs, gui/src/panels/opstate/**, gui/src/panels/project/operations.rs, gui/src/panels/project/navigator.rs, gui/src/panels/project/cards/sections.rs, gui/src/fields/row.rs, gui/src/exportui.rs, gui/src/app/actions.rs, gui/src/app/toolpaths.rs, gui/src/app/chrome.rs, gui/src/frame.rs, gui/src/frame/tests.rs, gui/src/scenes.rs, gui/src/audit.rs, gui/src/view3d.rs, gui/src/walkthrough/panel_intents.rs, src/checks.rs, src/checks/**, scripts/shot-sweep.py, docs/engineering/interface.md, docs/features/interface.md, docs/screenshots.md, locales/**
Depends on:  #277
Plan:        docs/plans/workspace.md#roadmap (U4a), docs/plans/workspace-layout.md#duplicates-this-removes, W8, F4
Acceptance:  workspace_gates U4a tests; core: every Kind has a remedy, and a finding made from a generator note keeps the note's; focus reaches the field; golden drift: none
Verify:      integration
Evidence:    <at the end>
```

- **Finding to field.** `toolpath::note::Remedy` already says what would resolve a generator note, and nothing in the GUI reads it.
  `checks::Finding` gets a remedy: the note's own where the finding comes from one (`app/toolpaths.rs`), else by kind (too deep and
  into the table: Depth; shank and cutter too large: Tool; clamps: Stock; outside the machine: Job setup). Tested in core.
- **Focus.** *Go to operation* makes the operation the inspector's subject, opens the section of the setting
  (`opkind::section_on`), scrolls to the row and gives it the keyboard focus (audit P2-9).
- **Counts.** Header button: errors, then warnings, by sign and number, clamp collisions included (P1-5). Nothing jumps while the
  toolpath is made again (P2-19): the last count stays, marked as not current.
- **Stay as they are.** Markers in both views; the drawing's own warnings at the top of the Objects list in Design (said once, about
  the drawing, not the toolpath); the messages about the program in the notices; when *Before you export* asks and what remembers it.
- **Tests that change.** `notices::tests` keeps its layout and pointer cases with the message and the crash report, and its cases
  about old findings move to the list; `frame::tests` that set `win.checks`; the audit's "warnings" and "before you export".

## U4b: Preview

```text
Target:      sprint/workspace
Base:        <origin/sprint/workspace when claimed>
Scope:       The third stage is labelled Preview and has the operation list on the left and a Job summary on the right; Export G-code… exists once, in the header. The saved key stays export; the export safeguards do not change.
Owns:        src/workflow.rs, gui/src/panels/mod.rs, gui/src/panels/summary.rs, gui/src/panels/project/mod.rs, gui/src/panels/project/navigator.rs, gui/src/panels/project/navigator/**, gui/src/panels/tests/width_proof.rs, gui/src/exportui.rs, gui/src/csd.rs, gui/src/frame.rs, gui/src/frame/tests.rs, gui/src/main.rs, gui/src/app/mod.rs, gui/src/app/actions.rs, gui/src/app/files.rs, gui/src/tour.rs, gui/src/wsui.rs, gui/src/scenes.rs, gui/src/scenes/**, gui/src/audit.rs, gui/src/view3d.rs, gui/src/workspace_gates.rs, scripts/shot-sweep.py, docs/screenshots.md, docs/features/interface.md, docs/features/export.md, locales/**
Depends on:  the U4a PR
Plan:        docs/plans/workspace.md#roadmap (U4b), docs/plans/workspace-layout.md#preview, W6, F1, F6
Acceptance:  workspace_gates U4b tests; workflow tests for panels(Export); the export tests of exportui, app/files and walkthrough unchanged; golden drift: none
Verify:      integration
Evidence:    <at the end>
```

- **Rows in Preview.** A click moves the replay to where the operation starts and keeps the stage; the eye hides it in the view;
  solo and *Edit in Operations* are in the row's menu. A row does not reorder in Preview. Hidden says it is still cut (P1-4).
- **Job summary.** Tabs Summary, G-code, Notes. Summary: a line of counts that opens Checks, *What this will do*, *Output* (work
  coordinates, split into files), notes on the toolpath, *Setup sheet…*. Figures of an older toolpath are marked or left out (P2-12).
- **Export from another stage** goes to Preview and opens today's review.
- **Fit.** Preview has no tools column, so both panels fit from 1144 effective points and the summary alone from 880.
  `problems()` in the sweep expects a left panel in Preview from then on.

## U4c: tools as tasks

```text
Target:      sprint/workspace
Base:        <origin/sprint/workspace when claimed>
Scope:       A tool of the tool host runs in the inspector with its buttons pinned at the bottom instead of in a window. The tools in WINDOWS keep theirs. No change to ShapeTool, to a plan or to what Apply writes.
Owns:        gui/src/toolhost.rs, gui/src/toolhost/**, gui/src/panels/project/mod.rs, gui/src/panels/project/inspector.rs, gui/src/panels/mod.rs, gui/src/cleanup.rs, gui/src/fitjoints.rs, gui/src/align.rs, gui/src/frame.rs, gui/src/frame/tests.rs, gui/src/main.rs, gui/src/csd.rs, gui/src/app/tool_windows.rs, gui/src/audit.rs, gui/src/workspace_gates.rs, src/tools/**, scripts/shot-sweep.py, docs/features/interface.md, docs/features/drawing.md, gui/AGENTS.md, locales/**
Depends on:  the U4b PR
Plan:        docs/plans/workspace.md#roadmap (U4c), docs/plans/workspace-layout.md#what-the-inspector-shows (W5), F7
Acceptance:  workspace_gates U4c tests; toolhost::tests pass with only the place they look in changed; golden drift: none
Verify:      integration
Evidence:    <at the end>
```

- **Slot.** The open tool comes before every other subject and does not touch `ui.inspector`, so what was there returns by itself.
- **Hidden panel.** Opening a tool shows the inspector, also where it opens over the drawing (text scale 1.5 at 1354 wide). A click on
  the drawing puts that panel away as today and leaves the tool open with its preview; its button stays lit and brings it back.
- **Esc** ends the tool before it closes a panel or clears a selection; right-click as today.
- **Footer.** *Apply* and *Close* in every hosted tool; `src/tools/**` changes only for that word (`ToolDescriptor::apply`). Which
  tools close after Apply stays as it is (`Finish`).

## U5: consistency and closing

```text
Target:      sprint/workspace
Base:        <origin/sprint/workspace when claimed>
Scope:       Toggles, help, focus order and empty states made the same in the three stages, the plan's full validation, the feature reference, tour and walkthrough brought up to date, every language complete, the plan retired. No new function.
Owns:        docs/plans/workspace.md, docs/plans/workspace-layout.md, docs/plans/workspace-flows.md, docs/plans/workspace-research.md, docs/README.md, docs/engineering/interface.md, docs/engineering/lessons.md, docs/features/**, docs/images/workspace/**, docs/ux-followups.md, docs/devlog/sprint-workspace-tasks/**, ROADMAP.md, CHANGELOG.md, gui/src/gallery.rs, gui/src/tour.rs, gui/src/walkthrough/**, gui/src/theme/**, gui/src/panels/**, gui/src/csd.rs, gui/src/workspace_gates.rs, scripts/shot-sweep.py, locales/**
Depends on:  the U4a, U4b and U4c PRs
Plan:        docs/plans/workspace.md#validating-the-whole, docs/engineering/interface.md
Acceptance:  F1 to F8 beside U0's numbers; shot-sweep.py --full read by a person; every line of the duplicates table closed; patio-i18n check clean for it, nl, de, fr, es; Tab order tests in the three stages (P2-14); counts that agree (P2-20); golden drift: none
Verify:      integration
Evidence:    <at the end>
```

- **Translations.** Of 3415 texts 87 are missing in German, Spanish, French and Dutch and 572 in Italian
  (`patio-i18n check`); counted again after the merge. Doubtful ones go in `locales/<code>-review.csv`.
- **The matrix.** 1354 × 640, 1354 × 820 and 1920 × 985; text scale 1, 1.25, 1.5; light and dark; English, Italian and the
  pseudo-locale in millimetres, decimal and fractional inches. The sweep runs in shards on screens of their own.
- **The maintainer's walk** of F1 and F2 on a real build is the one part of the validation an agent cannot do.
