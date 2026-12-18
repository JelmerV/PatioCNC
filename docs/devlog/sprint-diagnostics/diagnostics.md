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

Taken on `main` `918d4f0`. Line numbers there; the codes that replace the sites are in `src/toolpath/note.rs`.

**Producers.** About 96 note sites in `src/toolpath/`. Strategies write sentences into `Prepared.notes` and `Planned.notes`
(`Vec<String>`). `pipeline::plan_and_emit` turns them into `Note::of_op`, which finds the two codes it knows (`NoShapes`,
`DepthExceedsStock`) by rebuilding the sentence and comparing. Pipeline, post, read-back and summary notes are built in
`pipeline.rs` and `mod.rs`. Failures were `GenError::Failed(String)`. Sources: `parts::inlay_conflicts`, `linked::check_cutting`,
`sanity`, `post::inch_refused`, `post::for_machine`, `opsettings::Diag`, strategy refusals (about 40 sites, half of them
`internal:`), `toolnum::resolve`, `PostError` from rendering, and `crosscheck::Checker::finish` and `verify::AtcCheck::finish`
(`String`).

**Untranslated sentences**: `no_toolpath_reason` (`plan.rs`), `inch_refused`, post load and render errors, the V-carve depth
limit (`depth.rs`), every `internal:` message and the role word of `custom_feeds_note`. Recorded only. Translation is a
presentation change outside this session.

**Consumers.** `gui/src/app/toolpaths.rs` turns generator warnings into `checks::Finding { kind: Setting, op }`. It is the only
navigable path today, and it knows the operation only. Operation cards and the G-code panel filter by `level` and `code`.
`pieces` and `split` drop `NoShapes` by code. Several consumers parse text:
- the setup sheet keeps notes that start with `⚠`;
- `finish_program` collects `starts_with("Op ")` for its "No toolpath" sentence;
- the GUI's `widgets::localize` rewrites millimetre lengths inside error text;
- `patio-gcode` prints `note: {text}` and `error: {text}`.

None reads an operation or a setting out of a sentence. After the model change none needs to.

**Cancellation.** Checks exist between stages and operations, in V-carve, relief, photo and pocket preparation, and in ring
generation. None exists in:
- the `plan` of profile, pocket, drill, draw, inlay, photo, relief and flute;
- the `prepare` of drill and bore;
- `plan.rs` ordering, jobs, starts and cuts (`mk_jobs` runs with `Cancel::never()`);
- dressups, emission and `finish_program`;
- the post render (arc fitting and the V-carve arc guard);
- `verify::read`, `crosscheck`, `AtcCheck` and `motion::retime`.

A cancellation during verification or retiming still returns `Ok`. The GUI is protected only because it drops the replaced job.
`verify` and `crosscheck` may not import `toolpath`, so they cannot take `toolpath::Cancel`. The following run to completion once
called and cannot be interrupted: `i_overlay` offsets and booleans (`clip.rs`), `boostvoronoi` `Builder::build`,
`rest::cleanup_region`, `flute::sample` and `shapes::fit_circle`.

## Decisions and open questions

- `GenError::Failed` holds `Box<Note>` at level `Error`: one model for notes and failures, no second framework. Callers that
  want a string read `Display` or `.text`; the text is byte-for-byte what it was.
- `Diag::CutValues` covers a tool value or the operation depth; the diagnostic names the main tool. Telling the two apart needs
  a split of the variant in `src/opsettings.rs` (settings owner).
