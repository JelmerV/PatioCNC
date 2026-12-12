# Developing PatioCNC

## Build and test

Needs Rust 1.89+ (`rust-version` in `Cargo.toml`). The core is pure Rust: no C or C++ compiler is needed.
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

1. **Once per environment**: `bash scripts/agent-setup.sh` (Linux). It installs the system libraries and `cargo-nextest` when
   they are missing, fetches the crates and builds every test target and the check and Clippy metadata. It is idempotent and
   non-interactive (root, or a user with password-less sudo; `AGENT_SETUP_SKIP_APT=1` without either), so rerun it after an
   interruption or on a reused machine: on a prepared checkout it takes seconds.
2. **While editing**: the narrowest command that covers the change. Times are for a 4-core cloud session after the setup, with
   one function added to `src/lib.rs` before each command:

| Command | What it checks | After an edit to the core |
|---|---|---:|
| `cargo check` | the whole workspace compiles | 3 s |
| `cargo test --lib` | the core's unit tests | 6 s |
| `cargo test --test integration cli::` | one file of `tests/` (here `tests/cli.rs`): a module of the `integration` binary | 9 s |
| `cargo test --test integration golden::` | the G-code snapshots in `tests/data` and the matrix in `tests/golden` | 29 s |
| `cargo test -p patiocnc-gui panels::` | some of the GUI's tests; only when `gui/` (or what it shows) changed | 43 s for all |
| `cargo clippy --all-targets -- -D warnings` | Clippy as CI runs it | 8 s |

   An edit to a file in `tests/` only rebuilds the `integration` binary (1 s). While a long command runs, keep reading or
   editing the next independent part instead of waiting; run independent focused commands one after another, not in parallel
   in one checkout (they wait for the same build lock).
3. On the exact final commit run the [full gate](testing-and-performance.md#full-integration-gate-on-the-exact-candidate-commit). Record failures and skips. Repeat affected checks after edits.
4. **Optional, expensive** (only when the change is about them): the ignored stress and benchmark tests, in release:
   `cargo test --release --test integration random_projects:: -- --ignored`, `hostile::` likewise,
   `cargo test --release --test integration vcarve_optimization::vcarve_benchmarks -- --ignored --nocapture`,
   `cargo run --release --example bench_baseline`, `cargo test --release -p patiocnc-gui fuzz:: -- --ignored`. CI's
   **Extended fuzz** workflow runs the three fuzz suites weekly.

```bash
cargo run --bin patio-gcode -- tests/data/two_ops_toolchange.project.json -o /tmp/out.nc
```

The build profile is `[profile.dev]` in `Cargo.toml` (opt-level 1, debug assertions and overflow checks on, line tables for
backtraces), the same for every command above and for CI. Do not test with `--profile fast` or `--release` except for the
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
(about 4.5 minutes of setup on 4 cores); run `scripts/agent-setup.sh` in it, or copy a prepared `target/` from another checkout
of a similar commit first (Cargo then rebuilds only what differs). Share `~/.cargo` (the crates and installed tools), never one
`target/` between agents that build at the same time. Run timing measurements only when nothing else builds on the machine.

**Cloud sessions.** Use the setup script as the cloud environment's setup script, which runs as root in the folder that holds
the checkout, before the session starts:

```bash
for d in PatioCNC patiocnc; do if [ -d "$d" ]; then (cd "$d" && bash scripts/agent-setup.sh); break; fi; done
```

The clone's folder name depends on how the environment clones it (`PatioCNC` or `patiocnc`), and Linux folder names are
case-sensitive; the loop tries both and does nothing when neither exists.

Without it, the first test command of a fresh checkout builds from nothing (`cargo test --test integration golden::`: 101 s,
`cargo test --workspace --no-run`: about 3.5 minutes); with it, the first command after an edit takes the times above.

### Work contract

Every piece of parallel work, and every PR an agent opens, starts with this block at the top of the PR description (for
planned work, copy it from the plan section). Git and the PR hold execution state and evidence; there is no other tracker.

```text
Base:        <origin/main SHA the branch starts from (git fetch origin main; git rev-parse origin/main)>
Scope:       <one sentence: what changes and what explicitly does not>
Owns:        <files or folders only this work edits; overlap with open PRs: none | #NN (how it is resolved)>
Depends on:  <merged PRs or plan steps that must land first; none>
Plan:        <links to the plan section(s), e.g. docs/plans/model.md#r21b-core-first>
Acceptance:  <tests that must pass or be added; golden drift: none | explained in commit>
Tier:        <docs | focused + CI | full gate>  (see testing-and-performance.md#verification-tiers)
Evidence:    <filled in at the end: commands run, candidate SHA, results, what was skipped>
```

Check overlap before claiming files: `gh pr list --state open`, then `gh pr diff <n> --name-only` for each
(or compare `git diff --name-only origin/main...origin/<branch>` without `gh`). One worktree per contract (see above). Overlapping `Owns` entries are serialized, never edited in parallel; shared contracts
(model, ids, document, history, toolpath root, post engine) have one open contract at a time.

### CI

CI (`.github/workflows/ci.yml`, explained in `.github/ci/README.md`) runs every command with `--locked` (dependencies pinned to
`Cargo.lock`). The aggregate `test` check requires the docs and file-size checks (`check-docs.py`, `check-sizes.py`, no Rust build), Rust formatting
and three Linux jobs:

- `core`: `cargo nextest run --profile ci --workspace --lib --bin patio-gcode --bin patio-i18n --test integration --test i18n`,
  then the doc tests `cargo test --workspace --doc`.
- `gui`: `cargo nextest run --profile ci --workspace --bin patiocnc`.
- `clippy`: `cargo clippy --locked --workspace --all-targets -- -D warnings`.

Windows smoke must pass when selected. Qualifying docs-only PRs skip native jobs. macOS smoke is available on manual dispatch.

## Testing like the end user

Test efficiently, but to the level a user would hit it. In this order:

1. **Unit / integration tests** for the logic (`cargo test`), including the case that failed.
2. **CLI flow**: run `patio-gcode` on a real project (`tests/data/*.project.json`, `examples/projects/`), read the
   G-code it writes, and for TX-35 work diff it against `tests/data/tx35/vcarve/*.nc`. Check the exit code and the
   `note:` lines, not just that a file appeared.
3. **UI**: build the app (`cargo build -p patiocnc-gui`) and look at the affected window with `scripts/shot.sh`
   (Xvfb + ImageMagick, no screen needed; see `docs/testing.md` for options and `PATIOCNC_*` variables). Open the
   screenshot and check it. `shot.sh` exits non-zero and writes no picture when the app dies or the window never
   draws, so a missing picture is a failure, never a pass. Use `scripts/shot-sweep.py` when a change touches many windows.

Report what was run and what was seen; say plainly if a step was skipped.
