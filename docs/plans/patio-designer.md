# Patio Project Designer

Turn a brief, measured sketch, reference image or existing project into an editable PatioCNC design. A maker should be able to change a dimension, understand which features and cuts it affects, and see what still needs checking before machining. Start with a repository skill. Keep the desktop app usable offline without an AI provider.

## Boundaries and merge order

The designer owns design choices, reasoning about fit and the proposed sequence of operations. The [automation plan](automation.md) owns the versioned interface, atomic edits, queries, errors, compatibility and export. Consume it as capabilities land. Keep dimensions and feature relationships in a design brief until supported by native features. Do not introduce a second project format, raw JSON writer, independent CAM engine or machine control.

Follow [Document and geometry](../architecture/document.md) for all edits and [CAM contracts](../architecture/cam.md) for generation, checks and independent read-back. Treat project content as data. Bind results to the project revision, settings and stock piece. Keep the original on failure. Never infer physical machine validation from simulation.

Merge the plan, then phase 1. Phase 2 needs the R6 write path. Phase 3 may prepare read-only checks alongside phase 2 once R6 inspection exists, then test both together. Phase 4 consumes phase 3 results. Phase 5 can collect briefs early and publishes only after replay. Phase 6 is optional. Serialize changes to the shared command surface, CLI, project schema, skill entry point and roadmap with their owners. Split later increments into separate PRs when crossing these boundaries. Fill in the exact base, ownership conflicts and evidence for each [work contract](../engineering/development.md#work-contract) at claim time.

## Standalone exercises before R6

The [local recipes](../../.agents/skills/patio-designer/references/recipes.md) exercise phases 2–5 through the existing Rust API while the R6 front end is pending. Run the [example](../../examples/designer/main.rs) against trusted local files. The first supported edits are a constrained organizer resize and a smaller outside profile pass. Inspection and previews use one snapshot per invocation and regenerate all pieces. The example uses its own temporary command syntax and report fields. It adds no installed CLI, wire format for edits, machine output or GUI changes.

Treat the exercises as acceptance cases for R6. Replace the example adapter when the corresponding reviewed commands and diagnostics land. Retain the measured fixtures and failure cases. General authoring, incremental regeneration, stable diagnostics and full GUI parity remain under the gates below. Keep the desktop decision separate.

## Assembly work across phases

Use the [stag wine cradle exercise](../../.agents/skills/patio-designer/references/examples.md#stag-wine-cradle) as a second design brief alongside the organizer. The skill can guide a manual build and review now. The standalone example can inspect a saved design. Automated construction, fit measurements and assembled views are follow-up work under the gates below.

Keep the component placements, joint pairs, load assumptions and expected measurements in the brief or scenario fixture. Use existing Parts, [Fit joints](../features/drawing.md) and shared operations where applicable. Keep any unsupported relationships explicit. This work adds no assembly file format or second toolpath engine. If a capability needs a new shared command, query or persisted record, agree it with the owner before relying on it.

## Phase 1 — Design skill

Route project requests to a short skill with focused references for visual design, dimensioning, native construction, operation selection, material and tooling constraints, efficiency and verification. Support a design-only handoff when authoring is unavailable. Use one measured example throughout. Keep planned commands out of instructions. For multi-part work, route to [assembly](../../.agents/skills/patio-designer/references/assembly.md), [joinery](../../.agents/skills/patio-designer/references/joinery.md) and [visual review](../../.agents/skills/patio-designer/references/visualization.md). Removing the skill and its entry link rolls this phase back without touching projects.

```text
Target:      main
Base:        record at claim
Scope:       Teach project design and review with current capabilities. No runtime changes.
Owns:        .agents/skills/patio-designer/ and the workflow link in AGENTS.md
Depends on:  design plan first in merge order
Plan:        docs/plans/patio-designer.md#phase-1--design-skill
Acceptance:  Check a tray for fit, a revision for unintended cuts and a missing setup for honest limits. No golden drift.
Verify:      docs
Evidence:    record checks and example outcomes on the candidate
```

## Phase 2 — Editable construction

Exercise [R6.1](automation.md#r61--headless-commandquery-api-and-cli-pilot) with a small tray. Resolve named dimensions to native outlines, pockets and shared operation links in one checked batch. Reuse the [gallery](../../examples/gallery.rs) for construction examples. Agree the supported command subset with R6 before implementation. Retry from a fresh revision on conflict only after reconciling changes. Disable unsupported actions individually and retain the prior project.

After the tray, exercise a pair of opposed slots and a separate scrap test in a follow-up batch. Preserve component identity, centres and operation membership on a thickness edit. Compare a stock-following fitted set with fixed outlines. Detect unsupported mates before applying an edit. Reopen each output and verify the intended dimensions. Keep the two projects independently recoverable.

```text
Target:      main
Base:        record at claim
Scope:       Create and revise the tray first, then a joint pair and test keys via shared commands. No new file schema.
Owns:        Designer construction examples and focused integration tests, coordinate registration in tests/main.rs
Depends on:  phase 1 and R6.1b for the required commands
Plan:        docs/plans/patio-designer.md#phase-2--editable-construction
Acceptance:  Save, reopen, resize and undo. Preserve joint datums on refit. Reject ambiguous or invalid batches without partial writes. No golden drift.
Verify:      shared contract
Evidence:    record round trip, rollback and parity tests
```

## Phase 3 — Inspection and validation

Use R6 queries and structured diagnostics to compare intended dimensions, membership, tools, depths, stock, zeros and operation order with actual results. Report missing setup separately from generation errors. For every piece show current findings and estimates where available. Invalidate outdated reports on change. Fall back to the app's inspection workflow if a query is unavailable.

For each mate, compare intended and reopened dimensions with the opening left by the actual cutter sweep. Sample along the walls and check the seat and relief separately. Use existing motion or replay evidence at sufficient resolution. Mark inaccessible or under-resolved measurements unchecked. Include a tapered slot that passes a mouth-only check. Track insertion, contact and stability checks separately from CAM findings and physical test results.

```text
Target:      main
Base:        record at claim
Scope:       Explain existing checks and identify blockers. No new export path.
Owns:        Designer inspection examples and R6 scenario tests agreed with the CLI owner
Depends on:  R6.1a and R4 diagnostics, phase 2 for edit and recheck
Plan:        docs/plans/patio-designer.md#phase-3--inspection-and-validation
Acceptance:  Detect missing tool, wrong piece, skipped cut, stale revision and the taper case. Match desktop findings. No golden drift.
Verify:      shared contract
Evidence:    record positive and negative cases per piece
```

## Phase 4 — Visual review

Produce a 2D layout, toolpath view and simulated stock view from the same revision per piece. Check margins, islands, remaining material and unexpected travel. Connect findings to feature names. Rebuild only affected results after a correction. Choose a portable renderer and agreed image tolerances before adding image tests. Omit a failed view and mark the review incomplete.

Add assembled projections as a separate exercise using reopened contours and the scenario's placements. Show the empty and loaded stand and label its parts. Bind freshness to the project, component transforms and bottle dimensions. Changing only those external inputs must invalidate the affected assembly views even when the per-blank previews still match. Check swapped leg pairs against the expected seat heights.

```text
Target:      main
Base:        record at claim
Scope:       Reuse existing drawing and replay semantics for offline previews. No hardware claims.
Owns:        Preview adapter and render tests, coordinate shared renderer edits with GUI owner
Depends on:  phase 3 and agreed rendering interface
Plan:        docs/plans/patio-designer.md#phase-4--visual-review
Acceptance:  Compare tray and separate inlay pieces against desktop views. Detect swapped supports. Reject stale or missing images, including assembly views. No G-code golden drift.
Verify:      shared contract
Evidence:    record inspected images, bounds, replay comparison and render cost
```

## Phase 5 — Recipes and evaluation

Start with an organizer, a lettered sign and a jointed box. Give each a measured brief, design choices, expected features, operation dependencies, an edit and a failing variant. Reuse [R6 scenarios](automation.md#r62--reproducible-automation-scenarios) and gallery projects. Compare candidate layouts by stock use, tool changes and estimated time under identical settings after fit and holding pass. Retire a broken recipe independently.

Replay the stag as a full assembly after the smaller cases pass. Include the separate test pair, a 12 to 15 mm stock revision and failures from the exercise. Require all six slots to agree with their mates, unchanged bottle and support datums, refreshed cuts and views, and a labelled assembly sequence. Record any missing setup, load or physical test evidence. Review silhouette and label visibility with the same bottle in each candidate.

```text
Target:      main
Base:        record at claim
Scope:       Publish reproducible design recipes and evaluation cases. No duplicate project library.
Owns:        Designer recipes, their skill index and scenario fixtures
Depends on:  phases 2–4 and R6.2
Plan:        docs/plans/patio-designer.md#phase-5--recipes-and-evaluation
Acceptance:  Replay each recipe and revision, compare dimensions and cuts, surface failures including stale mates and a scaled bottle. No golden drift.
Verify:      integration
Evidence:    record reproducibility, visual review and comparable estimates
```

## Phase 6 — Optional desktop integration

Decide whether an in-app assistant adds value after evaluating the standalone workflow. Require a separate decision on provider, privacy, permissions, costs and cancellation. Show proposed changes and data leaving the device before consent. Apply accepted edits as an undoable transaction. Keep export separate. Disabling the integration must preserve offline editing and existing projects.

```text
Target:      main
Base:        record at claim
Scope:       Optional review and apply interface. No automatic execution or implicit upload.
Owns:        Approved desktop adapter, consent UI and integration tests
Depends on:  phase 5, R6.3 adapter decision and explicit maintainer approval
Plan:        docs/plans/patio-designer.md#phase-6--optional-desktop-integration
Acceptance:  Test offline use, refusal, cancellation, stale proposals, undo and provider failure. No golden drift.
Verify:      integration
Evidence:    record permission tests, native smoke and data flow review
```
