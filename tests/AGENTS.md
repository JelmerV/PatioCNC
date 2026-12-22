# Tests (`tests/`)

All files here are modules of one `integration` binary (`Cargo.toml` sets `autotests = false`). See [testing](../docs/testing.md) for what each suite covers.

- A new `tests/foo.rs` needs `mod foo;` in `main.rs` (sorted); run it with `cargo test --test integration foo::`. A test that changes process-wide state gets its own `[[test]]` and an entry in `STANDALONE` in `test_registration.rs`.
- `data/` and `golden/` are snapshots: regenerate them only for an intended output change (`UPDATE_SNAPSHOTS=1` for `data/`, `UPDATE_GOLDEN=1` for `golden/`) and explain every changed line in the commit ([golden policy](../docs/engineering/testing-and-performance.md#2-golden-and-immutable-reference-policy)).
- Never edit `data/tx35/` or `fixtures/` inputs: they are reference files (CRLF kept). Add a new fixture instead, with a README row.
- `arch_*.rs` pin current behaviour for the plans; re-pinning one needs a recorded decision in the [model plan](../docs/plans/model.md#maintainer-decisions).
- Ignored stress and benchmark suites run only in release and only when the change is about them ([development loop](../docs/engineering/development.md#the-agent-loop)).
