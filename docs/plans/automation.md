# Automation after the shared command API

Wait for [R3.2](editing.md), [R4 diagnostics](cam.md) and stable model contracts. No agent runtime is required.

Expose the same reliable CAD/CAM functionality to GUI, CLI and automation consumers through a headless core application API. Require [R2.3 typed settings](model.md#r23-settings-and-resolved-operations), [R3.2 command/query/job contracts](editing.md#r32--shared-application-api-new-integration-contract) and [R4 stable diagnostics/export pipeline](cam.md#r41--structured-diagnostics-and-cancellation) for the interfaces being exposed. Reuse existing `patio-gcode`, application actions, post checking and the [extension proof](editing.md#phase-10--prove-extension-ergonomics-m) (editing phase 10). No network service, remote machine control, runtime native plugins, Python ABI or MCP server required in the first delivery.

## R6.0 — Consumer workflows and contract design

Inventory current CLI flags, exit statuses, stderr/stdout, project format, existing `--check-post` and native smoke tests. Define use cases: inspect project, list geometry/operations/tools, validate, apply a deterministic batch of supported design/CAM edits, save project, generate/verify/export with existing machine snapshot, retrieve diagnostics and results. Choose a minimal versioned JSON protocol for structured input/output while preserving existing CLI defaults and human-readable text. Document schema/version, units/frames, ID references, defaults, invalid input handling, output ordering, determinism and compatibility policy. No duplicated validation or generation logic; adapters invoke R3 commands and R4 pipeline. Avoid raw mutation access to ProjectData or arbitrary untrusted code execution.

## R6.1 — Headless command/query API and CLI pilot

Add narrow CLI subcommands or a dedicated binary only after evaluating compatibility with existing flags. Illustrative interface (not a fixed command name): `inspect`, `validate`, `apply --commands file.json`, `generate --json`, `export`. Keep old invocation working. `apply` executes batch atomically by default through Document transactions; on error no project is overwritten, no partial write unless explicitly specified and safe. Inputs can use stable IDs or documented selectors resolved unambiguously; reject ambiguous refs. Output JSON contains protocol version, request outcome, revision, IDs, structured errors/warnings and requested output paths. Separate machine-readable stdout from logs/progress stderr; stable nonzero exit codes for invalid input, generation/verification failure and cancellation (document exact mapping before publication). Never report success for missing or unverified output. Use existing atomic writes, safe paths and overwrite policy; no hidden external network calls. Exports must use a current snapshot, preserve source maps and native line endings and require existing safety checks. CLI parity tests compare text and semantics to GUI for the same project/command sequence.

## R6.2 — Reproducible automation scenarios

Implement representative end-to-end fixtures: create simple shapes -> assign profile/pocket -> choose existing tool/machine -> generate -> export; edit existing project with stable references -> validate -> regenerate; reject malformed geometry, ambiguous IDs, missing tool, unsupported post, cancellation, stale snapshot. Include multiple operations, Parts/arrays/layer membership, inlay/split export where supported, and non-ASCII names. Tests compare golden output and GUI/headless semantics, JSON schema stability, error codes, file atomicity and machine snapshot portability. Use sample projects and commands as executable docs; no large new fixture duplicates. Add CLI integration tests under existing `tests/cli.rs` or split if needed. Keep binary/script examples platform-neutral or provide platform-specific variants.

## R6.3 — Extension ergonomics and optional adapters

Prove one new drawing tool/importer or strategy through existing registry and command contracts, coordinated with editing phase 10. Document required interfaces, setting metadata, tests, cancellation, error reporting, dependency rules and registration. Do not ship an unnecessary new operation solely for proof if a realistic existing extension can serve as test. Evaluate external adapters after the JSON CLI is stable: Python wrapper can invoke CLI first; MCP could expose typed commands/queries if there is a concrete client need. If pursued in separate gated phase, specify explicit capabilities, local file access, user authorization, path confinement, output validation, resource limits and no automatic machine execution. Avoid native plugin ABI instability and arbitrary script privileges; existing Rhai post sandbox remains unchanged. No general plugin manager, remote daemon or protocol duplication without maintainer approval. Write a decision note identifying what is intentionally deferred and why.

## Roadmap and gates

| Phase | Gate |
|---|---|
| R6.0 | Reviewed use cases and versioned CLI/API contract; old CLI compatibility fixtures |
| R6.1a | Read-only inspect/validate pilot, JSON output and stable failures |
| R6.1b | Atomic batch edits and verified generate/export through shared API |
| R6.2 | End-to-end GUI/CLI equivalence; negative cases; native smoke |
| R6.3 | Extension proof and documented adapter decision; optional adapters separate |
| closeout | Full program gate, reproducible examples and user documentation |

Use contract freeze before concurrent consumer work; CLI adapter and scenario tests can then proceed on disjoint files. Preserve existing CLI names/flags unless explicit versioning or rebrand decision authorizes change. No external consumer can bypass machine/post verification. No machine-control features. Measure CLI latency/output volume and avoid expensive repeated generation in queries. A stable programmable core is the goal; MCP/Python integration is optional evidence-driven follow-on, not a mandatory deliverable.
