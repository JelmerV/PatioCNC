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

## Delivered Stacked PRs

| Order | PR | Branch | Base | Measured SHA | Scope |
|---|---|---|---|---|---|
| 1 | #220 | `ai/verification-boundaries-9a-neutral-inputs` | `main` (`4672184`) | `53a727070f4249c7f730767a53c5e7757b7c71a0` | Ext 9a: neutral reader inputs (`ReplayContext`, `Translator`, read-side `TextSummary`), `ON_CIRCLE` neutral ownership, `ToolRole` / `MotionEnv` decoupling, independent parser/replay/dwell/custom-post equivalence tests. |
| 2 | #221 | `ai/verification-boundaries-9b-neutral-ir` | #220 (`53a7270`) | `015d20309bb4ce6cca84a9e89b25a181085e6499` | Ext 9b (1/3): zero-dependency `crates/patio-verify` crate with neutral types & IR (`units`, `role`, `moves`, `motion`, `program`, `text`) and transparent `patiocnc-core` re-exports. |
| 3 | #222 | `ai/verification-boundaries-9b-extract-readers` | #221 (`015d203`) | `712146fe6b52105e415da96d47d1ea45f665e513` | Ext 9b (2/3): mechanical move of `verify` (+ tests), `crosscheck`, context-based `replay`, and read-side `summary` into `crates/patio-verify`; thin localized core facades; `patio-i18n` & `tests/i18n.rs` scan update (zero locale diff). |
| 4 | #223 | `ai/verification-boundaries-9b-graph-guards` | #222 (`712146f`) | `19c0709185467984cb262d1cb52f516e151a8a60` | Ext 9b (3/3): expand `patio-verify` `compile_fail,E0432` doctests (5 forbidden targets), scan all of `crates/patio-verify/src` + `CORE_FACADES` in `tests/independence.rs`, and enforce `cargo metadata` transitive/normal/build/dev graph boundaries with negative tests. Review fixes before merge (`204049d`, merged head `130da10`) replaced the resolve walk with `tests/dependency_boundary.rs` on `cargo metadata --no-deps` (works offline on a fresh `CARGO_HOME`), added `#[path]`/`include!` and build-script guards, and dropped the redundant `ProjectData` doctest (4 remain). |
| 5 | #225 | `ai/verification-boundaries-9c-measure-and-docs` | #223 (`19c0709`), main merged in | `a385518` | Ext 9c: post-extraction build/dependency measurements, objective evaluation of pure-geometry crate extraction, and architecture doc updates (`README.md`, `cam.md`, `modules.md`, devlog). |
| 6 | #228 | `ai/verification-boundaries-9c-followups` | #225 | (this PR) | Review follow-ups: the source lint also catches `super::` paths into `toolpath` or `post` from the top-level facades; `tests/dependency_boundary.rs` fails closed when `patio-verify`'s `dependencies` or `targets` list is missing; and doc precision (`clip` also uses `rayon`; `post/describe.rs` production edges). The other planned items (`motion`/`role` facades, normal-edge and malformed-metadata checks, renamed/dev/target dependency fixtures) were already on main through #223's review fixes. |

Merged heads: #220 `cfd387b`, #221 `cf1be91`, #222 `335257f`, #223 `130da10`. The measurements below were taken on the pre-review candidate `19c0709`; the review fixes changed small parts of the readers, their facades, tests and docs, but no manifest or the dependency graph.

## Before vs After Build and Dependency Metrics (Ext 9c)

Same host and toolchain (`Linux 6.18.65 x86_64`, 4 CPUs, `rustc 1.100.0`, `cargo 1.100.0`, `cargo-nextest 0.9.154`), measured on idle machine at baseline `4672184` vs post-extraction `19c0709`:

| Metric | Baseline (`4672184`) | After Ext 9b (`19c0709`) | Delta |
|---|---|---|---|
| Workspace members | 2 (`patiocnc-core`, `patiocnc-gui`) | 3 (`patio-verify`, `patiocnc-core`, `patiocnc-gui`) | +1 local leaf crate |
| Total resolved packages (`cargo metadata --locked --offline`) | 490 | 491 | +1 local crate, **0 external crates** |
| Transitive closure: `patio-verify` | — | **0 packages** | zero external or workspace deps |
| Transitive closure: `patiocnc-core` | 161 packages | 162 packages | +1 (`patio-verify`) |
| Transitive closure: `patiocnc-gui` | 489 packages | 490 packages | +1 (`patio-verify`) |
| Clean `cargo test --workspace --locked --no-run` | `547.90s` | `534.45s` | `-13.45s` (`-2.5%`) |
| No-op `cargo check --workspace --locked` | `0.54s` | `0.42s` | `-0.12s` |
| No-op `cargo clippy --workspace --all-targets --locked -- -D warnings` | `0.62s` | `0.56s` | `-0.06s` |
| Edit `verify.rs` → focused check (`-p patio-verify` vs baseline workspace check) | `5.82s` | `0.39s` (workspace: `5.35s`) | **`-93%`** focused (`-8%` workspace) |
| Edit `verify.rs` → focused test (`-p patio-verify verify::` vs `--lib verify::`) | `11.28s` | `1.04s` | **`-91%`** |
| Edit `replay.rs` → focused check (`-p patio-verify` vs baseline workspace check) | `5.85s` | `0.29s` (workspace: `5.10s`) | **`-95%`** focused (`-13%` workspace) |
| Edit `replay.rs` → focused test (`-p patio-verify replay::` vs `--lib replay::`) | `12.36s` | `0.72s` | **`-94%`** |
| Edit `src/clip.rs` → `cargo check --workspace` / `cargo test --lib clip::` | `5.65s` / `26.45s` | `5.21s` / `26.11s` | within noise (`-7.8%` / `-1.3%`) |
| Edit `src/post/engine.rs` → `cargo check --workspace` | `5.61s` | `5.19s` | within noise |
| Edit `src/toolpath/mod.rs` → `cargo check --workspace` | `5.61s` | `6.02s` | within noise |
| Edit `src/model.rs` → `cargo check --workspace` | `5.66s` | `5.53s` | within noise |

## Runtime, Sandbox, CLI, and Packaging Checks (`19c0709`)

- **Standalone `patio-verify`**: `cargo test --locked -p patio-verify --all-targets` passes 65/65 unit tests in `0.11s`; `cargo test --locked -p patio-verify --doc` passes 5/5 `compile_fail,E0432` doctests (`patiocnc_core::toolpath`, `patiocnc_core::post`, `patiocnc_core::ProjectData`, `rhai`, `i_overlay`) in `0.10s`.
- **Rhai sandbox & post authoring**: `cargo test --locked --lib post::` passes 79/79 tests (`0.28s` run); `patio-gcode --check-post` exits 0 on `builtin:grbl`, `builtin:marlin`, and `examples/machines/tx35`.
- **Cold vs warm CLI generation**: `PATIOCNC_NO_CACHE=1` vs warm `patio-gcode` produces byte-identical `.nc` output on `outside_holes` (`13,162` B), `two_ops_toolchange` (`9,099` B), and `tx35_two_tools` (`5,871` B), matching PR #220 baseline byte-for-byte; zero golden or locale drift across all PRs.
- **Platform and packaging CI**: `windows-latest` build & smoke green on #220–#223; offline Flatpak `package` job ran and passed on #221 (`Cargo.toml`/`Cargo.lock` change) with zero changes needed to `packaging/cargo-sources.json` because `patio-verify` adds zero external crates.
- **Module graph (`scripts/modgraph.py` on `19c0709`)**: production graph has 82 core modules / 449 edges (SCC 48); the implementations of `verify`, `crosscheck`, `replay`, `moves`, `motion`, `role::ToolRole`, `program`, and read-side `summary` now sit completely outside `patiocnc-core`'s SCC inside the zero-dependency leaf crate `patio-verify`, with only thin re-exports/adapters remaining in `src/`.

## Objective Evaluation of Further Crate Splits (Ext 9c)

Evaluated against `docs/plans/editing.md` Phase 9c and `docs/plans/structure.md#s4--crates-for-build-speed-l-evidence-first` (require a concrete, measured benefit — proposed ≥ 25% edit-loop reduction — and zero dependency cycles; no speculative decomposition):

### Pure geometry (`clip`, `arcs`, `nest`, `rest`) — **Defer until after R2.2**

Measured production edges (`scripts/modgraph.py` on `19c0709`):
- Acyclic pure-geometry subset: `clip` → (external `i_overlay`, `rayon`), `arcs` → `crosscheck::ON_CIRCLE` (now `patio_verify::crosscheck::ON_CIRCLE`), `nest` → `clip`, `rest` → `clip`.
- Coupled geometry modules that **cannot** join without creating a cycle: `trim` → `model`, `shapes`; `cleanup` → `ids`, `model`, `shapes`; `fit_joints` → `model`, `shapes`, `ids`, `i18n`, `fingerprint`.

Why extraction is **not justified now**:
1. **Test execution dominates `clip::` wall time**: `cargo test --locked --lib clip::` takes `26.11s` after a `src/clip.rs` edit, of which **`15.18s` (58%)** is executing the 10 `clip::tests` themselves (warm run) and `10.93s` is incremental `patiocnc-core` compile/link. Even a zero-overhead `patio-geom` crate would only cut `clip::` to ~`17s`, while workspace `cargo check` (`5.21s`) would still rebuild `patiocnc-core` and `patiocnc-gui`.
2. **No safety boundary gain**: unlike `patio-verify` (where compile-time isolation prevents verification from sharing generator/post code), geometry is used directly by both drawing tools and toolpath strategies — splitting it enforces no safety invariant.
3. **Domain fragmentation before R2.2**: extracting `{clip, arcs, nest, rest}` now would split geometry across crates (`patio-geom` vs `src/{trim,cleanup,shapes}`), duplicate `i_overlay`/`rayon` boundary glue, and churn right before R2.2 introduces native curve/geometry types (`docs/plans/structure.md` S4 explicitly sequences geometry extraction *after R2.2*).

### Optional follow-up splits (recorded separately; not started)

- **`patio-geom` (after R2.2)**: revisit once R2.2 settles native curves/geometry types and if `trim`/`cleanup` can consume neutral geometry primitives without `model` cycles; re-measure `cargo test -p patio-geom` against the S4 ≥ 25% loop threshold.
- **`patio-post` (after R4.1 / post-engine settling)**: possible once `post/engine.rs` diagnostics and `Caps`/`Post` interfaces settle; note `post/check.rs` (`machines`, `model`) and `post/describe.rs` (`i18n`, `model`, `program`, `toolpath` in production; `pieces` and `split` in tests) would first need decoupling from the pure renderer.
- **`patio-model` (last, if ever)**: everything depends on `model` (fan-in 56 in production), so extracting it yields minimal incremental speedup for downstream edits and should wait until other boundaries prove worthwhile.

