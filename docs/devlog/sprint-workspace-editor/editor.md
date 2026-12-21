# Workspace editor · Session 3A

## U1a work contract

```text
Target:      main
Base:        46721843b3b81197699016c2252641dfb411527f
Scope:       Responsive frame and header only. Preserve panel contents, CAM, persistence and Checks semantics.
Owns:        gui/src/, locales/, docs/features/interface.md, docs/testing.md, scripts/shot-sweep.py, docs/devlog/sprint-workspace-editor/, affected walkthroughs. Open PR overlap: none.
Depends on:  U0 #203, U3a through #218 (360 points), W1–W13 approved
Plan:        docs/plans/workspace.md#roadmap and docs/plans/workspace-layout.md
Acceptance:  W10 panel table, header at 680, narrow sweeps and common visual and interaction gates. No golden drift.
Verify:      integration
Evidence:    Pending implementation.
```

Delivery order is U1a, U2a, U2b, U3c. Serialize all frame and language changes.
Use the [audit](../sprint-workspace-audit/audit.md) for counts and H1–H12. Clean F1 and F2 maintainer timings are unavailable.

## U1a implementation and first review

[PR #219](https://github.com/JelmerV/PatioCNC/pull/219) targets main. The frame uses actual panel widths.
Until U2a moves setup to the inspector the project form still needs 394 points. W10 reserves the inspector first.
At 1354×640 the Operations inspector stays docked at 1.25, where [U0 P1-6](../sprint-workspace-audit/audit.md)
lost it. At 1.5 the effective width is about 903 points, below the 920 threshold, so either panel opens from
the header. The new Checks action opens the existing warnings window. The unified list belongs to U4a.

- 7dd2704f passed 57 focused GUI tests. The independent reviewer requested changes after finding that the Part
  editing bar could obscure the project panel. Reproduced at 680×640 with 22 px text on the parts fixture.
- Correction cycle 1 adds a narrow sweep scene for that conflict alongside the two Operations panel scenes.
  No existing state removed. Check for an unobstructed panel, then dismiss it and confirm Part editing continues.
  See the PR for candidate-specific results and the evidence branch.

## U2a work contract

```text
Target:      ai/workspace-editor-frame
Base:        ea2938a67c1293a0b2dfc126e5ecb1b8391487bf
Scope:       U2a Design inspector, Shapes, Job setup, job card and navigator. Preserve editing capabilities. No CAM or data changes.
Owns:        gui/src/, src/workflow.rs, locales/, docs/features/, docs/testing.md, scripts/shot-sweep.py, docs/devlog/sprint-workspace-editor/. Serial handoff from same-session #219 on its completed head. No other overlap.
Depends on:  #219, merged U3a
Plan:        docs/plans/workspace.md#roadmap and docs/plans/workspace-layout.md W1 W3 W7
Acceptance:  Only selection handles over drawing, field parity, Tab order, panels and job setup accessible, U0 visual and interaction checks. No golden drift.
Verify:      integration
Evidence:    Pending.
```

### Handoff and U2a checkpoints

- [#219](https://github.com/JelmerV/PatioCNC/pull/219) ready at ea2938a67c1293a0b2dfc126e5ecb1b8391487bf.
  The correction passed 128 focused checks, both workspace suites (2450 passed each, 22 skipped or ignored),
  formatting, Clippy, docs, sizes, fixture diff and CI. A fresh reviewer approved the correction.
  [Frame evidence](https://github.com/JelmerV/PatioCNC/tree/91aefc5d2ceb9c0aceb44faea93812953bddc25b/U1a)
  includes the failed and corrected Part scene. The sweep used a render-ready wait and the repository image
  checks on 276 captures. The scale and language matrix was sampled visually, with some early frames.
- [#224](https://github.com/JelmerV/PatioCNC/pull/224) follows #219. The other open contracts at handoff
  (#220–#223) own verification and reader boundaries, with no GUI or workflow overlap. The Design sweep adds
  a single selection and on-demand shape and setup scenes. W10 now uses the 264-point navigator and 360-point
  inspector. The job card targets U0 F6, the shape inspector targets S2 and the object tree targets S5.
- 8081a769 moves job setup. Its CI flagged a nested conditional, the Part overlay interaction and the tool-window
  button audit. Check the subsequent inspector commit and PR evidence before relying on that intermediate build.

### U2a correction and updated base

- ece887d6 passed the dialog and layout audit. Independent review caught the inspector using a trimmed display
  label while typing a name. fc192df3 preserved the raw names and showed the machine reselection prompt.
  A fresh review approved that SHA. All 47 focused tests, CI and both local suites (2455 passed, 22 skipped
  or ignored) passed there. The 290 scene captures had one flag, the full-width Shortcuts window obscuring
  the inspector. The inspector was visible in the corresponding drawing scene. The scale matrix captured 270.
- #219 merged outside this session. GitHub retargeted #224 to main. 2eae464b incorporates main at
  70da3b282a070443a84b90cf24187f67d10ec2d9, including the frame follow-up and usage monitoring.
  Only the interface guide conflicted. The inspector patch to main.rs and locales was unchanged by integration.
- The combined branch exceeded two size limits. Job setup now lives beside the job card. The remaining
  40241-byte gui/src/main.rs needs a layout-test split. #235 also changes that test module and operation cards,
  and #235 and #237 touch the locale template. No new edits to their files. Recheck ownership and the actual
  base before resuming. U2b must include the newly documented header overflow. U3c follows U2b.

### U2a unblocked on main 12dda12

- #235 merged, which releases main.rs, the operation cards and the locale template. Main at
  12dda125 merged without conflicts. `layout_tests` moved unchanged to gui/src/tests/layout.rs, a
  `#[cfg(test)] mod tests;` the source lints recognise as test code. The child-process filter follows the
  new path, `tests::layout::panel_width_in_one_language`. main.rs is now about 31 KB.
- A fresh independent review of the merge approved it with no blockers. Two of its minor findings are fixed.
  Esc now leaves a canvas session, tool window, drag or drawing tool before it closes a docked inspector
  override. A floating panel still closes first. The stock card shows an unknown appearance or material as
  the default without writing it to the project while drawing.
- Still open (minor): Change stock clears the Design selection, import cards appear only in Design's Job setup,
  the Clamps header lost its keep-out subtitle, and the Inspector menu label also toggles Export's tabs.

## U2b · tools and context

The maintainer merged #224 at 8891e061 after splitting the layout tests and prioritizing canvas Esc. #235 also merged. Preserve those changes and the new Chamfer operation. #226 still edits the locale template, so reuse translated actions. #240 owns native curve planning only.

```text
Target:      main
Base:        8891e061739123f4857a137295a2f28ca22293c8
Scope:       U2b drawing tools, single-row context bar, header overflow and empty-project actions. Preserve precision, keyboard and mode behavior. No CAM, Preview or persistence changes.
Owns:        gui/src/canvas/, gui/src/csd.rs, gui/src/csd/, gui/src/frame.rs, gui/src/histui.rs, gui/src/editpoints.rs, gui/src/startpt.rs (explain existing eligibility), gui/src/toolhost.rs (remove obsolete Edit points anchor only), gui/src/app/canvas_state.rs, gui/src/zoomcard.rs, gui/src/theme/, gui/src/gallery.rs, gui/src/main.rs, gui/src/tour.rs, gui/src/tests/, gui/src/usage.rs, gui/src/usage/tests.rs, gui/src/lints/, associated GUI tests, docs/features/, docs/testing.md, scripts/shot-sweep.py, docs/devlog/sprint-workspace-editor/. No overlap. Leave recovery and locales to #226.
Depends on:  #219 and #224 merged. U3c follows this PR.
Plan:        docs/plans/workspace.md#roadmap and docs/plans/workspace-layout.md W4
Acceptance:  Fixed row from 680 to 1920, accessible overflow, docked tools and zoom, empty actions, no floating_bar, no duplicated history buttons. No golden drift.
Verify:      integration
Evidence:    Pending.
```

#241 targets main. The header overflow interaction and width/language checks passed on f642bdaf.
32f5c458 docked the tools and e0df9ca4 moved scoped drawing history into Edit → History.
The first focused run caught test discovery and mutable App helper lint failures.
92958e72 uses the repository's tests.rs convention and an App method. The screenshot sweep adds
empty Design, interactive rotation and drawing history. Check the PR for the tested head and final evidence.

Review of 9cbd7ffb requested changes. The first correction covers preview ownership between
Simplify and Fillet, the point conversion warning, the Arrange guard on Rotate, labelled actions
and accurate start-point prerequisites. Local checks through clippy passed before stopping the
superseded run. #242 is a main sync into native curves. Its only conflict resolutions are outside
the workspace contract. Rechecked #226 and #242 before adding the start-point helper.

Correction 1 also addresses the Linux GUI failures on 9cbd7ffb. Tab stays in side panels.
The negative-coordinate test points below the stock again. The old Edit points dialog checks
move to the dock test for Done and Apply. All 23 focused checks passed locally before commit.

Correction 2 follows independent review of e2aadb4e. At 1354×640 with 22-point UI text
the first Design fit clipped the work zero. Manual Fit restored it (48% to 44%).
Remember the size at Fit and refit only while the view has not been adjusted or restored.
The settled-frame regression and 39 related tests passed locally. PR #241 tracks final verification.

## U3c · Operations

#241 approved independently at 85017af9 after two corrections. CI passed. 2585 nextest, 2589 shared including docs, 22 skipped each. 270 matrix and 340 scenes, two shortcuts-dialog panel flags visually confirmed as occlusion. #226 and #251 checked before reserving U3c.

```text
Target:      ai/workspace-editor-tools (#241)
Base:        85017af994a7a70404c2e9acac5b3a52d686344c
Scope:       U3c Operations navigator, gallery, presets, inspector, multi-edit and ordering. Preserve split view and direct interactions. No CAM, persistence, Preview or Checks migration.
Owns:        src/commands/project.rs and src/commands/project/ (operation duplication only), gui/src/presetui.rs, gui/src/panels/project/, gui/src/panels/mod.rs, gui/src/frame.rs, gui/src/multiopui.rs, gui/src/tour.rs, gui/src/canvas/palette.rs (operation key delivery), associated GUI tests, width proof and audit, scripts/shot-sweep.py, docs/features/operations.md, docs/devlog/sprint-workspace-editor/. No shared files with #226 or #258.
Depends on:  #219, #224 merged. Merge #241 before this PR. U3a and U3b on main.
Plan:        docs/plans/workspace.md U3c and workspace-layout.md W2, W11, W12, W13
Acceptance:  Eight of ten operations visible at 1354x640 while editing. Active operation stays selected through geometry edits. Keyboard and drag reorder, shared forms, state, presets and multi-edit available.
Verify:      integration
Evidence:    Pending.
```

#252 targets #241. Refreshed main at 9219c5bf contains #251. After #226 and #258 expanded into
the GUI, isolated the overlapping local work and kept those files out of #252. The frame handles
operation shortcuts. The sweep replaces folded cards with single and multi operation scenes.
The gallery reuses panel intents and the shared forms use the existing core sections and state.
The duplicate command copies memberships and tabs as one Document step. Individual inlay halves
stay paired, with the existing Inlay creation route. Both command tests passed. See the PR for
exact candidate results, review, visual comparisons and any corrections.

Correction 1 for #252 follows the independent review of f96d339a. Reconcile palette creation
with row selection and stop manual tab editing on row changes. Exercise both transitions in
the ten-operation window. The walkthrough uses the gallery. Measure actual scroll overflow
in the negative width control and respect card vertical clipping at the pinned footer in the
border audit. The 1354 × 640 ten-operation capture showed nine full rows with Depth visible.

Correction 2 follows review of 6a6279d7. Escape cancels a pending operation drag before
inspector dismissal. A pointer regression checks order and undo count after release.
Place tabs focuses one profile and the row-switch test now starts with valid manual tabs.
The Escape fixture targets the active operation. The short-window control uses a single
advanced V-carve with the wall-stock field it checks. The four localized card audits,
gallery walkthrough and full width matrix passed in the preceding focused run.

Correction 3 follows review of 41af443a. Navigator chamfer depths use the shared tip preview
and explicitly label width when a preview is unavailable. The inspector includes layer-only
Part features. Membership controls moved into cards/membership.rs so cards/mod.rs shrinks.
CI exposed the inspector opening over Done on a narrow window. Place tabs now narrows focus
in place. See #252 for exact final checks, independent review and visual evidence.

Final bounded follow-up after the request to finish the active step, push and stop.
The single selected operation now exposes the row menu beside the Operations tab.
A focused keyboard test activates Duplicate and Delete operation with Enter and checks
that the original geometry survives. Chamfer display uses the core ChamferSide setting
predicate. All 45 focused GUI tests passed. Keep #252 draft pending full verification,
updated visual evidence and independent review of the pushed follow-up.

Navigation follow-up after the review of c1ba7c46. Rechecked open PR declarations and
paginated file lists against main 9219c5bf. Scope includes gui/src/compareui.rs and
gui/src/checkui.rs for existing operation links only. Both routes now replace operation
selection, open the target inspector and request the row in the navigator. The new
walkthrough clicks the depth change and the finding link with another operation active,
including multi-edit, and checks selection and history. All 52 focused tests passed.
See #252 for exact head verification and fresh review.
