# Core crate (`src/`)

Everything that decides something lives here, with a test; the GUI only draws and calls in. For generation code, also read [src/toolpath/AGENTS.md](toolpath/AGENTS.md).

- **Find the module** in the [module map](../docs/architecture/modules.md), then read its `//!` doc comment. Read [document and geometry](../docs/architecture/document.md) before changing `model`, `ids`, `document`, `history`, `expand`, `parts` or `selection`.
- **`Document` is the only project writer** (`tests/document_lint.rs` enforces it). No `&mut ProjectData` outside it.
- **Compatibility happens once, at import** ([policy](../docs/legacy.md)): `legacy.rs` and the loader in `persistence/` (older project shapes in `persistence::compat`). Each rule is marked `compat(<id>)` with its row in `docs/legacy.md` (`tests/legacy_markers.rs`). Nothing writes an old format. No rules for older PatioCNC files, only for PutiaCNC ones.
- **`verify`, `replay`, `crosscheck` and `moves` never import `toolpath` or `post`** (`tests/independence.rs`). The readers live in `crates/patio-verify`; their core facades follow the same rule. Read the final text instead.
- No new production `.unwrap()`/`.expect()`, lint allows or dependencies without the [Rust standards](../docs/engineering/rust-standards.md).

**Plans.** Model, ids, settings and persistence: [model plan](../docs/plans/model.md) (persistence slices in [persistence.md](../docs/plans/persistence.md)), starting at the section the [roadmap](../ROADMAP.md) names, then that step's row in "Owners and order" for files, dependencies and acceptance. Typed edits, history, registries and commands: [editing plan](../docs/plans/editing.md), only the phase you are doing.

**Focused checks.** `cargo test --lib <module>`, then the matching `tests/` file (`cargo test --test integration <file>::`): `arch_ids`, `arch_history`, `arch_settings`, `arch_persistence`, `parts`, `shared_geometry`, `history_fields`, `ids`, `legacy_names`, `legacy_markers`. Changes to model, ids, document, history or persistence need the full gate ([verification matrix](../docs/engineering/testing-and-performance.md#verification-matrix)).
