# Performance and reliability

The R5 performance work (#96) established [measurements](../reference/benchmarks/README.md), workload harnesses and initial deterministic properties. Extend tests/r5_properties.rs and examples/bench_r5.rs. Do not repeat completed optimizations without new profiles. Treat budgets as proposals. Cover deep narrow V-carves and distinguish planner cost from simulation cost.

## R5.0 — Benchmark budgets and measurement

Refresh the R0 [benchmark baseline](../reference/benchmarks/README.md) after each major architecture boundary. Use same fixture hashes, toolchain, hardware, profile, thread count and warm/cold cache state; repeat 5+ times when affordable and compare median plus spread. Measure cold/warm generation, per-stage latency, cancellation p50/p95, peak RSS, cache bytes/hits, GUI frame p95, selection/transform/import times, move count and output size. Proposed targets for agreed representative hardware: normal 5k/10k-shape interactive viewport at 60 FPS (p95 frame <=16.7 ms in defined scenario), cooperative cancel p95 <=100 ms for interruptible workloads, zero expensive geometry recomputes for unchanged inputs, only affected prepare keys invalidated after isolated edit, no unexplained output changes. These are aspirations pending baseline; document uninterruptible library work and fixture-specific limits. For performance PRs propose <=10% median runtime and <=10% peak memory regression budgets on stable dedicated hardware, with repeated confirmation if noise overlaps; require explicit review for larger tradeoffs. Hosted CI reports trends rather than failing on noisy absolute times until stable measurement evidence. Record baseline and candidate JSON artifacts; report measured impact, not guessed speedups.

## R5.1 — Profiling-driven optimization lanes

Profile using existing tools/harness or platform profilers; choose top bottlenecks with evidence. Lane A: geometry iteration and allocation (e.g. `LoopData::path()` allocates; add borrowed iterator for read-only consumers, preserve path ordering and integer precision). Lane B: GUI draw/hit testing and spatial indexing only if measured; maintain cache invalidation for geometry, zoom, theme, selection and hidden state; preserve exact hit ordering/tolerance and edit behavior. Lane C: CAM preparation/planning and cache memory, avoid unnecessary clones/scratch allocation, benchmark parallel overhead and avoid nested thread oversubscription. Lane D: document history memory with the [editing plan](editing.md#memory-and-timing), large assets shared safely, bounded journal and scratch state. No simultaneous shared-type changes; each optimization has focused benchmark, regression tests and independent PR. Keep compact `Seg`/`Item` layouts unless evidence supports change. Do not conflate reducing machine cycle time with Rust calculation speed; intentional path ordering or geometry algorithm changes go to a feature spec with separate golden review.

## R5.2 — Property and hostile-input coverage

Extend existing random/hostile suites rather than replace them. Use deterministic seeds, bounded cases, reproducible failure artifacts and shrinking when available; consider a property testing dependency only with clear benefit. Properties: integer geometry Boolean identities within documented tolerance; valid transform round trips and mirror winding/start/tab semantics; translation/rotation invariants for appropriate unclipped shapes; no non-finite emitted coordinates/feeds; no unsupported or invalid parameters silently becoming cuts; step depth and modeled clearance constraints; cached/uncached equivalence and stable keys under irrelevant edits; all typed edit inverses and atomic rollback; project/preset/machine package round trips; bounded parse/expansion/geometry budgets; cancellation cannot export incomplete output. Test actual G-code with independent replay and analytical fixtures. Avoid properties that assume exact equality for floating-point or geometry approximations; specify tolerance, degeneracies and applicability. Fuzz parsers and state transitions with limits; minimize reproductions, store small regression fixtures, never commit sensitive user projects.

## R5.3 — Operational robustness and diagnostics

Audit failed/stale background jobs, UI wakeups, unexpected worker panic/disconnect, file/permission failure and atomic persistence/backup recovery. Reuse Jobs and existing recovery mechanisms. Distinguish cancellation, user errors and internal faults; avoid silent failures or stale output. Test cancellation storms, load different project during generation, rapid consecutive edits, cache eviction, deterministic worker completion and stale export refusal. Document supported resource limits and failure messages. Verify post sandbox limits and dependency review with existing policies; do not loosen restrictions. Add a small regression for every reproducible fault and isolate behavior fixes.

## R5.4 — Continuous quality gates

Keep cheap focused tests and Clippy on normal PRs, full current CI at integration; schedule/dispatch heavy fuzz/benchmarks using existing workflow conventions. Add machine-readable results and compare fixed fixture hashes. Reproduce seed failures with the commands in `.github/ci/README.md`. Benchmark noise must not cause flaky required checks; first advisory reports, then enforce agreed stable budgets on a suitable runner. Maintain a published performance/robustness baseline report and clear instructions to reproduce. No unapproved requirement for a new paid runner.

| Phase | Gate |
|---|---|
| R5.0 | Repeatable baseline, explicit hardware/fixture thresholds |
| R5.1 | Each lane demonstrates measured improvement and equivalent behavior |
| R5.2 | Deterministic property/hostile tests and failure reproduction |
| R5.3 | Job/persistence failure tests and no stale export |
| R5.4 | Continuous reports, reviewed budgets and complete program gate |

R5 can prepare fixtures/property tests early; profiling must be tied to the actual optimized revision. Reject optimizations with complexity cost and no reproducible benefit. Report tradeoffs and platform limitations, especially RSS and GUI timing differences. Preserve independent verifier, locked dependencies, goldens and native smoke tests.
