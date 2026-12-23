# Automation after the shared command API

Wait for [R3.2 command/query/job contracts](editing.md#r32--shared-application-api-new-integration-contract), [R4 diagnostics](cam.md#r41--structured-diagnostics-and-cancellation), and stable model contracts. No agent runtime is required.

Expose the same reliable CAD/CAM functionality to GUI, CLI and automation consumers through a headless core application API. Require [R2.3 typed settings](model.md#r23-settings-and-resolved-operations), [R3.2 command/query/job contracts](editing.md#r32--shared-application-api-new-integration-contract) and [R4 stable diagnostics/export pipeline](cam.md#r41--structured-diagnostics-and-cancellation) for the interfaces being exposed. Reuse existing `patio-gcode`, application actions, post checking and the [extension proof](editing.md#phase-10--prove-extension-ergonomics-m) (editing phase 10). No network service, remote machine control, runtime native plugins, Python ABI or MCP server required in the first delivery.

## Headless workflow goals and requirements

Extend the existing GUI and CLI split so people and agents can create, revise, preview, and export an editable PatioCNC project without opening the desktop app. The CLI already generates G-code from saved projects. Headless authoring and inspection extend that workflow, using the same design and CAM rules as the desktop app.

| Capability | Requirement |
|---|---|
| Project authoring | Create, open, edit, and save ordinary PatioCNC projects. Import vector references, draw and modify shapes, repeat patterns, and clip them to boundaries. Keep the saved geometry editable in the desktop app. |
| Geometry and CAM | Keep shape and operation references stable across edits. Identify pocket regions, islands, and open engraving paths. Assign, inspect, and reorder profiles, pockets, V-carves, and paired inlays. |
| Job setup | Reuse machine profiles, tool libraries, and post-processors. Show units, work zero, stock dimensions, and tool choices for each piece. Report missing setup before export. |
| Preview and inspection | Produce a shareable design and cut preview for each stock piece. Report the region cut, depth range, tool, and estimated machining time per operation. |
| Validation and revision | Associate errors and warnings with the affected shape, operation, tool, or stock piece. Identify stale toolpaths after a revision and preserve the last valid project when an edit fails. |
| Export and desktop parity | Produce equivalent CAM results in the GUI and CLI for the same project and settings. Identify each program’s stock piece, work zero, tools, and operation order. |

### Linked design features

Tile Fill, Linked Offset, Linked Fillet and Linked Inlay are saved as `ShapeGroup.linked` and refreshed by `Document` after every edit ([document and geometry](../architecture/document.md)). The refresh is recorded in the journal as typed changes, in the step of the edit it follows; an undo or redo that would leave a result out of date is refused. The features are placed and changed by the `commands::linked` commands. The [Offset registry pilot](editing.md#phase-3--shared-settings-and-tool-registry-pilot-m) should share `shapes::LinkedOffset` rather than resolve offsets twice. Headless inspection and editing of the features wait for the R6 commands.

Keep the source geometry and adjustable settings with each feature so the result can follow design edits. In the desktop app, select a result and choose **Edit Feature** to focus its source and controls, fade the surrounding geometry, and preview the change in place. The same source references and settings should be available for headless inspection and editing as each feature becomes available. A linked result keeps its CAM assignments when its source updates. If a source disappears or a setting becomes invalid, identify the affected feature and prevent export of any program that depends on its stale or invalid geometry.

| Feature | What stays editable | How it responds to changes |
|---|---|---|
| **Tile Fill** | Fill boundary, keep-out shapes, master tile geometry and size, repeat origin, orientation, and edge treatment. Offer square, diamond, triangular, and hexagonal presets and a custom master tile. | Refill the area when any boundary moves or changes. Keep the pattern anchored to its repeat origin. Support trimming at the fill boundary or keeping whole shapes, with a minimum size for trimmed fragments. Assign a CAM operation to the fill as a whole. |
| **Linked Inlay** | Pocket contours, fit clearance per side, and plug placement on its own blank. | Derive the mirrored plug from the current pocket, respecting its islands and rounded corners. Keep the plug's chosen placement while the contours update. Apply fit clearance once to the mating geometry and define the reference plane for the per-side measurement on sloped walls. Show both pieces in the preview. |
| **Fillet** | Corner selection and radius. | Follow the source corners when the outline moves or changes. Identify a missing corner or a radius that no longer fits. |
| **Offset** | Source outline, distance, and side. | Follow source edits and remain usable as a border, cutout, or fill boundary. |

**Edit Tile** is a dedicated mode within this editing workflow. Show the editable parts inside the master tile at full opacity, with overhangs and adjacent repeats faded. Selecting a faded repeat takes the user to its editable source. Permit shapes to cross a tile edge and show their copies at the opposite edge. A shape crossing a corner wraps in both directions. Tiles meet edge to edge, and spacing between engraved shapes comes from the master drawing. A closed contour that spans a tile seam stays one machinable region. Apply edge treatment at the fill boundary and its keep-outs.

### Showcase acceptance case

Use the saved [Diamond inlay sign](../../website/gallery/diamond-inlay-sign.project.json) as a representative R6 fixture for inspection, supported edits, previews, validation, and separate sign and plug exports. Use the smaller fixtures in [R6.2](#r62--reproducible-automation-scenarios) to prove basic authoring and CAM parity.

Extend the sign workflow as the linked design features become available:

1. Create a framed sign from vector geometry. Use an editable fillet on the cutout corners and an inset offset to define the diamond field. Use the medallion to drive both a fill keep-out and the inlay pocket, with room for an independently adjustable margin around the keep-out.
2. In **Edit Tile**, draw a diamond that straddles a master tile corner. Verify the faded repeats and the wrap in both directions. In the fill, verify that each full diamond crossing a tile seam cuts as one closed V-carve recess.
3. Resize the cutout and change the medallion outline. Verify that the fillets and inset follow the cutout, the diamond field re-trims within the inset and around the medallion, and the mirrored plug follows the pocket on its own blank. The V-carve and inlay operations stay assigned. Reopen the features and adjust a radius, the inset distance, the master tile, and the fit clearance independently.
4. Invert the inlay and inspect both stock previews. Check that the rounded white areas become pockets, the colored mark remains as islands, and the mirrored plugs match. Export the sign and plug programs separately. Open the saved project in the desktop app and confirm that the linked features are still editable. As each linked feature becomes available headlessly, repeat its edits and confirm equivalent previews and machining results.

## R6.0 — Consumer workflows and contract design

Inventory current CLI flags, exit statuses, stderr/stdout, project format, existing `--check-post` and native smoke tests. Define use cases: inspect project, list geometry/operations/tools, validate, apply a deterministic batch of supported design/CAM edits, save project, generate/verify/export with existing machine snapshot, retrieve diagnostics and results. Choose a minimal versioned JSON protocol for structured input/output while preserving existing CLI defaults and human-readable text. Document schema/version, units/frames, ID references, defaults, invalid input handling, output ordering, determinism and compatibility policy. No duplicated validation or generation logic; adapters invoke R3 commands and R4 pipeline. Avoid raw mutation access to ProjectData or arbitrary untrusted code execution.

**Settled for reading (with R6.1a):** the use cases inspect and validate, their fields, units, id references, exit statuses and compatibility policy are the [JSON report contract](../reference/cli-json.md), protocol 1. The commands are subcommands of `patio-gcode`; the export's flags, statuses and text stay as they were. Still to define, with R6.1b: the input format for edits, selectors, and the exit status of a cancelled run.

## R6.1 — Headless command/query API and CLI pilot

Add narrow CLI subcommands or a dedicated binary only after evaluating compatibility with existing flags. Illustrative interface (not a fixed command name): `inspect`, `validate`, `apply --commands file.json`, `generate --json`, `export`. Keep old invocation working. `apply` executes batch atomically by default through Document transactions; on error no project is overwritten, no partial write unless explicitly specified and safe. Inputs can use stable IDs or documented selectors resolved unambiguously; reject ambiguous refs. Output JSON contains protocol version, request outcome, revision, IDs, structured errors/warnings and requested output paths. Separate machine-readable stdout from logs/progress stderr; stable nonzero exit codes for invalid input, generation/verification failure and cancellation (document exact mapping before publication). Never report success for missing or unverified output. Use existing atomic writes, safe paths and overwrite policy; no hidden external network calls. Exports must use a current snapshot, preserve source maps and native line endings and require existing safety checks. CLI parity tests compare text and semantics to GUI for the same project/command sequence.

## R6.2 — Reproducible automation scenarios

Implement representative end-to-end fixtures: create simple shapes -> assign profile/pocket -> choose existing tool/machine -> generate -> export; edit existing project with stable references -> validate -> regenerate; reject malformed geometry, ambiguous IDs, missing tool, unsupported post, cancellation, stale snapshot. Include multiple operations, Parts/arrays/layer membership, inlay/split export where supported, and non-ASCII names. Tests compare golden output and GUI/headless semantics, JSON schema stability, error codes, file atomicity and machine snapshot portability. Use sample projects and commands as executable docs; no large new fixture duplicates. Add CLI integration tests under existing `tests/cli.rs` or split if needed. Keep binary/script examples platform-neutral or provide platform-specific variants.

## R6.3 — Extension ergonomics and optional adapters

Reuse the [editing phase 10 extension proof](editing.md#phase-10--prove-extension-ergonomics-m) to verify how an existing tool, importer, or strategy is exposed through the shared application API. Document the relevant settings, tests, cancellation, and error reporting for CLI consumers. Evaluate external adapters after the JSON CLI is stable: Python wrapper can invoke CLI first; MCP could expose typed commands/queries if there is a concrete client need. If pursued in separate gated phase, specify explicit capabilities, local file access, user authorization, path confinement, output validation, resource limits and no automatic machine execution. Avoid native plugin ABI instability and arbitrary script privileges; existing Rhai post sandbox remains unchanged. No general plugin manager, remote daemon or protocol duplication without maintainer approval. Write a decision note identifying what is intentionally deferred and why.

## Roadmap and gates

| Phase | Gate |
|---|---|
| R6.0 | Reviewed use cases and versioned CLI/API contract; old CLI compatibility fixtures. The reading half is the [report contract](../reference/cli-json.md) |
| R6.1a (implemented) | Read-only inspect/validate pilot, JSON output and stable failures: `src/inspect.rs`, `tests/cli_json.rs` |
| R6.1b | Atomic batch edits and verified generate/export through shared API |
| R6.2 | End-to-end GUI/CLI equivalence; negative cases; native smoke |
| R6.3 | Extension proof and documented adapter decision; optional adapters separate |
| closeout | Full program gate, reproducible examples and user documentation |

Use contract freeze before concurrent consumer work; CLI adapter and scenario tests can then proceed on disjoint files. Preserve existing CLI names/flags unless explicit versioning or rebrand decision authorizes change. No external consumer can bypass machine/post verification. No machine-control features. Measure CLI latency/output volume and avoid expensive repeated generation in queries. A stable programmable core is the goal; MCP/Python integration is optional evidence-driven follow-on, not a mandatory deliverable.
