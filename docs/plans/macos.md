# PatioCNC on macOS

A MacBook user should be able to install the downloaded app, finish setup, navigate a drawing without a mouse, preview it and reopen the saved project from Finder. An external mouse should still work when plugged in halfway through a job.

This proposal follows the [product plan](product.md) and keeps the custom header. It leaves project formats, CAM, machine settings and G-code unchanged. It introduces no separate Mac edition. The [signing procedure](../macos-notarization.md) owns certificate and notarization details.

## Order and decisions

Start M1 and M2 independently. M3 follows M2, then M4 shares the application event loop with M3. M5 can follow M1 independently of GUI work. Run the final walkthrough on the combined candidate. Recheck open PRs at claim time. Coordinate canvas and shortcut edits with workspace #353 and curves #356, and release edits with #378. Keep one writer at a time for the shared files, including translations.

Proposed defaults below need Mac evidence. The maintainer decides whether to fund Developer ID signing, require a Mac CI job and pursue a system menu bar. Native title bars would reopen the existing product decision. No Apple account is needed for navigation or setup work.

Copy each [work contract](../engineering/development.md#work-contract) into the implementation PR, filling the base and overlap at claim time and evidence at completion. All steps expect zero golden drift.

## M1 Installation and release checks

Put the Mac download instructions beside the download. Distinguish the ready-to-run universal DMG from source builds. Show how to mount, drag to Applications, eject and launch. Check both architecture slices and deployment targets against the minimum in Info.plist before advertising a version. Explain the current ad-hoc signature and link to Apple's version-specific Privacy & Security guidance for a verified download. Never recommend disabling Gatekeeper.

Reuse the existing macOS job in Tests. Measure failures and runner minutes on representative changes before proposing a required check. Start with a scheduled or path-filtered run covering GUI tests and a universal bundle smoke check. Keep manual dispatch as a fallback if runner capacity is limited. Record the OS, chip and exact build in release evidence.

```text
Target:      main
Base:        <origin/main SHA at claim>
Scope:       Document installation and exercise macOS CI without changing signing.
Owns:        README.md, website/index.html, docs/engineering/releases.md, .github/workflows/ci.yml. Reconcile #378 first.
Depends on:  none
Plan:        docs/plans/macos.md#m1-installation-and-release-checks
Acceptance:  Check download steps against a clean install, verify workflow triggers and both slices. No golden drift.
Verify:      ci
Evidence:    <candidate SHA, commands, results, hardware and skips>
```

## M2 Navigation with a trackpad and mouse

Today both views use vertical smooth scroll for zoom. Pinch already zooms about the pointer. Inspect what the pinned egui and winit versions actually deliver on a Mac before changing defaults. Compare horizontal, diagonal and inertial scroll, pinch, a wheel mouse and a high-resolution mouse. Check whether event units and phases survive translation. Pixel units alone cannot identify a device.

| Input over the view | Design | 3D preview |
|---|---|---|
| Two-finger scroll | Pan on both axes | Move the camera target in the view plane |
| Pinch or wheel | Zoom about pointer | Zoom about pointer |
| Primary drag | Current tool or selection | Orbit |
| Space held before primary drag | Pan | Pan |
| Middle or secondary drag | Keep pan | Keep pan, including Shift + primary drag |
| Secondary click without drag | Preserve context actions | Preserve existing click behavior |

Offer Automatic, Mouse and Trackpad in Preferences only where they differ. Automatic uses reliable per-event distinctions when available. For ambiguous input preserve wheel zoom and expose Trackpad to map smooth scrolling to pan. Keep discrete wheel zoom where distinguishable. If automatic detection proves unreliable, ship the two explicit modes with Mouse as the existing default. Store the choice locally. Keep other platforms' defaults.

Share one input mapping between canvas and preview. Use OS scroll direction once. Consume each event once, including modifier-wheel zoom. Scope motion to the hovered view and stop momentum from leaking across panels. Capture Space only outside text fields, dialogs and active tool drags. Release on button up, focus loss or cancellation. Never start a selection, move geometry, add undo history or mark the project dirty while panning.

Extend pointer-anchor tests in zoomcard and exercise both handlers with diagonal motion, zoom limits, duplicate zoom sources, focus loss and panels under the pointer. Test switching devices mid-session. Revert to the existing scroll mapping if the new route interferes with drawing.

```text
Target:      main
Base:        <origin/main SHA at claim>
Scope:       Map navigation input without changing tool semantics.
Owns:        gui/src/{canvas,view3d.rs,zoomcard.rs,prefs.rs,prefwin.rs}, locales, docs/features/interface.md. Coordinate #353 and #356.
Depends on:  none
Plan:        docs/plans/macos.md#m2-navigation-with-a-trackpad-and-mouse
Acceptance:  Pass mapping, focus and pointer tests, then verify both devices on Mac. No golden drift.
Verify:      shared contract
Evidence:    <candidate SHA, commands, results, hardware and skips>
```

## M3 First launch and everyday commands

Reuse Setup and the quick tour. Add a skippable navigation example reflecting M2 and a link to the preference. Keep existing users' setup completion and machine choices intact. Show where libraries live and how to recover from denied access by choosing another folder or retrying. Avoid requesting broad disk access.

Derive labels from actual bindings in menus, shortcut help, palette, tour and tooltips. Check Command for New, Open, Save, Save As, Undo, Redo and Settings, including Shift variants and localized keyboards. Preserve text editing and distinguish Control-click from Command-click. Check cursor icons against the maintainer's reported examples when available. Keep the custom header and test resizing, maximize, fullscreen and restoring across Retina and external displays. If platform labels regress, revert the formatter separately from setup content.

```text
Target:      main
Base:        <origin/main SHA at claim>
Scope:       Teach navigation and align shortcut labels without changing window ownership.
Owns:        gui/src/{setup.rs,tour.rs,shortcuts.rs,csd.rs,app/actions*}, locales. Serialize with M2 and workspace edits.
Depends on:  M2
Plan:        docs/plans/macos.md#m3-first-launch-and-everyday-commands
Acceptance:  Test fresh and returning profiles, translated hints and text focus. Run the display walkthrough. No golden drift.
Verify:      shared contract
Evidence:    <candidate SHA, commands, results, hardware and skips>
```

## M4 Finder and application lifecycle

The bundle declares project types. Verify Finder double-click on cold launch and while running, Open With, Dock drop and in-window drop before adding any event bridge. Trace startup arguments and dropped files in main.rs. Route missing events through the existing open flow exactly once, including during setup. Test spaces, Unicode, inaccessible files, duplicate deliveries and a second open with unsaved edits. Cancel or failed save must leave the current document intact. Preserve intentional reopens.

Check Command-W, Command-Q, Dock reopen and cancellation during save. Decide how closing the last window should work before changing process lifetime. If a native menu is approved, reuse app actions and enabled states for About, Settings, Hide, Quit, File and Edit. Avoid double dispatch with in-app shortcuts. Keep native integration isolated so it can be removed while File → Open continues to work.

```text
Target:      main
Base:        <origin/main SHA at claim>
Scope:       Verify and fix file delivery and lifecycle without changing project serialization.
Owns:        gui/src/{main.rs,app,csd.rs}, gui/Cargo.toml, Cargo.lock, packaging/build-dmg.sh if needed. Serialize bundle edits with M5.
Depends on:  M3
Plan:        docs/plans/macos.md#m4-finder-and-application-lifecycle
Acceptance:  Test open events and save cancellation, then exercise Finder and Dock on Mac. No golden drift.
Verify:      integration
Evidence:    <candidate SHA, commands, results, hardware and skips>
```

## M5 Developer ID distribution

After the maintainer supplies enrollment, certificate and protected release credentials, rehearse the [notarization procedure](../macos-notarization.md) on a private candidate. Restrict signing to trusted release jobs, use a temporary keychain and clean up even on failure. Sign the universal app with hardened runtime and timestamp, verify it, build and sign the DMG, submit to Apple, check acceptance, staple and validate. Compute published checksums after stapling.

Test a browser download on a clean Mac online and offline. Verify Gatekeeper assessment and launch from Applications without overrides. Check the update link selects that same artifact. Hold promotion on failure and retain the prior known-good release. Keep ad-hoc development builds clearly labeled. Update the download instructions only when the corresponding release ships.

```text
Target:      main
Base:        <origin/main SHA at claim>
Scope:       Sign and notarize trusted releases without exposing credentials to PR jobs.
Owns:        packaging/build-dmg.sh, .github/workflows/release.yml, docs/macos-notarization.md, docs/engineering/releases.md, README.md, website/index.html. Coordinate #378 and M4.
Depends on:  M1 and maintainer credentials
Plan:        docs/plans/macos.md#m5-developer-id-distribution
Acceptance:  Verify signature, ticket, final checksum, clean launch and failure blocking promotion. No golden drift.
Verify:      ci
Evidence:    <candidate SHA, commands, results, hardware and skips>
```

## Release walkthrough

Use a fresh account and an existing profile. Record pass, failure or untested for each OS, architecture, display and input device. A universal binary check alone gives no evidence of an Intel launch.

1. Download, install and launch. Record any security prompt. Complete or skip Setup and reopen without a repeated wizard.
2. Open a sample, draw, pan, pinch, switch to a mouse, edit a dimension and undo. Check that panel scrolling leaves the drawing still.
3. Move between displays, check pointer alignment and calibrated 100% scale, orbit and pan the preview, then export to a writable folder. Test a denied location and recovery. No machine run is required.
4. Save, reopen from Finder, cancel a replacement with unsaved edits, then quit and relaunch. Check project data, preferences and window placement.
