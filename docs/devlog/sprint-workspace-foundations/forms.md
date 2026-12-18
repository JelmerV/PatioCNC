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
| 1 | U3b core: setting sections and operation state | `ai/workspace-foundations-u3b` | `main` | #205 | in review |
| 2 | U1b: the three-zone status bar | `ai/workspace-foundations-status` | 1 | #209 | in review |
| 3 | U3a/Ext 7d: shared field rows, a numeric control that never shrinks, percent and seconds kinds | `ai/workspace-foundations-rows` | 2 | #211 | in review |
| 4 | U3a/Ext 7d: the main card rows | `ai/workspace-foundations-card` | 3 | #212 | in review |
| 5 | U3a/Ext 7d: the other card families and the multi-operation card; the pixel-width helpers deleted | `ai/workspace-foundations-families` | 4 | #213 | in review |
| 6 | U3a: width proof and the inspector width | `ai/workspace-foundations-width` | 5 | #216 | in review |
| 7 | U3a/U3b on the card: sections, progressive disclosure, the operation state | `ai/workspace-foundations-sections` | 6 | #217 | in review |

U1b moved to second place because it was finished first and shares no file with the forms work except the locales and this log.

## Progress

Newest last. Each entry names the commit it is about.

- **U3b core tables** (PR #205). `opkind::section` (`src/opkind/section.rs`) gives every setting one `Section`: `Header`
  (only `Preset`), then the body sections Shapes, Tool, Depth, Path, Entry and holding, At the machine, as the plan's table
  recommends; the one row it does not name, `BoreAngle`, is in Path. A test checks every row of `Setting::ROWS` has exactly one section and fields follow their row.
  `src/opstate.rs` decides one `OpState` per operation from a small boundary, `OpSignals { stale, refused, errors, warnings,
  nothing }`, first match wins (Updating > Error > Warning > Nothing to cut > Up to date; table-driven pairwise test).
  `opstate::signals(now, drawing, Toolpath::Made(Made { data, stale, findings }), blocks)` fills it from `checks::drawing(now)` and the
  toolpath on screen (`stale::stale_ops` and `checks::run`, both indexed by the project the toolpath was made from), matching
  operations by id: one added since, or listed stale, is Updating. An `EmptyOperation` finding is "Nothing to cut", not a
  warning: `AllSkipped` when `opstate::all_skipped` finds its shapes only on skipped Part instances, else `NoShapes`. Review of #205: `Toolpath::Pending` (every operation Updating) and `Toolpath::Failed` (none Updating; each is refused unless it cuts nothing for a reason of its own) keep the failed-job rule in core, and the findings of piece jobs count too (each part keeps every operation in order). Core has no rule that a finding blocks export (every finding is an "Export anyway"
  warning today), so the caller passes `blocks`. R4.1 can later feed the same fields (`OpSignals::add(Weight::…)`, `refused`,
  `Nothing::NoToolpath`) from its typed diagnostics without this module holding a diagnostic model. No GUI, CAM or golden change.
- **U1b status bar** (PR #209, the second PR of the stack, branch `ai/workspace-foundations-status`, on #205). Three zones (`gui/src/panels/status.rs`):
  left the tool hint (`gui/src/canvas/hint.rs`, the old precedence) or the 3D navigation hint; middle the pointer readout
  moved from the 2D view's corner, else the shape and selection count and the six-second note; right the toolpath state
  (*Updating…*, *checking…*, no G-code), the estimated time with the generator's figures in its tooltip (S8) and the save
  state. The hint Areas over the 2D and 3D views are gone. The layout depends only on the bar width, text size, language,
  units and the project's machine and stock extents (an edit of those may move the middle zone by a glyph; nothing moves while
  drawing or generating). The middle and right zones are measured for their widest content: the readout for this machine's work area and
  stock, the time as "99 h 59 min 59 s". The bar is two lines tall when the longest hint in `canvas::HINTS` does not fit one
  line; that is the case at 1354 wide even at text scale 1.
  *Update now* not added: Design waits only 0.4 s of quiet, so the button would flash (H9).
  Review cycle 1 (hints were cut at the default size) fixed in `b959f048`; tests `panels::status::tests` (10),
  `canvas::hint::tests` (1). Follow-ups: the tour's status step still names the cut length (`gui/src/tour.rs`); the
  selection count moves to the context bar with U2b; the Checks chip moves to the header with U4a.
- **Shared field rows** (PR #211, the third PR of the stack, branch `ai/workspace-foundations-rows`, on #209). Core: `FieldKind::Percent`/`Seconds` with their `FieldValue`s and
  `DefaultValue`s (additive in `src/settings.rs`); the seven percentage settings and Dwell get a field kind, a key and a label
  from their existing `opkind::range`/`default` (`NoSpec::Percent`/`Seconds` are gone; a relief's detail stepover now reports
  `NoConstantDefault`, as it follows its tool); `edit::SETTABLE` gains Dwell, the helix circle and the adaptive and trochoidal
  stepovers (26). No stored value, default, limit or G-code changes. GUI: `fields::number` (a numeric control sized by
  `need_width` to its value, limits and widest steps at the display precision, drawn by `widgets::num_whole`, which never
  shrinks the text or drops decimals; the old `num_with` keeps its fitting for callers not yet migrated) and `fields::row`
  (`Section`: one layout calculation per group of rows, labels beside or all above, unit column, reset slot, ids independent
  of the layout, help on hover and keyboard focus, a greyed-out row's reason on its focusable label). `fields::form` (the tool
  windows) draws through it; the card rows still use `setting_len` and the legacy helpers until #212. Gallery: a *Form rows*
  section at the top (360 beside, 220 stacked, mm, decimal and fractional inches).
- **PR 2 review follow-up** (on the card branch, its own commit): `need_width` counts an open limit as the most digits; a
  drop-down choice or tool name cut short reads in full on hover and keyboard focus (`fields::full_text`); a test draws a
  field narrower than it needs and checks the text is clipped at the field's edge, not shrunk.
- **PR 3 (`ai/workspace-foundations-card`).** The main card's rows (`show_card_body`) draw through `fields::row::Section`
  in `cards/rows.rs` (`rows/pen.rs`, `rows/plug.rs`, `rows/tabs.rs`): Type and Cut, Tool, Ramp in, the Corners cutter,
  corner relief, the finishing pass and its steps, the pen's rows, the second tool, the plug's gap and piece, Depth and Pass
  (the pass count on a line below), the flat floor and its clearing pass, and the holding tabs (the count is a Count field).
  The card's sections form a group (`Section::group`): one label column, and all stack when one must. Overrides keep their
  meaning through `Section::overridden`, `Reset::Clear` and `RowOutput::reset` (taking one off stores `None`); every `rec`/
  `rec_off` call stays. The manual width arithmetic (`INCH_EXTRA_W` sums, `dv_w`/`dl_w`/`combo_w2`/`spin_arrows` in this
  file) is gone; `combo_w`, `spin_arrows` and the panel `DIRS` had no other caller and are deleted. `cards/mod.rs` went from
  61 280 to about 15 300 bytes. Not yet migrated (PR 4): `advanced.rs`, `picture_relief.rs`, `bore.rs`, `flutecard.rs`, the
  multi-operation card, and their `setting_len` callers.
- **PR 3 review follow-up** (#212): the review's fixes from the families branch (`2f22b29`) moved here, so this PR stands
  alone: angle fields show two decimals (a hatch angle of 22.25° read 22.3); a group lays itself out again when its column
  shrinks or stops stacking (`Group::meet` counts the sections met); the card reads its rows by key
  (`SectionOutput::changed`/`reset`); the reset and plug-piece tests (`cards::tests`, through `fields::row::drawn_at`). The
  helical entry follows the tab columns only while the tab section is beside its fields (`rows::tabs::tab_columns`).
- **PR 4 (`ai/workspace-foundations-families`).** Advanced options (`cards/advanced.rs`; the custom feeds block and its
  Spindle/Feed/Plunge/Stepover rows in the new `cards/feeds.rs`), the photo and relief cards (`picture_relief.rs`; the two
  steps share a label column through their own group), the bore's helix angle, the flute card's profile and pattern
  (`flutecard.rs`: the wave rows are section rows, so a pattern cannot widen the panel, H8) and the multi-operation card
  (`multiopui.rs`, one section; Mixed numbers keep their button) draw through `fields::row::Section`. New in the row:
  `Section::note` (a readout after the reset slot, under the control when it does not fit) and `SectionOutput::row`/`reset`;
  `fields::number::plain`/`need_plain` (a speed or feed that steps as `NumberKind` does, through `widgets::with_kind`) and
  `fields::number::length` (a field at least as wide as its text, for panels that place their own fields). Angles step by the
  angle step of the preferences. Resets added where an override is `None`-able (helix circle and angle, adaptive and
  trochoidal stepovers); the relief's "Remove" detail tool is the row's reset. `dv_w`, `dv_r`, `dl_w`, `dl_r`, `combo_w2`,
  `CardLayout` and `fields::setting_len` are deleted; the stock, clamps and placement fields wrap to one per row when two no
  longer fit. Fixed-width numbers left outside the cards (dialogs, later packages): `widgets::num`/`len`/`num_kind` callers in
  `reliefgen`, `trace`, `prefwin`, `machmgr`, `toolmgr`, `array`, `text`, `surface`, `tile_fill`, `panels/bottom`, `editpoints`,
  `canvas/palette`, `canvas/handles`, `canvas/backdrop`, `tips`, `racktab`, `picrelief`, `setup` and the gallery. New string:
  "Shift" (the wave's phase); "every" and "shift" left the locales. The helical entry no longer lines up with
  the tab columns (its own section), so `rows::tabs::tab_columns` is gone.
- **PR 4 review follow-up** (#213): `fields/row.rs` split into `row/plan.rs` (layout) and `row/draw.rs` (drawing), the
  split of #216 taken early because the row file passed the size ceiling. A custom feed typed as the field shows the tool's
  (three decimals in the shown unit, e.g. 70.866 in/min) follows the tool again; before, only an exact mm/min match did.
  Tests: the families' resets (helix circle and angle, adaptive and trochoidal stepovers, bore angle, a custom feed, a
  relief's depth, pass and stepovers), typed custom feeds in mm/min and in/min, and every `Section::setting` call read from
  the panels' source has a numeric field on every kind whose card shows it.
