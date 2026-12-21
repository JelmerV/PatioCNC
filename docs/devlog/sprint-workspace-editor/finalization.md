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
