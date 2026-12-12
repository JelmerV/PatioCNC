# PatioCNC

**From design to machining.**

PatioCNC is a Rust desktop 2.5D CAM application for CNC routers. Help people draw or import a part, understand the cut and take independently checked G-code to their machine. Machine control, probing and parity with the upstream browser app are outside scope. Keep GPL-3.0-or-later notices and upstream credit.

- **Design** owns drawing and selection. Keep editing responsive while generation is paused or stale.
- **Operations** connects shared geometry to cutters and parameters. Picking must respect the current operation and Part instance. Keep the optional split view and show why an action is disabled.
- **Export** brings simulation, warnings, setup sheet and output together. Never present stale results as current or claim hardware validation from simulation.

Use the [feature guide](../features.md) (one page per area) for public claims and [interaction walkthrough](../ux-followups.md) for regressions. Use the [canonical brand assets](../../assets/brand/README.md), neutral surfaces, Petrol and Jade accents, Inter and IBM Plex Mono with desktop overrides. Keep user-facing text translatable and distinguish partial translations from reviewed languages.
