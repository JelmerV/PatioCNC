# Usage and performance monitoring

**Status: proposal.** Nothing is built. UM1 to UM4 record on the user's own computer only and can start once [D5 and D6](#decisions-for-the-maintainer) are approved. UM5 and UM6 send data off the computer and wait for D1 to D4.

Once people use PatioCNC for real work, the questions change from "does it work" to "where do they get stuck, what is never used, and what is slow on their hardware". This plan records what the app is asked to do and how long it takes, without slowing the window, without a call in every file, and without ever holding what the user drew.

## Scope

- A recorder in the app: actions, workflow steps, edits, background jobs, generation, frame times, messages and crashes.
- A local journal in the config folder, a window that shows exactly what is in it, and a diagnostics bundle for bug reports.
- After consent: upload of the journal, and a small receiver with the standard questions answered.

## Exclusions

- No content. File names, paths, project, layer, tool and machine names, text, geometry, G-code, custom post source and clipboard data are never recorded. The event type cannot hold them ([contract](#the-event-carries-no-text)).
- No recording in `patio-gcode`, in tests, in headless and screenshot runs, or in debug builds.
- No session replay, screen capture, pointer tracks or keystroke logs.
- No hardware fingerprint, no account, no identifier that survives "Delete my data".
- No change to the project file format, `model`, `ids`, `document`, `history`, generation or the post engine.
- No third-party SDK in the binary. The upload is one `ureq` POST, the same way `update.rs` already talks to GitHub.
- The website stays without analytics ([website guide](../../website/AGENTS.md)).

## What is worth recording

Each row names the question it answers. A measurement without a question is left out.

| Area | Recorded | Question |
|---|---|---|
| Session | version, OS and architecture, GL renderer class, language, units, display scale, duration, active time | which platforms matter; is a release adopted; do sessions end early |
| Actions | `ActionId`, the surface (menu, palette, shortcut, right-click, header), whether it was refused | what is used, what is never found, which shortcuts are worth a key |
| Palette | number of searches that end with no match or with Esc (never the query) | what people look for and do not find |
| Workflow | step changes (Design, Operations, Export) with the time spent in each; first export of a session | where the funnel leaks; how long a job takes from open to G-code |
| Tools | canvas tool and tool window opened, applied or cancelled | which tools are opened and abandoned |
| Edits | changed, no-op or refused (the `EditError` variant), undo and redo; an undo within 5 s of an action | which actions surprise people |
| Generation | duration, cancelled, operation kinds, shape and move counts in buckets, cache hit | what is slow in real projects, not in benchmarks |
| Jobs | job name, duration, `Poll::Lost` | which workers are slow or die |
| Frames | histogram of frame CPU time; each frame over 50 ms with step, view (2D or 3D) and size bucket | where the window stutters and on what |
| Messages | banner level and the action running when it appeared; check and export refusals by diagnostic code | which errors people meet most |
| Files | import and export format, size bucket, duration, success or error kind; post: built-in id or "custom" | which formats and posts carry the load |
| Onboarding | setup finished or skipped, tour step reached, tips dismissed; preferences that differ from the default | whether the first run works |
| Crashes | the existing `crash-*.txt` report, sent only by a button | what breaks in the field |

Buckets are powers of ten (1–9, 10–99, …) so a count never identifies a project.

## How it stays out of the code

The app already has single places everything passes through. The recorder hooks those and observes state, so no window, panel or tool calls it.

| Hook | File | Catches |
|---|---|---|
| `App::run_action` | `gui/src/app/actions.rs` | every menu, palette, shortcut, right-click and header action; sets the "current action" later events are attributed to |
| `App::command`, `App::report_refusal` | `gui/src/app/edit.rs` | every edit: changed, no-op, refused |
| `Job::spawn`, `Job::poll` | `gui/src/jobs.rs` | all background work (about 15 call sites today) with its duration, and lost workers |
| `Chrome::say` | `gui/src/app/chrome.rs` | every banner message, by level |
| `App::ui_frame` | `gui/src/main.rs` | frame time, and the **state sampler** below |
| `apply_generated` | `gui/src/app/generate.rs` | generation time (already measured there) and result size |
| the panic hook | `gui/src/crash.rs` | crashes |

**State sampler.** `self.ui.step` is assigned in more than 80 places, and tools and windows open from many. Instead of a call at each, `ui_frame` copies a small `Copy` snapshot at its end (step, canvas tool, open tool window, 2D or 3D view, palette open, tour step) and compares it with the previous frame's. A difference is an event. A new step, tool or window is recorded without its author knowing the recorder exists.

Files (open, save, import, export) are the one area with several entry points in `app/files.rs`; they are covered by the job hook where they run as jobs and by at most four explicit calls where they do not.

**Enforced, not hoped for.** A source lint in `gui/src/lints/` allows `usage::record` only in the files of the table. A call anywhere else fails the test, with a message that points here.

## Contracts

### The event carries no text

`Event` is a `Copy` enum in core (`src/usage/`). Its fields are enums the app already has (`ActionId` as its index, `Step`, `OpKind`, `Level`), integers, bucketed counts and `&'static str` names from code (job names, `EditError` collections, diagnostic codes). It has no `String`, no path and no float taken from the project. A core test walks the type's serialized form and a lint refuses a `String` field in `src/usage/`. What cannot be stored cannot leak.

Each event has milliseconds since the session started, not a wall-clock time. The session header has the date only.

### It costs nothing the user can feel

- `record` on the UI thread pushes one `Copy` value into a preallocated ring in `App`: no lock, no allocation, no I/O, no formatting. Off, it is one branch.
- Worker timing never crosses threads on its own: `Job::spawn` wraps the closure with one `Instant`, the duration travels in the job's existing channel message, and `poll` records it on the UI thread.
- Frame time is two `Instant::now()` calls and one histogram increment per frame. Idle frames (egui does not repaint) cost nothing.
- Writing happens on a `Job` ("usage-write") every few minutes and on a clean exit: append JSON lines to `usage/` in the config folder. Upload is another `Job` at the next start, never at exit, with a short timeout. A failure of either is silent and never a banner.
- A full ring drops the oldest events and counts the drops. The journal is capped (D6); beyond it the oldest file goes.
- Budget, checked by a release-only test next to `perf.rs`: one million `record` calls in under 50 ms, and a recorded frame of the `busy_project` scene within 1 % of an unrecorded one. Proposed numbers, to be set from the first measurement.

### The user can see and stop it

- Preferences has one switch for recording and one for sending. Both are plain sentences, not legal text.
- Help → *Usage data* lists the journal as it is, in readable lines, with *Delete* and *Save diagnostics bundle* (a zip of the journal, the version information and the crash reports, for a bug report by hand).
- Nothing leaves the computer until sending is switched on. Switching it off stops at once; *Delete my data* removes the journal, makes a new install id and (UM6) asks the receiver to drop the old one.

### Core decides, the GUI hooks

Core (`src/usage/`, no network, no clock of its own): the event type, the ring, bucketing, the histogram, the session summary, the JSON-lines form with a schema version, the journal's rotation rule. The GUI (`gui/src/usage.rs`): the hooks, the sampler, the two jobs, the window. This keeps every rule testable without a window.

## Decisions for the maintainer

| | Decision | Recommendation | Blocks |
|---|---|---|---|
| D1 | Consent for sending | **Opt-in**, asked once on the last page of the setup assistant and for existing installs by one dismissible note. The app says today that nothing is contacted unless the user asks (`update.rs`); EU users need consent for this in any case. Expect a minority to agree: the data shows trends, not totals | UM5 |
| D2 | Identity | A random install id made at consent, kept in `settings.json`, replaceable by the user. Without one there are sessions but no users, no retention and no "the same person hit this five times". The receiver stores no IP address | UM5 |
| D3 | Receiver | Own endpoint with own schema (a small serverless function writing to object storage or SQLite), URL set at build time so forks send nothing. Alternatives: a hosted product-analytics service in the EU (less work, a third party in the privacy text, their event model), or none (UM1 to UM4 only, bundles by hand) | UM6 |
| D4 | Privacy text | A page in `docs/user/` linked from the consent question, Preferences and the website, written with UM5. Who is the controller, what is kept and for how long (proposed: raw events 90 days, aggregates kept) | UM5 |
| D5 | Local recording default | **On** in release builds: it stays on the computer, feeds the Usage data window and makes bug-report bundles useful from the first day | UM2 |
| D6 | Journal size | 5 MB or 30 days, whichever comes first | UM3 |
| D7 | Flatpak | The manifest has no `--share=network`. Adding it for upload (and the update check) is a visible permission change on Flathub. Proposed: leave it out; the Flatpak records locally only | UM5 |
| D8 | Events or summaries | Send the event stream. It holds only enums and buckets, and order is what answers "what did they do before the undo". The alternative, one summary per session, is smaller and cannot answer that | UM5 |

## Increments

| Step | What | Depends on | Parallel with |
|---|---|---|---|
| UM1 | Core event type, ring, summary, serialization | D5 | anything |
| UM2 | GUI hooks, sampler, lint | UM1 | — (touches serial files) |
| UM3 | Journal, Usage data window, bundle, switch | UM2, D6 | UM4 |
| UM4 | Performance detail and the overhead budget | UM2 | UM3 |
| UM5 | Consent, upload, privacy page | UM3, D1, D2, D4, D7, D8 | UM6 receiver side |
| UM6 | Receiver and the standard reports | D3; UM5 for real data | UM5 |

**Serial files.** UM2 adds a few lines each to `gui/src/app/actions.rs`, `app/edit.rs`, `app/chrome.rs`, `app/generate.rs`, `jobs.rs`, `main.rs` and `crash.rs`. These are busy files: check the `Owns` line of every open PR when claiming, and keep UM2 small so it merges within a day. UM3 and UM4 own new files plus `prefs.rs` and `prefwin.rs` (UM3 only).

### UM1 — The event in core

`src/usage/`: `Event`, `Ring` (fixed capacity, drop count), `bucket`, `Histogram`, `Summary` (counts per action, time per step, percentiles), `to_lines`/`from_lines` with a schema version, and the rotation rule as a pure function of file sizes and dates.

```text
Scope:       New core module src/usage/ with the event type, ring, summary and JSON-lines form. No GUI, no I/O, no network.
Owns:        src/usage/, tests/usage.rs, the `mod` lines in src/lib.rs and tests/main.rs
Depends on:  D5 approved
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
             gui/src/{jobs,main,crash}.rs; docs/architecture/modules.md (one row)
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

The "usage-write" job, the `usage/` folder with rotation, Help → *Usage data* (an entry in `ACTIONS` and in `WINDOWS`), the Preferences switch, the diagnostics bundle (the core already has `zip`).

```text
Scope:       Local journal, the window that shows it, delete, the bundle and the recording switch. No network.
Owns:        gui/src/usageui.rs, journal code in gui/src/usage.rs, gui/src/prefs.rs and prefwin.rs (one setting),
             one ACTIONS and one WINDOWS entry, locales, docs/user/usage-data.md
Depends on:  UM2, D6
Plan:        docs/plans/usage.md#um3--journal-window-and-bundle
Acceptance:  Tests with their own config folder: a session writes lines that core reads back; the cap removes the oldest file;
             Delete empties the folder; switch off writes nothing; an unwritable folder shows no banner. Screenshot of the
             window in both themes.
Verify:      leaf (touches config paths: include the shared-process run)
Evidence:
```

### UM4 — Performance detail

Slow-frame events with their context, generation size and cache fields, import and export timings, and the overhead test.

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

### UM5 — Consent and upload

The question in the setup assistant and the note for existing installs, the sending switch, the install id, the "usage-send" job (POST the closed journal files, delete what was accepted, give up on a file after 30 days), the privacy page, and one honest sentence in the README and on the website.

```text
Scope:       Consent, the upload job and the privacy text. Sends only with consent and only from release builds with an
             endpoint set at build time.
Owns:        upload code in gui/src/usage.rs, gui/src/setup.rs (one page), prefs.rs and prefwin.rs (one setting),
             docs/user/privacy.md, README.md and website/ (one sentence each), .github/workflows/release.yml (the endpoint)
Depends on:  UM3; D1, D2, D4, D7, D8 approved
Plan:        docs/plans/usage.md#um5--consent-and-upload
Acceptance:  Against a local test server: nothing is sent before consent; accepted files are deleted; a refused or timed-out
             send leaves them and shows nothing; consent withdrawn sends nothing more; a build with no endpoint never opens
             a connection; the body holds only what the Usage data window shows.
Verify:      shared contract when Cargo.toml changes, else leaf; full gate before integration
Evidence:
```

### UM6 — Receiver and reports

Outside the app (a folder `tools/usage-receiver/` or its own repository, per D3): accept a batch, check the schema version, store without the IP address, honour a delete request for an install id. Then the standing reports: actions by frequency and the actions nobody ran, the step funnel, undo-after-action ranking, refusals and banner errors by action, generation and frame p50/p95 by version and platform, sessions by version.

```text
Scope:       The receiver and the queries that answer the questions of this plan. Nothing in the app.
Owns:        tools/usage-receiver/ (or its repository), docs/engineering/usage-reports.md
Depends on:  D3 approved
Plan:        docs/plans/usage.md#um6--receiver-and-reports
Acceptance:  Receiver tests: a valid batch is stored, an unknown schema or oversize body refused, a delete request removes
             an id's rows. Each report runs on a recorded fixture journal from UM3.
Verify:      docs for the report page; the receiver's own tests
Evidence:
```

## Rollback and risks

- **Trust.** A CAM tool that starts phoning home loses users faster than it gains insight. Mitigations: opt-in, the window that shows the data, the type that cannot hold content, an endpoint forks do not inherit. UM1 to UM4 are useful alone if D1 is never approved.
- **Thin data.** Opt-in on a small user base gives few sessions. Read rankings and ratios, not absolute numbers, and keep the bundle path for individual reports.
- **Hook drift.** A new way to change state that bypasses `run_action` or `App::command` is invisible. The existing lints already push edits and actions through those two; the sampler catches state however it changed.
- **Schema churn.** `ActionId` indices move when actions are added. The wire form is the variant's name, not its number, and the schema version rises on a removed or renamed field.
- **Cost on weak machines.** The budget test runs in release on CI hardware only. The frame histogram itself will show a regression in the field.
- **Rollback.** Each step is additive. Removing the hooks of UM2 (seven places) turns everything off; the switch of UM3 does the same per user.

## Later (not scheduled)

- Feature questions in the app ("was this useful?") and a feedback form.
- Opt-in automatic crash upload with symbolized backtraces.
- Timing per operation kind inside generation, once the [staged pipeline](cam.md) exposes stage boundaries to the app.
