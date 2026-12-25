# Testing, Verification, and Performance Guide

Companion to [`docs/testing.md`](../testing.md) and [`.github/ci/README.md`](../../.github/ci/README.md) covering the modernization verification policy, reproducible benchmarks, and PR evidence checklist.

## Verification matrix

The one authority on what to run. Other pages and the skills link here instead of repeating it. Report the row you used, the
commands, the commit SHA, the test counts and anything skipped.

| Work | Prepare | Run locally | CI adds | Shared-process gate |
|---|---|---|---|---|
| Read-only audit, review, planning | nothing: no `cargo`, no setup script | read code and docs; build only to reproduce a specific finding | — | no |
| Markdown only: `docs/`, `.agents/`, any `AGENTS.md`/`CLAUDE.md`, `README.md`, `ROADMAP.md`, `CHANGELOG.md` | nothing | `python3 .github/ci/check-docs.py`, `python3 .github/ci/check-sizes.py` | the Linux jobs and the docs job; native jobs skipped | no |
| CI scripts and workflows (`.github/`) | nothing for Python | the two checks above and `python3 -m unittest discover -s .github/ci -p 'test_*.py'` | everything | no |
| Leaf change: one GUI window, one importer, one example, translations (`locales/`), tests only | [setup](development.md#the-agent-loop) | focused tests of the module (counts above zero), Clippy on what you built, `cargo fmt --all -- --check` | every job below | only when it touches process-wide state (statics, environment variables, the i18n language, config or temp paths) |
| Shared contracts (`model`, `ids`, `document`, `history`, `expand`, `opkind`), persistence (`persistence/` loading, `legacy`, `persist`, `backup`, `machines`), CAM (`toolpath`, `post`, `program`, `toolnum`, `verify`, `replay`, `crosscheck`, `moves`, `motion`), `Cargo.toml`/`Cargo.lock`, source lints and test harness | setup | focused tests while editing, then the [full gate](#full-integration-gate-on-the-exact-candidate-commit) once on the final SHA | every job below | yes, part of the full gate |
| Integrating a PR | — | nothing new for an unchanged head: cite the recorded results; after a rebase or conflict resolution, the full gate once on the new SHA | every job below | yes |

**What CI runs** on every PR head: `cargo nextest` (each test in its own process) over the core's library, CLIs and
integration tests and the GUI's binary, the doc tests, Clippy with warnings as errors, `cargo fmt`, the docs and file-size
checks, the CI script tests, the golden-change report, and the Windows build and smoke tests (CLI, GUI walkthrough, setup
backup) unless the PR is docs-only. **What CI does not run:** `cargo test --workspace`, where the tests of a binary share one
process and can interfere through globals, environment, the language setting and shared paths; the ignored stress and
benchmark suites (weekly **Extended fuzz** runs the fuzz suites); screenshots that someone looks at; anything on a machine.
A green CI run is therefore not the full gate: the shared-process run is local only.

Rules:

- **Once per SHA.** A result for an exact SHA, yours or CI's, stands for that SHA: cite it instead of repeating it. Any edit,
  rebase or merge makes a new candidate: rerun only what the change can affect, and the full gate once more on the final SHA
  when its row asks for it.
- **Zero tests is a failure.** `cargo test <filter>` passes when the filter matches nothing (`0 passed`), and so does a
  `tests/` file missing from `tests/main.rs`. Read the count of every filtered run and treat 0 as a failure, or use
  `cargo nextest run --no-tests=fail <filter>`, as CI does.
- **Docs-only PRs** are classified by `.github/ci/docs-only.py` (tested in `test_ci_scripts.py`); a mixed change, a renamed
  source file or the `.claude/skills` link runs every job.

## Review depth

The matrix says what to test; this says how much review a change gets, in a sprint or on its own. The author names the depth
in the PR and the reviewer confirms it first.

| Depth | Changes | After a blocking finding |
|---|---|---|
| **Strict** | anything that can change G-code, cutting depth or what is cut; saved files (projects, machines, tools, settings, backups), undo and recovery; the checks that guard them (verifier, Checks findings, the export gate); the CI and sprint scripts | fix, the matrix row again on the new SHA, and a fresh complete review; at most three correction rounds |
| **Light** | windows and their layout, texts and translations, docs, tests that only add coverage | fix, the matrix row again on the new SHA (often only focused tests, with CI running the rest), and a check of the fix alone |

- **Strict wins.** In doubt, or when one part of a PR is strict, the whole PR is. A form or canvas tool that sets a cutting
  value or edits geometry is strict. A light PR whose fix reaches strict ground becomes strict and gets a complete review.
- **Checking the fix alone.** The reviewer, the same one if still available but never the author, reads
  `git diff <reviewed SHA> <new SHA>`, confirms each blocking finding is solved and the fix breaks nothing around it, and
  gives a verdict on the new SHA. The rest of the PR is not reviewed again. After a merge of the target branch, the check
  covers the conflict resolutions.
- **What blocks a light change:** a crash, lost work, a wrong or misleading statement about the job, a missed acceptance test,
  a broken rule of the source lints or CI. Everything else is a leftover.
- **Leftovers never hold up a merge.** Put them on the [leftovers list](sprint.md#leftovers-and-translations) in a sprint, or
  under "Leftovers" in the PR description of standalone work.

## 1. Local development vs integration gates

The focused loop, with timings and why to run from the repository root, is [the agent loop](development.md#the-agent-loop).

### Full integration gate (on the exact candidate commit)

Run every check below on the final candidate SHA before opening/updating a PR. Do not claim a green result after modifying code.

```bash
# Workspace formatting
cargo fmt --all -- --check

# Lint gate (warnings are errors)
cargo clippy --locked --workspace --all-targets -- -D warnings

# Linux CI parity: every test, each in its own process, as CI runs them (CI adds --profile ci)
cargo nextest run --locked --workspace --no-fail-fast

# The same tests sharing a process per binary, plus the doc tests (nextest does not run doc tests)
cargo test --locked --workspace --no-fail-fast
```

Both test commands are part of the gate: they differ in process isolation, so each can catch interference the other hides.
A new file in `tests/` must be registered in `tests/main.rs` (see "Adding a test" in development.md); the
`test_registration::` tests fail otherwise.

For GUI changes, also build `patiocnc` and verify screenshots with `scripts/shot.sh` (or `scripts/shot-sweep.py` when layout across multiple panels/dialogs is affected) and inspect the PNG outputs visually.

For CAM/CLI changes, run `patio-gcode` on representative real projects (`tests/data/outside_holes.project.json`, `tests/data/two_ops_toolchange.project.json`, `tests/data/tx35_two_tools.project.json`) and check exit status, `note:` output, and generated G-code.

## 2. Golden and immutable reference policy

| Path | Policy |
|---|---|
| `tests/data/tx35/vcarve/*.nc` | **Immutable** VCarve reference files (CRLF). Never modify. |
| `tests/data/*.snapshot.nc`, `tests/data/*.snapshot.json` | Generator snapshots. Structural/refactor PRs must produce **zero diff**. Intentional algorithm PRs must inspect every changed line and explain each change in the commit message. |
| `tests/golden/**` | Multi-dialect golden matrix. Structural/refactor PRs must produce **zero diff**. Never run `UPDATE_SNAPSHOTS=1` or `UPDATE_GOLDEN=1` to mask a refactor regression. |

Verify zero golden drift before committing structural changes (`<target>` is `main` or the sprint integration branch):

```bash
git diff --stat <target> -- tests/data tests/golden
```

## 3. Reproducible benchmarks

### Core pipeline baseline (`examples/bench_baseline.rs`)

Measures deterministic fixtures across cold generation, warm unchanged cache hits, single-operation edit invalidation, expansion (`expand::for_cutting` / `expand::for_display`), stage breakdown (expand, generate, text render, independent `verify`/`crosscheck`/`replay` readback), move counts, output bytes, SHA-256 output digests, cooperative cancellation latency, and Linux peak RSS (`VmHWM` from `/proc/self/status`).

```bash
# Default 5 repetitions, human-readable table + JSON report
cargo run --locked --release --example bench_baseline -- --runs 5 --json /tmp/bench-baseline.json
```

Environment/flag controls:
- `--runs N` (default `5`): repetitions per fixture (reports `min`, `median`, `p95`, `max`, `iqr`).
- `--json <path>`: writes machine-readable JSON with toolchain/platform metadata, fixture SHA-256 hashes, and per-metric statistics.
- `--only <substr>`: filter fixtures by name substring for focused profiling.

### Existing targeted timing harnesses

- **3D & 2D GUI frame times:** `cargo test --locked --release -p patiocnc-gui perf:: -- --nocapture` (add `--ignored` for the large-scale sweep).
- **Single-case generation/clone timing:** `cargo run --locked --release --example gen_time` (or `BUSY=60` for the ~1M-move circle pocket).

### Measurement and regression rules

- Always measure in `--release` with `--locked` and record: commit SHA, `rustc --version`, OS/CPU, thread count, cache state (cold vs warm), fixture hash, and repetition count (`>= 5` when affordable).
- Keep large transient artifacts out of Git; commit only compact baseline summaries/JSON under docs/reference/benchmarks.
- **Proposed engineering budgets** (for dedicated comparable hardware; advisory on shared/hosted CI runners):
  - Structural refactors: `<= 10%` median runtime regression and `<= 10%` peak RSS regression, with zero unexplained output changes.
  - Warm unchanged cache reuse: `0` prepare misses and `0` plan misses.
  - Single-operation edit invalidation: only the edited operation's `OpKey` misses prepare.
  - Cooperative cancellation: track p50/p95 latency and document uninterruptible geometry/library segments.

## 4. PR evidence checklist

The PR description carries the [work contract](development.md#work-contract); its Evidence line covers:

- [ ] Target branch (`main` or `sprint/<slug>`), Base SHA, the exact candidate SHA the results are for, and the [matrix](#verification-matrix) row used.
- [ ] `Owns` checked against open PRs targeting the same branch, drafts included.
- [ ] Local commands with their pass/fail/ignored counts (no filtered run at 0), kept apart from CI results for the same SHA,
  and checks not performed named as such (native smoke on other platforms, the shared-process run if skipped, hardware).
- [ ] Golden diff (`git diff --stat <base> -- tests/data tests/golden`): none, or explained line by line.
- [ ] CLI output read (CAM/core changes) or screenshots looked at (GUI changes).
- [ ] Benchmark comparison against the R0 baseline (performance-sensitive or pipeline changes).
- [ ] `python3 .github/ci/check-docs.py` and `check-sizes.py` clean; living docs and the affected plan updated.
