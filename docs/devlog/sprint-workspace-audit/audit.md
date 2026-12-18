# U0 workspace audit: session report

This is the session report of the [U0 audit](../../plans/workspace.md#roadmap). The numbers it hands on are in the
[U0 section of the flows page](../../plans/workspace-flows.md#u0-audit-results). This page holds the method, the ranked
findings, the review of decisions W1 to W13 and the readiness summary. The
[human-validation kit](human-kit.md) lists what still needs a person.

## Baseline and conditions

- **Build.** `origin/main` at `12234c4a6615c6a38edb50cc6e18b51a2e76df32` (merge of #196), fetched at the start of the session.
  It does not include the Ext 6 or CAM-foundation work that was in progress in other branches. The build was a debug
  `cargo build -p patiocnc-gui --bin patiocnc`.
- **Display.** Xvfb at 24-bit depth, with no window manager decorations beyond the app's own. Files were chosen through zenity,
  rfd's fallback, because Xvfb has no file portal. The theme is dark unless stated, because Xvfb reports no desktop
  preference. The beginner-sign run used the light theme.
- **Config.** Each run used a fresh `PATIOCNC_CONFIG_DIR`, made by the real setup assistant: millimetres, Genmitsu 3018-PRO
  (300 × 180 × 45) and the eight starter tools.
- **Driver.** An agent (me, plus three sub-agents on separate displays) drove the app with xdotool. It logged every click, key,
  scroll and drag to a TSV file and took a screenshot after each step. The matrix used `scripts/shot.sh` and the
  `PATIOCNC_*` variables from [testing](../../testing.md).
- **Responsiveness.** Regeneration took 5–483 ms on the samples and 1.0–1.6 s on `oval_sign_phase5`. No input lag was seen.
  Under Xvfb these timings show order of magnitude only.

### What this evidence is and is not

**Measured facts** (marked **F**) are counts from the action logs and what the screenshots show. **Judgement** (**J**) is
the evaluator's reading. **Hypotheses** (**H**) need a person. Nobody new to PatioCNC took part. An agent that has read
the plans is not a first-time user: it knows where things are, it does not hesitate, and it does not misread a label in
the way a person might. Its wrong turns are a floor, not an estimate. It took no timings for F1 and F2: the maintainer
takes those with the [kit](human-kit.md). Four things could not be measured with xdotool on Xvfb: dragging a window by its
header (three attempts failed even though the code supports it), drag and drop of a file, real HiDPI scaling (text scale
was used instead) and the native file portal.

## Matrix coverage

`shot.sh` took 144 pictures with no failed run. They cover the three window sizes × text scale 1, 1.25 and 1.5 × light and
dark × en, it and pseudo × mm, decimal inch and fractional inch, over the Design, Operations and Export stages. Not every
combination was taken: each axis was varied against the 1354 × 640 baseline, and the scale and locale extremes were also
taken at 1354 × 820 and 1920 × 985. The quick `shot-sweep.py` run is reported in the
[readiness summary](#u0-readiness).

| Seen at | Scale 1 | Scale 1.25 | Scale 1.5 |
|---|---|---|---|
| 1354 × 640, Operations | both panels; canvas 520 | **no operations panel** | **no operations panel**; Export summary below the fold |
| 1354 × 820, Operations | both panels | **no operations panel** | **no operations panel** |
| 1920 × 985, Operations | both panels | both panels | both panels; card clipped on the left ("me" for Name) |

**F.** When the window is too narrow, the right (operations) panel goes and the left (project) panel stays. That is today's
order, the one [W10](../../plans/workspace-layout.md#decisions-for-the-maintainer) reverses. In Italian and the
pseudo-locale at scale 1, the operation card is clipped on the left and tool names are shortened with an ellipsis. With the
pseudo-locale and fractional inches together, the stock fields shrink until they cannot be read. At scale 1.5 the
bottom-bar labels overlap, and *Export G-code…* folds out of the header.

![Operations at 1354 × 640, scale 1.25: no operations panel](../../images/workspace/audit/m-scale125-no-operations-panel.png)

## Flows and scenarios: counts

The counts come from the action logs. "Wrong" means clicks or keys that did not move the task on; they are left out of the
other columns. Every run was at 1354 × 640 unless stated.

| Flow | Clicks | Keys / typed chars | Stage switches | Panel scrolls | Window drags | Wrong turns |
|---|---|---|---|---|---|---|
| F1 first run → export (sample) | 13 | 3 / path | 2 (+1 automatic) | 4 | 0 | 0 |
| F2 sign from scratch | 35 + 1 canvas drag | 19 / ~86 | 2 | 1 | 0 | 2 |
| F3 import messy DXF → export | 41 + 10 hovers | 14 / 6 | 2 | 7 | 0 | 5 |
| F4 inspect warnings → export (sign, 12 mm) | 3 | 1 | 2 | 1 | 0 (window cannot move) | 0 |
| F5 reorder last → first of 10 | 1 drag (auto-scroll) | 0 | 0 | 0 | 0 | 0 |
| F5 one depth on four operations | 6 | 1 field | 0 | 2 | 0 | 0 |
| F5 fold all ten cards / save preset | 10 / 3 | 0 | 0 | 0 | 0 | 0 |
| F6 thickness 18 → 12 | 2 | 2 / 2 | 1 | 0 | 0 | 0 |
| F6 change cutter | 2 | 1 | 1 | 0 | 0 | 0 |
| F6 switch machine | 9 | 2 / 6 | 1 | 3 | 0 | 1 |
| F7 offset 3 mm / array a hole | 5 / 4 | 2 / 2 | 0 | 0 | not measurable (needed: yes) | 1 |
| F8 add a 5 mm cutter from the picker | 9 | ~24 chars | 0 | 2 | 0 | 1 |

| Scenario | Counts | Result |
|---|---|---|
| Beginner engraved sign (light) | 10 clicks (2 wasted), 1 drag, 2 stage switches | Done; V-carve defaults sensible (90° V-bit, Z −1.613, 38 s) |
| DXF with open and duplicate geometry | inside F3 | Exact duplicates merged; a circle 0.01 off survives Clean up and is cut twice; unjoined outline silently not cut |
| Box, then stock thickness 12 → 6 | 5 clicks, 3 keys, 2 stage switches | Fingers and depth follow; info banner stays at 12 mm |
| Fit imported 6 mm finger joints to 9 and 12 mm | 12 clicks | Detected "6 mm design: 2 finger edges"; followed |
| Edit text after its Pocket exists | 14 clicks, 2 double-clicks, 6 keys / 18 chars, 2 stage switches, 2 wrong | Pocket follows the new letters (34 ms) |
| Ten operations, two cutters | see F5 | 8 rows visible folded; 1–2 with one card open |
| Recover from wrong tool, depth and clamp | 5 undos to the start | Steps are named; clamp add and move read the same |
| Late machine or stock switch | see F6 | Depths stay absolute; warnings appear; export stays allowed through a gate |
| Hidden vs machined | 5 clicks, 1 key, 2 scrolls | Hidden geometry is cut, and its toolpath is hidden too |
| What is outdated | 8 clicks, 5 keys, 4 stage switches | Grey paths and "generating…"; Export disabled while generating |
| Discover simulation, check, export | inside F1 | 3D preview found because the sample opens in Export |

## Ranked findings

Each finding gives the reproduction, the evidence, who it affects, the impact, the recommendation, and the package or
plan that should own it. *Owner* names a [workspace package](../../plans/workspace.md#roadmap) when the layout work fixes
the finding. Otherwise it names a follow-up outside the layout work (core checks and CAM: [Ext 6](../../plans/editing.md),
[R4.1](../../plans/cam.md#r41--structured-diagnostics-and-cancellation); model: [Q1, Q2](../../plans/workspace-layout.md#open-questions)).
**These follow-ups are recommendations; the audit changed no code and no plan scope.** At the maintainer's request, three
quick fixes followed in the same PR: see [Quick fixes after the audit](#quick-fixes-after-the-audit).

### P0: possible unsafe machining

**P0-1. A new operation inherits the previous operation's depth, including a through-cut.**
- Repro: on 18 mm stock, add a Profile and set it to 18 mm, then select text and add a Pocket. The Pocket is 18 mm deep.
- Evidence:
  - **F.** The Export checks show "No warnings: nothing too deep…", while the 3D shows the letters cut through the board.
  - **F.** Agent A saw the same with 12 mm; agent B saw a Pocket preset at full depth.
  - **F.** Root cause in code: `new_op_params` in `src/shapes/ops.rs` copies the last operation's parameters and resets depth only
    for Draw, a pen-to-cutter change and Photo (1.5 mm).
- Who: everyone, beginners most. **Impact:** a ruined part, or a part that comes loose and is thrown when it should only have been engraved.
- Recommendation:
  - A new operation's depth should come from its kind and not from the previous operation (product follow-up; the doc comment
    already promises "a depth that suits the kind").
  - A depth that reaches the stock thickness should say it cuts through, in the row and in the summary. This is the
    layout's F6 need, U3b states and U3c.
  - A Pocket, V-carve or engrave at full thickness deserves a check finding (Ext 6).

![A new Pocket inherits the Profile's 18 mm](../../images/workspace/audit/p0-pocket-inherits-depth.png)
![Checks green while the letters cut through](../../images/workspace/audit/p0-checks-green-cut-through.png)

**P0-2. No reach warning: the starter tools have no cutting length, so the too-deep check is skipped.**
- Repro: run the setup assistant, then give a 1 mm end mill an 18 mm Profile. Or run *Generate → Box with finger joints*: its
  automatic Profile uses the 1 mm end mill at 12.2 mm, 25 passes and 1 h 54 min.
- Evidence:
  - **F.** No finding appears.
  - **F.** `src/checks.rs` raises `TooDeep` only when `flute > 0`. All eight starter tools in the assistant's library have no
    flute length: `tool()` in `src/toollib.rs` seeds every tool with `flute: 0.0`.
- Who: beginners with the starter library. **Impact:** a broken cutter, or a holder that rubs the work.
- Recommendation:
  - Give the starter tools real cutting lengths.
  - When the cutting length is unknown, raise a finding once the depth goes past a few diameters.
  - Have the box generator choose a tool that can reach.
- Owner: tool library and Ext 6 checks, not layout.

![1 mm end mill at 18 mm, no warning](../../images/workspace/audit/p0-no-reach-warning.png)

### P1: prevents completion, or very hard and risky

**P1-1. The export review is taller than a 640 px window.**
- Repro: at 1354 × 640, open *Export G-code…*. With three operations the dialog needs about 735 px.
- Evidence:
  - **F.** The title, Cancel and Export… are off-screen.
  - **F.** The dialog does not scroll, and Return and Tab do nothing.
  - **F.** Seen in F1, F3 and F6. Agents finished only by resizing the window to 800–900 px.
- Who: the laptop users the plan names as its target. **Impact:** export cannot be completed by pointer at the size the plan promises.
- Recommendation: a scrolling body with pinned buttons. The dialog breaks rule 6 of the [standards](../../engineering/interface.md)
  ("Every screen works at 1354 × 640 and at a 1.5 text scale").
  This needs no layout decision and could be fixed before U4b. Owner: U4b, or a standalone fix.

![Export review at 640 px: no buttons](../../images/workspace/audit/p1-export-dialog-640.png)

**P1-2. Geometry that is skipped is reported only as an info note.**
- Repro: import `messy.dxf` without Clean up, then Profile all.
- Evidence:
  - **F.** "Op 1: 3 open path(s) skipped" appears in blue in Notes.
  - **F.** It does not appear in Checks or in the export gate, which lists only "Shapes extend beyond the stock".
  - **F.** The 3D shows the outline is not cut.
- Who: people who import. **Impact:** a job that leaves a part uncut. A person who trusts the gate will find out at the machine.
- Recommendation: skipped geometry becomes a warning finding that names its operation. This needs structured findings,
  which supports the plan's ordering of U4a after R4.1 and Ext 6.

![Gate omits the skipped outline](../../images/workspace/audit/p1-skipped-outline-not-in-gate.png)

**P1-3. Hiding a drill point hides every sign of its hole, but the hole is still drilled.**
- Repro: hide one drill circle or its layer in Objects.
- Evidence:
  - **F.** Its marker vanishes from the canvas (a drill's path is a plunge with no extent on the plan), but the G-code drills
    all four holes.
  - **F.** In code, hiding skips only the shape (`gui/src/canvas/render.rs`); the toolpath overlay has no filter for hidden
    shapes, so a Profile's or Pocket's path should stay drawn. Not retested with those kinds.
  - **F.** A note says "Hidden layers and objects are still cut", and the export summary repeats it.
  - **J.** The canvas contradicts the note.
- Who: anyone who tidies the drawing. **Impact:** a cut the person believes was removed.
- Recommendation: keep drawing the toolpaths of hidden geometry, dimmed, or mark the operation row "cuts hidden shapes".
  Owner: U3b states and U3c rows; the skip toggle is Q1.

![Hidden circle: toolpath gone, still drilled](../../images/workspace/audit/p1-hidden-object-toolpath-hidden.png)

**P1-4. The eye in the Export list hides an operation from the preview only; its tooltip does not say it is still exported.**
- Evidence:
  - **F.** "1 operation hidden" shows the simulation at 17:36, while the status bar says 22:31.
  - **F.** The review and the file still contain the Pocket, with no note.
  - **H.** People will use the eye to skip an operation.
- Recommendation:
  - Extend the tooltip ("Shown in the 3D preview. Click to hide it") to say the operation is still exported.
  - Add a line in the review when a hidden operation is exported.
  - A real skip is Q1.
- Owner: U4b, product Q1.

![Eye hides the Pocket from the preview; it is still exported](../../images/workspace/audit/p1-preview-eye-still-exported.png)

**P1-5. "Export anyway" is the accent primary button of the gate, even with a clamp collision.**
- Evidence:
  - **F.** The gate's primary button reads "Export anyway".
  - **F.** The Export badge counts 1 of 3 warnings, because clamps are not counted.
  - **F.** The exported file carries no warning comments.
  - **F.** The gate does not return until the warnings change.
- Who: everyone. **Impact:** the safe path is the secondary one.
- Recommendation: make "Review" or "Go to warning" the primary button, and keep "Export anyway" available but neutral.
  Count every finding in the badge. Optionally, write the warnings as comments in the header. Owner: U4a counts and U4b
  review. The plan's "existing export safeguard tests unchanged" still holds, because this adds weight and removes nothing.

![Export anyway as primary](../../images/workspace/audit/p1-export-anyway-primary.png)

**P1-6. At text scale 1.25 and above, the operations panel disappears at 1354 wide.**
- Evidence:
  - **F.** At scale 1.25 and above the operations panel is missing at 1354 wide (matrix table above). Both panels fit at
    1920: `fit_panels` needs 520 + 834 × scale px, 1563 at 1.25 and 1771 at 1.5.
  - **F.** The way back is weak: the header's operations toggle shows as off, and its tooltip offers to show the panel in
    place of the project panel (`gui/src/csd.rs`).
  - **F.** At scale 1.5 and 1354 × 640, the Stock Height field is clipped, *Export G-code…* folds away, "What this will do"
    is entirely below the fold and the status bar is clipped.
- Who: the 125–150 % laptop users of goal 2. **Impact:** the main panel of the Operations stage is gone; getting it back costs the project panel.
- Recommendation: W10 as approved; U1a's "opens over the canvas from its header toggle".

### P2: repeated confusion, extra interaction, lost workspace

| # | Finding (F unless marked) | Evidence | Owner |
|---|---|---|---|
| P2-1 | In Operations the three-row toolbar plus the selection bar cover the top ~230 px of a 520 px canvas (S2); with one wide card, the bar overflows | [s2](../../images/workspace/audit/s2-operations-canvas-covered.png) | W1, W4: U2a, U2b |
| P2-2 | The tool window hides 54 % of the selected outline (Offset) and 100 % of the selected hole (Array) (S3) | [offset](../../images/workspace/audit/s3-offset-hides-selection.png), [array](../../images/workspace/audit/s3-array-hides-hole.png) | W5: U4c |
| P2-3 | Footers change under the pointer: Fillet's Close moves 18 px after Apply; Array's footer becomes Update/Flatten/Remove/Close, so a Close click hit Flatten | [array footer](../../images/workspace/audit/f7-array-footer-changes.png) | U4c "one footer convention" |
| P2-4 | An Offset copy silently joins the source's "Profile outside": the estimate goes from 22 to 37 min with two through-cuts and no feedback | [offset joins](../../images/workspace/audit/f7-offset-copy-joins-profile.png) | Editing-plan follow-up; U3b stale/state |
| P2-5 | *+ Add operation* in Design with no operations does nothing; its tooltip points at a panel that is not on screen (seen twice) | [dead end](../../images/workspace/audit/sign-add-operation-dead-end.png) | W11: U2b, U3c |
| P2-6 | A canvas click places left-aligned text at the click, so it runs off the stock; the Text window covers 40 % of the stock, so a click there lands in the window and puts the text at X0; badges are drawn over the letters | [text](../../images/workspace/audit/sign-text-off-stock-badges.png) | U2b, U4c; drawing-tool follow-up |
| P2-7 | Every card starts expanded; 8 of 10 rows are visible only when all are folded (10 clicks), and 1–2 with one card open; the shared multi-edit card sits out of view (2 scrolls) | [ten ops](../../images/workspace/audit/f5-ten-ops-folded.png) | W2: U3c |
| P2-8 | The Objects list shows 1 of 6 rows under Machine and Stock, and 3 at most (S5) | [objects](../../images/workspace/audit/s5-objects-one-row.png) | W3: U2a |
| P2-9 | Findings appear on six surfaces; the centred window cannot move and covers the 3D marker; *Go to operation* does not focus the field and leaves the window open; the banner wraps to four clipped lines in Operations; the drill says only "depth exceeds stock thickness" | [banner](../../images/workspace/audit/f6-thickness12-banner.png) | W8: U4a |
| P2-10 | "Outside the machine (696 moves)" names only Operation 1; the drills of op 3 at X 202–206 on a 200 mm machine are counted but not named (code: only `bad.first()` is named) | [outside](../../images/workspace/audit/f6-outside-machine-names-op1.png) | Ext 6 (name every operation) |
| P2-11 | F8: a new tool copies the selected 1 mm tool's feeds; on return the operation still uses the old tool; the library opens on another tool and lists duplicate names; the 5 mm tool took the job from 6 min 43 s to 48 min with no hint | [new tool](../../images/workspace/audit/f8-new-tool-not-selected.png) | F8 follow-up; tool library |
| P2-12 | During generation the export review mixes new parameters with old times, and the Export list is stale and unmarked (Export itself is safely disabled) | [stale](../../images/workspace/audit/stale-review-while-generating.png) | U3b states, U4b |
| P2-13 | After 12 → 6 mm on a box, the info banner still says 12 mm; for an intended through-cut the inline text says "into the spoilboard" while the banner recommends 0.1–0.3 mm through | [box banner](../../images/workspace/audit/box-stale-banner.png) | Ext 6 wording; U3b |
| P2-14 | Tab from the selection bar's X goes to the left panel's "Machine" header, and Enter collapses it; the tool search box is not focused, so typing switches canvas tools | [tab](../../images/workspace/audit/f2-tab-jumps-to-machine-header.png) | U2a Tab-order test; U5 focus |
| P2-15 | Clicking a shape in Operations scrolls the panel back to operation 1 | log, F2 | W13: U3c |
| P2-16 | Double-clicking text in Operations opens Rotate; the hint says "Double-click: edit the text" | [rotate](../../images/workspace/audit/text-dclick-opens-rotate.png) | U2b canvas modes |
| P2-17 | A circle 0.01 mm off its twin survives Clean up and is cut twice | agent A log | Ext 6 importer checks |
| P2-18 | Tool changes are not marked in either list, and the Export list shows no tools | agent B | A13: U3c, U4b |
| P2-19 | The warning bar flickers during "checking…", moving the canvas ~85 px | agent B | U4a (no bar) |
| P2-20 | Counts disagree: "12 shapes have no operation" against a status bar of 2; "5 shapes" for one text object | F2, T4 | U5 wording |
| P2-21 | Air cut is set per operation (3 ticks, 3 scrolls) and no row shows it | F1 | Product follow-up |
| P2-22 | Box generator: the layout (172 × 266) is placed beyond 200 × 150 stock, and two banners take ~80 px | [box](../../images/workspace/audit/p1-box-1mm-tool.png) | Generator follow-up |

### P3: inconsistency or minor inconvenience

- Fields have tiny text: Pass "0.5" and depth "6.2" (form rule 2) ([picture](../../images/workspace/audit/form-pass-field-tiny.png)). Owner: U3a.
- The setup assistant's machine page opens already scrolled, with its title clipped.
- There is no confirmation after a successful export.
- In the pseudo-locale the menus fold into ☰; the card is clipped at scale 1 ([picture](../../images/workspace/audit/m-pseudo-card-clipped.png)), and so are the stock fields with fractional inches ([picture](../../images/workspace/audit/m-pseudo-infrac-stock-fields.png)). At 1920 wide and scale 1.5 the card is still clipped ([picture](../../images/workspace/audit/m-1920-scale15-card-clipped.png)). Bottom-bar labels overlap ([picture](../../images/workspace/audit/m-pseudo-scale15-bottom-bar.png)). This is evidence for Q3: the card is clipped at today's 440 already.
- Labels and markers are drawn over geometry: the "Start 1" label covers the letters, and the info and warning badges sit on the shapes.
- History labels a stock change "Edit 2 shapes" when the joints refit; clamp add and move read the same.
- After a successful clean, Clean up says "Nothing to clean up" with an orange icon. Drill X is written with a +0.001 offset.
- The Machines dialog overscrolls into blank space and has no "use this machine" button. Once a *Clear with* tool is set, there is no "none" entry for it.
- "Estimated time" is not greyed while generating. Text position drifts from 40.00 to 39.23 after an edit.
- Undo and Redo appear twice (S7). Two of six status segments are diagnostics, and the hint wraps (S8). Owner: U2b, U1b.
- In Italian, "What this will do" stays English. That is by design for the G-code summary; a translated summary was not judged here.

## Decisions W1–W13 against the evidence

This is judgement: the evidence supports or weakens a decision, and **no decision is overturned here.**

| | Evidence | Reading |
|---|---|---|
| W1 inspector everywhere, bar goes | S2 confirmed: ~230 px of a 520 canvas covered; bar overflow; Tab order escapes the bar | Supported |
| W2 list in navigator, form in inspector | 1–2 of 10 rows visible with one card open; 10 clicks to fold; multi-edit card out of view; F5 reorder still took one drag thanks to auto-scroll | Supported; the fallback (a) is not indicated |
| W3 job setup in inspector | F6 needs a stage switch for one number; Objects list 1–3 rows | Supported |
| W4 docked tools column, context bar | Toolbar wraps to three rows at 520 px | Supported |
| W5 / U4c tool tasks in inspector | 54 % and 100 % of the selection hidden; footers move under the pointer | Supported; add "buttons do not move after Apply" to U4c's gate |
| W6 label *Preview* | The sample opens in Export, so F1 never had to find it; no newcomer data | Not measurable here: human-pending |
| W7 two-way navigator switch | Not exercised | No evidence |
| W8 one Checks list | Six surfaces; immovable window; badge counts 1 of 3; skipped paths only in Notes | Supported; **reconsider scope**: the list must include what is now only an info note (P1-2), and the gate's primary action (P1-5) |
| W9 status bar zones | S8 confirmed; time not greyed while stale | Supported |
| W10 navigator gives way first | Today the operations panel goes first at scale ≥ 1.25 at 1354 wide; the header toggle swaps it for the project panel | Strongly supported |
| W11 one Add-operation gallery | Nine buttons in three rows; the Design entry is a dead end with no operations | Supported; the gallery must also work from Design (P2-5) |
| W12 Advanced as a filter | Air cut needs Advanced plus 3 scrolls; not otherwise tested | Weak evidence |
| W13 active operation holds the inspector | Panel scrolled back to op 1 on a shape click | Supported |

**For the maintainer to reconsider.** None of these overturns an approved decision.

1. **Q2 and the through-cut display.** P0-1 shows the risk is real today and not only after a late stock change. "A depth that
   reaches the stock thickness says it cuts through" should not wait for U3c alone: a core finding (Ext 6) can carry it
   earlier.
2. **Q3, the inspector width.** At 440 the card is already clipped in Italian, the pseudo-locale and at scale 1.5. 360 will be
   harder. U3a's proof should use these exact cases (the plan already names them), and 400 may be needed.
3. **U4b's safeguards.** The review's primary action and the 640 px fit (P1-1, P1-5) are safety and completion issues that
   need not wait for the U4a chain.
4. **U4a's dependency.** P1-2 confirms that U4a needs structured diagnostics: an info note is where skipped geometry hides today.

## Recommended adjustments

These are for the maintainer to accept or not, in order of value for effort.

1. **Product and CAM follow-ups outside the layout work**, P0 first:
   - Fix new-operation depth defaults (P0-1).
   - Give the starter tools cutting lengths, with a finding when the length is unknown (P0-2).
   - Report skipped geometry as a warning (P1-2).
   - Name every operation in "outside the machine" (P2-10).
   - Catch near-duplicate circles (P2-17).
2. **Standalone small fixes** that need no layout decision:
   - Make the export dialog scroll with pinned buttons (P1-1).
   - A tooltip and review line for the preview eye (P1-4).
   - Make the gate's safe action primary (P1-5).
   - Fixed footers in tool windows (P2-3).
   - Make *Add operation* work from Design (P2-5).
   - Select the new tool on return from the library (P2-11).
   - Fix the Tab order and focus the search box (P2-14).
   - Make double-click edit text in Operations (P2-16).
3. **Package gates.** The plan is not changed here; the maintainer may add:
   - U4c: "no footer button moves after Apply".
   - U3c: tool-change break and through-cut state.
   - U4a: "a skipped path is a finding".
   - U1a: the scale-1.25 case at 1354 × 820.

## The maintainer's recorded session

On 17 December 2026 the maintainer recorded two sessions on their own Windows desktop at 1920 × 1026. The commit they built
was not recorded. This is the first evidence from a person, but **not from a newcomer**: the maintainer knows the program.
The recordings are silent, so everything below comes from frames sampled every 2 s, reviewed by agents and checked by me.
Labels follow the same rules as the rest of this report.

A screen-recording bar sat over the stage tabs, so stage switches went through Ctrl+1/2/3. The 18 s of tab clicks that did
nothing are left out as an artefact of the recording.

**F1 (sample editing, 5:33).**
- **F.** The setup assistant took 2:18. "tx35" found nothing, so the maintainer browsed the presets, chose *Other* and typed
  2200 × 3400 × 200, rapids, spindle and post. Max feed and Max plunge were set to 0 ("no limit").
- **F.** The sample opened in Export and the 3D view was ready 2 s later. Design then opened at **4 % zoom**, fitted to the
  2200 × 3400 machine, with the 200 × 150 stock a speck. It took about 6 s of zooming each time.
- **F.** Air cut was ticked on all three operations by 4:52, including about 28 s spent outside the app.
- **F.** The recording ends before any export, so **F1 has no complete time**.

**F2 (new sign, 16:27).**
- **F.** The task was changed along the way: stock 200 × 150, a 176 × 120 rectangle filleted r11 *after* the operations, a
  V-carve in place of the pocket, and about 6 min spent trying the Flute operation and the tool library.
- **F.** Export was written at 16:24, after about 35 stage switches (14 in the first 8 min). The agent made 2 on the specified task.
- **J.** This is not a clean F2 time and should not be used as the baseline.
- **F.** Sub-task times: stock 16 s; rectangle 6 s; four inset holes about 50 s (by editing X/Y/W/H of selections); drill with a
  new tool 1:24; text 40 s; profile about 1:40 over three visits; V-carve 18 s; three 3D checks about 1:30.

**What the person did that the agent did not** (F, with frames):

| # | Seen | Severity | Relation |
|---|---|---|---|
| H1 | A new Profile was created with the Drill's **tool**, its 3 mm depth and 0.5 mm passes (10 min 31 s for a 3 mm groove); the depth was then fixed to exactly the stock thickness ([picture](../../images/workspace/audit/h-profile-inherits-drill.png)) | P0 | Confirms P0-1 and shows the tool is copied too |
| H2 | *+ Add operation* in Design: with no operations it shows only a tooltip; once a Drill exists it lists **only existing operations to join** ("Drill"), never a new kind. Twice the maintainer gave up and pressed Ctrl+2 ([picture](../../images/workspace/audit/h-add-operation-offers-only-existing.png)) | P2 | Extends P2-5; the "set a toolpath in Design" confusion |
| H3 | To make the engraving wider and deeper, the maintainer offset the text 1 mm outward in Operations (the 23 copies joined the V-carve), then used *Edit shapes → Replace with selection* to cut the copies instead of the text. It worked as intended, but the editable text is no longer cut: editing it later changes nothing in the carve, and nothing on the text or the operation row says so ([before](../../images/workspace/audit/h-offset-text-replaces-before.png), [after](../../images/workspace/audit/h-offset-text-replaces-after.png)) | P2 | Not a bug (the maintainer confirmed the intent). A missing setting (V-carve wider or deeper than the letters) worked around with geometry; P2-4 again |
| H4 | The tool library has no drill-bit shape (the Shape list was opened four times). The new "drillbit, 6mm" kept the 1 mm end mill's feed 500, plunge 150, 0.5 mm pecks and 18000 rpm | P2 | Confirms P2-11 |
| H5 | TX-35 is not in the assistant or the machine list. It ships in `examples/machines/tx35` and is reachable only through File → Import machine… with that file. The hand-made machine uses the generic Mach3 post and numbers tools T1–T4 in order; the export review warns "Check the tool rack's slots (T1–T4)" | P2 | New; on an ATC, wrong slot numbers load the wrong tool |
| H6 | The canvas fits to the machine, so a large machine shows the stock at 4 % | P2 | New |
| H7 | The summary says an air cut runs "10 mm above the stock", but `air_lift` raises by 10 mm or by depth + 2 mm, so a through-cut's lowest move is **2 mm** above the top ([picture](../../images/workspace/audit/h-air-cut-profile-z2.png)) | P2 | New; a clamp 2–10 mm high is hit in the run meant to prove the job safe |
| H8 | Ticking *Pattern* on the Flute card widened the card, and the right panel stayed clipped by about 20 px on its left edge for the rest of the session ("peration presets", "ame") ([picture](../../images/workspace/audit/h-panel-clipped-after-pattern.png)) | P1 | The "crash" the maintainer reported (confirmed by them): the panel stays broken until restart; Q3 and U3a |
| H9 | Things moved under the pointer: the "N shapes have no operation" banner counts glyphs ("24 shapes" for one text) and pushes the left panel 15–20 px down and back; "checking…" and "generating…" shift the status bar; a *Generate* button appears in the header; entering Operations jumped the zoom 92 → 42 → 87 % | P2 | Confirms P2-19 and P2-20; U1b, U4a |
| H10 | A Flute on an open line, which is cut, raised "1 open shape is skipped (it needs closed shapes)" in Design, while the export review said "No unresolved toolpath warnings" | P2 | New: a false warning, the reverse of P1-2 |
| H11 | At 1:50 the stage flipped from Operations to Design while the tool library was open; the cause is not visible | P3 | Needs a reproduction |
| H12 | The drill was left at its default 3 mm on 18 mm stock (the task asked for through) with no prompt; the 6 mm end mill's max pass was raised to 10 mm with no comment | J | Judgement: defaults and limits deserve a check (P0-2) |

**The crash.** The maintainer confirmed that the "crash" they reported is H8: after ticking *Pattern* on the Flute card the
right panel stayed clipped for the rest of the session. No panic or crash dialog was recorded, and the one stage switch during
playback (15:18) left the layout intact.

**For the decisions.** The maintainer's confusion went both ways: setting a toolpath in Design (H2) and offsetting the text in Operations to
change the carve (H3). **J.** This supports W1 and W11, one inspector in every stage and one *Add operation* that works from
Design, and it is evidence for the maintainer to judge how firm the stage boundary should be. The target layout keeps the
drawing tools in Operations (W4) and adds the gallery to Design. H3 shows that a design edit in Operations changes membership
without saying so, and that needs a state on the row (U3b) as much as a layout.

## Quick fixes after the audit

After the recorded session the maintainer asked for the quick fixes. They were written on `main` at `12234c4` and merged
into this branch with `main` at `918d4f0`. Each has a test that fails without it:

| Finding | Fix | Test |
|---|---|---|
| P0-1, H1 (narrow) | A new operation of another kind never takes a depth at or past the stock thickness: it falls back to the default depth (at most half the stock) and the default pass. Another profile still may. Inheriting the tool and the other settings is unchanged: that is decision 7e of the model plan | `a_new_operation_of_another_kind_does_not_take_a_through_cut_depth` in `src/shapes/ops/tests.rs` |
| P1-1 | The body of *Export G-code* scrolls between the header and the buttons, so Export… and Cancel stay on screen at 1354 × 640 | A new "export with warnings" case and a "below the window's bottom" rule in the dialog audit, `gui/src/audit.rs` |
| H8 | The Flute card's wave row (size, every, shift) wraps, keeping each label with its field, so the right panel keeps its 440 points with a pattern on, in millimetres and inches | `a_flute_pattern_keeps_the_panel_width` in `gui/src/main.rs` |

Not quick, and why:

- **P0-2.** A tool's cutting length also changes generation (the pass plan, the single finishing pass, V-carve obstacles), so
  seeding the starter tools changes G-code and golden files. The other half, a finding for an unknown length, belongs to the
  Ext 6 check registry in `src/checks.rs`.
- **H7** (the air-cut summary's "10 mm above"), **P2-10** (one operation named in "outside the machine") and the **P1-4** tooltip
  each touch a file another PR was changing (#201), or need a new string in every locale.
- **H2, H4, H5, H9–H11** need a design decision or a reproduction.

### Fixed in the review follow-up

The review of PRs 197–203 fixed these on branch `ai/fervent-darwin-tysme7`, each with a test that fails without it. P0-2 and P1-5
followed the maintainer's decisions on the reviewer's recommendations:

| Finding | Fix | Test |
|---|---|---|
| H7 | The air-cut summary row says the lowest move stays at least 2 mm above the stock, which holds for every depth (`air_lift`), instead of "10 mm above" | `the_air_cut_row_states_the_clearance_the_lowest_move_keeps` in `src/summary.rs` |
| P2-10 | "Outside the machine" is one finding per operation that leaves the area, at its own first move out | `every_operation_outside_the_machine_area_is_named` in `src/checks/tests.rs` |
| H10 | No "open shape is skipped" for a Flute or Draw on an open line: both cut it (`OpKind::takes_open_shapes`) | `an_open_line_in_a_kind_that_follows_lines_is_not_reported_skipped` in `src/checks/tests/drawing.rs` |
| P1-4 | The eye's tooltip says a hidden operation is still exported | a wording change; no test |
| P0-2 (the finding half) | An end mill (flat, ball, bull nose) with no cutting length set raises the too-deep finding past three diameters, asking to check the flutes or set the length. Seeding the starter tools with real lengths, which changes G-code, stays open | `an_end_mill_with_no_cutting_length_is_asked_about_past_three_diameters` in `src/checks/tests.rs` |
| P1-5 | *Before you export*: Review warnings is the primary button; Export anyway is a plain one | `the_export_question_leads_to_the_warnings` in `gui/src/checkui.rs` |

It also corrected the P1-1 fix: with 40 points for the buttons' row the window came out 2 points too tall at 1354 × 640 and its
top went under the program's header. The dialog audit now reports a window that starts under the header.

## Pending a real person

None of these blocks U0's agent part. They stay open in the [kit](human-kit.md):

- Clean F1 and F2 times: the recordings above give sub-task times but no complete F1 and an F2 with a changed task.
- First-click and discovery evidence for W6 and for "Cut whole layers" (needs a newcomer; Q4 says none takes part).
- Window drags in F7 (the harness could not drag by the header).
- Drag and drop of a file onto the canvas.
- Real HiDPI scaling and the native file portal.
- Whether people read the hidden-layer note and the export gate before exporting.
- Whether "Export" as a stage name causes hesitation (F1).

## U0 readiness

**The central question.** Can a person go from a blank project to understandable, independently checked machining output
without already knowing how PatioCNC is organised? **Not yet with confidence.** **F:** The path exists and was completed
in every flow. **J:** It is not yet *confident*, for four reasons:

1. Two defaults can produce an unsafe job that the checks pass as green (P0-1, P0-2).
2. At the smallest promised window, export cannot be completed by pointer (P1-1).
3. The canvas and the gate disagree with what will be cut (P1-2 to P1-5).
4. Several first steps are dead ends or hidden (P2-5, P1-6).

The simulation and "What this will do" are good once found; F1 finds them only because the sample opens there.

**U0 status.**
- Agent measures: done.
  - The matrix: 144 pictures, no failures.
  - F1 to F8 and eleven scenarios, counted.
  - S1 to S9 retaken.
  - Every flows-page hypothesis dispositioned.
  - W1 to W13 reviewed.
- Quick sweep: `scripts/shot-sweep.py` passed (88 pictures, 44 states × 2 sizes, "no problems found in the pictures themselves"). There is no baseline to compare against, so no comparison was made.
- Still open: the maintainer's timing of F1 and F2, and the maintainer's review of this audit (the U0 gate).
- No decision is overturned. Four are flagged for reconsideration above.
- The P0 items are outside the layout plan's scope and are recommended as follow-ups that should not wait for U1 to U5.
