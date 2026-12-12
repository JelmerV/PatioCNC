#!/bin/sh
# Builds PatioCNC-<version>-macos.dmg (universal: Apple silicon + Intel). Run on a Mac, from the repo root.
# Needs Xcode command line tools and rustup. The app is ad-hoc signed, not notarized (see README).
set -e
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' gui/Cargo.toml | head -1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release -p patiocnc-gui --target aarch64-apple-darwin
cargo build --release -p patiocnc-gui --target x86_64-apple-darwin

APP=target/dmg/PatioCNC.app
rm -rf target/dmg && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/patiocnc" \
  target/aarch64-apple-darwin/release/patiocnc target/x86_64-apple-darwin/release/patiocnc
strip "$APP/Contents/MacOS/patiocnc"

# icon: .icns from the PNGs in assets/icons
IS=target/patiocnc.iconset
rm -rf "$IS" && mkdir -p "$IS"
for s in 16 32 128 256 512; do cp "assets/icons/patiocnc-$s.png" "$IS/icon_${s}x${s}.png"; done
cp assets/icons/patiocnc-32.png  "$IS/icon_16x16@2x.png"
cp assets/icons/patiocnc-64.png  "$IS/icon_32x32@2x.png"
cp assets/icons/patiocnc-256.png "$IS/icon_128x128@2x.png"
cp assets/icons/patiocnc-512.png "$IS/icon_256x256@2x.png"
iconutil -c icns "$IS" -o "$APP/Contents/Resources/patiocnc.icns"
# the .patio document icon, the same way (Finder shows it on project files; Info.plist names it twice below)
DS=target/patiocnc-project.iconset
rm -rf "$DS" && mkdir -p "$DS"
for s in 16 32 128 256 512; do cp "assets/icons/patiocnc-document-$s.png" "$DS/icon_${s}x${s}.png"; done
cp assets/icons/patiocnc-document-32.png  "$DS/icon_16x16@2x.png"
cp assets/icons/patiocnc-document-64.png  "$DS/icon_32x32@2x.png"
cp assets/icons/patiocnc-document-256.png "$DS/icon_128x128@2x.png"
cp assets/icons/patiocnc-document-512.png "$DS/icon_256x256@2x.png"
iconutil -c icns "$DS" -o "$APP/Contents/Resources/patiocnc-project.icns"

cp LICENSE THIRD-PARTY-LICENSES.txt "$APP/Contents/Resources/"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>PatioCNC</string>
  <key>CFBundleDisplayName</key><string>PatioCNC</string>
  <key>CFBundleIdentifier</key><string>io.github.jelmerv.patiocnc</string>
  <key>CFBundleExecutable</key><string>patiocnc</string>
  <key>CFBundleIconFile</key><string>patiocnc</string>
  <key>CFBundleVersion</key><string>$VER</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleDocumentTypes</key><array><dict>
    <key>CFBundleTypeName</key><string>PatioCNC project</string>
    <key>CFBundleTypeRole</key><string>Editor</string>
    <key>CFBundleTypeIconFile</key><string>patiocnc-project</string>
    <key>LSHandlerRank</key><string>Owner</string>
    <key>LSItemContentTypes</key><array><string>io.github.jelmerv.patiocnc.project</string></array>
  </dict><dict>
    <key>CFBundleTypeName</key><string>PutiaCNC project</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>CFBundleTypeExtensions</key><array><string>putia</string><string>putiacnc</string></array>
  </dict></array>
  <key>UTExportedTypeDeclarations</key><array><dict>
    <key>UTTypeIdentifier</key><string>io.github.jelmerv.patiocnc.project</string>
    <key>UTTypeDescription</key><string>PatioCNC project</string>
    <key>UTTypeIconFile</key><string>patiocnc-project</string>
    <key>UTTypeConformsTo</key><array><string>public.json</string></array>
    <key>UTTypeTagSpecification</key><dict>
      <key>public.filename-extension</key><array><string>patio</string></array>
      <key>public.mime-type</key><string>application/x-patiocnc-project</string>
    </dict>
  </dict></array>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP"

# disk image: the app, an Applications shortcut, and the licence files
cp LICENSE THIRD-PARTY-LICENSES.txt target/dmg/
ln -s /Applications target/dmg/Applications
OUT="PatioCNC-$VER-macos.dmg"
rm -f "$OUT"
hdiutil create -volname "PatioCNC $VER" -srcfolder target/dmg -ov -format UDZO "$OUT"
echo "Built $OUT"
