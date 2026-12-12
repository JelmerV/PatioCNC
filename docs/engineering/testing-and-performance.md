# Testing, Verification, and Performance Guide

Companion to [`docs/testing.md`](../testing.md) and [`.github/ci/README.md`](../../.github/ci/README.md) covering the modernization verification policy, reproducible benchmarks, and PR evidence checklist.

## Verification tiers

Pick the tier by what the change touches; report which tier you ran, on which commit.

| Tier | When | Run | Cost |
|---|---|---|---|
| **Docs** | Only Markdown: `docs/`, `.agents/`, any `AGENTS.md` or `CLAUDE.md`, `README.md`, `ROADMAP.md`, `CHANGELOG.md` | `python3 .github/ci/check-docs.py`; nothing compiled | under a second |
| **Focused** | While editing anything else | The narrowest commands for the touched module ([development loop](development.md#the-agent-loop)), Clippy on the targets you built | seconds to a minute |
| **Full gate** | Once per candidate commit, before a PR is reported ready | The [full integration gate](#full-integration-gate-on-the-exact-candidate-commit) below | a few minutes warm |

- **Run the full gate locally** for changes to shared contracts (`model`, `ids`, `document`, `history`, `expand`, `opkind`), persistence and compatibility (`lib.rs` loading, `legacy`, `persist`, `backup`, `machines`), CAM correctness (`toolpath`, `post`, `program`, `toolnum`, `verify`, `replay`, `crosscheck`, `moves`, `motion`), `Cargo.toml`/`Cargo.lock`, CI scripts and final integration. Other changes (one GUI window, one importer, tests only) may rely on CI's run on the exact PR head as their full gate, after their focused checks pass.
- **Never rerun the full gate on an unchanged candidate.** A full-gate result (yours or CI's) for an exact SHA stands for that SHA: cite it instead of repeating it. Any edit, rebase or merge makes a new candidate; then rerun what the change can affect and the full gate once more on the final SHA.
- **Docs-only PRs still run the Linux jobs in CI**, which build and run every test, including the Rust `docs_links::` test; only the native Windows build is skipped. Anything else, including a mixed change with a single non-Markdown file, a renamed source file or the `.claude/skills` link, runs every job (`.github/ci/docs-only.py`, tested in `test_ci_scripts.py`).

## 1. Local development vs integration gates

### Fast iteration (during development)

The authoritative workflow (one-time setup, focused loop, full gate, optional benchmarks, adding a test, worktrees) is
"The agent loop" in [development](development.md); this section only summarises it. Run focused tests matching the subsystem
you touched, from the repository root (see development.md for why not `-p patiocnc-core`, and the expected times):

```bash
cargo test --locked --lib <filter>
cargo test --locked --test integration <suite>::
cargo test --locked -p patiocnc-gui <filter>
cargo clippy --locked --all-targets -- -D warnings
```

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

Verify zero golden drift before committing structural changes:

```bash
git diff --stat main -- tests/data tests/golden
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

Include the following in every modernization PR:

- [ ] Exact base SHA and candidate commit SHA tested.
- [ ] Owned files / scope and confirmation of zero overlap with active feature branches (e.g., `vcarve-opt`).
- [ ] Exact test commands run and pass/fail/skipped counts (explicitly mark unavailable checks such as macOS/Windows native smoke as `skipped`/`pending`).
- [ ] Golden diff check (`git diff --stat <base> -- tests/data tests/golden`).
- [ ] CLI smoke output (for CAM/core changes) or screenshot captures inspected (for GUI changes).
- [ ] Benchmark comparison against R0 baseline (for performance-sensitive or pipeline changes).
- [ ] Relative link check (`cargo test --locked --test integration docs_links::`) and updated living docs and any affected plan.
