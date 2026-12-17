# Workspace foundations, session 2B: operation forms, setting sections, states and the status bar

The maintainer authorized this session on 17 December 2026: the workspace packages
[U3a (with the rest of Ext 7d), U3b and U1b](../../plans/workspace.md#roadmap), delivered as stacked PRs that are not merged
by the session. A parallel session owns core CAM diagnostics and cancellation (R4.1, PR #204); this one owns the operation
forms, the shared field controls, the setting sections, how an operation's state is shown and the status bar. Out of bounds:
the CAM pipeline, diagnostic definitions, persistence, machining behaviour, the navigation redesign (U1a, U2a–U2b, U3c),
Preview, Checks (U4a) and new persisted settings.

## Before the work

- **Prerequisites on `main` at `8172a8b`:** U0 audit merged (#203), with its findings in the
  [audit report](../sprint-workspace-audit/audit.md); Ext 5 (#175–#185) and Ext 7c (#163, #169, #171, #173) merged; the first
  part of Ext 7d (setters and the shared control, #180, with decisions M19 and M20) merged. Workspace decisions W1–W13 approved
  on 16 December 2026 ([layout page](../../plans/workspace-layout.md#decisions-for-the-maintainer)).
- **Ownership.** One other open PR: #204 (R4.1a, draft) owns `src/toolpath/*` diagnostics, `src/pieces.rs`,
  `gui/src/app/generate.rs` (GenError payload lines) and registers `tests/diagnostics.rs` in `tests/main.rs`. This session
  edits none of those; it adds no file under `tests/` that needs registration, so `tests/main.rs` is left to #204.
- **Builds.** One build directory at a time (4 cores): increments are implemented one after another, each branched from the
  previous one's head.

## The stack

Each PR is based on the previous one's branch; the first targets `main`. Merge in this order.

| # | Package | Branch | Base | PR | State |
|---|---|---|---|---|---|
| 1 | U3b core: setting sections and operation state | `ai/workspace-foundations-u3b` | `main` | #205 | review-ready |
| 2 | U1b: the three-zone status bar | `ai/workspace-foundations-status` | 1 | – | in review |
| 3 | U3a/Ext 7d: shared field rows, a numeric control that never shrinks, percent and seconds kinds | `ai/workspace-foundations-rows` | 2 | – | implemented |
| 4 | U3a/Ext 7d: the main card rows | `ai/workspace-foundations-card` | 3 | – | in progress |
| 5 | U3a/Ext 7d: the other card families and the multi-operation card; the pixel-width helpers deleted | `ai/workspace-foundations-families` | 4 | – | planned |
| 6 | U3a: width proof and the inspector width | `ai/workspace-foundations-width` | 5 | – | planned |
| 7 | U3a/U3b on the card: sections, progressive disclosure, the operation state | `ai/workspace-foundations-sections` | 6 | – | planned |

U1b moved to second place because it was finished first and shares no file with the forms work except the locales and this log.

## Progress

Newest last. Each entry names the commit it is about.

- **U3b core tables** (PR #205). `opkind::section` (`src/opkind/section.rs`) gives every setting one `Section`: `Header`
  (only `Preset`), then the body sections Shapes, Tool, Depth, Path, Entry and holding, At the machine, as the plan's table
  recommends; the one row it does not name, `BoreAngle`, is in Path. A test checks every row of `Setting::ROWS` has exactly one section and fields follow their row.
  `src/opstate.rs` decides one `OpState` per operation from a small boundary, `OpSignals { stale, refused, errors, warnings,
  nothing }`, first match wins (Updating > Error > Warning > Nothing to cut > Up to date; table-driven pairwise test).
  `opstate::signals(now, drawing, Some(Made { data, stale, findings }), blocks)` fills it from `checks::drawing(now)` and the
  toolpath on screen (`stale::stale_ops` and `checks::run`, both indexed by the project the toolpath was made from), matching
  operations by id: one added since, or listed stale, is Updating. An `EmptyOperation` finding is "Nothing to cut", not a
  warning: `AllSkipped` when `opstate::all_skipped` finds its shapes only on skipped Part instances, else `NoShapes`. Core has no rule that a finding blocks export (every finding is an "Export anyway"
  warning today), so the caller passes `blocks`. R4.1 can later feed the same fields (`OpSignals::add(Weight::…)`, `refused`,
  `Nothing::NoToolpath`) from its typed diagnostics without this module holding a diagnostic model. No GUI, CAM or golden change.
- **U1b status bar** (PR 2 of the stack, `ai/workspace-foundations-status`). Three zones from the bar width, text scale and units (`gui/src/panels/status.rs`; the middle and right zones are as wide as their widest content measured in the current font and units, the hint zone takes the rest) ; left the tool hint
  (`gui/src/canvas/hint.rs`, the old precedence) or the 3D navigation hint; middle the pointer readout moved from the 2D
  view's corner, else the shape and selection count and the six-second note; right the toolpath state (*Updating…*,
  *checking…*, no G-code), the estimated time with the generator's figures in its tooltip (S8) and the save state. The hint
  Areas over the 2D and 3D views are gone. *Update now* not added: Design waits only 0.4 s of quiet, so the button would flash
  (H9); the existing Generate action stays the trigger. Tests: `panels::status::tests` (5), `audit::no_hint_text_is_drawn_inside_the_canvas`.
  Gate on `b1099d33`: fmt, clippy, nextest 2315 passed / 22 skipped, `cargo test --workspace` 2315 passed, check-docs and
  check-sizes clean. Follow-ups: the tour's status step still names the cut length (`gui/src/tour.rs`, serialized file);
  the selection count moves to the context bar with U2b; the Checks chip moves to the header with U4a.
