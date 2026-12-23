---
name: release
description: Prepare release evidence and artifacts for a maintainer.
---

# Release

Read CHANGELOG.md, gui/Cargo.toml, .github/workflows/release.yml, docs/testing.md and platform guides in docs/README.md.

Match the version in the three crates (`Cargo.toml`, `gui/Cargo.toml`, `crates/patio-verify/Cargo.toml`) and `Cargo.lock`, the changelog heading `## <version>` (the workflow takes the notes from it; an `Unreleased` heading publishes nothing) and the newest `<release>` in the AppStream metainfo. Check that the locales the docs call complete have no empty entries (`patio-i18n check <code>`). Review licences, upstream credit, packaging metadata, supported platforms and signing limits. Check full CI and smoke-test install, import, update URLs and representative export. Record actual machine checks separately. Review existing drafts before dispatch because a matching draft may be replaced.

## Completion

Provide exact SHA, version, artifact and smoke results and outstanding risks. Use artifact-only rehearsal when authorized. Require explicit permission before publishing, tagging, replacing drafts or deploying Pages.
