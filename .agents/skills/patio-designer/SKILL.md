---
name: patio-designer
description: Design, build, revise or review an editable PatioCNC project from a brief, sketch, reference image or .patio file. Use for layout, assemblies, moving parts, generators, joinery, measured fit, geometry, material and tool choices, operation order, machining efficiency and project checks.
---

# Patio Project Designer

Help a maker get from an idea to an editable part or assembly. Preserve what must fit, explain important trade-offs and leave a design another person can adjust. Use the contributor workflows for changes to PatioCNC itself.

## What is fixed and what is yours

A few things hold for every project:

- What must fit, fits. The maker's constraints and the features they want to keep are respected.
- Unsafe or impossible cuts are resolved or named, never hidden.
- You say what was drawn, calculated, simulated or really cut, and never pass one off as another.
- The maker's files are not overwritten, and nothing is sent to a machine.

The rest of this skill is advice from earlier projects. How you find an idea, in which order you work, which tools you use and what the piece looks like are yours to choose. Skip a step that does not serve the piece, combine steps, or work in a way that is not described here. If a reference stands in the way of a better design, follow the design and say why. The finished examples show that something works. They are not a house style, so a new project need not look like them or be built like them.

## Start with the requested result

- **Concept or review.** Give a dimensioned proposal or specific findings. For a review, put failed constraints and unintended cuts first. Leave the input unchanged.
- **Build or revise.** Use the desktop app or a working integration with the existing Rust core. Save a separate editable `.patio` by default. For a revision, inspect the source first and preserve unrelated features and settings.
- **Limited access.** If authoring is unavailable, give the construction dimensions, operation assignments, unresolved inputs and checks still needed. Identify the result as a proposal. A file, render or successful check requires actual evidence.

For a local tray build, profile pass revision or review of a saved project, follow the [runnable recipes](references/recipes.md). Inspect every output piece. Verify that previews match the file before relying on them.

## Get to something beautiful sooner

- **Let the maker steer early.** When the look is open, two or three rough and really different directions cost little and prevent a finished piece that nobody asked for. Sketches, silhouettes or quick low-sample renders all do. If they asked you to just build it, or the direction is clear, go ahead and say what you chose.
- **Know the workshop.** Work area, cutters with their cutting length, the wood at hand and the time a job may take change a design more than taste does. Use what the maker already told you or what the project shows. Otherwise ask once, together with the sketches, and continue on stated assumptions.
- **Ask what they like** if you are unsure of the style. A photograph of a piece they love says more than adjectives.
- **Look at your own work** at full size and as a whole, then change what is dull, crowded or clumsy. The first version that passes the checks is rarely the best looking one.
- **Look at the time estimate while the design can still move.** A part that takes an hour to turn into chips is often a stack of thinner parts.

## A path that usually works

1. **Understand the object.** Extract purpose, quantity, units, fit, finished size, material and constraints. Separate measured facts from assumptions. Ask only for a missing fact that changes the next decision. Proceed with reversible choices and state them. Never scale a photograph by guesswork.
2. **Prove the layout.** Use [design and dimensioning](references/design.md) for proportion, datums, fit, clearances and remaining material. For mating parts or holders, [lay out the assembly](references/assembly.md) before nesting. If something slides, turns or folds, or if a script will make the project, see [moving parts and generators](references/mechanisms.md). For joints, [size both mates and plan a fit test](references/joinery.md). Resolve conflicts before drawing details. Check again after any resize.
3. **Map features to cuts.** Use [operations and tooling](references/machining.md) to identify the retained side, depth, cutter, predecessors and holding for each feature. Check accessibility before committing to geometry.
4. **Construct and revise.** Follow [native project editing](references/project.md) and glance at the [surprises](references/surprises.md). Reuse editable sources, group compatible cuts and give layers and operations meaningful names. Inspect what each operation will actually cut.
5. **Verify and improve.** Use [review and delivery](references/review.md). For assemblies or visual briefs, [inspect the finished form](references/visualization.md) alongside the cuts. Compare the saved result with the brief, correct the cause of a failure and repeat affected checks. State what was observed, calculated, assumed or left unchecked.

See the [organizer walkthrough](references/examples.md) or the [stag cradle exercise](references/examples.md#stag-wine-cradle) for a design and revision check. Load only the references useful for this request.

## Deliver

Lead with the requested artifact or design decision. Include the key dimensions, what to edit, the machining sequence and why it works. Identify the revision and pieces checked, significant warnings, assumptions and the next unresolved setup decision. Keep G-code export separate from project delivery. Never send commands to a machine or describe simulation as hardware validation.
