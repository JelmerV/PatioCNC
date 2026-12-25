# PatioCNC roadmap

Protect project data and machine-safe output while making editing, generation and verification easier to extend. See [current architecture](docs/architecture/README.md) and [contributor workflow](AGENTS.md).

## Next change

The native curves sprint has merged (#226) and 0.9.1 is the release being prepared ([release checks](docs/plans/product.md#release-checks-after-rename)). The [groups, layers and selection](docs/plans/groups-and-layers.md#ordered-increments) sprint (GL1–GL6) is built on `sprint/groups-and-layers` and reaches `main` with #277.
The next [workspace package](docs/plans/workspace.md#roadmap), U4a, starts when #277 has merged.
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

The Session 3A integration fixes merged with #265. U4a–c and U5 remain outstanding.

Fit joints J1–J5 (detection, adjustment, the generator and its record, the tool and the `joints` overlay, ported from the maintainer's slotfit; [fit joints plan](docs/plans/fit-joints.md)) are done; J6 (captive nuts, position links, blind housings, corner allowance) comes later. Ext 5 (dependency-driven generators, 5a–5j, with the maintainer's decisions D1–D5 and the approved [saved records](docs/plans/generators.md#persisted-contract)) is done. See the [ownership and acceptance row](docs/plans/model.md#owners-and-order) of Ext 4–6. Ext 7d shipped with U3a.

## Coordinated work

- [Editing and extension points](docs/plans/editing.md) follow ObjectId. Introduce reversible edits before replacing snapshots, then expose shared commands. The model plan owns typed settings and persistence.
- [CAM and geometry](docs/plans/cam.md) builds on V-carve optimization and stabilization (#95), the V-carve clamp and collision refusals (#102) and explicit computational inputs with the staged pipeline (#98). Coordinate diagnostics and cancellation with settings. [Typed preparation](docs/plans/cam.md#r42--typed-prepared-state-and-cache-context) (R4.2) has its adapter, with Drill and Pocket on it; the other strategies follow, one per PR. Bore (helical boring, with the generator's first native arcs) is implemented; its air and scrap check with the maintainer is still owed, and the native arc pilot can reuse its arc output. The [Chamfer operation](docs/plans/cam.md#chamfer-a-new-strategy-through-the-registry) is implemented, with the cut-loose and chamfer order and reach warnings; its air and scrap check with the maintainer is owed too.
- [Should the toolpath engine know what material is left?](docs/plans/stock-aware-planning.md) is a study with a throwaway prototype and an independent review. It rules out a stock model shared between operations and plans one written load rule, enforced first in the toolpath hunt's harness (SL1), then the local fixes it still finds (SL2); a load check in the product is a later go or no-go (SL3). Its decisions SLD1 to SLD8 are approved (24 December 2026), on one condition: a test cut must confirm the short load limit before any toolpath changes for it. SL1 can start: the hunt (#313) and its fixes (#316, #326) have merged.
- [Native curve design and machining accuracy](docs/plans/native-curves.md) (CV0–CV4b) is done and on `main` (#226): editable line, arc and cubic Bézier contours, the Path tool and node editing, curve-keeping SVG and DXF import (on by default), accuracy-budgeted toolpaths with exact arcs where the post supports them, and measured Profile, Pocket and V-carve accuracy within the job accuracy. Machine-cut coupons for the accuracy figures are still owed. See [accuracy gates](docs/plans/native-curves-accuracy.md) and [package contracts](docs/plans/native-curves-work.md).
- [Reliability](docs/plans/reliability.md) builds on the R5 workload benchmarks and property and hostile-input tests (#96). Measure before optimizing. Independent fixtures can proceed without touching shared contracts.
- [Automation](docs/plans/automation.md) has its first step, R6.1a: `patio-gcode inspect` and `validate` report a project as [JSON](docs/reference/cli-json.md). R6.1b (batch edits, generate and export) comes next. External adapters remain optional. The [Patio Project Designer](docs/plans/patio-designer.md) starts with a repository skill and uses those contracts for later project authoring, inspection and previews.
- [Generators that remember their settings](docs/plans/generators.md) (Ext 5e–5j) and [fit joints](docs/plans/fit-joints.md) (slotfit's joint detection and re-fitting ported to core, as a generator) follow the editing plan's phase 5.
- [Code structure](docs/plans/structure.md): move tests out of large files any time; split and regroup modules one file or folder per PR, at the points the plan names. No behaviour change.

## Product and distribution

[Hardware checks, release follow-ups and deferred ideas](docs/plans/product.md) include outstanding dry-run safety work. [LightBurn-style layers, unified nested groups and canvas interaction](docs/plans/groups-and-layers.md) (GL1–GL6, decisions G1–G23 approved) unifies Groups, Parts and vector imports into multi-level nested groups with optional linked copies, keeps layers as visual/operation tags with layer-wide selection across groups, fixes edge-only picking within closed loops (including Parts/Groups inside loose outlines), and stops warning banners from resizing the canvas. It reaches `main` with #277; what was left out is in [Later](docs/plans/groups-and-layers-later.md). [Curves everywhere](docs/plans/all-curves.md) (AC0–AC6) follows native curves: every drawn and generated shape a curve shape, design tools that keep curves (Trim, Fillet, Offset, Combine), stored corner, smooth and symmetric nodes and a fuller node editor. Its decisions AD1–AD8 were approved on 23 December 2026; AC0 (baseline) and AC1a (curve intersection) have started, and the other increments wait until the groups and layers sprint has merged. [STEP import of flat parts](docs/plans/step-import.md) (cabinet and furniture panels from a SolidWorks or Fusion assembly) is approved (D1–D6); its reader (S1, S2) is built, and S3 needs the maintainer's example files (D7) before it can be finished. [Drill head beside the routing spindle](docs/plans/drill-head.md) is planned for the TX-35: a post lists the tool numbers of its drill head, and the generator, the post and the read-back treat those tools as bits. D1, D3, D5, D6 and D7 are approved; D2 and D4 (the machine's codes) wait for an example program, which DH3b and DH5 need. DH1 starts after the layers sprint has merged. [Usage and performance monitoring](docs/plans/usage.md) is built (UM1–UM5): always-on local recording, never sent by the app, handed over as a file by the user and read with `patio-gcode usage`. A few events still need call sites (the plan's UM4 list). Publication, signing and hardware claims require maintainer evidence.

[Skip an operation](docs/plans/skip-operation.md) (SK1 to SK3) is planned: a switch per operation that keeps it in the project and leaves it out of the program, separate from the eye. Its decisions SD1 to SD7 are approved (23 December 2026). SK1 starts after the layers sprint has merged, in turn with the drill head's DH1 and DH2.

[Several sheets in one project](docs/plans/sheets.md) (MS1 to MS6, then nesting over sheets, NS1 and NS2) is under way: sheets side by side in one drawing, a shape cut from the sheet it lies on, a program per sheet; the inlay's separate blank becomes a sheet. Its decisions MSD1 to MSD9 are approved (23 December 2026). MS1 to MS4 and NS1 are built, ahead of SK2 and DH2: the core has sheets with a program, checks, a setup page and files each, an inlay's plug can go on one, the tools and generated sets read the sheet they lie on, and nesting can fill several sheets and add more; no other control of the app makes a second sheet yet. MS5 comes next, once U4a is on `main`. [Sheets of another shape](docs/plans/sheet-outlines.md) (an offcut's outline taken from a drawn shape) is a proposal; its decisions SO1 to SO6 wait for the maintainer.

**Future design direction (not scheduled):** [parametric sketches, driving dimensions and constraints](docs/plans/product.md#future-parametric-design-not-scheduled) follow native curves as a separate proposal; no constraint solver or parametric feature model in CV0–CV4.

R0 engineering foundations, R1 structural work and the rebrand are integrated. See [history](docs/README.md) for prior specifications. Branches, PRs and CI show execution state.
