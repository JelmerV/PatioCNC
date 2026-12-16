# PatioCNC roadmap

Protect project data and machine-safe output while making editing, generation and verification easier to extend. See [current architecture](docs/architecture/README.md) and [contributor workflow](AGENTS.md).

## Next change

**Ext 4d, overlays** introduces the overlay registry and moves the loose ends into it (clamp hits, check markers, simplify dots and the other overlays), keeping the explicit paint order and the caches, then removes the old duplicate dispatch paths ([status](docs/plans/editing.md#phase-4--tool-host-canvas-tools-overlays-l)). Ext 4c put every canvas tool, and tab placement and point editing as sessions, in the registry `gui/src/canvas/tools/`. Ext 4b put Nest, Finger joint and Box in the tool host and made the windows that stay (Tile Fill, Array, Surface, Relief) registered adapters; Array and Tile Fill wait for canvas tools to pick in the drawing. See its [ownership and acceptance row](docs/plans/model.md#owners-and-order). Ext 7d (operation card forms) can reuse the renderer once Ext 7a–7c are in.

## Coordinated work

- [Editing and extension points](docs/plans/editing.md) follow ObjectId. Introduce reversible edits before replacing snapshots, then expose shared commands. The model plan owns typed settings and persistence.
- [CAM and geometry](docs/plans/cam.md) builds on V-carve optimization and stabilization (#95), the V-carve clamp and collision refusals (#102) and explicit computational inputs with the staged pipeline (#98). Coordinate diagnostics and cancellation with settings. Bore (helical boring, with the generator's first native arcs) is implemented; its air and scrap check with the maintainer is still owed, and the native arc pilot can reuse its arc output. A [Chamfer operation](docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry) is proposed: the profile of an edge with a V-bit, slightly offset and deeper where there is room, for a clean chamfered edge.
- [Reliability](docs/plans/reliability.md) builds on the R5 workload benchmarks and property and hostile-input tests (#96). Measure before optimizing. Independent fixtures can proceed without touching shared contracts.
- [Automation](docs/plans/automation.md) waits for commands, revision checks and structured diagnostics. External adapters remain optional.
- [Code structure](docs/plans/structure.md): move tests out of large files any time; split and regroup modules one file or folder per PR, at the points the plan names. No behaviour change.

## Product and distribution

[Hardware checks, release follow-ups and deferred ideas](docs/plans/product.md) include outstanding dry-run safety work. [Workspace changes](docs/plans/workspace.md) are a proposal pending approval. [STEP import of flat parts](docs/plans/step-import.md) (cabinet and furniture panels from a SolidWorks or Fusion assembly) is a proposal too: its decisions need approval before the first increment is claimed. Publication, signing and hardware claims require maintainer evidence.

R0 engineering foundations, R1 structural work and the rebrand are integrated. See [history](docs/README.md) for prior specifications. Branches, PRs and CI show execution state.
