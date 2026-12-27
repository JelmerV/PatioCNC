# Signing and notarizing the macOS disk image

[Release builds](../.github/workflows/release.yml) defaults to an ad-hoc signature. Only a **manual run on main** with **Sign and notarize the macOS disk image** selected requests Developer ID signing. The [signing script](../packaging/notarize.sh) has to complete before the job uploads anything. This is an opt-in procedure that still needs a credentialed rehearsal on a Mac. Keep the public installation instructions accurate for the release actually available.

## One-time setup

The maintainer needs paid Apple Developer Program membership, a Developer ID Application certificate with its private key, and a team App Store Connect API key authorized for notarization. Export the identity as a password-protected PKCS#12 file. Keep credentials out of the repository, PRs and logs.

In GitHub Settings → Environments create **macos-signing**. Restrict deployments to the protected main branch, require a trusted reviewer and prevent self-review where available. Store the following as environment secrets only.

| Secret | Value |
|---|---|
| `MAC_CERT_P12` | Base64 of the .p12 containing one Developer ID Application identity |
| `MAC_CERT_PASSWORD` | Password for the .p12 |
| `MAC_NOTARY_P8` | Base64 of the API key's .p8 file |
| `MAC_KEY_ID` | API key ID |
| `MAC_ISSUER_ID` | Team API issuer UUID |

Use `base64 -i file.p12 | pbcopy` and the equivalent for the .p8 on a trusted Mac. Clear the clipboard afterwards. The ordinary build environment, **macos-build**, needs no credentials. Keep PR and scheduled checks credential-free.

## Rehearsal and release

1. Inspect the exact main commit and workflow before approving access. First uncheck **Make a draft release** and leave **Windows installer only** off. Use a private staging repository for confidential candidates. Workflow artifacts in a public repository are accessible to signed-in readers.
2. The runner builds both slices first. It imports the identity into a temporary keychain, signs the app with hardened runtime and timestamp, submits a ZIP to Apple, staples the accepted ticket to the app and checks Gatekeeper. It rebuilds and signs the DMG, submits it separately, staples and validates the DMG ticket and checks the final image. The temporary directory and keychain are removed on exit. Use ephemeral hosted runners.
3. Download the artifact. Verify the SHA-256 manifest from inside the extracted folder with `shasum -a 256 -c PatioCNC-*-macos.dmg.sha256`. Compare with the job summary. Rehearse installation on a clean account. Record commit, macOS version, chip, submission IDs, checksum and results.
4. For a release, repeat with **Make a draft release** selected. Check the actual draft files again. Download the DMG using a browser on a fresh machine so quarantine is present. Try first launch online and offline in separate fresh accounts or restored snapshots. Confirm the app opens without a security override, run the [release walkthrough](plans/macos.md#release-walkthrough) and check the updater selects the DMG. Update download guidance with the release.

## Failure and rollback

Never promote a partial draft. Keep the previous public release available. A missing or expired identity, timeout, non-Accepted response or failed validation stops the signing run. Use the submission ID with `xcrun notarytool log` and local credentials to diagnose a rejection. Fix the issue and rerun. Do not silently substitute an ad-hoc image. For intentionally ad-hoc builds, keep the warning in the [installation instructions](../README.md#the-desktop-app). Revoke and replace compromised keys before another run.

## Independent checks on a Mac

From the download folder, with the installed copy in Applications, run the following for a signed release.

```sh
xcrun stapler validate PatioCNC-*-macos.dmg
spctl --assess --type open --context context:primary-signature --verbose=2 PatioCNC-*-macos.dmg
codesign --verify --deep --strict --verbose=2 /Applications/PatioCNC.app
xcrun stapler validate /Applications/PatioCNC.app
spctl --assess --type execute --verbose=2 /Applications/PatioCNC.app
```
