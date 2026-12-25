---
name: integrate
description: Prepare a reviewed branch for PR integration and check its final evidence.
---

# Integrate

Read the current target integration branch (`main` for standalone work, or the authorized `sprint/<slug>` branch during a sprint), all relevant open PRs (drafts and other bases included), review threads, plan dependencies and the verification matrix (`docs/engineering/testing-and-performance.md#verification-matrix`).

Fetch and compare exact heads. Resolve overlaps with owners and preserve unrelated changes. Recheck the integrated diff and rerun affected checks after conflict resolution. Reuse results recorded for the exact head SHA instead of repeating them; CI's green run does not include the shared-process `cargo test --workspace`. After any conflict resolution or rebase, run the full gate once on the new SHA and obtain a fresh independent review on that new SHA. For a light change ([review depth](../../../docs/engineering/testing-and-performance.md#review-depth)) its matrix row and a check of the conflict resolutions are enough. Conflicts in `locales/*.json` are [regenerated](../../../docs/engineering/sprint.md#leftovers-and-translations), not merged by hand. Inspect native and Linux checks and record skips and the golden diff in the PR.

## Completion

Confirm ownership, dependencies, exact-SHA independent review approval, required local verification and CI checks are all green on the reported candidate (for sprint branches, use the [serialized sprint integration procedure](../../../docs/engineering/sprint.md#verification-and-serialized-integration)). Autonomous merging is allowed only into an approved sprint integration branch when every gate passes; never bypass branch protection or weaken tests, and leave merging to `main` to the maintainer unless expressly authorized. Recheck the resulting target branch after an authorized merge.
