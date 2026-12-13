# Product follow-ups and deferred ideas

These are constraints and options for future work, not a release commitment. Keep sender, homing and probing outside the application. Treat hardware claims separately from successful export.

## Safety and machine validation

- Try the recent changes on real projects: operation eye, clamp fold and hide, warning signs in 3D, tool dialogs closing on Esc / right-click.
- Air cut on the real GRBL 1.1 machine (nothing has been cut yet).
- **TX-35 checks on the machine** (`examples/machines/tx35/README.md`, "Before the first cut"): the controller's assumptions, the
  work area and rapid rate set (placeholders today), the rack and the `H` registers, an air cut 20 mm above the stock with the offsets
  active, then two tools on scrap. Outcome: not reported yet (the maintainer fills this in).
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
- TwoTrees, OpenBuilds LEAD and Stepcraft. Find accessible maker pages to cite.
- Makera Carvera. Support its Smoothieware-based firmware and M6 tool changes first.
- Onefinity. Support its Redline controller first.
- VEVOR Mach3 models, including the 6040 4-axis. Existing VEVOR entries cite the maker's pages.

## Release checks after rename

Check GitHub redirects, latest-release API and AppImage zsync on a real release. Rehearse artifact-only builds, installation and setup migration with old files retained. Review remaining old names for compatibility or attribution. Pages remains a separate [publishing decision](../engineering/website.md). Review Italian copy and complete Dutch and German coverage with native speakers.

- Check the setup assistant and the quick tour on macOS and Windows (only tested on Linux so far).
- Number fields, done properly (issue #11, closed by the maintainer; the root fix is still to do): today a field that is too narrow for its value makes the text smaller and then drops decimals (0.7.2), and the inch fields were widened card by card. A real fix means rethinking the panels so every length field has room for a value like 12.3456 or 12 63/64 at full size in every language: fewer fields per row, or fields that take the row's width as in the Stock, Clamps and Imported cards. Rows still tight in inches: Depth / Pass in Italian, the tabs row. In mm the same fields are narrow too (3.17 already shows smaller): once they have room, Decimals in millimetres can offer 3.
- Update eframe (0.27, with winit 0.29): its macOS dependency objc2 0.4 does not compile with Rust 1.100, so the macOS jobs of the release and screenshots workflows are pinned to Rust 1.99.1 (`.github/workflows/release.yml`, `screenshots.yml`). After the update, go back to `stable` there. A big step: egui and its widgets change between versions, so every panel and the layout test (`layout_tests`) need a look.
- macOS notarization: the procedure is written down in `docs/macos-notarization.md`. It needs a paid Apple Developer Program
  membership and a Developer ID Application certificate, and the release workflow is not changed yet (check open PRs that touch
  `.github/workflows/release.yml` before adding the signing and notarization steps to the `macos-dmg` job).
- Haiku port (idea, low priority): Rust has a Tier 3 `x86_64-unknown-haiku` target, but eframe/winit has no Haiku backend as far as I know, so the GUI would need an SDL-style windowing layer, and file dialogs and clipboard would need Haiku replacements. The core crate and `patio-gcode` might build as they are; untested.
- Raspberry Pi / ARM64 Linux (Pi 4 and 5, 64-bit OS). The [ARM64 feasibility report](../arm64.md#what-was-tried) records a successful core type-check for `aarch64-unknown-linux-gnu`. The GUI check needs target OpenSSL headers, and linking needs a cross toolchain and sysroot. A native build and GUI smoke test on a Pi are still open.
- Distribution — Windows MSI. The WiX v3 installer and `windows-msi` job are in place. CI checks silent installation and removal. Try the interactive installer and first launch before publishing. See [Windows packaging](../windows.md).
- Distribution — Flatpak. Pin a release tag and submit to Flathub. CI builds the bundle with offline Cargo and smoke-tests the launch. See [Flatpak packaging](../flatpak.md).

## Flute polish

Add per-path flip (which end a taper's `in` is on), the canvas showing the side offset before generating, a "Fluted column" sample. Verify generation and independent readback for the sample.

## Later (not scheduled)

- **Rotary axis**: wrap X (or Y) round a cylinder of the stock's diameter and write A. The sampler already gives `[s, depth,
  offset]`, so a rotary column is a different mapping of the same points to machine axes, done in the strategy and not in
  `flute.rs`.
- **Keyframes**: `Profile::Points { pts: [(fraction, depth)] , curve }`, drawn on the side-view preview.
- **Depth from a picture** along the path.

## Deferred interaction and design ideas

Coordinate layout changes with the [workspace proposal](workspace.md).

- Wayland: the maximized state is not read from the compositor (under X11 it is, `gui/src/wmstate.rs`, 0.7.5), so a window the compositor maximizes or restores can show the wrong title-bar button there.
- A narrow window (tiled to half the screen, below about 914 points) hides both side panels and cannot show either; a panel could be shown over a narrower drawing.
- macOS (the app runs there; checked by the maintainer): fix a few mouse cursor icons (list to come from the maintainer). The app keeps its own header bar on macOS (no native title bar).
- Maybe later: dimension lines (linear, radius, diameter, angle; display only, attached to their points). Left out for now: operations already group shapes by what is cut.
- Text: manual kerning handles on the canvas.
- Text along an open path.
- Bezier and arc node editing: on hold. Judged messy for the users PatioCNC is for; Smooth and Simplify cover the common cases.
- Other ideas from the feature comparison: nesting that uses the wasted space of an open pocket (nesting by outline, holes cut through included, exists: Modify → Nest on the stock). (More post-processors: the item above. Dogbone and T-bone corners exist: Modify → Fillet and chamfer, and in the box generator.)
- Plotter mode, next: a servo or solenoid pen (`M3 S<angle>` / `M5` as a machine setting); try the pen test on the real machine and adjust the wording.
- Mac: how the all-scroll (four-way) move cursor looks.
- Arrow-key navigation in the tool picker.
- Double-sided work: flip the piece with registration holes or dowels.
- Box lids that slide or hinge.
- A colour-blind-safe theme.
- More languages (right-to-left and CJK out of scope for now; see docs/translating.md).
- More project templates alongside [the built-in samples](../features/getting-started.md#sample-projects) and [the example gallery](../../website/gallery.html), plus a short manual with videos.
- [Linked design features](automation.md#linked-design-features) for tile fills, inlays, fillets, and offsets. The sign workflow illustrates the proposal across desktop and headless editing.
- Low priority, not worth an upgrade on its own: in egui 0.27 a disabled widget takes the Tab focus for one frame and drops it, so Tab cannot get past a greyed-out button (the Operations panel's controls are out of reach by keyboard while no shapes are selected). Left as it is. If egui is upgraded for another reason, check whether the newer version fixes it and test Tab in the Operations panel with nothing selected and in a dialog with a disabled button. (A vendored egui with a one-line change in `create_widget`, skipping `interested_in_focus` for a disabled widget, would also fix it.)
