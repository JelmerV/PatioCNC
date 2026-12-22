# Session 3A · Workspace finalization

## Work contract

- Target `main` at ff9c6c0e. Branch `ai/workspace-finalize-integration`.
- Scope U1a, U2a, U2b and U3c integration, keyboard entry, inspector targeting, density and documentation.
- Owns GUI navigation and tests, related translations, workspace plans, feature reference, roadmap and evidence.
  #226 remains separate. No core, project format, golden, U4 or U5 changes.
- Acceptance follows the [workspace package gates](../../plans/workspace.md#roadmap) and
  [U0 evidence](../sprint-workspace-audit/audit.md), with nine whole rows at 1354 × 640.
- Verification includes the integration gate, screenshots and independent review.

## Integration record

| Package | Merged ancestor of ff9c6c0e | Acceptance evidence |
|---|---|---|
| U1a | [#219](https://github.com/JelmerV/PatioCNC/pull/219) f721c6ef | Frame tests cover both inspector widths, resized docks, panel precedence, scales, narrow header and overlay dismissal. |
| U2a | [#224](https://github.com/JelmerV/PatioCNC/pull/224) 8891e061 | Design geometry, field order, Job setup, selection and Escape in the inspector. |
| U2b | [#241](https://github.com/JelmerV/PatioCNC/pull/241) c16020b8 | Context row, empty canvas, rotate, points, tabs, responsive header and overflow. |
| U3c | [#252](https://github.com/JelmerV/PatioCNC/pull/252) 57106022 | Ten-row fixture with nine whole rows while editing, row order and undo, multi-edit, membership, tool and preset paths, state and pinned result. |

[PR #265](https://github.com/JelmerV/PatioCNC/pull/265) contains the separate integration corrections. Its review and CI status
apply to that PR only. #263 added Offset options, #262 added Cut through and #264 added panel resizing before this branch.
The consolidated native-curve work in #226 was still open at the base check. No code from that branch is assumed here.

### What changed after integration

- The raw input hook used to remove Tab from an unfocused window. The walkthrough now starts there, reveals a hidden
  navigator and reaches Duplicate without injecting widget focus. Keyboard traversal skips the pointer-only drag grip.
- A native X11 run exposed a second Escape consumer. Closing the menu kept the active row but also cleared the shape
  selection. The regression checks both the operation set and the selected geometry after Escape on Duplicate.
- The Export operation link now uses the same inspector transition as Compare with saved and preset creation.
  Checks uses that transition's shared selection helper. The unreachable second list for Export is gone.
- At 680 wide with 1.5× pseudo-localized text, Arrange and Toolpaths overlapped. When space runs out,
  Guides holds Rapids and Toolpaths. The time readout keeps the duration first and its full explanation on hover.
  Keyboard shortcuts uses one column in small windows. The Checks link wraps with its neighbor and is translated.

### Workflow comparison

[U0 measurements](../../plans/workspace-flows.md#u0-audit-results) are the baseline. These are comparisons of specific
steps, without projecting their savings onto a complete timed job.

| Flow | Evidence and limits |
|---|---|
| F1, F2 | Empty Design exposes Draw, Import and a sample. Select geometry, Add operation, then Pocket creates a linked operation in one undo step. The two gallery clicks replace a direct kind button. The gallery is also available in Design, avoiding a detour to Operations to find a new kind (H2). U0 recorded 35 clicks and a drag for F2. No clean maintainer time exists. |
| F3 | Objects retains layer selection. Edit shapes → Cut whole layers includes Part features linked only by layer. Import and cleanup still have their own commands. |
| F4 | Following an existing finding or depth change replaces multi-edit without modifying history. Consolidating the findings surfaces belongs to U4a. |
| F5 | U0 showed one or two operations with a card open, eight after ten folds. Nine now fit beside Depth without folding. Selecting two rows brings shared fields directly into the inspector. Reorder remains one drag, or Alt+arrow per position. |
| F6 | Job setup opens in place from the navigator or Stock action. U0 required a stage change for each setup task. |
| F7, F8 | Offset retains its preview and Apply flow. The contextual cutter picker remains in Tool. Moving hosted tools and measuring full return paths remain later work. |

The [walkthrough](../../ux-followups.md#keyboard-and-selection-regression) records the repeatable steps.
U4a's prerequisites are present. Coordinate the shared GUI files with other sessions before starting.
U4b, U4c and the complete U5 human validation remain sequential.

## Verification and visual evidence

The initial focused runs passed 41 navigation and walkthrough tests and 14 bottom bar tests.
After the menu fix, 44 navigation, shortcut and frame tests passed. Review of 5a801cbf caught an older
test and reference still expecting Tab to do nothing. The correction tests the location and text of
the focused control on the first Tab and keeps the 120-step traversal. A separate Export regression
starts with multi-edit and a hidden inspector. The translation extractor corrected key order after the first CI run.

The native X11 walkthrough used XTest key events, with no synthetic widget focus. Starting in Operations,
Tab reached [Job setup](../../images/workspace/editor/entry.png). Enter on the second row, Shift+Tab back to
the menu, Enter and three Tabs reached [Duplicate](../../images/workspace/editor/menu.png).
[Escape](../../images/workspace/editor/escape.png) kept the Profile and the one selected shape.
The frame test also activates Duplicate and verifies geometry and memberships.

The capture run used parallel private Xvfb displays, isolated preferences, the repository sweep's states,
waits and picture checks with Pillow root captures. It covered 294 full-size sweep pictures and 216 narrow
pictures (both themes), plus 540 editor pictures. The ten-row fixture copies alternating operation parameters
from two_ops_toolchange with fresh IDs 3–10, preserving the original memberships. For each of 680×640,
960×640, 1354×640, 1354×820 and 1920×985, both themes and scales 1, 1.25 and 1.5, the settings captures
cross English, Italian and pseudo with mm, decimal inches and fractional inches. Shape, row and multi-edit
captures pair those locales and units in order. One early blank capture was repeated with additional startup
time. All 1,050 PNGs passed file and dimension checks. Review used contact sheets and selected full-size
images. The matrix covers the visual fixes in 3e08cb5c, with the popup Escape behavior verified separately
by the native walkthrough. No tracked pixel baseline existed. Representative captures are stored here.

| State at 1354 × 640 | Light | Dark |
|---|---|---|
| Shapes | [1×](../../images/workspace/editor/shape-en-14-light.png) · [1.5×](../../images/workspace/editor/shape-en-22-light.png) | [1×](../../images/workspace/editor/shape-en-14-dark.png) · [1.5×](../../images/workspace/editor/shape-en-22-dark.png) |
| Operations and Depth | [Nine rows](../../images/workspace/editor/settings-en-14-light.png) · [1.5×](../../images/workspace/editor/settings-en-22-light.png) | [Nine rows](../../images/workspace/editor/settings-en-14-dark.png) · [1.5×](../../images/workspace/editor/settings-en-22-dark.png) |
| Navigator at 1.5× | [Light](../../images/workspace/editor/rows-en-22-light.png) | [Dark](../../images/workspace/editor/rows-en-22-dark.png) |
| Italian multi-edit at 1.5× | [Light](../../images/workspace/editor/multi-it-22-light.png) | [Dark](../../images/workspace/editor/multi-it-22-dark.png) |
| Shortcuts | [Light](../../images/workspace/editor/dialog-shortcuts-light.png) | [Dark](../../images/workspace/editor/dialog-shortcuts-dark.png) |

Also see [680-wide settings](../../images/workspace/editor/settings-pseudo-22_680x640_light.png),
[680-wide shortcuts](../../images/workspace/editor/dialog-shortcuts_680x640_dark.png),
[960-wide split](../../images/workspace/editor/ops-split_960x640_light.png) and
[1920-wide multi-edit](../../images/workspace/editor/multi-it-14_1920x985_dark.png).
The definitive candidate SHA, gate outcomes and review verdict are recorded on
[PR #265](https://github.com/JelmerV/PatioCNC/pull/265) so that adding the record does not change the tested commit.

### Review corrections and closure

The dialog audit caught overlapping keycaps for alternative shortcuts. Each combination now occupies one label,
with alternatives on successive lines. The dialog audit and both shortcut tests passed after correction.
See the large-text shortcut window in [light](../../images/workspace/editor/dialog-shortcuts-large-light.png)
and [dark](../../images/workspace/editor/dialog-shortcuts-large-dark.png).

In the native F5 run, four row clicks (three with Ctrl), a Depth click and keyboard entry changed
[all four depths to 4 mm](../../images/workspace/editor/shared-depth.png) without scrolling. U0 recorded six
clicks and two scrolls for the shared-depth task. One Ctrl+Z [restored 3 mm](../../images/workspace/editor/undo-depth.png).
Escape returned to the selected shapes. Selecting Profile and choosing Add operation → Pocket
[opened the new Pocket](../../images/workspace/editor/new-pocket.png) with one linked shape.
A separate run moved Profile above Pocket with Alt+Up and restored the order with Ctrl+Z.

U1a, U2a, U2b and U3c are closed as merged packages. The integration corrections are separate, pending merge
of #265. The remaining U4 and U5 work is outside this session. No CAM, file format or golden changes.
