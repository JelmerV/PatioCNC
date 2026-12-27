# Installing PatioCNC on Windows

## What you get

The releases page carries two files for Windows:

| File | What it is |
|---|---|
| `PatioCNC-<version>-windows-x86_64.msi` | the installer: adds PatioCNC to the Start menu, lists it in *Apps & features* (where it can be removed again), registers `.patio` projects (a PatioCNC document icon in Explorer; double-click opens them in PatioCNC), and installs the icon, README, licence and third-party notices next to `PatioCNC.exe` |
| `PatioCNC-<version>-windows-x86_64.zip` | the portable form, for a USB stick or a folder you keep yourself: unzip it and run `PatioCNC.exe`. Nothing is installed and nothing is registered |

Both hold the same programme. The installer puts it in `C:\Program Files\PatioCNC` for every account on the computer
(the setup asks where, and can be pointed at another folder). It needs no other runtime and no administrator beyond the
usual "do you want to allow this app to make changes" prompt.

## How to install

1. Download `PatioCNC-<version>-windows-x86_64.msi` from the [releases page](https://github.com/JelmerV/PatioCNC/releases).
2. Double-click it. Accept the licence, choose the folder, click *Install*.
3. On a fresh interactive installation, leave *Launch PatioCNC* checked to open the app when you click *Finish*.
   If the option is unavailable or you want to start later, open *PatioCNC* from the Start menu.
4. On first launch, choose a language and try *Explore a sample* for a 3D preview, set up your machine,
   open a project or start with a blank drawing. You can return to machine setup from *Help → Setup assistant*.
   Check the real machine, stock, zero, tools and feeds before cutting. A preview cannot validate a physical setup.

PatioCNC appears in the Start menu, and `.patio` files get its document icon. Nothing else is added: no desktop shortcut,
   no `PATH` entry, no background service. If Explorer still shows the old icon, sign out and in again or restart Explorer.

To remove it, use *Settings → Apps → Installed apps → PatioCNC → Uninstall*, or *Apps & features* on Windows 10. The
uninstaller removes the programme, the Start-menu entry and the `.patio` file type; project files, tool libraries and settings you made in the app
stay where they are, and a later install finds them again.

## The installer is not signed

The `.msi` is built unsigned: the project does not have a code-signing certificate. Windows SmartScreen will therefore
warn the first time the file is opened ("Windows protected your PC"). That is expected for this installer. Choose *More
info*, check that the file came from this repository's releases page, and then *Run anyway*.

Unsigned means two things in practice: SmartScreen shows the warning, and the publisher name in the prompt is not
verified. It does not mean the file was altered. If you would rather not run an installer at all, the portable zip is the
same programme without the Start-menu entry and the uninstaller.

## How the installer is built

`packaging/windows/patiocnc.wxs` is the installer definition, in the WiX Toolset v3 dialect, and `packaging/build-msi.sh`
builds it. The release workflow's `windows-msi` job (in `.github/workflows/release.yml`, on `windows-latest`) runs that
script after `cargo build --release -p patiocnc-gui` and attaches the result to the same draft release as the zip.

- **WiX v3** (`candle.exe` and `light.exe`), not v4/v5 and not NSIS. The `windows-latest` image carries WiX Toolset
  3.14.1.8722, and the workflow pins the Chocolatey package `wixtoolset` at 3.14.1 so the build does not depend on the
  image, which keeps it reproducible and needs no paid service. v4/v5 arrive through `dotnet tool install --global wix`,
  which needs the .NET SDK tool path set up and a move to a different source dialect for no gain here; NSIS is a fine
  tool but makes an `.exe`, not an `.msi`.
- WiX v3 has no `wix build` command; that is v4. The script therefore runs `candle` (compile) and then `light` (link),
  which is how a v3 build works.
- The version comes from `gui/Cargo.toml`, the same place the zip and the other builds read it.
- The `UpgradeCode` in the `.wxs` must never change: it is how a newer installer recognises and replaces an older one.

## Verifying the package

The release workflow silently installs and uninstalls the MSI on its Windows
runner. It checks the installed executable, documentation, Start menu shortcut and `.patio` file type
(extension, document icon, Open command), and compares the icons Windows shows for the program, the shortcut,
*Installed apps* and a `.patio` file with the ones in `assets/`. Then it checks that uninstall removes all of them.

To verify a pushed branch and download its MSI and Windows Installer logs from
Actions, dispatch the release workflow in MSI-only mode.

```sh
gh workflow run release.yml --ref BRANCH -f draft=false -f msi_only=true
```

The [interactive Windows checklist](plans/windows-onboarding.md#windows-check) covers first launch, account identity,
display scaling and maintenance. Run it on a Windows desktop before publishing. The silent smoke test cannot check these.

The WiX dialog and banner use the same mark and engraved sample as the app. Regenerate the checked-in bitmaps
with `bash packaging/windows/artwork.sh` after changing those assets. The optional launch runs from the client
Finish button via WixUtilExtension. It has no entry in the elevated installation sequence.
