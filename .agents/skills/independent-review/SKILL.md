---
name: independent-review
description: Review a candidate independently of its author before integration.
---

# Review

Read the work contract (target branch, base and head SHAs, scope, owned files, acceptance), the diff against the contract's target branch (`main` or the sprint branch), the `AGENTS.md` of each changed folder and only the plan sections the contract links.

Confirm the [review depth](../../../docs/engineering/testing-and-performance.md#review-depth) first: strict for G-code, cutting depth and saved files, light for windows, texts and docs. A light change gets one complete review; after that, check only the fix and give the verdict on the new SHA. A strict change gets a complete review of every new candidate.

Start with a clean checkout in a fresh context; build only to reproduce a finding. To build several candidates on one machine, switch a fixed review worktree to each head instead of making a worktree per candidate, and check that `git status --short` prints nothing there (`docs/engineering/development.md#several-agents-several-worktrees`). Reviewers do not edit code or implement their own fixes. Check the diff stays inside the contract's scope and owned files. Trace changed behaviour through consumers and error paths. Challenge stale results, cancellation, save compatibility and verifier independence. Inspect fixtures and golden diffs. Reproduce high-risk cases and check the evidence against the matrix (`docs/engineering/testing-and-performance.md#verification-matrix`): CI on the exact head, plus the local shared-process run where the row requires it.

## Completion

Bind the verdict (`APPROVE` or `REQUEST_CHANGES`) to the exact candidate head SHA (see `docs/engineering/sprint.md#review-record-format` for structured sprint reviews). Report concrete blocking findings by severity with path, line, reproduction and impact; distinguish blockers from optional suggestions (which do not reject and go on the leftovers list) and state residual gaps even with no findings. When a finding rests on a strict requirement that already caused a correction round, say so, so that the maintainer can be asked whether it is needed.
