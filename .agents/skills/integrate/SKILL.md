---
name: integrate
description: Prepare a reviewed branch for PR integration and check its final evidence.
---

# Integrate

Read Current main, open PRs, review threads, plan dependencies, .github/workflows/ci.yml and docs/engineering/testing-and-performance.md.

Fetch and compare exact heads. Resolve overlaps with owners and preserve unrelated changes. Recheck the integrated diff and rerun affected checks after conflict resolution. Run the full gate, inspect native and Linux checks, and record skips and the golden diff in the PR.

## Completion

Confirm review findings resolved and required checks green on the reported candidate. Leave merging to the maintainer unless expressly authorized. Recheck resulting main after an authorized merge.
