# Windows installation and first launch

O1, O2 and O3 are built and on `main` (#383, #384, #394). What is left is the [Windows check](#windows-check) by hand on a real desktop; no Windows test pass is claimed. The [release checks](product.md#release-checks-after-rename) still apply.

**Goal.** From clicking Finish, a curious new user can see the engraved name plate and find its 3D toolpath preview within a minute, without knowing a controller or feed rate. A machine owner can go straight to setup. Someone double-clicking a project gets that project.

## What to keep

The [MSI](../windows.md) already installs for all users, provides a Start menu entry and registers .patio files. Keep the folder choice, licence, portable ZIP, upgrade identity and clean uninstall. Keep the existing language picker, machine search, controller details, tool choices, quick tour and generated samples. Use the same first-launch experience on all desktop platforms. Only the installer work is Windows-specific.

The review of 73824d09 found a stock WiX InstallDir wizard with no launch action. The app opens a five-step assistant when setup_done is absent or false. Its last page shows success before applying anything. Escape and Close both call skip_setup, which permanently suppresses the prompt. The release smoke test uses /qn and never exercises these interactions.

## Proposed experience

Use the same PatioCNC mark and a real rendering of the name plate in the MSI artwork and welcome screen. Show the engraving and a short section of the toolpath. Keep the copy as live text. Use the app's typography, colours and focus states in the app and native Windows controls in the installer.

| Entry | What the person sees | Result |
|---|---|---|
| Fresh interactive install | “Install PatioCNC” with the destination, all-user scope, Start menu and project association explained before Install | On success, “Launch PatioCNC” is checked. Finish respects the choice. |
| First ordinary start | “Welcome to PatioCNC” with language selection and three choices | No machine details required to proceed |
| **Explore a sample** (primary) | “See how a name plate is engraved. No machine needed.” | Open an editable, unsaved name plate through the existing sample action. Point to Preview and offer the quick tour. |
| **Set up my CNC machine** | “Choose your machine, controller and tools.” | Open the existing assistant. End with “Review your setup” and “Apply setup”. Offer a sample or tour after success. |
| **Open a project** | Standard file picker | Open through the usual file and tool checks. Cancel returns to Welcome. |
| **Start with a blank project** (secondary link) | Empty canvas with Draw, Import and Sample projects | Leave setup available under Help → Setup assistant. |

Keep examples under Generate → Sample projects everywhere, including tooltips. Explain that the sample uses example settings and that the user must check the actual machine, stock, zero, tools and feeds before cutting. Preview cannot validate a physical setup. Keep existing export checks and warnings. No changes to G-code, project formats, sample geometry, telemetry or update policy.

## Ordered increments

Run the combined [Windows check](#windows-check) on the release candidate.

### O1 Protect existing setups

**Done** together with this plan, in `gui/src/main.rs` and `gui/src/setup.rs`.

Separate “show onboarding” from “may replace defaults”. Startup imports PutiaCNC settings before checking the completion flag. Settings can be missing or unreadable while machine folders and tool libraries survive. Only replace known fresh defaults. Treat imported, restored, unreadable or uncertain state as existing data. Reuse the additive setup path for existing configurations and show what will be added. Opening or dismissing the assistant must never select a new machine or modify an open document.

Give recovery and explicit file arguments priority over onboarding. Preserve existing prompts for missing tools and posts. If an open fails, show the error and a way back. Test with temporary config folders, including multiple machines and custom tools. Compare saved contents after restart. If this change regresses, disable automatic setup and retain the additive Help path until fixed.

~~~text
Target:      main
Base:        origin/main SHA at claim
Scope:       Protect existing configurations and file opens without changing project storage.
Owns:        gui/src/main.rs, gui/src/setup.rs, gui/src/prefs.rs, gui/src/toolmgr/config.rs and related GUI tests. Rebase after #353 for main.rs.
Depends on:  Planning PR
Plan:        docs/plans/windows-onboarding.md#o1-protect-existing-setups
Acceptance:  Fresh defaults, imported setup, missing or broken settings, recovery, file argument and repeat setup survive restart. Golden drift: none.
Verify:      shared contract
Evidence:    Record SHA, focused setup and persistence tests, matrix results and skips.
~~~

### O2 Welcome and setup

**Done** (#383, #394), in `gui/src/setup.rs` and `gui/src/setup/welcome.rs`. *Do not show again*, the offer of the tour beside the first sample, and a start that counts after Welcome was closed came later. The timed task with a new user is part of the Windows check.

Keep the existing preference for suppressing automatic prompts. A successful sample or project open, explicit blank start, explicit “Don't show again” or completed setup suppresses Welcome on subsequent starts. Exploring never counts as permission to replace libraries. Escape or Close dismisses Welcome for this session only. In setup, Back retains choices. Cancel returns to the caller without applying them. Closing a nested picker dismisses that picker first. Reopening from Help stays additive. Show success only after applying the choices and surface any save failure.

Use existing actions and translation keys where possible. On narrow windows collapse the fixed brand panel before sacrificing form width. Keep navigation reachable by keyboard, with visible focus and scrolling for long forms. Check every supported language, light and dark themes and the smallest supported window. Correct the setup screenshot instructions in [testing](../testing.md) to cover all five steps. Roll back the welcome view independently while retaining O1.

~~~text
Target:      main
Base:        origin/main SHA at claim
Scope:       Welcome choices, setup review, dismissal, guidance and translations. No installer changes.
Owns:        gui/src/main.rs, gui/src/setup*, gui/src/app/, GUI tests, locales and docs/testing.md. Serial with O1. Reconcile workspace actions with #353 and translations with #379.
Depends on:  O1
Plan:        docs/plans/windows-onboarding.md#o2-welcome-and-setup
Acceptance:  Test every entry, cancellation, retry, second start and Help. Inspect screenshots at each step and run the timed sample task. Golden drift: none.
Verify:      shared contract
Evidence:    Record SHA, GUI tests, locale checks, screenshots, timing and skips.
~~~

### O3 Installer and handoff

**Done** (#383). The interactive launch and its account are still to be tried on Windows.

Use WiX v3 dialog and banner assets and a Finish checkbox for successful fresh, full-UI installs. Launch once as the interactive user with normal privileges, including when another account supplied administrator credentials. Never start the app during silent or passive installs, upgrades, repairs, cancellation, failure or removal. Keep a visible Start menu instruction if launch is declined or unavailable. If a normal-user launch cannot be guaranteed, omit the checkbox and use that instruction alone.

Keep the unsigned download notice accurate before installation. Remove SmartScreen bypass advice from the licence panel. Keep GPL and third-party notices. Signing the executable and MSI needs a separate maintainer decision on publisher, cost and credential handling. Choose installer languages separately based on translation and Windows test coverage. Neither decision changes the app's language support.

~~~text
Target:      main
Base:        origin/main SHA at claim
Scope:       Brand WiX, add optional launch and verify installation modes. No signing or runtime changes.
Owns:        packaging/windows/, packaging/build-msi.sh, .github/ci/smoke-msi.ps1 and docs/windows.md. Leave release.yml to #378.
Depends on:  Planning PR
Plan:        docs/plans/windows-onboarding.md#o3-installer-and-handoff
Acceptance:  Existing MSI checks pass, unattended runs launch nothing and the Windows check confirms the interactive identity. Golden drift: none.
Verify:      integration
Evidence:    Record SHA, MSI-only workflow URL, installer logs, Windows results and skips.
~~~

## Windows check

Run the baseline on the current release candidate and repeat on the proposed build. Use a disposable Windows profile and the [MSI-only workflow](../windows.md#verifying-the-package). Record build SHA, Windows version, display size and scale, locale, account type, screenshots and observed results in the PR. Mark untested cases explicitly. Keep the existing automated install, icon, association and uninstall checks.

1. Download through a browser. Record the actual SmartScreen and publisher prompts. Check the artwork, licence, folder chooser, Back, cancellation and UAC refusal. Confirm no launch or partial shortcut after cancellation.
2. Install to the default folder and a path with spaces. Try checked and unchecked Finish on separate fresh installs. Verify process count, user, elevation and config location. Repeat with a standard account and separate administrator credentials.
3. At 100%, 125%, 150% and 200% scaling check the wizard and app for clipped fields, inaccessible buttons and keyboard traps. Include a small laptop display and a long translation. Check the tour against the current workspace.
4. Ask a new user to preview the engraving without help. Time Finish to visible preview. Record the first hesitation, elapsed time and whether they can explain what still needs checking before cutting. Treat one minute as a design target. Never run a machine for this task.
5. Exercise setup with a listed machine and Other, inches and a millimetre-only controller. Check Back, Escape, Close, Apply and restart. From a fresh profile double-click a .patio file and verify its contents and unsaved state remain intact.
6. Upgrade, repair, uninstall and reinstall with saved settings and projects. Check preservation, shortcut and file association behaviour, and absence of unexpected launches. Run silent and passive installs separately. Report any lost data, wrong-account launch or inaccessible completion control as a release blocker.
