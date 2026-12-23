# Toolpath generation (`src/toolpath/`)

Output reaches a real machine. Read [CAM and machine safety](../../docs/architecture/cam.md) first: its code layout, cache contracts and V-carve boundaries apply to every change here. The post engine (`src/post/`), the IR (`crates/patio-verify/src/program.rs`, re-exported as `program`) and the independent readers (`verify`, `replay`, `crosscheck`) follow the same page.

- A strategy reads only its `OpInput` (`toolpath::tests::strategies_read_only_their_resolved_inputs`); `prepare` never reads `PlanEnv`. A new input must reach the cache keys in `cache.rs`. A new or migrated strategy implements `TypedStrategy` (see `strategy/drill.rs`), not `Strategy`.
- Fail closed: refuse invalid geometry, settings or posts with a note; never substitute a default cut. Simulation and a successful readback are not machine validation.
- Golden outputs are byte-identical for structural changes. An intended output change is explained line by line in the commit ([golden policy](../../docs/engineering/testing-and-performance.md#2-golden-and-immutable-reference-policy)). Never edit `tests/data/tx35/`.

**Plans.** The [CAM plan](../../docs/plans/cam.md) is long: read its opening paragraphs (before R4.0) for the map, then only the section you are doing (R4.x restructuring, A1 analytical tests, Bore, CV1–CV4 curves) and the [verification-matrix](../../docs/plans/cam.md#verification-matrix) rows that list that section.

**Focused checks.** `cargo test --lib toolpath`, `cargo test --test integration golden::`, plus the file for the strategy (`vcarve_optimization::`, `vcarve_flat::`, `cache::`, `replay::`, `tx35::`, …). Compare cold, warm and `PATIOCNC_NO_CACHE=1` output, and run `patio-gcode` on a real project ([testing like the end user](../../docs/engineering/development.md#testing-like-the-end-user)). Any change here needs the full gate ([verification matrix](../../docs/engineering/testing-and-performance.md#verification-matrix)).
