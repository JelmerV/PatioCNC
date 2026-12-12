# PatioCNC contributor guide

PatioCNC is a Rust desktop 2.5D CAM application: the core crate (`src/`, CLI `patio-gcode`) and the egui app (`gui/`, binary `patiocnc`). Start at the [documentation map](docs/README.md) and load only the domain you are changing. The [roadmap](ROADMAP.md) links durable plans. Git records completed work.

## Commands

Run from the repository root, without `-p patiocnc-core`. Details, timings and worktree rules: [development loop](docs/engineering/development.md).

```bash
bash scripts/agent-setup.sh                     # once per environment (Linux): system libraries, nextest, a warm build
cargo check                                     # while editing: the narrowest command that covers the change
cargo test --lib <filter>                       #   core unit tests
cargo test --test integration <file>::          #   one file of tests/, e.g. cli:: or golden::
cargo test -p patiocnc-gui <filter>             #   GUI tests, only when gui/ changed
cargo fmt --all -- --check                      # full gate, once, on the exact commit you report:
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo nextest run --locked --workspace --no-fail-fast
cargo test --locked --workspace --no-fail-fast
```

- A new `tests/foo.rs` needs `mod foo;` in `tests/main.rs` (sorted), or `test_registration::` fails.
- Golden files change only on purpose: regenerate with `UPDATE_SNAPSHOTS=1`, read `git diff tests/data tests/golden` line by line and give the reason for every changed snapshot in the commit message.
- Never edit `tests/data/tx35/`: those are reference inputs.
- Report what you ran, on which commit, and what you skipped.

## Choose a workflow

Open the linked SKILL.md directly if your tool does not discover repository skills.

- [Plan](.agents/skills/plan/SKILL.md) a complex or multi-PR change. Small fixes can go straight to [implementation and testing](.agents/skills/implement/SKILL.md).
- [Review independently](.agents/skills/review/SKILL.md) or [integrate a PR](.agents/skills/integrate/SKILL.md).
- [Maintain documentation](.agents/skills/document/SKILL.md) or [prepare a release](.agents/skills/release/SKILL.md).

## Always preserve

- Follow [Rust standards](docs/engineering/rust-standards.md), the [development loop](docs/engineering/development.md) and [verification policy](docs/engineering/testing-and-performance.md).
- Keep decisions in core with tests and Document as the only project writer. Apply [compatibility rules](docs/legacy.md) once at import.
- Read [CAM contracts](docs/architecture/cam.md) and [test guidance](docs/testing.md) before touching generation. Preserve independent final-text checks, immutable TX-35 inputs and explained, intentional golden changes only.
- Keep upstream attribution and licensing. Never represent simulation as machine validation.
