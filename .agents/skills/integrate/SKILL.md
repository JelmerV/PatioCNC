---
name: integrate
description: Prepare a reviewed branch for PR integration and check its final evidence.
---

# Integrate

Read current main, open PRs (drafts included), review threads, plan dependencies and the verification matrix (docs/engineering/testing-and-performance.md#verification-matrix).

Fetch and compare exact heads. Resolve overlaps with owners and preserve unrelated changes. Recheck the integrated diff and rerun affected checks after conflict resolution. Reuse results recorded for the exact head SHA instead of repeating them; CI's green run does not include the shared-process `cargo test --workspace`. After any conflict resolution or rebase, run the full gate once on the new SHA. Inspect native and Linux checks and record skips and the golden diff in the PR.

## Completion

Confirm review findings resolved and required checks green on the reported candidate. Leave merging to the maintainer unless expressly authorized. Recheck resulting main after an authorized merge.
