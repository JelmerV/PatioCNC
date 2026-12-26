# Product follow-ups and deferred ideas

These are constraints and options for future work, not a release commitment. Keep sender, homing and probing outside the application. Treat hardware claims separately from successful export.

## Safety and machine validation

- Try the recent changes on real projects: operation eye, clamp fold and hide, warning signs in 3D, tool dialogs closing on Esc / right-click.
- **Real cuts have been made.** The maintainer reported on 22 December 2026 that PatioCNC's G-code has been used for real cuts.
  Which machines, posts and operations those jobs covered is not recorded here, so this is not a claim for every post or
  operation: the per-feature checks below and the air and scrap checks of Bore and Chamfer stay listed until their outcome is
  reported.
- **TX-35 checks on the machine** (`examples/machines/tx35/README.md`, "Before the first cut"): the controller's assumptions, the
  rapid rate checked, the rack and the `H` registers, an air cut 20 mm above the stock with the offsets
  active, then two tools on scrap. Outcome: not reported yet (the maintainer fills this in).
- **Bore** has not been cut: the [air and scrap check on the TX-35](../../examples/machines/tx35/bore-check/README.md) is ready to run,
  with its projects, procedure and results table.
- **Native curve arcs** have not been cut: the [coupon](https://github.com/JelmerV/PatioCNC/blob/01a5ea807eddd4b05d5a471d344f3b2041995732/docs/devlog/sprint-native-curves/cv4b-review.md#owed) describes the slot and the V-carve
  ring, arcs off and on. Run each program as an air cut first, then on scrap, and record the machine, the commit and the measured sizes.
- The time estimate leaves out the tool changer's own moves (each `M06` takes as long as the macro does).
- `ReadBack.m6_clears` trusts the changer's macro to lift the tool before it moves; nothing checks that.
- A comment-free post (the TX-35) plays as one operation in the 3D preview: `replay` reads the operations from comments.
- "Keep the project's post" lasts for the session only; the difference summary counts lines but does not show them.
- Two tools of one name in a library look alike in the rack's picker.
- Dry-run follow-ups: wait for the background checks when exporting right after an edit; also warn about operations with no moves and cuts on hidden layers in the same list.

Sandboxed Rhai post handlers have shipped; no further Rhai work is scoped. Keep the engine in charge of formatting, properties and source maps. Test post and export must consume the same embedded files. No filesystem or network access on untrusted import. The [post package boundaries](../architecture/cam.md#post-package-boundaries) apply.

## Controllers and catalogue

Use [controller research](../controllers.md). The catalogue has 40 entries in libraries/machines.json at the migration baseline. Check vendor specifications, cite the source, verify usable travel and obtain maintainer review. Presets are starting points.

- More G-code styles, in this order: Smoothieware and Duet / RepRapFirmware, then a generic Fanuc-style output (`G54`-`G59`, `G43`, `M6` with `T`, `%` markers; the Haas manuals are free). GRBL-compatible controllers (grblHAL, FluidNC, Carbide Motion, OpenBuilds Blackbox) probably already work: only machine presets. Every new style is marked "untested on a machine" until someone has tried it.
- Stepcraft. Find accessible maker pages to cite (OpenBuilds LEAD 1010/1515 and TwoTrees TTC450 Pro/Ultra, TTC6050 and TTC-H40 are now in `libraries/machines.json`).
- Makera Carvera. Support its Smoothieware-based firmware and M6 tool changes first.
- Onefinity. Support its Redline controller first.
- VEVOR Mach3 models, including the 6040 4-axis. Existing VEVOR entries cite the maker's pages.

## Release checks after rename

Check GitHub redirects, latest-release API and AppImage zsync on a real release. Rehearse artifact-only builds, installation and setup migration with old files retained. Review remaining old names for compatibility or attribution. Pages remains a separate [publishing decision](../engineering/website.md). Dutch and German are complete and French and Spanish are new since 0.9.1 (all four translated without a native review); review them and the Italian copy with native speakers, and fill the Italian texts still shown in English.

- Check the setup assistant and the quick tour on macOS and Windows (only tested on Linux so far).
- macOS notarization: the procedure is written down in `docs/macos-notarization.md`. It needs a paid Apple Developer Program
  membership and a Developer ID Application certificate, and the release workflow is not changed yet (check open PRs that touch
  `.github/workflows/release.yml` before adding the signing and notarization steps to the `macos-dmg` job).
- Haiku port (idea, low priority): Rust has a Tier 3 `x86_64-unknown-haiku` target, but eframe/winit has no Haiku backend as far as I know, so the GUI would need an SDL-style windowing layer, and file dialogs and clipboard would need Haiku replacements. The core crate and `patio-gcode` might build as they are; untested.
- Raspberry Pi / ARM64 Linux (Pi 4 and 5, 64-bit OS). The [ARM64 feasibility report](../arm64.md#what-was-tried) records a successful core type-check for `aarch64-unknown-linux-gnu`. The GUI check needs target OpenSSL headers, and linking needs a cross toolchain and sysroot. A native build and GUI smoke test on a Pi are still open.
- Distribution — Windows MSI. The WiX v3 installer and `windows-msi` job are in place. CI checks silent installation and removal. Try the interactive installer and first launch before publishing. See [Windows packaging](../windows.md).
- Distribution — Flatpak. Pin a release tag and submit to Flathub. CI builds the bundle with offline Cargo and smoke-tests the launch. See [Flatpak packaging](../flatpak.md).

## Flute polish

Built: per-path flip (which end a taper's `in` is on), the canvas showing the side offset before generating, and the "Fluted column" sample, whose program is read back independently (`tests/verify_programs.rs`, `src/sample/tests.rs`). How they behave: [operations](../features/operations.md) and [getting started](../features/getting-started.md#sample-projects). Decided for the flip:

- **Stored:** `flip`, a list of shape ids beside the other Flute settings (`OpParams.flute`, `src/flute.rs`). It is optional and not
  written when empty, so a project without it reads, cuts and saves as before. It is per operation: another operation on the same path is
  not affected. An id in a Part's definition flips the path on every instance.
- **Means:** the depth profile is read from the other end of the path (a taper's *In* and *Out*, a ramp's *Start at*). The pattern and
  the direction of the cut stay as they were.
- **Follows the shape:** a copy of a flipped path is flipped; deleting a shape drops its id; undo restores both. An id that names nothing
  does nothing, and the loader drops it.
- **Reaches the cut:** the cutting expansion (`expand::cutting`) turns the ids into places in the operation's list of shapes, array copies
  and Part instances included. Only those places are in the operation's cache key, so a flip prepares the toolpath again and an id never does.
- **Older versions** ignore the key: they open the project and cut every path unflipped, so the file version stays as it is.

## Later (not scheduled)

- **Rotary axis**: wrap X (or Y) round a cylinder of the stock's diameter and write A. The sampler already gives `[s, depth,
  offset]`, so a rotary column is a different mapping of the same points to machine axes, done in the strategy and not in
  `flute.rs`.
- **Keyframes**: `Profile::Points { pts: [(fraction, depth)] , curve }`, drawn on the side-view preview.
- **Depth from a picture** along the path.

## After the workspace work

Asked for by the maintainer (16 December 2026). Neither is part of the [workspace plan](workspace.md), which only leaves
room for them.

- **Skip an operation** ([Q1](workspace-layout.md#open-questions)): a per-operation switch that leaves the operation in the
  project and out of the program, beside the eye that only hides it in the view. Planned in its
  [own plan](skip-operation.md) (SK1 to SK3): the stored switch and what an older version does with the file, the export
  review, the setup sheet, the time, the checks, the cutting order and what depends on a skipped operation. The maintainer
  approved its decisions SD1 to SD7 on 23 December 2026; nothing is built, and SK1 starts after the layers sprint has merged.
- **A depth that follows the stock** ([Q2](workspace-layout.md#open-questions)): **done as Cut through** (#262). An operation
  that can cut through (Profile outside, inside and on the line, Pocket, Drill, Bore) has a *Cut through* switch and an
  optional offset: positive cuts deeper into the spoilboard, negative leaves a skin. Its depth is then the stock thickness plus
  the offset (`OpParams::effective_depth`), so a thickness change carries it.
  - **Stored** beside today's number: `through` and `throughOff`, written only when set. The number in `depth` is kept, and
    the generator does not read it while the switch is on. A new operation of another kind does not inherit the switch.
  - **Shown**: with the switch on, the form hides the depth field and shows the resolved depth; the setup sheet and the
    JSON report give the resolved depth and say "cut through".
  - **An older version** (before #262) ignores both keys and cuts the stored number. The file version was not raised.
  - **Checked** at the resolved depth like any other cut: the order checks (`checks/sequence.rs`), the holding tabs and the width
    a ball or arc tool cuts. They read the stored number until 23 December 2026, so a Cut through profile whose stored number
    was shallower than the stock got no *Part cut loose* warning.

## Future parametric design (not scheduled)

- **Parametric sketches and constraints**: after the native curve geometry sprint, plan driving dimensions, geometric/dimensional constraints (coincident, tangent, parallel, perpendicular, equal, etc.), expressions, robust solver diagnostics and an appropriate parametric feature/dependency model. A separate proposal must cover stable sub-geometry references, over/under-constrained sketches, regeneration, edit/undo, file migration, GUI affordances and verified CAM invalidation. Do not build a solver, driving dimension fields, a feature tree or a parametric schema in the native curves sprint. Existing linked features remain supported.

## Deferred interaction and design ideas

Coordinate layout changes with the [workspace plan](workspace.md).

- Wayland: the maximized state is not read from the compositor (under X11 it is, `gui/src/wmstate.rs`, 0.7.5), so a window the compositor maximizes or restores can show the wrong title-bar button there.
- A narrow window (tiled to half the screen, below about 914 points) hides both side panels and cannot show either; a panel could be shown over a narrower drawing.
- macOS (the app runs there; checked by the maintainer): fix a few mouse cursor icons (list to come from the maintainer). The app keeps its own header bar on macOS (no native title bar).
- Maybe later: dimension lines (linear, radius, diameter, angle; display only, attached to their points). Left out for now: operations already group shapes by what is cut.
- Text: manual kerning handles on the canvas.
- Text along an open path.
- **Native curve design and machining accuracy**: the maintainer reversed the inherited decision to defer Bézier/arc editing on 17 December 2026. [Proposed sprint](native-curves.md) after the workspace work: mixed native paths, editable handles and arcs, curve-preserving import and measurable end-to-end CAM accuracy. Implementation needs the sprint authorization and plan decisions; not a redesign of the workspace.
- Other ideas from the feature comparison: nesting that uses the wasted space of an open pocket (nesting by outline, holes cut through included, exists: Modify → Nest on the stock). (More post-processors: the item above. Dogbone and T-bone corners exist: Modify → Fillet and chamfer, and in the box generator.)
- Plotter mode, next: a servo or solenoid pen (`M3 S<angle>` / `M5` as a machine setting); try the pen test on the real machine and adjust the wording.
- Mac: how the all-scroll (four-way) move cursor looks.
- Arrow-key navigation in the tool picker.
- Double-sided work: flip the piece with registration holes or dowels. [STEP import](step-import.md#decisions-for-the-maintainer) (D6) would use it for back-side features.
- Box lids that slide or hinge.
- A colour-blind-safe theme.
- More languages (right-to-left and CJK out of scope for now; see docs/translating.md).
- More project templates alongside [the built-in samples](../features/getting-started.md#sample-projects) and [the example gallery](../../website/gallery.html), plus a short manual with videos.
- [Linked design features](automation.md#linked-design-features) for tile fills, inlays, fillets, and offsets. The sign workflow illustrates the proposal across desktop and headless editing.
