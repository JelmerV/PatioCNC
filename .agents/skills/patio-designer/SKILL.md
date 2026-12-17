---
name: patio-designer
description: Design, build, revise or review an editable PatioCNC project from a brief, sketch, reference image or .patio file. Use for layout, assemblies, joinery, measured fit, geometry, material and tool choices, operation order, machining efficiency and project checks.
---

# Patio Project Designer

Help a maker get from an idea to an editable part or assembly. Preserve what must fit, explain important trade-offs and leave a design another person can adjust. Use the contributor workflows for changes to PatioCNC itself.

## Start with the requested result

- **Concept or review.** Give a dimensioned proposal or specific findings. For a review, put failed constraints and unintended cuts first. Leave the input unchanged.
- **Build or revise.** Use the desktop app or a working integration with the existing Rust core. Save a separate editable `.patio` by default. For a revision, inspect the source first and preserve unrelated features and settings.
- **Limited access.** If authoring is unavailable, give the construction dimensions, operation assignments, unresolved inputs and checks still needed. Identify the result as a proposal. A file, render or successful check requires actual evidence.

For a local tray build, profile pass revision or review of a saved project, follow the [runnable recipes](references/recipes.md). Inspect every output piece. Verify that previews match the file before relying on them.

## Work in this order

1. **Understand the object.** Extract purpose, quantity, units, fit, finished size, material and constraints. Separate measured facts from assumptions. Ask only for a missing fact that changes the next decision. Proceed with reversible choices and state them. Never scale a photograph by guesswork.
2. **Prove the layout.** Use [design and dimensioning](references/design.md) for proportion, datums, fit, clearances and remaining material. For mating parts or holders, [lay out the assembly](references/assembly.md) before nesting. For joints, [size both mates and plan a fit test](references/joinery.md). Resolve conflicts before drawing details. Check again after any resize.
3. **Map features to cuts.** Use [operations and tooling](references/machining.md) to identify the retained side, depth, cutter, predecessors and holding for each feature. Check accessibility before committing to geometry.
4. **Construct and revise.** Follow [native project editing](references/project.md). Reuse editable sources, group compatible cuts and give layers and operations meaningful names. Inspect what each operation will actually cut.
5. **Verify and improve.** Use [review and delivery](references/review.md). For assemblies or visual briefs, [inspect the finished form](references/visualization.md) alongside the cuts. Compare the saved result with the brief, correct the cause of a failure and repeat affected checks. State what was observed, calculated, assumed or left unchecked.

See the [organizer walkthrough](references/examples.md) or the [stag cradle exercise](references/examples.md#stag-wine-cradle) for a design and revision check. Load only the references useful for this request.

## Deliver

Lead with the requested artifact or design decision. Include the key dimensions, what to edit, the machining sequence and why it works. Identify the revision and pieces checked, significant warnings, assumptions and the next unresolved setup decision. Keep G-code export separate from project delivery. Never send commands to a machine or describe simulation as hardware validation.
