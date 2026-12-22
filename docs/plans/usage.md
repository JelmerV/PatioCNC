# Usage and performance monitoring

**Status: approved in outline (2026-12-16); built.** UM1 (the core module `src/usage/`), UM2 (the recorder and its hooks), UM3 (the journal, Help → *Usage data* and the bundle), UM4 (performance detail and the overhead budget) and UM5 (`patio-gcode usage`, the reader of received bundles) are built. The maintainer decided: recording is always on, there is no consent question, nothing is ever sent by the app, and the user hands the file over by hand. No [decision](#decisions) is open. Events not yet recorded are listed under [UM4](#um4--performance-detail).

Once people use PatioCNC for real work, the questions change from "does it work" to "where do they get stuck, what is never used, and what is slow on their hardware". This plan records what the app is asked to do and how long it takes, without slowing the window, without a call in every file, and without ever holding what the user drew.

## Scope

- A recorder in the app: actions, workflow steps, edits, background jobs, generation, frame times, messages and crashes.
- A local journal in the config folder, a window that shows exactly what is in it, and a diagnostics bundle for bug reports.
- A reader for the bundles users send in, with the standard questions answered.

## Exclusions

- No content. File names, paths, project, layer, tool and machine names, text, geometry, G-code, custom post source and clipboard data are never recorded. The event type cannot hold them ([contract](#the-event-carries-no-text)).
- No recording in `patio-gcode`, in tests, in headless and screenshot runs, or in debug builds.
- No session replay, screen capture, pointer tracks or keystroke logs. Interactions are recorded as events (a click, a drag, a scroll, by part of the window and time), never as positions or keys (maintainer request, 2026-12-18).
- No network. The app never sends the journal: no upload, no endpoint, no receiver. A user saves a bundle and sends it to the maintainer themselves.
- No consent question, no page in the setup assistant, no first-run note.
- No hardware fingerprint and no account.
- No change to the project file format, `model`, `ids`, `document`, `history`, generation or the post engine.
- No new dependency.
- The website stays without analytics ([website guide](../../website/AGENTS.md)).

## What is worth recording

Each row names the question it answers. A measurement without a question is left out.

| Area | Recorded | Question |
|---|---|---|
| Session | version, OS and architecture, GL renderer class, language, units, display scale, duration, active time | which platforms matter; is a release adopted; do sessions end early |
| Actions | `ActionId`, the surface (menu, palette, shortcut, right-click, header), whether it was refused | what is used, what is never found, which shortcuts are worth a key |
| Interactions | each click, double-click, right-click, drag (start and end), scroll and zoom, with its time and the part of the window (canvas, 3D view, left or right panel, header, toolbar, status bar, a dialog or menu); never where in that part, never a key | what someone did just before a bug; where people click without result; how much of a session is spent dragging or zooming |
| Palette | number of searches that end with no match or with Esc (never the query) | what people look for and do not find |
| Workflow | step changes (Design, Operations, Export) with the time spent in each; first export of a session | where the funnel leaks; how long a job takes from open to G-code |
| Tools | canvas tool and tool window opened, applied or cancelled | which tools are opened and abandoned |
| Edits | changed, no-op or refused (the `EditError` variant), one per gesture; undo and redo; an undo within 5 s of an action | which actions surprise people |
| Generation | duration, cancelled, operation kinds, shape and move counts in buckets, cache hit | what is slow in real projects, not in benchmarks |
| Jobs | job name, duration, `Poll::Lost` | which workers are slow or die |
| Frames | histogram of frame CPU time; each frame over 50 ms with step, view (2D or 3D) and size bucket | where the window stutters and on what |
| Messages | banner level and the action running when it appeared; check and export refusals by diagnostic code | which errors people meet most |
| Files | import and export format, size bucket, duration, success or error kind; post: built-in id or "custom" | which formats and posts carry the load |
| Onboarding | setup finished or skipped, tour step reached, tips dismissed; preferences that differ from the default | whether the first run works |
| Crashes | that a crash happened, by thread and code location; the existing `crash-*.txt` goes into the bundle | what breaks in the field |

Buckets are powers of ten (1–9, 10–99, …) so a count never identifies a project.

## How it stays out of the code

The app already has single places everything passes through. The recorder hooks those and observes state, so no window, panel or tool calls it.

| Hook | File | Catches |
|---|---|---|
| `App::run_action` | `gui/src/app/actions.rs` | every menu, palette, shortcut, right-click and header action; sets the "current action" later events are attributed to |
| `App::command`, `App::end_gesture`, `App::report_refusal` | `gui/src/app/edit.rs` | every edit: changed, no-op, refused |
| `Job::spawn`, `Job::poll` | `gui/src/jobs.rs` | all background work (about 15 call sites today) with the time until its worker finished, and lost workers |
| `Chrome::say` | `gui/src/app/chrome.rs` | every banner message, by level |
| `App::ui_frame` | `gui/src/main.rs` | frame time, the frame's clicks, drags, scrolls and zooms by part of the window, and the **state sampler** below |
| `apply_generated` | `gui/src/app/generate.rs` | generation time (already measured there) and result size |
| the panic hook | `gui/src/crash.rs` | crashes |

**State sampler.** `self.ui.step` is assigned in more than 80 places, and tools and windows open from many. Instead of a call at each, `ui_frame` copies a small `Copy` snapshot at its end (step, canvas tool, open tool window, 2D or 3D view, palette open, tour step) and compares it with the previous frame's. A difference is an event. A new step, tool or window is recorded without its author knowing the recorder exists.

Files (open, save, import, export) are the one area with several entry points in `app/files.rs`; they are covered by the job hook where they run as jobs and by at most four explicit calls where they do not.

**How UM2 built it.** The recorder is a thread-local of the UI thread, so `Chrome::say` and `Job::poll`, which have no `App`, record without one, and each GUI test thread has its own. A job's time runs from `spawn` to the end of its worker, which notes it on its own thread; the poll that sees the result records it. A check the app repeats by itself (`Job::routine`: the desktop theme, every 3 s) is recorded only when its worker is lost: a healthy one answers none of the questions above, and at 20 a minute they were over a third of a real session's events. (Until schema 2 it ran to that poll, so a 3D preview made while the view was closed counted the time until someone opened it.) An edit is what the undo history calls one: the frames of a drag, a held step arrow or a typed value join a gesture of the document, and the gesture is recorded when the document closes it (`Document::take_gestures_ended`), changed when it left an undo step and a no-op when it ended where it began or was cancelled. Recording the end, not the start, keeps *undone within 5 s* right: an action run in the middle of a drag is not blamed for the drag. Until schema 2 every frame was an edit. The surface of an action is passed by its caller (`App::run_action_from`); rows of the right-click menu learn theirs from a guard (`usage::MenuSurface`). A crash's file is cut to the part from `src/` (`Code::source_location`), so no home folder is recorded. A click is put in the part of the window the previous frame showed (`usage::set_areas`, then `usage::input` at the start of the next frame), so a menu the click itself opens does not hide where it landed. A tool's preview runs the tool on a scratch copy (`App::preview`): its edits are not recorded, so closing the window after a preview is a cancel. Setup and tip events (Onboarding) and the post of an export wait for UM3 and UM4.

**Enforced, not hoped for.** A source lint in `gui/src/lints/` allows `usage::record` only in the files of the table. A call anywhere else fails the test, with a message that points here.

## Contracts

### The event carries no text

`Event` is a `Copy` enum in core (`src/usage/`). Its fields are enums the app already has (`ActionId` as its index, `Step`, `OpKind`, `Level`), integers, bucketed counts and `&'static str` names from code (job names, `EditError` collections, diagnostic codes). It has no `String`, no path and no float taken from the project. A core test walks the type's serialized form and a lint refuses a `String` field in `src/usage/`. What cannot be stored cannot leak.

Each event has milliseconds since the session started, not a wall-clock time. The session header has the date only.

### It costs nothing the user can feel

- `record` on the UI thread pushes one `Copy` value into a preallocated ring in `App`: no lock, no allocation, no I/O, no formatting. Off, it is one branch.
- A worker writes one `Instant` when it ends, also when it panics, into a cell it shares with its `Job`; `poll` reads it and records the duration on the UI thread. The worker never touches the recorder.
- Frame time is two `Instant::now()` calls and one histogram increment per frame. Idle frames (egui does not repaint) cost nothing.
- Writing happens on a `Job` ("usage-write") every few minutes and on a clean exit: append JSON lines to `usage/` in the config folder. A failure is silent and never a banner.
- A full ring drops the oldest events and counts the drops. The journal keeps 90 days and at most 50 MB; beyond either the oldest file goes. Files are one per day, so pruning is a delete, never a rewrite.
- Budget, checked by a release-only test next to `perf.rs` (`gui/src/usage_perf.rs`): one million `record` calls in under 50 ms, and a recorded frame of the `busy_project` scene within 3 % plus 0.05 ms of an unrecorded one. The first measurement gave +0.5 % to +2.5 % ([benchmarks](../reference/benchmarks/README.md#usage-recorder-overhead)): 1 % failed on noise.

### It stays on the computer

- Recording is on in every release build from the first start. Nothing asks about it.
- The app has no code that sends the journal. The only way out is Help → *Usage data* → *Save bundle…*: a zip of the journal, the version information and the crash reports, written where the user chooses. They send that file to the maintainer by mail or any other way.
- The same window lists the journal in readable lines, so anyone can see what a bundle holds before sending it, and has *Delete*.
- Preferences has one switch, *Record usage and performance on this computer*, on by default ([D1](#decisions)).
- The bundle carries a random install id, so several bundles from one install can be joined ([D2](#decisions)). An id is unique per install: it is made at first start and kept in its own file, `usage/install-id`, beside the journal. It is never in `settings.json` or any other part of *Export app setup…* (`src/backup.rs`), so a setup restored on another computer or handed to a colleague carries no id, and that install makes its own. Restoring a setup leaves the id of the install it is restored into as it is.

### Core decides, the GUI hooks

Core (`src/usage/`, no network, no clock of its own): the event type, the ring, bucketing, the histogram, the session summary, the JSON-lines form with a schema version, the journal's rotation rule. The GUI (`gui/src/usage.rs`): the hooks, the sampler, the two jobs, the window. This keeps every rule testable without a window.

## Decisions

Settled by the maintainer on 2026-12-16:

| Decision | Outcome |
|---|---|
| Consent | None asked. Always on; no setup page, no note |
| Sharing | Never automatic. Local journal; the user saves a bundle and sends it by hand |
| Journal size | 50 MB, 90 days |
| Receiver, upload, Flatpak network permission | Not needed: nothing is sent |
| Events or summaries | The event stream: the size allows it, and order is what answers "what did they do before the undo" |

Settled the same day, after the first revision:

| | Decision | Outcome |
|---|---|---|
| D1 | A switch in Preferences | Yes: one checkbox, on by default |
| D2 | A random install id in the bundle | Yes: one per install, not derived from the machine, kept in `usage/install-id` and never part of an exported app setup; *Delete* replaces it |

## Increments

| Step | What | Depends on | Parallel with |
|---|---|---|---|
| UM1 | Core event type, ring, summary, serialization | — | anything |
| UM2 | GUI hooks, sampler, lint | UM1 | — (touches serial files) |
| UM3 | Journal, Usage data window, bundle, switch | UM2 | UM4 |
| UM4 | Performance detail and the overhead budget | UM2 | UM3 |
| UM5 | Reader for received bundles and the standard reports | UM1 (a fixture journal from UM3 for the last tests) | UM2 to UM4 |

**Serial files.** UM2 adds a few lines each to `gui/src/app/actions.rs`, `app/edit.rs`, `app/chrome.rs`, `app/generate.rs`, `jobs.rs`, `main.rs` and `crash.rs`. These are busy files: check the `Owns` line of every open PR when claiming, and keep UM2 small so it merges within a day. UM3 and UM4 own new files plus `prefs.rs` and `prefwin.rs` (UM3 only).

### UM1 — The event in core

`src/usage/`: `Event`, `Ring` (fixed capacity, drop count), `bucket`, `Histogram`, `Summary` (counts per action, time per step, percentiles), `to_lines`/`from_lines` with a schema version, and the rotation rule as a pure function of file sizes and dates.

```text
Scope:       New core module src/usage/ with the event type, ring, summary and JSON-lines form. No GUI, no I/O, no network.
Owns:        src/usage/, tests/usage.rs, the `mod` lines in src/lib.rs and tests/main.rs
Depends on:  none
Plan:        docs/plans/usage.md#um1--the-event-in-core
Acceptance:  Event is Copy and serializes with no string that is not a code literal; round trip of every variant; ring drops
             oldest and counts; buckets at the edges; summary percentiles; rotation rule. Golden drift: none.
Verify:      leaf, plus the full gate if a lint is added to gui/src/lints/
Evidence:
```

### UM2 — Hooks and the sampler

`gui/src/usage.rs` with `record`, the `Snapshot` sampler and the "current action". The hooks of [the table](#how-it-stays-out-of-the-code). Events stay in memory. Off under `cfg(test)` unless a test turns it on for its own `App`, off in headless and scene runs, off with `debug_assertions`.

```text
Scope:       The recorder in the app and its hooks at the seven choke points; nothing is written or sent.
Owns:        gui/src/usage.rs, gui/src/lints/ (one new lint); hook lines in gui/src/app/{actions,edit,chrome,generate}.rs,
             gui/src/{jobs,main,crash}.rs; the surface and name lines in gui/src/{commands,csd}.rs, canvas/{mod,palette}.rs;
             docs/architecture/modules.md (one row)
Depends on:  UM1
Plan:        docs/plans/usage.md#um2--hooks-and-the-sampler
Acceptance:  GUI tests: running an action records it with its surface; a refused edit records the variant; a job records its
             name and a duration; a lost job records Lost; a step, tool and window change are each recorded once by the
             sampler with no call at the change; nothing is recorded when off. Lint: `usage::record` outside the allow-list
             fails. Golden drift: none.
Verify:      shared contract (source lints change): full gate
Evidence:
```

### UM3 — Journal, window and bundle

The "usage-write" job, the `usage/` folder with one file per day and the 50 MB / 90 day rule, Help → *Usage data* (an entry in `ACTIONS` and in `WINDOWS`), the Preferences switch, the install id (its own file `usage/install-id`, outside the app-setup backup) and *Save bundle…* (the core already has `zip`). The window reads a large journal on a job and shows the newest lines first, so 50 MB never blocks a frame.

**How UM3 built it.** The Usage data window is opened like About (an `ACTIONS` entry and the Help menu), not through `WINDOWS`: that table is for tools that change the drawing. The run id of a session and the install id are random numbers below 2^53 from the standard library's hash seed (no new dependency). The GUI has no `zip`, so the core reads a bundle too (`usage::bundle::read`, at most 100 MB unpacked), which UM5's reader uses. Writes run on the "usage-write" job every three minutes and synchronously at a clean exit or a crash of the UI thread.

```text
Scope:       Local journal, the window that shows it, delete, the bundle, the install id and the recording switch. No network.
Owns:        gui/src/usageui.rs, journal code in gui/src/usage.rs, gui/src/prefs.rs and prefwin.rs (one setting),
             one ACTIONS and one WINDOWS entry, locales, docs/user/usage-data.md
Depends on:  UM2
Plan:        docs/plans/usage.md#um3--journal-window-and-bundle
Acceptance:  Tests with their own config folder: a session writes lines that core reads back; over 50 MB or 90 days the
             oldest day file goes; Delete empties the folder and replaces the id; an exported app setup holds no install id, and
             restoring one into another config folder leaves that folder's id unchanged (a new folder makes its own);
             switch off writes nothing; an unwritable
             folder shows no banner; the bundle unzips to the journal, version and crash reports; a 50 MB journal opens
             without a frame over the budget. A lint or test shows gui/src/usage*.rs names no `ureq`. Screenshot of the
             window in both themes.
Verify:      leaf (touches config paths: include the shared-process run)
Evidence:
```

### UM4 — Performance detail

Slow-frame events with their context, generation size and cache fields, import and export timings, and the overhead test.

**How UM4 built it.** A frame over 50 ms (`usage::SLOW_FRAME_US`) records the step, the 3D view and the shape count of the state sample taken earlier in the same frame, so the event says what was on screen without a second sample. A generation records whether a cache answered since the last recorded generation (`stats.prepare_hits + stats.plan_hits`; a superseded worker or a split export can add hits, so it leans towards yes); a failed or cancelled one records the shapes it started from and no moves. Open, save and export record the format (`patio`, `json`, `putia`, `gcode` or `other`), the size bucket, the time and, when they fail, the step (`read`, `load`, `write`, `export`), never a name. An export's time is the writing of its files; making the program is the export job's own time. The first successful export of a session adds `FirstExport`, and every export records its post as a built-in key or `custom`. `tests/data/usage/actions.txt` lists the action names the reports use for "never run", kept current by a GUI test. Not recorded yet: imports (`FileKind::Import`; `app/import.rs` was outside this step), drawing exports and the setup sheet, cancelled generations (every cancel drops the job before it is polled), refusals by diagnostic code, the onboarding events and preferences that differ from their default. Their event types exist in the core; each needs a call site that the plan did not assign to a step.

```text
Scope:       Performance events and the release-only test that bounds the recorder's cost. No behaviour change.
Owns:        gui/src/usage_perf.rs (tests), the frame and generation parts of gui/src/usage.rs, up to four calls in
             gui/src/app/files.rs, docs/reference/benchmarks/ (one section)
Depends on:  UM2
Plan:        docs/plans/usage.md#um4--performance-detail
Acceptance:  A frame held over 50 ms records one slow-frame event with step and view; the histogram matches known frame
             times; one million records under the budget; recorded frames of `busy_project` within the budget of unrecorded.
Verify:      leaf
Evidence:
```

### UM5 — Reading the bundles

A subcommand of the existing CLI, `patio-gcode usage <bundle.zip>…` (or an example binary if the CLI should stay about G-code: the implementer proposes, the reviewer decides). It reads one or many bundles through core's `from_lines`, joins them by install id (one per install, so a person with two computers counts as two) and prints the standing reports as text and CSV: actions by frequency and the actions nobody ran, palette misses, the step funnel, undo-after-action ranking, refusals and banner errors by action, generation and frame p50/p95 by version and platform, sessions by version. An unknown schema version is named and skipped, never guessed at.

**How UM5 built it.** The reader is a subcommand of `patio-gcode`: it is one more read-only use of the core, and a separate binary would duplicate argument handling and the release build. `usage::report::load` reads bundles through `bundle::read` and `wire::read`, keeps the longer copy of a day file that two bundles share (per install and day), counts a crash report sent in several bundles once, and joins a session's lines across midnight by run id. A bundle of a newer schema is skipped by name even when its manifest has a shape this build cannot read. `reports` turns that into tables that print as text or CSV (`--csv <folder>`, written through `persist`). `--actions tests/data/usage/actions.txt` adds the actions nobody ran. The fixture is four hand-written day files bundled by the test; every expected number is counted from them. How to read the output: [reading usage bundles](../engineering/usage-reports.md).

```text
Scope:       Offline reader of usage bundles and the reports that answer this plan's questions. Nothing in the app.
Owns:        src/usage/report.rs, the subcommand in src/bin/ (or examples/usage_report.rs), tests/usage_report.rs with a
             small fixture bundle in tests/data/usage/, docs/engineering/usage-reports.md
Depends on:  UM1
Plan:        docs/plans/usage.md#um5--reading-the-bundles
Acceptance:  On the fixture: each report's numbers match hand-counted values; two bundles with one id count as one install; a
             bundle of a newer schema is skipped with its name; a damaged zip is an error message, not a panic.
Verify:      leaf
Evidence:
```

## Rollback and risks

- **Trust.** Recording is on without a question. What makes that defensible is that nothing leaves the computer: say so in one plain sentence in the README and in the Usage data window, and keep the lint that the recorder has no network code.
- **Few bundles.** Data arrives only when someone sends a file, so it comes from engaged users and from people with a problem. Ask for a bundle in the bug-report template; read rankings and ratios, not totals.
- **Disk and reading cost.** 50 MB of JSON lines is fine to append to and slow to read at once. Day files, pruning by delete and reading on a job keep it off the UI thread; the bundle zips to a fraction.
- **Hook drift.** A new way to change state that bypasses `run_action` or `App::command` is invisible. The existing lints already push edits and actions through those two; the sampler catches state however it changed.
- **Schema churn.** `ActionId` indices move when actions are added. The wire form is the variant's name, not its number, and the schema version rises on a removed or renamed field or a changed meaning. The reader still reads older schemas and keeps apart what they measured differently ([older traces](../engineering/usage-reports.md#older-traces)).
- **Cost on weak machines.** The budget test runs in release on CI hardware only. The frame histogram itself will show a regression in the field.
- **Rollback.** Each step is additive. Removing the hooks of UM2 (seven places) turns everything off; the switch of UM3 does the same per user.

## Later (not scheduled)

- Sending from the app, if hand-sent bundles prove too few. It would need a consent question, a privacy page and a receiver, and is a new decision.
- Timing per operation kind inside generation, once the [staged pipeline](cam.md) exposes stage boundaries to the app.
