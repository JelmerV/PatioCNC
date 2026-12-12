# PatioCNC contributor guide

PatioCNC is a Rust desktop 2.5D CAM application: the core crate (`src/`, CLI `patio-gcode`) and the egui app (`gui/`, binary `patiocnc`). Git records completed work; the [roadmap](ROADMAP.md) is the only list of priorities.

## Load context in this order

1. This file.
2. The guide for the folder you change (your tool may load it on its own): [src/](src/AGENTS.md), [src/toolpath/](src/toolpath/AGENTS.md), [gui/](gui/AGENTS.md), [tests/](tests/AGENTS.md), [website/](website/AGENTS.md). Documentation-only work: the [documentation map](docs/README.md).
3. One workflow skill (below).
4. Only the architecture page and plan section that the folder guide or the roadmap names. Plans are long: open the section for your step, not the whole file, and never every plan.

## Commands

Run from the repository root, without `-p patiocnc-core`. Which tier a change needs: [verification tiers](docs/engineering/testing-and-performance.md#verification-tiers). Timings and worktrees: [development loop](docs/engineering/development.md).

```bash
bash scripts/agent-setup.sh                     # once per environment (Linux): system libraries, nextest, a warm build
python3 .github/ci/check-docs.py                # docs tier: links, anchors, skills, entry points; no build, under a second
python3 .github/ci/check-sizes.py               # no new source or doc file over 40 KB (aim for 25 KB)
cargo check                                     # focused tier, while editing: the narrowest command that covers the change
cargo test --lib <filter>                       #   core unit tests
cargo test --test integration <file>::          #   one file of tests/, e.g. cli:: or golden::
cargo test -p patiocnc-gui <filter>             #   GUI tests, only when gui/ changed
cargo fmt --all -- --check                      # full gate, once per candidate commit:
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo nextest run --locked --workspace --no-fail-fast
cargo test --locked --workspace --no-fail-fast
```

- A new `tests/foo.rs` needs `mod foo;` in `tests/main.rs` (sorted), or `test_registration::` fails.
- Golden files change only on purpose: regenerate with `UPDATE_SNAPSHOTS=1`, read `git diff tests/data tests/golden` line by line and give the reason for every changed snapshot in the commit message.
- Never edit `tests/data/tx35/`: those are reference inputs.
- Report what you ran, on which commit, and what you skipped.
- Search skips generated and bulk data files (golden G-code, locales, libraries; see `.ignore`); add `--no-ignore-dot` to `rg` when you need them.

## Choose a workflow

Open the linked SKILL.md directly if your tool does not discover repository skills. Parallel work starts from a [work contract](docs/engineering/development.md#work-contract).

- [Plan](.agents/skills/plan/SKILL.md) a complex or multi-PR change. Small fixes can go straight to [implementation and testing](.agents/skills/implement/SKILL.md).
- [Review independently](.agents/skills/independent-review/SKILL.md) or [integrate a PR](.agents/skills/integrate/SKILL.md).
- [Maintain documentation](.agents/skills/document/SKILL.md) or [prepare a release](.agents/skills/release/SKILL.md).

## Always preserve

- Follow [Rust standards](docs/engineering/rust-standards.md) and the [verification policy](docs/engineering/testing-and-performance.md).
- Keep decisions in core with tests and Document as the only project writer. Apply [compatibility rules](docs/legacy.md) once at import.
- Read [CAM contracts](docs/architecture/cam.md) before touching generation. Preserve independent final-text checks, immutable TX-35 inputs and explained, intentional golden changes only.
- Keep upstream attribution and licensing. Never represent simulation as machine validation.
