# Session 3B — Independent Verification Architecture (Ext 9a, 9b, 9c)

Base: `46721843b3b81197699016c2252641dfb411527f` (`origin/main`).
Branch prefix: `ai/verification-boundaries-`.
Concurrent open PR at start: `#219` (`ai/workspace-editor-frame`, owns `gui/src/`, `locales/`, `docs/features/interface.md`, `docs/testing.md`, `scripts/shot-sweep.py`, `docs/devlog/sprint-workspace-editor/`). Overlap: none.

## Dependency Map (Ext 9a)

Production module edges measured on `4672184` (`python3 -I scripts/modgraph.py .`):

| Module | Production edges on `4672184` | Coupling that blocks crate extraction | Neutral boundary (9a adds the neutral types and `ON_CIRCLE`; moves into `patio-verify` are planned for 9b) |
|---|---|---|---|
| `verify` | `i18n` | `tr` / `tr_f` / `tr_n` for hazard and ATC failure text | `Translator` trait + `English` default in `patio-verify`; core passes `CoreI18n` |
| `crosscheck` | `arcs`, `i18n`, `program`, `verify` | `arcs::ON_CIRCLE` (`0.005` mm) and `i18n` | `ON_CIRCLE` constant owned neutrally (`arcs::ON_CIRCLE` re-exports it); `Translator` trait |
| `program` | `model` | `model::Units` only | `Units` moved into neutral crate, re-exported from `model` and crate root |
| `moves` | `role` | `role::ToolRole` only | `ToolRole` moved into neutral crate, re-exported from `role` |
| `role` | `model`, `opkind` | `ToolRole::tool_id(&OpParams)` and `ToolRoles::of(&OpParams)` | `ToolRole` (1-byte enum, `ALL`, `index`) stays neutral; `ToolRoles` stays in core |
| `motion` | `model`, `moves` | `impl Machine::{rates, motion}` and `Motion: serde::Serialize` (only `toolpath::input::MotionEnv`) | `Motion`, `Rates`, `DEFAULT_JUNCTION`, `cap_speed`, `retime`, `retime_until` move neutral; `impl Machine` and `MotionEnv` custom serializer stay in core |
| `replay` | `model`, `motion`, `moves`, `role` | `ProjectData`, `Stock`, `Machine`, `ProjectData::dwell_p_seconds()`, `OpParams::roles()` | Neutral `ReplayContext` (`StockFrame`, `OpTools`, `Dwell`, `rapid`, `tsc`, `rates`, `motion`); `replay_with_context` runs independently; core `replay(&[String], &ProjectData)` adapts `ProjectData` |
| `summary` | `expand`, `i18n`, `model`, `opkind`, `post`, `program`, `role`, `toolpath` | Text parser coupled to `post::stop_message`; project description and header insertion need `ProjectData`, `Output`, `expand`, `i18n`, `post` | Pure read-side G-code inspection (`TextSummary`, `inspect_text_until`, `strip_number`, `stock_comment_at`, `stop_message`, `duration`) extracted neutrally; core `summary::describe` and `add_header` consume it |

## Baseline Build and Dependency Metrics (`4672184`)

Host: Linux `6.18.65` x86_64, 4 CPUs, `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`, `cargo-nextest 0.9.154`.

- Workspace members: 2 (`patiocnc-core`, `patiocnc-gui`)
- Total resolved packages (`cargo metadata --locked --offline`): 490 (`patiocnc-core`: 161, `patiocnc-gui`: 489)
- Clean `cargo test --workspace --locked --no-run`: `547.90s`
- No-op `cargo check --workspace --locked`: `0.54s`
- No-op `cargo clippy --workspace --all-targets --locked -- -D warnings`: `0.62s`
- Incremental after comment edit:
  - `src/verify.rs`: `cargo check` `5.82s`, `cargo test --lib verify::` `11.28s`
  - `src/replay.rs`: `cargo check` `5.85s`, `cargo test --lib replay::` `12.36s`
  - `src/clip.rs`: `cargo check` `5.65s`, `cargo test --lib clip::` `26.45s`
  - `src/post/engine.rs`: `cargo check` `5.61s`
  - `src/toolpath/mod.rs`: `cargo check` `5.61s`
  - `src/model.rs`: `cargo check` `5.66s`

## Stacked PR Plan

1. `ai/verification-boundaries-9a-neutral-inputs` (base: `main`) — Ext 9a: neutral reader inputs (`ReplayContext`, `Translator`, read-side `TextSummary`), `MotionEnv` serde decoupling, and independent parser/replay/dwell/custom-post equivalence tests.
2. `ai/verification-boundaries-9b-neutral-ir` (base: PR 1) — Ext 9b part 1: create zero-dependency `crates/patio-verify` with neutral types and IR (`units`, `role`, `moves`, `motion`, `program`, `text`) and core facade re-exports.
3. `ai/verification-boundaries-9b-extract-readers` (base: PR 2) — Ext 9b part 2: move `verify`, `crosscheck`, `replay`, and read-side `summary` into `crates/patio-verify`, preserving localized core facades and zero locale diff.
4. `ai/verification-boundaries-9b-graph-guards` (base: PR 3) — Ext 9b part 3: enforce `cargo metadata` transitive dependency rules, compile-time checks, and negative tests in `tests/independence.rs`.
5. `ai/verification-boundaries-9c-measure-and-docs` (base: PR 4) — Ext 9c: post-extraction clean/incremental build and `bench_baseline` measurements, objective evaluation of pure-geometry crate extraction, and architecture doc updates.
