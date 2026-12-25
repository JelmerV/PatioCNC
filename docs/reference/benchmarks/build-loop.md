# Build and test loop

Where the time of building and testing PatioCNC goes, what was changed for it and what was tried and left out. Measured on
2026-12-23 for [structure plan S4](../../plans/structure.md#s4--crates-for-build-speed-l-evidence-first), step 1. The
commands and the times an agent should expect are in [the agent loop](../../engineering/development.md#the-agent-loop); the
CI jobs are explained in [`.github/ci/README.md`](../../../.github/ci/README.md).

**Host.** One cloud container: 4 cores of an Intel Xeon at 2.1 GHz, 15 GB, Linux, rustc and Cargo 1.97.0 (rust-lld is the
default linker there), nothing else running. Base `6cac614` (`main`). GitHub's numbers are from its `ubuntu-24.04` and
`windows-latest` runners. "Before" is that base; "after" is the branch of this change.

**Repeat it** with [`scripts/measure-build.py`](../../../scripts/measure-build.py), on an idle machine:

```bash
python3 scripts/measure-build.py --phases cold,warm --yes-delete-target   # deletes target/
python3 scripts/measure-build.py --phases edits,shift --repeat 2          # edits source files, restores them
python3 scripts/measure-build.py --phases tests
```

It prints the median wall time and the processor time of every command, and `--json` keeps each run. `edits` adds a function
below the last item of a file that is not a test, so no line of the code under test moves (the file's test module does,
when it has one); `shift` adds one above the first item, so every line below it moves, as in most real edits. After each edit it runs `cargo check`, one unit test (`cargo test --lib sha256::`), one
integration test file (`cargo test --test integration cli::`), one GUI test module (`cargo test -p patiocnc-gui units::`)
and Clippy; the three test filters select tests that take under a second, so the time is the build.

To compare a profile setting, change `Cargo.toml` or set `CARGO_PROFILE_DEV_<SETTING>` in the environment, and give each
setting its own `CARGO_TARGET_DIR`. Cargo's `--config` does not reach the `cargo build` that the GUI's walkthrough test
starts for the CLI: under it that test rebuilt the CLI with the other setting and took 68 s instead of 0.4 s.

## Where the time goes

**Compiling, and then a few tests.** Linking is not it: each test binary links in 0.4 to 0.6 s with rust-lld
(`-Z time-passes`), and mold measured the same.

| Step (before) | Wall | Processor |
|---|---:|---:|
| Cold: build every test target (`cargo test --workspace --no-run`), two runs | 489 s, 412 s | 1,883 s |
| then the first `cargo check --workspace` | 62 s | 180 s |
| then the first Clippy | 42 s | 99 s |
| The same three with nothing changed | 0.3 to 0.5 s each | |
| `cargo nextest run --workspace` (3,078 tests) | 277 s | 1,070 s |
| `cargo test --workspace` (shared process) | 327 s | 1,179 s |
| Doc tests | 2.5 s | |

- **The core is compiled twice in every test build**: once as the library the integration tests and the app link, once as
  its own unit-test binary. Built as CI builds them (no incremental data, dependencies cached), the library takes 74 s alone
  (23 s parsing and type checking, the rest code generation) and the unit-test build 170 s when both run side by side.
- **A check and a test build share nothing**, so the first `cargo check` and the first Clippy after a cold build compile the
  workspace again (62 s and 42 s). `scripts/agent-setup.sh` builds all three ahead.
- **An edit that moves lines rebuilt half the crate.** Every panic message and line table below the edit changes. Rust's
  default for a debug build (`lto = false`) still runs "thin local" link-time optimisation between the code generation
  units of one crate, so each unit that inlines anything from the edited file was optimised again: 35 to 93 s for one test
  after one inserted line (table below), against 7 to 10 s when no line moves.
- **28 of the 3,078 tests are 75 % of the test time** (823 of 1,101 s summed over the tests): the two golden matrix tests
  (105 s each), the cache property test (74 s), the four operation-card audits of the GUI (41 s each),
  `curve_vcarve::inlay_pockets_of_the_leaf_and_the_ring` (40 s). The first 100 are 91 %.
- **Those tests spend their time in polygon clipping.** `perf` puts 64 % of the cache test, 30 % of `golden_examples` and
  69 % of a card audit in the `i_overlay` split solver. It is generic code, compiled into the core at the core's
  optimisation level, so optimising the dependencies harder does not reach it. The card audit generates the toolpaths of
  every card to check a layout (since then [once instead of twice](#the-card-audit-works-each-toolpath-out-once)).
- **On GitHub, two jobs held the run**: Linux core (median 390 s: build 158 s, tests 200 s) and Linux gui (255 s: build
  120 s, tests 94 s), over the 16 green runs that came before this change, pushes to `main` and pull requests together
  (run median 408 s, range 347 to 628 s). The GUI job waited
  for the system libraries (5 s to 314 s when the package mirror was slow) before it compiled the core, which needs none of
  them. Clippy took 70 s, Windows 208 s, the other jobs under 20 s.

## What was kept

### `lto = "off"` in `[profile.dev]`

No link-time optimisation between the units of a crate. Wall seconds, median of two runs each, incremental builds as agents
run them. Before → after:

| One line inserted near the top of | `cargo check` | one unit test | one integration test | one GUI test | Clippy |
|---|---:|---:|---:|---:|---:|
| `src/model.rs` | 7.6 → 7.9 | 83.8 → 37.0 | 79.1 → 34.8 | 92.9 → 38.5 | 20.8 → 18.3 |
| `src/clip.rs` | 5.3 → 4.8 | 76.3 → 26.0 | 58.4 → 22.3 | 57.0 → 24.3 | 14.2 → 15.0 |
| `src/toolpath/strategy/pocket.rs` | 4.4 → 5.0 | 51.0 → 17.4 | 35.1 → 14.6 | 38.1 → 17.3 | 14.3 → 14.6 |
| `gui/src/widgets.rs` | 1.6 → 1.8 | | | 32.2 → 17.2 | 6.9 → 7.5 |

| A function added below everything else in | `cargo check` | one unit test | one integration test | one GUI test | Clippy |
|---|---:|---:|---:|---:|---:|
| `crates/patio-verify/src/lib.rs` | 4.4 → 4.9 | 7.5 → 7.7 | 7.6 → 8.0 | 9.2 → 9.7 | 13.8 → 15.2 |
| `src/model.rs` | 4.5 → 5.0 | 7.5 → 8.6 | 7.9 → 8.7 | 9.9 → 10.6 | 16.1 → 16.4 |
| `src/toolpath/strategy/pocket.rs` | 4.7 → 4.9 | 7.4 → 8.1 | 7.7 → 8.6 | 9.7 → 9.6 | 14.0 → 15.5 |
| `gui/src/view3d.rs` | 1.6 → 1.5 | | | 5.1 → 4.4 | 7.1 → 6.4 |
| `tests/cli.rs` | | | 2.7 → 2.7 | | |

`src/clip.rs` and `src/post/engine.rs` were measured this way before the change only, and cost the same as `src/model.rs` to
within 1.5 s.

| Whole builds and runs | Before | After |
|---|---:|---:|
| Cold: build every test target, two runs each | 489 s, 412 s | 278 s, 288 s |
| then the first `cargo check`, the first Clippy | 62 s, 42 s | 45 to 50 s, 35 s |
| `cargo nextest run --workspace`, incremental build | 277 s | 307 s |
| `cargo test --workspace` (shared process) | 327 s | 324 s |
| As CI builds (no incremental data, dependencies built): the workspace's crates, two runs each | 213 s, 222 s | 154 s, 164 s |
| then `cargo nextest run --workspace` on that build | 299 s, 311 s | 279 s, 277 s, 322 s |

The price is slower code where a hot loop crosses unit boundaries: alone on the machine, on an incremental build,
`golden_examples` takes 88 s instead of 74 s and a card audit 42 s instead of 37 s; the cache test is unchanged (60 s). A
full local test run on an incremental build pays about 30 s for it once per candidate, an edit that moves lines saves 15 to
55 s every time and a cold build 2 to 3.5 minutes. Built as CI builds, the full test run does not differ beyond its own
spread (the last two rows), and the workspace's crates build a quarter faster. The golden files and snapshots are
byte-identical under both settings (the same tests pass).

**On GitHub the setting by itself is not measured; the whole change is.** After the merge (`6ed550b`, 2026-12-23) the first
run on `main` built every cache again (467 s), the next two took 265 and 271 s, and the 23 green pull-request runs against
`main` in the ten hours after it took 317 s at the median (259 to 464 s), against 408 s (347 to 628 s) before: the job
split and the profile together. Over those 23 runs the largest jobs were core-rest (median 274 s, 187 to 345 s; the slowest
job in 12 runs), gui-rest (247 s, 190 to 304 s; in 5) and core-heavy (243 s, 172 to 308 s; in 6). No job leads every time;
if the split is balanced again, core-rest is the one to lighten, for about half a minute at most.

The setting's own share stays unknown. It changes the flags of every crate, so the runs of the branch that had it built
their dependencies again (380 and 481 s for the whole run), and their test steps do not settle it either. With the same
split, before and then in three runs after: core-heavy 104 s, then 139, 130 and 179 s; core-rest 121 s, then 84, 90 and
84 s; gui-heavy 83 s, then 70, 69 and 60 s. One test (`vcarve_optimization::phase6_trajectory…`) took 29 s before and 19,
21 and 29 s after. The runners differ by more than the setting can. `CARGO_PROFILE_DEV_LTO: "false"` in the workflow's
`env` would give CI alone the old setting.

### Five Linux test jobs instead of two

The tests are bound by processor time and each job has 4 cores, so the run is as long as its slowest job. The core's unit
tests got a job of their own (the only one that compiles the core as a test), and the integration tests and the GUI's tests
are each split over two jobs by one [nextest filterset](https://nexte.st/docs/filtersets/) and its negation. The GUI's jobs
compile the core while the system libraries install. For one commit of `main` (`7de1e0f`), the push run on `main` against
this branch's pull-request run on the merge with the same commit:

| Job | Before | After |
|---|---:|---:|
| Linux core | 436 s (build 163, tests 259) | core-unit 157 s (104, 17), core-heavy 214 s (92, 104), core-rest 232 s (94, 121) |
| Linux gui | 385 s (build 144, tests 210) | gui-heavy 251 s (146, 83), gui-rest 261 s (128, 111) |
| Linux clippy | 61 s | 71 s |
| Windows build and smoke | 184 s | 181 s |
| **Whole run** | **471 s** | **285 s** |
| Runner time, all jobs | 18.8 min | 23.9 min |

Both runs ran the same 3,207 tests and 4 doc tests, by name, none twice (compared from the job logs; the `test` job now
writes one summary over all five jobs, and fails when a test is listed by two). The three runs of this branch with the
split and the old profile took 324, 300 and 285 s as the split was balanced; `main`'s median before was 408 s with fewer
and faster tests than `7de1e0f` has. A run starts ten jobs at once instead of seven, so several sessions pushing at the
same time reach the account's limit on concurrent jobs sooner; these runs were measured without waiting.
The split costs about five more runner minutes a run, because five jobs compile the core instead of two.

### A prebuilt `cargo-nextest` in the setup script

`scripts/agent-setup.sh` downloads the release binary (2 s) instead of compiling it (221 s on this host), and
still compiles it where no binary exists for the platform.

### The card audit works each toolpath out once

Done after the changes above, on the same host. `cargo test -p patiocnc-gui audit::operation_cards -- --test-threads=1`
with nothing else running, two runs each:

| The card audits | Wall | Processor |
|---|---:|---:|
| Before: four tests, a toolpath for every case | 153 s, 138 s | 162 s, 146 s |
| One toolpath cache in each process, four tests | 77 s, 81 s | 85 s, 89 s |
| One test for each language instead of one for each language and unit | 41 s, 43 s | 51 s, 53 s |

The first two rows are from `6ed550b` (`main` with the changes above), the last from `98f874f`, where the four tests took
73 and 86 s. At `6c8760d`, before the profile change, the first two were 138, 147, 167 and 161 s and 87, 91, 87 and 86 s.

- **Where a card audit's 35 s went.** A test drew 31 card projects (every kind of operation plain and with every option
  on, one more V-carve card and two more plug cards) at two window sizes, each of the 62 cases in an app of its own: 32 s
  for four toolpaths, 0.8 s for the other 58, 1.5 s for the 496 frames, 0.3 s for the apps. The four are the two V-carve
  cards whose V-bit clears the flat floor itself (the plain card, and the one with a flat depth and no end mill), 8 s
  each, worked out for each window size. That time is in `ring_generations`
  (`src/toolpath/strategy/vcarve/floor.rs`): an inward offset for every clearing ring and, for the first 300 rings of a
  region with a hole, a second offset and a difference that find pinched-off arms.
- **The layout needs the toolpath.** A card's status line shows the machining time ("Up to date · 17 min 24 s"), so the
  cards cannot be laid out without generating.
- **What changed.** The apps of one test process share one toolpath cache (`audit::cards_in_one_language`), so a project
  drawn again is a cache hit. And one process draws both units of a language: the four tests were four processes (always
  under nextest), which cannot share a toolpath, so `operation_cards_do_not_run_out_of_the_panel_en` and `_it` took the
  place of `_en_mm`, `_en_in`, `_it_mm` and `_it_in`. A process works the two slow toolpaths out once for its 124 cases.
- **The same cases.** 124 cases and 5,550 examined texts in English, before in two tests of 62 cases each and now in one.
  With the toolpath's checks awaited, the texts, their rectangles, their clips and their cards are the same byte for byte
  after either step. The test now also fails when its process did not draw all 124 cases.
- **Found on the way.** Both Italian tests drew the English cards: `App::new` sets the language from the preferences, after
  the test had set it. The Italian test draws Italian now (5,233 examined texts: the cards are taller, so fewer rows are
  inside the window) and fails when the frames are in another language than the one asked for. And a toolpath's checks run
  beside the eight frames of a case, so in a few cases, other ones in every run, the card says "Updating…" instead of
  "Up to date · 44 s". That is put right [below](#the-card-audit-draws-a-card-while-its-checks-run-and-after).
- **The two other slow GUI tests are another case.** `number_fields_show_their_value_whole` starts a process for each
  language; one takes 17 s here, 2.3 s of it for its 546 toolpaths: its time is drawing.
  `the_operation_card_fits_the_inspector` starts three; one takes 8.4 s, 6.2 s of it for 24 toolpaths that all differ (the
  depth follows the unit), so nothing repeats inside a process. The three work out the same 24, before the language is set:
  one process for the three languages would save about 12 processor seconds here. Not done.

### The card audit draws a card while its checks run and after

Done on the change above, on 2026-12-24, on a slower host of the same kind.

- **What was wrong.** A case waited for its toolpath, not for the toolpath's checks: the eight frames drew "Updating…" or
  "Up to date · 44 s" with its badges, whichever the check worker's speed gave. With both audits and six busy loops on the
  4 cores, each test examined other drawings than when run alone (52 instead of 56 cards with their checks in), so a fault
  in one of the two layouts failed a test only now and then.
- **What changed.** A card with a toolpath is drawn twice, each time in a window of its own: with its checks held back (a
  job that never answers stands in for the worker) and with their result in. A card whose toolpath cannot be made (14 of
  the 31 here) says "Error", has no checks and is drawn once. The test fails when a drawing met its checks in another state
  than the one meant. No production code changed.
- **The same drawings and more.** 192 drawings and 8,666 examined texts in English (124 and 5,550 before), 8,144 in
  Italian (5,233). Two runs of each test, and a run under the load above, examine the same texts, rectangles and clips byte
  for byte, and every drawing the audit made before, alone or under load, is among them.
- **A frame can change the project.** The Flute card writes the settings its operation lacks into the project when it is
  first drawn, and the toolpath is made again. The audit waits for that before every frame; before, which frame showed
  the new toolpath was luck as well.
- **What it costs.** Nothing that shows beyond the spread: the two audits with `--test-threads=1` took 58 and 56 s before
  and 59, 55 and 57 s after on this host (processor 66 and 64 s, then 67, 62 and 64 s), for 544 more frames and the wait
  for the checks.

## Tried and not kept

Screened as CI builds (no incremental data), alone on the 4 cores; build of the core library, build of the `integration`
binary, then two heavy tests on their own:

| Setting | Core library | `integration` | Cache test | `golden_examples` | Verdict |
|---|---:|---:|---:|---:|---|
| Today's profile (opt-level 1) | 73.7 s | 29.7 s | 55.8 s | 69.7 s | |
| `opt-level = 2` | 90.0 s | 43.3 s | 49.2 s | 57.9 s | 30 s more build in every job for 18 s of tests |
| `opt-level = 3` | 88.4 s | 45.5 s | 49.1 s | 63.0 s | no better than 2 |
| No debug info for the workspace | 61.9 s | 26.7 s | 57.0 s | 67.3 s | 15 % less build, but backtraces lose their lines |
| `codegen-units = 256` | 76.8 s | 34.2 s | 53.8 s | 64.8 s | within noise |
| `lto = "off"` | 63.8 s | 26.2 s | 58.3 s | 81.5 s | kept, for the edit loop above |

- **A faster linker**: nothing to gain at half a second a binary. Windows was measured earlier with the same result
  ([history](../../README.md#history), build-speed).
- **Optimising the dependencies harder**: the hot code is instantiated in the core, not in the dependency.
- **Speeding up the two golden matrix tests** was left for later: an open pull request owned `tests/golden.rs`, and no
  case may be dropped. They are one loop each over many projects, so they cannot use more than one core for most of their
  time. (The card audit, the other slow test found here, is [done](#the-card-audit-works-each-toolpath-out-once).)
- **A shorter shared-process run**: `cargo test --workspace` runs the same tests on the same cores (1,179 processor seconds
  against nextest's 1,070) and is bound by the same few tests. No setting shortens it; only faster tests would.
- **More CI caching**: the dependencies are cached already and restore in 3 to 8 s. The workspace's own crates change in
  every pull request, so a cache of them would mostly miss; CI builds them without incremental data (`CARGO_INCREMENTAL=0`).
  Not tried.

## Crates (S4): measured, not proposed for now

The plan adopts a crate only when it shortens the measured loop by at least 25 % for the edits it covers. The numbers do
not support one today:

- An edit that moves no line already costs 7 to 10 s for a test and 4 to 5 s for a check, wherever it is in the core. A
  crate boundary cannot go below the dependents' own re-check, and an edit in a lower crate still rebuilds every crate
  above it.
- An edit that moves lines cost 35 to 93 s because of link-time optimisation inside the crate, not because the crate is
  large; `lto = "off"` took 50 to 65 % off without moving a file. What remains (17 to 37 s) is the code generation units the
  edit really touches. `model.rs` is the worst case and would stay it: everything depends on the model.
- Linking, which smaller crates would not change, is half a second.
- In CI nothing of the workspace is cached, so every job compiles every crate whatever the split.

The one candidate with some evidence is the clipping module: `src/clip.rs` uses nothing of the crate (`use crate::` does
not occur in it) and is the only user of `i_overlay`, whose code is about 15 s of the core's 74 s build and most of the
heavy tests' time. A `patio-clip` crate could be optimised harder than the core (the tests above suggest 12 to 17 % off the
heavy tests at opt-level 2 or 3) and would not be recompiled, twice, with every edit to the core. Expected gain: under
the 25 % bar for edits, perhaps 10 to 15 % on a cold build and on the heavy tests. It should be measured again on a
prototype before anyone adopts it, together with [editing phase 9](../../plans/editing.md#phase-9--compile-time-dependency-boundaries-l).

## Several branches side by side

For a reviewer who builds several pull requests on one machine: four ways to have a second, third and fourth branch built,
measured on the same host on 2026-12-23 and 24 with nothing else running, one sample each. The prepared checkout is `main`
at `6c8760d`; the branches are the heads of three open pull requests as they stood: #310 (`1c2b19a`, 9 Rust files in the
core, the GUI and the tests), #313 (`68395e8`, new integration tests only) and the sprint branch of #277 (`ba9b174`, 135
Rust files away from `main` and 141 from #310). `lto = "off"` was set through `CARGO_PROFILE_DEV_LTO=off`, as these commits
predate it. Each row is the checkout, then one focused test
(`cargo test --lib sha256::`), then every test target (`cargo test --workspace --no-run`); a further build had nothing
left to do every time.

| Way | Focused test | Everything, from the checkout | `target/` |
|---|---|---|---|
| (a) A new worktree, cold: `main`, #310 | 158, 175 s | 418, 447 s | 5.0 GiB each |
| (b) A new worktree with `cp -a` of the prepared `target/` (the copy: 3-5 s): #310, #313, #277 | 122, 114, 111 s | 290, 270, 268 s | 6.7-6.9 GiB each |
| (c) A fixed worktree switched from `main` to #313 | 0.4 s | 25 s | 6.4-6.8 GiB per worktree |
| (c) Switched to #310 from `main` and from #313, and from #310 back to `main` (twice) | 35-40 s | 99, 95, 95, 89 s | |
| (c) Switched between #310 and #277, both directions | 90, 100 s | 221, 234 s | |
| (d) A new worktree with sccache, incremental builds off: #310, #277 (330 of 331 cacheable compiles from the cache) | 118, 131 s | 276, 304 s | 3.2-3.4 GiB each, cache 0.4 GiB |
| (d) sccache, incremental off: the commit that filled the cache, in another worktree (331 of 331) | 103 s | 193 s | 3.2 GiB |
| (d) sccache, incremental builds on: #310, #277 (329 of 329; the workspace's crates are not cacheable then) | 109, 108 s | 256, 259 s | 5.0-5.2 GiB each, cache 0.3 GiB more |
| (d) sccache, incremental on: the commit that filled the cache, in another worktree | 102 s | 264 s | 5.0 GiB |

**The fixed worktrees win.** A switch keeps the incremental build of the worktree, so the cost follows what differs between
the two commits: tests only, 25 s; a change in the core, which the GUI and every test binary are built on, 89-99 s; a
sprint branch, almost a full rebuild of the workspace (221-234 s), still below every other way. Two worktrees switched at the
same time (to #313 and to #277) took 193 s, one after the other 202 s: four cores are busy either way, so there is hardly a
gain in building both at once. The recipe is in [development](../../engineering/development.md#several-agents-several-worktrees).

**A copied `target/`** saves the dependencies and nothing else. At a new path Cargo compiles the three workspace crates and
their test binaries again and no dependency (checked: the same commit in a new worktree took 226 s), and it starts them
without the incremental build of the folder the copy came from. It is the way to set up a fixed worktree, not to switch.

**sccache** (0.22.0, one local cache for all worktrees) is not added: it does not beat the fixed worktrees in any measured
case. It serves every library from its cache, and that is not where the time is: the unit-test binary of the core, the
integration-test binary and the GUI are executables, which sccache never caches (with the build scripts and the procedural
macros, 123 to 125 calls), so a worktree of a commit that is in the cache entirely still takes 193 s and a pull request's
head 256 to 304 s. That is level with a copied `target/` (268 to 290 s), which shares the dependencies as well and needs
no tool.

`SCCACHE_BASEDIRS_GIT_ROOT=true` did not share anything between worktrees with this version. The rows above set
`SCCACHE_BASEDIRS` to the worktree of each build instead, which does. Under the first setting 275 of 331 cacheable compiles
of another worktree hit and 56 missed (both workspace libraries and 54 compiles of dependencies such as serde, egui and
winit), also for the very commit that filled the cache, and a new worktree took 303 to 333 s; in the worktree that filled
the cache, after deleting `target/`, all 331 hit (238 s, with sccache's debug log on). The independent review reproduced the difference between the
two settings on a workspace of two small crates. Why the first has no effect was not pursued.

**No stale build was used** in any of these ways. The check: two commits on top of `main` that differ in one constant of the
core, and a unit test, an integration test and a GUI test that compare the compiled constant with a file read at run time,
so a build that reuses the other commit's code fails. Three checks could have caught one, and all tests passed in each:
a fixed worktree switched forward, back and forward again; a `target/` built for the other commit put back at the same
path after the checkout, with the old file times (`cp -a`) and with new ones (`cp -r`, which Cargo's comparison of times is
not made for, so that pass may be luck: copy with `cp -a`); and sccache with incremental builds off for the commits in the
order first, second, first, each in a new worktree, where the third got the first commit's core from the cache (331 of 331).
A `target/` copied into a new worktree passed too, which proves little: Cargo compiles the workspace again there anyway.
What stays true of a switched worktree: the binaries in its `target/` are the previous head's until Cargo has built again.

**Repeat it** with [`scripts/measure-switch.py`](../../../scripts/measure-switch.py), which makes its worktrees under a folder
of its own and deletes nothing. Every stage in one go needs about 80 GiB; these numbers came from a stage or two per call,
with the finished worktrees removed in between (`git worktree remove --force`; `base` stays, `slot2` until `pair` has run),
which needs about 30 GiB:

```bash
M="python3 scripts/measure-switch.py --root /tmp/switch --base origin/main --prs a=<sha>,b=<sha>,c=<sha>"
$M --stages base,cold                # then remove cold-a
$M --stages copy                     # then remove copy-*
$M --stages slots,pair               # then remove slot2
$M --stages canary                   # then remove canary-*
$M --stages canary-restore           # then remove canary-* and the two canary-restore-target folders
$M --sccache <binary> --stages sccache --incremental off    # then remove sc-ni-*; likewise --incremental on
$M --sccache <binary> --stages canary-sccache
```

## What a session saves

| | Before | After |
|---|---:|---:|
| Setup of a fresh environment: nextest, then the three cold builds (the system libraries come on top, unchanged) | 12 to 13.5 min | about 6 min |
| One test after an edit that moves lines in the core | 51 to 84 s | 17 to 37 s |
| One GUI test after such an edit in the core | 38 to 93 s | 17 to 39 s |
| The full local gate (Clippy, nextest, shared-process run) | about 10.5 min | about 11 min |
| Waiting for GitHub after a push | 408 s median, 471 s on that day's `main` | 317 s median over the 23 pull-request runs after the merge; 265 and 271 s on `main` |

A session that sets up once, makes ten edits that move lines in the core with a test after each, runs the gate once and
pushes three times saves 16 to 20 minutes: 6.5 to 7.5 at the start, 5.5 to 8 in the edit loop (34 to 50 s an edit) and 4.5
waiting for GitHub (1.5 minutes a push at the median), less half a minute in the gate. Where the environment runs the setup script
before the session starts, the first part is saved there instead of in the session.
