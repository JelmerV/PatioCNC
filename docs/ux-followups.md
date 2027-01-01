# Intuitive editing walkthrough

1. Select an outline. In **Used by**, open an operation, add another existing operation, then detach one. Check only that link changes, the drawing still has one outline, and undo restores the link. Mixed selections show `(some)` where appropriate.

2. Hover navigator rows and outline edges. Related geometry, paths and operation rows are emphasised, including every link of a shared outline. Move away and check emphasis disappears without changing selection, Solo, or the project.

3. Select an operation’s outline. Direction arrows and a labelled start point follow the actual generated cut, with its cut side and climb/conventional setting. Toggle them from View. Verify rapid/plunge moves get no arrows and repeated passes do not flood the view.

4. Drag a selected shape past the edges and centres of another. Object snapping aligns either axis; dashed guides and nearest non-overlapping gaps appear only during the move. Toggle View → Alignment guides and spacing, then undo the move.

5. Drag an operation’s type icon to another row or a list edge. Check the insertion marker, edge scrolling, resulting execution order and scroll target. Undo once restores the whole order; Escape or dropping outside cancels. Release over Job setup and below the footer. Check that the order, undo history and saved state stay the same. Repeat with Alt+Up/Down and the row menu.

6. Right-click an outline operation row → Save as preset, name it, then select geometry and apply it from Preset beside Add operation. Check links to older operations survive, cutter settings are preserved, and undo removes the added operation. Reopen the app to check presets persist; delete a preset using ×.

7. Open an existing project: the status begins Saved. Edit it: Unsaved changes. Hover to see recovery pending/writing/copy age; disable recovery and confirm the tooltip says Recovery off. Save and check Saved returns. A failed write must never claim a successful recovery copy.

8. Ctrl+K opens Command palette; type “flip”, “add pocket”, “change stock” or “zoom”. Use arrows and Enter, then undo an edit. Empty selections disable shape actions. Escape closes without changing the active drawing tool, and typing must not trigger canvas shortcuts.

9. Export a one-operation and a multi-operation job. Review stock, XY/Z zero, WCS, ordered operations, cutters, depths, estimated times and unresolved warnings before choosing a file. Review warnings opens the existing findings list. Split filenames and plug files retain their existing behavior.

10. Hover length and other numeric fields for units, accepted calculations/fractions and editing keys. Type a calculation, use Up/Down, then Escape: the exact pre-edit value returns. Enter/Tab still apply; Shift uses ten increments; wheel/drag never edits a value.

## Phase 2 walkthrough

11. Select an outline and type "Outer edge" in the Shapes inspector’s Name. In Objects (left panel) search "outer", Ctrl+click another row, hide one with the eye (gone from the canvas, still cut), lock one (cannot move). Double-click or F2 renames.
12. Move, resize and detach something, then Edit → History… (Ctrl+H). The steps read "Move Outer edge", "Detach from Pocket"; point at one: its changes are listed, the shapes emphasised and their old place dashed. Click a step: back there; the Edit menu says "Undo …"/"Redo …".
13. Ctrl+click two operation rows. The inspector shows their shared settings and a differing depth reads Mixed. Click it, type a value: both change, one undo step "Change depth of 2 operations".
14. Select a profiled outline: an S marker sits where the cut starts. Drag it along the outline; the toolpath follows, the rapid in and the first cut are emphasised. Double-click it for automatic.
15. Point at greyed-out controls (toolbar, Modify and Edit menus, operation arrows, dialog OK buttons): each says why.
16. Pan, zoom, split the view, fold a section, turn on Rapids, then reopen the project: it comes back the same.
17. Apply a preset, change the operation's depth: its inspector says "Changed from preset …: depth" with Reapply, Update and Unlink.
18. Delete a shape two operations use: the question names both and offers "Detach from this operation"; Enter deletes everywhere, Esc keeps it.
19. Change a pocket's depth on a big job: the pocket's old path turns grey with "Updating toolpath: Pocket", the others stay coloured.
20. Change things, then click "Unsaved changes" in the status bar (or File → Compare with saved…): moved shapes, depths, cutters and the new order are listed; point at a shape to see where it was.

## Validation performed

- Full workspace suite passed (12 existing ignored tests); no G-code snapshots were changed.
- Focused tests passed for membership clicks, hover expiry, generated-motion cues, alignment/gap calculations and guide rendering, reorder slots, preset cutter reuse, recovery status, command search/keyboard execution, export files/review, and numeric editing.
- The native walkthrough found an Escape/focus interaction in the real selection bar. A regression test now drives that bar together with canvas shortcuts; Escape restores geometry and preserves selection. It was retested in the rebuilt native app.
- Native checks also covered shared links, hover/cut cues, moves and drag reorder/undo, saving/applying a preset, recovery age and save feedback, command search/run/undo, and the export review. Recovery and presets use a disposable test configuration.
- CLI generation of the legacy two-operation fixture produced 482 lines, 5594.2 mm cutting, and an estimated 8.5 minutes; the output includes G54, the two expected cutters and the tool-change instructions.
- Clippy passed with warnings denied. The desktop file chooser remains outside this walkthrough because the test desktop has no file portal; existing-file save and the export review were exercised, and export writing is covered by integration tests.

## Keyboard and selection regression

1. In Operations with no focused field, press Tab. Check the focus outline on Job setup, including at 680 wide. At that width Escape must dismiss the panel first.
2. At 1354 × 640, Tab to the second row and press Enter. Shift+Tab to …, open it and press Escape. Check the same operation remains active. Open it again and choose Duplicate. Check the copy follows the original and uses the same outlines. Repeat with the navigator floating at 960 × 640. Tab must stay in the menu until dismissal.
3. Ctrl+click a second row. Apply a saved outline preset to selected geometry. Confirm only the new operation is active, prior links survive and one undo removes the addition.
4. Change depth, switch the navigator to Objects and follow the operation link in Compare with saved. Switch back to Objects and repeat from Checks on a job with a finding. Verify the requested row and inspector agree, including from multi-edit, without another undo entry.
5. In Design select an outline and open Offset. Compare Both and multiple copies with the applied result, then undo. In Operations check Cut through with an offset against the stock thickness and the depth on the row.
6. In Design select a shape, open its layer colour picker and hide the navigator. Escape must clear the selection. Tab must reveal Job setup. With the picker visible, Escape closes it first.
7. With multiple operations selected, open Guides and press Escape. Repeat with F1 over Checks. Each Escape should close just the top window or menu and keep the selection.
8. Give an operation a long name and open Preview. Check that the time remains readable beside the shortened name in the list. Choose *Edit in Operations* in the row’s right-click menu to open that operation in the inspector.
9. Also test the minimum height with a multi-operation job. At 680 × 360 with `PATIOCNC_LANG=it` and `PATIOCNC_FONT_SIZE=22`, Tab past Preset and through several rows. The compact Job setup button keeps room for the focused row. Hover over the button to see the machine, stock size and zero. Use F1 and scroll to the final shortcut, then press Escape and check that the selection survives.

## Open after the workspace sprint

- **Skip an operation**: a switch that keeps it in the project and leaves it out of the program. [Planned](plans/skip-operation.md) (SK1 to SK3).
- **Tools that keep a window** over the drawing: Array, Tile fill, Surface and Relief from shapes. They are not on the tool host; when one
  moves there it gets its place in the inspector.
- **After an import**, a short summary with the likely next steps: check the scale, clean up, place, cut whole layers.
- **A cutter added from an operation's tool list** is not chosen for that operation on the way back.
- **One English text for two things**: "Fit" (a wave that fits the path; how tight a joint is), "None" (no tool; no pattern) and "Square" (a
  wave; a tile). Italian needs two words for each, so each needs a text of its own.
- **Not checked yet**, for the maintainer to decide: an operation's second tool whose cutting length is not set (its depth is compared
  with the length only when that is set), and a part that *Stroke carving* cuts loose along lines or outlines.
