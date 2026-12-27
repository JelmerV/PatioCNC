#!/bin/bash
# Called only by the protected release job, after all builds have finished.
set -euo pipefail
umask 077
[[ ${GITHUB_EVENT_NAME:-} == workflow_dispatch && ${GITHUB_REF:-} == refs/heads/main ]] || {
    echo "Signing requires a manual run on main." >&2
    exit 1
}
: "${MAC_CERT_P12:?missing certificate}" "${MAC_CERT_PASSWORD:?missing certificate password}"
: "${MAC_NOTARY_P8:?missing notary key}" "${MAC_KEY_ID:?missing key ID}" "${MAC_ISSUER_ID:?missing issuer ID}"
[[ $# == 1 && -f $1 && $1 == PatioCNC-*-macos.dmg ]] || exit 1
image=$1
app=target/dmg/PatioCNC.app
private=$(mktemp -d "$RUNNER_TEMP/patio-sign.XXXXXX")
keychain="$private/signing.keychain-db"
cleanup() {
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -rf "$private"
}
trap cleanup EXIT
trap 'exit 1' INT TERM
printf '%s' "$MAC_CERT_P12" | base64 -D > "$private/cert.p12"
printf '%s' "$MAC_NOTARY_P8" | base64 -D > "$private/notary.p8"
unset MAC_CERT_P12 MAC_NOTARY_P8
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
# codesign looks for the certificate chain in the search list only
security list-keychains -d user -s "$keychain"
security import "$private/cert.p12" -k "$keychain" -P "$MAC_CERT_PASSWORD" -T /usr/bin/codesign
unset MAC_CERT_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
unset password
identity=$(security find-identity -v -p codesigning "$keychain" | awk '/"Developer ID Application: / {print $2}')
[[ $identity =~ ^[[:xdigit:]]{40}$ ]] || { echo "Expected exactly one Developer ID Application identity." >&2; exit 1; }

sign() {
    codesign --force --keychain "$keychain" --sign "$identity" --timestamp "$@"
}
notarize() {
    if ! xcrun notarytool submit "$1" --key "$private/notary.p8" --key-id "$MAC_KEY_ID" \
        --issuer "$MAC_ISSUER_ID" --wait --timeout 30m --output-format json > "$private/result.json"; then
        # such as a timeout: the submission ID is needed to look it up later
        cat "$private/result.json"
        exit 1
    fi
    plutil -extract id raw "$private/result.json"
    [[ $(plutil -extract status raw "$private/result.json") == Accepted ]] || {
        echo "Apple did not accept the submission. Check the submission ID above." >&2
        exit 1
    }
    xcrun stapler staple "$2"
    xcrun stapler validate "$2"
}

# Staple the app too, so it retains its own ticket when copied out of the disk image.
sign --options runtime "$app"
codesign --verify --deep --strict --verbose=2 "$app"
ditto -c -k --keepParent "$app" "$private/app.zip"
notarize "$private/app.zip" "$app"
spctl --assess --type execute --verbose=2 "$app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
hdiutil create -volname "PatioCNC $version" -srcfolder target/dmg -ov -format UDZO "$image"
sign "$image"
notarize "$image" "$image"
codesign --verify --verbose=2 "$image"
spctl --assess --type open --context context:primary-signature --verbose=2 "$image"
