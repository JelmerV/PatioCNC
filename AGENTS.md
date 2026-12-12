# PatioCNC contributor guide

PatioCNC is a Rust desktop 2.5D CAM application. Start at the [documentation map](docs/README.md) and load only the domain you are changing. The [roadmap](ROADMAP.md) links durable plans. Git records completed work.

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
