# Independent verifier crate (`crates/patio-verify/`)

The neutral side of the [independence rule](../../docs/architecture/cam.md): plain data that both the generator and the readers of the
final text use (the IR `program`, `moves`, `role`, `motion` timing, `units`), the readers of the final text themselves (`verify`, `crosscheck`,
`replay`, the text side of `summary`) and the `Translator` they word their messages with (English by default).

- **No dependencies.** Not on `patiocnc-core`, not on any external crate: the generator cannot leak into what checks it. Core depends
  on this crate, never the other way; core keeps its old paths as re-exports (`patiocnc_core::program`, `::moves`, `::motion`, ...).
- What needs the project (`impl Machine { rates, motion }`, `replay::context_from_project`, the app's translator `CoreI18n` and the
  constructors that use it) stays in core's facades.
- Its tests run with the core suite (`cargo test --lib`, `cargo test --doc`); follow the [Rust standards](../../docs/engineering/rust-standards.md).
