#!/usr/bin/env bash
# Builds PatioCNC-<version>-windows-x86_64.msi. Run on Windows (the release workflow's windows-latest runner), from the
# repository root, after `cargo build --release -p patiocnc-gui`. Needs WiX Toolset v3 on PATH (`candle`, `light`);
# the runner image already carries WiX Toolset 3.14.1.8722, and the workflow pins the Chocolatey package `wixtoolset`
# at 3.14.1 (`choco install wixtoolset --version=3.14.1 -y`) — a no-op on that image, so the build does not depend on
# which WiX the image happens to ship and stays reproducible.
# The installer is NOT code-signed: Windows SmartScreen may warn about it. See docs/windows.md.
set -euo pipefail

VER=$(sed -n 's/^version = "\(.*\)"/\1/p' gui/Cargo.toml | head -1)
EXE=target/release/patiocnc.exe
[ -f "$EXE" ] || { echo "error: $EXE not found; run 'cargo build --release -p patiocnc-gui' first" >&2; exit 1; }

# WiX takes Windows paths; under Git Bash / MSYS the shell's paths are POSIX. cygpath -m gives C:/a/b, which both sides read.
winpath() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi; }

# The .wxs names the files of the staging folder, so the exe is copied under the name the Start-menu shortcut starts
STAGE=target/windows-msi/stage
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp "$EXE" "$STAGE/PatioCNC.exe"
cp LICENSE THIRD-PARTY-LICENSES.txt README.md "$STAGE/"
cp assets/patiocnc-document.ico "$STAGE/patiocnc-document.ico"  # the .patio file icon (ProgId in the .wxs)
cp packaging/windows/license.rtf "$STAGE/license.rtf"

# v3 has no `wix build` (that is v4): the source is compiled with candle and linked with light.
CANDLE=${CANDLE:-candle}
LIGHT=${LIGHT:-light}
OBJ=target/windows-msi
"$CANDLE" -nologo -arch x64 -ext WixUIExtension -ext WixUtilExtension \
  -dArtworkDir="$(winpath "$PWD/packaging/windows")" \
  -dProductVersion="$VER" \
  -dSourceDir="$(winpath "$PWD/$STAGE")" \
  -dIconPath="$(winpath "$PWD/assets/patiocnc.ico")" \
  -dLicenseRtf="$(winpath "$PWD/$STAGE/license.rtf")" \
  -out "$(winpath "$PWD/$OBJ/patiocnc.wixobj")" \
  packaging/windows/patiocnc.wxs

OUT="PatioCNC-$VER-windows-x86_64.msi"
rm -f "$OUT"
"$LIGHT" -nologo -ext WixUIExtension -ext WixUtilExtension -cultures:en-us \
  -loc "$(winpath "$PWD/packaging/windows/en-us.wxl")" \
  -out "$(winpath "$PWD/$OUT")" \
  "$(winpath "$PWD/$OBJ/patiocnc.wixobj")"
echo "Built $OUT"
