# Session 2A · Structured diagnostics and cancellation

R4.1a and R4.1b of the [CAM plan](../../plans/cam.md#r41--structured-diagnostics-and-cancellation), from the
[R4.0 handoff](../sprint-cam-foundations/cam.md#r41-handoff), the merged Ext 6 checks registry and the R4.0 baseline.
Stacked pull requests: each branch starts from the previous one, the first from `main`. Nothing is merged by this session.

## Scope and boundaries

Owned: the core CAM diagnostic model (`src/toolpath/note.rs`, `oppath.rs` `GenError` and `Cancel`), its producers in
`src/toolpath/`, the verification adapters (`read_back`, `crosscheck`, `verify::AtcCheck` error values), cancellation through
generation, `pieces` and `split`, and this log. GUI files are touched only where a changed core type forces it (the
`GenError::Failed` payload in `gui/src/app/generate.rs`), with no behaviour or layout change.

Not touched: operation forms, workspace status, operation states, `src/opkind.rs`, `src/opsettings.rs` and other settings
files, GUI components (the parallel workspace session), `ROADMAP.md`, `AGENTS.md`, global skills, goldens, `tests/data/tx35/`,
R4.2–R4.5, new operation kinds. Open PRs at start: #201 (`pipeline.rs` initial height, `summary.rs`), #202 (`relief.rs` air
heights), #203 (workspace audit, docs only). Their hunks are left alone; a later step that edits `relief.rs` keeps clear of the
#202 lines and rebases if #202 merges first.

## Steps

| Step | Branch | Base | Content |
|---|---|---|---|
| 1 | `ai/diagnostics-model` | `main` `918d4f0` | Inventory; typed model (levels, stable codes, categories, context, remedy, serialized form); `GenError::Failed` carries the diagnostic; every pipeline stage error and note coded |
| 2 | `ai/diagnostics-strategies` | step 1 | Strategy notes and refusals typed (operation, setting, tool, shapes, values); rounding precision domain |
| 3 | `ai/diagnostics-verify` | step 2 | Read-back failures with line and event |
| 4 | `ai/diagnostics-cancel` | step 3 | Cancellation at every publication boundary: no cache entry, output, split or piece after a cancel |
| 5 | `ai/diagnostics-cancel-loops` | step 4 | Cooperative checks in planning, ordering, linking, clearing, relief, dressups, emission, rendering and verification; latency measured |
| 6 | `ai/diagnostics-docs` | step 5 | Interface page for the Checks surface and external consumers; closing tests and evidence |

## Inventory

Filled in by step 1 (sites, codes and consumers).

## Decisions and open questions

- `GenError::Failed` holds `Box<Note>` at level `Error`: one model for notes and failures, no second framework. Callers that
  want a string read `Display` or `.text`; the text is byte-for-byte what it was.
- `Diag::CutValues` covers a tool value or the operation depth; the diagnostic names the main tool. Telling the two apart needs
  a split of the variant in `src/opsettings.rs` (settings owner).
