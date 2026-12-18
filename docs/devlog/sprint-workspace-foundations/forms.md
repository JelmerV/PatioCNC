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
| 2 | U1b: the three-zone status bar | `ai/workspace-foundations-status` | 1 | #209 | review-ready |
| 3 | U3a/Ext 7d: shared field rows, a numeric control that never shrinks, percent and seconds kinds | `ai/workspace-foundations-rows` | 2 | #211 | review-ready |
| 4 | U3a/Ext 7d: the main card rows | `ai/workspace-foundations-card` | 3 | #212 | review-ready |
| 5 | U3a/Ext 7d: the other card families and the multi-operation card; the pixel-width helpers deleted | `ai/workspace-foundations-families` | 4 | #213 | review-ready |
| 6 | U3a: width proof and the inspector width | `ai/workspace-foundations-width` | 5 | #216 | review-ready |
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
- **PR 6 (`ai/workspace-foundations-width`).** `gui/src/fields/row.rs` split into `row/plan.rs` (the layout calculation)
  and `row/draw.rs` (the drawing), no behaviour change (taken early by #213's review, which needed it for the size ceiling). The [width proof](#inspector-width-proof) found four overflows,
  fixed in the row: a shared line (`.beside()`) was judged to fit 3 gaps too early (a mm plug piece at 400 × 1.5 ran 12
  points out); a two- or three-way switch that does not fit becomes a drop-down within its width (`fields::choice`, used by
  Cut, Corners and the flute's Shape; `Row::narrows` for custom rows that may be narrower); a unit column no longer takes
  the width of a phrase (the pen card), the unit wraps at the word; the pen's Join row measured its check box in the body
  font, 0.1 point too narrow. `RIGHT_W` is 360 (was 440). Tests: `panels::tests::width_proof`,
  `fields::row::tests::a_shared_line_fits_its_section_at_every_width`,
  `fields::tests::a_switch_that_does_not_fit_becomes_a_drop_down_within_its_width`; `csd::fit_tests` follow the width.
  Review cycle 1 (PR #216): the proof never opened Advanced (the cards read the context flag, which only `ui_frame` sets);
  it now sets it and checks an Advanced row was drawn (64 sections, not 47, all still passing). The table records the
  rendered text edge and margin beside the layout's line; each child process has its own settings folder;
  `csd::fit_tests` derive from `LEFT_W` and `RIGHT_W`; `fields::choice` documents its breakpoint.
- **PR 7 (`ai/workspace-foundations-sections`).** On today's card list (not U3c's navigator). **Sections:** the card body
  follows `opkind::section` with a heading per section that has rows (`fields::row::heading`, 12 points between sections,
  heading face at the body size in the secondary colour; `cards/sections.rs` says which sections have rows, the relief's
  steps counting as Path). The mixed row groups were split by section; the Advanced block is gone: each advanced row is in
  its section, the switch follows the sections. Moved or relabelled: Cut (Path, after Depth), Ramp in (Entry; an inlay's
  too), the finishing pass's steps (Depth, "Finishing steps"), corner relief (Path, "Corner relief" when the pocket has a
  corner-clearing tool, which keeps the label "Corners" in Tool), a plug's piece (Shapes), the photo's tool, depth and
  lines in their sections. `tests/data/op_card_rows.json` records arrays but its only reader compares sets, so the order
  change leaves it untouched. **Disclosure:** the count and folding are unchanged (`opkind::advanced_on`/`folded`); a
  V-carve's wall stock and floor cusp stay behind the switch even when set, as `opkind::folded` and the plan's acceptance
  check say. The depth row notes "from stock top", "from stock top, cuts through" at the stock thickness (words only).
  **State:** the header's second line has the `OpState` badge and the Air and Pause modes (`panels/opstate.rs`: sign,
  word, hover text; a word without room gives way to its sign, the summary first), from `App::op_states` (memo in
  `DocMemos`, keyed by edit, toolpath and checks versions, pending and failed). Warnings count once checked for the
  toolpath on screen (a plug piece's too: its job keeps every operation in place); a failed generation makes every operation with something to cut an Error (the
  message names no operation yet), one without shapes says Nothing to cut. A collision with a clamp is an error
  (`is_error`, maintainer decision on #217: one sign everywhere; no finding stops the export). Tests: `cards::tests::rows` (3, among them
  `card_rows_follow_the_core_table` over every fixture case), `panels::opstate::tests` (5). Gallery: *Operation card*.
- **PR 7 review follow-up** (PR #217, its own commit): while the warnings of the toolpath on screen are still being worked
  out, an operation that would be up to date shows Updating, not a "no warnings" tick; a failed generation shows *Error*
  without a count and its tip names the whole job and the status bar (`App::job_failed`), while a finding-based error
  counts the errors and says what they are; the Updating tip no longer assumes a
  settings change (it also covers the first toolpath and the checks). `panels::opstate::tests` now 7. Follow-ups, not done
  here: (N4) clamp findings show as *Warning* on the card while the export dialog signs them as errors (decided in the
  review below). (N5, for U3c) badge words drop at narrow widths (Pause first), and their hover tips cannot be
  reached from the keyboard. (N6) a pocket's finishing steps appear above the finishing-pass checkbox that switches them on.
- **PR 7 independent review** (#217, its own commit): the state now counts the warnings of a plug's own piece (they were
  left out, so a plug with a collision showed the tick); it builds core's `opstate::Toolpath` (#205's `Failed` outcome) instead of
  overriding the signals itself; a check worker that dies no longer keeps the operations Updating for good (`OpStatesKey::checking`).
  The relief's sections are core's (`opkind::section_on`), and a plug on its own piece measures its depth note and over-depth
  warning against that piece (`pieces::cut_thickness`). The row test checks that each row is drawn under its own heading.
  Maintainer decision: a collision with a clamp is an Error on the card as in the warnings list, the status bar and the
  export dialog; core's rule is now `is_error`, and the tip names the clamp without claiming it stops the export.

## Inspector width proof

Q3 of the [layout plan](../../plans/workspace-layout.md#open-questions): **360 points passes; the inspector is 360.**

`panels::tests::width_proof::the_operation_card_fits_the_inspector` draws the right panel at 360 and at 400 points times
the text scale (1, 1.25, 1.5), in English, Italian and the pseudo-locale (one child process per language), in mm, decimal
inches and fractional inches, for eight cards: a V-carve with two tools and Advanced open (flat depth, wall stock to leave
and floor cusp), a profile with tabs, a pocket with clearing and custom feeds, a relief, a flute with a pattern, a plug
from a piece (a negative X), two operations selected, and a pen with joining and fill. The tools have long names.
Advanced is open through the context flag the cards read (`widgets::set_op_advanced`), and the proof checks that the
V-carve's wall stock (0.35 mm, 0.0138 in) was drawn. The test fails when:

- any text is cut by its clip (sideways or from above or below) or leaves the inspector, or any other shape leaves it;
- the card's last text comes within four lines of the bottom of the 6,000-point window it is drawn in (egui paints only what
  is inside it, so rows below would go unchecked; `a_card_longer_than_the_window_fails_the_proof`);
- the shipped `RIGHT_W` is not one of the widths it measures;
- any form section lays out wider than the width it had;
- any number is drawn in a font other than the field's (button) font, or outside its field's text area;
- the case's representative value (10.5 mm, 0.2067 in or 15 31/32 in, as a depth) or, for the plug, its negative
  (the piece's X) is not shown whole at the display precision. Other numbers are shown at their own display precision
  (a floor cusp of 0.065 mm reads 0.07 at two decimals), as before this change.

Texts drawn cut short with an ellipsis (egui's own elision or `widgets::elide_text`), cutter names aside, are counted in
the printed table's "Cut short" column but do not fail it: a choice that does not fit is cut short, as everywhere (Q3).
The only one is the rest-tool picker's "leave as they are" on the plug card, in the pseudo-locale at text scale 1 (both
widths).

It measures with the solid scroll bar's lane taken off, so the result holds with the bar showing. All 162 combinations
pass at both widths. Bounds are in points from the inspector's inside left edge; the rendered edge is the rightmost
galley drawn in the panel (card headers included), the layout line is what a form section's layout took (`Plan::used`):

| Panel | Scale | Inside width | Widest section line (layout) | Rightmost rendered text | Least text margin | Sections with labels above, of 64 (mm / in / frac) |
|---|---|---|---|---|---|---|
| 360 | 1 | 335 | 319 | en 323.1, it 326.1, pseudo 327.0 | 8.0 (en 11.9) | en 20 / 24 / 24, it 21 / 25 / 25, pseudo 47 |
| 360 | 1.25 | 425 | 409 | 417.0 | 8.0 | en 2, it 4, pseudo 47 |
| 360 | 1.5 | 515 | 499 | 507.0 | 8.0 | en 0, it 1, pseudo 46 |
| 400 | 1 | 375 | en 356, it and pseudo 359 | 366.1 | 8.9 | en 0, it 1, pseudo 44 |
| 400 | 1.25 | 475 | en 444, it and pseudo 459 | 467.0 | 8.0 | en 0, it 0, pseudo 43 |
| 400 | 1.5 | 575 | en 533, it and pseudo 559 | 567.0 | 8.0 | en 0, it 0, pseudo 43 |

At 360 the widest section line is the whole inspector minus the reset slot: the tool and choice pickers fill their row.
The cost of 360: at text scale 1, 20 to 24 of the 64 sections put their labels above their controls in English and 21 to
25 in Italian (inches stack four more than mm). The triggers are the Corners switch (252 points) and the tool picker;
"Corners" needs 56 points beside them and 53 are left. At 400 English never stacks and Italian stacks one section.

What is shortened to fit, as before: a cutter name longer than its picker is cut short with an ellipsis (rule 4 of the
interface standards) and reads in full on hover and keyboard focus; a two- or three-way switch whose words do not fit
becomes a drop-down (`fields::choice`; in the pseudo-locale Cut, Corners and the flute's Shape), and its choice is cut
the same way. No number is shortened or drawn smaller.

Known limitation: the switch and the drop-down are different widgets (rule 3), so crossing the breakpoint drops keyboard
focus and closes an open drop-down. The inspector's width is fixed, so it is crossed when the language, text scale or
units change, or, near the breakpoint, when a number in the same section needs a wider field.

**Canvas.** At 1354 × 640, text scale 1, both panels docked: 1354 − 394 − 360 = 600 points between the panels (520 at
440). Screenshot: the canvas spans x = 394 to 995 (601 pixels with the panel edge), about 580 to the right of the ruler.
`csd::fit_panels` needs 1274 points for both panels at scale 1 (1354 fitted exactly before).

**For U1a: where the right panel is hidden today** (approved matrix): 1354 wide at scale 1.25 (needs 1463) and 1.5
(needs 1651); 960 and 680 at every scale. At 1920 both panels are docked at every scale.

**Screenshots** (`scripts/shot.sh`, not committed): the V-carve and the pocket at 1354 × 640 in light mode in English
(mm, in, frac), Italian and pseudo, and dark in English; the V-carve at 1354 × 640 at scale 1.25 and 1.5 (right panel
hidden); 1354 × 820; and at 1920 × 985 Italian fractional inches at 1.25 and pseudo at 1.5. The card fits in every one,
the pseudo-locale at 1.5 included (cut at 440 in the U0 audit). The shot-sweep baselines are local and untracked, so
there is nothing to update in the repository. Seen and left alone (not this change): the pseudo-locale overlaps the
bottom bar's "2D + 3D" and "Toolpaths"; "Floor cusp" has no Italian translation.

## Review follow-up

The items the reviews of #204–#217 found too large for their PR (single follow-up PR):

- **Export panel width proof** (#216 W6): `width_proof::the_export_panel_fits_the_inspector` draws the Export step's
  Export, G-code and Notes tabs at 360 and 400 points and every text scale, in English. It found the Export tab's two
  buttons 379 points wide in a 351-point panel at 360 × 1.5; they now go one above the other when they do not fit side by
  side. The G-code view scrolls both ways, so its lines may run past its clip.
- **A group whose widest section goes** (#212 212-4, #213 213-3): a plugin (`fields::row::plan::Settle`) looks at the end of
  every pass and asks for one more pass when a group found less than before; `Group::meet` alone could not tell a section
  would not come. Test: `a_group_whose_widest_section_goes_lays_itself_out_again`.
