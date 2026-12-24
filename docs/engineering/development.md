# Developing PatioCNC

## Build and test

Needs Rust 1.95+ for the workspace (`rust-version` in `gui/Cargo.toml`; the core alone, 1.89+). The core is pure Rust: no C or C++ compiler is needed.
On Linux the GUI also needs the window libraries CI installs:
`libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgl1-mesa-dev`,
plus `libssl-dev` and `pkg-config` for OpenSSL, which `openssl-sys` builds because `gui/Cargo.toml` uses
`ureq` with the `native-tls` feature. `.github/ci/install-linux-deps.sh` is the source of truth for that list.
To *run* the GUI (screenshots under Xvfb) it also needs `libxkbcommon-x11-0`; without it the app panics at start
with "Library libxkbcommon-x11.so could not be loaded" (`scripts/shot.sh` then fails and prints that output).

```bash
cargo test --workspace
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

### The agent loop

Four kinds of command, in this order. Run them from the repository root without `-p patiocnc-core`: `default-members` makes a
plain command select the whole workspace, so it reuses what `cargo test --workspace` built, while `-p patiocnc-core` resolves
fewer dependency features and builds part of the dependencies and the core a second time (about a minute the first time).

1. **Before the first build in an environment**: `bash scripts/agent-setup.sh` (Linux). Skip it for read-only audits,
   planning and Markdown-only changes: they need no Cargo fetch or build ([verification matrix](testing-and-performance.md#verification-matrix)). It installs the system libraries and `cargo-nextest` (its release binary) when
   they are missing, fetches the crates and builds every test target and the check and Clippy metadata (about 6 minutes
   on 4 cores). It is idempotent and
   non-interactive (root, or a user with password-less sudo; `AGENT_SETUP_SKIP_APT=1` without either), so rerun it after an
   interruption or on a reused machine: on a prepared checkout it takes seconds.
2. **While editing**: the narrowest command that covers the change. Times are for a 4-core cloud session after the setup:
   the build after one edit to a file of the core, plus tests that take under a second. The low end is an edit that moves
   no line (a function added at the end of a file), the high end one that moves most lines of `src/model.rs`, which
   everything uses; a toolpath strategy is in between (14 to 17 s for a test). The numbers, and how to measure them again:
   [build and test loop](../reference/benchmarks/build-loop.md).

| Command | What it checks | Build after an edit to the core |
|---|---|---:|
| `cargo check` | the whole workspace compiles | 5 to 8 s |
| `cargo test --lib <filter>` | unit tests of the core (all of them run in 17 s more) | 8 to 37 s |
| `cargo test --test integration cli::` | one file of `tests/` (here `tests/cli.rs`): a module of the `integration` binary | 9 to 35 s |
| `cargo test --test integration golden::` | the G-code snapshots in `tests/data` and the matrix in `tests/golden` | 9 to 35 s, then 105 s of tests |
| `cargo test -p patiocnc-gui panels::` | some of the GUI's tests; only when `gui/` (or what it shows) changed | 10 to 39 s; all of the GUI's tests run in 96 s |
| `cargo clippy --all-targets -- -D warnings` | Clippy as CI runs it | 15 to 18 s |

   An edit to a file in `gui/` rebuilds only the app (a test after it: 4 to 17 s), an edit to a file in `tests/` only the
   `integration` binary (3 s). While a long command runs, keep reading or
   editing the next independent part instead of waiting; run independent focused commands one after another, not in parallel
   in one checkout (they wait for the same build lock).
3. **Once, on the final candidate**: what the [verification matrix](testing-and-performance.md#verification-matrix) row of the change asks, the full gate included when it does. Record counts, failures and skips.
4. **Optional, expensive** (only when the change is about them): the ignored stress and benchmark tests, in release:
   `cargo test --release --test integration random_projects:: -- --ignored`, `hostile::` likewise,
   `cargo test --release --test integration vcarve_optimization::vcarve_benchmarks -- --ignored --nocapture`,
   `cargo run --release --example bench_baseline`, `cargo test --release -p patiocnc-gui fuzz:: -- --ignored`. CI's
   **Extended fuzz** workflow runs the three fuzz suites weekly.

```bash
cargo run --bin patio-gcode -- tests/data/two_ops_toolchange.project.json -o /tmp/out.nc
```

The build profile is `[profile.dev]` in `Cargo.toml` (opt-level 1, debug assertions and overflow checks on, line tables for
backtraces, no link-time optimisation, which keeps the rebuild after an edit short), the same for every command above and for CI. Do not test with `--profile fast` or `--release` except for the
benchmarks: they turn the debug assertions and overflow checks off and build into another directory, so nothing is reused.

### Adding a test

The integration tests are one binary, `integration`: `tests/main.rs` declares each file of `tests/` as a module, because
`Cargo.toml` sets `autotests = false`. A new `tests/foo.rs` needs `mod foo;` in `tests/main.rs` (sorted); run it with
`cargo test --test integration foo::`. `test_registration::every_integration_test_file_is_registered` (part of the normal run)
fails and names any file that is not registered, a `mod` line without a file, and a file registered twice. Only a test that
changes state of the whole process gets its own binary (today `tests/i18n.rs`, which switches the language): a `[[test]]` in
`Cargo.toml` and an entry with its reason in `STANDALONE` in `tests/test_registration.rs`. A test of the GUI goes next to the
code it tests in `gui/src/`; give anything it writes a path of its own (the GUI's tests each get their own config folder from
`toolmgr::config_dir`), because `cargo test` runs them as threads of one process.

### Several agents, several worktrees

Give each worktree (or clone) its own `target/`, the default: Cargo locks the build directory, so agents sharing one
`CARGO_TARGET_DIR` wait for each other, and a branch's build replaces another's. Each worktree's first build is a cold one
(about 6 minutes of setup on 4 cores); run `scripts/agent-setup.sh` in it, or copy a prepared `target/` from another checkout
first with `cp -a`, which keeps the file times that Cargo compares. The copy saves the dependencies (the first build then
takes 4 to 5 minutes instead of 7): the workspace's own crates are compiled again, because Cargo ties their build to the
folder they are in. Share
`~/.cargo` (the crates and installed tools), never one `target/` between agents that build at the same time. Run timing
measurements only when nothing else builds on the machine; `scripts/measure-build.py` times the cold build, the loop after
an edit and the full test runs the same way every time.

**Reviewing several pull requests side by side.** Keep two fixed review worktrees and switch them between the heads under
review; do not make a worktree per pull request. A switch keeps the worktree's incremental build, so only what differs
between the two commits is compiled:

| On 4 cores, until every test target is built | Time | Disk |
|---|---|---|
| A fixed worktree switched to the head | 25 s (tests only changed), 89-99 s (core and GUI changed), 221-234 s (a sprint branch, 135 Rust files away from `main`) | 6.4-6.8 GiB per worktree |
| A new worktree with a copied `target/` | 268-290 s | 6.7-6.9 GiB each |
| A new worktree with sccache shared between worktrees | 256-304 s | 3.2-5.2 GiB each, 0.7 GiB of cache |
| A new worktree, nothing prepared | 418-447 s | 5.0 GiB each |

```bash
git worktree add --detach ../patiocnc-review-1 origin/main    # once per slot, then: cp -a target ../patiocnc-review-1/
git -C ../patiocnc-review-1 fetch origin <branch>             # per review
git -C ../patiocnc-review-1 checkout --detach <head SHA>
git -C ../patiocnc-review-1 status --short                    # prints nothing: the slot is exactly that commit
```

Build one slot at a time: two switched at once finished hardly sooner than one after the other (193 s against 202 s, for a
small and a large switch), so start with the review you want first. Run a slot's tests through Cargo, never a binary found
in its `target/`: until the next build that is the previous head's. Two slots are enough to compare a head with its base or to hold two reviews; a third costs
6.5 GiB more. No stale build was found: tests whose expected value differs between two commits passed in a worktree
switched forward and back, with a `target/` built for the other commit put back in place, and with sccache serving the
other worktree's libraries. sccache is not part of the setup: the unit-test, integration-test and GUI binaries are
executables, which it never caches, so even a commit that is in its cache entirely takes 193 s in a new worktree. Numbers
and how to repeat them:
[several branches side by side](../reference/benchmarks/build-loop.md#several-branches-side-by-side).

**Cloud sessions.** For an environment used to implement and test, use the setup script as the cloud environment's setup
script, which runs as root in the folder that holds the checkout, before the session starts (an environment only for review,
planning or documentation leaves it out and starts in seconds):

```bash
export PATH="$HOME/.cargo/bin:$PATH"
for d in PatioCNC patiocnc; do
  if [ -d "$d" ]; then
    (cd "$d" && bash scripts/agent-setup.sh) || echo "agent-setup.sh failed: the session starts unprepared"
    break
  fi
done
```

The clone's folder name depends on how the environment clones it (`PatioCNC` or `patiocnc`), and Linux folder names are
case-sensitive; the loop tries both and does nothing when neither exists. A failing setup script can keep a session from
starting, so a failure here only prints a line, and the session starts as it would without the script.

Without it, a session starts with no system libraries, no `cargo-nextest` and an empty `target/`, and the first test
command builds from nothing (`cargo test --workspace --no-run`: about 5 minutes); with it, the first command after an
edit takes the times above.

### Skills

`.agents/skills/` is the one copy of the workflow skills (Codex reads it directly). `.claude/skills` is a symbolic link to it
for Claude Code. Where Git cannot make links (Windows without Developer Mode, or `core.symlinks=false`), it checks the link
out as a one-line text file holding `../.agents/skills`; `check-docs.py` accepts that. Then either enable links (turn on
Developer Mode, `git config core.symlinks true`, `git checkout -- .claude/skills`) or skip discovery: the root `AGENTS.md`
links every `SKILL.md`, so an agent opens the one it needs directly. Never copy the skills into `.claude/skills`, and never
commit the placeholder as a changed file.

### Work contract

Every piece of parallel work, every sprint task and every PR an agent opens starts with this block at the top of the PR description (for planned work, copy it from the plan section). Git and the PR hold execution state and evidence; there is no other tracker. For multi-task autonomous runs on a sprint integration branch, see [autonomous sprints](sprint.md) and [`.agents/skills/sprint/SKILL.md`](../../.agents/skills/sprint/SKILL.md).

**Claim before you build.** When agents work at the same time, ownership is settled before significant implementation, in one of two ways: the coordinating session assigns each agent its contract (target, base, `Owns`) before starting it, or the agent opens a draft PR whose description holds the contract as soon as it has scoped the work, before writing code. Until one of those exists the agent only reads. Open PRs, drafts included, are the record of who owns what.

```text
Target:      <integration branch, default main (e.g. sprint/<slug> during a sprint)>
Base:        <origin/<target> SHA the branch starts from (git fetch origin <target>; git rev-parse origin/<target>)>
Scope:       <one sentence: what changes and what explicitly does not>
Owns:        <files or folders only this work edits; overlap with open PRs: none | #NN (how it is resolved)>
Depends on:  <merged PRs or plan steps that must land first; none>
Plan:        <links to the plan section(s), e.g. docs/plans/model.md#r21b-core-first>
Acceptance:  <tests that must pass or be added; golden drift: none | explained in commit>
Verify:      <the verification-matrix row: docs | ci | leaf | shared contract | integration>
Evidence:    <filled in at the end: commands run, candidate SHA, results, what was skipped>
```

`Target:` may be omitted for standalone PRs targeting `main`. Check overlap before claiming files: inspect all relevant open PRs (drafts and other bases included) and the `Owns` line of each, or `gh pr diff <n> --name-only`; without `gh`, `git diff --name-only origin/<target>...origin/<branch>`. A file another open contract owns is not edited until that PR closes, merges, or relinquishes both the claim and any overlapping changes. One worktree per contract (see above). Overlapping `Owns` entries are serialized, never edited in parallel; shared contracts (model, ids, document, history, toolpath root, post engine) have one open contract at a time. Run `python3 .github/ci/check-sprint.py contract` to validate contract fields and ownership deterministically.

### CI

What CI runs and what it leaves out (the shared-process `cargo test --workspace` among it) is in the
[verification matrix](testing-and-performance.md#verification-matrix); the jobs themselves are explained in
[`.github/ci/README.md`](../../.github/ci/README.md).

## Testing like the end user

Test efficiently, but to the level a user would hit it. In this order:

1. **Unit / integration tests** for the logic (`cargo test`), including the case that failed.
2. **CLI flow**: run `patio-gcode` on a real project (`tests/data/*.project.json`, `examples/projects/`), read the
   G-code it writes, and for TX-35 work diff it against `tests/data/tx35/vcarve/*.nc`. Check the exit code and the
   `note:` lines, not just that a file appeared.
3. **UI**: build the app (`cargo build -p patiocnc-gui`) and look at the affected window with `scripts/shot.sh`
   (Xvfb + ImageMagick, no screen needed; see [screenshots](../screenshots.md) for options and `PATIOCNC_*` variables). Open the
   screenshot and check it. `shot.sh` exits non-zero and writes no picture when the app dies or the window never
   draws, so a missing picture is a failure, never a pass. Use `scripts/shot-sweep.py` when a change touches many windows.

Report what was run and what was seen; say plainly if a step was skipped.
