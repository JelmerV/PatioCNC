# PatioCNC roadmap

Protect project data and machine-safe output while making editing, generation and verification easier to extend. See [current architecture](docs/architecture/README.md) and [contributor workflow](AGENTS.md).

## Next change

The native curves sprint has merged (#226) and 0.9.1 is the release being prepared ([release checks](docs/plans/product.md#release-checks-after-rename)). The [groups, layers and selection](docs/plans/groups-and-layers.md#before-the-sprint-starts) sprint (GL1–GL6) is authorized (22 December 2026) and runs on `sprint/groups-and-layers`.
The next [workspace package](docs/plans/workspace.md#roadmap), U4a, waits until that sprint has merged.
Ext 6 (including the checks registry and import offers, #197–199) and structured diagnostics (through #215) have merged.

## Workspace status

| Package | Merged into main |
|---|---|
| U0 audit | #203 |
| U1b status, U3a forms and U3b state and sections | #209, #211–213, #216–217 and #205 |
| U1a frame | #219 |
| U2a Design inspector | #224 |
| U2b tools and context bar | #241 |
| U3c Operations | #252 |

[Session 3A finalization](docs/devlog/sprint-workspace-editor/finalization.md) tracks the integration fixes separately in
[PR #265](https://github.com/JelmerV/PatioCNC/pull/265). U4a–c and U5 remain outstanding.

Fit joints J1–J5 (detection, adjustment, the generator and its record, the tool and the `joints` overlay, ported from the maintainer's slotfit; [fit joints plan](docs/plans/fit-joints.md)) are done; J6 (captive nuts, position links, blind housings, corner allowance) comes later. Ext 5 (dependency-driven generators, 5a–5j, with the maintainer's decisions D1–D5 and the approved [saved records](docs/plans/generators.md#persisted-contract)) is done. See the [ownership and acceptance row](docs/plans/model.md#owners-and-order) of Ext 4–6. Ext 7d shipped with U3a.

## Coordinated work

- [Editing and extension points](docs/plans/editing.md) follow ObjectId. Introduce reversible edits before replacing snapshots, then expose shared commands. The model plan owns typed settings and persistence.
- [CAM and geometry](docs/plans/cam.md) builds on V-carve optimization and stabilization (#95), the V-carve clamp and collision refusals (#102) and explicit computational inputs with the staged pipeline (#98). Coordinate diagnostics and cancellation with settings. Bore (helical boring, with the generator's first native arcs) is implemented; its air and scrap check with the maintainer is still owed, and the native arc pilot can reuse its arc output. The [Chamfer operation](docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry) is implemented, with the cut-loose and chamfer order and reach warnings; its air and scrap check with the maintainer is owed too.
- [Native curve design and machining accuracy](docs/plans/native-curves.md) expands CAM phases CV1–CV4 into a dedicated sprint after the workspace layout work: editable line/arc/cubic Bézier contours, native import/persistence, accuracy-budgeted toolpaths, exact arcs where supported and measured compensated Profile/Pocket/V-carve improvement. Its decisions are approved and the sprint is authorized on `sprint/native-curves` (18 December 2026). CV0–CV4a and CV4b's V-carve fixes are integrated on that branch, not on `main`, awaiting the maintainer's review of the consolidated draft (#226). CV4b's last package is done: Clean up drawing joins curve shapes (curves stay curves; a curve joined to a polyline is named, with Undo), the curve-keeping import is on by default (a Preferences setting turns it off), DXF and SVG circles import as native circles, and SVG cubics carry their own bound ([CV4b review](docs/devlog/sprint-native-curves/cv4b-review.md#import-default-blocked)). Machine-cut coupons are owed: no hardware evidence exists. See [accuracy gates](docs/plans/native-curves-accuracy.md) and [package contracts](docs/plans/native-curves-work.md). No change to the current next task.
- [Reliability](docs/plans/reliability.md) builds on the R5 workload benchmarks and property and hostile-input tests (#96). Measure before optimizing. Independent fixtures can proceed without touching shared contracts.
- [Automation](docs/plans/automation.md) waits for commands, revision checks and structured diagnostics. External adapters remain optional. The [Patio Project Designer](docs/plans/patio-designer.md) starts with a repository skill and uses those contracts for later project authoring, inspection and previews.
- [Generators that remember their settings](docs/plans/generators.md) (Ext 5e–5j) and [fit joints](docs/plans/fit-joints.md) (slotfit's joint detection and re-fitting ported to core, as a generator) follow the editing plan's phase 5.
- [Code structure](docs/plans/structure.md): move tests out of large files any time; split and regroup modules one file or folder per PR, at the points the plan names. No behaviour change.

## Product and distribution

[Hardware checks, release follow-ups and deferred ideas](docs/plans/product.md) include outstanding dry-run safety work. [LightBurn-style layers, unified nested groups and canvas interaction](docs/plans/groups-and-layers.md) (GL1–GL6, decisions G1–G14 approved) unifies Groups, Parts and vector imports into multi-level nested groups with optional linked copies, keeps layers as visual/operation tags with layer-wide selection across groups, fixes edge-only picking within closed loops (including Parts/Groups inside loose outlines), and stops warning banners from resizing the canvas. Its sprint is running. [STEP import of flat parts](docs/plans/step-import.md) (cabinet and furniture panels from a SolidWorks or Fusion assembly) is a proposal too: its decisions need approval before the first increment is claimed. [Drill head beside the routing spindle](docs/plans/drill-head.md) is another proposal: a tool's place on the machine (tool changer or drill head), carried to the post and the read-back. Its decisions need approval, and its post and read-back steps need a reference program from such a machine. [Usage and performance monitoring](docs/plans/usage.md) is built (UM1–UM5): always-on local recording, never sent by the app, handed over as a file by the user and read with `patio-gcode usage`. A few events still need call sites (the plan's UM4 list). Publication, signing and hardware claims require maintainer evidence.

**Future design direction (not scheduled):** [parametric sketches, driving dimensions and constraints](docs/plans/product.md#future-parametric-design-not-scheduled) follow native curves as a separate proposal; no constraint solver or parametric feature model in CV0–CV4.

R0 engineering foundations, R1 structural work and the rebrand are integrated. See [history](docs/README.md) for prior specifications. Branches, PRs and CI show execution state.
