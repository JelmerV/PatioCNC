# PatioCNC roadmap

Protect project data and machine-safe output while making editing, generation and verification easier to extend. See [current architecture](docs/architecture/README.md) and [contributor workflow](AGENTS.md).

## Next change

**Ext 4a, the tool host and common dialog shell** (port Combine, Align, Clean up and Corners) follows Ext 3, which landed the typed settings fields, the shape tool registry and the shared tool window with Offset as the pilot ([status](docs/plans/editing.md#phase-3--shared-settings-and-tool-registry-pilot-m)). See [phase 4](docs/plans/editing.md#phase-4--tool-host-canvas-tools-overlays-l) and its [ownership and acceptance row](docs/plans/model.md#owners-and-order). Ext 7d (operation card forms) can reuse the renderer once Ext 7a–7c are in.

## Coordinated work

- [Editing and extension points](docs/plans/editing.md) follow ObjectId. Introduce reversible edits before replacing snapshots, then expose shared commands. The model plan owns typed settings and persistence.
- [CAM and geometry](docs/plans/cam.md) builds on V-carve optimization and stabilization (#95), the V-carve clamp and collision refusals (#102) and explicit computational inputs with the staged pipeline (#98). Coordinate diagnostics and cancellation with settings. Bore (helical boring, with the generator's first native arcs) is implemented; its air and scrap check with the maintainer is still owed, and the native arc pilot can reuse its arc output.
- [Reliability](docs/plans/reliability.md) builds on the R5 workload benchmarks and property and hostile-input tests (#96). Measure before optimizing. Independent fixtures can proceed without touching shared contracts.
- [Automation](docs/plans/automation.md) waits for commands, revision checks and structured diagnostics. External adapters remain optional.
- [Code structure](docs/plans/structure.md): move tests out of large files any time; split and regroup modules one file or folder per PR, at the points the plan names. No behaviour change.

## Product and distribution

[Hardware checks, release follow-ups and deferred ideas](docs/plans/product.md) include outstanding dry-run safety work. [Workspace changes](docs/plans/workspace.md) are a proposal pending approval. Publication, signing and hardware claims require maintainer evidence.

R0 engineering foundations, R1 structural work and the rebrand are integrated. See [history](docs/README.md) for prior specifications. Branches, PRs and CI show execution state.
