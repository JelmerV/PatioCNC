# PatioCNC

**From design to machining.**

PatioCNC is a Rust desktop 2.5D CAM application for CNC routers. Help people draw or import a part, understand the cut and take independently checked G-code to their machine. Machine control, probing and parity with the upstream browser app are outside scope. Keep GPL-3.0-or-later notices and upstream credit.

**Who it is for.** Three people:

| Person | Uses it | Needs |
|---|---|---|
| **First cut.** Owns a hobby router, has not used CAM before | First weeks | An obvious order of work, safe defaults, plain words for what the machine will do |
| **Weekend maker.** Draws elsewhere, cuts now and then | Monthly | To find things again after weeks away: labels, not memory; the same place for the same thing |
| **Small-shop regular.** Multi-tool jobs, a tool changer, presets | Weekly or daily | Speed: keyboard paths, multi-edit, no dialog in the way, trust that nothing is stale |

When a choice helps one and costs another, the small-shop regular wins: visible rows, speed and keyboard paths come first. The first-cut user is served by the setup assistant, the tour, the samples and a label on every control. A safe default or a warning is never traded for speed.

- **Design** owns drawing and selection. Keep editing responsive while generation is paused or stale.
- **Operations** connects shared geometry to cutters and parameters. Picking must respect the current operation and Part instance. Keep the optional split view and show why an action is disabled.
- **Preview** (`export` in saved layouts and scripts) brings simulation, warnings, setup sheet and output together. Never present stale results as current or claim hardware validation from simulation.

Use the [feature guide](../features.md) (one page per area) for public claims and [interaction walkthrough](../ux-followups.md) for regressions. Use the [canonical brand assets](../../assets/brand/README.md), neutral surfaces, Petrol and Jade accents, Inter and IBM Plex Mono with desktop overrides. Keep user-facing text translatable and say which languages are complete and which have been reviewed by a native speaker.
