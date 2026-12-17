# PatioCNC roadmap

Protect project data and machine-safe output while making editing, generation and verification easier to extend. See [current architecture](docs/architecture/README.md) and [contributor workflow](AGENTS.md).

## Next change

**Ext 5g, provenance record**: the saved record of a generated set (`ShapeGroup.generated`, `TextSpec.path_src`), remapped on copy, duplicate, arrays and Parts, with old projects loading and saving unchanged ([generators plan](docs/plans/generators.md#persisted-contract)). Ext 5e (turned and mirrored finger sets keep their fingers) and 5f (sets in Parts, owned operations, group and relief, explicit settings, fonts, staleness) are done. The maintainer decided D1–D5 (box, text, text along a path, relief from shapes, finger frame) and approved the [saved records](docs/plans/generators.md#persisted-contract); 5g–5j follow. Fit joints J1–J3 (core detection and adjustment) can run beside them. Then Ext 6 (importers, import passes and checks). See the [ownership and acceptance row](docs/plans/model.md#owners-and-order) of Ext 4–6. Ext 7d (operation card forms) can reuse the renderer once Ext 7a–7c are in.

## Coordinated work

- [Editing and extension points](docs/plans/editing.md) follow ObjectId. Introduce reversible edits before replacing snapshots, then expose shared commands. The model plan owns typed settings and persistence.
- [CAM and geometry](docs/plans/cam.md) builds on V-carve optimization and stabilization (#95), the V-carve clamp and collision refusals (#102) and explicit computational inputs with the staged pipeline (#98). Coordinate diagnostics and cancellation with settings. Bore (helical boring, with the generator's first native arcs) is implemented; its air and scrap check with the maintainer is still owed, and the native arc pilot can reuse its arc output. A [Chamfer operation](docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry) is proposed: the profile of an edge with a V-bit, slightly offset and deeper where there is room, for a clean chamfered edge.
- [Reliability](docs/plans/reliability.md) builds on the R5 workload benchmarks and property and hostile-input tests (#96). Measure before optimizing. Independent fixtures can proceed without touching shared contracts.
- [Automation](docs/plans/automation.md) waits for commands, revision checks and structured diagnostics. External adapters remain optional.
- [Generators that remember their settings](docs/plans/generators.md) (Ext 5e–5j) and [fit joints](docs/plans/fit-joints.md) (slotfit's joint detection and re-fitting ported to core, as a generator) follow the editing plan's phase 5.
- [Code structure](docs/plans/structure.md): move tests out of large files any time; split and regroup modules one file or folder per PR, at the points the plan names. No behaviour change.

## Product and distribution

[Hardware checks, release follow-ups and deferred ideas](docs/plans/product.md) include outstanding dry-run safety work. The [workspace plan](docs/plans/workspace.md) has its layout decisions approved; before it is built it needs its audit (U0), Ext 5 and Ext 7c merged and a sprint authorised, and its Checks package waits for Ext 6 and R4.1. [STEP import of flat parts](docs/plans/step-import.md) (cabinet and furniture panels from a SolidWorks or Fusion assembly) is a proposal too: its decisions need approval before the first increment is claimed. [Drill head beside the routing spindle](docs/plans/drill-head.md) is another proposal: a tool's place on the machine (tool changer or drill head), carried to the post and the read-back. Its decisions need approval, and its post and read-back steps need a reference program from such a machine. [Usage and performance monitoring](docs/plans/usage.md) is approved in outline: always-on local recording, never sent by the app, handed over as a file by the user. Publication, signing and hardware claims require maintainer evidence.

R0 engineering foundations, R1 structural work and the rebrand are integrated. See [history](docs/README.md) for prior specifications. Branches, PRs and CI show execution state.
