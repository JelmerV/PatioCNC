# Running and inspecting CI

## Pull request checks

Every pull request (targeting `main`, `sprint/**` or any other branch) and every push to `main` or `sprint/**` runs **Tests**. GitHub cancels earlier
runs for the same PR or branch when a new one starts.

- The required `test` check includes **Rust formatting**, which runs
  `cargo fmt --all -- --check`, and the six Linux jobs, which run side by
  side: five test jobs and **Linux clippy** (warnings-as-errors Clippy). Each
  test job builds its targets once and runs them with
  [cargo-nextest](https://nexte.st); all select `--workspace` and filter the
  targets, so the dependencies have the features they have in the app.
  - **Linux core-unit** runs the unit tests of the libraries (`--lib`). It is
    the one job that compiles the core as a test.
  - **Linux core-heavy** and **Linux core-rest** both build the core's
    binaries and the `integration` and `i18n` test binaries and split their
    tests; core-rest also runs the doc tests with `cargo test --doc` (nextest
    does not run them). None of the three core jobs needs system libraries.
  - **Linux gui-heavy** and **Linux gui-rest** do the same for the GUI's
    binary.

  The tests are bound by processor time, and every test job first compiles
  the core (about 100 s), so two jobs that each run half of a crate's tests
  finish sooner than one. A split is one
  [nextest filterset](https://nexte.st/docs/filtersets/) per crate, in `env`
  at the top of [`ci.yml`](../workflows/ci.yml) (`CORE_HEAVY_TESTS`,
  `GUI_HEAVY_TESTS`): the `heavy` job runs the tests it selects, the `rest`
  job runs `not (...)` of the same expression, so the two run every test
  exactly once whatever the expression says. To rebalance (each job's
  summary gives its test time; the `test` job's lists the slowest tests of
  all jobs), edit that expression only. A new test binary needs a job that names it:
  `test_ci_scripts.py` fails when a `[[bin]]` or `[[test]]` of the manifests
  is in no job's targets, when a split's two jobs differ in their targets, or
  when the step that runs them stops applying the filter.

  nextest's profile `ci` ([`.config/nextest.toml`](../../.config/nextest.toml))
  runs every test in its own process, all binaries at once, stops a test
  still running after five minutes, and does not stop at the first failure.
  Each test job's summary lists the counts per crate, the failed tests and
  its 15 slowest tests, from nextest's JUnit file, and the `test` job adds
  the same summary over all five jobs (**All test jobs**): compare its totals
  with `main`'s when the jobs or a split change. (The jobs' logs are kept one
  day; a `test` job run again later adds up what is still there and warns.) The summary step
  ([`summarize-tests.py`](summarize-tests.py)) also fails the job when the
  JUnit file or the doc-test log is missing, unreadable or empty, or when
  two jobs list the same test, so a run whose results went missing cannot
  look green; nextest runs with `--no-tests=fail`, so a filter that selects
  nothing fails too. Use the job logs or the **workspace-diagnostics**
  artifact (`build-*.log`, `tests-*.log`, `junit-*.xml`, `doc-tests.log`,
  `clippy.log`, `apt-*.log`) for compiler errors, test failures and Clippy
  output.
- The GUI and Clippy jobs install the window libraries in the background
  ([`linux-deps-background.sh`](linux-deps-background.sh)) while the
  toolchain and cache are restored and, in the GUI's test jobs, while the
  core is built (it needs none of them); the wait fails on an installer error
  (with the end of its log) or after ten minutes, never hangs.
- The `test` job also runs the tests of these scripts
  ([`test_ci_scripts.py`](test_ci_scripts.py), [`test_sprint.py`](test_sprint.py), [`test_modgraph.py`](test_modgraph.py), [`test_check_docs.py`](test_check_docs.py)):
  `python3 -m unittest discover -s .github/ci -p 'test_*.py'`.
- **Docs and file sizes** runs [`check-sizes.py`](check-sizes.py) (no new `.rs`/`.md`/`.py` file over 40 KB; the files
  in [`large-files.txt`](large-files.txt) may not grow more than 10 %) and [`check-docs.py`](check-docs.py) without building Rust: relative links, heading
  anchors, agent skill metadata and the entry points (`AGENTS.md` links every skill and folder guide, each guide has a
  `CLAUDE.md` importing it). Run it locally with `python3 .github/ci/check-docs.py`. The [sprint adapter](sprint-github.py) checks the current PR contract and ownership when claiming or integrating work. The Rust `docs_links::` test still
  checks relative links in Linux core-rest.
- Every file in `tests/` must be registered in `tests/main.rs` (see "Adding a
  test" in [development](../../docs/engineering/development.md)): Linux core-rest's
  `test_registration::every_integration_test_file_is_registered` fails and
  names any file Cargo would otherwise skip.
- **Build and smoke** on Windows and macOS builds both binaries, exercises
  the CLI integration suite, and runs the headless GUI TX-35 walkthrough. Each
  of its filtered `cargo test` steps pipes its log through
  [`expect-tests.py`](expect-tests.py), which fails when the filter ran no
  test (Cargo passes on "0 passed"); the Extended fuzz steps do the same.
  The walkthrough opens egui frames, exports through the GUI and compares the
  G-code byte for byte with the CLI's output. Linux covers these same tests in
  the full workspace suite. PRs limited to Markdown in `docs/` or `.agents/`, `README.md`, `ROADMAP.md`,
  `CHANGELOG.md` or any `AGENTS.md`/`CLAUDE.md` ([`docs-only.py`](docs-only.py)) keep the Linux checks and skip the native jobs. Pushes to
  `main` run Linux and Windows. Manual runs add a non-blocking Mac job.
  Every Tuesday at 04:17 UTC, Tests runs just the Mac job and reports failures.
  On macOS, the job also builds the universal DMG, mounts it read-only and
  checks the Applications shortcut, signature and minimum OS for both slices.
  Compare job duration and failures in Actions before making this a PR check.
  For release evidence, record the commit, macOS version and chip, then
  [test installation and first launch](../../docs/plans/macos.md#release-walkthrough)
  from a browser download on a clean Mac. CI cannot verify Gatekeeper prompts
  or interactive behavior. For native
  window captures, use **Screenshots**.
- Under **Committed golden-file changes**, the `test` job lists changed
  `tests/data/*.snapshot.nc` snapshots and `tests/golden/` G-code and notes.
  Open `golden-files.txt` and `golden.patch` in **workspace-diagnostics** for
  the full list and line-by-line diff, including the matrix files marked
  binary by Git's default diff settings. A PR is compared with its event
  base, a push with the previous tip and a manual run with the first parent.
  The golden assertions still run normally. Explain every intentional
  golden change in the commit and review its diff as described in
  [development](../../docs/engineering/development.md).

Rust caches are isolated by runner, toolchain and crate: the core's three
test jobs restore one cache, the GUI's two another, Clippy a third. Only pushes to `main`
save them (one job per cache); a PR restores `main`'s cache, so PRs do not fill GitHub's 10 GB
limit and evict each other (the core, GUI and Clippy caches are 0.2–0.35 GB each). Linux
screenshots and extended fuzz share the release dependency cache. The build
profile is in [`Cargo.toml`](../../Cargo.toml) (`[profile.dev]`: opt-level 1
for the workspace, line-table debug info, none for dependencies), the same
locally and in CI; CI only adds `CARGO_INCREMENTAL=0`, and the Windows smoke
job builds the workspace crates at opt-level 0 (its tests run for seconds).
Build profile measurements are preserved in [Git history](../../docs/README.md#history) under build-speed; the
measurements behind the job split, and the settings tried since and not kept, are in
[build and test loop](../../docs/reference/benchmarks/build-loop.md).
For a focused local loop (and the expected times), see "The agent loop" in
[development](../../docs/engineering/development.md); `cargo nextest run` uses the same
[`.config/nextest.toml`](../../.config/nextest.toml) locally.
For engineering standards, golden immutability rules, reproducible benchmarks, and the PR evidence checklist, see
[`docs/engineering/rust-standards.md`](../../docs/engineering/rust-standards.md) and
[`docs/engineering/testing-and-performance.md`](../../docs/engineering/testing-and-performance.md).

### Reproducible local benchmarks

```sh
cargo run --locked --release --example bench_baseline -- --runs 5 --json /tmp/bench-baseline.json
cargo test --locked --release -p patiocnc-gui perf:: -- --nocapture
```

Push to an open PR to start the checks automatically, or dispatch them for a
pushed branch. Find your branch and commit in the run list, then use its run ID
to check the conclusion, open the summary or download diagnostics.

```sh
gh workflow run ci.yml --ref BRANCH
gh run list --workflow ci.yml --limit 20
gh run watch RUN_ID --exit-status
gh run view RUN_ID --web
gh run view RUN_ID --log-failed
gh run download RUN_ID -n workspace-diagnostics -D ci-results
```

## Remote screenshots

In **Actions → Screenshots → Run workflow**, select the pushed ref and a mode.
The default `sign` mode takes the existing 2D and 3D sign pictures on Linux
and macOS. `quick` takes the Linux sweep at two sizes in the light theme.
`full` takes the sweep at three sizes in both themes. For either sweep, use
`only` to match comma-separated fragments of the existing state names in
[scripts/shot-sweep.py](../../scripts/shot-sweep.py).

```sh
gh workflow run screenshots.yml --ref BRANCH -f mode=quick -f only=3d,gcode
gh run list --workflow screenshots.yml --limit 20
gh run watch RUN_ID --exit-status
gh run download RUN_ID -n screenshots-linux-sweep -D ci-results
```

Save or open the PNGs from **screenshots-linux**, **screenshots-macos**, or
**screenshots-linux-sweep** on the run summary. The sweep artifact contains
`shot-sweep/out/` and the build and sweep logs. A fresh runner exercises the
sweep's per-picture checks. To compare with a saved baseline, use the local
workflow in [docs/screenshots.md](../../docs/screenshots.md#sweeping-every-state-size-and-theme).
Inspect the pictures even when the checks pass. Logs and any successful captures
are uploaded if a later capture or picture check fails.

## Extended fuzz

**Extended fuzz** runs Mondays at 03:23 UTC and can also be dispatched for a
pushed ref. GitHub must have the workflow on the default branch before it can
be dispatched. The Linux runner uses the repository's existing release-mode
stress tests for 5,000 random core projects, 3,000 hostile projects and 500
random GUI sequences. Each suite has a 40-minute limit and the remaining
suites run after a failure or timeout.

```sh
gh workflow run extended-fuzz.yml --ref BRANCH
gh run list --workflow extended-fuzz.yml --limit 20
gh run watch RUN_ID --exit-status
gh run download RUN_ID -n fuzz-diagnostics -D ci-results
```

The run summary shows each suite's status. Download **fuzz-diagnostics** for
the logs, random-project JSON reproductions and any slow GUI project dumps.
For a seed reported in those logs, rerun the corresponding command locally
with `N` replaced by the seed. The GUI log also records the reduced action
sequence when the test can shrink the failure.

```sh
SEED=N cargo test --locked --release --test integration random_projects::one_seed -- --ignored --exact --nocapture
COUNT=1 SEED=N cargo test --locked --release --test integration hostile::thousands_of_hostile_projects -- --ignored --exact --nocapture
COUNT=1 SEED=N cargo test --locked --release -p patiocnc-gui fuzz::many_random_sequences_of_actions -- --ignored --exact --nocapture
```

The combined diagnostics and screenshot artifacts are kept for 14 days.

## Release build checks

Run an artifact-only release build to verify packaging for a pushed branch.
The universal macOS DMG defaults to the Intel hosted runner pool and includes
both Apple Silicon and Intel binaries. Select `macos-15` in the
`macos_runner` input to use the Apple Silicon pool.

```sh
gh workflow run release.yml --ref BRANCH -f draft=false
gh run list --workflow release.yml --limit 20
gh run watch RUN_ID --exit-status
gh run download RUN_ID -n macos-dmg -D ci-results
```
