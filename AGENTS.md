# PatioCNC contributor guide

PatioCNC is a Rust desktop 2.5D CAM application: the core crate (`src/`, CLI `patio-gcode`), the dependency-free verifier crate (`crates/patio-verify/`) and the egui app (`gui/`, binary `patiocnc`). Git records completed work; the [roadmap](ROADMAP.md) is the only list of priorities.

## Load context in this order

1. This file. Before choosing a roadmap step, fetch the target integration branch (`main` for standalone work, or the authorized `sprint/<slug>` branch during a sprint): run `git fetch origin <target>` and read `git show origin/<target>:ROADMAP.md`.
   If that roadmap still names a merged step, use the plan's dependency and merge-order table to find its successor. Check that the successor's prerequisites have merged and any required design decisions have recorded approval before claiming implementation.
2. The guide for the folder you change (your tool may load it on its own): [src/](src/AGENTS.md), [src/toolpath/](src/toolpath/AGENTS.md), [crates/patio-verify/](crates/patio-verify/AGENTS.md), [gui/](gui/AGENTS.md), [tests/](tests/AGENTS.md), [website/](website/AGENTS.md). Documentation-only work: the [documentation map](docs/README.md).
3. One workflow skill (below).
4. Only the architecture page and plan section that the folder guide or the roadmap names. Plans are long: open the section for your step, not the whole file, and never every plan.

## Commands

Run from the repository root, without `-p patiocnc-core`. What a change needs, and what CI covers: the [verification matrix](docs/engineering/testing-and-performance.md#verification-matrix). Timings and worktrees: [development loop](docs/engineering/development.md).

Read-only audits, planning and Markdown-only changes need no Cargo at all. Skip the setup script, `cargo fetch` and builds for those tasks.

```bash
python3 .github/ci/check-docs.py                # Markdown: links, anchors, skills, entry points; under a second
python3 .github/ci/check-sizes.py               # no new source or doc file over 40 KB (aim for 25 KB)

bash scripts/agent-setup.sh                     # only before your first build in an environment (Linux)
cargo check                                     # while editing: the narrowest command that covers the change
cargo test --lib <filter>                       #   core unit tests; a count of 0 means the filter missed
cargo test --test integration <file>::          #   one file of tests/, e.g. cli:: or golden::
cargo test -p patiocnc-gui <filter>             #   GUI tests, only when gui/ changed
cargo fmt --all -- --check                      # full gate, once per candidate SHA, when the matrix asks for it:
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo nextest run --locked --workspace --no-fail-fast
cargo test --locked --workspace --no-fail-fast  # shared-process run: CI never does this one
```

- A new `tests/foo.rs` needs `mod foo;` in `tests/main.rs` (sorted), or `test_registration::` fails.
- Golden files change only on purpose: regenerate with `UPDATE_SNAPSHOTS=1` (`tests/data`) or `UPDATE_GOLDEN=1` (`tests/golden`), read `git diff tests/data tests/golden` line by line and give the reason for every changed snapshot in the commit message.
- Never edit `tests/data/tx35/`: those are reference inputs.
- Report what you ran, on which commit, and what you skipped.
- Search skips generated and bulk data files (golden G-code, locales, libraries; see `.ignore`); add `--no-ignore-dot` to `rg` when you need them.

## Choose a workflow

Open the linked SKILL.md directly if your tool does not discover repository skills. Parallel work starts from a [work contract](docs/engineering/development.md#work-contract).

- [Design or revise a PatioCNC project](.agents/skills/patio-designer/SKILL.md) from a brief, an idea, a drawing or an existing file, moving parts and generators included.
- [Plan](.agents/skills/plan/SKILL.md) a complex or multi-PR change. Small fixes can go straight to [implementation and testing](.agents/skills/implement/SKILL.md).
- [Review independently](.agents/skills/independent-review/SKILL.md) or [integrate a PR](.agents/skills/integrate/SKILL.md).
- Match the review to the risk ([review depth](docs/engineering/testing-and-performance.md#review-depth)): strict for G-code, cutting depth and saved files; one review plus a check of the fix for windows, texts and docs.
- [Run an autonomous sprint](.agents/skills/sprint/SKILL.md) across a bounded set of tasks on a sprint integration branch.
- [Maintain documentation](.agents/skills/document/SKILL.md) or [prepare a release](.agents/skills/release/SKILL.md).

## Closing a task

Before reporting done, fix what would have cost the next agent time, in the place that owns it, and only when it mattered:

- A consequential knowledge gap (you had to rediscover how something works, or a doc was wrong): correct the owning doc.
- A process failure that has happened before (a step skipped or done in the wrong order): tighten the relevant skill.
- A correctness failure (a bug, a wrong output): a deterministic test that fails without the fix.

A one-off slip gets none of these. Prefer editing or deleting an existing rule to adding a new one.

## Always preserve

- Follow [Rust standards](docs/engineering/rust-standards.md) and the [verification policy](docs/engineering/testing-and-performance.md).
- Keep decisions in core with tests and Document as the only project writer. Apply [compatibility rules](docs/legacy.md) once at import. Only upstream PutiaCNC projects must still open: write no compatibility code for older PatioCNC files until the maintainer says there is a release to support.
- Read [CAM contracts](docs/architecture/cam.md) before touching generation. Preserve independent final-text checks, immutable TX-35 inputs and explained, intentional golden changes only.
- Keep upstream attribution and licensing. Never represent simulation as machine validation.
