#!/bin/sh
# Builds patiocnc-<version>-x86_64.AppImage. Needs appimagetool (https://github.com/AppImage/appimagetool)
# on PATH or in $APPIMAGETOOL, and zsyncmake (package zsync) for the .zsync file. Run from the repository root.
set -e
VER=$(sed -n 's/^version = "\(.*\)"/\1/p' gui/Cargo.toml | head -1)
cargo build --release -p patiocnc-gui
T="${CARGO_TARGET_DIR:-target}"
A="$T/patiocnc.AppDir"
rm -rf "$A"
mkdir -p "$A/usr/bin" "$A/usr/share/licenses/patiocnc" "$A/usr/share/applications" "$A/usr/share/icons/hicolor/256x256/apps" "$A/usr/share/icons/hicolor/256x256/mimetypes"
cp "$T/release/patiocnc" "$A/usr/bin/patiocnc" && strip "$A/usr/bin/patiocnc"
cp LICENSE THIRD-PARTY-LICENSES.txt "$A/usr/share/licenses/patiocnc/"
# appimagetool wants usr/share/metainfo/<name of the .desktop file>.appdata.xml, and appstreamcli wants the file name to be the component's id,
# so the desktop file, the metainfo and the icon all go by the id (io.github.jelmerv.patiocnc, this fork's, so that it does not collide with
# an upstream PutiaCNC); the metainfo's launchable names that desktop file
ID=io.github.jelmerv.patiocnc
cp "packaging/$ID.desktop" "$A/$ID.desktop"
cp "packaging/$ID.desktop" "$A/usr/share/applications/$ID.desktop"
mkdir -p "$A/usr/share/metainfo" && cp "packaging/$ID.metainfo.xml" "$A/usr/share/metainfo/$ID.appdata.xml"
mkdir -p "$A/usr/share/mime/packages"
cp packaging/patiocnc-project.xml "$A/usr/share/mime/packages/"
cp assets/icons/patiocnc-256.png "$A/$ID.png"
cp assets/icons/patiocnc-256.png "$A/usr/share/icons/hicolor/256x256/apps/$ID.png"
# the .patio document icon that patiocnc-project.xml names (desktop integration tools install it with the mime type)
cp assets/icons/patiocnc-document-256.png "$A/usr/share/icons/hicolor/256x256/mimetypes/$ID.project.png"
# The windowing libraries the program loads at run time (winit opens them with dlopen, so ldd does not list them).
# Bundled so that the AppImage starts on a system that lacks them; a few are on every desktop, these often are not.
mkdir -p "$A/usr/lib"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
  path=$(ldconfig -p | awk -v l="$lib" '$1 == l && /x86-64/ { print $NF; exit }')
  [ -n "$path" ] || { echo "error: $lib not found on this system, cannot bundle it" >&2; exit 1; }
  cp -L "$path" "$A/usr/lib/$lib"
done
printf '#!/bin/sh\nHERE="$(dirname "$(readlink -f "$0")")"\nexport LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"\nexec "$HERE/usr/bin/patiocnc" "$@"\n' > "$A/AppRun"
chmod +x "$A/AppRun"
# -u embeds the update information (AppImageUpdate reads it) and writes the .zsync file next to the AppImage; both go on the release
ARCH=x86_64 "${APPIMAGETOOL:-appimagetool}" -u "gh-releases-zsync|JelmerV|patiocnc|latest|patiocnc-*x86_64.AppImage.zsync" "$A" "patiocnc-$VER-x86_64.AppImage"
