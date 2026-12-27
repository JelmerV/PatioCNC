# Publishing PatioCNC

Build once and promote the tested files. A **draft** is private to maintainers with write access. A **prerelease** is public and available to testers. **Latest** determines which stable version the website recommends.

## One-time setup

Select GitHub Actions under Settings → Pages. Check that the github-pages environment allows deployments from main and version tags. Restrict creation and deletion of release tags to trusted maintainers using a tag ruleset. Push tags only from reviewed commits because the [build workflow](../../.github/workflows/release.yml) runs from the tagged revision with permission to write releases.

## Stage a version

For Developer ID distribution, use the [protected manual signing procedure](../macos-notarization.md) on main before creating a tag. Tag builds remain ad-hoc. Check the final DMG against its attached SHA-256 file before promotion. Never publish an incomplete draft.

1. Merge the prepared changes into main and check CI. Match the version in the root, GUI and patio-verify Cargo manifests, Cargo.lock and the newest release in the [AppStream metadata](../../packaging/io.github.jelmerv.patiocnc.metainfo.xml).
2. In [CHANGELOG.md](../../CHANGELOG.md), replace the Unreleased heading with the exact version heading, for example `## 0.10.0`. Put safety and compatibility notices above a line containing only `<!-- release-details -->`. The workflow collapses the text below that marker. Without a marker the entire section collapses.
3. From the clean, reviewed commit, push a single new tag. Substitute the prepared version for the example.

   ```sh
   git tag -a v0.10.0 -m "PatioCNC 0.10.0"
   git push origin v0.10.0
   ```

4. Watch **Actions → Release builds**. A push of a tag matching `vX.Y.Z` stages a private draft marked as a prerelease. The tag and source are already public. The workflow rejects a version mismatch or existing release. Wait for every build even if the draft appears sooner.

For a dry run, manually run **Release builds** with draft creation disabled and inspect the Actions artifacts. To stage a draft before creating a tag, use the manual draft option on main instead of step 3. Check for an existing draft first because manual runs can replace it. Mark the draft as a prerelease before publishing a preview. This route creates the tag on publication, which starts **Release builds** once more. That run stops with "already has a release" and changes nothing.

## Test and promote

1. Inspect the draft notes and attached assets. Expect a Windows MSI and portable ZIP, a universal Mac DMG and its `.sha256` file, a Linux AppImage and its zsync file. Test the files from the draft on their respective systems. Public download links may not work until publication.
2. Keep **Set as a pre-release** checked and publish for testers. Verify the four links above the changelog while signed out. Share the version-specific release URL with testers.
3. After testing, edit that same release, clear **Set as a pre-release**, choose **Set as the latest release** and save. Leave the tag and binaries unchanged.
4. Check [Pages](../../.github/workflows/pages.yml) and the [download section](https://jelmerv.github.io/PatioCNC/#downloads). Publication and promotion deploy the current default branch. The site checks GitHub on each load, so a newer preview leaves an existing stable download in place. Before the first stable release the site offers a labeled preview. If the API fails, visitors can still browse GitHub Releases.

## Recovery

- **Build failed** — Inspect the failed job. For a transient failure retry the failed job against the existing draft. Before you retry the Mac job, delete its DMG and `.sha256` from the draft: files that are already there are kept, and a new DMG does not match an old checksum. For a full tag rerun, remove only the incomplete private draft first and retain its tag. If the source needs fixing, prepare a new version. Cancel or wait for running builds before you delete a draft or a tag.
- **Never rerun a build after publishing.** A file that is already on the release is kept, but a missing one would be added to a public release.
- **Bad public build** — Mark the previous known-good stable release as latest and warn users in the affected release notes. Verify the website again. Publish fixes under a fresh version instead of moving a public tag.
- **Pages failed** — Check deployment permissions and [Pages settings](website.md). Run Pages manually on main to retry without rebuilding the app.
