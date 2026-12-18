# Independent verifier crate (`crates/patio-verify/`)

The neutral side of the [independence rule](../../docs/architecture/cam.md): plain data that both the generator and the readers of the
final text use (the IR `program`, `moves`, `role`, `motion` timing, `units`) and the `Translator` the readers word their messages with.

- **No dependencies.** Not on `patiocnc-core`, not on any external crate: the generator cannot leak into what checks it. Core depends
  on this crate, never the other way; core keeps its old paths as re-exports (`patiocnc_core::program`, `::moves`, `::motion`, ...).
- What needs the project (`impl Machine { rates, motion }`, the app's translator `CoreI18n`) stays in core.
- Its tests run with the core suite (`cargo test --lib`, `cargo test --doc`); follow the [Rust standards](../../docs/engineering/rust-standards.md).
